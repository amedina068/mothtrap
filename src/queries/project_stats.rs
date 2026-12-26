//! The counts on each card of the project list. The list sends them as a deferred prop, so the
//! project names show before these queries end.

use std::collections::HashMap;

use laravel::db;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};
use serde::Serialize;

use crate::models::{Issue, ProjectId};

/// The hours in a sparkline.
const HOURS: usize = 24;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProjectStats {
    pub id: ProjectId,
    pub unresolved_count: i64,
    pub events_24h: i64,
    /// The event counts of the last 24 hours, oldest hour first.
    pub sparkline: Vec<i64>,
    /// `YYYY-MM-DDTHH:MM:SSZ` in UTC.
    pub last_seen: Option<String>,
}

#[derive(db::FromRow)]
struct IssueTotals {
    project_id: ProjectId,
    unresolved: i64,
    last_seen: Option<Timestamp>,
}

#[derive(db::FromRow)]
struct HourTotal {
    project_id: ProjectId,
    hour: Timestamp,
    total: i64,
}

pub async fn for_projects(project_ids: Vec<ProjectId>) -> laravel::Result<Vec<ProjectStats>> {
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }

    let deleted = Issue::DELETED_STATUS;
    let totals: HashMap<ProjectId, IssueTotals> = db::query!(
        "SELECT project_id, \
         SUM(CASE WHEN status = 'unresolved' THEN 1 ELSE 0 END) AS unresolved, \
         MAX(last_seen) AS last_seen \
         FROM issues WHERE project_id IN ({...project_ids}) AND status <> {deleted} GROUP BY project_id"
    )
    .select_as::<IssueTotals>()
    .await?
    .into_iter()
    .map(|row| (row.project_id, row))
    .collect();

    let mut sparklines = sparklines(&project_ids).await?;

    Ok(project_ids
        .iter()
        .map(|id| {
            let sparkline = sparklines.remove(id).unwrap_or_else(|| vec![0; HOURS]);
            let issues = totals.get(id);

            ProjectStats {
                id: *id,
                unresolved_count: issues.map_or(0, |issues| issues.unresolved),
                events_24h: sparkline.iter().sum(),
                sparkline,
                last_seen: issues
                    .and_then(|issues| issues.last_seen)
                    .map(|time| time.format("%Y-%m-%dT%H:%M:%SZ")),
            }
        })
        .collect())
}

/// The events of the last 24 hours of each project, from the hourly counts, oldest hour first.
async fn sparklines(project_ids: &[ProjectId]) -> laravel::Result<HashMap<ProjectId, Vec<i64>>> {
    let start_second = laravel::now().timestamp().as_second().div_euclid(3600) * 3600 - (HOURS as i64 - 1) * 3600;
    let start = Timestamp::from_second(start_second)?;
    // A wall-clock UTC value, so SQLite compares it as `YYYY-MM-DD HH:MM:SS` text like the ingest.
    let start_utc: civil::DateTime = tz::Offset::UTC.to_datetime(start);
    let project_ids = project_ids.to_vec();

    let rows = db::query!(
        "SELECT project_id, hour, SUM(count) AS total FROM issue_hourly_counts \
         WHERE project_id IN ({...project_ids}) AND hour >= {start_utc} GROUP BY project_id, hour"
    )
    .select_as::<HourTotal>()
    .await?;

    let mut sparklines: HashMap<ProjectId, Vec<i64>> = HashMap::new();

    for row in rows {
        let index = (row.hour.as_second() - start_second).div_euclid(3600);

        if let Ok(index) = usize::try_from(index)
            && index < HOURS
        {
            sparklines.entry(row.project_id).or_insert_with(|| vec![0; HOURS])[index] += row.total;
        }
    }

    Ok(sparklines)
}
