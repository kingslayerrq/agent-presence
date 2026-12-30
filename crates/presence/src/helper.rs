//! Stays in the background while agents run.

use std::sync::Arc;
use std::time::Duration;
use std::{env, fs};

use presence_core::EventKind;
use presence_discord::{DISCORD_PIPE, Pace, Status, keep};
use presence_link::{Listener, Message, News};
use tokio::sync::watch;

use crate::engine::Engine;
use crate::page::Page;
use crate::settings::{self, Settings};
use crate::tokens::{self, Request};
use crate::{install, launch, now, pipe};

const MINUTE: u64 = 60_000;
/// A session this quiet no longer keeps the helper running. The next thing
/// that happens in it starts the helper again.
const QUIET: u64 = 60 * MINUTE;
/// Browsers slow a page down to one question a minute while it is hidden.
const PAGE_GONE: u64 = 2 * MINUTE;
/// How long to stay after the last reason to.
const GRACE: u64 = 2 * MINUTE;

pub fn run() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    if let Ok(runtime) = runtime {
        runtime.block_on(help());
        // Not waiting for anything else lets go of Discord at once, which
        // takes the card down.
        std::process::exit(0);
    }
}

async fn help() {
    // Only one helper can have the line to the hooks. The others leave.
    let Ok(mut listener) = Listener::bind(&pipe()) else {
        return;
    };
    let folder = settings::folder();
    install::tidy(&folder);
    let saved = Settings::load(&folder);
    let first_time = saved.is_none();
    // Tests put a pretend Discord here.
    let discord = env::var("AGENT_PRESENCE_DISCORD").unwrap_or_else(|_| DISCORD_PIPE.to_owned());
    let (wanted, wants) = watch::channel(None);
    let (status, statuses) = watch::channel(Status::Off);
    let engine = Arc::new(Engine::new(
        saved.unwrap_or_default(),
        folder,
        wanted,
        statuses,
    ));
    tokio::spawn(async move { keep(&discord, wants, status, Pace::default()).await });
    let page = Page::open(engine.clone()).await.ok();
    if first_time {
        // Nothing shows until it is switched on, so the page opens once to
        // say so. Saving leaves a file behind, which makes it once.
        let _ = engine.share(false);
        show(page.as_deref());
    }
    let counter = {
        let engine = engine.clone();
        tokens::start(move |agent, session, tokens| engine.count(agent, session, tokens))
    };
    let signals = presence_signals::start();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let mut needed_at = now();
    loop {
        tokio::select! {
            message = listener.next() => match message {
                Some(Message::News(news)) => {
                    if install::is_newer(&news.version) {
                        // The next hook starts the newer helper.
                        return;
                    }
                    if let Some(request) = count(&news, &engine) {
                        let _ = counter.send(request);
                    }
                    engine.hear(&news.event);
                }
                Some(Message::Summary(summary)) => engine.summarize(&summary),
                Some(Message::OpenSettings) => {
                    needed_at = now();
                    show(page.as_deref());
                }
                Some(Message::Quit) | None => return,
            },
            _ = tick.tick() => {
                let now = now();
                engine.look(signals.borrow().clone(), now);
                let page_open = page.as_ref().is_some_and(|p| now < p.seen() + PAGE_GONE);
                if page_open || engine.heard_since(now.saturating_sub(QUIET)) {
                    needed_at = now;
                } else if now > needed_at + GRACE {
                    return;
                }
            }
        }
        engine.publish();
    }
}

fn show(page: Option<&Page>) {
    let Some(page) = page else { return };
    match env::var_os("AGENT_PRESENCE_ADDRESS_FILE") {
        // Tests read the address instead.
        Some(file) => {
            let _ = fs::write(file, page.address());
        }
        None => launch::browse(&page.address()),
    }
}

/// The agent's record is opened only while token counts are switched on.
fn count(news: &News, engine: &Engine) -> Option<Request> {
    let key = (news.event.agent, news.event.session.clone());
    if news.event.kind == EventKind::SessionEnded {
        return Some(Request::Forget(key));
    }
    let record = news.record.as_ref().map(Into::into);
    engine
        .settings()
        .card
        .show
        .tokens
        .then_some(Request::Look(key, record))
}
