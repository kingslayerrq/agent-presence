//! One small program with a few jobs.
//!
//! `hook <agent>` runs each time an agent does something. It must never slow
//! the agent down or fail in a way the agent notices, so it always ends
//! quietly and on time. `helper` is started by the hook, stays in the
//! background while agents run, and keeps the Discord card up to date.
//! `settings` opens the settings page, and `quit` stops the helper. The part of
//! the plugin that asks a model for summaries uses `summary wanted`, which
//! answers yes or no, and `summary show`.
#![windows_subsystem = "windows"]

mod engine;
mod helper;
mod install;
mod launch;
mod page;
mod settings;
mod tokens;

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, io, thread};

use presence_core::{Agent, EventKind};
use presence_link::{Message, Summary, pipe_name, send};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Agents allow the last hooks of a session very little time.
const HOOK_LIMIT: Duration = Duration::from_millis(800);
/// The first hook of the day also starts the helper. The agent does not wait
/// for it: that hook runs in the background.
const START_LIMIT: Duration = Duration::from_secs(4);
const CONNECT_LIMIT: Duration = Duration::from_millis(200);

fn main() {
    let at = now();
    let words: Vec<String> = env::args().skip(1).collect();
    match words.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["hook", agent] => hook(agent.to_owned(), at),
        ["helper"] => helper::run(),
        ["summary", "wanted"] => {
            if wants_summary(at) {
                println!("yes");
            }
        }
        ["summary", "show"] => {
            if let Some(Line { session, at, line }) = asked() {
                let agent = Agent::Claude;
                let summary = Summary {
                    agent,
                    session,
                    at,
                    line,
                };
                deliver(&Message::Summary(summary), false);
            }
        }
        ["settings"] => {
            deliver(&Message::OpenSettings, true);
        }
        ["quit"] => {
            deliver(&Message::Quit, false);
        }
        _ => {}
    }
}

#[derive(Deserialize)]
struct Workplace {
    /// Where the session is now, and where it was opened.
    cwd: PathBuf,
    root: PathBuf,
}

#[derive(Deserialize)]
struct Line {
    session: String,
    at: u64,
    line: String,
}

fn asked<T: DeserializeOwned>() -> Option<T> {
    serde_json::from_reader(io::stdin().lock()).ok()
}

fn wants_summary(now: u64) -> bool {
    asked().is_some_and(|Workplace { cwd, root }| {
        let place = presence_hook::find_place(&cwd, Some(&root));
        settings::wants_summary(&settings::folder(), place.project.as_deref(), now)
    })
}

fn hook(agent: String, at: u64) {
    let (progress, steps) = mpsc::channel();
    thread::spawn(move || {
        let titles = settings::shows_titles(&settings::folder());
        let Some(news) = presence_hook::read(&agent, io::stdin().lock(), at, titles) else {
            return;
        };
        // These two run while the agent waits, and there is nothing new to
        // show after them.
        let last = matches!(
            news.event.kind,
            EventKind::SessionEnded | EventKind::Interrupted
        );
        let message = Message::News(Box::new(news));
        if !deliver(&message, false) && !last {
            let _ = progress.send(());
            deliver(&message, true);
        }
    });
    if steps.recv_timeout(HOOK_LIMIT).is_ok() {
        let _ = steps.recv_timeout(START_LIMIT);
    }
    std::process::exit(0);
}

/// Hands a message to the helper, and says whether that worked.
fn deliver(message: &Message, start: bool) -> bool {
    let pipe = pipe();
    if send(&pipe, message, CONNECT_LIMIT).is_ok() {
        return true;
    }
    let folder = settings::folder();
    if !start || install::start_helper(&folder).is_err() {
        return false;
    }
    let end = std::time::Instant::now() + START_LIMIT;
    while std::time::Instant::now() < end {
        if send(&pipe, message, CONNECT_LIMIT).is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(25));
    }
    false
}

fn pipe() -> String {
    env::var("AGENT_PRESENCE_PIPE").unwrap_or_else(|_| pipe_name())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}
