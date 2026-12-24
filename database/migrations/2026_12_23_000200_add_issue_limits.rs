use laravel::db::{Driver, Transaction};

// The limit for each issue. In each minute, the ingest stores the details of the first
// `projects.issue_limit_per_minute` events of an issue. It only counts each later event.
//
// - `projects.issue_limit_per_minute`: null means no limit. The default gives the limit to each
//   project that exists.
// - `issues.times_sampled`: the events that the ingest counted with no details.
// - `issue_sampled_counts`: the same events for each 10 seconds (`bucket`), level and environment. The threshold
//   rules add them to the rows of `events`. An empty `environment` means no environment, because a
//   column of a primary key cannot be null.
//
// Each new column has a constant default, so no database writes the rows again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // On Postgres, the migration fails after 5 seconds and does not stop the ingest behind a long
    // transaction. Run it again to retry.
    if tx.driver() == Driver::Postgres {
        tx.query("SET LOCAL lock_timeout = '5s'").statement().await?;
    }

    tx.schema()
        .alter("projects", |table| {
            table.integer("issue_limit_per_minute").nullable().default(100);
        })
        .await?;

    tx.schema()
        .alter("issues", |table| {
            table.big_integer("times_sampled").default(0);
        })
        .await?;

    tx.schema()
        .create("issue_sampled_counts", |table| {
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.timestamp("bucket");
            table.string("level").length(16);
            table.string("environment").length(64);
            table.big_integer("count");

            table.primary(["issue_id", "bucket", "level", "environment"]);
            table.index("bucket");
        })
        .await
}
