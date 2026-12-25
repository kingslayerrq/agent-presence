use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Agent {
    Claude,
    Codex,
    Copilot,
    Cursor,
    Grok,
    Muse,
}

impl Agent {
    pub const ALL: [Agent; 6] = [
        Agent::Claude,
        Agent::Codex,
        Agent::Copilot,
        Agent::Cursor,
        Agent::Grok,
        Agent::Muse,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Copilot => "GitHub Copilot",
            Agent::Cursor => "Cursor",
            Agent::Grok => "Grok Build",
            Agent::Muse => "Muse Code",
        }
    }

    /// What you would call it in conversation, as in "Talking to Claude".
    pub fn nickname(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::Copilot => "Copilot",
            Agent::Cursor => "Cursor",
            Agent::Grok => "Grok",
            Agent::Muse => "Muse",
        }
    }

    /// A drawing of our own, from this repository's `art` folder. The agents'
    /// logos belong to the companies behind them.
    pub fn picture(self) -> String {
        let name = match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Copilot => "copilot",
            Agent::Cursor => "cursor",
            Agent::Grok => "grok",
            Agent::Muse => "muse",
        };
        let repository = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
        format!("https://cdn.jsdelivr.net/gh/{repository}@main/art/{name}.png")
    }
}
