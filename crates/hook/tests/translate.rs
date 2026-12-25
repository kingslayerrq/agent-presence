use presence_core::{Behaviour, EventKind};
use presence_hook::{payload::Payload, translate::translate};
use serde_json::{Value, json};

fn kind(payload: Value) -> Option<EventKind> {
    translate(&serde_json::from_value::<Payload>(payload).unwrap())
}

fn tool(name: &str, input: Value) -> (Behaviour, Option<String>) {
    let payload =
        json!({ "hook_event_name": "PreToolUse", "tool_name": name, "tool_input": input });
    match kind(payload) {
        Some(EventKind::ToolStarted(activity)) => (activity.behaviour, activity.file),
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn every_hook_we_install_means_something() {
    use EventKind::*;
    let id = || "a1".to_owned();
    let cases = [
        ("SessionStart", SessionStarted),
        ("UserPromptSubmit", PromptSubmitted),
        ("PermissionRequest", PermissionRequested),
        ("PermissionDenied", ToolFinished),
        ("PostToolUse", ToolFinished),
        ("PostToolUseFailure", ToolFinished),
        ("PreCompact", CompactStarted),
        ("PostCompact", CompactFinished),
        ("Stop", TurnFinished),
        ("StopFailure", TurnFailed),
        ("Interrupt", Interrupted),
        ("SessionEnd", SessionEnded),
    ];
    for (name, expected) in cases {
        assert_eq!(
            kind(json!({ "hook_event_name": name })),
            Some(expected),
            "{name}"
        );
    }
    for (name, expected) in [
        ("SubagentStart", SubagentStarted(id())),
        ("SubagentStop", SubagentFinished(id())),
        ("PreToolUse", SubagentActive),
        ("PostToolUse", SubagentActive),
        ("PermissionRequest", PermissionRequested),
    ] {
        let payload = json!({ "hook_event_name": name, "agent_id": "a1" });
        assert_eq!(kind(payload), Some(expected), "{name} in a subagent");
    }
}

#[test]
fn tools_from_both_agents_are_recognised() {
    let file = |name: &str| Some(name.to_owned());
    let patch = "*** Begin Patch\n*** Update File: src/deep/engine.rs\n@@\n-a\n+b\n*** End Patch";
    let cases = [
        (
            "Edit",
            json!({ "file_path": r"C:\work\a.rs" }),
            Behaviour::Editing,
            file("a.rs"),
        ),
        (
            "NotebookEdit",
            json!({ "notebook_path": "/w/n.ipynb" }),
            Behaviour::Editing,
            file("n.ipynb"),
        ),
        (
            "apply_patch",
            json!({ "command": patch }),
            Behaviour::Editing,
            file("engine.rs"),
        ),
        (
            "Bash",
            json!({ "command": "cargo test" }),
            Behaviour::Testing,
            None,
        ),
        ("Bash", json!({}), Behaviour::Thinking, None),
        ("update_plan", Value::Null, Behaviour::Thinking, None),
    ];
    for (name, input, behaviour, expected_file) in cases {
        assert_eq!(tool(name, input), (behaviour, expected_file), "{name}");
    }
}

#[test]
fn questions_and_plans_are_not_shown_as_permissions() {
    for name in ["AskUserQuestion", "ExitPlanMode"] {
        let payload = json!({ "hook_event_name": "PermissionRequest", "tool_name": name });
        assert_eq!(kind(payload), None, "{name}");
    }
}

#[test]
fn surprises_are_ignored() {
    assert_eq!(kind(json!({})), None);
    assert_eq!(kind(json!({ "hook_event_name": "SomethingNew" })), None);
    let changed_types = json!({ "hook_event_name": "Stop", "model": { "id": "x" }, "cwd": 5 });
    assert_eq!(kind(changed_types), Some(EventKind::TurnFinished));
}
