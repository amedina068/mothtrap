use laravel::db::{Driver, Transaction};

// `projects.scrub_allow`: a JSON array of the exact key names that the default PII rules do not
// filter. Null means no name. The column has no default, so no database writes the rows again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("projects", |table| {
            table.json("scrub_allow").nullable();
        })
        .await
}
