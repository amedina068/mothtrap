//! The settings page, its update and the environments. Ports `ProjectPagesTest` (settings) of the
//! PHP app.

mod support;

use app::actions::update_project::{self, SettingsPatch};
use app::models::{Environment, Project, Role};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::{other_project, project_workspace};

async fn fresh(project: &Project) -> laravel::Result<Project> {
    Ok(Project::find(project.id).await?.expect("the project exists"))
}

async fn environment(project: &Project, name: &str) -> laravel::Result<Environment> {
    create!(Environment {
        project_id: project.id,
        name
    })
    .await
}

fn valid_settings() -> Value {
    json!({
        "name": "Checkout web",
        "platform": "vue",
        "event_retention_days": 30,
        "rate_limit_per_minute": 600,
        "issue_limit_per_minute": 50,
        "scrub_defaults": true,
        "scrub_rules": ["IBAN", "phone", "iban"],
        "scrub_allow": ["Token_Type", "session-kind", "token_type", "user[token_type]"],
        "hide_emails": true,
    })
}

fn other_default_app() -> Application {
    app::testing::configure()
        .with_envs([("MOTHTRAP_DEFAULT_RATE_LIMIT", "250")])
        .create()
}

fn no_default_app() -> Application {
    app::testing::configure()
        .with_envs([("MOTHTRAP_DEFAULT_RATE_LIMIT", "0")])
        .create()
}

/// The settings page and the Keys page of a project with no limit show the default of the ingest.
async fn assert_default_rate_limit(app: &Application, expected: Value) -> laravel::Result<()> {
    let (user, _, mut project) = project_workspace(Role::Admin).await?;
    let changes = SettingsPatch {
        rate_limit_per_minute: Some(None),
        ..SettingsPatch::default()
    };
    update_project::patch_settings(&mut project, changes).await?;

    app.get(format!("/projects/{}/settings", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("project.rate_limit_per_minute", json!(null))
        .equals("default_rate_limit", expected.clone());
    app.get(format!("/projects/{}/keys", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("project_rate_limit", json!(null))
        .equals("default_rate_limit", expected);

    Ok(())
}

#[laravel::test]
async fn the_pages_show_the_default_rate_limit(app: Application) -> laravel::Result<()> {
    assert_default_rate_limit(&app, json!(1000)).await
}

#[laravel::test(app = other_default_app)]
async fn the_pages_show_the_default_rate_limit_of_the_environment(app: Application) -> laravel::Result<()> {
    assert_default_rate_limit(&app, json!(250)).await
}

#[laravel::test(app = no_default_app)]
async fn the_pages_show_no_default_rate_limit_when_it_is_off(app: Application) -> laravel::Result<()> {
    assert_default_rate_limit(&app, json!(null)).await
}

#[laravel::test]
async fn the_settings_page_and_update(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    environment(&project, "staging").await?;
    environment(&project, "production").await?;
    let settings = format!("/projects/{}/settings", project.id);

    app.get(&settings)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("projects/Settings")
        .equals("project.id", project.id)
        .equals("project.name", "Checkout")
        .equals("project.slug", "checkout")
        .missing("project.grouping_version")
        .equals("project.event_retention_days", 90)
        .equals("project.issue_limit_per_minute", 100)
        .equals("project.scrub_defaults", true)
        .equals("project.scrub_rules", json!([]))
        .equals("project.scrub_allow", json!([]))
        .equals("project.hide_emails", false)
        .has_count("platforms", 10)
        .equals("platforms.0", json!({ "value": "laravel", "label": "Laravel" }))
        .equals("environments.0.name", "production")
        .equals("environments.1.name", "staging")
        .equals("environments.1.is_hidden", false)
        .equals("can", json!({ "update": true, "delete": true }))
        .equals("workspace.project.id", project.id);

    app.patch(&settings)
        .acting_as(&user)
        .from(&settings)
        .json(valid_settings())
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": "Project settings saved." }),
        );

    let project = fresh(&project).await?;
    assert_eq!(project.name, "Checkout web");
    assert_eq!(project.platform.as_deref(), Some("vue"));
    assert_eq!(project.event_retention_days, 30);
    assert_eq!(project.rate_limit_per_minute, Some(600));
    assert_eq!(project.issue_limit_per_minute, Some(50));
    assert_eq!(project.scrub_rules, Some(json!(["iban", "phone"])));
    assert_eq!(
        project.scrub_allow,
        Some(json!(["token_type", "session-kind", "user[token_type]"]))
    );

    app.get(&settings)
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("project.scrub_rules", json!(["iban", "phone"]))
        .equals(
            "project.scrub_allow",
            json!(["token_type", "session-kind", "user[token_type]"]),
        )
        .equals("project.hide_emails", true);

    Ok(())
}

#[laravel::test]
async fn an_empty_list_clears_the_rules_and_no_platform_keeps_the_platform(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Owner).await?;
    let settings = format!("/projects/{}/settings", project.id);

    app.patch(&settings)
        .acting_as(&user)
        .json(valid_settings())
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    app.patch(&settings)
        .acting_as(&user)
        .json(json!({
            "name": "Checkout web",
            "platform": null,
            "event_retention_days": 30,
            "rate_limit_per_minute": null,
            "issue_limit_per_minute": null,
            "scrub_defaults": false,
            "scrub_rules": [],
        }))
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    let project = fresh(&project).await?;
    assert_eq!(project.scrub_rules, None);
    assert_eq!(
        project.scrub_allow,
        Some(json!(["token_type", "session-kind", "user[token_type]"])),
        "a form with no field keeps the names"
    );
    assert_eq!(project.platform.as_deref(), Some("vue"));
    assert_eq!(project.rate_limit_per_minute, None);
    assert_eq!(
        project.issue_limit_per_minute, None,
        "an empty field turns the limit off"
    );
    assert!(!project.scrub_defaults);
    assert!(project.hide_emails, "a form with no field keeps the switch");

    let mut form = valid_settings();
    form["scrub_allow"] = json!([]);
    form["hide_emails"] = json!(false);
    app.patch(&settings)
        .acting_as(&user)
        .json(form)
        .header("x-inertia", "true")
        .await
        .assert_redirect();
    let project = fresh(&project).await?;
    assert_eq!(project.scrub_allow, None);
    assert!(!project.hide_emails);

    Ok(())
}

#[laravel::test]
async fn the_settings_refuse_bad_values(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let settings = format!("/projects/{}/settings", project.id);

    app.patch(&settings)
        .acting_as(&user)
        .from(&settings)
        .json(json!({
            "name": "",
            "platform": "cobol",
            "event_retention_days": 0,
            "rate_limit_per_minute": 0,
            "issue_limit_per_minute": 0,
            "scrub_defaults": true,
            "scrub_rules": ["a b"],
            "scrub_allow": ["token type"],
        }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&[
            "name",
            "platform",
            "event_retention_days",
            "rate_limit_per_minute",
            "issue_limit_per_minute",
            "scrub_rules.0",
            "scrub_allow.0",
        ])
        .assert_invalid_messages(&[
            (
                "scrub_rules.0",
                "A PII key word can have letters, numbers, \"_\", \"-\" and \".\" only.",
            ),
            (
                "scrub_allow.0",
                "An allowed key can have letters, numbers, \"_\", \"-\", \".\", \"[\" and \"]\" only.",
            ),
        ]);

    let too_many: Vec<String> = (0..51).map(|index| format!("word{index}")).collect();
    app.patch(&settings)
        .acting_as(&user)
        .from(&settings)
        .json(json!({
            "name": "Checkout",
            "event_retention_days": 3651,
            "scrub_defaults": true,
            "scrub_rules": too_many,
            "scrub_allow": too_many,
        }))
        .header("x-inertia", "true")
        .await
        .assert_invalid(&["event_retention_days", "scrub_rules", "scrub_allow"]);

    assert_eq!(fresh(&project).await?.name, "Checkout");

    Ok(())
}

#[laravel::test]
async fn a_member_reads_the_settings_but_cannot_change_them(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Member).await?;
    let staging = environment(&project, "staging").await?;
    let settings = format!("/projects/{}/settings", project.id);

    app.get(&settings)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can", json!({ "update": false, "delete": false }));

    app.patch(&settings)
        .acting_as(&user)
        .json(json!({ "name": "X", "event_retention_days": 9, "scrub_defaults": true, "scrub_rules": [] }))
        .await
        .assert_forbidden();
    app.patch(format!("/projects/{}/environments/{}", project.id, staging.id))
        .acting_as(&user)
        .json(json!({ "is_hidden": true }))
        .await
        .assert_forbidden();

    assert_eq!(fresh(&project).await?.name, "Checkout");

    Ok(())
}

#[laravel::test]
async fn an_environment_can_be_hidden(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = project_workspace(Role::Owner).await?;
    let staging = environment(&project, "staging").await?;
    let url = format!("/projects/{}/environments/{}", project.id, staging.id);

    app.patch(&url)
        .acting_as(&user)
        .json(json!({ "is_hidden": true }))
        .follow_redirects()
        .await
        .assert_inertia()
        .missing_flash("toast");

    let hidden = Environment::find(staging.id).await?.expect("the environment exists");
    assert!(hidden.is_hidden);

    // An environment of another project answers 404.
    let sibling = create!(Project::factory() {
        organization_id: organization.id,
        name: "Sibling",
        slug: "sibling",
    })
    .await?;
    let other = environment(&sibling, "staging").await?;
    app.patch(format!("/projects/{}/environments/{}", project.id, other.id))
        .acting_as(&user)
        .json(json!({ "is_hidden": true }))
        .await
        .assert_not_found();
    assert!(
        !Environment::find(other.id)
            .await?
            .expect("the environment exists")
            .is_hidden
    );

    app.patch(&url)
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_invalid(&["is_hidden"]);

    Ok(())
}

/// An owner of one organization cannot change the environments or the settings of a project of
/// another organization. Each write answers 404 and changes nothing.
#[laravel::test]
async fn a_write_on_a_project_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = project_workspace(Role::Owner).await?;
    let foreign = other_project().await?;
    let staging = environment(&foreign, "staging").await?;

    app.patch(format!("/projects/{}/environments/{}", foreign.id, staging.id))
        .acting_as(&user)
        .json(json!({ "is_hidden": true }))
        .await
        .assert_not_found();
    app.patch(format!("/projects/{}/settings", foreign.id))
        .acting_as(&user)
        .json(valid_settings())
        .await
        .assert_not_found();

    let environment = Environment::find(staging.id).await?.expect("the environment exists");
    assert!(!environment.is_hidden);
    assert_eq!(fresh(&foreign).await?.name, "Elsewhere");

    Ok(())
}

/// The REST API and the admin MCP tool change only the fields that they send.
#[laravel::test]
async fn a_patch_writes_only_its_fields(_app: Application) -> laravel::Result<()> {
    let (_, _, mut project) = project_workspace(Role::Owner).await?;
    update_project::update_settings(
        &mut project,
        update_project::Settings {
            name: "Checkout".to_owned(),
            platform: Some("laravel".to_owned()),
            event_retention_days: 90,
            rate_limit_per_minute: Some(1000),
            issue_limit_per_minute: Some(100),
            scrub_defaults: true,
            scrub_rules: vec!["iban".to_owned()],
            scrub_allow: Some(vec!["token_type".to_owned()]),
            hide_emails: Some(true),
        },
    )
    .await?;

    let patch = SettingsPatch {
        event_retention_days: Some(30),
        ..SettingsPatch::default()
    };
    update_project::patch_settings(&mut project, patch).await?;

    let stored = fresh(&project).await?;
    assert_eq!(stored.event_retention_days, 30);
    assert_eq!(stored.name, "Checkout");
    assert_eq!(stored.platform.as_deref(), Some("laravel"));
    assert_eq!(stored.rate_limit_per_minute, Some(1000));
    assert!(stored.scrub_defaults);
    assert_eq!(stored.scrub_allow, Some(json!(["token_type"])));
    assert!(stored.hide_emails);
    assert_eq!(project.event_retention_days, 30);

    let patch = SettingsPatch {
        name: Some("  Billing  ".to_owned()),
        platform: Some(None),
        rate_limit_per_minute: Some(None),
        scrub_defaults: Some(false),
        hide_emails: Some(false),
        ..SettingsPatch::default()
    };
    update_project::patch_settings(&mut project, patch).await?;

    let stored = fresh(&project).await?;
    assert_eq!(stored.name, "Billing");
    assert_eq!(stored.platform, None);
    assert_eq!(stored.rate_limit_per_minute, None);
    assert!(!stored.scrub_defaults);
    assert!(!stored.hide_emails);
    assert_eq!(stored.event_retention_days, 30);

    Ok(())
}

/// A page that was open before the upgrade does not know the field.
#[laravel::test]
async fn a_form_with_no_issue_limit_keeps_the_stored_limit(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    let mut form = valid_settings();
    form.as_object_mut().unwrap().remove("issue_limit_per_minute");

    app.patch(format!("/projects/{}/settings", project.id))
        .acting_as(&user)
        .json(form)
        .header("x-inertia", "true")
        .await
        .assert_redirect();

    assert_eq!(fresh(&project).await?.issue_limit_per_minute, Some(100));

    Ok(())
}

/// A person with the browser key can send a new environment with each event. The settings page and
/// the page of the alert rules have the 500 oldest ones, so the real environments stay.
#[laravel::test]
async fn the_pages_have_at_most_500_environments_and_say_how_many_more(app: Application) -> laravel::Result<()> {
    let (user, _, project) = project_workspace(Role::Admin).await?;
    environment(&project, "production").await?;
    for n in 0..510 {
        environment(&project, &format!("a{n:03}")).await?;
    }

    for page in ["settings", "alerts"] {
        let answer = app
            .get(format!("/projects/{}/{page}", project.id))
            .acting_as(&user)
            .await;
        let answer = answer.assert_ok().assert_inertia();
        let environments = answer.prop("environments").and_then(Value::as_array).expect("the list");
        let name = |entry: &Value| entry.get("name").unwrap_or(entry).clone();

        assert_eq!(environments.len(), 500, "{page}");
        assert_eq!(name(&environments[0]), "a000", "{page}");
        assert_eq!(name(&environments[499]), "production", "{page}");
        answer.equals("omitted_environments", 11);
    }

    Ok(())
}
