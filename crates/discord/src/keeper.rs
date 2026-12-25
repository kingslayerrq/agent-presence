use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;
use tokio::time::timeout;

use crate::connection::{Connection, Problem};

/// What should be on the profile, and under which Discord application.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub application: String,
    pub activity: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// There is nothing to show, so Discord is left alone.
    Off,
    NotRunning,
    Shown,
    Problem(String),
}

#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// Discord ignores updates that come too fast.
    pub between_updates: Duration,
    pub before_retry: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Pace {
            between_updates: Duration::from_secs(4),
            before_retry: Duration::from_secs(15),
        }
    }
}

/// Keeps the profile in step with `wanted` until its sender is dropped. Only
/// the latest card matters: those that come and go between updates are skipped.
/// Taking the card away never waits.
pub async fn keep(
    pipe: &str,
    mut wanted: watch::Receiver<Option<Wanted>>,
    status: watch::Sender<Status>,
    pace: Pace,
) {
    loop {
        let Some(first) = wanted.borrow_and_update().clone() else {
            status.send_replace(Status::Off);
            if wanted.changed().await.is_err() {
                return;
            }
            continue;
        };
        let ended = match Connection::open(pipe, &first.application).await {
            Ok(mut discord) => {
                hold(&mut discord, &first.application, &mut wanted, &status, pace).await
            }
            Err(problem) => Err(problem),
        };
        if wanted.has_changed().is_err() {
            return;
        }
        if let Err(problem) = ended {
            status.send_replace(match problem {
                Problem::NotRunning | Problem::Lost(_) => Status::NotRunning,
                other => Status::Problem(other.to_string()),
            });
            rest(&mut wanted, &first.application, pace.before_retry).await;
        }
    }
}

/// Returns when the card has been taken away on purpose.
async fn hold(
    discord: &mut Connection,
    application: &str,
    wanted: &mut watch::Receiver<Option<Wanted>>,
    status: &watch::Sender<Status>,
    pace: Pace,
) -> Result<(), Problem> {
    let mut shown = None;
    loop {
        let next = wanted.borrow_and_update().clone();
        let next = next.filter(|w| w.application == application);
        let Some(Wanted { activity, .. }) = next else {
            discord.show(None).await?;
            return Ok(());
        };
        if shown.as_ref() != Some(&activity) {
            match discord.show(Some(&activity)).await {
                Ok(_) => status.send_replace(Status::Shown),
                Err(Problem::Rejected(why)) => status.send_replace(Status::Problem(why)),
                Err(problem) => return Err(problem),
            };
            shown = Some(activity);
            rest(wanted, application, pace.between_updates).await;
            continue;
        }
        tokio::select! {
            changed = wanted.changed() => if changed.is_err() {
                discord.show(None).await?;
                return Ok(());
            },
            ready = discord.readable() => {
                ready?;
                discord.attend().await?;
            }
        }
    }
}

/// Waits, unless the card has to go.
async fn rest(wanted: &mut watch::Receiver<Option<Wanted>>, application: &str, time: Duration) {
    let must_go = |w: &Option<Wanted>| w.as_ref().is_none_or(|w| w.application != application);
    let _ = timeout(time, wanted.wait_for(must_go)).await;
}
