use laravel::db::Transaction;

// A marker. It changes no table. It was the first EXPECTED_MIGRATION of the ingest.
pub async fn migrate(_tx: &mut Transaction<'_>) -> laravel::Result<()> {
    Ok(())
}
