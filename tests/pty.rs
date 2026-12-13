use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

struct Terminal {
    master: Box<dyn MasterPty + Send>,
    input: Box<dyn Write + Send>,
    output: mpsc::Receiver<Vec<u8>>,
    pid: u32,
}
impl Terminal {
    fn send(&mut self, keys: &[u8]) {
        self.input.write_all(keys).unwrap();
    }
    #[track_caller]
    fn expect(&self, needle: &str) {
        let until = Instant::now() + Duration::from_secs(15);
        let mut bytes = vec![];
        while let Ok(chunk) = self
            .output
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            bytes.extend(chunk);
            if String::from_utf8_lossy(&bytes).contains(needle) {
                return;
            }
        }
        panic!(
            "missing {needle:?} in {:?}",
            String::from_utf8_lossy(&bytes)
        );
    }
}

fn session(root: &Path, valid: bool, exercise: impl FnOnce(&mut Terminal)) {
    session_with_args(root, valid, &[], exercise);
}

fn session_with_args(
    root: &Path,
    valid: bool,
    args: &[&str],
    exercise: impl FnOnce(&mut Terminal),
) {
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: 12,
            cols: 90,
            ..Default::default()
        })
        .unwrap();
    let tty_before = pair.master.get_termios().unwrap();
    let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_newstail"));
    cmd.args(args);
    cmd.env("XDG_CONFIG_HOME", root);
    cmd.env("PATH", root);
    if !args.contains(&"--refresh") {
        cmd.env("NO_COLOR", "1");
    } else {
        cmd.env_remove("NO_COLOR");
    }
    cmd.env("NO_PROXY", "*");
    let mut child = pair.slave.spawn_command(cmd).unwrap();
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let (tx, output) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut term = Terminal {
        pid: child.process_id().unwrap(),
        input: pair.master.take_writer().unwrap(),
        master: pair.master,
        output,
    };
    if valid {
        term.expect("Following");
    }
    exercise(&mut term);
    if valid {
        term.expect("\x1b[?1049l");
    }
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert_eq!(status.success(), valid);
            break;
        }
        if start.elapsed() > Duration::from_secs(15) {
            child.kill().unwrap();
            panic!("did not exit")
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(term.master.get_termios().unwrap(), tty_before);
}

fn setup(contents: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("newstail")).unwrap();
    fs::write(dir.path().join("newstail/config.toml"), contents).unwrap();
    dir
}

#[test]
fn startup_error_includes_path() {
    let dir = setup("[[broken");
    session(dir.path(), false, |t| {
        t.expect(dir.path().join("newstail/config.toml").to_str().unwrap())
    });
}

#[test]
fn interrupts_restore_terminal() {
    let dir = setup("feeds=[]");
    session(dir.path(), true, |t| t.send(b"\x03"));
    session(dir.path(), true, |t| {
        assert!(
            std::process::Command::new("/bin/kill")
                .arg("-TERM")
                .arg(t.pid.to_string())
                .status()
                .unwrap()
                .success()
        );
    });
}

#[test]
fn interactive_session() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let config = format!("[[feeds]]\nname='Local'\nurl='{base}/feed'");
    let dir = setup(&config);
    let excerpt = "Summary ".repeat(200);
    let xml = format!(
        r#"<rss version="2.0"><channel><item><title>Newest</title><link>{base}/new</link></item><item><title>Older</title><link>{base}/old?a=b&amp;c=d</link><description>{excerpt}</description></item></channel></rss>"#
    );
    thread::spawn(move || {
        for (i, stream) in socket.incoming().enumerate() {
            let Ok(mut stream) = stream else { break };
            let request = BufReader::new(&stream)
                .lines()
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>();
            let (code, body) = if i == 0 && request[0].contains("/feed") {
                ("200 OK", xml.as_str())
            } else {
                ("503 Unavailable", "")
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let root = dir.path();
    let path = root.join("newstail/config.toml");
    session(root, true, |t| {
        t.expect("Newest");
        // SGR mouse buttons 64 and 65 are wheel up and down.
        t.send(b"\x1b[<64;4;3M");
        t.expect("› —  Local  Older");
        t.send(b"\x1b[<65;4;3M");
        t.expect("› —  Local  Newest");
        t.send(b"\x1b[");
        thread::sleep(Duration::from_millis(15));
        t.send(b"A");
        t.expect("Browsing");
        t.send(b"\r");
        t.expect("1–8 of");
        t.send(b"\x1b[<65;4;3M");
        t.expect("2–9 of");
        t.send(b"\x1b[<64;4;3M");
        t.expect("1–8 of");
        t.send(b"\x1b[B");
        t.expect("2–9 of");
        t.send(b"\x1b");
        thread::sleep(Duration::from_millis(10));
        t.send(b"[A");
        t.expect("1–8 of");
        t.master
            .resize(PtySize {
                rows: 4,
                cols: 30,
                ..Default::default()
            })
            .unwrap();
        t.expect("Enlarge the terminal to view…");
        t.master
            .resize(PtySize {
                rows: 12,
                cols: 90,
                ..Default::default()
            })
            .unwrap();
        t.expect("Esc Headlines");
        t.send(b"\x1b");
        t.expect("Browsing");
        t.send(b"o");
        t.expect("Could not open");
        let opener = root.join(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        });
        fs::write(
            &opener,
            format!("#!/bin/sh\necho \"$@\" >> '{}/opened'\n", root.display()),
        )
        .unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
        t.send(b"\x1b[<0;4;2M");
        t.expect("Browsing");
        // Drawing the selection can finish before the asynchronous opener runs.
        let deadline = Instant::now() + Duration::from_secs(10);
        let expected = format!("{base}/old?a=b&c=d\n");
        while fs::read_to_string(root.join("opened")).ok().as_ref() != Some(&expected) {
            assert!(
                Instant::now() < deadline,
                "browser click did not open {expected}"
            );
            thread::sleep(Duration::from_millis(10));
        }
        t.send(b"\x1b[F");
        t.expect("Following");
        t.send(b"r");
        t.expect("503");
        fs::write(&path, "[").unwrap();
        t.send(b"r");
        t.expect("Config error");
        assert_eq!(fs::read_to_string(&path).unwrap(), "[");
        fs::write(&path, "feeds=[]").unwrap();
        t.send(b"r");
        t.expect("Add RSS feeds");
        t.send(b"q");
    });
    assert_eq!(
        fs::read_to_string(root.join("opened")).unwrap(),
        format!("{base}/old?a=b&c=d\n")
    );
}

#[test]
fn navigation_during_refresh_preserves_selected_story() {
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", first.local_addr().unwrap());
    let dir = setup(&format!(
        "[[feeds]]\nname='First'\nurl='{base}/feed'\n[[feeds]]\nname='Second'\nurl='http://{}/feed'",
        second.local_addr().unwrap()
    ));
    let story = |title: &str, day: u8| {
        format!(
            "<item><title>{title}</title><link>{base}/{title}</link><pubDate>0{day} Jan 2025 12:00:00 GMT</pubDate><description>Reading {title}</description></item>"
        )
    };
    let shared = story("Shared", 2);
    let primary = story("Newest", 3) + &shared;
    // The backfill shifts Shared from index zero to one.
    let backfill = shared.clone() + &story("Archive", 1);
    let (pending, started) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let server = |listener: TcpListener,
                  responses: [String; 2],
                  barrier: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>| {
        thread::spawn(move || {
            for (round, items) in responses.into_iter().enumerate() {
                let (mut stream, _) = listener.accept().unwrap();
                for line in BufReader::new(&stream).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                if round == 1
                    && let Some((pending, gate)) = &barrier
                {
                    pending.send(()).unwrap();
                    gate.recv_timeout(Duration::from_secs(15)).unwrap();
                }
                let body = format!(r#"<rss version="2.0"><channel>{items}</channel></rss>"#);
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        })
    };
    let a = server(first, [primary.clone(), primary], None);
    let b = server(second, [shared, backfill], Some((pending, gate)));
    session(dir.path(), true, |t| {
        t.expect("Following · 2 of 50");
        t.send(b"r");
        started.recv_timeout(Duration::from_secs(15)).unwrap();
        t.send(b"\x1b[A");
        t.expect("Browsing · 2 of 50");
        release.send(()).unwrap();
        t.expect("Browsing · 3 of 50");
        t.send(b"\r");
        t.expect("Reading Shared");
        t.send(b"q");
    });
    a.join().unwrap();
    b.join().unwrap();
}

#[test]
fn refresh_override_reloads_keywords_without_changing_saved_interval() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", socket.local_addr().unwrap());
    let dir = setup(&format!(
        "refresh_seconds=300\n[[feeds]]\nname='Local'\nurl='{base}/feed'"
    ));
    thread::spawn(move || {
        for stream in socket.incoming().take(6) {
            let Ok(mut stream) = stream else { break };
            for line in BufReader::new(&stream).lines().map_while(Result::ok) {
                if line.is_empty() {
                    break;
                }
            }
            let body = "<rss version='2.0'><channel><item><title>Open Source News</title></item></channel></rss>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    session_with_args(dir.path(), true, &["--refresh", "1"], |t| {
        t.expect("Open Source News");
        assert!(
            std::process::Command::new(env!("CARGO_BIN_EXE_newstail"))
                .env("XDG_CONFIG_HOME", dir.path())
                .args(["keyword", "add", "open source"])
                .status()
                .unwrap()
                .success()
        );
        t.expect("\x1b[33mOpen Source");
        t.send(b"q");
    });
    let config = newstail::config::load(&dir.path().join("newstail/config.toml")).unwrap();
    assert_eq!(config.refresh_seconds, 300);
    assert_eq!(config.highlight_keywords, ["open source"]);
}
