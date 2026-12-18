//! The upload, the list and the delete of the source maps through `/api/v1`, the project limit,
//! the release page card and `source-maps:prune`.

mod support;

use app::models::{Release, Role, SourceMap, User};
use app::services::{api_tokens, source_maps as store};
use laravel::db::{self, col, values};
use laravel::http::client::Attachment;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

const MAP: &str =
    r#"{"version":3,"file":"app-1a2b.js","sources":["../../resources/js/app.ts"],"names":[],"mappings":"AAAA"}"#;
const MAP_WITH_DEBUG_ID: &str =
    r#"{"version":3,"sources":["a.ts"],"names":[],"mappings":"AAAA","debugId":"8B0F2C1D-3E4F-45A6-B7C8-D9E0F1A2B3C4"}"#;

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "ci", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

fn map(name: &str, content: &str) -> Attachment {
    Attachment::from_data(content.as_bytes().to_vec(), name)
}

#[laravel::test]
async fn a_ci_token_uploads_the_maps_of_a_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;

    let response = app
        .post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .form([("release", "shop@1.4.0"), ("url_prefix", "~/build/assets")])
        .attach("files[]", map("app-1a2b.js.map", MAP))
        .attach("files[]", map("vendor.sourcemap", MAP_WITH_DEBUG_ID))
        .await;

    response
        .assert_status(201)
        .assert_json_path("data.release.version", "shop@1.4.0")
        .assert_json_path("data.files.0.name", "~/build/assets/app-1a2b.js.map")
        .assert_json_path("data.files.0.source_file", "~/build/assets/app-1a2b.js")
        .assert_json_path("data.files.0.debug_id", Value::Null)
        .assert_json_path("data.files.0.size", MAP.len())
        .assert_json_path("data.files.1.name", "~/build/assets/vendor.sourcemap")
        .assert_json_path("data.files.1.debug_id", "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4");

    let release = Release::query().first().await?.expect("the upload creates the release");
    assert_eq!(release.version, "shop@1.4.0");
    let stored = SourceMap::query().order_by(SourceMap::name.asc()).get().await?;
    assert_eq!(stored.len(), 2);
    let on_disk = std::fs::read_to_string(store::file_path(project.id, &stored[0].sha256))?;
    assert_eq!(on_disk, MAP, "the content is on disk, named by its SHA-256");
    assert_eq!(stored[0].sha256, store::sha256(MAP.as_bytes()));

    Ok(())
}

#[laravel::test]
async fn a_second_upload_of_a_name_replaces_the_map(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);

    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(201)
        .assert_json_path("data.files.0.name", "~/app.js.map");
    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP_WITH_DEBUG_ID))
        .await
        .assert_status(201);

    let stored = SourceMap::query().get().await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].sha256, store::sha256(MAP_WITH_DEBUG_ID.as_bytes()));
    assert_eq!(count("releases").await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_upload_needs_the_releases_write_ability(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:read", "projects:write"]).await;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(403)
        .assert_exact_json(json!({ "message": "This token does not have the releases:write ability." }));
    assert_eq!(count("source_maps").await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let other = other_project().await?;
    let token = token(&user, &["releases:write"]).await;

    app.post(format!("/api/v1/projects/{}/source-maps", other.id))
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(404);
    assert_eq!(count("source_maps").await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_bad_name_or_a_file_that_is_not_a_map_stores_nothing(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);

    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0"), ("url_prefix", "~/../../etc")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(422)
        .assert_invalid(&["files.0"]);
    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP))
        .attach("files[]", map("app.js", "console.log(1)"))
        .await
        .assert_status(422)
        .assert_invalid(&["files.1"]);
    app.post(&url)
        .token(&token)
        .form([("release", "")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(422);

    assert_eq!(count("source_maps").await?, 0);
    assert_eq!(count("releases").await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_upload_over_the_project_limit_stores_nothing(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    db::table("source_maps")
        .insert(values! {
            project_id: project.id,
            release_id: release,
            name: "~/old.js.map",
            source_file: "~/old.js",
            sha256: "0".repeat(64),
            size: limit - 10,
        })
        .await?;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("app.js.map", MAP))
        .await
        .assert_status(422)
        .assert_invalid(&["files"]);
    assert_eq!(count("source_maps").await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_maps_of_a_release_are_listed_and_one_is_removed(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let writer = token(&user, &["releases:write"]).await;
    let reader = token(&user, &["releases:read"]).await;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&writer)
        .form([("release", "2.0.0")])
        .attach("files[]", map("b.js.map", MAP))
        .attach("files[]", map("a.js.map", MAP_WITH_DEBUG_ID))
        .await
        .assert_status(201);
    let release = Release::query().first().await?.expect("the release");
    let list = format!("/api/v1/projects/{}/releases/{}/source-maps", project.id, release.id);

    app.get(&list)
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data.0.name", "~/a.js.map")
        .assert_json_path("data.1.name", "~/b.js.map");

    let first = SourceMap::query()
        .filter(SourceMap::name.eq("~/a.js.map"))
        .first()
        .await?
        .expect("the map");
    let path = store::file_path(project.id, &first.sha256);
    assert!(path.exists());

    app.delete(format!("/api/v1/projects/{}/source-maps/{}", project.id, first.id))
        .token(&reader)
        .await
        .assert_status(403);
    app.delete(format!("/api/v1/projects/{}/source-maps/{}", project.id, first.id))
        .token(&writer)
        .await
        .assert_status(204);
    app.delete(format!("/api/v1/projects/{}/source-maps/{}", project.id, first.id))
        .token(&writer)
        .await
        .assert_status(404);

    assert!(!path.exists(), "the file of the map goes with its row");
    let names: Vec<String> = db::table("source_maps").pluck("name").await?;
    assert_eq!(names, ["~/b.js.map"]);

    Ok(())
}

#[laravel::test]
async fn a_release_or_a_map_of_another_project_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let other = other_project().await?;
    let token = token(&user, &["releases:write"]).await;
    let release = db::table("releases")
        .insert_get_id(values! { project_id: other.id, version: "1.0.0" }, "id")
        .await?;
    let map = db::table("source_maps")
        .insert_get_id(
            values! {
                project_id: other.id,
                release_id: release,
                name: "~/a.js.map",
                source_file: "~/a.js",
                sha256: "0".repeat(64),
                size: 10,
            },
            "id",
        )
        .await?;

    app.get(format!(
        "/api/v1/projects/{}/releases/{release}/source-maps",
        project.id
    ))
    .token(&token)
    .await
    .assert_status(404);
    app.delete(format!("/api/v1/projects/{}/source-maps/{map}", project.id))
        .token(&token)
        .await
        .assert_status(404);
    assert_eq!(count("source_maps").await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_prune_removes_old_maps_and_files_that_no_map_names(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("old.js.map", MAP))
        .attach("files[]", map("new.js.map", MAP_WITH_DEBUG_ID))
        .await
        .assert_status(201);

    let old_time =
        app::support::utc::civil(laravel::now().timestamp() - laravel::time::SignedDuration::from_hours(24 * 91));
    db::table("source_maps")
        .filter(col("name").eq("~/old.js.map"))
        .update(values! { created_at: old_time })
        .await?;
    let old_file = store::file_path(project.id, &store::sha256(MAP.as_bytes()));
    let new_file = store::file_path(project.id, &store::sha256(MAP_WITH_DEBUG_ID.as_bytes()));
    let stray = store::file_path(project.id, &"f".repeat(64));
    std::fs::write(&stray, "{}")?;
    let gone_project = store::project_folder(app::models::ProjectId::new(999_999));
    std::fs::create_dir_all(&gone_project)?;
    std::fs::write(gone_project.join(format!("{}.map", "e".repeat(64))), "{}")?;

    app.command("source-maps:prune --dry-run")
        .await
        .assert_successful()
        .assert_error_output_contains("Would remove 1 source maps and 3 files");
    assert!(old_file.exists());

    app.command("source-maps:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Removed 1 source maps and 3 files");

    let left: Vec<String> = db::table("source_maps").pluck("name").await?;
    assert_eq!(left, ["~/new.js.map"]);
    assert!(!old_file.exists());
    assert!(!stray.exists());
    assert!(new_file.exists());
    assert!(!gone_project.exists());

    Ok(())
}

#[laravel::test]
async fn the_release_page_lists_the_maps_of_the_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;
    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .form([("release", "3.0.0"), ("url_prefix", "~/build/assets/")])
        .attach("files[]", map("app.js.map", MAP_WITH_DEBUG_ID))
        .await
        .assert_status(201);
    let release = Release::query().first().await?.expect("the release");
    let empty = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "2.9.0" }, "id")
        .await?;

    app.get(format!("/projects/{}/releases/{}", project.id, release.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("releases/Show")
        .has_count("sourceMaps.data", 1)
        .equals("sourceMaps.data.0.name", "~/build/assets/app.js.map")
        .equals("sourceMaps.data.0.source_file", "~/build/assets/app.js")
        .equals("sourceMaps.data.0.debug_id", "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4")
        .equals("sourceMaps.data.0.size", MAP_WITH_DEBUG_ID.len())
        .equals("sourceMaps.total", 1)
        .equals("sourceMaps.total_size", MAP_WITH_DEBUG_ID.len());
    app.get(format!("/projects/{}/releases/{empty}", project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("sourceMaps.data", 0)
        .equals("sourceMaps.total", 0);

    Ok(())
}
