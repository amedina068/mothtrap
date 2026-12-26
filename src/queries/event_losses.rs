//! The events that the ingest refused or dropped, for the notice of the issue list, the REST API and
//! the MCP tools. `ingest::losses` writes the rows.

use laravel::db::{self, col};
use laravel::time::Timestamp;
use serde::{Serialize, Serializer};

use crate::ingest::losses::Reason;
use crate::models::ProjectId;
use crate::support::utc;

/// The notice shows the losses of this many hours.
pub const HOURS: i64 = 24;

/// The lost events of one reason (`ingest::losses::Reason`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Loss {
    pub reason: String,
    pub count: i64,
    /// The time of the newest lost event.
    #[serde(serialize_with = "as_iso")]
    pub last_at: Timestamp,
    /// What a person can do. Empty for a reason that this version does not know.
    pub fix: &'static str,
}

#[derive(db::FromRow)]
struct LossRow {
    reason: String,
    count: i64,
    last_at: Timestamp,
}

fn as_iso<S: Serializer>(time: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&utc::iso(*time))
}

/// The lost events of the project in the last 24 hours, the largest count first. An empty list means
/// that no event was lost.
pub async fn lately(project_id: ProjectId) -> laravel::Result<Vec<Loss>> {
    let since = utc::civil(Timestamp::from_second(
        laravel::now().timestamp().as_second() - HOURS * 3600,
    )?);
    let mut losses: Vec<LossRow> = db::table("project_event_losses")
        .select(["reason", "count", "last_at"])
        .filter(col("project_id").eq(project_id) & col("hour").ge(since))
        .get()
        .await?;

    // One row for each hour and reason: at most 24 x 7 rows.
    losses.sort_by(|a, b| a.reason.cmp(&b.reason));
    losses.dedup_by(|next, total| {
        let same = next.reason == total.reason;
        if same {
            total.count += next.count;
            total.last_at = total.last_at.max(next.last_at);
        }
        same
    });
    losses.sort_by_key(|loss| std::cmp::Reverse(loss.count));

    Ok(losses
        .into_iter()
        .map(|loss| Loss {
            fix: Reason::parse(&loss.reason).map_or("", Reason::fix),
            reason: loss.reason,
            count: loss.count,
            last_at: loss.last_at,
        })
        .collect())
}
