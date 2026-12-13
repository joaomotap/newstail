use newstail::{
    config::Source,
    feed::{self, Item},
    history::History,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
fn source(url: &str) -> Source {
    Source {
        name: "Test".into(),
        url: url.into(),
    }
}
fn item(n: i64) -> Item {
    Item {
        title: n.to_string(),
        published: Some(n),
        ..Default::default()
    }
}
#[test]
fn eviction_failure_and_removal() {
    let mut history = History::default();
    let mut batch: Vec<_> = (1..=51).map(item).collect();
    batch.push(Item {
        title: " 51 ".into(),
        published: Some(52),
        ..Default::default()
    });
    let before = history.update(vec![(source("a"), Ok(batch))], 100);
    assert_eq!(before.len(), 50);
    assert_eq!(before.first().unwrap().title, "2");
    assert_eq!(before.last().unwrap().title, "51");
    assert_eq!(
        history.update(vec![(source("a"), Err(anyhow::anyhow!("timeout")))], 101),
        before
    );
    assert_eq!(history.errors(), ["Test: timeout"]);
    assert!(history.update(vec![], 102).is_empty());
    assert!(
        history
            .update(vec![(source("a"), Ok(vec![]))], 103)
            .is_empty()
    );
}
#[test]
fn undated_arrivals_keep_their_first_sort_date() {
    let mut h = History::default();
    let undated = |n| Item {
        published: None,
        ..item(n)
    };
    let mut update = |items, now| h.update(vec![(source("a"), Ok(items))], now);
    assert_eq!(update(vec![undated(1), item(2)], 10), [undated(1), item(2)]);
    assert_eq!(update(vec![undated(3)], 11).last(), Some(&undated(3)));
    assert_eq!(
        update(vec![undated(1), undated(3), item(12)], 13),
        [undated(1), item(2), undated(3), item(12)]
    );
}
#[tokio::test]
async fn reverse_completion_preserves_source_order() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let urls = ["rss", "atom", "bad"]
        .map(|p| source(&format!("http://{}/{p}", listener.local_addr().unwrap())));
    let server = async {
        let mut sockets = Vec::new();
        for _ in 0..3 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut line = String::new();
            BufReader::new(&mut socket)
                .read_line(&mut line)
                .await
                .unwrap();
            let path = line.split_whitespace().nth(1).unwrap().to_string();
            sockets.push((path, socket));
        }
        sockets.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, mut socket) in sockets {
            if path == "/rss" {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            let body = match path.as_str() {
                "/rss" => include_str!("fixtures/rss.xml").to_string(),
                "/atom" => include_str!("fixtures/atom.xml").replace("/two", "/ONE"),
                _ => "<invalid>".into(),
            };
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        }
    };
    let ((), batches) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(server, feed::fetch_all(&urls))
    })
    .await
    .unwrap();
    let atom = &batches[1].1.as_ref().unwrap()[0];
    assert_eq!(atom.source, "Weekly");
    assert!(atom.content.is_some());
    let mut h = History::default();
    let items = h.update(batches, 0);
    assert_eq!(h.errors().len(), 1);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].source, "Daily");
    assert!(items[0].published.is_some());
}
