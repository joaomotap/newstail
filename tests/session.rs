use newstail::{
    article,
    feed::Item,
    state::{Effect, Event::*, State},
};

fn item(n: usize) -> Item {
    Item {
        title: n.to_string(),
        url: Some(format!("https://example.com/{n}")),
        ..Item::default()
    }
}
#[test]
fn browsing_and_eviction() {
    let mut s = State::default();
    s.layout(6, 0);
    s.replace((0..7).map(item).collect());
    assert_eq!(s.visible(3), 4..7);
    s.handle(PageUp);
    let before = s.items[s.selected].key();
    s.replace((1..8).map(item).collect());
    assert_eq!(s.items[s.selected].key(), before);
    assert_eq!(s.visible(3), 3..6);
    s.replace((5..10).map(item).collect());
    assert_eq!(s.selected, 0);
    assert!(!s.following);
    s.handle(End);
    assert!(s.following);
    assert_eq!(s.handle(Click(1)), [Effect::Open(item(6).url.unwrap())]);
    assert_eq!(s.selected, 1);
}
#[test]
fn stale_reply_and_reader_scroll() {
    let mut s = State::default();
    s.replace(vec![item(1), item(2)]);
    assert_eq!(s.handle(Enter), [Effect::Read(1, item(2))]);
    s.handle(Escape);
    s.handle(Up);
    s.handle(Enter);
    s.handle(Article(2, "second".into()));
    s.handle(Article(1, "first".into()));
    assert_eq!(s.reader.as_ref().unwrap().body, "second");
    s.layout(8, 10);
    s.handle(PageDown);
    assert_eq!(s.reader.as_ref().unwrap().offset, 4);
    s.handle(End);
    s.handle(Down);
    assert_eq!(s.reader.as_ref().unwrap().offset, 6);
    s.layout(15, 10);
    assert_eq!(s.reader.unwrap().offset, 0);
}
#[tokio::test]
async fn unsafe_or_missing_links() {
    for url in [
        None,
        Some("file:///etc/passwd".into()),
        Some("javascript:void(0)".into()),
    ] {
        let mut s = State::default();
        let entry = Item {
            url,
            excerpt: Some("<p>Feed &amp; text</p>".into()),
            ..Item::default()
        };
        assert_eq!(article::read(&entry).await, "Feed & text");
        s.replace(vec![entry]);
        assert!(s.handle(Open).is_empty());
        assert!(s.message.is_some());
        assert!(s.handle(Enter).is_empty());
        assert_eq!(s.reader.unwrap().attribution, "Feed excerpt");
    }
}
#[tokio::test]
async fn publisher_article_or_excerpt() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    for (html, expected) in [
        ("<main><nav>menu</nav></main>", "excerpt"),
        (
            "<script type='application/ld+json'>{\"@graph\":[{\"articleBody\":\"Story\"}]}</script>",
            "Story",
        ),
        (
            "<article><header>Ads</header><p>The first paragraph of this story contains enough text to qualify as an article.</p><p>More</p></article>",
            "The first paragraph of this story contains enough text to qualify as an article.\n\nMore",
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut entry = Item {
            url: Some(format!("http://{}", listener.local_addr().unwrap())),
            excerpt: Some("excerpt".into()),
            ..Item::default()
        };
        let worker = tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();
            assert!(client.read(&mut [0; 2048]).await.unwrap() > 0);
            client.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{html}",html.len()).as_bytes()).await.unwrap();
        });
        assert_eq!(article::read(&entry).await, expected);
        worker.await.unwrap();
        entry.content = Some("<p>Full feed</p><script>hidden</script>".into());
        assert_eq!(article::read(&entry).await, "Full feed");
    }
}

#[test]
fn attribution_tracks_fetch_success_even_if_text_is_identical() {
    let mut s = State::default();
    let mut entry = item(1);
    entry.excerpt = Some("Story".into());
    s.replace(vec![entry]);
    s.handle(Enter);
    s.handle(Article(1, String::new()));
    assert_eq!(s.reader.as_ref().unwrap().attribution, "Feed excerpt");
    s.handle(Escape);
    s.handle(Enter);
    s.handle(Article(2, "Story".into()));
    assert_eq!(s.reader.unwrap().attribution, "From the publisher");
}
