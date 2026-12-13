use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, value};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use url::Url;

const DEFAULTS: &str = r#"refresh_seconds = 300
highlight_keywords = []

[[feeds]]
name = "BBC World"
url = "https://feeds.bbci.co.uk/news/world/rss.xml"

[[feeds]]
name = "NPR News"
url = "https://feeds.npr.org/1001/rss.xml"

[[feeds]]
name = "Slashdot"
url = "https://rss.slashdot.org/Slashdot/slashdotMain"

[[feeds]]
name = "Hacker News"
url = "https://news.ycombinator.com/rss"
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub refresh_seconds: u64,
    pub highlight_keywords: Vec<String>,
    pub feeds: Vec<Source>,
}

pub enum Edit {
    Init,
    Refresh(i64),
    AddKeyword(String),
    RemoveKeyword(String),
    Add { url: String, name: Option<String> },
    Remove(usize),
}

pub fn path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            env::home_dir()
                .expect("cannot locate home directory")
                .join(".config")
        })
        .join("newstail/config.toml")
}

fn read(path: &Path) -> Result<(DocumentMut, bool)> {
    match fs::read_to_string(path) {
        Ok(text) => Ok((text.parse()?, false)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((DEFAULTS.parse()?, true)),
        Err(e) => Err(e.into()),
    }
}

fn feed_url(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).context("invalid feed URL")?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.has_host(),
        "expected HTTP(S) feed URL"
    );
    Ok(url)
}

pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn phrase(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn settings(doc: &DocumentMut) -> Result<Settings> {
    let refresh_seconds = match doc.get("refresh_seconds") {
        None => 300,
        Some(item) => item
            .as_integer()
            .filter(|v| *v > 0)
            .context("refresh_seconds must be a positive integer")? as u64,
    };
    let mut highlight_keywords = Vec::new();
    if let Some(item) = doc.get("highlight_keywords") {
        for keyword in item
            .as_array()
            .context("expected highlight_keywords array")?
        {
            highlight_keywords.push(
                keyword
                    .as_str()
                    .context("expected string keyword")?
                    .to_owned(),
            );
        }
    }
    let mut feeds = Vec::new();
    let mut urls = HashSet::new();
    if let Some(item) = doc.get("feeds") {
        let mut push = |name: Option<&str>, raw: Option<&str>| -> Result<()> {
            let name = name
                .filter(|n| !n.trim().is_empty())
                .context("expected nonempty feed name")?;
            let url = raw.context("missing feed URL")?;
            ensure!(urls.insert(feed_url(url)?), "duplicate feed URL: {url}");
            feeds.push(Source {
                name: name.into(),
                url: url.into(),
            });
            Ok(())
        };
        if let Some(tables) = item.as_array_of_tables() {
            for t in tables {
                push(
                    t.get("name").and_then(Item::as_str),
                    t.get("url").and_then(Item::as_str),
                )?;
            }
        } else {
            for v in item.as_array().context("expected feeds array")? {
                let t = v.as_inline_table().context("expected feed table")?;
                push(
                    t.get("name").and_then(|v| v.as_str()),
                    t.get("url").and_then(|v| v.as_str()),
                )?;
            }
        }
    }
    Ok(Settings {
        refresh_seconds,
        highlight_keywords,
        feeds,
    })
}

pub fn load(path: &Path) -> Result<Settings> {
    read(path)
        .and_then(|(doc, _)| settings(&doc))
        .with_context(|| path.display().to_string())
}

pub fn apply(path: &Path, edit: Edit) -> Result<Settings> {
    edit_file(path, edit).with_context(|| path.display().to_string())
}

fn edit_file(path: &Path, edit: Edit) -> Result<Settings> {
    let (mut doc, missing) = read(path)?;
    let current = settings(&doc)?;
    match edit {
        Edit::Init if !missing => return Ok(current),
        Edit::Init => {}
        Edit::Refresh(seconds) => {
            let mut item = value(seconds);
            if let Some(old) = doc.get("refresh_seconds").and_then(Item::as_value) {
                *item.as_value_mut().unwrap().decor_mut() = old.decor().clone();
            }
            doc["refresh_seconds"] = item;
        }
        Edit::AddKeyword(ref raw) | Edit::RemoveKeyword(ref raw) => {
            let adding = matches!(edit, Edit::AddKeyword(_));
            let keyword = phrase(raw);
            let key = fold(&keyword);
            ensure!(
                !key.is_empty() && !keyword.chars().any(char::is_control),
                "expected a nonempty keyword without control characters"
            );
            let matches = |word: &str| fold(&phrase(word)) == key;
            if !doc.contains_key("highlight_keywords") {
                doc["highlight_keywords"] = value(Array::new());
            }
            let array = doc["highlight_keywords"]
                .as_array_mut()
                .context("expected highlight_keywords array")?;
            if adding {
                ensure!(
                    !current.highlight_keywords.iter().any(|k| matches(k)),
                    "keyword already exists: {keyword}"
                );
                array.push(keyword);
            } else {
                let before = array.len();
                array.retain(|v| !matches(v.as_str().unwrap_or_default()));
                ensure!(array.len() < before, "unknown keyword: {keyword}");
            }
        }
        Edit::Add { url, name } => {
            let parsed = feed_url(&url)?;
            let mut table = Table::new();
            table["name"] = value(name.unwrap_or_else(|| parsed.host_str().unwrap().into()));
            table["url"] = value(url);
            if !doc.contains_key("feeds") {
                doc["feeds"] = Item::ArrayOfTables(ArrayOfTables::new());
            }
            if let Some(array) = doc["feeds"].as_array_mut() {
                array.push(table.into_inline_table());
            } else {
                doc["feeds"].as_array_of_tables_mut().unwrap().push(table);
            }
        }
        Edit::Remove(number) => {
            ensure!(
                (1..=current.feeds.len()).contains(&number),
                "no feed numbered {number}"
            );
            if let Some(array) = doc["feeds"].as_array_mut() {
                array.remove(number - 1);
            } else {
                let tables = doc["feeds"].as_array_of_tables_mut().unwrap();
                tables.remove(number - 1);
                if tables.is_empty() {
                    doc["feeds"] = value(Array::new());
                }
            }
        }
    }
    let updated = settings(&doc)?;
    replace(path, |file| Ok(file.write_all(doc.to_string().as_bytes())?))?;
    Ok(updated)
}

fn replace(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let dir = path.parent().context("missing parent directory")?;
    fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    write(temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[test]
fn interrupted_write_preserves_original() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, DEFAULTS).unwrap();
    let result = replace(&path, |file| {
        file.write_all(b"partial")?;
        anyhow::bail!("interrupted")
    });
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), DEFAULTS);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
