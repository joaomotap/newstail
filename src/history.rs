use crate::{config::Source, feed::Item};
use anyhow::Result;
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
struct Entry {
    item: Item,
    date: i64,
}

fn latest(mut entries: Vec<Entry>) -> Vec<Entry> {
    // Keep the first copy even if a later source reports a newer date.
    let mut seen = HashSet::new();
    entries.retain(|e| seen.insert(e.item.key()));
    entries.sort_by_key(|e| std::cmp::Reverse(e.date));
    entries.truncate(50);
    entries
}

#[derive(Default)]
struct SourceHistory {
    recent: Vec<Entry>,
    undated: HashMap<String, i64>,
}
impl SourceHistory {
    fn merge(&mut self, items: Vec<Item>, arrival: i64) {
        let mut entries = Vec::new();
        let mut undated = HashMap::new();
        for item in items {
            let date = item.published.unwrap_or_else(|| {
                let key = item.key();
                let date = self.undated.get(&key).copied().unwrap_or(arrival);
                undated.insert(key, date);
                date
            });
            entries.push(Entry { item, date });
        }
        entries.append(&mut self.recent);
        self.recent = latest(entries);
        // Also remember dates for undated entries still in the feed beyond the limit.
        for e in &self.recent {
            if e.item.published.is_none() {
                undated.insert(e.item.key(), e.date);
            }
        }
        self.undated = undated;
    }
}

#[derive(Default)]
pub struct History {
    sources: HashMap<String, SourceHistory>,
    errors: Vec<String>,
}
impl History {
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
    pub fn update(&mut self, batches: Vec<(Source, Result<Vec<Item>>)>, now: i64) -> Vec<Item> {
        self.errors.clear();
        let mut previous = std::mem::take(&mut self.sources);
        let mut merged = Vec::new();
        for (source, result) in batches {
            let mut history = previous.remove(&source.url);
            match result {
                Ok(items) => {
                    let arrival = if history.is_some() { now } else { i64::MIN };
                    history
                        .get_or_insert_with(SourceHistory::default)
                        .merge(items, arrival);
                }
                Err(error) => {
                    let label = if source.name.is_empty() {
                        &source.url
                    } else {
                        &source.name
                    };
                    self.errors.push(format!("{label}: {error}"));
                }
            }
            if let Some(history) = history {
                merged.extend(history.recent.iter().cloned());
                self.sources.insert(source.url, history);
            }
        }
        latest(merged).into_iter().rev().map(|e| e.item).collect()
    }
}
