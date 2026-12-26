//! The path forms of the REST API. `{project}` takes the id, the slug or
//! `organization-slug/project-slug` (the slash sent as `%2F`). `{issue}` takes the id or the short
//! id, for example `MOTH-123`. A slug of two organizations of the user answers 409. A project or an
//! issue of another organization answers 404 in each form.

mod support;

use app::models::{AlertRule, Organization, OrganizationUser, Project, Release, Role, SignalKind, User};
use app::services::api_tokens::{
    self, ISSUES_DELETE, ISSUES_READ, ISSUES_WRITE, PROJECTS_READ, PROJECTS_WRITE, RELEASES_READ, RELEASES_WRITE,
};
use laravel::db::{self, values};
use laravel::http::Method;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use support::*;

async fn full_token(user: &User) -> String {
    let abilities = [
        ISSUES_READ,
        ISSUES_WRITE,
        ISSUES_DELETE,
        PROJECTS_READ,
        PROJECTS_WRITE,
        RELEASES_READ,
        RELEASES_WRITE,
    ]
    .map(str::to_owned);

    api_tokens::create_token(user, "paths", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

async fn source_map(project: &Project, release: &Release, number: usize) -> laravel::Result<i64> {
    db::table("source_maps")
        .insert_get_id(
            values! {
                project_id: project.id,
                release_id: release.id,
                name: format!("~/app-{number}.js.map"),
                source_file: "~/app.js",
                sha256: "0".repeat(64),
                size: 10,
            },
            "id",
        )
        .await
}

/// The DELETE route removes a rule, so each request has its own.
async fn alert_rule(project: &Project) -> laravel::Result<i64> {
    let rule = create!(AlertRule {
        project_id: project.id,
        name: "A rule",
        trigger: SignalKind::NewIssue,
    })
    .await?;

    Ok(rule.id)
}

/// The project in each path form: the id, the slug and `organization%2Fslug`.
fn project_forms(organization: &Organization, project: &Project) -> [String; 3] {
    [
        project.id.to_string(),
        project.slug.clone(),
        format!("{}%2F{}", organization.slug, project.slug),
    ]
}

#[laravel::test]
async fn each_project_route_accepts_the_id_the_slug_and_the_organization_slug(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let (_, event) = create_event(issue, fixture("message-only")).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "1.0.0",
    })
    .await?;
    let mut maps = 0;
    let mut checked = Vec::new();

    for route in app.routes().iter() {
        if !route.uri.starts_with("/api/v1/projects/{project}") {
            continue;
        }

        for method in route
            .methods
            .iter()
            .filter(|method| !matches!(method.as_str(), "HEAD" | "OPTIONS"))
        {
            let method = Method::from_bytes(method.as_bytes()).expect("a route method");
            let mut statuses = Vec::new();

            for form in project_forms(&organization, &project) {
                maps += 1;
                let source_map = source_map(&project, &release, maps).await?;
                let group = create_discarded_group(project.id, "Error: poll").await?;
                let rule = alert_rule(&project).await?;
                let uri = route
                    .uri
                    .replace("{project}", &form)
                    .replace("{event}", &event)
                    .replace("{release}", &release.id.to_string())
                    .replace("{rule}", &rule.to_string())
                    .replace("{source_map}", &source_map.to_string())
                    .replace("{group}", &group.to_string());
                assert!(!uri.contains('{'), "{uri}: the test has no value for a parameter");

                let request = app.request(method.clone(), &uri).token(&token);
                let request = if method == Method::GET {
                    request
                } else {
                    request.json(json!({}))
                };
                let status = request.await.status();

                assert_ne!(status, StatusCode::NOT_FOUND, "{method} {uri} must find the project");
                statuses.push(status);
            }

            assert!(
                statuses.iter().all(|status| *status == statuses[0]),
                "{method} {}: each form must give the same status: {statuses:?}",
                route.uri
            );
            checked.push(format!("{method} {}", route.uri));
        }
    }

    assert!(checked.len() >= 16, "the test found only {checked:?}");

    Ok(())
}

#[laravel::test]
async fn each_issue_route_accepts_the_id_and_the_short_id(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let mut checked = Vec::new();

    for route in app.routes().iter() {
        if !route.uri.starts_with("/api/v1/issues/{issue}") {
            continue;
        }

        for method in route
            .methods
            .iter()
            .filter(|method| !matches!(method.as_str(), "HEAD" | "OPTIONS"))
        {
            let method = Method::from_bytes(method.as_bytes()).expect("a route method");
            let mut statuses = Vec::new();

            for prefix in ["", "MOTH-", "moth-"] {
                // A delete takes the issue away, so each request has its own issue.
                let issue = create_issue(project.id, NewIssue::default()).await?;
                let uri = route.uri.replace("{issue}", &format!("{prefix}{issue}"));
                let request = app.request(method.clone(), &uri).token(&token);
                let request = if method == Method::GET {
                    request
                } else {
                    request.json(json!({}))
                };
                let status = request.await.status();

                assert_ne!(status, StatusCode::NOT_FOUND, "{method} {uri} must find the issue");
                statuses.push(status);
            }

            assert!(
                statuses.iter().all(|status| *status == statuses[0]),
                "{method} {}: each form must give the same status: {statuses:?}",
                route.uri
            );
            checked.push(format!("{method} {}", route.uri));
        }
    }

    assert!(checked.len() >= 5, "the test found only {checked:?}");

    Ok(())
}

#[laravel::test]
async fn the_slug_and_the_short_id_give_the_same_record_as_the_id(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let issue = create_issue(project.id, NewIssue::titled("Payment failed")).await?;

    for form in project_forms(&organization, &project) {
        app.get(format!("/api/v1/projects/{form}"))
            .token(&token)
            .await
            .assert_ok()
            .assert_json_path("data.id", project.id);
    }

    app.get(format!("/api/v1/issues/MOTH-{issue}"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.issue.id", issue);

    Ok(())
}

#[laravel::test]
async fn a_slug_of_two_organizations_of_the_user_answers_409_with_the_choices(app: Application) -> laravel::Result<()> {
    let (user, first, _) = workspace(Role::Owner).await?;
    let second = create!(Organization {
        name: "Beta",
        slug: "beta",
    })
    .await?;
    create!(OrganizationUser {
        organization_id: second.id,
        user_id: user.id,
        role: Role::Member,
    })
    .await?;
    let web_one = create!(Project::factory() {
        organization_id: first.id,
        name: "Web",
        slug: "web",
    })
    .await?;
    let web_two = create!(Project::factory() {
        organization_id: second.id,
        name: "Web",
        slug: "web",
    })
    .await?;
    let token = full_token(&user).await;
    let mut choices = [format!("{}/web", first.slug), "beta/web".to_owned()];
    choices.sort();
    let message = format!(
        "The project slug `web` is in more than one of your organizations. Use one of: {}.",
        choices.join(", ")
    );

    for uri in ["/api/v1/projects/web", "/api/v1/projects/web/issues"] {
        app.get(uri)
            .token(&token)
            .await
            .assert_status(409)
            .assert_exact_json(json!({ "message": message }));
    }

    app.get(format!("/api/v1/projects/{}%2Fweb", first.slug))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", web_one.id);
    app.get("/api/v1/projects/beta%2Fweb")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", web_two.id);

    Ok(())
}

#[laravel::test]
async fn a_slug_of_another_organization_does_not_count(app: Application) -> laravel::Result<()> {
    let (user, organization, _) = workspace(Role::Owner).await?;
    let mine = create!(Project::factory() {
        organization_id: organization.id,
        name: "Web",
        slug: "web",
    })
    .await?;
    let (_, other_organization, _) = workspace(Role::Owner).await?;
    create!(Project::factory() {
        organization_id: other_organization.id,
        name: "Web",
        slug: "web",
    })
    .await?;
    let token = full_token(&user).await;

    app.get("/api/v1/projects/web")
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", mine.id);

    Ok(())
}

#[laravel::test]
async fn a_project_of_another_organization_answers_404_in_each_form(app: Application) -> laravel::Result<()> {
    let (outsider, _, _) = workspace(Role::Owner).await?;
    let token = full_token(&outsider).await;
    let (_, organization, _) = workspace(Role::Owner).await?;
    // The outsider has a project with the slug `backend`, so the slug of this project is unique.
    let project = create!(Project::factory() {
        organization_id: organization.id,
        name: "Hidden",
        slug: "hidden",
    })
    .await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let missing = app.get("/api/v1/projects/999999").token(&token).await;
    missing.assert_status(404);
    let missing_body = missing.json();

    for form in project_forms(&organization, &project) {
        for uri in [
            format!("/api/v1/projects/{form}"),
            format!("/api/v1/projects/{form}/issues"),
        ] {
            let response = app.get(&uri).token(&token).await;
            response.assert_status(404);
            assert_eq!(response.json(), missing_body, "{uri} must look like a missing project");
        }
    }

    for form in [issue.to_string(), format!("MOTH-{issue}")] {
        app.get(format!("/api/v1/issues/{form}"))
            .token(&token)
            .await
            .assert_status(404);
    }

    Ok(())
}

#[laravel::test]
async fn a_deleted_project_answers_404_by_slug(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let forms = project_forms(&organization, &project);
    let mut project = project;
    update!(project {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;

    for form in forms {
        app.get(format!("/api/v1/projects/{form}"))
            .token(&token)
            .await
            .assert_status(404);
    }

    Ok(())
}

#[laravel::test]
async fn a_short_id_with_a_wrong_prefix_answers_404(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    for form in [
        format!("SHOP-{issue}"),
        format!("MOTHS-{issue}"),
        format!("MOTH{issue}"),
        "MOTH-".to_owned(),
        format!("MOTH-{issue}x"),
        format!("MOTH--{issue}"),
    ] {
        app.get(format!("/api/v1/issues/{form}"))
            .token(&token)
            .await
            .assert_status(404);
    }

    Ok(())
}

fn shop_prefix_app() -> Application {
    app::testing::configure()
        .with_env("MOTHTRAP_ISSUE_PREFIX", "SHOP")
        .create()
}

#[laravel::test(app = shop_prefix_app)]
async fn the_short_id_uses_the_configured_prefix(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let issue = create_issue(project.id, NewIssue::default()).await?;

    for form in [format!("SHOP-{issue}"), format!("shop-{issue}")] {
        app.get(format!("/api/v1/issues/{form}"))
            .token(&token)
            .await
            .assert_ok()
            .assert_json_path("data.issue.id", issue);
    }

    app.get(format!("/api/v1/issues/MOTH-{issue}"))
        .token(&token)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn a_slug_of_digits_is_an_id(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    let token = full_token(&user).await;
    let digits = create!(Project::factory() {
        organization_id: organization.id,
        name: "2024",
        slug: "2024",
    })
    .await?;
    assert_ne!(digits.id.get(), 2024);

    app.get("/api/v1/projects/2024").token(&token).await.assert_status(404);
    app.get(format!("/api/v1/projects/{}%2F2024", organization.slug))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", digits.id);
    app.get(format!("/api/v1/projects/{}", project.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", project.id);

    Ok(())
}
