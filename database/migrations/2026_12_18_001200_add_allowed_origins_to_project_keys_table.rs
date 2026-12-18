use laravel::db::Transaction;

// The allowed origins of a browser key: a JSON list of origins, for example
// `["https://shop.example.com", "https://*.example.com"]`. Null or an empty list allows each
// origin. The ingest reads the column into its key cache and checks the `Origin` header of each
// request with a browser key (`docs/ingest-v1.md`, section 4). `project_keys` is in
// docs/schema.md, so this migration is the new `EXPECTED_MIGRATION`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("project_keys", |table| {
            table.json("allowed_origins").nullable();
        })
        .await
}
