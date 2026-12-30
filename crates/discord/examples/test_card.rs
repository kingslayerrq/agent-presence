//! Puts a made-up card on your Discord profile for a minute, then removes it.
//!
//! cargo run -p presence-discord --example test_card -- --show
//!
//! Without `--show` it only prints the card.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use presence_core::{Agent, Behaviour, Button, Card};
use presence_discord::{APPLICATION, Connection, DISCORD_PIPE, activity};

const SHOWN_FOR: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let show = std::env::args().skip(1).eq(["--show"]);
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
    let agent = Agent::Claude;
    let card = Card {
        agent,
        name: agent.name().into(),
        details: Some("✏️ Editing main.rs in test-project".into()),
        state: Some("Opus 5.6 · Test session".into()),
        large_image: agent.picture(),
        large_text: Some(agent.name().into()),
        small_image: Some(Behaviour::Editing.badge()),
        small_text: Some("Editing".into()),
        started_at: Some(now),
        button: Some(Button::get_your_own()),
    };
    let wanted = activity(&card);
    println!("Card:\n{wanted:#}\n");
    if !show {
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
