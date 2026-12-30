use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};

use presence_core::{Agent, Context, Event, EventKind};
use presence_link::News;

use crate::payload::Payload;
use crate::place::Place;
use crate::translate::translate;
use crate::{agent_named, place, title};

/// Turns what an agent tells its hook into news for the helper, or `None` when
/// it does not concern the card. Finding a title means opening the record of
/// the session, so that happens only if `titles` are shown.
pub fn read(agent: &str, input: impl Read, at: u64, titles: bool) -> Option<News> {
    let agent = agent_named(agent)?;
    // The input is read even if it goes unused, so the agent can finish
    // writing it.
    let payload: Payload = serde_json::from_reader(input).ok()?;
    // Grok Build also runs Claude Code's hooks. It is not Claude.
    if env::var_os("GROK_HOOK_EVENT").is_some() {
        return None;
    }
    let kind = translate(&payload)?;
    let event = Event {
        agent,
        session: payload.session_id.clone()?,
        at,
        context: context(agent, &payload, &kind, titles),
        kind,
    };
    Some(News {
        event,
        record: payload
            .transcript_path
            .filter(|_| payload.agent_id.is_none()),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

fn context(agent: Agent, payload: &Payload, kind: &EventKind, titles: bool) -> Context {
    // A subagent can use another model or folder than the session it is in.
    if payload.agent_id.is_some() || *kind == EventKind::SessionEnded {
        return Context::default();
    }
    let opened = env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from);
    let place = payload.cwd.as_deref().map(|cwd| {
        let opened = opened.as_deref().filter(|_| agent == Agent::Claude);
        find_place(Path::new(cwd), opened)
    });
    let place = place.unwrap_or_default();
    Context {
        model: payload.model.clone(),
        project: place.project,
        title: titles.then(|| session_title(payload)).flatten(),
        branch: place.branch,
    }
}

/// Where a session is at work. `opened` is the folder it was opened in.
pub fn find_place(cwd: &Path, opened: Option<&Path>) -> Place {
    place::find(cwd, opened, env::home_dir().as_deref())
}

fn session_title(payload: &Payload) -> Option<String> {
    let transcript = Path::new(payload.transcript_path.as_deref()?);
    title::claude(transcript).or_else(|| {
        let title = payload.session_title.clone()?;
        title::unless_from_prompt(title, transcript)
    })
}
