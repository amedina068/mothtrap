use laravel::db::Transaction;

// The commit of a release, for the code links of the stack frames. The deploy item of protocol 1.2
// writes `commit_sha` with the source `deploy`. A later GitHub job writes the full SHA of a short
// SHA in the release name with the source `release_name`. The ingest inserts `releases` rows with
// a column list, so the ingest code does not change. `releases` is in docs/schema.md, so this
// migration is the new `EXPECTED_MIGRATION`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("releases", |table| {
            table.string("commit_sha").length(40).nullable();
            table.string("commit_source").length(16).nullable();
            table.string("commit_repository").length(200).nullable();
        })
        .await
}
