use laravel::db::Transaction;

// The deliveries of the GitHub webhook that Mothtrap already handled, by the `X-GitHub-Delivery`
// header. A second delivery with the same id does nothing. `integrations:prune` deletes the rows
// that are older than 7 days.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("github_webhook_deliveries", |table| {
            table.string("delivery_id").length(64).primary();
            table.foreign_id("github_app_id").constrained().cascade_on_delete();
            table.string("event").length(64);
            table.timestamp("received_at");
            table.string("result").length(32);

            table.index("received_at");
            table.index("github_app_id");
        })
        .await
}
