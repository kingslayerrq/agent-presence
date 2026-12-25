//! What Windows can tell about you: which agent's window is in front, whether
//! you are typing in it, and whether it is using your microphone.
//!
//! It never learns which keys you press, what a window says or what a
//! microphone hears. Windows is asked when the last input was and when the
//! mouse last did something; input that was not the mouse was the keyboard.
//! For sound, it is asked which programs have a microphone open, and whether
//! an agent's app is making any noise.

mod system;
mod typing;
mod voice;

pub use system::start;

use presence_core::Agent;

/// How often Windows is asked.
const EVERY_MS: u32 = 500;

fn agent_of(program: &str) -> Option<Agent> {
    let path = program.to_lowercase();
    match path.rsplit('\\').next()? {
        "claude.exe" => Some(Agent::Claude),
        // Codex's app is the ChatGPT app under another name.
        "chatgpt.exe" | "codex.exe" if path.contains("codex") => Some(Agent::Codex),
        "cursor.exe" => Some(Agent::Cursor),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_programs_are_recognised() {
        let store = r"C:\Program Files\WindowsApps";
        for (path, agent) in [
            (
                format!(r"{store}\Claude_1.0_x64__a\app\Claude.exe"),
                Some(Agent::Claude),
            ),
            (
                format!(r"{store}\OpenAI.Codex_26.1_x64__a\app\ChatGPT.exe"),
                Some(Agent::Codex),
            ),
            (
                format!(r"{store}\OpenAI.ChatGPT_1.0_x64__a\app\ChatGPT.exe"),
                None,
            ),
            (r"C:\Windows\explorer.exe".to_owned(), None),
        ] {
            assert_eq!(agent_of(&path), agent, "{path}");
        }
    }
}
