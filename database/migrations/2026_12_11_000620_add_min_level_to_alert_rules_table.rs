use laravel::db::Transaction;

// The ingest does not read min_level.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("alert_rules", |table| {
            table.string("min_level").length(16).nullable();
        })
        .await
}
