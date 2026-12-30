//! The upload, the list and the delete of the source maps through `/api/v1`, the project limit,
//! the release page card and `source-maps:prune`.

mod support;

use app::models::{Project, Release, Role, SourceMap, User};
use app::services::{api_tokens, source_maps as store};
use laravel::db::{self, col, values};
use laravel::http::client::Attachment;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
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
        .update(values! { created_at: old_time, updated_at: old_time })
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

const ID: &str = "8b0f2c1d-3e4f-45a6-b7c8-d9e0f1a2b3c4";
const OTHER_ID: &str = "4243120c-7acc-5cbc-86b7-c8a07c9c045b";

/// The time some hours before now, as the database has it.
fn hours_ago(hours: i64) -> laravel::time::civil::DateTime {
    app::support::utc::civil(laravel::now().timestamp() - laravel::time::SignedDuration::from_hours(hours))
}

/// A map with the debug id. Two sources give two contents.
fn map_of(debug_id: &str, source: &str) -> String {
    format!(r#"{{"version":3,"sources":["{source}"],"names":[],"mappings":"AAAA","debugId":"{debug_id}"}}"#)
}

/// A row with no file on disk.
async fn row(
    project: &Project,
    release: Option<i64>,
    debug_id: &str,
    size: i64,
    last_used: Option<i64>,
    uploaded: i64,
) -> laravel::Result<i64> {
    db::table("source_maps")
        .insert_get_id(
            values! {
                project_id: project.id,
                release_id: release,
                name: format!("~/{debug_id}.js.map"),
                source_file: format!("~/{debug_id}.js"),
                debug_id: debug_id,
                sha256: store::sha256(debug_id.as_bytes()),
                size: size,
                last_used_at: last_used.map(hours_ago),
                created_at: hours_ago(uploaded),
                updated_at: hours_ago(uploaded),
            },
            "id",
        )
        .await
}

async fn last_use(debug_id: &str) -> laravel::Result<Option<Timestamp>> {
    let map = SourceMap::query()
        .filter(SourceMap::debug_id.eq(debug_id))
        .first()
        .await?;

    Ok(map.and_then(|map| map.last_used_at))
}

/// The page lists 200 rows. The count and the size are of all the maps.
#[laravel::test]
async fn the_release_page_counts_the_maps_that_it_does_not_list(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "3.0.0" }, "id")
        .await?;
    for number in 0..201 {
        row(&project, Some(release), &id_of(number), 10, None, 1).await?;
    }

    app.get(format!("/projects/{}/releases/{release}", project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("sourceMaps.data", 200)
        .equals("sourceMaps.total", 201)
        .equals("sourceMaps.total_size", 2010);

    Ok(())
}

/// A debug id that has the number.
fn id_of(number: u32) -> String {
    format!("{number:08x}-3e4f-45a6-b7c8-d9e0f1a2b3c4")
}

async fn debug_ids() -> laravel::Result<Vec<String>> {
    db::table("source_maps")
        .order_by(col("debug_id").asc())
        .pluck("debug_id")
        .await
}

#[laravel::test]
async fn a_build_uploads_maps_with_no_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);

    app.post(&url)
        .token(&token)
        .form([("url_prefix", "~/build/assets")])
        .attach("files[]", map("b-1a2b.js.map", &map_of(ID, "b.ts")))
        .attach("files[]", map("a-1a2b.js.map", &map_of(OTHER_ID, "a.ts")))
        .await
        .assert_status(201)
        .assert_json_path("data.release", Value::Null)
        .assert_json_path("data.removed", 0)
        .assert_json_path("data.files.0.name", "~/build/assets/a-1a2b.js.map")
        .assert_json_path("data.files.0.debug_id", OTHER_ID)
        .assert_json_path("data.files.1.source_file", "~/build/assets/b-1a2b.js");

    assert_eq!(count("releases").await?, 0, "the upload makes no release");
    let stored = SourceMap::query().get().await?;
    assert_eq!(stored.len(), 2);
    assert!(stored.iter().all(|map| map.release_id.is_none()));
    assert!(
        stored
            .iter()
            .all(|map| store::file_path(project.id, &map.sha256).exists())
    );

    Ok(())
}

#[laravel::test]
async fn a_second_upload_of_a_debug_id_replaces_the_map(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);

    for (name, source) in [("a.js.map", "one.ts"), ("b.js.map", "two.ts")] {
        app.post(&url)
            .token(&token)
            .attach("files[]", map(name, &map_of(ID, source)))
            .await
            .assert_status(201);
    }
    // The same id in a release is another row.
    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("a.js.map", &map_of(ID, "one.ts")))
        .await
        .assert_status(201);

    let stored = SourceMap::query().filter(SourceMap::release_id.is_null()).get().await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "~/b.js.map");
    assert_eq!(stored[0].sha256, store::sha256(map_of(ID, "two.ts").as_bytes()));
    assert_eq!(count("source_maps").await?, 2);

    Ok(())
}

/// Some tools make the debug id from the code only, so two equal chunks have the same id.
#[laravel::test]
async fn two_files_with_the_same_debug_id_are_one_map(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &map_of(ID, "a.ts")))
        .attach("files[]", map("b.js.map", &map_of(ID, "b.ts")))
        .await
        .assert_status(201)
        .assert_json_path("data.files.0.name", "~/b.js.map")
        .assert_json_missing_path("data.files.1");

    Ok(())
}

#[laravel::test]
async fn an_upload_with_no_release_needs_a_debug_id_in_each_map(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &map_of(ID, "a.ts")))
        .attach("files[]", map("app-1a2b.js.map", MAP))
        .await
        .assert_status(422)
        .assert_json_path(
            "errors.release.0",
            "Give the release version. An upload with no release needs a debug id in each map, and app-1a2b.js.map has none.",
        );
    assert_eq!(count("source_maps").await?, 0);

    Ok(())
}

async fn missing(app: &Application, token: &str, project: &Project, maps: Value) -> TestResponse {
    app.post(format!("/api/v1/projects/{}/source-maps/missing", project.id))
        .token(token)
        .json(json!({ "maps": maps }))
        .await
}

#[laravel::test]
async fn a_build_asks_which_maps_are_missing(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let token = token(&user, &["releases:write"]).await;
    let other = other_project().await?;
    row(&other, None, OTHER_ID, 10, None, 1).await?;
    let content = map_of(ID, "a.ts");
    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201);
    let known = store::sha256(content.as_bytes());

    missing(
        &app,
        &token,
        &project,
        json!([
            { "debug_id": ID, "sha256": known },
            { "debug_id": OTHER_ID, "sha256": store::sha256(OTHER_ID.as_bytes()) },
            { "debug_id": OTHER_ID, "sha256": store::sha256(OTHER_ID.as_bytes()) },
        ]),
    )
    .await
    .assert_ok()
    .assert_exact_json(json!({ "data": { "missing": [OTHER_ID] } }));
    // Another content of the same code: the build must upload it.
    missing(
        &app,
        &token,
        &project,
        json!([{ "debug_id": ID, "sha256": "0".repeat(64) }]),
    )
    .await
    .assert_exact_json(json!({ "data": { "missing": [ID] } }));
    // The file is gone from the disk, for example after a restore of the database only.
    std::fs::remove_file(store::file_path(project.id, &known))?;
    missing(&app, &token, &project, json!([{ "debug_id": ID, "sha256": known }]))
        .await
        .assert_exact_json(json!({ "data": { "missing": [ID] } }));

    Ok(())
}

/// The newest upload of an id is the map that an event gets, so the answer compares that one.
#[laravel::test]
async fn the_newest_upload_of_an_id_is_the_known_map(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);
    let (first, second) = (map_of(ID, "one.ts"), map_of(ID, "two.ts"));
    app.post(&url)
        .token(&token)
        .attach("files[]", map("a.js.map", &first))
        .await
        .assert_status(201);
    app.travel(laravel::time::SignedDuration::from_mins(5));
    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("a.js.map", &second))
        .await
        .assert_status(201);
    let ask = |content: &str| json!([{ "debug_id": ID, "sha256": store::sha256(content.as_bytes()) }]);

    missing(&app, &token, &project, ask(&first))
        .await
        .assert_exact_json(json!({ "data": { "missing": [ID] } }));
    missing(&app, &token, &project, ask(&second))
        .await
        .assert_exact_json(json!({ "data": { "missing": [] } }));

    Ok(())
}

#[laravel::test]
async fn a_known_map_has_the_mark_of_the_build(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let content = map_of(ID, "a.ts");
    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201);
    db::table("source_maps")
        .update(values! { last_used_at: hours_ago(24 * 200), created_at: hours_ago(24 * 200), updated_at: hours_ago(24 * 200) })
        .await?;
    // The mark of an event does not change.
    let before = last_use(ID).await?;
    // A new upload of the project makes the first map an old one.
    row(&project, None, OTHER_ID, 10, None, 0).await?;

    missing(
        &app,
        &token,
        &project,
        json!([{ "debug_id": ID, "sha256": store::sha256(content.as_bytes()) }]),
    )
    .await
    .assert_ok();
    app.command("source-maps:prune").await.assert_successful();

    assert_eq!(
        debug_ids().await?,
        [OTHER_ID, ID],
        "the prune keeps the map of a live build"
    );
    assert_eq!(last_use(ID).await?, before, "only an event writes the last use");

    Ok(())
}

#[laravel::test]
async fn the_missing_maps_need_the_ability_the_project_and_valid_values(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let writer = token(&user, &["releases:write"]).await;
    let reader = token(&user, &["releases:read"]).await;
    let other = other_project().await?;
    let sha256 = "0".repeat(64);
    let good = json!([{ "debug_id": ID, "sha256": sha256 }]);

    missing(&app, &reader, &project, good.clone()).await.assert_status(403);
    missing(&app, &writer, &other, good).await.assert_status(404);
    for (maps, field) in [
        (json!([]), "maps"),
        (json!(vec![json!({ "debug_id": ID, "sha256": sha256 }); 1_001]), "maps"),
        (json!([{ "debug_id": "x", "sha256": sha256 }]), "maps.0.debug_id"),
        (json!([{ "debug_id": ID, "sha256": "x" }]), "maps.0.sha256"),
        (json!([{ "debug_id": ID }]), "maps.0.sha256"),
    ] {
        missing(&app, &writer, &project, maps)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }

    Ok(())
}

/// 1,000 is the largest question of a build.
#[laravel::test]
async fn a_large_question_needs_few_queries(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let maps: Vec<Value> = (0..1_000)
        .map(|number| json!({ "debug_id": id_of(number), "sha256": "0".repeat(64) }))
        .collect();
    let queries = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&queries);
    db::listen(move |query| sink.lock().expect("the log").push(query.sql.clone()));

    let answer = missing(&app, &token, &project, json!(maps)).await;
    answer.assert_ok();
    assert_eq!(answer.json()["data"]["missing"].as_array().map(Vec::len), Some(1_000));

    let asked = queries
        .lock()
        .expect("the log")
        .iter()
        .filter(|sql| sql.contains("source_maps"))
        .count();
    assert_eq!(asked, 2, "one query for each 500 ids");

    Ok(())
}

/// A rare error can come from a file with no error before. The newest build stays, for any time.
#[laravel::test]
async fn the_prune_counts_the_days_from_the_newest_upload(app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let days = 24;
    row(&project, None, &id_of(1), 10, None, 300 * days).await?;
    row(&project, None, &id_of(2), 10, None, 300 * days).await?;
    app.command("source-maps:prune").await.assert_successful();
    assert_eq!(count("source_maps").await?, 2, "no newer build came");

    row(&project, None, &id_of(3), 10, None, 200 * days).await?;
    // An old map that an event used after its build.
    row(&project, None, &id_of(4), 10, Some(150 * days), 300 * days).await?;
    app.command("source-maps:prune").await.assert_successful();

    assert_eq!(debug_ids().await?, [id_of(3), id_of(4)]);

    Ok(())
}

/// A project that keeps its events for a week keeps its maps for 90 days.
#[laravel::test]
async fn the_prune_keeps_each_map_for_90_days(app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    db::table("projects")
        .filter(col("id").eq(project.id))
        .update(values! { event_retention_days: 7 })
        .await?;
    row(&project, None, &id_of(1), 10, None, 89 * 24).await?;
    row(&project, None, &id_of(2), 10, None, 91 * 24).await?;
    row(&project, None, &id_of(3), 10, None, 0).await?;

    app.command("source-maps:prune").await.assert_successful();

    assert_eq!(debug_ids().await?, [id_of(1), id_of(3)]);

    Ok(())
}

/// A second upload over an old row starts the days again.
#[laravel::test]
async fn the_prune_keeps_an_old_row_with_a_new_upload(app: Application) -> laravel::Result<()> {
    let (_, _, project) = workspace(Role::Owner).await?;
    let id = row(&project, None, ID, 10, Some(200 * 24), 0).await?;
    db::table("source_maps")
        .filter(col("id").eq(id))
        .update(values! { created_at: hours_ago(300 * 24) })
        .await?;

    app.command("source-maps:prune").await.assert_successful();

    assert_eq!(count("source_maps").await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_full_project_loses_its_oldest_maps_with_no_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    row(&project, Some(release), &id_of(1), limit - 400, None, 900).await?;
    // The oldest upload, but an event used it later than the next two.
    row(&project, None, &id_of(2), 100, Some(30), 800).await?;
    let oldest = row(&project, None, &id_of(3), 100, None, 700).await?;
    row(&project, None, &id_of(4), 100, Some(500), 600).await?;
    row(&project, None, &id_of(5), 100, None, 23).await?;
    let file = store::file_path(project.id, &store::sha256(id_of(3).as_bytes()));
    std::fs::create_dir_all(store::project_folder(project.id))?;
    std::fs::write(&file, "{}")?;

    let content = map_of(ID, "a.ts");
    assert!(
        (101..200).contains(&content.len()),
        "the upload needs the room of two maps"
    );
    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201)
        .assert_json_path("data.removed", 2);

    assert_eq!(debug_ids().await?, [id_of(1), id_of(2), id_of(5), ID.to_owned()]);
    assert!(!file.exists(), "the file of the map {oldest} goes too");

    Ok(())
}

/// The server never removes a map of a release, or a map of the last 24 hours.
#[laravel::test]
async fn a_full_project_with_no_old_map_refuses_the_upload(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    row(&project, Some(release), &id_of(1), limit - 210, None, 900).await?;
    row(&project, None, &id_of(2), 100, None, 23).await?;
    row(&project, None, &id_of(3), 100, None, 1).await?;
    row(&project, None, &id_of(4), 10, None, 800).await?;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &map_of(ID, "a.ts")))
        .await
        .assert_status(422)
        .assert_invalid(&["files"]);

    assert_eq!(count("source_maps").await?, 4, "a refused upload removes nothing");

    Ok(())
}

/// The debug ids are in the public files of the site, so any person can send an event for each map. Such
/// an event changes the order, but it protects no map: else a person can stop each new build.
#[laravel::test]
async fn an_event_does_not_protect_a_map_of_a_full_project(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);
    let content = map_of(ID, "a.ts");
    let size = i64::try_from(content.len()).unwrap_or(i64::MAX);
    // Four maps of 100 must go.
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    row(&project, Some(release), &id_of(1), limit - 200 - size, Some(900), 900).await?;
    // No event used these three in the last 24 hours.
    row(&project, None, &id_of(2), 100, Some(30), 800).await?;
    row(&project, None, &id_of(3), 100, None, 700).await?;
    row(&project, None, &id_of(4), 100, None, 300).await?;
    // Events used these two today. The older build goes first, also when its event is the newer one.
    row(&project, None, &id_of(5), 100, Some(1), 600).await?;
    row(&project, None, &id_of(6), 100, Some(20), 500).await?;
    row(&project, None, &id_of(7), 100, None, 23).await?;

    app.post(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&token)
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201)
        .assert_json_path("data.removed", 4);

    assert_eq!(debug_ids().await?, [id_of(1), id_of(6), id_of(7), ID.to_owned()]);

    Ok(())
}

/// Nobody gave a name to the maps with no release, so they also make room for a release. A map of a
/// release never goes.
#[laravel::test]
async fn an_upload_of_a_release_removes_the_oldest_maps_with_no_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let limit = i64::try_from(store::project_limit_bytes()).unwrap_or(i64::MAX);
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    row(&project, Some(release), &id_of(1), 1000, None, 900).await?;
    row(&project, None, &id_of(2), limit - 2000, None, 800).await?;
    row(&project, None, &id_of(3), 1000, None, 700).await?;
    let upload = || {
        app.post(format!("/api/v1/projects/{}/source-maps", project.id))
            .token(&token)
            .form([("release", "1.0.0")])
            .attach("files[]", map("a.js.map", &map_of(ID, "a.ts")))
    };

    upload()
        .await
        .assert_status(201)
        .assert_json_path("data.release.version", "1.0.0")
        .assert_json_path("data.removed", 1);
    assert_eq!(debug_ids().await?, [id_of(1), id_of(3), ID.to_owned()]);

    // The maps of a release fill the project, so the upload stores nothing.
    db::table("source_maps")
        .filter(col("debug_id").eq(id_of(1)))
        .update(values! { size: limit })
        .await?;
    db::table("source_maps").filter(col("debug_id").eq(ID)).delete().await?;
    upload().await.assert_status(422).assert_invalid(&["files"]);
    assert_eq!(debug_ids().await?, [id_of(1), id_of(3)]);

    Ok(())
}

#[laravel::test]
async fn the_delete_keeps_a_file_that_another_map_has(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);
    let content = map_of(ID, "a.ts");
    app.post(&url)
        .token(&token)
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201);
    app.post(&url)
        .token(&token)
        .form([("release", "1.0.0")])
        .attach("files[]", map("a.js.map", &content))
        .await
        .assert_status(201);
    let path = store::file_path(project.id, &store::sha256(content.as_bytes()));
    let ids: Vec<i64> = db::table("source_maps").order_by(col("id").asc()).pluck("id").await?;

    app.delete(format!("{url}/{}", ids[0]))
        .token(&token)
        .await
        .assert_status(204);
    assert!(path.exists(), "the map of the release has the same content");
    app.delete(format!("{url}/{}", ids[1]))
        .token(&token)
        .await
        .assert_status(204);
    assert!(!path.exists());

    Ok(())
}

#[laravel::test]
async fn the_maps_with_no_release_have_a_list(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let reader = token(&user, &["releases:read"]).await;
    let release = db::table("releases")
        .insert_get_id(values! { project_id: project.id, version: "0.9.0" }, "id")
        .await?;
    row(&project, Some(release), &id_of(1), 10, None, 1).await?;
    row(&project, None, &id_of(3), 10, None, 1).await?;
    row(&project, None, &id_of(2), 10, None, 1).await?;
    row(&other_project().await?, None, &id_of(4), 10, None, 1).await?;

    app.get(format!("/api/v1/projects/{}/source-maps", project.id))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data.0.debug_id", id_of(2))
        .assert_json_path("data.1.debug_id", id_of(3))
        .assert_json_missing_path("data.2");

    Ok(())
}

#[laravel::test]
async fn the_releases_page_shows_the_newest_maps_with_no_release(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let page = format!("/projects/{}/releases", project.id);
    app.get(&page)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("sourceMaps.total", 0);

    for number in 1..=30 {
        row(&project, None, &id_of(number), 10, None, i64::from(number)).await?;
    }
    app.get(&page)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("sourceMaps.data", 25)
        .equals("sourceMaps.data.0.debug_id", id_of(1))
        .equals("sourceMaps.total", 30)
        .equals("sourceMaps.total_size", 300);

    Ok(())
}

/// `missing` has the place of the map id in the path of the delete. Each method keeps its own route.
#[laravel::test]
async fn the_missing_route_and_the_delete_route_are_apart(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = token(&user, &["releases:write"]).await;
    let id = row(&project, None, ID, 10, None, 1).await?;
    let url = format!("/api/v1/projects/{}/source-maps", project.id);

    missing(
        &app,
        &token,
        &project,
        json!([{ "debug_id": OTHER_ID, "sha256": "0".repeat(64) }]),
    )
    .await
    .assert_status(200)
    .assert_exact_json(json!({ "data": { "missing": [OTHER_ID] } }));
    assert_eq!(count("source_maps").await?, 1, "the question removes no map");

    app.delete(format!("{url}/{id}")).token(&token).await.assert_status(204);
    assert_eq!(count("source_maps").await?, 0);

    Ok(())
}
