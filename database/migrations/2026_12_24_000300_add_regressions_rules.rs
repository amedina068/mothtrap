//! Adds the alert rule "Regressions" to the projects of an earlier version. A new project gets this
//! rule at its create (`actions::alert_rules::create_default_rules`).
//!
//! A project gets the rule only when its "New issues" rule still has each value of the create, and
//! when it has no rule for regressions. Else a person already decided on the rules of the project.
//! The new rule gets the channels of the "New issues" rule.
//!
//! The two statements read and write all the projects at one time, in the transaction of the
//! migration. The migration adds rows only, and the ingest reads only the threshold rules, so
//! `EXPECTED_MIGRATION` in src/ingest/store/schema.rs does not change.

use laravel::db::{self, Transaction};
use laravel::time::{Timestamp, tz};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let active = true;
    // Whole seconds in UTC, the format of the time columns (docs/schema.md).
    let now = tz::Offset::UTC.to_datetime(Timestamp::from_second(laravel::now().timestamp().as_second())?);
    // Each rule of this migration has a higher id.
    let last_id = db::query!(tx, "SELECT COALESCE(MAX(id), 0) FROM alert_rules")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();

    db::query!(
        tx,
        "INSERT INTO alert_rules (project_id, name, \"trigger\", cooldown_minutes, is_active, created_at, updated_at) \
         SELECT DISTINCT r.project_id, 'Regressions', 'regression', 60, {active}, {now}, {now} \
         FROM alert_rules r JOIN projects p ON p.id = r.project_id \
         WHERE p.deleted_at IS NULL AND r.name = 'New issues' AND r.\"trigger\" = 'new_issue' \
         AND r.is_active = {active} AND r.cooldown_minutes = 60 AND r.environment IS NULL AND r.min_level IS NULL \
         AND NOT EXISTS (SELECT 1 FROM alert_rules o WHERE o.project_id = r.project_id AND o.\"trigger\" = 'regression')"
    )
    .insert()
    .await?;

    db::query!(
        tx,
        "INSERT INTO alert_rule_channel (alert_rule_id, notification_channel_id) \
         SELECT DISTINCT n.id, l.notification_channel_id FROM alert_rules n \
         JOIN alert_rules r ON r.project_id = n.project_id AND r.id <= {last_id} AND r.name = 'New issues' \
         AND r.\"trigger\" = 'new_issue' AND r.is_active = {active} AND r.cooldown_minutes = 60 \
         AND r.environment IS NULL AND r.min_level IS NULL \
         JOIN alert_rule_channel l ON l.alert_rule_id = r.id \
         WHERE n.id > {last_id} AND n.name = 'Regressions' AND n.\"trigger\" = 'regression'"
    )
    .insert()
    .await?;

    Ok(())
}
