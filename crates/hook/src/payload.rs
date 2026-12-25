use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// The parts of a hook's input that are needed. Claude Code and Codex use the
/// same names. Prompts, replies and tool output are left out on purpose: what
/// is not listed here is skipped while reading and never stored.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Payload {
    #[serde(deserialize_with = "text")]
    pub hook_event_name: Option<String>,
    #[serde(deserialize_with = "text")]
    pub session_id: Option<String>,
    #[serde(deserialize_with = "text")]
    pub cwd: Option<String>,
    #[serde(deserialize_with = "text")]
    pub model: Option<String>,
    #[serde(deserialize_with = "text")]
    pub session_title: Option<String>,
    #[serde(deserialize_with = "text")]
    pub transcript_path: Option<String>,
    /// Present when the hook ran inside a subagent.
    #[serde(deserialize_with = "text")]
    pub agent_id: Option<String>,
    #[serde(deserialize_with = "text")]
    pub tool_name: Option<String>,
    /// Read for the file name and the kind of command, then dropped.
    pub tool_input: Value,
}

/// A field that changes type in a later version should be lost on its own,
/// not take the whole event with it.
fn text<'de, D: Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(input)? {
        Value::String(text) if !text.is_empty() => Some(text),
        _ => None,
    })
}
