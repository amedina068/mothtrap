//! The threshold signals of a batch: at most one signal for each rule and each issue in each
//! window.

use chrono::{DateTime, Duration, Utc};
use laravel::db::{self, Transaction};

use super::{Counted, Signal, ThresholdRule, Touched, db_time, insert_signal, mark_browser, q, severity};
use crate::models::Level;

/// The query that counts the events of an issue in a window, with one more filter.
macro_rules! recent_events {
    ($filter:literal) => {
        concat!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? AND received_at >= ?ts",
            $filter,
            " LIMIT ?) AS recent"
        )
    };
}

/// The query that adds the events with no details (`issue_sampled_counts`) in a window.
macro_rules! recent_sampled {
    ($filter:literal) => {
        concat!(
            "SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM issue_sampled_counts \
             WHERE issue_id = ? AND bucket >= ?ts",
            $filter
        )
    };
}

/// Writes at most one threshold signal for each rule and each issue in each window. Returns the
/// issue and the event of each signal.
///
/// A rule with an environment or a minimum level counts only the events that match both. The level
/// of the issue is not enough: one `fatal` event raises it for months, and the key of a browser
/// project is public. Then the usual `warning` events pass a rule for `fatal`.
pub(super) async fn thresholds<'a>(
    tx: &mut Transaction<'_>,
    pg: bool,
    touched: &Touched<'a>,
    rules: &[ThresholdRule],
    now: &DateTime<Utc>,
    now_text: &str,
) -> laravel::Result<Vec<(i64, Counted<'a>)>> {
    let mut fired_events = Vec::new();
    for ((project_id, issue_id), events) in touched {
        for rule in rules {
            if rule.project_id != *project_id || rule.count <= 0 || rule.window_minutes <= 0 {
                continue;
            }
            // The last event of the batch that the rule counts. A batch with no such event does not
            // change the count, so it needs no query.
            let min_severity = rule.min_level.map(Level::severity);
            let Some(counted) = events.iter().rev().find(|counted| {
                let event = counted.event;
                severity(&event.level) >= min_severity
                    && rule
                        .environment
                        .as_ref()
                        .is_none_or(|environment| event.environment.as_ref() == Some(environment))
            }) else {
                continue;
            };
            let event = counted.event;
            let since = db_time(&(*now - Duration::minutes(rule.window_minutes)));
            let fired = q(
                tx,
                pg,
                "SELECT 1 FROM issue_signals WHERE alert_rule_id = ? AND issue_id = ? \
                 AND kind = 'threshold' AND created_at >= ?ts LIMIT 1",
            )
            .bind(rule.id)
            .bind(*issue_id)
            .bind(since.as_str())
            .select_one()
            .await?
            .is_some();
            if fired {
                continue;
            }
            let (events_sql, sampled_sql) = match (&rule.environment, rule.min_level) {
                (None, None) => (recent_events!(""), recent_sampled!("")),
                (Some(_), None) => (
                    recent_events!(" AND environment = ?"),
                    recent_sampled!(" AND environment = ?"),
                ),
                (None, Some(_)) => (
                    recent_events!(" AND level IN (?, ?, ?, ?, ?, ?)"),
                    recent_sampled!(" AND level IN (?, ?, ?, ?, ?, ?)"),
                ),
                (Some(_), Some(_)) => (
                    recent_events!(" AND environment = ? AND level IN (?, ?, ?, ?, ?, ?)"),
                    recent_sampled!(" AND environment = ? AND level IN (?, ?, ?, ?, ?, ?)"),
                ),
            };
            let stored = bind_filters(q(tx, pg, events_sql), rule, *issue_id, &since)
                .bind(rule.count)
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
            // The rows are for 10 seconds, so the 10 seconds that start before the window do not
            // count. The count can then be low by a part of 10 seconds, never high.
            let sampled = bind_filters(q(tx, pg, sampled_sql), rule, *issue_id, &since)
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
            let count = (stored + sampled).min(rule.count);
            if count >= rule.count {
                let mut data = serde_json::json!({
                    "count": count,
                    "window_minutes": rule.window_minutes,
                    "level": event.level,
                });
                mark_browser(&mut data, event);
                let signal = Signal {
                    alert_rule_id: Some(rule.id),
                    data: Some(data.to_string()),
                    ..Signal::new(*project_id, *issue_id, "threshold", &event.event_id)
                };
                insert_signal(tx, pg, signal, now_text).await?;
                fired_events.push((*issue_id, *counted));
            }
        }
    }
    Ok(fired_events)
}

/// Binds the issue, the start of the window and the filters of the rule.
fn bind_filters<'q>(query: db::Query<'q>, rule: &ThresholdRule, issue_id: i64, since: &str) -> db::Query<'q> {
    let mut query = query.bind(issue_id).bind(since.to_owned());
    if let Some(environment) = &rule.environment {
        query = query.bind(environment.clone());
    }
    if let Some(min_level) = rule.min_level {
        // One value for each level. A level below the minimum gives the minimum again.
        for level in Level::ALL {
            let counted = if level.severity() >= min_level.severity() {
                level
            } else {
                min_level
            };
            query = query.bind(counted.as_str());
        }
    }
    query
}
