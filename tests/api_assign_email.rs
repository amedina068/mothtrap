//! `assignee_email` in `PATCH /api/v1/issues/{issue}`. A member email of the organization of the
//! issue assigns that user, in any case. A non-member email and an unknown email get the same 422,
//! so the answer does not show which emails exist.

mod support;

use app::models::{Issue, IssueId, Organization, OrganizationUser, Role, User, UserId};
use app::services::api_tokens;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::*;

const NOT_A_MEMBER: &str = "The assignee must be a member of the organization of the project.";

async fn token(user: &User, abilities: &[&str]) -> String {
    let abilities: Vec<String> = abilities.iter().map(|ability| (*ability).to_owned()).collect();

    api_tokens::create_token(user, "agent", &abilities, None)
        .await
        .expect("the database answers")
        .expect("the token request is valid")
        .plain_text
}

async fn member_with_email(organization: &Organization, email: &str) -> laravel::Result<User> {
    let user = create!(User::factory() { email: email }).await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role: Role::Member,
    })
    .await?;

    Ok(user)
}

async fn assignee_of(issue: IssueId) -> laravel::Result<Option<i64>> {
    let issue = Issue::find(issue).await?.expect("the issue exists");

    Ok(issue.assigned_user_id.map(UserId::get))
}

#[laravel::test]
async fn a_member_email_assigns_the_member(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;

    app.patch(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .json(json!({ "assignee_email": "dev@example.com" }))
        .await
        .assert_ok()
        .assert_json_path("data.assignee", json!({ "id": colleague.id, "name": colleague.name }));

    assert_eq!(assignee_of(issue).await?, Some(colleague.id.get()));

    Ok(())
}

#[laravel::test]
async fn the_email_matches_in_any_case(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;

    app.patch(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .json(json!({ "status": "resolved", "assignee_email": "  Dev@Example.COM " }))
        .await
        .assert_ok()
        .assert_json_path("data.status", "resolved")
        .assert_json_path("data.assignee.id", colleague.id);

    Ok(())
}

#[laravel::test]
async fn a_non_member_email_and_an_unknown_email_get_the_same_422(app: Application) -> laravel::Result<()> {
    let (user, _, project) = workspace(Role::Member).await?;
    let stranger = create!(Organization {
        name: "Far",
        slug: "far"
    })
    .await?;
    member_with_email(&stranger, "outsider@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;
    let mut bodies = Vec::new();

    for email in ["outsider@example.com", "nobody@example.com"] {
        let body = app
            .patch(format!("/api/v1/issues/{issue}"))
            .token(&token)
            .json(json!({ "assignee_email": email }))
            .await
            .assert_status(422)
            .assert_invalid_messages(&[("assignee_email", NOT_A_MEMBER)])
            .json();
        bodies.push(body);
    }

    assert_eq!(bodies[0], bodies[1]);
    assert_eq!(assignee_of(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn an_email_with_an_id_gets_422(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;

    for body in [
        json!({ "assignee_email": "dev@example.com", "assignee_id": colleague.id }),
        json!({ "assignee_email": "dev@example.com", "assignee_id": null }),
        json!({ "assignee_email": null, "assignee_id": colleague.id }),
    ] {
        app.patch(format!("/api/v1/issues/{issue}"))
            .token(&token)
            .json(body)
            .await
            .assert_status(422)
            .assert_invalid_messages(&[
                (
                    "assignee_email",
                    "The assignee_email field prohibits assignee_id from being present.",
                ),
                (
                    "assignee_id",
                    "The assignee_id field prohibits assignee_email from being present.",
                ),
            ]);
    }

    assert_eq!(assignee_of(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_null_or_empty_email_removes_the_assignee(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;
    let url = format!("/api/v1/issues/{issue}");

    for empty in [Value::Null, json!(""), json!("   ")] {
        app.patch(&url)
            .token(&token)
            .json(json!({ "assignee_email": "dev@example.com" }))
            .await
            .assert_ok()
            .assert_json_path("data.assignee.id", colleague.id);
        app.patch(&url)
            .token(&token)
            .json(json!({ "assignee_email": empty }))
            .await
            .assert_ok()
            .assert_json_path("data.assignee", Value::Null);

        assert_eq!(assignee_of(issue).await?, None);
    }

    Ok(())
}

#[laravel::test]
async fn a_token_without_issues_write_gets_403(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Owner).await?;
    member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:read"]).await;

    app.patch(format!("/api/v1/issues/{issue}"))
        .token(&token)
        .json(json!({ "assignee_email": "dev@example.com" }))
        .await
        .assert_status(403);

    assert_eq!(assignee_of(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn an_issue_of_another_organization_gets_404(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Owner).await?;
    let (_, far, far_project) = workspace(Role::Owner).await?;
    member_with_email(&far, "far@example.com").await?;
    let issue = create_issue(far_project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;

    for path in [issue.to_string(), format!("MOTH-{issue}")] {
        app.patch(format!("/api/v1/issues/{path}"))
            .token(&token)
            .json(json!({ "assignee_email": "far@example.com" }))
            .await
            .assert_status(404);
    }

    assert_eq!(assignee_of(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_short_id_path_works_with_an_email(app: Application) -> laravel::Result<()> {
    let (user, organization, project) = workspace(Role::Member).await?;
    let colleague = member_with_email(&organization, "dev@example.com").await?;
    let issue = create_issue(project.id, NewIssue::default()).await?;
    let token = token(&user, &["issues:write"]).await;

    app.patch(format!("/api/v1/issues/MOTH-{issue}"))
        .token(&token)
        .json(json!({ "assignee_email": "dev@example.com" }))
        .await
        .assert_ok()
        .assert_json_path("data.id", issue)
        .assert_json_path("data.assignee.id", colleague.id);

    Ok(())
}
