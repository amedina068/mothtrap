use laravel::db::{Driver, Transaction};

// A deleted issue. `deleted_at` and the status `deleted` hide the issue at once, and the `PurgeIssues`
// job deletes its rows in small steps, and the issue last.
//
// The partial index has only the deleted issues, so it stays almost empty. SQLite and Postgres have
// the same syntax.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("issues", |table| {
            table.timestamp("deleted_at").nullable();
        })
        .await?;

    tx.query("CREATE INDEX issues_deleted_index ON issues (project_id, deleted_at) WHERE deleted_at IS NOT NULL")
        .statement()
        .await
        .map(|_| ())
}
