use laravel::db::{self, Transaction};

// Until v0.3.1, the ingest stored the Rollbar level `critical` as `fatal`. v0.3.2 keeps `critical`,
// and its severity is between `error` and `fatal`. A rule with the minimum level `fatal` then
// stopped firing for the Rollbar `critical` events that it caught before. This migration sets the
// minimum level of these rules to `critical`, so they fire for the same events as before.
//
// The ingest does not read min_level. EXPECTED_MIGRATION names this file because the ingest reads
// alert_rules.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let (old_level, new_level) = ("fatal", "critical");

    db::query!(
        tx,
        "UPDATE alert_rules SET min_level = {new_level} WHERE min_level = {old_level}"
    )
    .update()
    .await?;

    Ok(())
}
