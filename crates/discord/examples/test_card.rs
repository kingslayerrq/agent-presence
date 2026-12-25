//! Puts a made-up card on your Discord profile for a minute, then removes it.
//!
//! cargo run -p presence-discord --example test_card -- claude --show
//!
//! Without `--show` it only prints the card. `claude` and `codex` are
//! the two cards to choose from.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use presence_core::{Agent, Behaviour, Card};
use presence_discord::{APPLICATION, Connection, DISCORD_PIPE, activity};

const SHOWN_FOR: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (agent, show) = match args.as_slice() {
        ["claude", rest @ ..] => (Agent::Claude, rest),
        ["codex", rest @ ..] => (Agent::Codex, rest),
        _ => return Err("say which card: claude or codex".into()),
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let card = if agent == Agent::Claude {
        Card {
            agent,
            name: "Claude Code".into(),
            details: Some("✏️ Editing main.rs in test-project".into()),
            state: Some("Opus 5.6 · Test session".into()),
            large_image: agent.picture(),
            large_text: Some("Claude Code".into()),
            small_image: Some(Behaviour::Editing.badge()),
            small_text: Some("Editing".into()),
            started_at: Some(now),
        }
    } else {
        Card {
            agent,
            name: "Codex".into(),
            details: Some("🧪 Running tests in test-project".into()),
            state: Some("GPT-6.3 Astra · Test session".into()),
            large_image: agent.picture(),
            large_text: Some("Codex".into()),
            small_image: Some(Behaviour::Testing.badge()),
            small_text: Some("Running tests".into()),
            started_at: Some(now),
        }
    };
    let wanted = activity(&card);
    println!("Card:\n{wanted:#}\n");
    if show != ["--show"] {
        println!("Nothing sent. Add --show to put it on your profile.");
        return Ok(());
    }

    let mut discord = Connection::open(DISCORD_PIPE, APPLICATION).await?;
    let kept = discord.show(Some(&wanted)).await?;
    println!("Discord accepted it as:\n{kept:#}\n");
    println!(
        "Look at your profile. It goes away in {} seconds.",
        SHOWN_FOR.as_secs()
    );
    tokio::time::sleep(SHOWN_FOR).await;
    discord.show(None).await?;
    println!("Removed.");
    Ok(())
}
