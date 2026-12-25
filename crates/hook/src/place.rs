//! Works out which project a folder belongs to by reading Git's own files,
//! which is far quicker than starting Git.

use std::fs;
use std::path::{Path, PathBuf};

use presence_core::last_part;

#[derive(Debug, Default, PartialEq)]
pub struct Place {
    pub project: Option<String>,
    pub branch: Option<String>,
}

/// `opened` is the folder the session was opened in, if the agent says so.
/// It names the project when there is no Git repository, because `cwd` moves
/// around as the agent works.
pub fn find(cwd: &Path, opened: Option<&Path>, home: Option<&Path>) -> Place {
    // The home folder is usually named after the person.
    let name = |folder: &Path| {
        let is_home = home.is_some_and(|home| same(folder, home));
        last_part(&folder.to_string_lossy()).filter(|_| !is_home)
    };
    match repository(cwd) {
        Some(repo) => Place {
            project: name(&repo.main_folder),
            branch: branch(&repo.git_dir),
        },
        None => Place {
            project: name(opened.unwrap_or(cwd)),
            branch: None,
        },
    }
}

struct Repository {
    /// For a worktree, the folder of the repository it was made from.
    main_folder: PathBuf,
    git_dir: PathBuf,
}

fn repository(cwd: &Path) -> Option<Repository> {
    let folder = cwd.ancestors().find(|f| f.join(".git").exists())?;
    let dot_git = folder.join(".git");
    if dot_git.is_dir() {
        return Some(Repository {
            main_folder: folder.to_owned(),
            git_dir: dot_git,
        });
    }
    // In worktrees and submodules, `.git` is a file that points elsewhere.
    let pointer = fs::read_to_string(&dot_git).ok()?;
    let git_dir = folder.join(pointer.strip_prefix("gitdir:")?.trim());
    let main_folder = fs::read_to_string(git_dir.join("commondir"))
        .ok()
        .and_then(|common| fs::canonicalize(git_dir.join(common.trim())).ok())
        .filter(|common| common.ends_with(".git"))
        .and_then(|common| common.parent().map(Path::to_owned))
        .unwrap_or_else(|| folder.to_owned());
    Some(Repository {
        main_folder,
        git_dir,
    })
}

fn branch(git_dir: &Path) -> Option<String> {
    let head = fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .map(str::to_owned)
}

/// Codex tidies its memories in sessions of its own, in a folder such as
/// `memories_v2`. They run hooks like any other session, but nobody asked for
/// them.
pub fn is_codex_memory_job(cwd: &Path, codex_folder: &Path) -> bool {
    let (Ok(cwd), Ok(codex)) = (fs::canonicalize(cwd), fs::canonicalize(codex_folder)) else {
        return false;
    };
    cwd.strip_prefix(codex)
        .ok()
        .and_then(|inside| inside.components().next())
        .is_some_and(|first| first.as_os_str().to_string_lossy().starts_with("memories"))
}

fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
