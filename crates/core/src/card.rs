use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::config::Allowed;
use crate::model::pretty_model;
use crate::template::{Values, render};
use crate::{Activity, Agent, Behaviour, Config, Mode, Session, Sessions};

/// Discord rejects longer text. Counted in UTF-16 units to be on the safe
/// side, because most emoji take two.
const MAX_TEXT: usize = 128;
/// From this many busy sessions, the card says you are juggling.
const JUGGLING: usize = 3;

/// What the computer can tell about you. Everything is optional: without any
/// signals the card still shows what the agents are doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signals {
    /// The agent whose window is in front.
    pub active: Option<Agent>,
    /// When you last pressed a key, while you are typing in that window.
    pub typed_at: Option<u64>,
    pub voice: Option<Voice>,
    /// Time since you last touched the keyboard or mouse.
    pub idle_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    pub agent: Agent,
    /// The agent is speaking back, so this is a conversation, not dictation.
    pub conversation: bool,
}

/// One Discord card, ready to send.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// The agent the card leads with.
    pub agent: Agent,
    pub name: String,
    pub details: Option<String>,
    pub state: Option<String>,
    /// A web link.
    pub large_image: String,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    /// Unix time in milliseconds.
    pub started_at: Option<u64>,
    /// Discord shows it to everyone but the person whose card it is.
    pub button: Option<Button>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    /// Discord takes up to 32 characters.
    pub label: String,
    pub link: String,
}

impl Button {
    /// Tells others where the card comes from.
    pub fn get_your_own() -> Self {
        Button {
            label: "Get your own Claude Code status".to_owned(),
            link: "https://github.com/kingslayerrq/agent-presence".to_owned(),
        }
    }
}

struct Seen<'a> {
    session: &'a Session,
    allowed: Allowed,
    /// The session you are most likely using in the window in front.
    in_hand: bool,
    busy: bool,
}

/// Works out what to show. `None` means the card should be cleared.
///
/// Discord shows one card per app, so there is never more than one.
pub fn card(sessions: &Sessions, signals: &Signals, config: &Config, now: u64) -> Option<Card> {
    let seen = visible(sessions, signals, config, now);
    let mut all: Vec<&Seen> = seen.iter().collect();
    let subject = match config.mode {
        Mode::Focused | Mode::Combined => lead(&all),
        Mode::Rotate => {
            all.sort_by_key(|s| (s.session.started_at, s.session.agent, &s.session.id));
            let step = now / (config.rotate_every_secs.max(1) * 1000);
            let turn = (step as usize).checked_rem(all.len());
            turn.map(|i| all[i])
        }
    }?;
    let group = match config.mode {
        Mode::Combined => all,
        Mode::Focused | Mode::Rotate => vec![subject],
    };
    Some(describe(subject, &group, signals, config, now))
}

fn visible<'a>(
    sessions: &'a Sessions,
    signals: &Signals,
    config: &Config,
    now: u64,
) -> Vec<Seen<'a>> {
    let mut seen: Vec<Seen> = sessions
        .iter()
        .filter_map(|session| {
            Some(Seen {
                session,
                allowed: config.allowed(&session.context)?,
                in_hand: false,
                busy: session.is_busy(now),
            })
        })
        .collect();

    // Windows says which app is in front, not which session is open in it.
    // The one you prompted last is the best guess.
    let using = signals.voice.as_ref().map(|v| v.agent).or(signals.active);
    if let Some(latest) = seen
        .iter_mut()
        .filter(|s| Some(s.session.agent) == using)
        .max_by_key(|s| (s.session.last_prompt_at, s.session.started_at))
    {
        latest.in_hand = true;
    }

    let here = is_here(signals, config);
    seen.retain(|s| {
        let quiet_for = now.saturating_sub(s.session.last_event_at);
        s.busy || (s.in_hand && here) || quiet_for < config.hide_after_secs * 1000
    });
    seen
}

fn is_here(signals: &Signals, config: &Config) -> bool {
    signals.voice.is_some() || signals.idle_ms < config.away_after_secs * 1000
}

/// Ordered by when you last prompted, not by the last event, so that two busy
/// sessions do not keep swapping places.
fn lead<'a, 'b>(group: &[&'b Seen<'a>]) -> Option<&'b Seen<'a>> {
    group.iter().copied().max_by_key(|s| {
        (
            s.in_hand,
            s.busy,
            s.session.last_prompt_at,
            s.session.started_at,
            &s.session.id,
        )
    })
}

fn describe(lead: &Seen, group: &[&Seen], signals: &Signals, config: &Config, now: u64) -> Card {
    let agent = lead.session.agent;
    let activity = shown_activity(lead, signals, config, now);
    let others: Vec<&Seen> = group
        .iter()
        .copied()
        .filter(|s| !std::ptr::eq(*s, lead))
        .collect();
    let agents: BTreeSet<Agent> = group.iter().map(|s| s.session.agent).collect();
    let busy = group.iter().filter(|s| s.busy).count();

    let mut values = Values::new();
    values.set("agent", agent.name());
    values.set("nickname", agent.nickname());
    values.set("busy", busy.to_string());
    values.set("subagents", counted_subagents(lead.session.subagents()));
    // Said once: "Directing 2 subagents" already says it.
    let directing = activity
        .as_ref()
        .is_some_and(|a| a.behaviour == Behaviour::Delegating);
    let subagents = lead.session.subagents();
    if subagents > 0 && config.show.subagents && !directing {
        values.set("working", format!("👥 {}", counted_subagents(subagents)));
    }
    if let Some(tokens) = lead.session.tokens.filter(|_| config.show.tokens) {
        values.set("tokens", pretty_tokens(tokens));
    }
    if let Some(model) = &lead.allowed.model {
        values.set("model", pretty_model(model));
    }
    for (name, value) in [
        ("project", &lead.allowed.project),
        ("title", &lead.allowed.title),
        ("branch", &lead.allowed.branch),
    ] {
        values.set(name, value.clone().unwrap_or_default());
    }
    if !others.is_empty() {
        values.set("others", others.len().to_string());
        let names: BTreeSet<_> = others.iter().map(|s| s.session.agent).collect();
        let names: Vec<_> = names.into_iter().map(Agent::name).collect();
        values.set("other_agents", names.join(", "));
    }
    if let Some(activity) = &activity {
        values.set("file", lead.allowed.file(activity).unwrap_or_default());
        values.set(
            "connector",
            lead.allowed.connector(activity).unwrap_or("a connector"),
        );
    }
    let doing = activity
        .as_ref()
        .map_or("Using {nickname}", |a| config.text(a.behaviour));
    let doing = render(doing, &values);
    // The badge still says which step it is.
    let summary = lead.session.summary().filter(|_| {
        let working = activity.as_ref().is_some_and(|a| a.behaviour.is_work());
        lead.allowed.summary && working
    });
    let activity_text = summary.map_or_else(|| doing.clone(), str::to_owned);
    values.set("activity", activity_text);

    let juggling = busy >= JUGGLING && config.enabled(Behaviour::Juggling);
    let state = if juggling {
        config.text(Behaviour::Juggling)
    } else if agents.len() == 1 {
        &config.lines.state
    } else {
        &config.lines.state_with_others
    };

    Card {
        agent,
        name: card_name(agent, &agents),
        details: clean(&render(&config.lines.details, &values)),
        state: clean(&render(state, &values)),
        large_image: config.picture(agent),
        large_text: clean(&render(&config.lines.hover, &values)),
        small_image: activity.as_ref().map(|a| a.behaviour.badge()),
        small_text: activity.and_then(|_| clean(&doing)),
        started_at: config.show.timer.then_some(lead.session.started_at),
        button: config.show.button.then(Button::get_your_own),
    }
}

fn card_name(lead: Agent, agents: &BTreeSet<Agent>) -> String {
    let mut others = agents.iter().filter(|a| **a != lead);
    match (others.next(), others.next()) {
        (None, _) => lead.name().to_owned(),
        (Some(other), None) => format!("{} & {}", lead.name(), other.name()),
        _ => "Coding agents".to_owned(),
    }
}

/// What you are doing comes before what the agent is doing. Behaviours that
/// are switched off give way to the next best description.
fn shown_activity(seen: &Seen, signals: &Signals, config: &Config, now: u64) -> Option<Activity> {
    let doing = seen.session.activity(now);
    let here = is_here(signals, config);
    let mut candidates: Vec<Activity> = Vec::new();

    if seen.in_hand
        && let Some(voice) = &signals.voice
    {
        candidates.push(if voice.conversation {
            Behaviour::Talking.into()
        } else {
            Behaviour::Dictating.into()
        });
    }
    if doing.behaviour.waits_for_you() {
        candidates.push(doing.clone());
    }
    // The key that sent the prompt was the last one of that prompt.
    let typed_since = |sent: u64| signals.typed_at.is_some_and(|key| key > sent);
    if seen.in_hand && typed_since(seen.session.last_prompt_at) {
        candidates.push(Behaviour::Prompting.into());
    }
    if seen.busy && !here {
        candidates.push(Behaviour::Away.into());
    }
    if seen.in_hand && here && doing.behaviour == Behaviour::Finished {
        candidates.push(Behaviour::ReadingReply.into());
    }
    candidates.push(doing);

    candidates.into_iter().find_map(|candidate| {
        if config.enabled(candidate.behaviour) {
            return Some(candidate);
        }
        std::iter::successors(candidate.behaviour.fallback(), |b| b.fallback())
            .find(|b| config.enabled(*b))
            .map(Activity::from)
    })
}

fn counted_subagents(count: usize) -> String {
    match count {
        0 => "subagents".to_owned(),
        1 => "1 subagent".to_owned(),
        n => format!("{n} subagents"),
    }
}

fn pretty_tokens(tokens: u64) -> String {
    match tokens {
        0..1_000 => format!("{tokens} tokens"),
        1_000..999_500 => format!("{}k tokens", (tokens + 500) / 1_000),
        _ => format!("{:.1}M tokens", tokens as f64 / 1e6),
    }
}

/// Makes text safe to send: one line, not too long, and `None` rather than
/// the empty or one-character text Discord rejects.
fn clean(text: &str) -> Option<String> {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    // When the first part of a line has nothing to say, the next one starts it.
    let mut line = line.trim_start_matches("· ").to_owned();
    let length = |s: &str| s.encode_utf16().count();
    if length(&line) > MAX_TEXT {
        while length(&line) > MAX_TEXT - 1 {
            line.pop();
        }
        line.truncate(line.trim_end().len());
        line.push('…');
    }
    (length(&line) >= 2).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_rounded_for_reading() {
        for (tokens, text) in [
            (950, "950 tokens"),
            (48_321, "48k tokens"),
            (999_499, "999k tokens"),
            (999_500, "1.0M tokens"),
            (1_282_262, "1.3M tokens"),
        ] {
            assert_eq!(pretty_tokens(tokens), text);
        }
    }
}
