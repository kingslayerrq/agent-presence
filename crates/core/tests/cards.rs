//! Feeds events in at one end and checks the card that comes out of the other.

use presence_core::*;

const MINUTE: u64 = 60_000;

const EVERYTHING: Show = Show {
    model: true,
    project: true,
    title: true,
    branch: true,
    file: true,
    connector: true,
    subagents: true,
    tokens: true,
    timer: true,
    button: true,
};

struct World {
    sessions: Sessions,
    signals: Signals,
    config: Config,
}

impl World {
    fn new() -> Self {
        World {
            sessions: Sessions::default(),
            signals: Signals::default(),
            config: Config {
                show: EVERYTHING,
                ..Config::default()
            },
        }
    }

    fn send(&mut self, agent: Agent, session: &str, at: u64, kind: EventKind) {
        self.sessions.apply(&Event {
            agent,
            session: session.to_owned(),
            at,
            kind,
            context: Context::default(),
        });
    }

    /// A busy session with every detail filled in.
    fn open(&mut self, agent: Agent, project: &str, at: u64) {
        self.sessions.apply(&Event {
            agent,
            session: project.to_owned(),
            at,
            kind: EventKind::PromptSubmitted,
            context: Context {
                model: Some("claude-opus-5-6".to_owned()),
                project: Some(project.to_owned()),
                title: Some(format!("{project}-title")),
                branch: Some(format!("{project}-branch")),
            },
        });
    }

    fn tool(&mut self, agent: Agent, project: &str, at: u64, activity: Activity) {
        self.send(agent, project, at, EventKind::ToolStarted(activity));
    }

    fn maybe_card(&self, now: u64) -> Option<Card> {
        card(&self.sessions, &self.signals, &self.config, now)
    }

    fn card(&self, now: u64) -> Card {
        self.maybe_card(now).unwrap()
    }

    fn details(&self, now: u64) -> String {
        self.card(now).details.unwrap()
    }
}

#[test]
fn nothing_running_means_no_card() {
    assert_eq!(World::new().maybe_card(0), None);
}

#[test]
fn one_session_fills_the_whole_card() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    let edit = classify_tool("Edit", Some(r"C:\work\app\src\main.rs"), None);
    world.tool(Agent::Claude, "app", 2_000, edit);

    assert_eq!(
        world.card(3_000),
        Card {
            agent: Agent::Claude,
            name: "Claude Code".to_owned(),
            details: Some("✏️ Editing main.rs in app".to_owned()),
            state: Some("Opus 5.6 · app-title".to_owned()),
            large_image: Agent::Claude.picture(),
            large_text: Some("Claude Code · app-branch".to_owned()),
            small_image: Some(Behaviour::Editing.badge()),
            small_text: Some("✏️ Editing main.rs".to_owned()),
            started_at: Some(1_000),
            button: Some(Button::get_your_own()),
        }
    );
}

#[test]
fn by_default_the_card_says_little_about_the_work() {
    let mut world = World::new();
    world.config = Config::default();
    world.open(Agent::Claude, "app", 0);
    world.sessions.set_tokens(Agent::Claude, "app", 48_321);
    let kind = EventKind::SubagentStarted("a".into());
    world.send(Agent::Claude, "app", 1_000, kind);
    let edit = classify_tool("Edit", Some("secret.rs"), None);
    world.tool(Agent::Claude, "app", 2_000, edit);
    let card = world.card(3_000);
    assert_eq!(card.details.as_deref(), Some("✏️ Editing in app"));
    assert_eq!(
        card.state.as_deref(),
        Some("👥 1 subagent · Opus 5.6 · 48k tokens")
    );
    assert_eq!(card.large_text.as_deref(), Some("Claude Code"));
    assert_eq!(card.small_text.as_deref(), Some("✏️ Editing"));
    assert_eq!(card.button, None);

    let mut call = Activity::from(Behaviour::UsingConnector);
    call.connector = Some("Secret".to_owned());
    world.tool(Agent::Claude, "app", 4_000, call);
    assert_eq!(world.details(5_000), "🔌 Using a connector in app");
}

#[test]
fn combined_leads_with_the_window_in_front_and_names_the_others() {
    let mut world = World::new();
    world.config.mode = Mode::Combined;
    world.open(Agent::Claude, "app", 1_000);
    world.open(Agent::Copilot, "api", 2_000);
    world.signals.active = Some(Agent::Claude);

    let card = world.card(3_000);
    assert_eq!(card.name, "Claude Code & GitHub Copilot");
    assert_eq!(card.details.as_deref(), Some("🧠 Thinking in app"));
    assert_eq!(card.state.as_deref(), Some("Claude Code · Opus 5.6"));

    world.signals.active = Some(Agent::Copilot);
    assert_eq!(world.details(3_000), "🧠 Thinking in api");

    world.open(Agent::Cursor, "web", 3_000);
    let card = world.card(4_000);
    assert_eq!(card.name, "Coding agents");
    assert_eq!(card.state.as_deref(), Some("🤹 Running 3 agents"));
}

#[test]
fn combined_with_one_agent_looks_like_a_single_card() {
    let mut world = World::new();
    world.config.mode = Mode::Combined;
    world.open(Agent::Claude, "app", 1_000);
    world.open(Agent::Claude, "site", 2_000);
    let card = world.card(3_000);
    assert_eq!(card.name, "Claude Code");
    assert_eq!(card.state.as_deref(), Some("Opus 5.6 · site-title"));
}

#[test]
fn two_busy_sessions_do_not_keep_swapping_places() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    world.open(Agent::Copilot, "api", 2_000);
    for at in (3_000..9_000).step_by(1_000) {
        let agent_and_project = if at % 2_000 == 0 {
            (Agent::Claude, "app")
        } else {
            (Agent::Copilot, "api")
        };
        let (agent, project) = agent_and_project;
        world.tool(agent, project, at, Behaviour::Testing.into());
        assert_eq!(world.card(at).agent, Agent::Copilot);
    }
}

#[test]
fn by_default_only_the_session_in_use_is_shown() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    world.open(Agent::Copilot, "api", 2_000);
    world.signals.active = Some(Agent::Claude);

    let card = world.card(3_000);
    assert_eq!(card.name, "Claude Code");
    assert_eq!(card.state.as_deref(), Some("Opus 5.6 · app-title"));
}

#[test]
fn rotate_gives_every_session_a_turn() {
    let mut world = World::new();
    world.config.mode = Mode::Rotate;
    world.open(Agent::Claude, "app", 0);
    world.open(Agent::Copilot, "api", 1);
    let turns: Vec<Agent> = (0..4).map(|i| world.card(i * 15_000 + 10).agent).collect();
    use Agent::{Claude, Copilot};
    assert_eq!(turns, [Claude, Copilot, Claude, Copilot]);
}

#[test]
fn pictures_can_be_replaced() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 0);
    assert_eq!(world.card(1).large_image, Agent::Claude.picture());
    let mine = "https://example.com/mine.png".to_owned();
    world.config.pictures = [(Agent::Claude, mine.clone())].into();
    assert_eq!(world.card(1).large_image, mine);
}

#[test]
fn the_second_line_shows_subagents_and_tokens() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 0);
    let state = |world: &World| world.card(3_000).state.unwrap();
    assert_eq!(
        state(&world),
        "Opus 5.6 · app-title",
        "nothing to count yet"
    );

    world.sessions.set_tokens(Agent::Claude, "app", 48_321);
    world.sessions.set_tokens(Agent::Copilot, "app", 1);
    assert_eq!(state(&world), "Opus 5.6 · 48k tokens · app-title");

    for (at, id) in [(1_000, "a"), (1_001, "b")] {
        let kind = EventKind::SubagentStarted(id.into());
        world.send(Agent::Claude, "app", at, kind);
    }
    let edit = classify_tool("Edit", Some("main.rs"), None);
    world.tool(Agent::Claude, "app", 2_000, edit);
    assert_eq!(
        state(&world),
        "👥 2 subagents · Opus 5.6 · 48k tokens · app-title"
    );

    world.config.show.subagents = false;
    world.config.show.model = false;
    assert_eq!(state(&world), "48k tokens · app-title");
    world.config.show.tokens = false;
    assert_eq!(state(&world), "app-title");
}

#[test]
fn directing_subagents_is_said_once() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 0);
    let kind = EventKind::SubagentStarted("a".into());
    world.send(Agent::Claude, "app", 1_000, kind);
    let card = world.card(20_000);
    assert_eq!(
        card.details.as_deref(),
        Some("👥 Directing 1 subagent in app")
    );
    assert_eq!(card.state.as_deref(), Some("Opus 5.6 · app-title"));
}

#[test]
fn what_you_do_comes_before_what_the_agent_does() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    world.signals.active = Some(Agent::Claude);

    world.signals.typed_at = Some(1_900);
    assert_eq!(world.details(2_000), "⌨️ Writing a prompt in app");
    world.send(Agent::Claude, "app", 1_950, EventKind::PromptSubmitted);
    assert_eq!(world.details(2_000), "🧠 Thinking in app", "it was sent");

    let mut voice = Voice {
        agent: Agent::Claude,
        conversation: false,
    };
    world.signals.voice = Some(voice.clone());
    assert_eq!(world.details(2_000), "🎙️ Dictating a prompt in app");
    voice.conversation = true;
    world.signals.voice = Some(voice);
    assert_eq!(world.details(2_000), "🗣️ Talking to Claude in app");

    world.signals = Signals {
        idle_ms: 6 * MINUTE,
        ..Signals::default()
    };
    assert_eq!(
        world.details(2_000),
        "🌙 Away, Claude is still working in app"
    );
}

#[test]
fn typing_in_one_agent_says_nothing_about_another() {
    let mut world = World::new();
    world.open(Agent::Copilot, "api", 1_000);
    world.signals.active = Some(Agent::Claude);
    world.signals.typed_at = Some(1_900);
    assert_eq!(world.details(2_000), "🧠 Thinking in api");
}

#[test]
fn a_finished_turn_is_read_and_then_goes_quiet() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 0);
    world.send(Agent::Claude, "app", 1_000, EventKind::TurnFinished);
    assert_eq!(world.details(2_000), "✅ Finished in app");
    world.signals.active = Some(Agent::Claude);
    assert_eq!(world.details(2_000), "👀 Reading the reply in app");
    assert_eq!(world.details(2 * MINUTE), "💤 Idle in app");

    assert!(
        world.maybe_card(20 * MINUTE).is_some(),
        "still in front of you"
    );
    world.signals.active = None;
    assert_eq!(world.maybe_card(20 * MINUTE), None);
}

#[test]
fn switched_off_behaviours_give_way_to_the_next_best() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    world.tool(Agent::Claude, "app", 2_000, Behaviour::Testing.into());
    let off = BehaviourRule {
        enabled: false,
        text: None,
    };
    world
        .config
        .behaviours
        .insert(Behaviour::Testing, off.clone());
    assert_eq!(world.details(3_000), "💻 Running a command in app");

    for behaviour in Behaviour::ALL {
        world.config.behaviours.insert(behaviour, off.clone());
    }
    let card = world.card(3_000);
    assert_eq!(card.details.as_deref(), Some("Using Claude in app"));
    assert_eq!(card.small_image, None);
}

#[test]
fn custom_text_can_use_every_variable() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    for name in VARIABLES {
        world.config.lines.details = format!("using {{{name}}}");
        let details = world.details(2_000);
        assert!(
            !details.contains('{'),
            "{name} was not filled in: {details}"
        );
    }
}

/// Everything on the card that could identify the project.
fn identifying(card: &Card) -> String {
    format!("{card:?}")
}

fn world_with_everything_on_show() -> World {
    let mut world = World::new();
    world.open(Agent::Claude, "acme", 1_000);
    let mut edit = classify_tool("Edit", Some("/work/acme/acme.rs"), None);
    edit.connector = Some("acme-connector".to_owned());
    world.tool(Agent::Claude, "acme", 2_000, edit);
    world.config.lines.details = "{activity} {project} {title} {branch} {file} {connector}".into();
    world
}

#[test]
fn restricted_projects_leave_no_trace() {
    let mut world = world_with_everything_on_show();
    assert!(identifying(&world.card(3_000)).contains("acme"));

    for rule in [ProjectRule::Private, ProjectRule::Rename("Other".into())] {
        world.config.projects = [("ACME".to_owned(), rule.clone())].into();
        let card = identifying(&world.card(3_000));
        assert!(!card.to_lowercase().contains("acme"), "{rule:?}: {card}");
    }

    world.open(Agent::Copilot, "public", 500);
    world.config.projects = [("acme".to_owned(), ProjectRule::Exclude)].into();
    let card = world.card(3_000);
    assert_eq!(
        card.name, "GitHub Copilot",
        "an excluded session is not even counted"
    );
    assert!(!identifying(&card).contains("acme"));
}

#[test]
fn every_switch_hides_its_own_detail() {
    type SwitchOff = fn(&mut Show);
    let switches: [(&str, SwitchOff); 5] = [
        ("acme ", |s| s.project = false),
        ("acme-title", |s| s.title = false),
        ("acme-branch", |s| s.branch = false),
        ("acme.rs", |s| s.file = false),
        ("acme-connector", |s| s.connector = false),
    ];
    for (secret, switch_off) in switches {
        let mut world = world_with_everything_on_show();
        assert!(identifying(&world.card(3_000)).contains(secret), "{secret}");
        switch_off(&mut world.config.show);
        assert!(
            !identifying(&world.card(3_000)).contains(secret),
            "{secret}"
        );
    }
}

#[test]
fn an_unnamed_project_is_private_once_any_project_is_restricted() {
    let mut world = World::new();
    world.sessions.apply(&Event {
        agent: Agent::Claude,
        session: "s".to_owned(),
        at: 0,
        kind: EventKind::PromptSubmitted,
        context: Context {
            title: Some("acme rewrite".to_owned()),
            ..Context::default()
        },
    });
    assert!(identifying(&world.card(1)).contains("acme"));
    world.config.projects = [("acme".to_owned(), ProjectRule::Private)].into();
    assert!(!identifying(&world.card(1)).contains("acme"));
}

#[test]
fn commands_never_reach_the_event() {
    let activity = classify_tool("Bash", None, Some("deploy --token hunter2 && cargo test"));
    let sent = serde_json::to_string(&activity).unwrap();
    assert_eq!(activity.behaviour, Behaviour::Testing);
    assert!(
        !sent.contains("hunter2") && !sent.contains("deploy"),
        "{sent}"
    );
}

#[test]
fn text_always_fits_discord() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 0);
    for (title, expected_units) in [("🚀".repeat(200), 127..=128), ("a\nb\tc".into(), 5..=5)] {
        world.config.lines.details = "{title}".into();
        world.sessions.apply(&Event {
            agent: Agent::Claude,
            session: "app".to_owned(),
            at: 1,
            kind: EventKind::SessionStarted,
            context: Context {
                title: Some(title),
                ..Context::default()
            },
        });
        let details = world.details(2);
        assert!(expected_units.contains(&details.encode_utf16().count()));
        assert!(!details.contains(char::is_control));
    }
    world.config.lines.details = "x".into();
    assert_eq!(world.card(2).details, None, "one character is rejected");
}

#[test]
fn a_summary_shows_only_when_switched_on_and_only_for_the_work_itself() {
    let mut world = World::new();
    world.open(Agent::Claude, "app", 1_000);
    world
        .sessions
        .set_summary(Agent::Claude, "app", 2_000, "🔐 Fixing the login page");
    let details = |world: &World, now| {
        let card = card(&world.sessions, &world.signals, &world.config, now).unwrap();
        card.details.unwrap()
    };
    assert_eq!(details(&world, 3_000), "🧠 Thinking in app");

    world.config.summary = true;
    assert_eq!(details(&world, 3_000), "🔐 Fixing the login page in app");
    for rule in [ProjectRule::Private, ProjectRule::Rename("Side".into())] {
        world.config.projects.insert("app".into(), rule);
        assert!(!details(&world, 3_000).contains("login"));
    }
    world.config.projects.clear();

    let asks = EventKind::ToolStarted(Behaviour::Answering.into());
    world.send(Agent::Claude, "app", 4_000, asks);
    assert!(
        !details(&world, 5_000).contains("login"),
        "it waits for you"
    );
    world.send(Agent::Claude, "app", 6_000, EventKind::TurnFinished);
    assert!(
        !details(&world, 7_000).contains("login"),
        "the work is over"
    );
}

#[test]
fn a_new_prompt_ends_the_summary_of_the_one_before() {
    let mut world = World::new();
    world.config.summary = true;
    world.open(Agent::Claude, "app", 1_000);
    let mut says = |at: u64, prompt: bool, line: Option<(u64, &str)>| {
        if prompt {
            world.send(Agent::Claude, "app", at, EventKind::PromptSubmitted);
        }
        if let Some((asked, line)) = line {
            world
                .sessions
                .set_summary(Agent::Claude, "app", asked, line);
        }
        let card = card(&world.sessions, &world.signals, &world.config, at + 1).unwrap();
        card.details.unwrap()
    };
    let first = "🔐 Fixing the login page in app";
    assert_eq!(
        says(2_000, false, Some((2_000, "🔐 Fixing the login page"))),
        first
    );
    assert_eq!(says(3_000, true, None), "🧠 Thinking in app");
    let late = Some((2_500, "Polishing the login page"));
    assert_eq!(
        says(4_000, false, late),
        "🧠 Thinking in app",
        "asked before the prompt"
    );
    let fresh = Some((4_500, "Writing the release notes"));
    assert_eq!(
        says(5_000, false, fresh),
        "✨ Writing the release notes in app"
    );
    let broken = Some((5_500, "See C:\\work\\app"));
    assert_eq!(says(6_000, false, broken), "🧠 Thinking in app");
}

#[test]
fn discord_takes_the_button() {
    let button = Button::get_your_own();
    assert!(button.label.encode_utf16().count() <= 32);
    assert!(button.link.starts_with("https://") && button.link.len() <= 512);
}
