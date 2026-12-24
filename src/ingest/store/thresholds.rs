//! The threshold signals of a batch: at most one signal for each rule and each issue in each
//! window.

use chrono::{DateTime, Duration, Utc};
use laravel::db::Transaction;

use super::{Signal, ThresholdRule, Touched, db_time, insert_signal, q, severity};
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

/// Writes at most one threshold signal for each rule and each issue in each window.
///
/// A rule with an environment or a minimum level counts only the events that match both. The level
/// of the issue is not enough: one `fatal` event raises it for months, and the key of a browser
/// project is public. Then the usual `warning` events pass a rule for `fatal`.
pub(super) async fn thresholds(
    tx: &mut Transaction<'_>,
    pg: bool,
    touched: &Touched<'_>,
    rules: &[ThresholdRule],
    now: &DateTime<Utc>,
    now_text: &str,
) -> laravel::Result<usize> {
    let mut written = 0;
    for ((project_id, issue_id), events) in touched {
        for rule in rules {
            if rule.project_id != *project_id || rule.count <= 0 || rule.window_minutes <= 0 {
                continue;
            }
            // The last event of the batch that the rule counts. A batch with no such event does not
            // change the count, so it needs no query.
            let min_severity = rule.min_level.map(Level::severity);
            let Some(event) = events.iter().rev().find(|event| {
                severity(&event.level) >= min_severity
                    && rule
                        .environment
                        .as_ref()
                        .is_none_or(|environment| event.environment.as_ref() == Some(environment))
            }) else {
                continue;
            };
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
            let template = match (&rule.environment, rule.min_level) {
                (None, None) => recent_events!(""),
                (Some(_), None) => recent_events!(" AND environment = ?"),
                (None, Some(_)) => recent_events!(" AND level IN (?, ?, ?, ?, ?, ?)"),
                (Some(_), Some(_)) => recent_events!(" AND environment = ? AND level IN (?, ?, ?, ?, ?, ?)"),
            };
            let mut recent = q(tx, pg, template).bind(*issue_id).bind(since.as_str());
            if let Some(environment) = &rule.environment {
                recent = recent.bind(environment.as_str());
            }
            if let Some(min_level) = rule.min_level {
                // One value for each level. A level below the minimum gives the minimum again.
                for level in Level::ALL {
                    let counted = if level.severity() >= min_level.severity() {
                        level
                    } else {
                        min_level
                    };
                    recent = recent.bind(counted.as_str());
                }
            }
            let count = recent.bind(rule.count).scalar::<i64>().await?.unwrap_or(0);
            if count >= rule.count {
                let data = serde_json::json!({
                    "count": count,
                    "window_minutes": rule.window_minutes,
                    "level": event.level,
                })
                .to_string();
                let signal = Signal {
                    alert_rule_id: Some(rule.id),
                    data: Some(data),
                    ..Signal::new(*project_id, *issue_id, "threshold", &event.event_id)
                };
                insert_signal(tx, pg, signal, now_text).await?;
                written += 1;
            }
        }
    }
    Ok(written)
}
