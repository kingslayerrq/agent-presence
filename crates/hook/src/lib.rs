//! Turns what an agent tells its hooks into an event that is safe to share.

mod news;
pub mod payload;
pub mod place;
pub mod title;
pub mod translate;

pub use news::read;

use presence_core::Agent;

/// The agents this program understands so far.
pub fn agent_named(name: &str) -> Option<Agent> {
    match name {
        "claude" => Some(Agent::Claude),
        "codex" => Some(Agent::Codex),
        _ => None,
    }
}
