//! The code links of slice G1 (`.council/github-integration/PLAN.md`, section 10): the
//! repository link of a project, and `source_url` and `source_ref` on each frame of the issue
//! page, the REST event JSON and the MCP `get-event` tool.

mod support;

use app::models::{IssueId, Organization, Project, ProjectRepository, Role, User};
use app::services::api_tokens::{self, ISSUES_READ};
use laravel::db::{self, values};
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

struct Linked {
    admin: User,
    project: Project,
    issue: IssueId,
}

/// An admin, a project and one issue. `link` saves `acme/shop` with the extra fields.
async fn linked(app: &Application, link: Option<Value>) -> laravel::Result<Linked> {
    let (admin, _, project) = workspace(Role::Admin).await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    if let Some(extra) = link {
        let mut body = json!({
            "owner": "acme",
            "name": "shop",
            "default_branch": "main",
            "source_root": null,
            "strip_prefixes": [],
        });
        body.as_object_mut()
            .expect("an object")
            .extend(extra.as_object().cloned().unwrap_or_default());

        app.put(format!("/projects/{}/repository", project.id))
            .acting_as(&admin)
            .header("x-inertia", "true")
            .json(body)
            .await
            .assert_redirect();
    }

    Ok(Linked { admin, project, issue })
}

fn payload(frames: Value) -> Value {
    let mut payload = json!({
        "platform": "php",
        "level": "error",
        "exception": { "values": [{ "type": "RuntimeException", "value": "No card", "stacktrace": {} }] },
    });
    payload["exception"]["values"][0]["stacktrace"]["frames"] = frames;

    payload
}

fn payments_frame() -> Value {
    json!({ "filename": "app/Services/Payments.php", "function": "charge", "lineno": 44, "in_app": true })
}

/// The frames of the first exception on the issue page, the most recent call first.
async fn page_frames(app: &Application, linked: &Linked) -> Vec<Value> {
    let page = app
        .get(format!("/projects/{}/issues/{}", linked.project.id, linked.issue))
        .acting_as(&linked.admin)
        .await
        .assert_ok()
        .assert_inertia();

    page.prop("detail.exceptions.0.frames")
        .and_then(Value::as_array)
        .cloned()
        .expect("a frame list")
}

async fn first_url(app: &Application, linked: &Linked) -> (Value, Value) {
    let frames = page_frames(app, linked).await;

    (frames[0]["source_url"].clone(), frames[0]["source_ref"].clone())
}

#[laravel::test]
async fn an_admin_saves_the_link_and_a_member_or_an_outsider_cannot(app: Application) -> laravel::Result<()> {
    let (admin, organization, project) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let url = format!("/projects/{}/repository", project.id);
    let settings = format!("/projects/{}/settings", project.id);
    let body = json!({
        "owner": "acme",
        "name": "shop",
        "default_branch": "main",
        "source_root": "/apps/shop/",
        "strip_prefixes": ["/var/www/html/"],
    });

    app.put(&url)
        .acting_as(&admin)
        .from(&settings)
        .json(body.clone())
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": "Repository link saved." }),
        );

    let link = ProjectRepository::query()
        .filter(ProjectRepository::project_id.eq(project.id))
        .first()
        .await?
        .expect("the link exists");
    assert_eq!(link.web_url, "https://github.com");
    assert_eq!(link.provider, "github");
    assert_eq!((link.owner.as_str(), link.name.as_str()), ("acme", "shop"));
    assert_eq!(link.source_root.as_deref(), Some("apps/shop"));
    assert_eq!(link.strip_prefixes.0, ["/var/www/html/"]);

    // A second save replaces the link.
    app.put(&url)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(json!({ "owner": "acme", "name": "web", "default_branch": "trunk", "strip_prefixes": [] }))
        .await
        .assert_redirect();
    assert_eq!(count("project_repositories").await?, 1);

    app.put(&url)
        .acting_as(&member)
        .json(body.clone())
        .await
        .assert_forbidden();
    app.delete(&url).acting_as(&member).await.assert_forbidden();
    app.put(&url)
        .acting_as(&outsider)
        .json(body.clone())
        .await
        .assert_not_found();
    app.delete(&url).acting_as(&outsider).await.assert_not_found();
    assert_eq!(count("project_repositories").await?, 1);

    app.delete(&url)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    assert_eq!(count("project_repositories").await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_input_is_checked(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = workspace(Role::Owner).await?;
    let url = format!("/projects/{}/repository", project.id);
    let settings = format!("/projects/{}/settings", project.id);
    let send = |body: Value| {
        app.put(&url)
            .acting_as(&admin)
            .from(&settings)
            .header("x-inertia", "true")
            .json(body)
    };

    send(json!({
        "owner": "acme",
        "name": "shop",
        "web_url": "https://evil.example",
        "default_branch": "main",
        "strip_prefixes": [],
    }))
    .await
    .assert_invalid(&["web_url"]);

    send(json!({
        "owner": "acme/evil",
        "name": "shop?x",
        "default_branch": "",
        "strip_prefixes": (0..11).map(|n| format!("/p{n}/")).collect::<Vec<_>>(),
    }))
    .await
    .assert_invalid(&["owner", "name", "default_branch", "strip_prefixes"]);

    send(json!({ "owner": "acme", "name": "shop", "default_branch": "../main", "strip_prefixes": [] }))
        .await
        .assert_invalid(&["default_branch"]);
    send(json!({ "owner": "..", "name": "shop", "default_branch": "main", "strip_prefixes": [] }))
        .await
        .assert_invalid(&["owner"]);
    send(json!({
        "owner": "acme",
        "name": "shop",
        "default_branch": "main",
        "source_root": "apps/../secret",
        "strip_prefixes": [],
    }))
    .await
    .assert_invalid(&["source_root"]);

    assert_eq!(count("project_repositories").await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_full_sha_release_gives_a_commit_link_on_the_page_the_api_and_mcp(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({}))).await?;
    let (_, event_id) = create_event_in(
        linked.issue,
        payload(json!([payments_frame()])),
        Some("production"),
        Some(SHA),
    )
    .await?;
    let expected = format!("https://github.com/acme/shop/blob/{SHA}/app/Services/Payments.php#L44");

    let (url, reference) = first_url(&app, &linked).await;
    assert_eq!(url, json!(expected));
    assert_eq!(reference, json!("commit"));

    let token = api_tokens::create_token(&linked.admin, "agent", &[ISSUES_READ.to_owned()], None)
        .await?
        .expect("a valid token request")
        .plain_text;
    app.get(format!("/api/v1/projects/{}/events/{event_id}", linked.project.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.exceptions.0.frames.0.source_url", expected.clone())
        .assert_json_path("data.exceptions.0.frames.0.source_ref", "commit");

    let answer: Value = app
        .post("/mcp")
        .token(&token)
        .header("accept", "application/json, text/event-stream")
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "get-event", "arguments": { "event_id": event_id } },
        }))
        .await
        .json();
    let text = answer["result"]["content"][0]["text"].as_str().expect("a tool text");
    let data: Value = serde_json::from_str(text).expect("the tool text is JSON");
    let untrusted = &data["untrusted_event_data"];
    assert_eq!(untrusted["exceptions"][0]["frames"][0]["source_url"], json!(expected));
    assert_eq!(untrusted["exceptions"][0]["frames"][0]["source_ref"], json!("commit"));
    assert_eq!(untrusted["code_locations"][0]["source_url"], json!(expected));

    Ok(())
}

#[laravel::test]
async fn a_short_sha_in_the_release_name_gives_a_commit_link(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({}))).await?;
    create_event_in(
        linked.issue,
        payload(json!([payments_frame()])),
        None,
        Some("shop@2026.12.16+a1b2c3d"),
    )
    .await?;

    let (url, reference) = first_url(&app, &linked).await;
    assert_eq!(
        url,
        json!("https://github.com/acme/shop/blob/a1b2c3d/app/Services/Payments.php#L44")
    );
    assert_eq!(reference, json!("commit"));

    Ok(())
}

#[laravel::test]
async fn a_build_number_gives_a_branch_link(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({ "default_branch": "release/2026" }))).await?;
    create_event_in(linked.issue, payload(json!([payments_frame()])), None, Some("20261216")).await?;

    let (url, reference) = first_url(&app, &linked).await;
    assert_eq!(
        url,
        json!("https://github.com/acme/shop/blob/release/2026/app/Services/Payments.php#L44")
    );
    assert_eq!(reference, json!("branch"));

    Ok(())
}

#[laravel::test]
async fn the_commit_of_the_release_row_wins_over_the_release_name(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({}))).await?;
    let version = "shop@2026.12.16+a1b2c3d";
    let now = app::support::utc::now();
    db::table("releases")
        .insert(values! {
            project_id: linked.project.id,
            version: version,
            commit_sha: SHA,
            commit_source: "deploy",
            created_at: now,
            updated_at: now,
        })
        .await?;
    create_event_in(linked.issue, payload(json!([payments_frame()])), None, Some(version)).await?;

    let (url, _) = first_url(&app, &linked).await;
    assert_eq!(
        url,
        json!(format!(
            "https://github.com/acme/shop/blob/{SHA}/app/Services/Payments.php#L44"
        ))
    );

    Ok(())
}

#[laravel::test]
async fn a_star_prefix_and_the_source_root_shape_the_path(app: Application) -> laravel::Result<()> {
    let linked = linked(
        &app,
        Some(json!({ "strip_prefixes": ["/home/forge/shop/releases/*/"], "source_root": "apps/shop" })),
    )
    .await?;
    let abs_path = "/home/forge/shop/releases/20261216100000/app/X.php";
    create_event_in(
        linked.issue,
        payload(json!([{ "filename": abs_path, "abs_path": abs_path, "lineno": 7, "in_app": true }])),
        None,
        Some(SHA),
    )
    .await?;

    let (url, _) = first_url(&app, &linked).await;
    assert_eq!(
        url,
        json!(format!(
            "https://github.com/acme/shop/blob/{SHA}/apps/shop/app/X.php#L7"
        ))
    );

    Ok(())
}

#[laravel::test]
async fn a_sentry_php_event_gets_paths_relative_to_the_project_folder(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({}))).await?;
    // sentry-php sends `/app/Services/InvoiceMailer.php` with `abs_path` under `/var/www/html/`.
    create_event_in(linked.issue, fixture("laravel-queue-job"), None, Some(SHA)).await?;

    let frames = page_frames(&app, &linked).await;
    assert_eq!(
        frames[0]["source_url"],
        json!(format!(
            "https://github.com/acme/shop/blob/{SHA}/app/Services/InvoiceMailer.php#L27"
        ))
    );
    assert_eq!(
        frames[1]["source_url"],
        json!(format!(
            "https://github.com/acme/shop/blob/{SHA}/app/Jobs/SendInvoiceEmail.php#L38"
        ))
    );
    assert_eq!(frames[2]["source_url"], json!(null));

    Ok(())
}

#[laravel::test]
async fn an_unsafe_path_and_a_vendor_frame_get_no_link(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({ "strip_prefixes": ["/var/www/html/"] }))).await?;
    create_event_in(
        linked.issue,
        payload(json!([
            { "filename": "vendor/laravel/framework/src/Kernel.php", "lineno": 1, "in_app": false },
            { "filename": "app/../../etc/passwd", "lineno": 2, "in_app": true },
            { "filename": "/srv/other/app/X.php", "abs_path": "/srv/other/app/X.php", "lineno": 3, "in_app": true },
            { "filename": "app/My File#1.php", "lineno": 4, "in_app": true },
        ])),
        None,
        Some(SHA),
    )
    .await?;

    let frames = page_frames(&app, &linked).await;
    assert_eq!(
        frames[0]["source_url"],
        json!(format!(
            "https://github.com/acme/shop/blob/{SHA}/app/My%20File%231.php#L4"
        ))
    );

    for frame in &frames[1..] {
        assert_eq!(frame["source_url"], json!(null), "{frame}");
        assert_eq!(frame["source_ref"], json!(null), "{frame}");
    }

    Ok(())
}

#[laravel::test]
async fn a_project_with_no_link_gives_null_for_each_frame(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, None).await?;
    create_event_in(
        linked.issue,
        payload(json!([payments_frame(), { "filename": "routes/web.php", "lineno": 3, "in_app": true }])),
        None,
        Some(SHA),
    )
    .await?;

    for frame in page_frames(&app, &linked).await {
        assert_eq!(frame["source_url"], json!(null));
        assert_eq!(frame["source_ref"], json!(null));
    }

    Ok(())
}

#[laravel::test]
async fn the_settings_page_shows_the_link_and_a_preview(app: Application) -> laravel::Result<()> {
    let linked = linked(&app, Some(json!({}))).await?;
    let settings = format!("/projects/{}/settings", linked.project.id);

    let page = app.get(&settings).acting_as(&linked.admin).await.assert_inertia();
    page.missing("repository").deferred("default", &["repository"]);
    page.load_deferred_props()
        .await
        .equals("repository.link.owner", "acme")
        .equals("repository.link.web_url", "https://github.com")
        .equals("repository.preview", json!(null));

    create_event_in(linked.issue, payload(json!([payments_frame()])), None, Some("20261216")).await?;
    let member = member_of(&organization(&linked.project).await?, Role::Member).await?;

    app.get(&settings)
        .acting_as(&member)
        .await
        .assert_inertia()
        .load_deferred_props()
        .await
        .equals("repository.preview.release", "20261216")
        .equals("repository.preview.frames.0.path", "app/Services/Payments.php")
        .equals("repository.preview.frames.0.source_ref", "branch")
        .equals(
            "repository.preview.frames.0.source_url",
            "https://github.com/acme/shop/blob/main/app/Services/Payments.php#L44",
        );

    Ok(())
}

async fn organization(project: &Project) -> laravel::Result<Organization> {
    Ok(Organization::find(project.organization_id)
        .await?
        .expect("the organization exists"))
}
