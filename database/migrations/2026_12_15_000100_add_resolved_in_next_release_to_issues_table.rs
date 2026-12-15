use laravel::db::{self, Transaction};

// "Resolve in the next release" and "Resolve in release X" need two regression rules, so the
// issue keeps which one the user chose. True: `resolved_in_release` is the latest release of the
// issue at the resolve, and the fix ships in a later release. False: `resolved_in_release` is the
// release that has the fix.
//
// Before this migration, the ingest used the "next release" rule for each release resolve. The
// resolved issues of that time keep that rule, so the upgrade sends no new regression alert. A new
// resolve sets the column again.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("issues", |table| {
            table.boolean("resolved_in_next_release").default(false);
        })
        .await?;

    let next_release = true;

    db::query!(
        tx,
        "UPDATE issues SET resolved_in_next_release = {next_release} \
         WHERE status = 'resolved' AND resolved_in_release IS NOT NULL"
    )
    .update()
    .await?;

    Ok(())
}
