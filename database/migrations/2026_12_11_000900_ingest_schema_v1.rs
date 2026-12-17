use laravel::db::Transaction;

// A marker. It changes no table. It was the first EXPECTED_MIGRATION of the ingest.
#[expect(clippy::unused_async, reason = "the migrations! macro runs each migration as an async fn")]
pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    Ok(())
}
