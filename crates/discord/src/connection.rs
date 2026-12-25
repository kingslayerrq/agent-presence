use std::time::Duration;
use std::{fmt, io, process};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::time::{Instant, sleep, timeout};

/// Discord adds a number from 0 to 9, one for each copy that is running.
pub const DISCORD_PIPE: &str = r"\\.\pipe\discord-ipc-";

const REPLY_LIMIT: Duration = Duration::from_secs(5);
/// Discord takes callers one at a time, so its line can be busy for a moment.
const BUSY_LIMIT: Duration = Duration::from_secs(2);
const PIPE_BUSY: i32 = 231;

/// Far more than any reply needs. Guards against reading nonsense as a length.
const MAX_FRAME: u32 = 1024 * 1024;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

#[derive(Debug)]
pub enum Problem {
    /// No Discord app on this computer is listening.
    NotRunning,
    /// Discord hung up, for example because the application ID is wrong.
    Refused(String),
    /// Discord is still connected but did not accept this card.
    Rejected(String),
    Lost(io::Error),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Problem::NotRunning => write!(f, "Discord is not running"),
            Problem::Refused(why) => write!(f, "Discord closed the connection: {why}"),
            Problem::Rejected(why) => write!(f, "Discord did not accept the card: {why}"),
            Problem::Lost(why) => write!(f, "lost the connection to Discord: {why}"),
        }
    }
}

impl std::error::Error for Problem {}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Problem::Lost(error)
    }
}

/// An open line to Discord. The card disappears when this is dropped.
pub struct Connection {
    pipe: NamedPipeClient,
    sent: u64,
}

impl Connection {
    /// `pipe` is [`DISCORD_PIPE`], except in tests.
    pub async fn open(pipe: &str, application: &str) -> Result<Self, Problem> {
        let pipe = reach(pipe).await?;
        let mut connection = Connection { pipe, sent: 0 };
        let hello = json!({ "v": 1, "client_id": application });
        connection.write(HANDSHAKE, &hello).await?;
        connection
            .reply(|message| message["evt"] == "READY")
            .await?;
        Ok(connection)
    }

    /// Shows an activity, or clears it with `None`. Returns the activity as
    /// Discord understood it, which shows what it kept and what it ignored.
    pub async fn show(&mut self, activity: Option<&Value>) -> Result<Value, Problem> {
        self.sent += 1;
        let nonce = self.sent.to_string();
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": process::id(), "activity": activity },
            "nonce": nonce,
        });
        self.write(FRAME, &command).await?;
        let mut reply = self.reply(|message| message["nonce"] == nonce).await?;
        if reply["evt"] == "ERROR" {
            return Err(Problem::Rejected(reason(&reply["data"])));
        }
        Ok(reply["data"].take())
    }

    /// Waits until Discord has something to say. Safe to stop waiting.
    pub(crate) async fn readable(&self) -> Result<(), Problem> {
        Ok(self.pipe.readable().await?)
    }

    /// Deals with what Discord said, if anything. This is how a closed Discord
    /// is noticed while the card stays the same.
    pub(crate) async fn attend(&mut self) -> Result<(), Problem> {
        let mut first = [0];
        match self.pipe.try_read(&mut first) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error.into()),
        }
        let rest = async {
            let mut kind = [first[0], 0, 0, 0];
            self.pipe.read_exact(&mut kind[1..]).await?;
            let message = self.body().await?;
            match u32::from_le_bytes(kind) {
                CLOSE => Err(Problem::Refused(reason(&message))),
                PING => self.write(PONG, &message).await,
                _ => Ok(()),
            }
        };
        timeout(REPLY_LIMIT, rest)
            .await
            .unwrap_or_else(|_| Err(io::Error::from(io::ErrorKind::TimedOut).into()))
    }

    /// Reads until the wanted message arrives, answering pings on the way.
    async fn reply(&mut self, wanted: impl Fn(&Value) -> bool) -> Result<Value, Problem> {
        let search = async {
            loop {
                let (kind, message) = self.read().await?;
                match kind {
                    CLOSE => return Err(Problem::Refused(reason(&message))),
                    PING => self.write(PONG, &message).await?,
                    FRAME if wanted(&message) => return Ok(message),
                    _ => {}
                }
            }
        };
        timeout(REPLY_LIMIT, search)
            .await
            .unwrap_or_else(|_| Err(io::Error::from(io::ErrorKind::TimedOut).into()))
    }

    async fn read(&mut self) -> Result<(u32, Value), Problem> {
        let kind = self.pipe.read_u32_le().await?;
        Ok((kind, self.body().await?))
    }

    async fn body(&mut self) -> Result<Value, Problem> {
        let length = self.pipe.read_u32_le().await?;
        if length > MAX_FRAME {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        let mut body = vec![0; length as usize];
        self.pipe.read_exact(&mut body).await?;
        Ok(serde_json::from_slice(&body).map_err(io::Error::from)?)
    }

    /// Sent in one piece, because Discord reads the header and body together.
    async fn write(&mut self, kind: u32, message: &Value) -> Result<(), Problem> {
        let body = message.to_string();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend(kind.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body.as_bytes());
        self.pipe.write_all(&frame).await?;
        Ok(())
    }
}

async fn reach(pipe: &str) -> Result<NamedPipeClient, Problem> {
    let give_up = Instant::now() + BUSY_LIMIT;
    loop {
        let mut busy = false;
        for n in 0..10 {
            match ClientOptions::new().open(format!("{pipe}{n}")) {
                Ok(open) => return Ok(open),
                Err(error) => busy |= error.raw_os_error() == Some(PIPE_BUSY),
            }
        }
        if !busy || Instant::now() > give_up {
            return Err(Problem::NotRunning);
        }
        sleep(Duration::from_millis(20)).await;
    }
}

fn reason(data: &Value) -> String {
    let message = data["message"].as_str().unwrap_or("no reason given");
    format!("{message} (code {})", data["code"])
}
