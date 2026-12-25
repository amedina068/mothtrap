use laravel::db::{Driver, Transaction};

// `projects.hide_emails`: when true, the PII rules filter each email address. It is false for new
// and for existing projects. The default is a constant, so no database writes the rows again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("projects", |table| {
            table.boolean("hide_emails").default(false);
        })
        .await
}
