use presence_core::{Activity, EventKind, classify_tool};
use serde_json::Value;

use crate::payload::Payload;

/// What happened, or `None` for hooks that say nothing worth showing.
pub fn translate(payload: &Payload) -> Option<EventKind> {
    let in_subagent = payload.agent_id.is_some();
    let kind = match payload.hook_event_name.as_deref()? {
        "SubagentStart" => EventKind::SubagentStarted(payload.agent_id.clone()?),
        "SubagentStop" => EventKind::SubagentFinished(payload.agent_id.clone()?),
        "PermissionRequest" if asks_you_anyway(payload) => return None,
        "PermissionRequest" => EventKind::PermissionRequested,
        "SessionStart" => EventKind::SessionStarted,
        "SessionEnd" => EventKind::SessionEnded,

        // Several subagents can work at once. Showing each of their tools
        // would hide what the session as a whole is doing.
        _ if in_subagent => EventKind::SubagentActive,

        "UserPromptSubmit" => EventKind::PromptSubmitted,
        "PreToolUse" => EventKind::ToolStarted(activity(payload)),
        "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => EventKind::ToolFinished,
        "PreCompact" => EventKind::CompactStarted,
        "PostCompact" => EventKind::CompactFinished,
        "Stop" => EventKind::TurnFinished,
        "StopFailure" => EventKind::TurnFailed,
        "Interrupt" => EventKind::Interrupted,
        _ => return None,
    };
    Some(kind)
}

/// These tools already show as a question or a plan, which says more than
/// "permission".
fn asks_you_anyway(payload: &Payload) -> bool {
    matches!(
        payload.tool_name.as_deref(),
        Some("AskUserQuestion" | "ExitPlanMode")
    )
}

fn activity(payload: &Payload) -> Activity {
    let input = |name: &str| payload.tool_input.get(name).and_then(Value::as_str);
    let name = payload.tool_name.as_deref().unwrap_or_default();
    let command = input("command");
    let file = if name == "apply_patch" {
        command.and_then(first_patched_file)
    } else {
        ["file_path", "notebook_path", "path"]
            .into_iter()
            .find_map(input)
    };
    classify_tool(name, file, command)
}

fn first_patched_file(patch: &str) -> Option<&str> {
    patch.lines().find_map(|line| {
        ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
            .into_iter()
            .find_map(|prefix| line.strip_prefix(prefix))
    })
}
