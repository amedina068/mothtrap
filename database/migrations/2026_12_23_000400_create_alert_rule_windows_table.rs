use laravel::db::Transaction;

// The current windows of the alerts of each rule: one for the events of the server keys, and one for
// the events of the browser keys (`browser`), because each person can copy a browser key. The first
// alerts of a window go out one by one. `held` counts the other alerts, and the dispatcher sends them
// as one message at the end of the window. `issues` has the issues that the message names: a JSON list
// of at most 5 objects with `id` and `level`.
//
// The ingest does not read or write this table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alert_rule_windows", |table| {
            table.foreign_id("alert_rule_id").constrained().cascade_on_delete();
            table.boolean("browser");
            table.timestamp("started_at");
            table.integer("sent");
            table.integer("held");
            table.text("issues").nullable();

            table.primary(["alert_rule_id", "browser"]);
        })
        .await
}
