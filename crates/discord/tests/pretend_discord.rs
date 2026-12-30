//! Talks to a stand-in for Discord, so nothing here reaches a real profile.

use std::time::Duration;

use presence_core::{Agent, Button, Card};
use presence_discord::{Connection, Pace, Problem, Status, Wanted, activity, keep};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::sync::watch;
use tokio::task::JoinHandle;

fn pipe(test: &str) -> String {
    format!(
        r"\\.\pipe\agent-presence-discord-test-{}-{test}-",
        std::process::id()
    )
}

async fn hear(discord: &mut NamedPipeServer) -> (u32, Value) {
    let kind = discord.read_u32_le().await.unwrap();
    let length = discord.read_u32_le().await.unwrap();
    let mut body = vec![0; length as usize];
    discord.read_exact(&mut body).await.unwrap();
    (kind, serde_json::from_slice(&body).unwrap())
}

async fn say(discord: &mut NamedPipeServer, kind: u32, message: Value) {
    let body = message.to_string();
    discord.write_u32_le(kind).await.unwrap();
    discord.write_u32_le(body.len() as u32).await.unwrap();
    discord.write_all(body.as_bytes()).await.unwrap();
}

/// Starts a Discord that greets whoever connects, then answers with `answer`.
fn discord<F>(
    pipe: &str,
    answer: impl FnOnce(NamedPipeServer) -> F + Send + 'static,
) -> JoinHandle<()>
where
    F: Future<Output = ()> + Send,
{
    let mut server = ServerOptions::new().create(format!("{pipe}0")).unwrap();
    tokio::spawn(async move {
        server.connect().await.unwrap();
        let (kind, hello) = hear(&mut server).await;
        assert_eq!((kind, hello), (0, json!({ "v": 1, "client_id": "123" })));
        answer(server).await;
    })
}

async fn welcome(server: &mut NamedPipeServer) {
    say(
        server,
        1,
        json!({ "cmd": "DISPATCH", "evt": "READY", "data": {} }),
    )
    .await;
}

fn card() -> Card {
    Card {
        agent: Agent::Claude,
        name: "Claude Code".into(),
        details: Some("✏️ Editing main.rs in app".into()),
        state: None,
        large_image: "claude".into(),
        large_text: None,
        small_image: Some("editing".into()),
        small_text: None,
        started_at: Some(1_800_000_000_000),
        button: Some(Button::get_your_own()),
    }
}

#[tokio::test]
async fn a_card_is_shown_and_cleared() {
    let name = pipe("show");
    let server = discord(&name, |mut server| async move {
        welcome(&mut server).await;
        let (kind, shown) = hear(&mut server).await;
        assert_eq!((kind, &shown["cmd"]), (1, &json!("SET_ACTIVITY")));
        assert_eq!(shown["args"]["pid"], std::process::id());
        let activity = &shown["args"]["activity"];
        let expected = json!({
            "type": 0,
            "name": "Claude Code",
            "details": "✏️ Editing main.rs in app",
            "status_display_type": 2,
            "assets": { "large_image": "claude", "small_image": "editing" },
            "timestamps": { "start": 1_800_000_000_000_u64 },
            "buttons": [{
                "label": "Get your own Claude Code status",
                "url": "https://github.com/kingslayerrq/agent-presence",
            }],
        });
        assert_eq!(activity, &expected);

        // Discord may ask whether we are there, or mention other things first.
        say(&mut server, 3, json!({ "still": "there" })).await;
        assert_eq!(hear(&mut server).await, (4, json!({ "still": "there" })));
        say(&mut server, 1, json!({ "evt": "OTHER", "nonce": null })).await;
        say(
            &mut server,
            1,
            json!({ "evt": null, "data": activity, "nonce": shown["nonce"] }),
        )
        .await;

        let (_, cleared) = hear(&mut server).await;
        assert_eq!(cleared["args"]["activity"], Value::Null);
        assert_ne!(cleared["nonce"], shown["nonce"]);
        say(
            &mut server,
            1,
            json!({ "evt": null, "data": null, "nonce": cleared["nonce"] }),
        )
        .await;
    });
    let mut connection = Connection::open(&name, "123").await.unwrap();
    let kept = connection.show(Some(&activity(&card()))).await.unwrap();
    assert_eq!(kept["name"], "Claude Code");
    assert_eq!(connection.show(None).await.unwrap(), Value::Null);
    server.await.unwrap();
}

#[tokio::test]
async fn a_wrong_application_id_is_explained() {
    let name = pipe("id");
    let server = discord(&name, |mut server| async move {
        say(
            &mut server,
            2,
            json!({ "code": 4000, "message": "Invalid Client ID" }),
        )
        .await;
    });
    let problem = Connection::open(&name, "123").await.err().unwrap();
    assert!(matches!(&problem, Problem::Refused(why) if why.contains("Invalid Client ID")));
    server.await.unwrap();
}

#[tokio::test]
async fn a_rejected_card_does_not_end_the_connection() {
    let name = pipe("reject");
    let server = discord(&name, |mut server| async move {
        welcome(&mut server).await;
        let (_, bad) = hear(&mut server).await;
        let why = json!({ "code": 4000, "message": "details is too short" });
        say(
            &mut server,
            1,
            json!({ "evt": "ERROR", "data": why, "nonce": bad["nonce"] }),
        )
        .await;
        let (_, good) = hear(&mut server).await;
        say(
            &mut server,
            1,
            json!({ "evt": null, "data": {}, "nonce": good["nonce"] }),
        )
        .await;
    });
    let mut connection = Connection::open(&name, "123").await.unwrap();
    let problem = connection.show(Some(&json!({ "details": "x" }))).await;
    assert!(matches!(problem, Err(Problem::Rejected(why)) if why.contains("too short")));
    assert!(connection.show(Some(&activity(&card()))).await.is_ok());
    server.await.unwrap();
}

#[tokio::test]
async fn a_busy_line_is_tried_again() {
    let name = pipe("busy");
    let taken = ServerOptions::new().create(format!("{name}0")).unwrap();
    let _first_caller = ClientOptions::new().open(format!("{name}0")).unwrap();
    let opening = tokio::spawn({
        let name = name.clone();
        async move { Connection::open(&name, "123").await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!opening.is_finished(), "gave up while the line was busy");
    let server = discord(
        &name,
        |mut server| async move { welcome(&mut server).await },
    );
    assert!(opening.await.unwrap().is_ok());
    server.await.unwrap();
    drop(taken);
}

#[tokio::test]
async fn discord_being_closed_is_noticed() {
    let nobody = Connection::open(&pipe("nobody"), "123").await;
    assert!(matches!(nobody, Err(Problem::NotRunning)));

    let name = pipe("quit");
    let server = discord(
        &name,
        |mut server| async move { welcome(&mut server).await },
    );
    let mut connection = Connection::open(&name, "123").await.unwrap();
    server.await.unwrap();
    let lost = connection.show(None).await;
    assert!(matches!(lost, Err(Problem::Lost(_))));
}

const PACE: Pace = Pace {
    between_updates: Duration::from_millis(200),
    before_retry: Duration::from_millis(50),
};

fn wanted(details: &str) -> Option<Wanted> {
    Some(Wanted {
        application: "123".into(),
        activity: json!({ "details": details }),
    })
}

/// Hears the next card and accepts it.
async fn accept(server: &mut NamedPipeServer) -> Value {
    let (_, message) = hear(server).await;
    say(
        server,
        1,
        json!({ "evt": null, "data": {}, "nonce": message["nonce"] }),
    )
    .await;
    message["args"]["activity"]["details"].clone()
}

async fn becomes(status: &mut watch::Receiver<Status>, expected: Status) {
    let limit = Duration::from_secs(5);
    let reached = tokio::time::timeout(limit, status.wait_for(|s| *s == expected)).await;
    assert!(reached.is_ok(), "never became {expected:?}");
}

#[tokio::test]
async fn only_the_latest_card_is_sent_and_clearing_does_not_wait() {
    let name = pipe("latest");
    let (want, wants) = watch::channel(None);
    let (status, mut statuses) = watch::channel(Status::Off);
    let (told, mut heard) = tokio::sync::mpsc::unbounded_channel();
    let _server = discord(&name, |mut server| async move {
        welcome(&mut server).await;
        loop {
            let card = accept(&mut server).await;
            let stop = card.is_null();
            told.send((card, std::time::Instant::now())).unwrap();
            if stop {
                break;
            }
        }
    });
    let keeping = name.clone();
    tokio::spawn(async move { keep(&keeping, wants, status, PACE).await });

    want.send_replace(wanted("one"));
    let (first, at_first) = heard.recv().await.unwrap();
    for card in ["two", "three", "four"] {
        want.send_replace(wanted(card));
    }
    let (second, at_second) = heard.recv().await.unwrap();
    assert_eq!((first, second), (json!("one"), json!("four")));
    assert!(at_second - at_first >= Duration::from_millis(190));

    becomes(&mut statuses, Status::Shown).await;
    want.send_replace(None);
    let (cleared, at_cleared) = heard.recv().await.unwrap();
    assert_eq!(cleared, Value::Null);
    assert!(at_cleared - at_second < Duration::from_millis(150));
    becomes(&mut statuses, Status::Off).await;
}

#[tokio::test]
async fn the_card_comes_back_when_discord_does() {
    let name = pipe("restart");
    let (_want, wants) = watch::channel(wanted("still here"));
    let (status, mut statuses) = watch::channel(Status::Off);
    let keeping = name.clone();
    tokio::spawn(async move { keep(&keeping, wants, status, PACE).await });
    becomes(&mut statuses, Status::NotRunning).await;
    for _ in 0..2 {
        let server = discord(&name, |mut server| async move {
            welcome(&mut server).await;
            assert_eq!(accept(&mut server).await, "still here");
            // Discord checks on us, then quits without a word.
            tokio::time::sleep(Duration::from_millis(300)).await;
            say(&mut server, 3, json!({})).await;
            assert_eq!(hear(&mut server).await.0, 4);
        });
        becomes(&mut statuses, Status::Shown).await;
        server.await.unwrap();
        becomes(&mut statuses, Status::NotRunning).await;
    }
}
