//! `{name}` inserts a value. `[...]` disappears when a value inside it is
//! empty, so `Editing[ {file}]` reads well with and without a file. A
//! backslash makes the next character ordinary.

use std::collections::BTreeMap;

pub const VARIABLES: [&str; 15] = [
    "activity",
    "agent",
    "nickname",
    "model",
    "project",
    "title",
    "branch",
    "file",
    "connector",
    "subagents",
    "working",
    "tokens",
    "busy",
    "others",
    "other_agents",
];

#[derive(Clone, Debug)]
pub(crate) struct Values(BTreeMap<&'static str, String>);

impl Values {
    pub(crate) fn new() -> Self {
        Values(VARIABLES.map(|name| (name, String::new())).into())
    }

    pub(crate) fn set(&mut self, name: &'static str, value: impl Into<String>) {
        debug_assert!(VARIABLES.contains(&name), "{name} is not in VARIABLES");
        self.0.insert(name, value.into());
    }
}

pub(crate) fn render(template: &str, values: &Values) -> String {
    struct Group {
        text: String,
        incomplete: bool,
    }

    let mut out = String::new();
    let mut group: Option<Group> = None;
    let mut chars = template.chars();

    while let Some(c) = chars.next() {
        let piece = match c {
            '[' if group.is_none() => {
                group = Some(Group {
                    text: String::new(),
                    incomplete: false,
                });
                continue;
            }
            ']' if group.is_some() => {
                if let Some(done) = group.take().filter(|g| !g.incomplete) {
                    out.push_str(&done.text);
                }
                continue;
            }
            '\\' => chars.next().map(String::from).unwrap_or_default(),
            '{' => match chars.as_str().split_once('}') {
                Some((name, rest)) => {
                    chars = rest.chars();
                    match values.0.get(name) {
                        Some(value) => {
                            if value.is_empty()
                                && let Some(group) = &mut group
                            {
                                group.incomplete = true;
                            }
                            value.clone()
                        }
                        // Left as typed, so a misspelt name is easy to spot.
                        None => format!("{{{name}}}"),
                    }
                }
                None => "{".to_owned(),
            },
            c => c.to_string(),
        };
        match &mut group {
            Some(group) => group.text.push_str(&piece),
            None => out.push_str(&piece),
        }
    }
    if let Some(unclosed) = group {
        out.push('[');
        out.push_str(&unclosed.text);
    }
    // A dropped group can leave its neighbour's separator at either end.
    out.trim_matches(|c: char| c.is_whitespace() || c == '·')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&'static str, &str)]) -> Values {
        let mut values = Values::new();
        for (name, value) in pairs {
            values.set(name, *value);
        }
        values
    }

    #[test]
    fn groups_vanish_when_a_value_is_missing() {
        let with = values(&[("file", "main.rs")]);
        assert_eq!(render("Editing[ {file}]", &with), "Editing main.rs");
        assert_eq!(render("Editing[ {file}]", &Values::new()), "Editing");
    }

    #[test]
    fn separators_do_not_dangle() {
        let template = "[{model}][ · {title}][ · {branch}]";
        let cases: [(&[(&str, &str)], &str); 3] = [
            (&[("title", "Fix login")], "Fix login"),
            (&[("model", "Opus")], "Opus"),
            (&[("model", "Opus"), ("branch", "main")], "Opus · main"),
        ];
        for (pairs, expected) in cases {
            assert_eq!(render(template, &values(pairs)), expected);
        }
    }

    #[test]
    fn values_are_never_treated_as_templates() {
        let sneaky = values(&[("title", "[{project}] {file}"), ("project", "secret")]);
        assert_eq!(render("{title}", &sneaky), "[{project}] {file}");
    }

    #[test]
    fn mistakes_stay_visible() {
        for template in ["{modle}", "a {model", "a [b"] {
            assert_eq!(render(template, &Values::new()), template);
        }
        assert_eq!(render(r"\[{agent}\]x", &Values::new()), "[]x");
    }
}
