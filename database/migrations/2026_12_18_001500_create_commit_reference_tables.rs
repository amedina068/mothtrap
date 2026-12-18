use laravel::db::Transaction;

// The commit references of an issue, and the scan state of each deploy with a commit. The job
// `ScanReleaseCommits` writes both tables. The ingest does not read them, so `EXPECTED_MIGRATION`
// does not change. The scan state is a table of its own and not a column of `deploys`, because the
// ingest writes `deploys`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("issue_commit_references", |table| {
            table.id();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("repository").length(200);
            table.string("sha").length(40);
            table.string("source").length(16);
            table.big_integer("pull_request_number").nullable();
            table.text("url");
            table.string("message").length(200);
            table.string("author_login").length(100).nullable();
            table.string("release").length(200).nullable();
            table.timestamp("created_at").nullable();

            table.unique(["issue_id", "sha"]);
            table.index("project_id");
        })
        .await?;

    tx.schema()
        .create("deploy_commit_scans", |table| {
            table.foreign_id("deploy_id").primary().constrained().cascade_on_delete();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("status").length(32);
            table.integer("commits").default(0);
            table.integer("resolved").default(0);
            table.text("detail").nullable();
            table.timestamp("created_at");
            table.timestamp("checked_at").nullable();

            table.index(["project_id", "created_at"]);
        })
        .await
}
