use std::sync::{Arc, Mutex};

use app::actions::create_project::create_project;
use app::actions::project_keys;
use app::models::{KeyKind, KeyScope, Organization, OrganizationUser, Project, ProjectKey, Role, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn member(role: Role) -> laravel::Result<(User, Organization)> {
    let user = User::factory().create().await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok((user, organization))
}

#[laravel::test]
async fn the_dashboard_route_redirects_to_the_projects(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Owner).await?;

    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_redirect_to("/projects");

    Ok(())
}

#[laravel::test]
async fn the_project_list_shows_the_projects_of_the_organization(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Admin).await?;
    let backend = create_project(&organization, "Backend", Some("laravel")).await?;
    create_project(&organization, "API", None).await?;

    let page = app.get("/projects").acting_as(&user).await.assert_ok().assert_inertia();

    page.component("projects/Index")
        .has_count("projects", 2)
        .equals("projects.0.name", "API")
        .equals("projects.1.id", backend.id)
        .equals("projects.1.slug", "backend")
        .equals("projects.1.platform", "laravel")
        .equals("can.create", true)
        .missing("stats")
        .deferred("default", &["stats"]);

    page.load_deferred_props()
        .await
        .has_count("stats", 2)
        .equals("stats.1.id", backend.id)
        .equals("stats.1.unresolved_count", 0)
        .equals("stats.1.events_24h", 0)
        .has_count("stats.1.sparkline", 24)
        .equals("stats.1.last_seen", json!(null));

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_create_a_project(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Member).await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("can.create", false)
        .equals("projects", json!([]))
        .equals("stats", json!([]));

    Ok(())
}

#[laravel::test]
async fn a_user_without_an_organization_sees_an_empty_list(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("projects", json!([]))
        .equals("stats", json!([]))
        .equals("can.create", false)
        .equals("workspace", json!(null));

    Ok(())
}

#[laravel::test]
async fn each_page_shares_the_user_and_the_workspace(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Owner).await?;
    let project = create_project(&organization, "Backend", None).await?;

    app.get("/projects")
        .acting_as(&user)
        .cookie("sidebar_state", "false")
        .await
        .assert_inertia()
        .equals("name", "Mothtrap")
        .equals(
            "auth.user",
            json!({ "id": user.id, "name": user.name, "email": user.email, "two_factor_enabled": false }),
        )
        .equals("sidebarOpen", false)
        .equals(
            "workspace.organization",
            json!({ "id": organization.id, "name": "Acme", "role": "owner" }),
        )
        .equals(
            "workspace.projects",
            json!([{ "id": project.id, "name": "Backend", "platform": null, "had_issue": false }]),
        )
        .equals("workspace.project", json!(null))
        .has("mail_health");

    Ok(())
}

#[laravel::test]
async fn an_admin_creates_a_project_with_keys(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Admin).await?;

    app.get("/projects/create")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("projects/Create")
        .has_count("platforms", 12)
        .equals(
            "platforms.2",
            json!({ "value": "javascript", "label": "JavaScript (browser)" }),
        )
        .equals("platforms.9", json!({ "value": "rust", "label": "Rust" }))
        .equals("platforms.10", json!({ "value": "go", "label": "Go" }));

    let response = app
        .post("/projects")
        .acting_as(&user)
        .form([("name", "  Billing\n\u{202E}API "), ("platform", "laravel")])
        .await;

    let project = Project::query()
        .filter(Project::name.eq("Billing API"))
        .first()
        .await?
        .expect("the project exists");
    // The first-run page shows the keys and the SDK snippets.
    response.assert_redirect_to(format!("/projects/{}/first-event", project.id));
    assert_eq!(project.organization_id, organization.id);
    assert_eq!(project.platform.as_deref(), Some("laravel"));
    // The browser key is public, so a new project has a limit. Each key has no own limit.
    assert_eq!(project.rate_limit_per_minute, Some(1000));

    // A new project gets one server key and one browser key, and no Sentry or Rollbar key.
    let mut keys: Vec<(KeyKind, Option<KeyScope>, String, String)> = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id))
        .order_by(ProjectKey::id.asc())
        .get()
        .await?
        .into_iter()
        .inspect(|key| {
            assert!(key.rate_limit_per_minute.is_none());
            assert!(key.is_active);
        })
        .map(|key| (key.kind, key.scope, key.name, key.public_key.as_str()[..4].to_owned()))
        .collect();
    keys.sort_by_key(|key| key.3.clone());
    assert_eq!(
        keys,
        [
            (
                KeyKind::Rustybar,
                Some(KeyScope::Browser),
                "Browser key".to_owned(),
                "mtp_".to_owned()
            ),
            (
                KeyKind::Rustybar,
                Some(KeyScope::Server),
                "Server key".to_owned(),
                "mts_".to_owned()
            ),
        ]
    );

    // The first-run page shows the new server key one time. The database holds its digest.
    let first_run = app
        .get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .with_cookies_from(&response)
        .await;
    let inertia = first_run.assert_inertia();
    inertia
        .flash(
            "toast",
            json!({ "type": "success", "message": "Project Billing API created." }),
        )
        .flash("server_token.name", "Server key");
    let value = inertia.page().flash["server_token"]["value"]
        .as_str()
        .expect("the flash has the server key")
        .to_owned();
    let server = ProjectKey::query()
        .filter(ProjectKey::project_id.eq(project.id) & ProjectKey::scope.eq(KeyScope::Server))
        .first()
        .await?
        .expect("the server key");
    assert_eq!(Some(server.public_key), project_keys::digest(&value));

    let again = app
        .get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .with_cookies_from(&first_run)
        .await;
    again.assert_inertia().missing_flash("server_token");
    assert!(!again.text().contains(&value));

    Ok(())
}

/// The first event sets the platform when the person chose none.
#[laravel::test]
async fn a_project_needs_only_a_name(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Admin).await?;

    app.post("/projects")
        .acting_as(&user)
        .form([("name", "Billing API"), ("platform", "")])
        .await
        .assert_redirect();
    app.post("/projects")
        .acting_as(&user)
        .form([("name", "Shop")])
        .await
        .assert_redirect();

    let platforms = Project::query().pluck(Project::platform).await?;
    assert_eq!(platforms, [None, None]);

    Ok(())
}

#[laravel::test]
async fn the_create_form_refuses_bad_values(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Owner).await?;

    app.post("/projects")
        .acting_as(&user)
        .from("/projects/create")
        .form([("name", ""), ("platform", "cobol")])
        .await
        .assert_invalid(&["name", "platform"]);
    app.post("/projects")
        .acting_as(&user)
        .from("/projects/create")
        .form([("name", "x".repeat(256))])
        .await
        .assert_invalid(&["name"]);

    assert_eq!(Project::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_open_the_create_form_or_create_a_project(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Member).await?;

    app.get("/projects/create").acting_as(&user).await.assert_forbidden();
    app.post("/projects")
        .acting_as(&user)
        .form([("name", "X"), ("platform", "php")])
        .await
        .assert_forbidden();

    // A user with no organization has nowhere to create a project.
    let loner = User::factory().create().await?;
    app.get("/projects/create").acting_as(&loner).await.assert_not_found();

    assert_eq!(Project::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_project_opens_on_its_issues(app: Application) -> laravel::Result<()> {
    let (user, organization) = member(Role::Member).await?;
    let project = create_project(&organization, "Backend", None).await?;

    app.get(format!("/projects/{}", project.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/projects/{}/issues", project.id));

    Ok(())
}

#[laravel::test]
async fn a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _) = member(Role::Owner).await?;
    let other = create!(Organization {
        name: "Other",
        slug: "other"
    })
    .await?;
    let project = create_project(&other, "Elsewhere", None).await?;

    for path in ["", "/first-event", "/releases", "/keys", "/settings"] {
        app.get(format!("/projects/{}{path}", project.id))
            .acting_as(&user)
            .await
            .assert_not_found();
    }

    app.patch(format!("/projects/{}/settings", project.id))
        .acting_as(&user)
        .json(json!({ "name": "Taken", "event_retention_days": 9, "scrub_defaults": true, "scrub_rules": [] }))
        .await
        .assert_not_found();
    app.get("/projects/not-a-number/keys")
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

/// Rule Z4: the current organization is the first organization that the user joined. The user can
/// still open a project of the other organization, but the switcher shows the first one.
#[laravel::test]
async fn the_current_organization_is_the_first_one_joined(app: Application) -> laravel::Result<()> {
    let (user, first) = member(Role::Member).await?;
    let second = create!(Organization {
        name: "Second",
        slug: "second"
    })
    .await?;
    create!(OrganizationUser {
        organization_id: second.id,
        user_id: user.id,
        role: Role::Owner,
    })
    .await?;
    let first_project = create_project(&first, "First app", None).await?;
    let second_project = create_project(&second, "Second app", None).await?;

    app.get("/projects")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("projects.0.id", first_project.id)
        .has_count("projects", 1)
        .equals("can.create", false)
        .equals(
            "workspace.organization",
            json!({ "id": first.id, "name": "Acme", "role": "member" }),
        );
    app.get("/projects/create").acting_as(&user).await.assert_forbidden();

    // The role comes from the organization of the project.
    app.get(format!("/projects/{}/keys", second_project.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can.manage", true)
        .equals("workspace.project", json!(null));

    app.get(format!("/projects/{}/keys", first_project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("can.manage", false)
        .equals(
            "workspace.project",
            json!({ "id": first_project.id, "name": "First app", "platform": null, "had_issue": false }),
        );

    Ok(())
}

/// Two creates in one organization at the same time must not pick the same slug. The create
/// locks the organization row before it reads the slugs. SQLite has no row locks, so the test
/// checks the order of the queries. On Postgres, it also checks FOR UPDATE.
#[laravel::test]
async fn the_create_locks_the_organization_before_it_picks_the_slug(_app: Application) -> laravel::Result<()> {
    let (_, organization) = member(Role::Owner).await?;

    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase().replace('`', "\"")));

    create_project(&organization, "Backend", None).await?;

    let queries = log.lock().unwrap().clone();
    let position = |pattern: &dyn Fn(&str) -> bool| queries.iter().position(|sql| pattern(sql));
    let transaction = position(&|sql| sql.starts_with("savepoint") || sql.starts_with("begin"));
    let lock = position(&|sql| sql.starts_with("select") && sql.contains("from \"organizations\""));
    let slug = position(&|sql| sql.starts_with("select") && sql.contains("from \"projects\"") && sql.contains("slug"));

    let (Some(transaction), Some(lock), Some(slug)) = (transaction, lock, slug) else {
        panic!("Missing transaction, lock or slug check in {queries:#?}");
    };
    assert!(transaction < lock, "{queries:#?}");
    assert!(lock < slug, "{queries:#?}");

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        assert!(queries[lock].contains("for update"), "{}", queries[lock]);
    }

    Ok(())
}
