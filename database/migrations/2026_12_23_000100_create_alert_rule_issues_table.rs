use laravel::db::Transaction;

// The last threshold alert of each rule for each issue. The cooldown of a threshold rule reads it,
// so an alert for one issue does not stop the alert for another issue. The table starts empty: the
// old `alert_rules.last_fired_at` does not say which issue sent the alert.
//
// The ingest does not read or write this table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alert_rule_issues", |table| {
            table.foreign_id("alert_rule_id").constrained().cascade_on_delete();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.timestamp("last_fired_at");

            table.primary(["alert_rule_id", "issue_id"]);
            table.index(["alert_rule_id", "last_fired_at"]);
            table.index("issue_id");
        })
        .await
}
