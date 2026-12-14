use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // The foreign keys lock the issues table for a short time. On Postgres, the migration fails
    // after 5 seconds and does not stop the ingest behind a long transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .create("issue_environments", |table| {
            table.big_integer("project_id");
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.string("environment").length(64);

            table.primary(["issue_id", "environment"]);
            table.index(["project_id", "environment", "issue_id"]);
        })
        .await?;

    tx.schema()
        .create("issue_releases", |table| {
            table.big_integer("project_id");
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.string("release").length(200);

            table.primary(["issue_id", "release"]);
            table.index(["project_id", "release", "issue_id"]);
        })
        .await
}
