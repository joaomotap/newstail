use crate::state::State;
use chrono::{DateTime, Local};
use std::fmt::Write;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const BOLD: u8 = 1;
const DIM: u8 = 2;
const REVERSE: u8 = 4;
const CYAN: u8 = 8;
const YELLOW: u8 = 16;

type Row = Vec<(String, u8)>;
#[derive(Default)]
pub struct Frame {
    pub ansi: String,
    pub line_count: usize,
    pub hits: Vec<Option<usize>>,
    pub cells: Vec<Row>,
}

struct Clock {
    stamp: &'static str,
    time: &'static str,
}
impl Clock {
    fn local() -> Self {
        let locale = ["LC_ALL", "LC_TIME", "LANG"]
            .into_iter()
            .find_map(|k| std::env::var(k).ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "C".into());
        let id = locale
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .replace('-', "_");
        let hour12 = "%-I:%M\u{202f}%p";
        let hour24 = "%H:%M";
        let (stamp, time) = match id.as_str() {
            "en_US" => ("%m/%d, %-I:%M %p", hour12),
            "en_CA" => ("%m-%d, %-I:%M %p", hour12),
            "en_AU" => ("%d/%m, %-I:%M %P", "%-I:%M\u{202f}%P"),
            "en_IN" => ("%d/%m, %-I:%M %p", hour12),
            "fr_FR" => ("%d/%m %H:%M", hour24),
            "de_DE" => ("%d.%m., %H:%M", hour24),
            "nl_NL" => ("%d-%m, %H:%M", hour24),
            "ja_JP" | "zh_CN" => ("%m/%d %H:%M", hour24),
            "C" | "POSIX" => ("%m/%d, %H:%M", hour24),
            _ => ("%d/%m, %H:%M", hour24),
        };
        Self { stamp, time }
    }
}
fn local_time(epoch: i64, format: &str) -> String {
    DateTime::from_timestamp(epoch, 0)
        .map(|d| d.with_timezone(&Local).format(format).to_string())
        .unwrap_or_default()
}
pub fn format_updated(epoch: i64) -> String {
    local_time(epoch, Clock::local().time)
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .collect()
}
fn single(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}
fn fit(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let mut used = 0;
    let mut end = 0;
    for (i, g) in text.grapheme_indices(true) {
        used += g.width();
        if used > width {
            return format!("{}…", &text[..end]);
        }
        if used < width {
            end = i + g.len();
        }
    }
    text.into()
}
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for p in clean(text)
        .replace("\r\n", "\n")
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
    {
        let mut line = String::new();
        let mut used = 0;
        for word in p.split_whitespace() {
            if used > 0 {
                if used + 1 + word.width() > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0
                } else {
                    line.push(' ');
                    used += 1
                }
            }
            for g in word.graphemes(true) {
                let g = if g.width() > width { "?" } else { g };
                if used + g.width() > width {
                    lines.push(std::mem::take(&mut line));
                    used = 0
                }
                used += g.width();
                line.push_str(g);
            }
        }
        lines.push(line);
    }
    lines
}

fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}
fn highlights(title: &str, keywords: &[String]) -> Vec<bool> {
    // Map folded byte offsets back to whole displayed graphemes.
    let mut normalized = String::new();
    let mut starts = Vec::new();
    for g in title.graphemes(true) {
        starts.push(normalized.len());
        normalized.push_str(&fold(g))
    }
    let mut marked = vec![false; normalized.len() + 1];
    let word = |c: char| c.is_alphanumeric() || c == '_';
    for key in keywords {
        let key = fold(&single(key));
        if key.is_empty() {
            continue;
        }
        for (i, _) in normalized.match_indices(&key) {
            let end = i + key.len();
            if !normalized[..i].chars().next_back().is_some_and(word)
                && !normalized[end..].chars().next().is_some_and(word)
            {
                marked[i..end].fill(true)
            }
        }
    }
    starts.into_iter().map(|i| marked[i]).collect()
}
fn push(row: &mut Row, text: &str, style: u8) {
    for g in text.graphemes(true) {
        let n = g.width();
        if n == 0 {
            continue;
        }
        row.push((g.into(), style));
        row.extend((1..n).map(|_| (String::new(), style)));
    }
}

impl Frame {
    fn finish(&mut self, cols: usize, color: bool) {
        for (i, row) in self.cells.iter_mut().enumerate() {
            write!(self.ansi, "\x1b[{};1H", i + 1).unwrap();
            let mut active = 0;
            for (g, style) in row.iter_mut() {
                if !color {
                    *style = 0
                }
                if active != *style {
                    self.ansi.push_str("\x1b[0m");
                    for (flag, code) in
                        [(BOLD, 1), (DIM, 2), (REVERSE, 7), (CYAN, 36), (YELLOW, 33)]
                    {
                        if *style & flag != 0 {
                            write!(self.ansi, "\x1b[{code}m").unwrap()
                        }
                    }
                    active = *style;
                }
                self.ansi.push_str(g);
            }
            self.ansi.push_str("\x1b[0m\x1b[K");
            row.resize(cols, (" ".into(), 0));
        }
    }
}

#[derive(Default)]
pub struct Renderer {
    wrapped: Option<Wrapped>,
}
struct Wrapped {
    width: usize,
    text: String,
    lines: Vec<String>,
}

pub fn frame(s: &State, cols: u16, rows: u16, color: bool) -> Frame {
    Renderer::default().frame(s, cols, rows, color)
}

pub fn frame_with_date(
    s: &State,
    cols: u16,
    rows: u16,
    color: bool,
    date: impl Fn(i64) -> String,
) -> Frame {
    Renderer::default().draw(s, cols, rows, color, date)
}

impl Renderer {
    pub fn frame(&mut self, s: &State, cols: u16, rows: u16, color: bool) -> Frame {
        let clock = Clock::local();
        self.draw(s, cols, rows, color, |t| local_time(t, clock.stamp))
    }

    fn body(&mut self, text: &str, width: usize) -> &[String] {
        if self
            .wrapped
            .as_ref()
            .is_some_and(|old| old.width != width || old.text != text)
        {
            self.wrapped = None;
        }
        &self
            .wrapped
            .get_or_insert_with(|| Wrapped {
                width,
                text: text.into(),
                lines: wrap(text, width),
            })
            .lines
    }

    fn draw(
        &mut self,
        s: &State,
        cols: u16,
        rows: u16,
        color: bool,
        date: impl Fn(i64) -> String,
    ) -> Frame {
        if s.reader.is_none() {
            self.wrapped = None;
        }
        let h = usize::from(rows);
        let w = usize::from(cols.saturating_sub(1));
        let mut f = Frame {
            cells: vec![vec![]; h],
            hits: vec![None; h],
            ..Default::default()
        };
        let lines = &mut f.cells;
        if h == 0 || w == 0 {
            f.finish(cols.into(), color);
            return f;
        }
        if h < 5 {
            push(
                &mut lines[0],
                &fit("Enlarge the terminal to view headlines.", w),
                0,
            );
        } else if let Some(r) = &s.reader {
            push(&mut lines[0], &fit(&single(&r.item.title), w), BOLD);
            let meta = [single(&r.item.source), single(&r.attribution)]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            push(&mut lines[1], &fit(&meta, w), CYAN);
            let body = self.body(&r.body, w);
            let count = body.len();
            f.line_count = count;
            let page = h - 4;
            let start = r.offset.min(count.saturating_sub(page));
            let end = count.min(start + page);
            for (row, line) in lines[2..].iter_mut().zip(&body[start..end]) {
                push(row, line, 0)
            }
            let status = if r.loading {
                "Loading the publisher’s article…".into()
            } else {
                format!("{}–{end} of {count} lines", start + 1)
            };
            push(
                &mut lines[h - 2],
                &fit(&single(s.message.as_ref().unwrap_or(&status)), w),
                YELLOW,
            );
            push(
                &mut lines[h - 1],
                &fit("↑↓ Scroll   Esc Headlines   o Browser   q Quit", w),
                DIM,
            );
        } else {
            let mode = if s.following { "Following" } else { "Browsing" };
            let mut heading = format!("News Ticker · {mode} · {} of 50", s.items.len());
            if let Some(time) = &s.updated {
                heading.push_str(" · Updated ");
                heading.extend(time.chars().filter(|c| !c.is_control()))
            }
            push(&mut lines[0], &fit(&heading, w), BOLD);
            for (k, i) in s.visible(h - 3).enumerate() {
                let item = &s.items[i];
                let row = &mut lines[k + 1];
                f.hits[k + 1] = Some(i);
                let selected = i == s.selected;
                let base = if selected { REVERSE } else { 0 };
                push(row, if selected { "›" } else { " " }, base);
                if w > 1 {
                    push(row, " ", base)
                }
                if w >= 46 {
                    let stamp = item
                        .published
                        .map(|t| single(&date(t)))
                        .unwrap_or_else(|| "—".into());
                    push(row, &format!("{}  ", fit(&stamp, w - 4)), base | DIM)
                }
                if w >= 27 {
                    let source = fit(&single(&item.source), 20.min(w / 4));
                    push(
                        row,
                        &fit(&format!("{source}  "), w - row.len()),
                        base | CYAN,
                    );
                }
                let title = fit(&single(&item.title), w - row.len());
                for (g, matched) in title.graphemes(true).zip(highlights(&title, &s.keywords)) {
                    push(row, g, base | if matched { BOLD | YELLOW } else { 0 });
                }
            }
            if s.items.is_empty() {
                let empty = if !s.has_sources {
                    "Add RSS feeds with newstail add URL."
                } else if s.updated.is_none() {
                    "Loading headlines…"
                } else {
                    "No headlines available."
                };
                push(&mut lines[1], &fit(empty, w), 0)
            }
            let status = s.message.as_deref().unwrap_or(if s.refreshing {
                "Refreshing…"
            } else {
                s.failure.as_deref().unwrap_or("")
            });
            push(&mut lines[h - 2], &fit(&single(status), w), YELLOW);
            push(
                &mut lines[h - 1],
                &fit(
                    "↑↓ Select   Enter Read   Click/o Browser   End Follow   r Refresh   q Quit",
                    w,
                ),
                DIM,
            );
        }
        f.finish(cols.into(), color);
        f
    }
}
