//! Project, branch and title lookup, on files laid out as the agents and Git
//! lay them out.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use presence_hook::place::{Place, find};
use presence_hook::title;
use serde_json::{Value, json};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "agent-presence-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn lines(&self, path: &str, records: &[Value]) -> PathBuf {
        let text: Vec<_> = records.iter().map(Value::to_string).collect();
        self.write(path, &(text.join("\n") + "\n"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn place(project: Option<&str>, branch: Option<&str>) -> Place {
    Place {
        project: project.map(str::to_owned),
        branch: branch.map(str::to_owned),
    }
}

#[test]
fn a_repository_names_the_project_from_any_folder_inside() {
    let f = Folder::new();
    f.write("app/.git/HEAD", "ref: refs/heads/feature/login\n");
    f.write("app/src/deep/x.rs", "");
    let inside = f.0.join("app/src/deep");
    let expected = place(Some("app"), Some("feature/login"));
    assert_eq!(find(&inside, None, None), expected);

    f.write(
        "app/.git/HEAD",
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904\n",
    );
    assert_eq!(find(&inside, None, None), place(Some("app"), None));
}

#[test]
fn a_worktree_belongs_to_its_repository() {
    let f = Folder::new();
    f.write("app/.git/HEAD", "ref: refs/heads/main\n");
    f.write("app/.git/worktrees/w1/HEAD", "ref: refs/heads/fix\n");
    f.write("app/.git/worktrees/w1/commondir", "../..\n");
    let git_dir = f.0.join("app/.git/worktrees/w1");
    f.write("trees/w1/.git", &format!("gitdir: {}\n", git_dir.display()));
    let found = find(&f.0.join("trees/w1"), None, None);
    assert_eq!(found, place(Some("app"), Some("fix")));
}

#[test]
fn without_git_the_opened_folder_names_the_project() {
    let f = Folder::new();
    f.write("notes/drafts/a.txt", "");
    let (opened, cwd) = (f.0.join("notes"), f.0.join("notes/drafts"));
    assert_eq!(find(&cwd, Some(&opened), None), place(Some("notes"), None));
    assert_eq!(find(&cwd, None, None), place(Some("drafts"), None));
}

#[test]
fn the_home_folder_is_never_named() {
    let f = Folder::new();
    f.write("someone/a.txt", "");
    let home = f.0.join("someone");
    assert_eq!(find(&home, None, Some(&home)), place(None, None));
    let shouted = PathBuf::from(home.to_string_lossy().to_uppercase());
    assert_eq!(find(&shouted, None, Some(&home)), place(None, None));
    f.write("someone/.git/HEAD", "ref: refs/heads/main\n");
    assert_eq!(find(&home, None, Some(&home)).project, None);
}

fn claude_says(text: &str) -> Value {
    json!({ "type": "user", "message": { "role": "user", "content": text } })
}

fn claude_title(title: &str) -> Value {
    json!({ "type": "custom-title", "customTitle": title, "sessionId": "s" })
}

#[test]
fn claude_titles_come_from_the_transcript() {
    let f = Folder::new();
    let filler = claude_says(&"x".repeat(200_000));
    let records = [
        claude_says("please sort out the login page"),
        claude_title("Old name"),
        filler,
        claude_title("Repair sign-in"),
    ];
    let path = f.lines("t.jsonl", &records);
    assert_eq!(title::claude(&path).as_deref(), Some("Repair sign-in"));
    assert_eq!(title::claude(Path::new("missing.jsonl")), None);
}

#[test]
fn codex_titles_come_from_the_index() {
    let f = Folder::new();
    let index = f.lines(
        "session_index.jsonl",
        &[
            json!({ "id": "a", "thread_name": "Old" }),
            json!({ "id": "a", "thread_name": "Repair sign-in" }),
            json!({ "id": "b", "thread_name": "Another" }),
        ],
    );
    let said = json!({ "type": "response_item", "payload": {
        "type": "message", "role": "user",
        "content": [{ "type": "input_text", "text": "please sort out the login page" }]
    }});
    let transcript = f.lines("rollout.jsonl", &[said]);
    let found = title::codex(&index, "a", &transcript);
    assert_eq!(found.as_deref(), Some("Repair sign-in"));
    assert_eq!(title::codex(&index, "c", &transcript), None);
}

#[test]
fn a_title_may_share_a_phrase_with_the_prompt() {
    let f = Folder::new();
    let prompt = "So I have been thinking that we could sort out the login page some time soon";
    let path = f.lines(
        "t.jsonl",
        &[claude_says(prompt), claude_title("The login page")],
    );
    assert_eq!(title::claude(&path).as_deref(), Some("The login page"));
}

#[test]
fn a_title_that_repeats_a_prompt_is_never_used() {
    let f = Folder::new();
    let prompt = "Fix the login page\n for Acme please";
    for copy in ["Fix the login page for Acme", "fix the LOGIN page…"] {
        let path = f.lines("t.jsonl", &[claude_says(prompt), claude_title(copy)]);
        assert_eq!(title::claude(&path), None, "{copy}");
    }
    let buried = "<note>\nsome context\n</note>\nFix the login page for Acme please, it is broken";
    for (said, copy) in [
        (buried, "Fix the login page"),
        ("ok, fix the login page", "Fix the login page"),
    ] {
        let path = f.lines("t.jsonl", &[claude_says(said), claude_title(copy)]);
        assert_eq!(title::claude(&path), None, "{copy}");
    }
    let unchecked = f.lines("empty.jsonl", &[claude_title("Cannot be compared")]);
    assert_eq!(title::claude(&unchecked), None);
}
