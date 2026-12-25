//! Prints what the card can tell about you, each time it changes.

use std::time::{Duration, Instant};

fn main() {
    let started = Instant::now();
    let signals = presence_signals::start();
    let mut shown = String::new();
    loop {
        let now = signals.borrow().clone();
        let voice = match now.voice {
            None => String::new(),
            Some(v) if v.conversation => format!(", talking to {}", v.agent.name()),
            Some(v) => format!(", dictating to {}", v.agent.name()),
        };
        let front = now.active.map_or("no agent", |a| a.name());
        let typing = now.typed_at.map_or("", |_| ", typing");
        let line = format!("{front} in front{typing}{voice}");
        if line != shown {
            println!("{:>6.1}s  {line}", started.elapsed().as_secs_f32());
            shown = line;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
