//! Turns a tool call into a behaviour. Runs inside the hook program, so the
//! command text is read here and goes no further.

use crate::{Activity, Behaviour, last_part};

/// `file` is a path the tool works on and `command` is a shell command, when
/// the tool has them.
pub fn classify_tool(name: &str, file: Option<&str>, command: Option<&str>) -> Activity {
    if let Some(rest) = name.strip_prefix("mcp__") {
        let server = rest.split("__").next().unwrap_or(rest);
        if is_part_of_the_app(server) {
            return Behaviour::Thinking.into();
        }
        return Activity {
            behaviour: Behaviour::UsingConnector,
            file: None,
            connector: connector_name(server),
        };
    }
    let behaviour = match name.to_ascii_lowercase().as_str() {
        "edit" | "multiedit" | "write" | "notebookedit" | "apply_patch" | "create"
        | "str_replace_editor" | "delete" => Behaviour::Editing,
        "read" | "view" | "read_file" => Behaviour::ReadingFile,
        "grep" | "glob" | "lsp" | "codebase_search" => Behaviour::Searching,
        "webfetch" | "websearch" | "web_fetch" | "web_search" => Behaviour::Researching,
        "agent" | "task" | "workflow" | "spawn_agent" | "followup_task" | "wait_agent" => {
            Behaviour::Delegating
        }
        "askuserquestion" | "ask_user" | "request_user_input" | "request_user_input_async" => {
            Behaviour::Answering
        }
        "exitplanmode" | "exit_plan_mode" => Behaviour::ReviewingPlan,
        _ => match command {
            Some(command) => classify_command(command),
            None => Behaviour::Thinking,
        },
    };
    let names_a_file = matches!(behaviour, Behaviour::Editing | Behaviour::ReadingFile);
    Activity {
        behaviour,
        file: file.filter(|_| names_a_file).and_then(last_part),
        connector: None,
    }
}

/// The Claude desktop app offers some of its own features as connectors, such
/// as the task list. Using them is not an activity of its own.
fn is_part_of_the_app(server: &str) -> bool {
    server.starts_with("ccd_") || matches!(server, "mcp-registry" | "terminal" | "visualize")
}

/// Makes `plugin_figma_figma` or `claude_ai_Notion` readable. Connectors that
/// are only known by an ID have no name worth showing.
fn connector_name(server: &str) -> Option<String> {
    let looks_like_id =
        server.len() == 36 && server.chars().all(|c| c == '-' || c.is_ascii_hexdigit());
    if looks_like_id {
        return None;
    }
    let server = match server.strip_prefix("plugin_") {
        Some(rest) => rest.rsplit('_').next().unwrap_or(rest),
        None => server.strip_prefix("claude_ai_").unwrap_or(server),
    };
    let words: Vec<_> = server
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(capitalised)
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

pub(crate) fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Sorts a shell command line. When it does several things, the most telling
/// one wins: `cargo test && git push` is a push.
pub fn classify_command(command: &str) -> Behaviour {
    classify_line(command, 0)
}

fn classify_line(command: &str, depth: u8) -> Behaviour {
    split(&without_literals(command))
        .iter()
        .map(|step| {
            let behaviour = classify_step(&step.words, depth);
            // `node app.js | grep error` is running something, not searching.
            let only_filters =
                step.piped && matches!(behaviour, Behaviour::Searching | Behaviour::ReadingFile);
            if only_filters {
                Behaviour::RunningCommand
            } else {
                behaviour
            }
        })
        .max_by_key(|b| weight(*b))
        .unwrap_or(Behaviour::RunningCommand)
}

fn weight(behaviour: Behaviour) -> u8 {
    match behaviour {
        Behaviour::OpeningPullRequest => 9,
        Behaviour::Pushing => 8,
        Behaviour::Committing => 7,
        Behaviour::Testing => 6,
        Behaviour::Building => 5,
        Behaviour::Installing => 4,
        Behaviour::Editing => 3,
        Behaviour::Searching => 2,
        Behaviour::ReadingFile => 1,
        _ => 0,
    }
}

struct Step {
    words: Vec<String>,
    piped: bool,
}

fn split(command: &str) -> Vec<Step> {
    fn end_word(word: &mut Option<String>, words: &mut Vec<String>) {
        words.extend(word.take());
    }

    let mut steps = Vec::new();
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut piped = false;
    let mut chars = command.chars().peekable();

    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            if c == open {
                quote = None;
            } else if c == '\\' && open == '"' && chars.peek() == Some(&'"') {
                word.get_or_insert_default().extend(chars.next());
            } else {
                word.get_or_insert_default().push(c);
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            ';' | '|' | '&' | '\n' | '(' | ')' => {
                end_word(&mut word, &mut words);
                let doubled = chars.next_if_eq(&c).is_some();
                if !words.is_empty() {
                    steps.push(Step {
                        words: std::mem::take(&mut words),
                        piped,
                    });
                    piped = false;
                }
                if c == '|' {
                    piped = !doubled;
                }
            }
            c if c.is_whitespace() => end_word(&mut word, &mut words),
            c => word.get_or_insert_default().push(c),
        }
    }
    end_word(&mut word, &mut words);
    if !words.is_empty() {
        steps.push(Step { words, piped });
    }
    steps
}

/// Drops heredoc and PowerShell here-string bodies. They hold text such as
/// commit messages, which must not be mistaken for commands.
fn without_literals(command: &str) -> String {
    let mut kept = Vec::new();
    let mut until: Option<String> = None;
    for line in command.lines() {
        if let Some(end) = &until {
            if line.trim_start().starts_with(end.as_str()) {
                until = None;
            }
            continue;
        }
        let trimmed = line.trim_end();
        if let Some(before) = trimmed
            .strip_suffix("@'")
            .or_else(|| trimmed.strip_suffix("@\""))
        {
            until = Some(if trimmed.ends_with('\'') { "'@" } else { "\"@" }.to_owned());
            kept.push(before);
            continue;
        }
        until = heredoc_end(line);
        kept.push(line);
    }
    kept.join("\n")
}

fn heredoc_end(line: &str) -> Option<String> {
    let (_, after) = line.split_once("<<")?;
    if after.starts_with('<') {
        return None;
    }
    let end: String = after
        .trim_start_matches(['-', ' ', '\'', '"', '\\'])
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!end.is_empty()).then_some(end)
}

fn classify_step(words: &[String], depth: u8) -> Behaviour {
    let start = words.iter().position(|w| !is_assignment(w));
    let Some(words) = start.map(|i| &words[i..]) else {
        return Behaviour::RunningCommand;
    };
    if depth > 4 {
        return Behaviour::RunningCommand;
    }
    let program = program_name(&words[0]);
    let args = &words[1..];
    let verb_at = args.iter().position(|a| !a.starts_with('-'));
    let verb = verb_at.map_or(String::new(), |i| args[i].to_ascii_lowercase());
    let after_verb = verb_at.map_or(&[][..], |i| &args[i + 1..]);

    match program.as_str() {
        // These run another program, which is the interesting part.
        "sudo" | "time" | "env" | "nohup" | "command" | "npx" | "bunx" | "pnpx" | "uvx"
        | "xargs" | "timeout" | "cross-env" => {
            let inner = args
                .iter()
                .position(|a| !a.starts_with('-') && !a.starts_with(|c: char| c.is_ascii_digit()));
            inner.map_or(Behaviour::RunningCommand, |i| {
                classify_step(&args[i..], depth + 1)
            })
        }
        "bash" | "sh" | "zsh" | "pwsh" | "powershell" | "cmd" => {
            let flag = args.iter().position(|a| {
                matches!(
                    a.to_ascii_lowercase().as_str(),
                    "-c" | "-lc" | "-command" | "/c"
                )
            });
            flag.map_or(Behaviour::RunningCommand, |i| {
                classify_line(&args[i + 1..].join(" "), depth + 1)
            })
        }
        "python" | "python3" | "py" => match args.iter().position(|a| a == "-m") {
            Some(i) => classify_step(&args[i + 1..], depth + 1),
            None => Behaviour::RunningCommand,
        },

        "git" => match git_verb(args) {
            Some("commit") => Behaviour::Committing,
            Some("push") => Behaviour::Pushing,
            Some("grep") => Behaviour::Searching,
            _ => Behaviour::RunningCommand,
        },
        "gh" if verb == "pr" && after_verb.first().is_some_and(|a| a == "create") => {
            Behaviour::OpeningPullRequest
        }

        "pytest" | "jest" | "vitest" | "mocha" | "phpunit" | "rspec" | "ctest" | "unittest"
        | "playwright" => Behaviour::Testing,
        "make" | "just" | "ninja" | "gradle" | "gradlew" | "mvn" | "mvnw" => {
            if args.iter().any(|a| a.to_ascii_lowercase().contains("test")) {
                Behaviour::Testing
            } else {
                Behaviour::Building
            }
        }
        "tsc" | "msbuild" | "cmake" | "webpack" | "rollup" | "esbuild" | "gcc" | "clang"
        | "rustc" | "xcodebuild" => Behaviour::Building,

        "uv" | "poetry" | "npm" | "pnpm" | "yarn" | "bun"
            if matches!(verb.as_str(), "exec" | "dlx" | "x") || is_python_run(&program, &verb) =>
        {
            classify_step_or_run(after_verb, depth)
        }
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = if matches!(verb.as_str(), "run" | "run-script") {
                after_verb.first().map(|s| s.to_ascii_lowercase())
            } else if verb.is_empty() && program == "yarn" {
                Some("install".to_owned())
            } else {
                Some(verb)
            };
            script.map_or(Behaviour::RunningCommand, |s| classify_verb(&s))
        }
        "cargo" | "go" | "dotnet" | "swift" | "pip" | "pip3" | "uv" | "poetry" | "winget"
        | "brew" | "apt" | "apt-get" | "choco" | "scoop" | "gem" | "composer" | "bundle" => {
            let verb = if program == "uv" && verb == "pip" {
                after_verb.first().map_or("", String::as_str)
            } else {
                verb.as_str()
            };
            classify_verb(verb)
        }

        "apply_patch" => Behaviour::Editing,
        "rg" | "grep" | "egrep" | "findstr" | "find" | "fd" | "ag" | "select-string" | "sls" => {
            Behaviour::Searching
        }
        "cat" | "head" | "tail" | "less" | "more" | "type" | "bat" | "get-content" | "gc"
            if !args.iter().any(|a| a.starts_with('>')) =>
        {
            Behaviour::ReadingFile
        }
        _ => Behaviour::RunningCommand,
    }
}

fn classify_step_or_run(words: &[String], depth: u8) -> Behaviour {
    if words.is_empty() {
        Behaviour::RunningCommand
    } else {
        classify_step(words, depth + 1)
    }
}

fn is_python_run(program: &str, verb: &str) -> bool {
    matches!(program, "uv" | "poetry") && verb == "run"
}

/// Package-manager verbs and script names such as `test:unit`.
fn classify_verb(verb: &str) -> Behaviour {
    let first = verb.split([':', '-', '.']).next().unwrap_or(verb);
    match first {
        "test" | "tests" | "t" | "nextest" | "e2e" | "spec" => Behaviour::Testing,
        "build" | "b" | "check" | "clippy" | "compile" | "typecheck" | "publish" => {
            Behaviour::Building
        }
        "install" | "i" | "add" | "ci" | "get" | "restore" | "sync" | "upgrade" => {
            Behaviour::Installing
        }
        _ => Behaviour::RunningCommand,
    }
}

/// Skips options that come before the verb, as in `git -C some/path push`.
fn git_verb(args: &[String]) -> Option<&str> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "-C" || arg == "-c" {
            args.next();
        } else if !arg.starts_with('-') {
            return Some(arg);
        }
    }
    None
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn program_name(word: &str) -> String {
    let name = last_part(word).unwrap_or_default().to_ascii_lowercase();
    for extension in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stem) = name.strip_suffix(extension) {
            return stem.to_owned();
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use super::Behaviour::*;
    use super::*;

    #[test]
    fn commands_are_sorted() {
        let cases = [
            ("cargo test", Testing),
            ("cargo clippy --all-targets", Building),
            ("npm run test:unit", Testing),
            ("npm t", Testing),
            ("pnpm build", Building),
            ("yarn", Installing),
            ("npm run dev", RunningCommand),
            ("npx vitest run", Testing),
            ("uv run pytest -q", Testing),
            ("uv pip install requests", Installing),
            ("python -m pytest", Testing),
            ("python script.py", RunningCommand),
            ("CI=1 cargo test", Testing),
            ("timeout 60 cargo test", Testing),
            ("make test", Testing),
            ("make", Building),
            ("./gradlew assemble", Building),
            (r#""C:\Program Files\Git\cmd\git.exe" push"#, Pushing),
            (r#"& "C:\tools\cargo.exe" build"#, Building),
            ("git -C some/repo push origin main", Pushing),
            ("git status", RunningCommand),
            ("gh pr create --fill", OpeningPullRequest),
            ("gh pr list", RunningCommand),
            ("rg needle src", Searching),
            ("cat notes.txt", ReadingFile),
            ("cat > notes.txt", RunningCommand),
            ("ls -la", RunningCommand),
            ("", RunningCommand),
        ];
        for (command, expected) in cases {
            assert_eq!(classify_command(command), expected, "{command}");
        }
    }

    #[test]
    fn the_most_telling_step_wins() {
        let cases = [
            ("cargo test && git commit -m x && git push", Pushing),
            ("cd app; cargo test 2>&1 | tail -5", Testing),
            ("cd app && rg needle", Searching),
            ("cat log | grep error", ReadingFile),
            ("node app.js | grep error", RunningCommand),
            ("node app.js || grep error log", Searching),
        ];
        for (command, expected) in cases {
            assert_eq!(classify_command(command), expected, "{command}");
        }
    }

    #[test]
    fn commands_inside_a_shell_are_found() {
        assert_eq!(classify_command(r#"bash -lc "cargo test""#), Testing);
        assert_eq!(
            classify_command("pwsh -NoProfile -Command 'git push'"),
            Pushing
        );
    }

    #[test]
    fn text_is_not_mistaken_for_commands() {
        let quoted = r#"git commit -m "then; git push""#;
        let heredoc = "git commit -F - <<'EOF'\nfix\ngit push\nEOF";
        let here_string = "git commit -m @'\ndon't\ngit push\n'@";
        for command in [quoted, heredoc, here_string] {
            assert_eq!(classify_command(command), Committing, "{command}");
        }
        let after = "cat <<EOF\ngit push\nEOF\ncargo test";
        assert_eq!(classify_command(after), Testing);
    }

    #[test]
    fn endless_nesting_does_not_hang() {
        let command = "sudo ".repeat(10_000) + "cargo test";
        assert_eq!(classify_command(&command), RunningCommand);
    }

    #[test]
    fn tools_are_sorted_for_each_agent() {
        let cases = [
            ("Edit", Editing),
            ("apply_patch", Editing),
            ("Read", ReadingFile),
            ("view", ReadingFile),
            ("Grep", Searching),
            ("WebSearch", Researching),
            ("Agent", Delegating),
            ("spawn_agent", Delegating),
            ("AskUserQuestion", Answering),
            ("ExitPlanMode", ReviewingPlan),
            ("SomethingNew", Thinking),
            ("ToolSearch", Thinking),
            ("mcp__ccd_turn__update_plan", Thinking),
        ];
        for (tool, expected) in cases {
            assert_eq!(
                classify_tool(tool, None, None).behaviour,
                expected,
                "{tool}"
            );
        }
        for tool in ["Bash", "PowerShell", "shell", "exec_command"] {
            let activity = classify_tool(tool, None, Some("cargo test"));
            assert_eq!(activity.behaviour, Testing, "{tool}");
        }
    }

    #[test]
    fn only_the_file_name_is_kept() {
        let activity = classify_tool("Edit", Some(r"C:\clients\acme\src\main.rs"), None);
        assert_eq!(activity.file.as_deref(), Some("main.rs"));
    }

    #[test]
    fn connectors_get_readable_names() {
        let cases = [
            ("mcp__Blender__render", Some("Blender")),
            ("mcp__claude_ai_Notion__search", Some("Notion")),
            ("mcp__plugin_figma_figma__use", Some("Figma")),
            ("mcp__google-drive__read", Some("Google Drive")),
            ("mcp__13cceec3-ae12-41f6-afa1-1718b4ed080a__fetch", None),
        ];
        for (tool, expected) in cases {
            let activity = classify_tool(tool, None, None);
            assert_eq!(activity.behaviour, UsingConnector);
            assert_eq!(activity.connector.as_deref(), expected, "{tool}");
        }
    }
}
