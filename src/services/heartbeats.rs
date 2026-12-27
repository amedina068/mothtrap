//! The last time that the queue worker and the scheduler did work.
//!
//! The scheduler writes its own beat each minute and dispatches `RecordQueueHeartbeat`, which a
//! queue worker writes. `status` and `doctor` read the two values.
//!
//! The values live in the cache. The Docker image uses the database cache, so the web, worker and
//! scheduler processes share them. A heartbeat needs no table.

use laravel::cache;
use laravel::prelude::*;
use laravel::time::Timestamp;

pub const QUEUE: &str = "mothtrap:heartbeat:queue";

pub const SCHEDULER: &str = "mothtrap:heartbeat:scheduler";

/// The key that lives for [`START_SECONDS`] after a server start.
const STARTED: &str = "mothtrap:server-started";

/// The time after a server start in which no beat is normal. The scheduler runs at the next full
/// minute, and the queue worker then takes the heartbeat job.
const START_SECONDS: i64 = 120;

/// A beat older than this many seconds is stale.
pub const STALE_AFTER_SECONDS: i64 = 300;

/// Writes the current time, in ISO 8601. The cache needs a lifetime, so the beat keeps for ten
/// years, which is "forever" for a heartbeat.
pub async fn beat(key: &str) -> laravel::Result<()> {
    cache::put(key, laravel::now().timestamp().to_string(), 3650.days()).await?;

    Ok(())
}

/// Records the start of the server.
pub async fn server_started() -> laravel::Result<()> {
    cache::put(STARTED, true, START_SECONDS.seconds()).await?;

    Ok(())
}

/// Whether the server started less than two minutes ago. A cache error reads as no.
pub async fn is_starting() -> bool {
    cache::get::<bool>(STARTED).await.ok().flatten().unwrap_or(false)
}

/// The time of the last beat, or `None`. A cache error reads as no beat.
pub async fn last(key: &str) -> Option<Timestamp> {
    let value: Option<String> = cache::get(key).await.ok().flatten();

    value.and_then(|value| value.parse().ok())
}

/// Whether a beat is newer than [`STALE_AFTER_SECONDS`].
pub fn is_fresh(at: Option<Timestamp>) -> bool {
    at.is_some_and(|at| at.as_second() > laravel::now().timestamp().as_second() - STALE_AFTER_SECONDS)
}
