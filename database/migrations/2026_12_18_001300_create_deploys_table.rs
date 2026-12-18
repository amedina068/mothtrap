use laravel::db::Transaction;

// The deploys of protocol 1.2. The ingest worker writes one row for each new `deploy` item, so this
// migration is the new `EXPECTED_MIGRATION`. The client id of the item is unique in a project, so a
// retry of the SDK writes no second row. The index on (project_id, environment, deployed_at) serves
// the lookup of the previous deploy of an environment.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("deploys", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("release_id").constrained().cascade_on_delete();
            table.uuid("client_id");
            table.string("environment").length(64);
            table.string("commit_sha").length(40).nullable();
            table.string("commit_repository").length(200).nullable();
            table.string("name").length(200).nullable();
            table.text("url").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamp("deployed_at");
            table.timestamp("created_at").nullable();

            table.unique(["project_id", "client_id"]);
            table.index(["project_id", "environment", "deployed_at"]);
            table.index("release_id");
        })
        .await
}
