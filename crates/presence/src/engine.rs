use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use presence_core::{
    Agent, Behaviour, Card, Context, Event, EventKind, Sessions, Signals, card, classify_tool,
};
use presence_discord::{APPLICATION, Status, Wanted, activity};
use presence_link::Summary;
use serde::Serialize;
use tokio::sync::watch;

use crate::now;
use crate::settings::Settings;

/// Holds everything the helper knows, and decides what goes to Discord.
pub struct Engine {
    known: Mutex<Known>,
    wanted: watch::Sender<Option<Wanted>>,
    status: watch::Receiver<Status>,
    folder: PathBuf,
}

#[derive(Default)]
struct Known {
    settings: Settings,
    sessions: Sessions,
    signals: Signals,
    projects: BTreeSet<String>,
}

/// What the settings page shows.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub settings: Settings,
    pub card: Card,
    /// No agent is running, so the card is made up.
    pub example: bool,
    pub state: State,
    pub paused_until: Option<u64>,
    /// Project folders seen since the helper started, or that have a rule.
    pub projects: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "why")]
pub enum State {
    Off,
    Paused,
    NoAgents,
    NoDiscord,
    Shown,
    Problem(String),
}

impl Engine {
    pub fn new(
        settings: Settings,
        folder: PathBuf,
        wanted: watch::Sender<Option<Wanted>>,
        status: watch::Receiver<Status>,
    ) -> Self {
        let known = Known {
            settings,
            ..Known::default()
        };
        Engine {
            known: Mutex::new(known),
            wanted,
            status,
            folder,
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn settings(&self) -> Settings {
        self.known().settings.clone()
    }

    /// Everything but the sharing switch and the pause, which have their own
    /// ways in: a page that is a moment behind must not be able to flip them.
    pub fn change(&self, settings: Settings) -> Result<(), String> {
        self.set(|current| {
            *current = Settings {
                share: current.share,
                paused_until: current.paused_until,
                ..settings.tidy()
            }
        })
    }

    pub fn share(&self, on: bool) -> Result<(), String> {
        self.set(|current| current.share = on)
    }

    /// Takes effect at once, even if the file cannot be written.
    fn set(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        change(&mut self.known().settings);
        self.publish();
        self.settings()
            .save(&self.folder)
            .map_err(|why| format!("Your settings could not be saved: {why}"))
    }

    /// Zero minutes ends a pause.
    pub fn pause(&self, minutes: u64) -> Result<(), String> {
        let until = now().saturating_add(minutes.saturating_mul(60_000));
        self.set(|current| current.paused_until = until)
    }

    pub fn hear(&self, event: &Event) {
        let mut known = self.known();
        known.projects.extend(event.context.project.clone());
        known.sessions.apply(event);
    }

    pub fn look(&self, signals: Signals, now: u64) {
        let mut known = self.known();
        known.signals = signals;
        known.sessions.prune(now);
    }

    pub fn count(&self, agent: Agent, session: &str, tokens: u64) {
        self.known().sessions.set_tokens(agent, session, tokens);
    }

    pub fn summarize(&self, news: &Summary) {
        let sessions = &mut self.known().sessions;
        sessions.set_summary(news.agent, &news.session, news.at, &news.line);
    }

    /// Whether any session that has not ended said something since then.
    pub fn heard_since(&self, time: u64) -> bool {
        let known = self.known();
        known.sessions.iter().any(|s| s.last_event_at >= time)
    }

    pub fn publish(&self) {
        let next = self.known().wanted(now());
        self.wanted.send_if_modified(|wanted| {
            let changed = *wanted != next;
            *wanted = next;
            changed
        });
    }

    pub fn view(&self) -> View {
        let status = self.status.borrow().clone();
        self.known().view(status, now())
    }
}

impl Known {
    fn card(&self, now: u64) -> Option<Card> {
        card(&self.sessions, &self.signals, &self.settings.card, now)
    }

    /// The only way anything gets to Discord.
    fn wanted(&self, now: u64) -> Option<Wanted> {
        if !self.settings.share || now < self.settings.paused_until {
            return None;
        }
        let own = self.settings.application.clone();
        Some(Wanted {
            application: own.unwrap_or_else(|| APPLICATION.to_owned()),
            activity: activity(&self.card(now)?),
        })
    }

    fn view(&self, status: Status, now: u64) -> View {
        let card = self.card(now);
        let state = if !self.settings.share {
            State::Off
        } else if now < self.settings.paused_until {
            State::Paused
        } else if card.is_none() {
            State::NoAgents
        } else {
            match status {
                Status::Shown => State::Shown,
                Status::Problem(why) => State::Problem(why),
                Status::Off | Status::NotRunning => State::NoDiscord,
            }
        };
        let ruled = self.settings.card.projects.keys();
        View {
            settings: self.settings.clone(),
            example: card.is_none(),
            card: card.unwrap_or_else(|| self.example(now)),
            state,
            paused_until: Some(self.settings.paused_until).filter(|until| now < *until),
            projects: self.projects.iter().chain(ruled).cloned().collect(),
        }
    }

    /// Goes through the same steps as a real card, so that every setting can
    /// be tried out before any agent runs.
    fn example(&self, now: u64) -> Card {
        let started = now - now % 3_600_000;
        let edit = classify_tool("Edit", Some("main.rs"), None);
        let mut sessions = Sessions::default();
        for (agent, model, kind) in [
            (Agent::Claude, "claude-opus-5-6", EventKind::PromptSubmitted),
            (
                Agent::Claude,
                "claude-opus-5-6",
                EventKind::ToolStarted(edit),
            ),
        ] {
            sessions.apply(&Event {
                agent,
                session: "example".into(),
                at: started,
                kind,
                context: Context {
                    model: Some(model.into()),
                    project: Some("my-project".into()),
                    title: Some("Fix the login page".into()),
                    branch: Some("main".into()),
                },
            });
        }
        let subagent = EventKind::SubagentStarted("example".into());
        sessions.apply(&Event {
            agent: Agent::Claude,
            session: "example".into(),
            at: started,
            kind: subagent,
            context: Context::default(),
        });
        sessions.set_tokens(Agent::Claude, "example", 48_000);
        let line = "🔐 Fixing the login page";
        sessions.set_summary(Agent::Claude, "example", started, line);
        let front = Signals {
            active: Some(Agent::Claude),
            ..Signals::default()
        };
        let made_up = card(&sessions, &front, &self.settings.card, started + 1);
        made_up.unwrap_or_else(|| {
            // Only if the person has a rule for a project of this name.
            card(&sessions, &front, &Default::default(), started + 1).expect("a busy session")
        })
    }
}

/// Parts of the settings page that never change.
#[derive(Serialize)]
pub struct Facts {
    agents: Vec<Named>,
    /// What you do.
    yours: Vec<Message>,
    /// What the agent does.
    theirs: Vec<Message>,
    variables: Vec<&'static str>,
}

#[derive(Serialize)]
struct Named {
    id: Agent,
    name: &'static str,
}

#[derive(Serialize)]
struct Message {
    id: Behaviour,
    text: &'static str,
    badge: String,
}

pub fn facts() -> Facts {
    let (yours, theirs) = Behaviour::ALL
        .into_iter()
        .partition::<Vec<_>, _>(|b| *b < Behaviour::Thinking);
    let messages = |list: Vec<Behaviour>| {
        list.into_iter()
            .map(|id| Message {
                id,
                text: id.default_text(),
                badge: id.badge(),
            })
            .collect()
    };
    Facts {
        agents: [Agent::Claude]
            .map(|id| Named {
                id,
                name: id.name(),
            })
            .into(),
        yours: messages(yours),
        theirs: messages(theirs),
        variables: presence_core::VARIABLES.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use presence_core::ProjectRule;

    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn busy() -> Known {
        let mut known = Known::default();
        known.settings.share = true;
        known.sessions.apply(&Event {
            agent: Agent::Claude,
            session: "s".into(),
            at: NOW,
            kind: EventKind::PromptSubmitted,
            context: Context {
                project: Some("acme".into()),
                ..Context::default()
            },
        });
        known
    }

    #[test]
    fn nothing_is_sent_unless_sharing_is_on() {
        let mut known = busy();
        let sent = known.wanted(NOW).unwrap();
        assert_eq!(sent.application, APPLICATION);
        assert_eq!(sent.activity["details"], "🧠 Thinking in acme");
        known.settings = Settings::default();
        assert_eq!(known.wanted(NOW), None, "off is the default");
        assert_eq!(known.view(Status::Off, NOW).state, State::Off);
    }

    #[test]
    fn a_page_that_is_behind_cannot_flip_the_switch_or_end_a_pause() {
        let name = format!("agent-presence-engine-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let (wanted, wants) = watch::channel(None);
        let (_status, statuses) = watch::channel(Status::Off);
        let engine = Engine::new(Settings::default(), folder.clone(), wanted, statuses);
        let sessions = std::mem::take(&mut busy().sessions);
        engine.known().sessions = sessions;

        let behind = Settings {
            share: true,
            ..Settings::default()
        };
        engine.change(behind).unwrap();
        assert!(wants.borrow().is_none());
        engine.share(true).unwrap();
        engine.change(Settings::default()).unwrap();
        assert!(engine.settings().share);

        engine.pause(30).unwrap();
        engine.change(Settings::default()).unwrap();
        assert!(wants.borrow().is_none());
        let saved = Settings::load(&folder).unwrap();
        assert!(saved.share && saved.paused_until > now());
        engine.pause(0).unwrap();
        assert!(wants.borrow().is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_pause_ends_by_itself() {
        let mut known = busy();
        known.settings.paused_until = NOW + 10;
        assert_eq!(known.wanted(NOW), None);
        assert_eq!(known.view(Status::Off, NOW).state, State::Paused);
        assert!(known.wanted(NOW + 10).is_some());
    }

    #[test]
    fn the_page_shows_what_discord_gets() {
        let mut known = busy();
        let view = known.view(Status::Shown, NOW);
        assert_eq!((view.example, &view.state), (false, &State::Shown));
        assert_eq!(activity(&view.card), known.wanted(NOW).unwrap().activity);

        let rules = &mut known.settings.card.projects;
        rules.insert("acme".into(), ProjectRule::Exclude);
        rules.insert("my-project".into(), ProjectRule::Exclude);
        let view = known.view(Status::Off, NOW);
        assert_eq!((view.example, &view.state), (true, &State::NoAgents));
        assert!(view.projects.contains("acme"), "so the rule can be undone");
        assert_eq!(known.wanted(NOW), None, "an example is never sent");
    }
}
