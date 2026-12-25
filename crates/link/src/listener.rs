use std::io;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::{MAX_MESSAGE_BYTES, Message};

/// A caller that connects and then says nothing is dropped after this long.
const READ_LIMIT: Duration = Duration::from_secs(2);

pub struct Listener {
    messages: mpsc::Receiver<Message>,
}

impl Listener {
    /// Fails if another helper is already listening.
    /// Must be called from within a Tokio runtime.
    pub fn bind(pipe: &str) -> io::Result<Self> {
        let first = ServerOptions::new()
            .first_pipe_instance(true)
            .access_outbound(false)
            .create(pipe)?;
        let (sender, messages) = mpsc::channel(256);
        tokio::spawn(accept(pipe.to_owned(), first, sender));
        Ok(Listener { messages })
    }

    pub async fn next(&mut self) -> Option<Message> {
        self.messages.recv().await
    }
}

async fn accept(
    name: String,
    mut waiting: NamedPipeServer,
    messages: mpsc::Sender<Message>,
) -> io::Result<()> {
    loop {
        let connected = waiting.connect().await;
        // The next caller needs a free end before this one is dealt with.
        let next = ServerOptions::new().access_outbound(false).create(&name)?;
        let caller = std::mem::replace(&mut waiting, next);
        if connected.is_err() {
            continue;
        }
        let messages = messages.clone();
        tokio::spawn(async move {
            if let Ok(Some(message)) = timeout(READ_LIMIT, read(caller)).await {
                let _ = messages.send(message).await;
            }
        });
    }
}

async fn read(caller: NamedPipeServer) -> Option<Message> {
    let mut bytes = Vec::new();
    let mut caller = caller.take(MAX_MESSAGE_BYTES as u64);
    // A caller that hangs up shows as a broken pipe, which is a normal end.
    if let Err(error) = caller.read_to_end(&mut bytes).await
        && error.kind() != io::ErrorKind::BrokenPipe
    {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}
