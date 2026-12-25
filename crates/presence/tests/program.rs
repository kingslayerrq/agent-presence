//! Runs the real program the way an agent does.

use std::collections::BTreeSet;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use presence_core::{Agent, Behaviour, EventKind};
use presence_link::{Listener, Message, News, send};
use serde_json::{Value, json};

fn pipe(test: &str) -> String {
    format!(
        r"\\.\pipe\agent-presence-hook-test-{}-{test}",
        std::process::id()
    )
}

fn home(pipe: &str) -> PathBuf {
    std::env::temp_dir().join(pipe.rsplit('\\').next().unwrap())
}

/// Runs the program and checks that the agent would notice nothing.
fn run(agent: &str, pipe: &str, input: &str, env: &[(&str, &str)]) -> Duration {
    let start = Instant::now();
    let mut program = Command::new(env!("CARGO_BIN_EXE_agent-presence"))
        .args(["hook", agent])
        .env_remove("CLAUDE_PROJECT_DIR")
        .env("AGENT_PRESENCE_PIPE", pipe)
        .env("AGENT_PRESENCE_HOME", home(pipe))
        .env("AGENT_PRESENCE_DISCORD", format!("{pipe}-discord-"))
        .env("AGENT_PRESENCE_ADDRESS_FILE", home(pipe).join("address"))
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = program.stdin.take().unwrap().write_all(input.as_bytes());
    let output = program.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    start.elapsed()
}

async fn heard(listener: &mut Listener) -> Option<News> {
    let limit = Duration::from_secs(5);
    match tokio::time::timeout(limit, listener.next()).await.ok()? {
        Some(Message::News(news)) => Some(*news),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn private_text_never_leaves_the_program() {
    let name = pipe("private");
    let mut listener = Listener::bind(&name).unwrap();
    let every_field = |event: &str, tool: &str, input: Value| {
        json!({
            "hook_event_name": event, "session_id": "s", "model": "gpt-5.3-codex",
            "cwd": r"C:\PRIVATE\folder\app", "tool_name": tool, "tool_input": input,
            "prompt": "PRIVATE", "tool_response": { "stdout": "PRIVATE" }, "error": "PRIVATE",
            "last_assistant_message": "PRIVATE", "message": "PRIVATE", "user_email": "PRIVATE",
            "custom_instructions": "PRIVATE", "compact_summary": "PRIVATE", "reason": "PRIVATE",
            "attachments": [{ "file_path": "PRIVATE" }], "transcript_path": r"C:\PRIVATE\t.jsonl",
            "session_title": "PRIVATE", "background_tasks": ["PRIVATE"], "tool_use_id": "PRIVATE",
        })
        .to_string()
    };
    let command = json!({ "command": "curl -H PRIVATE x && cargo test", "description": "PRIVATE" });
    let edit = json!({ "file_path": r"C:\PRIVATE\main.rs", "new_string": "PRIVATE" });
    let patch = json!({ "command": "*** Update File: PRIVATE/main.rs\n+PRIVATE" });
    let task = json!({ "prompt": "PRIVATE", "description": "PRIVATE" });
    for agent in ["claude", "codex"] {
        for (event, tool, input) in [
            ("UserPromptSubmit", "", Value::Null),
            ("PreToolUse", "Bash", command.clone()),
            ("PreToolUse", "Edit", edit.clone()),
            ("PreToolUse", "apply_patch", patch.clone()),
            ("PreToolUse", "Agent", task.clone()),
            ("PreToolUse", "mcp__Notion__search", task.clone()),
            ("PostToolUse", "Bash", command.clone()),
            ("PermissionRequest", "Bash", command.clone()),
            ("Stop", "", Value::Null),
            ("StopFailure", "", Value::Null),
            ("PostCompact", "", Value::Null),
            ("SessionEnd", "", Value::Null),
        ] {
            run(agent, &name, &every_field(event, tool, input), &[]);
            let sent = heard(&mut listener).await.expect(event);
            // Where the agent keeps its record. The helper counts tokens there.
            assert_eq!(sent.record.as_deref(), Some(r"C:\PRIVATE\t.jsonl"));
            let sent = serde_json::to_string(&sent.event).unwrap();
            assert!(!sent.contains("PRIVATE"), "{agent} {event}: {sent}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_event_arrives_with_what_the_card_needs() {
    let name = pipe("event");
    let mut listener = Listener::bind(&name).unwrap();
    let input = json!({
        "hook_event_name": "PreToolUse", "session_id": "thr_1", "model": "gpt-5.3-codex",
        "cwd": r"C:\nowhere\app", "tool_name": "Bash", "tool_input": { "command": "cargo test" },
    });
    run("codex", &name, &input.to_string(), &[]);
    let News { event, version, .. } = heard(&mut listener).await.unwrap();
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    assert_eq!(
        (event.agent, event.session.as_str()),
        (Agent::Codex, "thr_1")
    );
    assert_eq!(
        event.kind,
        EventKind::ToolStarted(Behaviour::Testing.into())
    );
    assert_eq!(event.context.model.as_deref(), Some("gpt-5.3-codex"));
    assert_eq!(event.context.project.as_deref(), Some("app"));
    assert!(event.at > 1_700_000_000_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn grok_running_claudes_hooks_is_not_reported_as_claude() {
    let name = pipe("grok");
    let mut listener = Listener::bind(&name).unwrap();
    let input = |session| json!({ "hook_event_name": "Stop", "session_id": session }).to_string();
    run(
        "claude",
        &name,
        &input("grok"),
        &[("GROK_HOOK_EVENT", "Stop")],
    );
    run("claude", &name, &input("claude"), &[]);
    assert_eq!(heard(&mut listener).await.unwrap().event.session, "claude");
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_tidying_its_memories_is_not_your_work() {
    let name = pipe("memories");
    let mut listener = Listener::bind(&name).unwrap();
    let codex = std::env::temp_dir().join(format!("agent-presence-codex-{}", std::process::id()));
    let run_in = |folder: &str| {
        let cwd = codex.join(folder);
        std::fs::create_dir_all(&cwd).unwrap();
        let input = json!({ "hook_event_name": "Stop", "session_id": folder, "cwd": cwd });
        let home = [("CODEX_HOME", codex.to_str().unwrap())];
        run("codex", &name, &input.to_string(), &home);
    };
    for folder in ["memories_v2", "memories/deep", "worktrees/ab12/memories"] {
        run_in(folder);
    }
    // Only the worktree is someone's work, so it is the first to arrive.
    let first = heard(&mut listener).await.unwrap();
    std::fs::remove_dir_all(&codex).unwrap();
    assert_eq!(first.event.session, "worktrees/ab12/memories");
}

#[tokio::test(flavor = "multi_thread")]
async fn titles_are_looked_up_only_while_they_are_shown() {
    let name = pipe("titles");
    let home = home(&name);
    std::fs::create_dir_all(&home).unwrap();
    let mut listener = Listener::bind(&name).unwrap();
    let record = home.join("record.jsonl");
    let said =
        json!({ "type": "user", "message": { "role": "user", "content": "The page is blank" } });
    let title = json!({ "type": "custom-title", "customTitle": "Repair sign-in" });
    std::fs::write(&record, format!("{said}\n{title}\n")).unwrap();
    let input = json!({
        "hook_event_name": "UserPromptSubmit", "session_id": "s", "transcript_path": record,
    })
    .to_string();
    let settings = home.join("settings.json");
    let shown = r#"{ "card": { "show": { "title": true } } }"#;
    for (text, expected) in [
        (None, None),
        (Some("{}"), None),
        (Some("not json"), None),
        (Some(shown), Some("Repair sign-in")),
    ] {
        if let Some(text) = text {
            std::fs::write(&settings, text).unwrap();
        }
        run("claude", &name, &input, &[]);
        let news = heard(&mut listener).await.unwrap();
        assert_eq!(news.event.context.title.as_deref(), expected, "{text:?}");
    }
    assert!(settings.exists(), "a hook leaves the file alone");
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_agent_is_never_disturbed() {
    let nobody = pipe("nobody");
    let large = json!({ "hook_event_name": "Unknown", "tool_response": "x".repeat(5_000_000) });
    let ended = json!({ "hook_event_name": "SessionEnd", "session_id": "s" });
    let interrupted = json!({ "hook_event_name": "Interrupt", "session_id": "s" });
    let inputs = [large, ended, interrupted].map(|input| input.to_string());
    for input in ["", "not json", "[]", "{}"]
        .into_iter()
        .chain(inputs.iter().map(String::as_str))
    {
        let took = run("claude", &nobody, input, &[]);
        assert!(took < Duration::from_secs(2), "{took:?}");
    }
    run("unknown-agent", &nobody, "{}", &[]);
    assert!(!home(&nobody).exists(), "none of these start the helper");
}

#[test]
fn hooks_start_one_helper_and_it_can_be_stopped() {
    let name = pipe("start");
    let home = home(&name);
    let input = json!({ "hook_event_name": "UserPromptSubmit", "session_id": "s" }).to_string();
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| run("claude", &name, &input, &[]));
        }
    });
    let running = Instant::now();
    run("claude", &name, &input, &[]);
    assert!(
        running.elapsed() < Duration::from_secs(1),
        "already running"
    );
    assert!(home.join("settings.json").exists());
    let address = std::fs::read_to_string(home.join("address")).unwrap();
    assert!(
        address.starts_with("http://127.0.0.1:"),
        "the first start shows the page"
    );

    let limit = Duration::from_millis(500);
    send(&name, &Message::Quit, limit).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    // The program can only be deleted once nothing runs it.
    while std::fs::remove_dir_all(&home).is_err() {
        assert!(Instant::now() < end, "a helper is still running");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(send(&name, &Message::Quit, limit).is_err());
}

/// Codex starts hooks through whichever shell it uses for its own commands.
/// These are the ways its source does so on Windows.
#[tokio::test(flavor = "multi_thread")]
async fn codex_can_start_its_hooks_through_any_shell() {
    let name = pipe("shells");
    let mut listener = Listener::bind(&name).unwrap();
    let hooks = concat!(env!("CARGO_MANIFEST_DIR"), "/../../plugin/hooks/codex.json");
    let hooks: Value = serde_json::from_str(&std::fs::read_to_string(hooks).unwrap()).unwrap();
    let commands: BTreeSet<&str> = hooks["hooks"]
        .as_object()
        .unwrap()
        .values()
        .map(|hook| hook[0]["hooks"][0]["command"].as_str().unwrap())
        .collect();
    let folder = home(&name);
    for plugin in ["plain", "with a space"] {
        let root = folder.join(plugin);
        std::fs::create_dir_all(root.join("program")).unwrap();
        let program = root.join("program").join("agent-presence.exe");
        std::fs::copy(env!("CARGO_BIN_EXE_agent-presence"), program).unwrap();
        for command in &commands {
            let line = command.replace("${PLUGIN_ROOT}", root.to_str().unwrap());
            for shell in ["cmd", "powershell", "pwsh"] {
                let mut started = Command::new(shell);
                if shell == "cmd" {
                    started.arg("/C").raw_arg(format!("\"{line}\""));
                } else {
                    started.args(["-NoProfile", "-Command"]).arg(format!(
                        "{line}\nif ($?) {{ exit 0 }}\nif ($LASTEXITCODE) {{ exit $LASTEXITCODE }}\nexit 1"
                    ));
                }
                let started = started
                    .env("AGENT_PRESENCE_PIPE", &name)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn();
                // PowerShell 7 is not on every computer.
                let Ok(mut started) = started else {
                    assert_eq!(shell, "pwsh");
                    continue;
                };
                let session = format!("{plugin} {shell}");
                let input = json!({ "hook_event_name": "Stop", "session_id": session }).to_string();
                let _ = started.stdin.take().unwrap().write_all(input.as_bytes());
                let output = started.wait_with_output().unwrap();
                let said = String::from_utf8_lossy(&output.stderr);
                assert!(output.status.success(), "{session}: {said}");
                assert!(output.stdout.is_empty() && output.stderr.is_empty());
                let news = heard(&mut listener).await.expect(&session);
                assert_eq!(news.event.session, session);
            }
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}
