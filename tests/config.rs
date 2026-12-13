use newstail::config::load;
use std::{fs, process::Command};

#[test]
fn commands_manage_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newstail/config.toml");
    let run = |args: &[&str], success| {
        let out = Command::new(env!("CARGO_BIN_EXE_newstail"))
            .env("XDG_CONFIG_HOME", dir.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success, "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let defaults = load(&path).unwrap();
    assert_eq!(defaults.refresh_seconds, 300);
    assert_eq!(defaults.feeds.len(), 4);
    assert_eq!(run(&["config"], true).trim(), path.to_str().unwrap());
    assert_eq!(load(&path).unwrap(), defaults);
    let list = run(&["list"], true);
    for (i, feed) in defaults.feeds.iter().enumerate() {
        let line = list.lines().nth(i).unwrap();
        assert!(
            line.starts_with(&(i + 1).to_string())
                && line.contains(&feed.name)
                && line.contains(&feed.url)
        );
    }
    assert!(list.contains("3. Slashdot https://rss.slashdot.org/Slashdot/slashdotMain"));
    assert!(list.contains("4. Hacker News https://news.ycombinator.com/rss"));
    run(&["remove", "4"], true);
    run(&["remove", "3"], true);
    run(&["remove", "2"], true);
    run(&["remove", "1"], true);
    assert!(load(&path).unwrap().feeds.is_empty());
    assert!(run(&["list"], true).is_empty());
    fs::write(
        &path,
        "# keep me\nfeeds = []\nrefresh_seconds = 42 # interval\nhighlight_keywords = ['Rust']\n",
    )
    .unwrap();
    run(&["add", "https://example.org"], true);
    run(&["add", "http://example.org/b", "--name", "My feed"], true);
    let edited = load(&path).unwrap();
    assert_eq!(edited.highlight_keywords, ["Rust"]);
    assert_eq!(edited.refresh_seconds, 42);
    assert_eq!(edited.feeds[0].name, "example.org");
    assert_eq!(edited.feeds[1].name, "My feed");
    let before = fs::read_to_string(&path).unwrap();
    assert!(before.contains("# keep me") && before.contains("# interval"));
    for args in [
        ["remove", "0"],
        ["remove", "3"],
        ["add", "ftp://example.org"],
        ["add", "https://EXAMPLE.org/"],
    ] {
        run(&args, false);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }
    run(&["remove", "1"], true);
    assert_eq!(load(&path).unwrap().feeds, edited.feeds[1..]);
}

#[test]
fn invalid_files_survive_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".config/newstail/config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    for invalid in [
        "[",
        "refresh_seconds = 0",
        "highlight_keywords = [5]",
        "feeds = [{name='a',url='https://a'}, {name='b',url='https://a'}]",
    ] {
        fs::write(&path, invalid).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_newstail"))
            .env_remove("XDG_CONFIG_HOME")
            .env("HOME", dir.path())
            .args(["remove", "1"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(path.to_str().unwrap()));
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
}

#[test]
fn refresh_and_keyword_commands_preserve_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("newstail/config.toml");
    let run = |args: &[&str], ok: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_newstail"))
            .env("XDG_CONFIG_HOME", dir.path())
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), ok, "{args:?} {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&["keyword", "list"], true).is_empty());
    assert!(!path.exists());
    run(&["keyword", "add", "Café"], true);
    assert_eq!(load(&path).unwrap().feeds.len(), 4);
    fs::write(
        &path,
        "refresh_seconds = 42 # interval\n[[feeds]]\nname='Mine'\nurl='https://example.org'\n",
    )
    .unwrap();
    run(&["refresh", "60"], true);
    run(&["keyword", "add", "  Open   Source "], true);
    run(&["keyword", "add", "Café"], true);
    assert_eq!(run(&["keyword", "list"], true), "Open Source\nCafé\n");
    let before = fs::read_to_string(&path).unwrap();
    assert!(before.contains("60 # interval"));
    for args in [
        &["refresh", "0"][..],
        &["refresh", "-1"],
        &["refresh", "abc"],
        &["--refresh", "0"],
        &["keyword", "add", "CAFE"],
        &["keyword", "add", " "],
        &["keyword", "remove", "unknown"],
    ] {
        run(args, false);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }
    run(&["keyword", "remove", "cafe"], true);
    let s = load(&path).unwrap();
    assert_eq!(s.highlight_keywords, ["Open Source"]);
    assert_eq!(s.refresh_seconds, 60);
    assert_eq!(s.feeds[0].name, "Mine");
    run(&["keyword", "remove", "OPEN source"], true);
    assert!(run(&["keyword", "list"], true).is_empty());
}
