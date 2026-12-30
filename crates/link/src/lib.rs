//! Carries messages from the hooks to the helper over a Windows named pipe.
//! Each connection sends one message as JSON and closes.

#[cfg(feature = "listener")]
mod listener;

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::thread;
use std::time::{Duration, Instant};

use presence_core::{Agent, Event};
use serde::{Deserialize, Serialize};

#[cfg(feature = "listener")]
pub use listener::Listener;

/// No message comes close to this. Anything larger is not from a hook.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Message {
    News(Box<News>),
    Summary(Summary),
    /// Someone asked for the settings page.
    OpenSettings,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct News {
    pub event: Event,
    /// Where the agent keeps its own record of the session. The helper reads
    /// token counts from it, and this path goes no further than that.
    #[serde(default)]
    pub record: Option<String>,
    /// The version of the plugin that sent this.
    #[serde(default)]
    pub version: String,
}

/// One line about the task, written by a model at the person's wish. What the
/// model read to write it is not passed on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub agent: Agent,
    pub session: String,
    /// When the model was asked.
    pub at: u64,
    pub line: String,
}

const ERROR_PIPE_BUSY: i32 = 231;
/// Lets the helper know who is calling, but not act as them.
const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;

/// Pipe names are shared by everyone on the computer, so each person gets
/// their own.
pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let user: String = user
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!(r"\\.\pipe\agent-presence-{}", user.to_lowercase())
}

/// Sends one message. Fails at once when the helper is not running.
pub fn send(pipe: &str, message: &Message, patience: Duration) -> io::Result<()> {
    let deadline = Instant::now() + patience;
    let mut pipe = loop {
        let opened = OpenOptions::new()
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(pipe);
        match opened {
            // Another hook is connecting at this very moment.
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            result => break result?,
        }
    };
    pipe.write_all(&serde_json::to_vec(message)?)
}
