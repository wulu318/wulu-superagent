//! Shadow-only reader. Never expose partial replay as a source for model prompts.
#![forbid(unsafe_code)]
pub mod sidecars;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{BufRead, Read},
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_LINE: u64 = 1024 * 1024;
const MAX_LINES: usize = 100_000;

// Missing fields use the legacy default. Explicit null is outside the TS schema
// and must not silently become a trusted value.
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, Serialize, Clone, Copy, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Layer {
    Core,
    #[default]
    Working,
    Knowledge,
    DiaryIndex,
}

#[derive(Deserialize, Serialize, Clone, Copy, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    #[default]
    Trusted,
    Untrusted,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Session,
    Tool,
    Manual,
    Import,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default, deserialize_with = "present")]
    session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default, deserialize_with = "present")]
    tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(default, deserialize_with = "present")]
    device_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Add,
    Update,
    Promote,
    Delete,
    Restore,
    Purge,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Event {
    #[serde(rename = "id")]
    _id: String,
    #[serde(rename = "type")]
    action: Action,
    memory_id: String,
    ts: i64,
    #[serde(default, deserialize_with = "present")]
    layer: Option<Layer>,
    #[serde(default, deserialize_with = "present")]
    target_layer: Option<Layer>,
    #[serde(default, deserialize_with = "present")]
    text: Option<String>,
    #[serde(default, deserialize_with = "present")]
    tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    trust: Option<Trust>,
    #[serde(default, deserialize_with = "present")]
    source: Option<Source>,
    #[serde(default, deserialize_with = "present")]
    reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    memory_id: String,
    text: String,
    layer: Layer,
    tags: Vec<String>,
    trust: Trust,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Source>,
    created_at: i64,
    updated_at: i64,
    revision: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    deleted_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delete_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    purged: Option<bool>,
}

impl Record {
    // JS uses timestamp truthiness, including the epoch-zero edge case.
    fn deleted(&self) -> bool {
        self.deleted_at.unwrap_or(0) != 0
    }
    fn active(&self) -> bool {
        !self.deleted() && self.purged != Some(true)
    }
}

#[derive(Serialize)]
pub struct Issue {
    line: usize,
    code: &'static str,
}

pub struct Report {
    records: Vec<Record>,
    events: usize,
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn records_for_comparison(&self) -> &[Record] {
        &self.records
    }

    pub fn summary(&self) -> serde_json::Value {
        let mut layers = [0usize; 4];
        for rec in self.records.iter().filter(|r| r.active()) {
            layers[match rec.layer {
                Layer::Core => 0,
                Layer::Working => 1,
                Layer::Knowledge => 2,
                Layer::DiaryIndex => 3,
            }] += 1;
        }
        serde_json::json!({
            "complete":self.issues.is_empty(),"issues":self.issues,
            "layers":{"core":layers[0],"working":layers[1],"knowledge":layers[2],"diary-index":layers[3]},
            "stats":{
               "events":self.events,"active":layers.iter().sum::<usize>(),
               "deleted":self.records.iter().filter(|r|r.deleted()).count(),
               "quarantined":self.records.iter().filter(|r|!r.deleted() && r.trust==Trust::Untrusted).count()
            }
        })
    }

    /// Event-store search only. No partial results or untrusted records.
    pub fn search(
        &self,
        query: &str,
        tags: &[&str],
        limit: usize,
    ) -> Result<Vec<&Record>, &'static str> {
        if !self.issues.is_empty() {
            return Err("incomplete");
        }
        let needle = query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let wanted: Vec<_> = tags.iter().map(|s| s.to_lowercase()).collect();
        let mut found: Vec<_> = self
            .records
            .iter()
            .filter(|r| r.active() && r.trust == Trust::Trusted)
            .filter(|r| {
                wanted
                    .iter()
                    .all(|t| r.tags.iter().any(|x| x.to_lowercase() == *t))
            })
            .filter(|r| needle.is_empty() || r.text.to_lowercase().contains(&needle))
            .collect();
        found.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
        found.truncate(limit);
        Ok(found)
    }
}

fn fold(mut events: Vec<Event>) -> Vec<Record> {
    // Stable order matters when writes share the same millisecond.
    events.sort_by_key(|e| e.ts);
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut records: Vec<Record> = Vec::new();
    for e in events {
        let Some(&i) = positions.get(&e.memory_id) else {
            if matches!(e.action, Action::Add) {
                positions.insert(e.memory_id.clone(), records.len());
                records.push(Record {
                    memory_id: e.memory_id,
                    text: e.text.unwrap_or_default(),
                    layer: e.layer.unwrap_or_default(),
                    tags: e.tags.unwrap_or_default(),
                    trust: e.trust.unwrap_or_default(),
                    source: e.source,
                    created_at: e.ts,
                    updated_at: e.ts,
                    revision: 1,
                    deleted_at: None,
                    delete_reason: None,
                    purged: None,
                });
            }
            continue;
        };
        let r = &mut records[i];
        match e.action {
            Action::Add => continue,
            Action::Update => {
                if let Some(v) = e.text {
                    r.text = v
                }
                if let Some(v) = e.tags {
                    r.tags = v
                }
                if let Some(v) = e.trust {
                    r.trust = v
                }
                if let Some(v) = e.layer {
                    r.layer = v
                }
                if e.source.is_some() {
                    r.source = e.source
                }
            }
            Action::Promote => match e.target_layer {
                Some(v) => r.layer = v,
                None => continue,
            },
            Action::Delete => {
                r.deleted_at = Some(e.ts);
                r.delete_reason = e.reason
            }
            Action::Restore => {
                r.deleted_at = None;
                r.delete_reason = None
            }
            Action::Purge => {
                r.purged = Some(true);
                r.text = String::new()
            }
        }
        r.updated_at = e.ts;
        r.revision += 1;
    }
    records
}

pub fn read(mut input: impl BufRead) -> Result<Report, &'static str> {
    let mut bytes = Vec::new();
    let mut total = 0;
    let mut events = Vec::new();
    let mut issues = Vec::new();
    for line in 1.. {
        bytes.clear();
        let n = input
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut bytes)
            .map_err(|_| "input_error")? as u64;
        if n == 0 {
            break;
        }
        total += n;
        if n > MAX_LINE || total > MAX_BYTES || line > MAX_LINES {
            return Err("input_limit");
        }
        let Ok(s) = std::str::from_utf8(&bytes) else {
            issues.push(Issue {
                line,
                code: "invalid_utf8",
            });
            continue;
        };
        let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if s.is_empty() {
            continue;
        }
        let code = match serde_json::from_str::<Event>(s) {
            Ok(e) if e.ts.unsigned_abs() > 9_007_199_254_740_991 => "unsafe_timestamp",
            Ok(e) if e.memory_id.is_empty() => "empty_memory_id",
            Ok(e) => {
                events.push(e);
                continue;
            }
            // Some enum decoding errors are classified as syntax errors even
            // for valid JSON (e.g. a null trust). Recheck only rejected lines.
            Err(_) if serde_json::from_str::<serde_json::Value>(s).is_ok() => "unsupported_schema",
            Err(_) => "invalid_json",
        };
        issues.push(Issue { line, code });
    }
    Ok(Report {
        events: events.len(),
        records: fold(events),
        issues,
    })
}
