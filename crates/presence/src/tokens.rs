//! Adds up tokens from the records agents keep of their own sessions. Those
//! files also hold prompts and replies. Only the counts are taken out.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use presence_core::Agent;
use serde::Deserialize;

/// The count of a reply can reach the file just after the hook runs.
const SECOND_LOOK: Duration = Duration::from_secs(2);
/// Codex repeats its running total after every reply, so the end is enough.
/// Its files can be hundreds of megabytes.
const CODEX_TAIL: u64 = 4 * 1024 * 1024;

type Key = (Agent, String);

pub enum Request {
    /// Something happened in this session. The path is known from its first
    /// event on.
    Look(Key, Option<PathBuf>),
    Forget(Key),
}

/// Reads on a thread of its own, because a first look at a long session can
/// take a moment.
pub fn start(found: impl Fn(Agent, &str, u64) + Send + 'static) -> mpsc::Sender<Request> {
    let (sender, requests) = mpsc::channel();
    std::thread::spawn(move || {
        let mut sessions: HashMap<Key, Session> = HashMap::new();
        let mut again: Vec<Key> = Vec::new();
        loop {
            let request = if again.is_empty() {
                requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                requests.recv_timeout(SECOND_LOOK)
            };
            let look = match request {
                Ok(Request::Look(key, path)) => {
                    if let Some(path) = path {
                        let known = sessions.entry(key.clone());
                        let session = known.or_insert_with(|| Session::new(key.0, path.clone()));
                        if session.record != path {
                            *session = Session::new(key.0, path);
                        }
                    }
                    if !again.contains(&key) {
                        again.push(key.clone());
                    }
                    vec![key]
                }
                Ok(Request::Forget(key)) => {
                    sessions.remove(&key);
                    vec![]
                }
                Err(RecvTimeoutError::Timeout) => std::mem::take(&mut again),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for key in look {
                if let Some(tokens) = sessions.get_mut(&key).and_then(Session::tokens) {
                    found(key.0, &key.1, tokens);
                }
            }
        }
    });
    sender
}

struct Session {
    agent: Agent,
    record: PathBuf,
    files: HashMap<PathBuf, Counted>,
}

impl Session {
    fn new(agent: Agent, record: PathBuf) -> Self {
        Session {
            agent,
            record,
            files: HashMap::new(),
        }
    }

    /// `None` until something has been counted.
    fn tokens(&mut self) -> Option<u64> {
        let mut paths = vec![self.record.clone()];
        if self.agent == Agent::Claude {
            // Claude Code gives each subagent a file of its own.
            find_records(
                &self.record.with_extension("").join("subagents"),
                &mut paths,
            );
        }
        for path in paths {
            let counted = self.files.entry(path.clone()).or_default();
            // An unreadable file keeps the count it had.
            let _ = counted.catch_up(&path, self.agent);
        }
        let total = self.files.values().map(Counted::total).sum();
        (total > 0).then_some(total)
    }
}

fn find_records(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            find_records(&path, found);
        } else if path.extension().is_some_and(|kind| kind == "jsonl") {
            found.push(path);
        }
    }
}

/// What has been counted in one file, and how far.
#[derive(Default)]
struct Counted {
    read_to: u64,
    /// Claude Code writes one reply as several lines, each with the count of
    /// the whole reply, so they are kept by reply.
    replies: HashMap<String, u64>,
    running_total: u64,
}

impl Counted {
    fn total(&self) -> u64 {
        self.running_total + self.replies.values().sum::<u64>()
    }

    fn catch_up(&mut self, path: &Path, agent: Agent) -> std::io::Result<()> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        if length < self.read_to {
            *self = Counted::default();
        }
        if self.read_to == 0 && agent == Agent::Codex {
            self.read_to = length.saturating_sub(CODEX_TAIL);
        }
        file.seek(SeekFrom::Start(self.read_to))?;
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                // The agent is still writing this line.
                return Ok(());
            }
            self.read_to += read as u64;
            match agent {
                Agent::Codex => self.count_codex(&line),
                _ => self.count_claude(&line),
            }
        }
    }

    fn count_claude(&mut self, line: &[u8]) {
        #[derive(Deserialize)]
        struct Line {
            message: Reply,
        }
        #[derive(Deserialize)]
        struct Reply {
            id: String,
            usage: Usage,
        }
        #[derive(Deserialize)]
        #[serde(default)]
        #[derive(Default)]
        struct Usage {
            input_tokens: u64,
            cache_creation_input_tokens: u64,
            output_tokens: u64,
        }
        if !contains(line, b"\"output_tokens\"") {
            return;
        }
        if let Ok(Line { message }) = serde_json::from_slice(line) {
            let used = message.usage;
            let tokens = used.input_tokens + used.cache_creation_input_tokens + used.output_tokens;
            self.replies.insert(message.id, tokens);
        }
    }

    fn count_codex(&mut self, line: &[u8]) {
        #[derive(Deserialize)]
        struct Line {
            payload: Payload,
        }
        #[derive(Deserialize)]
        struct Payload {
            r#type: String,
            info: Option<Info>,
        }
        #[derive(Deserialize)]
        struct Info {
            total_token_usage: Usage,
        }
        #[derive(Deserialize)]
        struct Usage {
            input_tokens: u64,
            #[serde(default)]
            cached_input_tokens: u64,
            output_tokens: u64,
        }
        if !contains(line, b"\"token_count\"") {
            return;
        }
        if let Ok(Line { payload }) = serde_json::from_slice(line)
            && payload.r#type == "token_count"
            && let Some(info) = payload.info
        {
            let used = info.total_token_usage;
            let fresh = used.input_tokens.saturating_sub(used.cached_input_tokens);
            self.running_total = fresh + used.output_tokens;
        }
    }
}

/// Far quicker than reading every line as JSON.
fn contains(line: &[u8], words: &[u8]) -> bool {
    line.windows(words.len()).any(|part| part == words)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;

    use super::*;

    fn folder(test: &str) -> PathBuf {
        let name = format!("agent-presence-tokens-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn add(path: &Path, text: &str) {
        let open = File::options().create(true).append(true).open(path);
        open.unwrap().write_all(text.as_bytes()).unwrap();
    }

    fn reply(id: &str, output: u64) -> String {
        let usage = json!({
            "input_tokens": 10, "cache_creation_input_tokens": 100,
            "cache_read_input_tokens": 90_000, "output_tokens": output,
        });
        format!("{}\n", json!({ "message": { "id": id, "usage": usage } }))
    }

    #[test]
    fn claude_replies_count_once_and_subagents_count_too() {
        let folder = folder("claude");
        let record = folder.join("s.jsonl");
        let mut session = Session::new(Agent::Claude, record.clone());
        assert_eq!(session.tokens(), None, "no file yet");
        add(
            &record,
            "{\"type\":\"user\",\"message\":{\"content\":\"output_tokens\"}}\n",
        );
        assert_eq!(session.tokens(), None, "nothing counted yet");

        add(&record, &(reply("a", 5) + &reply("a", 5) + &reply("b", 1)));
        assert_eq!(session.tokens(), Some(115 + 111));

        let half = reply("c", 0);
        add(&record, &half[..20]);
        assert_eq!(session.tokens(), Some(226), "half a line waits");
        add(&record, &half[20..]);
        assert_eq!(session.tokens(), Some(336));

        let helpers = folder.join("s").join("subagents").join("deep");
        std::fs::create_dir_all(&helpers).unwrap();
        add(&helpers.join("agent-1.jsonl"), &reply("d", 0));
        assert_eq!(session.tokens(), Some(446));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn codex_total_comes_from_the_end_of_a_large_file() {
        let folder = folder("codex");
        let record = folder.join("rollout.jsonl");
        let count = |input: u64| {
            let used =
                json!({ "input_tokens": input, "cached_input_tokens": 1_000, "output_tokens": 7 });
            let info = json!({ "total_token_usage": used });
            let payload = json!({ "type": "token_count", "info": info });
            format!("{}\n", json!({ "type": "event_msg", "payload": payload }))
        };
        add(&record, &count(2_000));
        let filler = format!("{{\"payload\":\"{}\"}}\n", "x".repeat(1024 * 1024));
        add(&record, &filler.repeat(5));
        add(&record, &count(9_000));
        let nothing = json!({ "payload": { "type": "token_count", "info": null } });
        add(&record, &format!("{nothing}\n"));
        let mut session = Session::new(Agent::Codex, record.clone());
        assert_eq!(session.tokens(), Some(8_007));
        add(&record, &count(9_500));
        assert_eq!(session.tokens(), Some(8_507));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_late_count_is_found_without_another_event() {
        let folder = folder("late");
        let record = folder.join("s.jsonl");
        let (sender, found) = mpsc::channel();
        let requests = start(move |_, session, tokens| {
            let _ = sender.send((session.to_owned(), tokens));
        });
        let key = (Agent::Claude, "s".to_owned());
        requests
            .send(Request::Look(key, Some(record.clone())))
            .unwrap();
        assert!(found.recv_timeout(Duration::from_millis(300)).is_err());
        add(&record, &reply("a", 0));
        let late = found.recv_timeout(Duration::from_secs(5));
        assert_eq!(late, Ok(("s".to_owned(), 110)));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
