use crate::config::Source;
use anyhow::{Result, ensure};
use std::time::Duration;
use tokio::task::JoinSet;

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub source: String,
    pub title: String,
    pub url: Option<String>,
    pub published: Option<i64>,
    pub content: Option<String>,
    pub excerpt: Option<String>,
}
impl Item {
    pub fn key(&self) -> String {
        match self.url.as_deref() {
            Some(url) if !url.is_empty() => url.to_lowercase(),
            _ => format!(
                "{}|{}",
                self.source.to_lowercase(),
                self.title.trim().to_lowercase()
            ),
        }
    }
}

fn parse(source: &Source, bytes: &[u8]) -> Result<Vec<Item>> {
    let feed = feed_rs::parser::Builder::new()
        .base_uri(Some(&source.url))
        .id_generator(|_, _, _| String::new())
        .build()
        .parse(bytes)?;
    let label = feed
        .title
        .map(|t| t.content)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| source.name.clone());
    Ok(feed
        .entries
        .into_iter()
        .map(|entry| {
            let url = entry
                .links
                .into_iter()
                .find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
                .map(|l| l.href)
                .filter(|href| !href.trim().is_empty())
                .or_else(|| {
                    url::Url::parse(entry.id.trim())
                        .ok()
                        .filter(|url| matches!(url.scheme(), "http" | "https"))
                        .map(String::from)
                });
            let title = entry
                .title
                .map(|t| t.content)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| url.clone())
                .unwrap_or_else(|| {
                    if entry.id.is_empty() {
                        "Untitled".into()
                    } else {
                        entry.id
                    }
                });
            let content = entry.content.and_then(|c| {
                c.body.map(|body| {
                    if c.content_type.to_string() == "text/plain" {
                        html_escape::encode_text(&body).into_owned()
                    } else {
                        body
                    }
                })
            });
            Item {
                source: label.trim().into(),
                title: title.trim().into(),
                url,
                published: entry.published.or(entry.updated).map(|d| d.timestamp()),
                excerpt: entry.summary.map(|t| t.content).or_else(|| content.clone()),
                content,
            }
        })
        .collect())
}

pub async fn fetch(source: &Source) -> Result<Vec<Item>> {
    fetch_with_timeout(source, Duration::from_secs(15)).await
}

async fn fetch_with_timeout(source: &Source, timeout: Duration) -> Result<Vec<Item>> {
    let client = reqwest::Client::builder()
        .user_agent("NewsTail/1.0")
        .timeout(timeout)
        .build()?;
    let mut response = client.get(&source.url).send().await?.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= 16 * 1024 * 1024,
            "feed exceeds 16 MiB"
        );
        bytes.extend_from_slice(&chunk);
    }
    let source = source.clone();
    tokio::task::spawn_blocking(move || parse(&source, &bytes)).await?
}

pub async fn fetch_all(sources: &[Source]) -> Vec<(Source, Result<Vec<Item>>)> {
    let mut tasks = JoinSet::new();
    let mut results: Vec<_> = sources
        .iter()
        .map(|_| Err(anyhow::anyhow!("feed task failed")))
        .collect();
    for (index, source) in sources.iter().cloned().enumerate() {
        tasks.spawn(async move { (index, fetch(&source).await) });
    }
    while let Some(result) = tasks.join_next().await {
        if let Ok((index, batch)) = result {
            results[index] = batch;
        }
    }
    sources.iter().cloned().zip(results).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn silent_server_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let source = Source {
            name: String::new(),
            url: format!("http://{}", listener.local_addr().unwrap()),
        };
        let error = fetch_with_timeout(&source, Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(error.downcast_ref::<reqwest::Error>().unwrap().is_timeout());
    }

    #[test]
    fn web_ids_distinguish_same_title_entries_without_links() {
        let source = Source {
            name: "Test".into(),
            url: "https://example.test/feed".into(),
        };
        for xml in [
            r#"<rss version="2.0"><channel>
 <item><title>News</title><guid isPermaLink="false">https://example.test/a</guid></item>
 <item><title>News</title><guid isPermaLink="false">http://example.test/b</guid></item>
 </channel></rss>"#,
            r#"<feed xmlns="http://www.w3.org/2005/Atom">
 <entry><title>News</title><id>https://example.test/a</id></entry>
 <entry><title>News</title><id>http://example.test/b</id></entry>
 </feed>"#,
        ] {
            let items = parse(&source, xml.as_bytes()).unwrap();
            assert_eq!(items[0].url.as_deref(), Some("https://example.test/a"));
            assert_eq!(items[1].url.as_deref(), Some("http://example.test/b"));
            assert_ne!(items[0].key(), items[1].key());
        }
    }
}
