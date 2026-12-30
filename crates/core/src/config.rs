use std::collections::BTreeMap;

use serde::de::IntoDeserializer;
use serde::de::value::{Error as Unknown, StrDeserializer};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{Activity, Agent, Behaviour, Context};

/// The person's settings. Anything missing from the file keeps its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub show: Show,
    /// Lets a model describe the work in a few words, instead of the fixed
    /// texts. It reads prompts to do that, so each person decides.
    pub summary: bool,
    pub lines: Lines,
    /// Keyed by project folder name, in any letter case.
    pub projects: BTreeMap<String, ProjectRule>,
    pub behaviours: BTreeMap<Behaviour, BehaviourRule>,
    /// Web links that replace an agent's usual picture.
    #[serde(deserialize_with = "known_agents")]
    pub pictures: BTreeMap<Agent, String>,
    /// How long without input before you count as away.
    pub away_after_secs: u64,
    /// How long a quiet session stays on the card.
    pub hide_after_secs: u64,
    pub rotate_every_secs: u64,
}

/// A picture for an agent that is no longer supported must not cost the person
/// the rest of their settings.
fn known_agents<'de, D: Deserializer<'de>>(input: D) -> Result<BTreeMap<Agent, String>, D::Error> {
    let all = BTreeMap::<String, String>::deserialize(input)?;
    let agent = |name: &str| {
        let name: StrDeserializer<Unknown> = name.into_deserializer();
        Agent::deserialize(name).ok()
    };
    Ok(all
        .into_iter()
        .filter_map(|(name, link)| Some((agent(&name)?, link)))
        .collect())
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::default(),
            show: Show::default(),
            summary: false,
            lines: Lines::default(),
            projects: BTreeMap::new(),
            behaviours: BTreeMap::new(),
            pictures: BTreeMap::new(),
            away_after_secs: 5 * 60,
            hide_after_secs: 15 * 60,
            rotate_every_secs: 15,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Only the session you are using.
    #[default]
    Focused,
    /// Leads with the session you are using and names the other agents.
    Combined,
    /// Takes turns.
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    pub model: bool,
    pub project: bool,
    pub title: bool,
    pub branch: bool,
    pub file: bool,
    pub connector: bool,
    pub subagents: bool,
    pub tokens: bool,
    pub timer: bool,
    /// A button under the card with a link to this project.
    pub button: bool,
}

impl Default for Show {
    fn default() -> Self {
        Show {
            model: true,
            project: true,
            // These say more about the work itself, so each person decides.
            title: false,
            branch: false,
            file: false,
            connector: false,
            subagents: true,
            tokens: true,
            timer: true,
            // It advertises, so it is up to each person.
            button: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lines {
    pub details: String,
    pub state: String,
    /// Replaces `state` when the card covers several agents, to say which one
    /// the rest of the card is about.
    pub state_with_others: String,
    /// Shown when someone points at the large image.
    pub hover: String,
}

impl Default for Lines {
    fn default() -> Self {
        Lines {
            details: "{activity}[ in {project}]".to_owned(),
            state: "[{working}][ · {model}][ · {tokens}][ · {title}]".to_owned(),
            state_with_others: "{agent}[ · {model}]".to_owned(),
            hover: "{agent}[ · {branch}]".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectRule {
    #[default]
    Show,
    /// Shows this name instead. The title, branch and file are dropped too,
    /// because they often repeat the real name.
    Rename(String),
    /// Shows the agent and what it is doing, and nothing about the project.
    Private,
    /// Never appears, not even in the count of other sessions.
    Exclude,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviourRule {
    pub enabled: bool,
    /// Replaces the default text.
    pub text: Option<String>,
}

impl Default for BehaviourRule {
    fn default() -> Self {
        BehaviourRule {
            enabled: true,
            text: None,
        }
    }
}

impl Config {
    /// Whether the work in this project may be described by a model at all.
    pub fn summarizes(&self, project: Option<&str>) -> bool {
        self.summary && self.rule(project) == ProjectRule::Show
    }

    pub(crate) fn enabled(&self, behaviour: Behaviour) -> bool {
        self.behaviours.get(&behaviour).is_none_or(|r| r.enabled)
    }

    pub(crate) fn text(&self, behaviour: Behaviour) -> &str {
        self.behaviours
            .get(&behaviour)
            .and_then(|r| r.text.as_deref())
            .unwrap_or(behaviour.default_text())
    }

    pub(crate) fn picture(&self, agent: Agent) -> String {
        self.pictures
            .get(&agent)
            .cloned()
            .unwrap_or_else(|| agent.picture())
    }

    pub(crate) fn rule(&self, project: Option<&str>) -> ProjectRule {
        let Some(project) = project else {
            // An unnamed project might be one of the restricted ones.
            let restricted = self.projects.values().any(|r| *r != ProjectRule::Show);
            return if restricted {
                ProjectRule::Private
            } else {
                ProjectRule::Show
            };
        };
        let project = project.to_lowercase();
        self.projects
            .iter()
            .find(|(name, _)| name.to_lowercase() == project)
            .map(|(_, rule)| rule.clone())
            .unwrap_or_default()
    }

    /// What may be shown of a session, or `None` if it must not appear.
    /// Every value on the card comes through here.
    pub(crate) fn allowed(&self, context: &Context) -> Option<Allowed> {
        let rule = self.rule(context.project.as_deref());
        let (project, details) = match rule {
            ProjectRule::Show => (context.project.clone(), true),
            ProjectRule::Rename(name) => (Some(name), false),
            ProjectRule::Private => (None, false),
            ProjectRule::Exclude => return None,
        };
        let when = |allowed: bool, value: &Option<String>| value.clone().filter(|_| allowed);
        Some(Allowed {
            model: when(self.show.model, &context.model),
            project: when(self.show.project, &project),
            title: when(self.show.title && details, &context.title),
            branch: when(self.show.branch && details, &context.branch),
            file: self.show.file && details,
            connector: self.show.connector && details,
            summary: self.summary && details,
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Allowed {
    pub model: Option<String>,
    pub project: Option<String>,
    pub title: Option<String>,
    pub branch: Option<String>,
    file: bool,
    connector: bool,
    pub summary: bool,
}

impl Allowed {
    pub(crate) fn file<'a>(&self, activity: &'a Activity) -> Option<&'a str> {
        activity.file.as_deref().filter(|_| self.file)
    }

    pub(crate) fn connector<'a>(&self, activity: &'a Activity) -> Option<&'a str> {
        activity.connector.as_deref().filter(|_| self.connector)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_gives_the_defaults() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(config, Config::default());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let config: Config = serde_json::from_str(
            r#"{
                "mode": "rotate",
                "show": { "title": true },
                "projects": { "Acme": "private", "side": { "rename": "Secret project" } },
                "behaviours": { "testing": { "text": "Praying" }, "idle": { "enabled": false } }
            }"#,
        )
        .unwrap();
        assert_eq!(config.mode, Mode::Rotate);
        assert!(config.show.title && config.show.project && !config.show.file);
        assert_eq!(config.rule(Some("acme")), ProjectRule::Private);
        assert_eq!(config.text(Behaviour::Testing), "Praying");
        assert!(config.enabled(Behaviour::Testing));
        assert!(!config.enabled(Behaviour::Idle));
    }

    #[test]
    fn settings_survive_saving_and_loading() {
        let mut config = Config::default();
        config
            .projects
            .insert("a".to_owned(), ProjectRule::Rename("b".to_owned()));
        config
            .behaviours
            .insert(Behaviour::OpeningPullRequest, BehaviourRule::default());
        let saved = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&saved).unwrap(), config);
    }
}
