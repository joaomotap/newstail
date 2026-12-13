use crate::{
    article,
    config::{self, Source},
    feed::{self, Item},
    history::History,
    render,
    state::{Effect, Event, State},
};
use anyhow::Result;
use crossterm::{
    cursor::{Hide, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    io::{self, Write},
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    process::Command,
    signal::unix::{SignalKind, signal},
    sync::mpsc,
    task::JoinSet,
};

struct Terminal;
impl Terminal {
    fn enter() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(io::stdout(), EnterAlternateScreen, Hide, EnableMouseCapture)?;
        Ok(guard)
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

// Crossterm emits Esc immediately when the first read ends at that byte.
// Give split CSI and SS3 navigation keys a bounded grace period, including scheduler jitter.
fn read_input() -> io::Result<Vec<event::Event>> {
    use KeyCode::*;
    let first = event::read()?;
    if !matches!(first,event::Event::Key(k) if k.code == Esc) {
        return Ok(vec![first]);
    }
    let deadline = Instant::now() + Duration::from_millis(100);
    let mut pending = vec![first];
    let mut suffix = String::new();
    loop {
        // Interrupted polls can return early. Always drain queued suffix bytes,
        // even when the input thread was descheduled across the deadline.
        let remaining = deadline.saturating_duration_since(Instant::now());
        if !event::poll(remaining)? {
            if remaining.is_zero() {
                break;
            }
            continue;
        }
        let input = event::read()?;
        pending.push(input.clone());
        let event::Event::Key(key) = input else { break };
        let Char(c) = key.code else { break };
        suffix.push(c);
        let code = match suffix.as_str() {
            "[" | "O" | "[1" | "[4" | "[5" | "[6" | "[7" | "[8" => continue,
            "[A" | "OA" => Up,
            "[B" | "OB" => Down,
            "[H" | "OH" | "[1~" | "[7~" => Home,
            "[F" | "OF" | "[4~" | "[8~" => End,
            "[5~" => PageUp,
            "[6~" => PageDown,
            _ => break,
        };
        return Ok(vec![event::Event::Key(code.into())]);
    }
    Ok(pending)
}

fn action(input: event::Event, hits: &[Option<usize>]) -> Option<Event> {
    use KeyCode::*;
    match input {
        event::Event::Mouse(mouse) => match mouse.kind {
            MouseEventKind::ScrollUp => Some(Event::Up),
            MouseEventKind::ScrollDown => Some(Event::Down),
            MouseEventKind::Down(MouseButton::Left) => {
                hits.get(usize::from(mouse.row))?.map(Event::Click)
            }
            _ => None,
        },
        event::Event::Key(key) if key.kind != KeyEventKind::Release => Some(match key.code {
            Char('c' | 'C') if key.modifiers.contains(KeyModifiers::CONTROL) => Event::Quit,
            Char('q' | 'Q') => Event::Quit,
            Char('o' | 'O') => Event::Open,
            Char('r' | 'R') => Event::Refresh,
            Up => Event::Up,
            Down => Event::Down,
            PageUp => Event::PageUp,
            PageDown => Event::PageDown,
            Home => Event::Home,
            End => Event::End,
            Enter => Event::Enter,
            Esc => Event::Escape,
            _ => return None,
        }),
        _ => None,
    }
}

enum Completion {
    Feeds(Vec<(Source, Result<Vec<Item>>)>),
    Article(u64, String),
    Browser(bool),
}
async fn open(url: String) -> Completion {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let result = Command::new(program)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await;
    Completion::Browser(result.is_ok_and(|status| status.success()))
}

#[tokio::main]
pub async fn run(path: &Path, refresh_override: Option<u64>) -> Result<()> {
    let mut settings = config::load(path)?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let _guard = Terminal::enter()?;
    let (tx, mut input) = mpsc::channel(64);
    std::thread::Builder::new().spawn(move || {
        loop {
            match read_input() {
                Ok(events) => {
                    for input in events {
                        if tx.blocking_send(Ok(input)).is_err() {
                            return;
                        }
                    }
                }
                Err(error) => {
                    let _ = tx.blocking_send(Err(error));
                    return;
                }
            }
        }
    })?;
    let color = std::env::var_os("NO_COLOR").is_none();
    let mut renderer = render::Renderer::default();
    let mut history = History::default();
    let mut state = State::default();
    let mut jobs = JoinSet::new();
    let mut refresh_pending = false;
    let mut size = terminal::size()?;
    let mut next = Some(Event::Refresh);
    let timer = tokio::time::sleep(Duration::ZERO);
    tokio::pin!(timer);
    loop {
        if let Some(event) = next.take() {
            for effect in state.handle(event) {
                match effect {
                    Effect::Quit => return Ok(()),
                    Effect::Refresh if !state.refreshing => {
                        match config::load(path) {
                            Ok(new) => settings = new,
                            Err(error) => {
                                state.message =
                                    Some(format!("Config error: {}", error.root_cause()))
                            }
                        }
                        state.keywords = settings.highlight_keywords.clone();
                        state.has_sources = !settings.feeds.is_empty();
                        state.refreshing = true;
                        let feeds = settings.feeds.clone();
                        jobs.spawn(async move { Completion::Feeds(feed::fetch_all(&feeds).await) });
                    }
                    Effect::Refresh => refresh_pending = true,
                    Effect::Open(url) => {
                        jobs.spawn(open(url));
                    }
                    Effect::Read(id, item) => {
                        jobs.spawn(async move {
                            Completion::Article(id, article::publisher_text(&item).await)
                        });
                    }
                }
            }
        }
        let frame = renderer.frame(&state, size.0, size.1, color);
        state.layout(size.1, frame.line_count);
        {
            let mut out = io::stdout().lock();
            out.write_all(frame.ansi.as_bytes())?;
            out.flush()?;
        }
        loop {
            tokio::select! {
                _ = terminate.recv() => return Ok(()),
                _ = interrupt.recv() => return Ok(()),
                _ = hangup.recv() => return Ok(()),
                _ = &mut timer, if !state.refreshing => next = Some(Event::Refresh),
                message = input.recv() => {
                    let Some(message) = message else { return Ok(()) };
                    match message? {
                        event::Event::Resize(cols, rows) => size = (cols, rows),
                        input => {
                            next = action(input, &frame.hits);
                            if next.is_none() { continue }
                        }
                    }
                }
                Some(result) = jobs.join_next(), if !jobs.is_empty() => match result? {
                    Completion::Browser(true) => continue,
                    Completion::Browser(false) => state.message = Some("Could not open the URL in the default browser.".into()),
                    Completion::Article(id, body) => next = Some(Event::Article(id, body)),
                    Completion::Feeds(batches) => {
                        let now = chrono::Utc::now().timestamp();
                        state.replace(history.update(batches, now));
                        state.updated = Some(render::format_updated(now));
                        state.failure = history.errors().first().cloned();
                        state.refreshing = false;
                        if std::mem::take(&mut refresh_pending) { next = Some(Event::Refresh); }
                        timer.set(tokio::time::sleep(Duration::from_secs(refresh_override.unwrap_or(settings.refresh_seconds))));
                    }
                }
            }
            break;
        }
    }
}
