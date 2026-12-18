use laravel::db::Transaction;

// The GitHub installation of a repository link. The repository picker writes
// `github_repository_id` and `github_installation_id`. A rename on GitHub keeps the id, so the
// webhook finds the link. `access_lost_at` is set when the installation loses the repository.
// The ingest does not read this table, so `EXPECTED_MIGRATION` does not change.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("project_repositories", |table| {
            table.big_integer("github_repository_id").nullable();
            table
                .foreign_id("github_installation_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.timestamp("access_lost_at").nullable();

            table.index("github_repository_id");
            table.index("github_installation_id");
        })
        .await
}
