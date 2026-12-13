use crate::feed::Item;
use scraper::{ElementRef, Html};
use serde_json::Value;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;
use url::Url;

pub(crate) fn browser_url(item: &Item) -> Option<Url> {
    let url = Url::parse(item.url.as_deref()?).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url)
}

pub(crate) fn initial(item: &Item) -> (&'static str, String, bool) {
    if let Some(text) = item.content.as_deref().and_then(fragment) {
        return ("From the feed", text, false);
    }
    let loading = browser_url(item).is_some();
    if let Some(text) = item.excerpt.as_deref().and_then(fragment) {
        return ("Feed excerpt", text, loading);
    }
    let message = if loading {
        "Article text is unavailable. Press o to open it in your browser."
    } else {
        "This entry has no article text or browser link."
    };
    ("", message.into(), loading)
}

pub async fn read(item: &Item) -> String {
    let (_, fallback, loading) = initial(item);
    if loading {
        let body = publisher_text(item).await;
        if !body.is_empty() {
            return body;
        }
    }
    fallback
}

/// For a pending reader request, empty text signals that the existing
/// excerpt and scroll position should be retained.
pub async fn publisher_text(item: &Item) -> String {
    let Some(url) = browser_url(item) else {
        return String::new();
    };
    publisher(url).await.unwrap_or_default()
}

async fn publisher(url: Url) -> Option<String> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let client = reqwest::Client::builder()
        .read_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .build()
        .ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response.content_length().is_some_and(|n| n > LIMIT as u64)
    {
        return None;
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/html")
        .to_ascii_lowercase();
    let mut parts = content_type.split(';').map(str::trim);
    let plain = match parts.next()? {
        "text/plain" => true,
        "text/html" | "application/xhtml+xml" => false,
        _ => return None,
    };
    let encoding = parts
        .find_map(|part| part.strip_prefix("charset="))
        .and_then(|name| encoding_rs::Encoding::for_label(name.trim_matches('"').as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if chunk.len() > LIMIT - bytes.len() {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    let (source, _, errors) = encoding.decode(&bytes);
    if plain {
        return (!errors && !source.trim().is_empty()).then(|| source.into_owned());
    }
    extract(&source)
}

fn fragment(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if !input.contains(['<', '&']) {
        return Some(input.into());
    }
    render(Html::parse_fragment(input).root_element())
}

fn ignored(tag: &str) -> bool {
    matches!(
        tag,
        "aside"
            | "button"
            | "figcaption"
            | "footer"
            | "form"
            | "header"
            | "iframe"
            | "nav"
            | "noscript"
            | "script"
            | "style"
            | "svg"
            | "template"
    )
}

fn render(root: ElementRef<'_>) -> Option<String> {
    let mut paragraphs = Vec::new();
    let mut line = String::new();
    let mut finish = |s: &mut String| {
        let text = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            paragraphs.push(text);
        }
        s.clear();
    };
    // A None marker finishes a block after its children, without recursive calls.
    let mut stack = vec![Some(*root)];
    while let Some(next) = stack.pop() {
        let Some(node) = next else {
            finish(&mut line);
            continue;
        };
        if let Some(text) = node.value().as_text() {
            line.push_str(text);
            continue;
        }
        let Some(element) = node.value().as_element() else {
            continue;
        };
        let tag = element.name();
        if ignored(tag) {
            continue;
        }
        if matches!(
            tag,
            "br" | "article"
                | "blockquote"
                | "div"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "li"
                | "main"
                | "ol"
                | "p"
                | "pre"
                | "section"
                | "table"
                | "tr"
                | "ul"
        ) {
            finish(&mut line);
            stack.push(None);
        }
        stack.extend(node.children().rev().map(Some));
    }
    finish(&mut line);
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}

fn structured(value: &Value) -> Option<&str> {
    match value {
        Value::Array(values) => values.iter().find_map(structured),
        Value::Object(map) => map
            .get("articleBody")
            .and_then(Value::as_str)
            .or_else(|| map.get("@graph").and_then(structured)),
        _ => None,
    }
}

fn priority(node: ElementRef<'_>) -> Option<u8> {
    let el = node.value();
    if el.name() == "script"
        && node
            .attr("type")?
            .eq_ignore_ascii_case("application/ld+json")
    {
        return Some(0);
    }
    if node
        .attr("itemprop")
        .is_some_and(|s| s.eq_ignore_ascii_case("articlebody"))
        || el.classes().any(|c| {
            matches!(
                c.to_ascii_lowercase().as_str(),
                "article-body"
                    | "article-content"
                    | "entry-content"
                    | "post-content"
                    | "story-body"
                    | "story-content"
            )
        })
    {
        return Some(1);
    }
    if el.name() == "article" {
        return Some(2);
    }
    if el.name() == "main" || node.attr("role") == Some("main") {
        return Some(3);
    }
    None
}

fn extract(source: &str) -> Option<String> {
    extract_with(source, render)
}

fn extract_with(
    source: &str,
    mut render_candidate: impl FnMut(ElementRef<'_>) -> Option<String>,
) -> Option<String> {
    let document = Html::parse_document(source);
    let mut stack = vec![(document.root_element(), u8::MAX)];
    let mut best = None;
    let mut score = (u8::MAX, std::cmp::Reverse(0));
    while let Some((node, ancestor_rank)) = stack.pop() {
        let rank = priority(node).unwrap_or(u8::MAX);
        if !ignored(node.value().name()) {
            // An enclosing candidate already includes this subtree's text.
            // Only a higher priority can beat it. Each node therefore appears
            // in at most three rendered subtrees, regardless of nesting depth.
            let ceiling = ancestor_rank.min(rank);
            let children = node.child_elements().collect::<Vec<_>>();
            stack.extend(children.into_iter().rev().map(|child| (child, ceiling)));
        } else if rank != 0 {
            continue;
        }
        if rank >= ancestor_rank || rank > score.0 {
            continue;
        }
        let body = if rank == 0 {
            serde_json::from_str::<Value>(&node.text().collect::<String>())
                .ok()
                .and_then(|v| fragment(structured(&v)?))
        } else {
            render_candidate(node)
        };
        let Some(body) = body else {
            continue;
        };
        let length = body.graphemes(true).count();
        let candidate = (rank, std::cmp::Reverse(length));
        if (rank == 0 || length >= 80) && candidate < score {
            score = candidate;
            best = Some(body);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_candidates_render_once_per_priority() {
        let story = "publisher text ".repeat(10);
        let source = format!(
            "<main>Intro{}<div class='story-body'>{story}</div>{}</main>",
            "<article>".repeat(128),
            "</article>".repeat(128)
        );
        let mut renders = 0;
        let result = extract_with(&source, |node| {
            renders += 1;
            render(node)
        });
        assert_eq!(result.as_deref(), Some(story.trim()));
        assert_eq!(renders, 3);
    }
}
