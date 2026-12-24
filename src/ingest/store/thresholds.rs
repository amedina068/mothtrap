//! The threshold signals of a batch: at most one signal for each rule and each issue in each
//! window.

use chrono::{DateTime, Duration, Utc};
use laravel::db::Transaction;

use super::{Signal, ThresholdRule, Touched, db_time, insert_signal, q, severity};
use crate::models::Level;

/// Writes at most one threshold signal for each rule and each issue in each window. An issue below
/// the minimum level of the rule gets no signal. Else that signal uses the window, and the issue
/// sends no alert when it gets worse in the same window.
pub(super) async fn thresholds(
    tx: &mut Transaction<'_>,
    pg: bool,
    touched: &Touched,
    rules: &[ThresholdRule],
    now: &DateTime<Utc>,
    now_text: &str,
) -> laravel::Result<usize> {
    let mut written = 0;
    for ((project_id, issue_id), touch) in touched {
        for rule in rules {
            if rule.project_id != *project_id || rule.count <= 0 || rule.window_minutes <= 0 {
                continue;
            }
            if severity(&touch.level) < rule.min_level.map(Level::severity) {
                continue;
            }
            // The dispatcher compares the environment of this event with the environment of the
            // rule. A batch with no event of the environment does not change the count.
            let event_id = match &rule.environment {
                Some(environment) => touch.by_environment.get(environment),
                None => Some(&touch.event_id),
            };
            let Some(event_id) = event_id else {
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
            let count = match &rule.environment {
                Some(environment) => {
                    q(
                        tx,
                        pg,
                        "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? \
                         AND received_at >= ?ts AND environment = ? LIMIT ?) AS recent",
                    )
                    .bind(*issue_id)
                    .bind(since.as_str())
                    .bind(environment.as_str())
                    .bind(rule.count)
                    .scalar::<i64>()
                    .await?
                }
                None => {
                    q(
                        tx,
                        pg,
                        "SELECT COUNT(*) FROM (SELECT 1 FROM events WHERE issue_id = ? \
                         AND received_at >= ?ts LIMIT ?) AS recent",
                    )
                    .bind(*issue_id)
                    .bind(since.as_str())
                    .bind(rule.count)
                    .scalar::<i64>()
                    .await?
                }
            }
            .unwrap_or(0);
            if count >= rule.count {
                let data = serde_json::json!({
                    "count": count,
                    "window_minutes": rule.window_minutes,
                })
                .to_string();
                let signal = Signal {
                    alert_rule_id: Some(rule.id),
                    data: Some(data),
                    ..Signal::new(*project_id, *issue_id, "threshold", event_id)
                };
                insert_signal(tx, pg, signal, now_text).await?;
                written += 1;
            }
        }
    }
    Ok(written)
}
