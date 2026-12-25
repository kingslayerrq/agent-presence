use serde::{Deserialize, Serialize};

use crate::{Agent, Behaviour};

/// One thing that happened in an agent session.
///
/// This is all the hook program may send. It has no field for a prompt, a
/// reply, a command, tool output, an email address or a full path, so none of
/// those can reach the helper by accident.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub agent: Agent,
    pub session: String,
    /// Unix time in milliseconds, taken when the hook started.
    pub at: u64,
    pub kind: EventKind,
    #[serde(default)]
    pub context: Context,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventKind {
    SessionStarted,
    PromptSubmitted,
    ToolStarted(Activity),
    ToolFinished,
    PermissionRequested,
    /// Carries the subagent's ID.
    SubagentStarted(String),
    SubagentFinished(String),
    /// A subagent is getting on with its work.
    SubagentActive,
    CompactStarted,
    CompactFinished,
    TurnFinished,
    TurnFailed,
    Interrupted,
    SessionEnded,
}

/// Details about the session. `None` means "not mentioned", not "cleared".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Context {
    pub model: Option<String>,
    pub project: Option<String>,
    pub title: Option<String>,
    pub branch: Option<String>,
}

impl Context {
    pub(crate) fn absorb(&mut self, newer: &Context) {
        for (mine, theirs) in [
            (&mut self.model, &newer.model),
            (&mut self.project, &newer.project),
            (&mut self.title, &newer.title),
            (&mut self.branch, &newer.branch),
        ] {
            if theirs.is_some() {
                mine.clone_from(theirs);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub behaviour: Behaviour,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub connector: Option<String>,
}

impl From<Behaviour> for Activity {
    fn from(behaviour: Behaviour) -> Self {
        Activity {
            behaviour,
            file: None,
            connector: None,
        }
    }
}

/// The last part of a path, so that no folder structure is ever sent.
/// Handles Windows and Unix paths on any system.
pub fn last_part(path: &str) -> Option<String> {
    path.split(['/', '\\'])
        .rfind(|part| !part.trim().is_empty())
        .filter(|part| !part.ends_with(':'))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_cut_to_their_last_part() {
        let cases = [
            (r"C:\Users\someone\secret-client\app", Some("app")),
            ("/home/someone/work/api/", Some("api")),
            (r"src\engine.rs", Some("engine.rs")),
            (r"C:\", None),
            ("", None),
        ];
        for (path, expected) in cases {
            assert_eq!(last_part(path).as_deref(), expected, "{path}");
        }
    }
}
