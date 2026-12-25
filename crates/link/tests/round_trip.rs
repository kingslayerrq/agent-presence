use std::io::Write;
use std::time::{Duration, Instant};

use presence_core::{Agent, Context, Event, EventKind};
use presence_link::{Listener, MAX_MESSAGE_BYTES, Message, News, send};

const PATIENCE: Duration = Duration::from_millis(500);

fn pipe(test: &str) -> String {
    format!(
        r"\\.\pipe\agent-presence-test-{}-{test}",
        std::process::id()
    )
}

fn news(session: &str) -> Message {
    Message::News(Box::new(News {
        event: Event {
            agent: Agent::Claude,
            session: session.to_owned(),
            at: 1,
            kind: EventKind::PromptSubmitted,
            context: Context::default(),
        },
        record: None,
        version: "1.0.0".to_owned(),
    }))
}

#[tokio::test(flavor = "multi_thread")]
async fn many_hooks_at_once_all_get_through() {
    let name = pipe("many");
    let mut listener = Listener::bind(&name).unwrap();
    let senders: Vec<_> = (0..40)
        .map(|i| {
            let name = name.clone();
            std::thread::spawn(move || send(&name, &news(&i.to_string()), PATIENCE))
        })
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..senders.len() {
        let next = tokio::time::timeout(Duration::from_secs(5), listener.next());
        let Some(Message::News(news)) = next.await.unwrap() else {
            panic!("the listener stopped");
        };
        seen.insert(news.event.session);
    }
    assert_eq!(seen.len(), 40);
    for sender in senders {
        sender.join().unwrap().unwrap();
    }
}

#[test]
fn without_a_helper_sending_fails_at_once() {
    let start = Instant::now();
    assert!(send(&pipe("nobody"), &news("s"), PATIENCE).is_err());
    assert!(start.elapsed() < Duration::from_millis(100));
}

#[tokio::test(flavor = "multi_thread")]
async fn nonsense_is_ignored_and_does_not_stop_the_listener() {
    let name = pipe("nonsense");
    let mut listener = Listener::bind(&name).unwrap();
    for junk in [b"not json".to_vec(), vec![b'x'; MAX_MESSAGE_BYTES * 2]] {
        let mut raw = loop {
            match std::fs::OpenOptions::new().write(true).open(&name) {
                Ok(raw) => break raw,
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        };
        let _ = raw.write_all(&junk);
    }
    let good = news("good");
    let sent = good.clone();
    tokio::task::spawn_blocking(move || send(&name, &sent, PATIENCE))
        .await
        .unwrap()
        .unwrap();
    let next = tokio::time::timeout(Duration::from_secs(5), listener.next());
    assert_eq!(next.await.unwrap(), Some(good));
}

#[tokio::test]
async fn only_one_helper_can_listen() {
    let name = pipe("single");
    let _first = Listener::bind(&name).unwrap();
    assert!(Listener::bind(&name).is_err());
}
