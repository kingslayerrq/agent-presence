//! Shows cards on Discord by talking to the Discord app on this computer.

mod activity;
mod connection;
mod keeper;

pub use activity::activity;
pub use connection::{Connection, DISCORD_PIPE, Problem};
pub use keeper::{Pace, Status, Wanted, keep};

/// The Discord application every copy of this uses. Not a secret.
pub const APPLICATION: &str = "1585806931854106646";
