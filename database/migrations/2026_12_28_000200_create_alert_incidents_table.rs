use laravel::db::Transaction;

// The open incidents that Mothtrap made in PagerDuty: one for each channel and issue. The row has the
// `dedup_key` of the incident, so the close finds the incident also after a change of `APP_URL`. The
// row goes away when a person resolves, mutes or deletes the issue.
//
// `alert_incident_closes` has the closes that wait for PagerDuty. It has no issue key, because the purge
// of a deleted issue must not remove the close of its incident. `failed_at` is the start of the current
// failures.
//
// The ingest does not read or write these tables, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("alert_incidents", |table| {
            table
                .foreign_id("notification_channel_id")
                .constrained()
                .cascade_on_delete();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.string("dedup_key");
            table.timestamp("opened_at");

            table.primary(["notification_channel_id", "issue_id"]);
            table.index("issue_id");
        })
        .await?;

    tx.schema()
        .create("alert_incident_closes", |table| {
            table.id();
            table
                .foreign_id("notification_channel_id")
                .constrained()
                .cascade_on_delete();
            table.string("dedup_key");
            table.timestamp("created_at");
            table.timestamp("failed_at").nullable();

            table.index(["notification_channel_id", "id"]);
        })
        .await
}
