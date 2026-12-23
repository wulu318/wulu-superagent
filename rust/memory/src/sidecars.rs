//! Pure parsing of caller-supplied files relative to memory/. Never open paths.
use std::collections::BTreeMap;

fn dated_file(name: &str) -> Option<&str> {
    let d = name.strip_suffix(".md")?;
    (d.len() == 10
        && d.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        }))
    .then_some(d)
}

pub fn diaries(files: &BTreeMap<String, String>) -> Vec<(&str, &str)> {
    files
        .iter()
        .rev()
        .filter_map(|(name, text)| Some((dated_file(name)?, text.as_str())))
        .collect()
}

/// Returns the legacy target date, short ID and raw trimmed block, including header.
/// Do not invent an identity if the original would use a random UUID.
pub fn pending<'a>(
    files: &'a BTreeMap<String, String>,
    today: &str,
) -> Result<Vec<(&'a str, &'a str, &'a str)>, &'static str> {
    let mut out = Vec::new();
    for (name, text) in files {
        let Some(day) = name.strip_prefix("future/").and_then(dated_file) else {
            continue;
        };
        if day > today {
            continue;
        }
        let marker = "#### Message ";
        let mut start = None;
        let mut offset = 0;
        for line in text.split_inclusive(['\r', '\n', '\u{2028}', '\u{2029}']) {
            if line.starts_with(marker) {
                if let Some(i) = start {
                    out.push(block(day, &text[i..offset])?)
                }
                start = Some(offset + marker.len());
            }
            offset += line.len()
        }
        if let Some(i) = start {
            out.push(block(day, &text[i..])?)
        }
    }
    Ok(out)
}

fn block<'a>(date: &'a str, raw: &'a str) -> Result<(&'a str, &'a str, &'a str), &'static str> {
    let n = raw
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if n == 0 {
        return Err("missing_message_id");
    }
    Ok((date, &raw[..n], raw.trim()))
}
