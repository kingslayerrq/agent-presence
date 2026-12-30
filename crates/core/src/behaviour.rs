use serde::{Deserialize, Serialize};

/// Everything the card can say is happening.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Behaviour {
    // What you are doing.
    Prompting,
    Dictating,
    Talking,
    ReadingReply,
    Approving,
    Answering,
    ReviewingPlan,
    Juggling,
    Away,
    Idle,
    // What the agent is doing.
    Thinking,
    Editing,
    ReadingFile,
    Searching,
    RunningCommand,
    Testing,
    Building,
    Installing,
    Committing,
    Pushing,
    OpeningPullRequest,
    Researching,
    UsingConnector,
    Delegating,
    Compacting,
    Interrupted,
    Failed,
    Finished,
}

impl Behaviour {
    pub const ALL: [Behaviour; 28] = [
        Behaviour::Prompting,
        Behaviour::Dictating,
        Behaviour::Talking,
        Behaviour::ReadingReply,
        Behaviour::Approving,
        Behaviour::Answering,
        Behaviour::ReviewingPlan,
        Behaviour::Juggling,
        Behaviour::Away,
        Behaviour::Idle,
        Behaviour::Thinking,
        Behaviour::Editing,
        Behaviour::ReadingFile,
        Behaviour::Searching,
        Behaviour::RunningCommand,
        Behaviour::Testing,
        Behaviour::Building,
        Behaviour::Installing,
        Behaviour::Committing,
        Behaviour::Pushing,
        Behaviour::OpeningPullRequest,
        Behaviour::Researching,
        Behaviour::UsingConnector,
        Behaviour::Delegating,
        Behaviour::Compacting,
        Behaviour::Interrupted,
        Behaviour::Failed,
        Behaviour::Finished,
    ];

    pub fn default_text(self) -> &'static str {
        match self {
            Behaviour::Prompting => "⌨️ Writing a prompt",
            Behaviour::Dictating => "🎙️ Dictating a prompt",
            Behaviour::Talking => "🗣️ Talking to {nickname}",
            Behaviour::ReadingReply => "👀 Reading the reply",
            Behaviour::Approving => "✋ Reviewing a permission",
            Behaviour::Answering => "💬 Answering a question",
            Behaviour::ReviewingPlan => "🗺️ Reviewing a plan",
            Behaviour::Juggling => "🤹 Running {busy} agents",
            Behaviour::Away => "🌙 Away, {nickname} is still working",
            Behaviour::Idle => "💤 Idle",
            Behaviour::Thinking => "🧠 Thinking",
            Behaviour::Editing => "✏️ Editing[ {file}]",
            Behaviour::ReadingFile => "📖 Reading[ {file}]",
            Behaviour::Searching => "🔎 Searching the codebase",
            Behaviour::RunningCommand => "💻 Running a command",
            Behaviour::Testing => "🧪 Running tests",
            Behaviour::Building => "🏗️ Building",
            Behaviour::Installing => "📦 Installing packages",
            Behaviour::Committing => "🌿 Committing",
            Behaviour::Pushing => "🚀 Pushing",
            Behaviour::OpeningPullRequest => "🔀 Opening a pull request",
            Behaviour::Researching => "🌐 Researching the web",
            Behaviour::UsingConnector => "🔌 Using {connector}",
            Behaviour::Delegating => "👥 Directing {subagents}",
            Behaviour::Compacting => "🗜️ Tidying its memory",
            Behaviour::Interrupted => "🛑 Interrupted",
            Behaviour::Failed => "⚠️ Hit an error",
            Behaviour::Finished => "✅ Finished",
        }
    }

    /// A link to the small corner badge: the emoji the default text starts with.
    pub fn badge(self) -> String {
        const VARIATION: char = '\u{fe0f}';
        let emoji = self.default_text().split(' ').next().unwrap_or_default();
        let codes: Vec<_> = emoji
            .chars()
            .filter(|c| *c != VARIATION)
            .map(|c| format!("{:x}", u32::from(c)))
            .collect();
        let name = codes.join("-");
        format!("https://cdn.jsdelivr.net/gh/twitter/twemoji@14.0.2/assets/72x72/{name}.png")
    }

    /// What to say instead when the person has switched this one off.
    pub fn fallback(self) -> Option<Behaviour> {
        match self {
            Behaviour::Testing
            | Behaviour::Building
            | Behaviour::Installing
            | Behaviour::Committing
            | Behaviour::Pushing
            | Behaviour::OpeningPullRequest => Some(Behaviour::RunningCommand),
            Behaviour::Editing
            | Behaviour::ReadingFile
            | Behaviour::Searching
            | Behaviour::RunningCommand
            | Behaviour::Researching
            | Behaviour::UsingConnector
            | Behaviour::Delegating
            | Behaviour::Compacting => Some(Behaviour::Thinking),
            Behaviour::ReadingReply | Behaviour::Interrupted | Behaviour::Failed => {
                Some(Behaviour::Finished)
            }
            Behaviour::Finished => Some(Behaviour::Idle),
            _ => None,
        }
    }

    /// The agent is busy with what you asked for, so a description of the whole
    /// task can stand in for this one step.
    pub fn is_work(self) -> bool {
        matches!(
            self,
            Behaviour::Thinking
                | Behaviour::Editing
                | Behaviour::ReadingFile
                | Behaviour::Searching
                | Behaviour::RunningCommand
                | Behaviour::Testing
                | Behaviour::Building
                | Behaviour::Installing
                | Behaviour::Committing
                | Behaviour::Pushing
                | Behaviour::OpeningPullRequest
                | Behaviour::Researching
                | Behaviour::UsingConnector
                | Behaviour::Delegating
        )
    }

    /// The agent has stopped and cannot go on until you respond.
    pub fn waits_for_you(self) -> bool {
        matches!(
            self,
            Behaviour::Approving | Behaviour::Answering | Behaviour::ReviewingPlan
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_behaviour_has_its_own_badge() {
        let badges: BTreeSet<_> = Behaviour::ALL.iter().map(|b| b.badge()).collect();
        assert_eq!(badges.len(), Behaviour::ALL.len());
        assert!(Behaviour::Editing.badge().ends_with("/270f.png"));
    }

    #[test]
    fn fallbacks_always_end() {
        for start in Behaviour::ALL {
            let mut at = start;
            for _ in 0..Behaviour::ALL.len() {
                match at.fallback() {
                    Some(next) => at = next,
                    None => break,
                }
            }
            assert_eq!(at.fallback(), None, "{start:?} never settles");
        }
    }
}
