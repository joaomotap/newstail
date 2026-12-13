use newstail::{
    feed::Item,
    render::frame,
    state::{Event, State},
};
#[test]
fn safe_rows_and_hits() {
    let mut s = State {
        message: Some("Hi\x1b[2J\x07".into()),
        ..State::default()
    };
    s.replace(
        (0..10)
            .map(|i| Item {
                title: format!("東京 🚀 {i}\x1b[H\n"),
                ..Item::default()
            })
            .collect(),
    );
    for (cols, rows) in [(0, 0), (1, 5), (12, 4), (12, 7), (50, 6)] {
        s.layout(rows, 0);
        let actual = frame(&s, cols, rows, true);
        assert_eq!(actual.hits.last().copied().flatten(), None);
        if rows >= 5 && cols > 1 {
            assert_eq!(actual.hits[usize::from(rows) - 3], Some(9));
        }
        for row in actual.cells {
            assert_eq!(row.len(), usize::from(cols));
            assert_eq!(row.last(), Some(&(" ".to_string(), 0)));
            assert!(row.iter().all(|(g, _)| !g.chars().any(char::is_control)));
        }
    }
}

#[test]
fn swift_reference() {
    use newstail::render::frame_with_date;
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("reference/manifest.json")).unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let cols = case["columns"].as_u64().unwrap() as u16;
        let rows = case["rows"].as_u64().unwrap() as u16;
        let mut s = State {
            has_sources: true,
            keywords: vec!["Rust".into()],
            ..State::default()
        };
        if name == "loading" {
            s.refreshing = true
        } else {
            s.updated = Some("3:00\u{202f}PM".into());
            if name == "failure" {
                s.failure = Some("Daily: Feed request failed with status code 503.".into())
            } else if name != "empty" {
                let items = [
                    include_bytes!("fixtures/rss.xml").as_slice(),
                    include_bytes!("fixtures/atom.xml").as_slice(),
                ]
                .into_iter()
                .map(|bytes| {
                    let feed = feed_rs::parser::parse(bytes).unwrap();
                    let entry = feed.entries.into_iter().next().unwrap();
                    Item {
                        source: feed.title.unwrap().content,
                        title: entry.title.unwrap().content,
                        published: entry.published.or(entry.updated).map(|d| d.timestamp()),
                        content: entry.content.and_then(|c| c.body),
                        url: Some(entry.links[0].href.clone()),
                        ..Default::default()
                    }
                })
                .collect();
                s.replace(items);
            }
        }
        for k in case["keys"].as_array().unwrap() {
            s.handle(match k.as_str().unwrap() {
                "Up" => Event::Up,
                "Enter" => Event::Enter,
                _ => panic!(),
            });
        }
        let draw = |s: &State, c, r| {
            frame_with_date(s, c, r, name != "no_color", |t| {
                chrono::DateTime::from_timestamp(t, 0)
                    .unwrap()
                    .format("%m/%d, %-I:%M %p")
                    .to_string()
            })
        };
        if name == "resized" {
            s.layout(24, draw(&s, 80, 24).line_count);
        }
        let actual = draw(&s, cols, rows);
        assert_eq!(actual.hits.last(), Some(&None));
        let expected: Vec<Vec<(String, u8)>> =
            serde_json::from_value(case["cells"].clone()).unwrap();
        assert_eq!(actual.cells.len(), expected.len());
        for (i, (a, e)) in actual.cells.iter().zip(expected).enumerate() {
            assert_eq!(a, &e, "{name} row {i}")
        }
    }
}

#[test]
fn single_column_reader_and_accents() {
    let mut s = State {
        keywords: vec!["cafe".into()],
        ..State::default()
    };
    s.replace(vec![Item {
        title: "Café cafeteria".into(),
        content: Some("🚀abc".into()),
        ..Default::default()
    }]);
    let f = frame(&s, 26, 6, true);
    assert_eq!(f.cells[1][5].1, 21);
    assert_eq!(f.cells[1][7].1, 4);
    s.handle(Event::Enter);
    let reader = s.reader.as_mut().unwrap();
    reader.body = "🚀abc".into();
    reader.offset = usize::MAX;
    let f = frame(&s, 2, 6, false);
    assert_eq!(f.line_count, 4);
    assert_eq!(f.cells[2][0].0, "b");
    assert!(f.hits.iter().all(Option::is_none));
}

#[test]
fn empty_sources_offer_cli_guidance() {
    let f = frame(&State::default(), 80, 24, true);
    assert!(f.ansi.contains("newstail add URL"));
}

// Exercise the actual process locale and local timezone without mutating
// environment variables in a multithreaded test runner.
#[test]
fn local_clock() {
    const EPOCH: i64 = 1797174000;
    if let Ok(expected) = std::env::var("NEWSTAIL_EXPECT_DATE") {
        let mut s = State {
            updated: Some(newstail::render::format_updated(EPOCH)),
            ..Default::default()
        };
        s.replace(vec![Item {
            published: Some(EPOCH),
            ..Default::default()
        }]);
        let out = frame(&s, 80, 8, false);
        assert!(out.ansi.contains(&expected), "{:?}", out.ansi);
        assert!(
            out.ansi
                .contains(&std::env::var("NEWSTAIL_EXPECT_TIME").unwrap())
        );
        return;
    }
    for (locale, date, time) in [
        ("pt_PT.UTF-8", "13/12, 15:00", "Updated 15:00"),
        ("en_GB.UTF-8", "13/12, 15:00", "Updated 15:00"),
        ("en_US.UTF-8", "12/13, 3:00 PM", "Updated 3:00\u{202f}PM"),
        ("de_DE.UTF-8", "13.12., 15:00", "Updated 15:00"),
    ] {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "local_clock"])
                .env("TZ", "UTC")
                .env("LC_ALL", locale)
                .env("NEWSTAIL_EXPECT_DATE", date)
                .env("NEWSTAIL_EXPECT_TIME", time)
                .status()
                .unwrap()
                .success()
        );
    }
}

#[test]
fn scrolling_resizing_and_publisher_replacement() {
    use newstail::render::Renderer;
    let mut renderer = Renderer::default();
    let mut s = State::default();
    s.replace(vec![Item {
        content: Some("one two three four".into()),
        ..Default::default()
    }]);
    s.handle(Event::Enter);
    let first = renderer.frame(&s, 8, 5, false);
    assert_eq!(first.line_count, 3);
    s.layout(5, first.line_count);
    s.handle(Event::Down);
    assert!(renderer.frame(&s, 8, 5, false).ansi.contains("three"));
    assert_eq!(renderer.frame(&s, 32, 5, false).line_count, 1);
    s.reader.as_mut().unwrap().body = "new text".into();
    assert!(renderer.frame(&s, 32, 5, false).ansi.contains("new text"));
}
