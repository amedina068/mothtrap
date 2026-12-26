use laravel::db::{Driver, Transaction};

// The time of the first delete of an issue in the project. The purge removes the issue, so this column
// tells a project with no issue left from a new project, and the setup guide does not come back.
//
// The column is nullable with no default, so no database writes the rows again. The ingest does not
// read it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("projects", |table| {
            table.timestamp("issues_deleted_at").nullable();
        })
        .await
}
