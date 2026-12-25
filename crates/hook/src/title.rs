//! Finds the session's title. Titles can be plain copies of the first prompt,
//! and prompts must never be shown, so a title is only used after checking it
//! against the start of the conversation.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;

const TAIL: u64 = 64 * 1024;
const HEAD: u64 = 1024 * 1024;

/// Claude Code repeats the title throughout the transcript.
pub fn claude(transcript: &Path) -> Option<String> {
    let title = last_record(transcript, |record| {
        (record["type"] == "custom-title").then(|| record["customTitle"].as_str())?
    })?;
    unless_from_prompt(title, transcript)
}

/// Codex keeps thread names in an index. Its database also has a `title`, but
/// that is usually the first prompt word for word.
pub fn codex(index: &Path, session: &str, transcript: &Path) -> Option<String> {
    let title = last_record(index, |record| {
        (record["id"] == session).then(|| record["thread_name"].as_str())?
    })?;
    unless_from_prompt(title, transcript)
}

fn last_record(path: &Path, pick: impl Fn(&Value) -> Option<&str>) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .filter(|line| line.contains("itle\"") || line.contains("thread_name"))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|record| pick(&record).map(str::to_owned))
        .filter(|title| !title.trim().is_empty())
}

/// Drops the title if an early message was copied to make it, and also if there
/// is no message to compare it with.
pub fn unless_from_prompt(title: String, transcript: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(transcript)
        .ok()?
        .take(HEAD)
        .read_to_end(&mut bytes)
        .ok()?;
    let wanted = simplified(&title);
    let mut compared = false;
    for line in String::from_utf8_lossy(&bytes).lines() {
        if !line.contains("\"user\"") {
            continue;
        }
        let Ok(record) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(message) = [&record["message"], &record["payload"]]
            .into_iter()
            .find(|m| m["role"] == "user")
        else {
            continue;
        };
        let said = match &message["content"] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        if is_copy(&wanted, &said) {
            return None;
        }
        compared = true;
    }
    compared.then_some(title)
}

/// Titles often share a phrase with the prompt, which is fine. A copy starts
/// where a line starts, or makes up most of the line it is in.
fn is_copy(title: &str, message: &str) -> bool {
    let mut text = String::new();
    let mut line_starts = Vec::new();
    for line in message.lines().map(simplified).filter(|l| !l.is_empty()) {
        if !text.is_empty() {
            text.push(' ');
        }
        line_starts.push(text.len());
        text.push_str(&line);
    }
    text.match_indices(title).any(|(at, _)| {
        let next = line_starts.partition_point(|start| *start <= at);
        let start = line_starts[next - 1];
        let end = line_starts.get(next).copied().unwrap_or(text.len());
        at == start || title.len() * 2 >= end - start
    })
}

fn simplified(text: &str) -> String {
    let text = text.trim().trim_end_matches(['.', '…']);
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
