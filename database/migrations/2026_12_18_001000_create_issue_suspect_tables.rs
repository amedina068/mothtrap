use laravel::db::Transaction;

// The suspect commits of an issue and the state of the last lookup. The job `FindSuspectCommits`
// writes both tables. The ingest does not read them, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("issue_suspect_commits", |table| {
            table.id();
            table.foreign_id("issue_id").constrained().cascade_on_delete();
            table.big_integer("project_id");
            table.small_integer("rank");
            table.string("sha").length(40);
            table.string("repository").length(200);
            table.text("url");
            table.string("message").length(200);
            table.string("author_name").length(100);
            table.string("author_login").length(100).nullable();
            table.timestamp("committed_at").nullable();
            table.string("file_path").length(1024);
            table.integer("line").nullable();
            table.json("reasons");
            table.small_integer("points");
            table.timestamp("created_at").nullable();

            table.unique(["issue_id", "sha"]);
            table.index("project_id");
        })
        .await?;

    tx.schema()
        .create("issue_suspect_lookups", |table| {
            table.foreign_id("issue_id").primary().constrained().cascade_on_delete();
            table.string("status").length(32);
            table.timestamp("checked_at");
            table.text("detail").nullable();
        })
        .await
}
