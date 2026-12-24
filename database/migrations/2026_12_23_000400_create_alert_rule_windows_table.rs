use laravel::db::Transaction;

// The current window of the alerts of each rule. The first alerts of a window go out one by one.
// `held` counts the other alerts, and the dispatcher sends them as one message at the end of the
// window.
//
// The ingest does not read or write this table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alert_rule_windows", |table| {
            table.foreign_id("alert_rule_id").constrained().cascade_on_delete();
            table.timestamp("started_at");
            table.integer("sent");
            table.integer("held");

            table.primary(["alert_rule_id"]);
        })
        .await
}
