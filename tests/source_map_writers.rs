//! Two builds and one full project, on Postgres. A build marks a map in an open transaction while an upload
//! makes room, and a build asks for a map while an upload removes it. The answer of each build must stay
//! true. SQLite has one writer, so the test does not run there.
//!
//! The test needs commits, so it has its own schema in the database of `TEST_DATABASE_URL`. It touches
//! no other table.

mod support;

use std::time::Duration;

use app::models::{Project, Role};
use app::services::{api_tokens, source_maps as store};
use laravel::db::{self, AssertSqlSafe, Driver, col, values};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use serde_json::json;
use support::*;

const SCHEMA: &str = "mothtrap_source_map_writers";
const FIRST: &str = "00000000-0000-4000-8000-000000000001";
const SECOND: &str = "00000000-0000-4000-8000-000000000002";
const NEW: &str = "00000000-0000-4000-8000-000000000003";

fn app_in_own_schema() -> Application {
    app::testing::configure_without_refresh()
        .with_config(|config, _| {
            let connections = &mut config.database.connections;
            if let Some(postgres) = connections.remove("pgsql") {
                let postgres = postgres.initialize("SET search_path TO mothtrap_source_map_writers");
                connections.insert("pgsql".to_owned(), postgres);
            }
        })
        .create()
}

/// Adds a map with no release that no build used for months, and its file.
async fn old_map(project: &Project, debug_id: &str, size: i64) -> laravel::Result<()> {
    let sha256 = store::sha256(debug_id.as_bytes());
    let file = store::file_path(project.id, &sha256);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, "{}")?;
    db::table("source_maps")
        .insert(values! {
            project_id: project.id,
            name: format!("~/{debug_id}.js.map"),
            source_file: format!("~/{debug_id}.js"),
            debug_id: debug_id,
            sha256: sha256,
            size: size,
            created_at: "2026-01-01 00:00:00",
            updated_at: "2026-01-01 00:00:00",
        })
        .await?;

    Ok(())
}

async fn debug_ids() -> laravel::Result<Vec<String>> {
    db::table("source_maps")
        .order_by(col("debug_id").asc())
        .pluck("debug_id")
        .await
}

/// Commits the open transaction when another statement waits for its lock.
async fn hold(other: db::Transaction<'_>) -> laravel::Result<()> {
    let waits = "SELECT COUNT(*) FROM pg_stat_activity WHERE datname = current_database() \
                 AND wait_event_type = 'Lock' AND query LIKE '%source_maps%'";
    for _ in 0..600 {
        if db::default_connection()?.query(waits).scalar::<i64>().await? == Some(1) {
            return other.commit().await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no statement waits for the other build");
}

#[laravel::test(app = app_in_own_schema)]
async fn the_answer_of_a_build_stays_true_beside_an_upload(app: Application) -> laravel::Result<()> {
    let connection = db::default_connection()?;
    if connection.driver() != Driver::Postgres {
        eprintln!("TEST_DATABASE_URL is not a Postgres URL. The test of two builds does not run.");
        return Ok(());
    }
    for statement in [
        format!("DROP SCHEMA IF EXISTS {SCHEMA} CASCADE"),
        format!("CREATE SCHEMA {SCHEMA}"),
    ] {
        connection.query(AssertSqlSafe(statement)).statement().await?;
    }
    let schema: Option<String> = connection
        .query("SELECT CAST(current_schema() AS TEXT)")
        .scalar()
        .await?;
    assert_eq!(
        schema.as_deref(),
        Some(SCHEMA),
        "the test must not write to another schema"
    );
    app.command("migrate --force").await.assert_successful();

    let (user, _, project) = workspace(Role::Owner).await?;
    let token = api_tokens::create_token(&user, "ci", &["releases:write".to_owned()], None)
        .await?
        .expect("the token request is valid")
        .plain_text;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);

    // The upload chooses the first map, and a build marks it before the removal.
    old_map(&project, FIRST, limit / 2).await?;
    old_map(&project, SECOND, limit - limit / 2).await?;
    let mut build = db::begin().await?;
    build
        .query("UPDATE source_maps SET updated_at = '2999-01-01 00:00:00' WHERE debug_id LIKE '%1'")
        .statement()
        .await?;
    let content = format!(r#"{{"version":3,"sources":["a.ts"],"names":[],"mappings":"AAAA","debugId":"{NEW}"}}"#);
    let upload = async {
        app.post(&url)
            .token(&token)
            .attach("files[]", Attachment::from_data(content.into_bytes(), "a.js.map"))
            .await
    };
    let (answer, held) = tokio::join!(upload, hold(build));
    held?;
    answer.assert_status(201).assert_json_path("data.removed", 1);
    assert_eq!(debug_ids().await?, [FIRST, NEW], "the map of the other build stays");

    // An upload removes the map, and a build asks for it before the removal ends.
    db::table("source_maps").delete().await?;
    old_map(&project, FIRST, 10).await?;
    old_map(&project, SECOND, 10).await?;
    let mut removal = db::begin().await?;
    removal
        .query("DELETE FROM source_maps WHERE debug_id LIKE '%1'")
        .statement()
        .await?;
    let maps = [FIRST, SECOND].map(|id| json!({ "debug_id": id, "sha256": store::sha256(id.as_bytes()) }));
    let ask = async {
        app.post(format!("{url}/missing"))
            .token(&token)
            .json(json!({ "maps": maps }))
            .await
    };
    let (answer, held) = tokio::join!(ask, hold(removal));
    held?;
    answer.assert_ok().assert_json_path("data.missing", json!([FIRST]));

    Ok(())
}
