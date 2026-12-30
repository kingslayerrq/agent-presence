use std::collections::BTreeMap;

use crate::{Activity, Agent, Behaviour, Context, Event, EventKind, checked_summary};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;

/// Tools often finish in milliseconds. Keeping the last one on show stops the
/// card from flickering back to "Thinking" between them.
const LINGER: u64 = 6 * SECOND;
/// How long "Finished" shows before it becomes "Idle".
const SETTLE: u64 = MINUTE;
/// Agents also announce a permission they then grant by themselves. Only one
/// that lasts is waiting for you.
const BLINK: u64 = 3 * SECOND;
/// A session that claims to be busy but has been silent this long has
/// probably been closed without telling us.
const LOST: u64 = 30 * MINUTE;

#[derive(Clone, Debug)]
pub struct Session {
    pub agent: Agent,
    pub id: String,
    pub context: Context,
    pub started_at: u64,
    pub last_event_at: u64,
    pub last_prompt_at: u64,
    /// Tokens used so far, not counting text the model had read before.
    pub tokens: Option<u64>,
    /// A model's description of the task, and when it was asked for one.
    summary: Option<(u64, String)>,
    activity: Activity,
    /// What it was doing when it last asked for a permission.
    before_asking: Activity,
    busy: bool,
    /// Between a prompt and the end of the reply.
    in_turn: bool,
    /// When the turn last started or stopped, and when the activity last
    /// changed. Hooks can arrive out of order, so older news is ignored.
    turn_at: u64,
    activity_at: u64,
    tools: u32,
    tools_done_at: Option<u64>,
    /// When each subagent last started or stopped, and whether it is running.
    /// They can outlive the turn that started them.
    subagents: BTreeMap<String, (u64, bool)>,
}

impl Session {
    fn new(event: &Event) -> Self {
        Session {
            agent: event.agent,
            id: event.session.clone(),
            context: Context::default(),
            started_at: event.at,
            last_event_at: event.at,
            last_prompt_at: 0,
            tokens: None,
            summary: None,
            activity: Behaviour::Idle.into(),
            before_asking: Behaviour::Thinking.into(),
            busy: false,
            in_turn: false,
            turn_at: 0,
            activity_at: 0,
            tools: 0,
            tools_done_at: None,
            subagents: BTreeMap::new(),
        }
    }

    pub fn subagents(&self) -> usize {
        self.subagents
            .values()
            .filter(|(_, running)| *running)
            .count()
    }

    /// What the task you gave last is about. A new prompt may be about
    /// something else, so anything older no longer counts.
    pub fn summary(&self) -> Option<&str> {
        let (at, text) = self.summary.as_ref()?;
        (*at >= self.last_prompt_at).then_some(text)
    }

    pub fn is_busy(&self, now: u64) -> bool {
        (self.busy || self.subagents() > 0) && now.saturating_sub(self.last_event_at) < LOST
    }

    /// What the agent itself is doing, before looking at what you are doing.
    pub fn activity(&self, now: u64) -> Activity {
        if !self.is_busy(now) {
            let settled =
                self.busy || self.subagents() > 0 || now.saturating_sub(self.turn_at) >= SETTLE;
            return if settled {
                Behaviour::Idle.into()
            } else {
                self.activity.clone()
            };
        }
        let asking = self.activity.behaviour == Behaviour::Approving;
        let activity = if asking && now.saturating_sub(self.activity_at) < BLINK {
            &self.before_asking
        } else {
            &self.activity
        };
        let over = self.tools_done_at.is_some_and(|done| {
            activity.behaviour.waits_for_you() || now.saturating_sub(done) >= LINGER
        });
        let resting = !self.busy || over || activity.behaviour == Behaviour::Thinking;
        if !resting {
            activity.clone()
        } else if self.subagents() > 0 {
            Behaviour::Delegating.into()
        } else {
            Behaviour::Thinking.into()
        }
    }

    fn apply(&mut self, event: &Event) {
        if event.at >= self.last_event_at {
            self.context.absorb(&event.context);
            self.last_event_at = event.at;
        } else {
            // Late news may fill gaps but not overwrite anything newer.
            let mut merged = event.context.clone();
            merged.absorb(&self.context);
            self.context = merged;
            self.started_at = self.started_at.min(event.at);
        }

        match &event.kind {
            EventKind::SessionStarted | EventKind::SessionEnded => {}
            EventKind::PromptSubmitted => {
                self.last_prompt_at = self.last_prompt_at.max(event.at);
                self.change_turn(event.at, true, Behaviour::Thinking);
            }
            EventKind::TurnFinished => {
                self.change_turn(event.at, false, Behaviour::Finished);
            }
            EventKind::TurnFailed => {
                self.change_turn(event.at, false, Behaviour::Failed);
            }
            EventKind::Interrupted => {
                self.change_turn(event.at, false, Behaviour::Interrupted);
                self.subagents.clear();
            }
            EventKind::ToolStarted(activity) => {
                if self.change_activity(event.at, activity.clone()) {
                    self.tools += 1;
                }
            }
            EventKind::PermissionRequested => {
                let before = self.activity.clone();
                if self.change_activity(event.at, Behaviour::Approving.into())
                    && before.behaviour != Behaviour::Approving
                {
                    self.before_asking = before;
                }
            }
            EventKind::CompactStarted => {
                self.change_activity(event.at, Behaviour::Compacting.into());
            }
            EventKind::CompactFinished => {
                if self.activity.behaviour == Behaviour::Compacting {
                    // Asked for between turns, it goes back to waiting.
                    let next = if self.in_turn {
                        Behaviour::Thinking
                    } else {
                        Behaviour::Idle
                    };
                    self.change_activity(event.at, next.into());
                    self.busy = self.in_turn;
                }
            }
            EventKind::ToolFinished => {
                if event.at >= self.turn_at && self.tools > 0 {
                    self.tools -= 1;
                    if self.tools == 0 {
                        self.tools_done_at = Some(event.at);
                    }
                }
            }
            EventKind::SubagentStarted(id) => self.change_subagent(id, event.at, true),
            EventKind::SubagentFinished(id) => self.change_subagent(id, event.at, false),
            EventKind::SubagentActive => {
                // It could only carry on because you answered.
                if self.activity.behaviour == Behaviour::Approving {
                    self.change_activity(event.at, Behaviour::Thinking.into());
                }
            }
        }
    }

    fn change_turn(&mut self, at: u64, busy: bool, behaviour: Behaviour) -> bool {
        if at < self.turn_at {
            return false;
        }
        self.turn_at = at;
        self.activity_at = at;
        self.busy = busy;
        self.in_turn = busy;
        self.activity = behaviour.into();
        self.tools = 0;
        self.tools_done_at = None;
        true
    }

    fn change_subagent(&mut self, id: &str, at: u64, running: bool) {
        let latest = self.subagents.entry(id.to_owned()).or_default();
        if at >= latest.0 {
            *latest = (at, running);
        }
    }

    fn change_activity(&mut self, at: u64, activity: Activity) -> bool {
        if at < self.activity_at {
            return false;
        }
        self.activity_at = at;
        self.busy = true;
        self.activity = activity;
        self.tools_done_at = None;
        true
    }
}

/// Every session we have heard from and that has not ended.
#[derive(Debug, Default)]
pub struct Sessions {
    open: BTreeMap<(Agent, String), Session>,
    /// When sessions ended, so that a late hook cannot bring one back.
    ended: BTreeMap<(Agent, String), u64>,
}

impl Sessions {
    pub fn apply(&mut self, event: &Event) {
        let key = (event.agent, event.session.clone());
        if self.ended.get(&key).is_some_and(|ended| event.at <= *ended) {
            return;
        }
        if event.kind == EventKind::SessionEnded {
            self.open.remove(&key);
            self.ended.insert(key, event.at);
            return;
        }
        self.ended.remove(&key);
        self.open
            .entry(key)
            .or_insert_with(|| Session::new(event))
            .apply(event);
    }

    pub fn set_tokens(&mut self, agent: Agent, id: &str, tokens: u64) {
        if let Some(session) = self.open.get_mut(&(agent, id.to_owned())) {
            session.tokens = Some(tokens);
        }
    }

    /// Takes a line that a model wrote at that time. One that breaks a rule
    /// also clears the line before it, which is out of date by then.
    pub fn set_summary(&mut self, agent: Agent, id: &str, at: u64, line: &str) {
        if let Some(session) = self.open.get_mut(&(agent, id.to_owned()))
            && session.summary.as_ref().is_none_or(|(old, _)| at >= *old)
        {
            session.summary = checked_summary(line).map(|text| (at, text));
        }
    }

    /// Forgets sessions that have been silent for a day.
    pub fn prune(&mut self, now: u64) {
        let recent = |at: u64| now.saturating_sub(at) < 24 * 60 * MINUTE;
        self.open.retain(|_, s| recent(s.last_event_at));
        self.ended.retain(|_, at| recent(*at));
    }

    pub fn iter(&self) -> impl Iterator<Item = &Session> {
        self.open.values()
    }
}

#[cfg(test)]
mod tests {
    use super::Behaviour::*;
    use super::*;

    fn event(at: u64, kind: EventKind) -> Event {
        Event {
            agent: Agent::Claude,
            session: "s".to_owned(),
            at,
            kind,
            context: Context::default(),
        }
    }

    fn after(events: &[(u64, EventKind)]) -> Sessions {
        let mut sessions = Sessions::default();
        for (at, kind) in events {
            sessions.apply(&event(*at, kind.clone()));
        }
        sessions
    }

    fn doing(events: &[(u64, EventKind)], now: u64) -> Option<Behaviour> {
        after(events)
            .iter()
            .next()
            .map(|s| s.activity(now).behaviour)
    }

    fn tool(behaviour: Behaviour) -> EventKind {
        EventKind::ToolStarted(behaviour.into())
    }

    #[test]
    fn a_turn_runs_from_prompt_to_idle() {
        use EventKind::*;
        let events = [
            (0, SessionStarted),
            (1_000, PromptSubmitted),
            (2_000, tool(Editing)),
            (3_000, ToolFinished),
            (20_000, TurnFinished),
        ];
        assert_eq!(doing(&events[..1], 500), Some(Idle));
        assert_eq!(doing(&events[..2], 1_500), Some(Thinking));
        assert_eq!(doing(&events[..3], 2_500), Some(Editing));
        assert_eq!(doing(&events[..4], 4_000), Some(Editing), "lingers");
        assert_eq!(doing(&events[..4], 10_000), Some(Thinking));
        assert_eq!(doing(&events, 21_000), Some(Finished));
        assert_eq!(doing(&events, 90_000), Some(Idle));
    }

    #[test]
    fn a_tool_stays_until_every_parallel_tool_is_done() {
        use EventKind::*;
        let events = [
            (0, PromptSubmitted),
            (1, tool(Testing)),
            (2, tool(Testing)),
            (3, ToolFinished),
            (4, ToolFinished),
        ];
        assert_eq!(doing(&events[..4], 60_000), Some(Testing));
        assert_eq!(doing(&events, 60_000), Some(Thinking));
    }

    #[test]
    fn an_answered_question_goes_away_at_once() {
        use EventKind::*;
        let events = [
            (0, PromptSubmitted),
            (1, tool(Answering)),
            (5_000, ToolFinished),
        ];
        assert_eq!(doing(&events[..2], 4_000), Some(Answering));
        assert_eq!(doing(&events, 5_001), Some(Thinking));
    }

    #[test]
    fn late_hooks_do_not_rewrite_the_present() {
        use EventKind::*;
        let late_tool = [
            (0, PromptSubmitted),
            (100, TurnFinished),
            (50, tool(Editing)),
        ];
        assert_eq!(doing(&late_tool, 200), Some(Finished));

        let late_stop = [
            (0, PromptSubmitted),
            (1, SubagentStarted("a".to_owned())),
            (110, SubagentFinished("a".to_owned())),
            (100, TurnFinished),
        ];
        assert_eq!(doing(&late_stop, 200), Some(Finished));

        let stop_of_the_turn_before = [
            (0, PromptSubmitted),
            (100, PromptSubmitted),
            (90, TurnFinished),
        ];
        assert_eq!(doing(&stop_of_the_turn_before, 200), Some(Thinking));
    }

    #[test]
    fn a_late_hook_cannot_reopen_an_ended_session() {
        use EventKind::*;
        let ended = [
            (0, SessionStarted),
            (100, SessionEnded),
            (90, tool(Editing)),
        ];
        assert_eq!(doing(&ended, 200), None);

        let resumed = [(100, SessionEnded), (500, SessionStarted)];
        assert_eq!(doing(&resumed, 600), Some(Idle));
    }

    #[test]
    fn running_subagents_replace_thinking() {
        use EventKind::*;
        let events = [
            (0, PromptSubmitted),
            (1, SubagentStarted("a".to_owned())),
            (2, SubagentFinished("a".to_owned())),
        ];
        assert_eq!(doing(&events[..2], 10), Some(Delegating));
        assert_eq!(doing(&events, 10), Some(Thinking));
    }

    #[test]
    fn compacting_returns_to_whatever_was_going_on() {
        use EventKind::*;
        let between_turns = [
            (0, SessionStarted),
            (1, CompactStarted),
            (2, CompactFinished),
        ];
        assert_eq!(doing(&between_turns[..2], 1), Some(Compacting));
        assert_eq!(doing(&between_turns, 2), Some(Idle));
        let mid_turn = [
            (0, PromptSubmitted),
            (1, CompactStarted),
            (2, CompactFinished),
        ];
        assert_eq!(doing(&mid_turn, 2), Some(Thinking));
    }

    #[test]
    fn subagents_can_outlive_the_turn() {
        use EventKind::*;
        let a = || "a".to_owned();
        let events = [
            (0, PromptSubmitted),
            (1, SubagentStarted(a())),
            (100, TurnFinished),
            (200, SubagentFinished(a())),
        ];
        assert_eq!(doing(&events[..3], 150), Some(Delegating));
        assert_eq!(doing(&events, 250), Some(Finished));

        let stopped = [
            (0, PromptSubmitted),
            (1, SubagentStarted(a())),
            (2, Interrupted),
        ];
        assert_eq!(doing(&stopped, 10), Some(Behaviour::Interrupted));

        let out_of_order = [(20, SubagentFinished(a())), (10, SubagentStarted(a()))];
        assert_eq!(after(&out_of_order).iter().next().unwrap().subagents(), 0);
    }

    #[test]
    fn a_working_subagent_means_its_permission_was_granted() {
        use EventKind::*;
        let events = [
            (0, PromptSubmitted),
            (1, SubagentStarted("a".to_owned())),
            (2, PermissionRequested),
            (3, SubagentActive),
        ];
        assert_eq!(doing(&events[..3], 2 + BLINK), Some(Approving));
        assert_eq!(doing(&events, 3), Some(Delegating));
    }

    #[test]
    fn a_permission_the_agent_grants_itself_is_not_mentioned() {
        use EventKind::*;
        let events = [
            (0, PromptSubmitted),
            (10, tool(Testing)),
            (20, PermissionRequested),
            (30, PermissionRequested),
        ];
        assert_eq!(doing(&events, 40), Some(Testing));
        assert_eq!(doing(&events, 30 + BLINK), Some(Approving));
    }

    #[test]
    fn a_session_that_vanished_mid_turn_stops_being_busy() {
        let sessions = after(&[(0, EventKind::PromptSubmitted)]);
        let session = sessions.iter().next().unwrap();
        assert!(session.is_busy(LOST - 1));
        assert!(!session.is_busy(LOST));
        assert_eq!(session.activity(LOST).behaviour, Idle);
    }

    #[test]
    fn context_builds_up_and_late_news_only_fills_gaps() {
        let mut sessions = Sessions::default();
        let mut send = |at, model: Option<&str>, branch: Option<&str>| {
            let mut event = event(at, EventKind::SessionStarted);
            event.context.model = model.map(str::to_owned);
            event.context.branch = branch.map(str::to_owned);
            sessions.apply(&event);
        };
        send(10, Some("new"), None);
        send(20, None, None);
        send(5, Some("old"), Some("main"));
        let context = &sessions.iter().next().unwrap().context;
        assert_eq!(context.model.as_deref(), Some("new"));
        assert_eq!(context.branch.as_deref(), Some("main"));
    }

    #[test]
    fn old_sessions_are_forgotten() {
        let mut sessions = after(&[(0, EventKind::SessionStarted)]);
        sessions.prune(23 * 60 * MINUTE);
        assert_eq!(sessions.iter().count(), 1);
        sessions.prune(25 * 60 * MINUTE);
        assert_eq!(sessions.iter().count(), 0);
    }
}
