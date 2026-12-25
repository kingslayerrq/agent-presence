use std::path::{Path, PathBuf};
use std::{env, fs, io};

use crate::launch;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PROGRAM: &str = "agent-presence.exe";

/// Starts the helper from a copy outside the plugin, so that a running helper
/// never keeps an agent from updating or removing its plugin.
pub fn start_helper(folder: &Path) -> io::Result<()> {
    let program = copy_program(&env::current_exe()?, folder, VERSION)?;
    launch::start(&program, "helper", folder)
}

/// Two agents can bring different versions. The newest one stays.
fn copy_program(from: &Path, folder: &Path, version: &str) -> io::Result<PathBuf> {
    let bin = folder.join("bin");
    let (to, label) = (bin.join(PROGRAM), bin.join("version.txt"));
    let installed = fs::read_to_string(&label).unwrap_or_default();
    let current = to.exists()
        && match parse(&installed).cmp(&parse(version)) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => same(from, &to),
            std::cmp::Ordering::Greater => true,
        };
    if current || from == to {
        return Ok(to);
    }
    fs::create_dir_all(&bin)?;
    let mine = std::process::id();
    let fresh = bin.join(format!("new-{mine}.exe"));
    fs::copy(from, &fresh)?;
    // Windows lets a running program be renamed, but not replaced.
    let _ = fs::rename(&to, bin.join(format!("old-{mine}.exe")));
    fs::rename(&fresh, &to)?;
    fs::write(label, version)?;
    Ok(to)
}

/// Copying a file keeps the time it was last changed.
fn same(a: &Path, b: &Path) -> bool {
    let facts = |path: &Path| {
        let facts = fs::metadata(path).ok()?;
        Some((facts.len(), facts.modified().ok()?))
    };
    facts(a).is_some() && facts(a) == facts(b)
}

/// Removes earlier copies. One that still runs stays until next time.
pub fn tidy(folder: &Path) {
    for file in fs::read_dir(folder.join("bin")).into_iter().flatten() {
        let Ok(file) = file else { continue };
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("old-") && name.ends_with(".exe") {
            let _ = fs::remove_file(file.path());
        }
    }
}

pub fn is_newer(version: &str) -> bool {
    parse(version) > parse(VERSION)
}

fn parse(version: &str) -> Vec<u32> {
    let numbers = version.trim().split('.').map(str::parse);
    numbers.collect::<Result<_, _>>().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(parse("0.10.0") > parse("0.9.3"));
        assert!(parse("1.0.0\n") == parse("1.0.0"));
        assert!(!is_newer("") && !is_newer("nonsense") && !is_newer(VERSION));
        assert!(is_newer("999.0.0"));
    }

    #[test]
    fn the_newest_copy_stays() {
        let folder = env::temp_dir().join(format!("agent-presence-copy-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let source = |name: &str| {
            let path = folder.join(name);
            fs::write(&path, name).unwrap();
            path
        };
        let (old, new) = (source("one"), source("second"));
        let copied = |from: &Path, version: &str| {
            let to = copy_program(from, &folder, version).unwrap();
            fs::read_to_string(to).unwrap()
        };
        assert_eq!(copied(&old, "1.0.0"), "one");
        assert_eq!(copied(&new, "1.1.0"), "second");
        assert_eq!(
            copied(&old, "1.0.0"),
            "second",
            "an older plugin changes nothing"
        );
        assert_eq!(
            copied(&old, "1.1.0"),
            "one",
            "a rebuild of the same version"
        );
        tidy(&folder);
        let left = fs::read_dir(folder.join("bin")).unwrap().count();
        assert_eq!(left, 2, "the program and its version");
        fs::remove_dir_all(folder).unwrap();
    }
}
