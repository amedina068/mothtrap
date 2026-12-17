//! The event counts of issues for the charts. They read `issue_hourly_counts`, so they stay
//! correct after the retention job removes old events. The buckets are in UTC. The last bucket is
//! the current hour or day.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::time::{Timestamp, tz};
use serde::Serialize;

use crate::models::IssueId;
use crate::support::utc;

const HOURS: usize = 24;
const DAYS: usize = 14;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ChartPoint {
    pub time: String,
    pub count: i64,
}

/// The chart of one issue: 24 hourly buckets and 14 daily buckets, oldest first.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct IssueChart {
    pub hours: Vec<ChartPoint>,
    pub days: Vec<ChartPoint>,
}

#[derive(db::FromRow)]
struct HourCount {
    issue_id: IssueId,
    hour: Timestamp,
    count: i32,
}

/// The counts of the last 24 hours for each issue, oldest hour first.
pub async fn sparklines(issue_ids: &[IssueId]) -> laravel::Result<HashMap<IssueId, Vec<i64>>> {
    let mut result: HashMap<IssueId, Vec<i64>> = issue_ids.iter().map(|id| (*id, vec![0; HOURS])).collect();

    if issue_ids.is_empty() {
        return Ok(result);
    }

    let start = hour_start() - (HOURS as i64 - 1) * HOUR;

    for row in counts_since(issue_ids, start).await? {
        let index = (row.hour.as_second() - start).div_euclid(HOUR);

        if let (Some(buckets), Ok(index)) = (result.get_mut(&row.issue_id), usize::try_from(index))
            && index < HOURS
        {
            buckets[index] += i64::from(row.count);
        }
    }

    Ok(result)
}

/// The chart of the issue page.
pub async fn for_issue(issue_id: IssueId) -> laravel::Result<IssueChart> {
    let hour_start = hour_start() - (HOURS as i64 - 1) * HOUR;
    let now = laravel::now().timestamp().as_second();
    let day_start = now.div_euclid(DAY) * DAY - (DAYS as i64 - 1) * DAY;
    let mut hours = vec![0_i64; HOURS];
    let mut days = vec![0_i64; DAYS];

    for row in counts_since(&[issue_id], day_start).await? {
        let second = row.hour.as_second();

        if let Ok(index) = usize::try_from((second - hour_start).div_euclid(HOUR))
            && index < HOURS
        {
            hours[index] += i64::from(row.count);
        }

        if let Ok(index) = usize::try_from((second - day_start).div_euclid(DAY))
            && index < DAYS
        {
            days[index] += i64::from(row.count);
        }
    }

    Ok(IssueChart {
        hours: points(&hours, hour_start, HOUR, utc::FORMAT),
        days: points(&days, day_start, DAY, "%Y-%m-%d"),
    })
}

fn hour_start() -> i64 {
    laravel::now().timestamp().as_second().div_euclid(HOUR) * HOUR
}

async fn counts_since(issue_ids: &[IssueId], start_second: i64) -> laravel::Result<Vec<HourCount>> {
    let start = utc::civil(Timestamp::from_second(start_second)?);

    db::table("issue_hourly_counts")
        .select(["issue_id", "hour", "count"])
        .filter(col("issue_id").is_in(issue_ids))
        .filter(col("hour").ge(start))
        .get()
        .await
}

fn points(counts: &[i64], start: i64, step: i64, format: &str) -> Vec<ChartPoint> {
    counts
        .iter()
        .enumerate()
        .map(|(index, count)| {
            let time = Timestamp::from_second(start + index as i64 * step).expect("a chart bucket is a valid time");

            ChartPoint {
                time: tz::Offset::UTC.to_datetime(time).strftime(format).to_string(),
                count: *count,
            }
        })
        .collect()
}
