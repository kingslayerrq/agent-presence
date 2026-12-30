//! Decides what the Discord card says. No windows, no network, no files: the
//! caller passes in events, signals, settings and the time.

mod agent;
mod behaviour;
mod card;
mod classify;
mod config;
mod event;
mod model;
mod session;
mod summary;
mod template;

pub use agent::Agent;
pub use behaviour::Behaviour;
pub use card::{Button, Card, Signals, Voice, card};
pub use classify::{classify_command, classify_tool};
pub use config::{BehaviourRule, Config, Lines, Mode, ProjectRule, Show};
pub use event::{Activity, Context, Event, EventKind, last_part};
pub use session::{Session, Sessions};
pub use summary::checked_summary;
pub use template::VARIABLES;
