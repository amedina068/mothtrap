//! The migration `2026_12_27_000100_allow_source_maps_with_no_release` on a database of v0.11.0 that
//! has source maps.
//!
//! The test app has no `refresh_database`, so each statement commits, as in production. On SQLite,
//! the test makes its own file. On Postgres, it makes its own schema in the test database.

mod support;

use std::path::PathBuf;

use app::models::{Role, SourceMap};
use laravel::db::{self, AssertSqlSafe, col, values};
use laravel::testing::prelude::*;
use support::*;

const MIGRATION: &str = "2026_12_27_000100_allow_source_maps_with_no_release";
const INDEX: &str = "source_maps_project_id_debug_id_no_release_unique";
const DEBUG_ID: &str = "4243120c-7acc-5cbc-86b7-c8a07c9c045b";

fn postgres_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL")
        .ok()
        .filter(|url| url.starts_with("postgres"))
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/testing")
        .join(format!("source-maps-migration-{}", std::process::id()))
}

fn schema() -> String {
    format!("source_maps_migration_{}", std::process::id())
}

fn old_database_app() -> Application {
    // `DATABASE_URL` replaces the settings of the connection, so the URL has the search path.
    if let Some(url) = postgres_url() {
        let separator = if url.contains('?') { '&' } else { '?' };
        let url = format!("{url}{separator}options=-c%20search_path%3D{}", schema());

        return app::testing::configure_without_refresh()
            .with_env("DATABASE_URL", url.as_str())
            .create();
    }

    let folder = folder();
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", folder.join("database.sqlite").display());

    app::testing::configure_without_refresh()
        .with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

async fn run(sql: String) -> laravel::Result<()> {
    db::default_connection()?.query(AssertSqlSafe(sql)).statement().await?;

    Ok(())
}

async fn insert(project: i64, release: Option<i64>, name: &str) -> laravel::Result<i64> {
    db::table("source_maps")
        .insert_get_id(
            values! {
                project_id: project,
                release_id: release,
                name: name,
                source_file: "~/app.js",
                debug_id: DEBUG_ID,
                sha256: "a".repeat(64),
                size: 10,
            },
            "id",
        )
        .await
}

#[laravel::test(app = old_database_app)]
async fn the_old_maps_keep_their_release_and_a_map_can_have_none(app: Application) -> laravel::Result<()> {
    if postgres_url().is_some() {
        run(format!("CREATE SCHEMA IF NOT EXISTS {}", schema())).await?;
        // The test commits, so it must not write in the schema of the other tests.
        let current: Option<String> = db::query!("SELECT current_schema()::text").scalar().await?;
        assert_eq!(current, Some(schema()));
    }
    app.command("migrate --force").await.assert_successful();

    // The table of v0.11.0, with rows.
    run(format!("DROP INDEX {INDEX}")).await?;
    db::default_connection()?
        .schema()
        .alter("source_maps", |table| {
            table.big_integer("release_id").change();
        })
        .await?;
    db::query!("DELETE FROM migrations WHERE migration = {MIGRATION}")
        .delete()
        .await?;
    let (_, _, project) = workspace(Role::Owner).await?;
    let project = project.id.get();
    let mut releases = Vec::new();
    for version in ["1.0.0", "1.1.0"] {
        releases.push(
            db::table("releases")
                .insert_get_id(values! { project_id: project, version: version }, "id")
                .await?,
        );
    }
    // Two releases have the same debug id, so the new index must not count the old rows.
    let first = insert(project, Some(releases[0]), "~/app.js.map").await?;
    insert(project, Some(releases[1]), "~/app.js.map").await?;
    assert!(insert(project, None, "~/none.js.map").await.is_err(), "the old table");
    let old = SourceMap::query().order_by(SourceMap::id.asc()).get().await?;

    app.command("migrate --force").await.assert_successful();

    let new = SourceMap::query().order_by(SourceMap::id.asc()).get().await?;
    assert_eq!(format!("{new:?}"), format!("{old:?}"), "no row changes");
    let connection = db::default_connection()?;
    for index in [
        INDEX,
        "source_maps_release_id_name_unique",
        "source_maps_release_id_source_file_index",
        "source_maps_project_id_debug_id_index",
    ] {
        assert!(
            connection.schema().has_index("source_maps", index).await?,
            "{index} is missing"
        );
    }

    let none = insert(project, None, "~/none.js.map").await?;
    assert!(none > first);
    assert!(
        insert(project, None, "~/other.js.map").await.is_err(),
        "one map with no release for each debug id"
    );
    assert!(
        insert(project, Some(releases[0]), "~/app.js.map").await.is_err(),
        "one map for each name of a release"
    );

    // The foreign keys stay.
    assert!(insert(project, Some(999_999), "~/x.js.map").await.is_err());
    db::table("releases").filter(col("id").eq(releases[0])).delete().await?;
    let left: Vec<i64> = db::table("source_maps").order_by(col("id").asc()).pluck("id").await?;
    assert!(!left.contains(&first), "the maps of a deleted release go");
    assert_eq!(left.len(), 2, "the other release and the map with no release stay");
    db::table("projects").filter(col("id").eq(project)).delete().await?;
    assert_eq!(count("source_maps").await?, 0, "the maps of a deleted project go");

    if postgres_url().is_some() {
        run(format!("DROP SCHEMA {} CASCADE", schema())).await?;
    } else {
        let _ = std::fs::remove_dir_all(folder());
    }

    Ok(())
}
