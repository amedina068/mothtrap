use laravel::db::Transaction;

// The repository link of a project: one link for each project. The stack frames of the project get
// a link to the file on GitHub. The ingest does not read this table, so `EXPECTED_MIGRATION` does
// not change.
//
// `provider` keeps the option of GitLab open. The GitHub App slice adds the columns of the
// installation (`github_repository_id`, `github_installation_id` and `access_lost_at`), because
// their foreign key needs the `github_installations` table.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("project_repositories", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("provider").length(16).default("github");
            table.string("web_url").default("https://github.com");
            table.string("owner").length(100);
            table.string("name").length(100);
            table.string("default_branch").default("main");
            table.string("source_root").nullable();
            table.json("strip_prefixes").default("[]");
            table.timestamps();

            table.unique(["project_id"]);
        })
        .await
}
