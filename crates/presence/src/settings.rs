use std::path::{Path, PathBuf};
use std::{env, fs, io};

use presence_core::Config;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Nothing reaches Discord until the person switches this on.
    pub share: bool,
    /// A Discord application of their own, instead of the shared one.
    pub application: Option<String>,
    /// Unix time in milliseconds. Kept here because the helper comes and goes.
    pub paused_until: u64,
    pub card: Config,
}

/// Everything we keep is in one folder in the home folder.
pub fn folder() -> PathBuf {
    env::var_os("AGENT_PRESENCE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(env::home_dir()?.join(".agent-presence")))
        .unwrap_or_default()
}

/// Every hook asks this, so it changes nothing, even if the file is broken.
pub fn shows_titles(folder: &Path) -> bool {
    glance(folder).is_some_and(|settings| settings.card.show.title)
}

/// Whether a summary of the work in this project would be seen by anyone.
/// Only then may a model be asked for one.
pub fn wants_summary(folder: &Path, project: Option<&str>, now: u64) -> bool {
    glance(folder).is_some_and(|settings| {
        settings.share && now >= settings.paused_until && settings.card.summarizes(project)
    })
}

fn glance(folder: &Path) -> Option<Settings> {
    let text = fs::read_to_string(folder.join("settings.json")).ok()?;
    serde_json::from_str(&text).ok()
}

impl Settings {
    /// `None` when there is no file yet.
    pub fn load(folder: &Path) -> Option<Self> {
        let file = folder.join("settings.json");
        let text = fs::read_to_string(&file).ok()?;
        let settings = serde_json::from_str(&text).unwrap_or_else(|_| {
            // The privacy rules in it cannot be read, so the defaults apply,
            // and those keep Discord off. The file is kept for repair.
            let _ = fs::rename(&file, folder.join("settings.broken.json"));
            Settings::default()
        });
        Some(settings.tidy())
    }

    /// Writes only what the person changed, so that better defaults in a later
    /// version reach everyone who kept the old ones.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let fresh = folder.join("settings.new");
        let mut changes = serde_json::to_value(self)?;
        drop_defaults(&mut changes, &serde_json::to_value(Settings::default())?);
        fs::write(&fresh, format!("{changes:#}\n"))?;
        fs::rename(fresh, folder.join("settings.json"))
    }

    /// Drops values that cannot work.
    pub fn tidy(mut self) -> Self {
        self.application = self.application.map(|id| id.trim().to_owned());
        self.application
            .take_if(|id| id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()));
        self.card
            .pictures
            .retain(|_, link| link.starts_with("https://"));
        self
    }
}

fn drop_defaults(value: &mut Value, default: &Value) {
    if let (Value::Object(value), Value::Object(default)) = (value, default) {
        value.retain(|name, value| {
            let default = default.get(name);
            if let Some(default) = default {
                drop_defaults(value, default);
            }
            let nothing_left = value.as_object().is_some_and(|v| v.is_empty());
            default != Some(value) && !(default.is_some() && nothing_left)
        });
    }
}

#[cfg(test)]
mod tests {
    use presence_core::{Agent, ProjectRule};

    use super::*;

    fn folder(test: &str) -> PathBuf {
        let name = format!("agent-presence-settings-{}-{test}", std::process::id());
        env::temp_dir().join(name)
    }

    #[test]
    fn settings_survive_a_restart() {
        let folder = folder("restart");
        assert_eq!(Settings::load(&folder), None);
        let mut settings = Settings {
            share: true,
            ..Settings::default()
        };
        settings
            .card
            .projects
            .insert("acme".into(), ProjectRule::Rename("Side project".into()));
        settings.save(&folder).unwrap();
        settings.save(&folder).unwrap();
        assert_eq!(Settings::load(&folder), Some(settings));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_summary_is_wanted_only_when_it_would_be_seen() {
        let folder = folder("summary");
        let wanted = |project| wants_summary(&folder, Some(project), 1_000);
        assert!(!wanted("app"), "no settings yet");
        let mut settings = Settings {
            share: true,
            ..Settings::default()
        };
        settings.save(&folder).unwrap();
        assert!(!wanted("app"), "off until it is switched on");
        settings.card.summary = true;
        for (name, rule) in [
            ("hidden", ProjectRule::Private),
            ("renamed", ProjectRule::Rename("Side project".into())),
            ("never", ProjectRule::Exclude),
        ] {
            settings.card.projects.insert(name.into(), rule);
        }
        settings.save(&folder).unwrap();
        assert!(wanted("app"));
        assert!(!wanted("hidden") && !wanted("renamed") && !wanted("never"));
        assert!(
            !wants_summary(&folder, None, 1_000),
            "it could be any of them"
        );
        settings.paused_until = 2_000;
        settings.save(&folder).unwrap();
        assert!(!wanted("app"), "paused");
        settings.paused_until = 0;
        settings.share = false;
        settings.save(&folder).unwrap();
        assert!(!wanted("app"), "nothing goes to Discord");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_changes_are_written() {
        let folder = folder("changes");
        let written = |settings: &Settings| -> Value {
            settings.save(&folder).unwrap();
            assert_eq!(Settings::load(&folder).as_ref(), Some(settings));
            let text = fs::read_to_string(folder.join("settings.json")).unwrap();
            serde_json::from_str(&text).unwrap()
        };
        let mut settings = Settings::default();
        assert_eq!(written(&settings), serde_json::json!({}));
        settings.card.show.title = true;
        settings.card.projects.insert("a".into(), ProjectRule::Show);
        let changed = serde_json::json!({
            "card": { "show": { "title": true }, "projects": { "a": "show" } }
        });
        assert_eq!(written(&settings), changed);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_turns_sharing_off_and_is_kept() {
        let folder = folder("damaged");
        fs::create_dir_all(&folder).unwrap();
        let text = r#"{ "share": true, "card": { "projects": { "acme": "exc"#;
        fs::write(folder.join("settings.json"), text).unwrap();
        assert!(!Settings::load(&folder).unwrap().share);
        let kept = fs::read_to_string(folder.join("settings.broken.json"));
        assert_eq!(kept.unwrap(), text);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_for_a_dropped_agent_costs_nothing_else() {
        let folder = folder("dropped");
        fs::create_dir_all(&folder).unwrap();
        let links =
            r#"{ "claude": "https://a.example/c.png", "codex": "https://a.example/x.png" }"#;
        let text = format!(r#"{{ "share": true, "card": {{ "pictures": {links} }} }}"#);
        fs::write(folder.join("settings.json"), text).unwrap();
        let settings = Settings::load(&folder).unwrap();
        assert!(settings.share);
        assert_eq!(
            settings.card.pictures.into_keys().collect::<Vec<_>>(),
            [Agent::Claude]
        );
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn values_that_cannot_work_are_dropped() {
        let mut settings = Settings {
            application: Some(" 123 ".into()),
            ..Settings::default()
        };
        settings.card.pictures = [
            (Agent::Claude, "file:///secret.png".into()),
            (Agent::Copilot, "https://example.com/a.png".into()),
        ]
        .into();
        let mut tidy = settings.tidy();
        assert_eq!(tidy.application.as_deref(), Some("123"));
        assert_eq!(tidy.card.pictures.len(), 1);
        tidy.application = Some("a secret".into());
        assert_eq!(tidy.tidy().application, None);
    }
}
