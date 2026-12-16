use laravel::db::seeder;

/// The default seeder creates no user, as in v0.2.0. A new instance opens the setup page, which
/// creates the first user. The `demo` command adds demo data.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    Ok(())
}
