use std::env;
use std::io::Read;
use std::path::{Path, PathBuf};

use presence_core::{Agent, Context, Event, EventKind};
use presence_link::News;

use crate::payload::Payload;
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
    if agent == Agent::Codex
        && let (Some(cwd), Some(codex)) = (&payload.cwd, codex_folder())
        && place::is_codex_memory_job(Path::new(cwd), &codex)
    {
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
    let home = env::home_dir();
    let opened = env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from);
    let place = payload.cwd.as_deref().map(|cwd| {
        let opened = opened.as_deref().filter(|_| agent == Agent::Claude);
        place::find(Path::new(cwd), opened, home.as_deref())
    });
    let place = place.unwrap_or_default();
    Context {
        model: payload.model.clone(),
        project: place.project,
        title: titles.then(|| session_title(agent, payload)).flatten(),
        branch: place.branch,
    }
}

fn codex_folder() -> Option<PathBuf> {
    env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".codex")))
}

fn session_title(agent: Agent, payload: &Payload) -> Option<String> {
    let transcript = Path::new(payload.transcript_path.as_deref()?);
    if agent == Agent::Codex {
        let index = codex_folder()?.join("session_index.jsonl");
        return title::codex(&index, payload.session_id.as_deref()?, transcript);
    }
    title::claude(transcript).or_else(|| {
        let title = payload.session_title.clone()?;
        title::unless_from_prompt(title, transcript)
    })
}
