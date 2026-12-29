//! The teams of an organization, and the access to a restricted project by team. The sweep of each
//! project route is in `project_routes.rs`.

mod support;

use app::actions::create_project::create_project;
use app::actions::invitations::{self, Joiner};
use app::actions::members;
use app::actions::teams::{self, NAME_TAKEN, NO_TEAM, NOT_MEMBERS};
use app::models::{
    AlertRule, Issue, IssueId, NotificationChannel, Organization, OrganizationInvitation, Project, ProjectTeam, Role,
    Team, TeamUser, User,
};
use app::services::api_tokens::{self, ISSUES_READ, ISSUES_WRITE, PROJECTS_READ};
use laravel::db::{self, values};
use laravel::model::create;
use laravel::testing::prelude::*;
use support::{NewIssue, create_issue, member_of, workspace};

/// An organization with an owner, a project "Backend" for each member, and a project "Payments" that
/// only the team "Payments" of `insider` can open. `outsider` is a member with no team.
struct Fixture {
    owner: User,
    insider: User,
    outsider: User,
    organization: Organization,
    open: Project,
    restricted: Project,
    team: Team,
}

async fn restricted_workspace() -> laravel::Result<Fixture> {
    let (owner, organization, open) = workspace(Role::Owner).await?;
    let insider = member_of(&organization, Role::Member).await?;
    let outsider = member_of(&organization, Role::Member).await?;
    let restricted = create_project(&organization, "Payments", None).await?;
    let team = teams::create(&organization, "Payments", &[insider.id]).await?;
    teams::set_project_access(&restricted, true, &[team.id]).await?;

    Ok(Fixture {
        owner,
        insider,
        outsider,
        organization,
        open,
        restricted,
        team,
    })
}

async fn token(user: &User) -> laravel::Result<String> {
    let abilities = [ISSUES_READ, ISSUES_WRITE, PROJECTS_READ].map(str::to_owned);

    Ok(api_tokens::create_token(user, "teams", &abilities, None)
        .await?
        .expect("a valid token request")
        .plain_text)
}

async fn assigned_issue(project: &Project, user: &User) -> laravel::Result<IssueId> {
    let id = create_issue(project.id, NewIssue::default()).await?;
    Issue::query()
        .filter(Issue::id.eq(id))
        .update()
        .assigned_user_id(Some(user.id))
        .await?;

    Ok(id)
}

async fn assignee(issue: IssueId) -> laravel::Result<Option<app::models::UserId>> {
    Ok(Issue::find(issue).await?.expect("the issue exists").assigned_user_id)
}

fn names(rows: &[serde_json::Value]) -> Vec<&str> {
    rows.iter().filter_map(|row| row["name"].as_str()).collect()
}

#[laravel::test]
async fn a_project_is_open_to_each_member_by_default(app: Application) -> laravel::Result<()> {
    let (_, organization, project) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;

    assert!(!project.fresh().await?.expect("the project exists").is_restricted);
    app.get(format!("/projects/{}/issues", project.id))
        .acting_as(&member)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_restricted_project_opens_for_its_team_and_for_the_managers(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let admin = member_of(&fixture.organization, Role::Admin).await?;
    let path = format!("/projects/{}/issues", fixture.restricted.id);

    for user in [&fixture.owner, &admin, &fixture.insider] {
        app.get(&path).acting_as(user).await.assert_ok();
    }

    app.get(&path).acting_as(&fixture.outsider).await.assert_not_found();
    app.get(format!("/projects/{}/issues", fixture.open.id))
        .acting_as(&fixture.outsider)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn two_teams_open_one_project_and_one_person_is_in_two_teams(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let second = create_project(&fixture.organization, "Search", None).await?;
    let search = teams::create(
        &fixture.organization,
        "Search",
        &[fixture.insider.id, fixture.outsider.id],
    )
    .await?;
    teams::set_project_access(&second, true, &[search.id]).await?;

    // The two people are in the team "Search", and only one of them opens "Payments".
    for (user, project, status) in [
        (&fixture.insider, &second, StatusCode::OK),
        (&fixture.outsider, &second, StatusCode::OK),
        (&fixture.insider, &fixture.restricted, StatusCode::OK),
        (&fixture.outsider, &fixture.restricted, StatusCode::NOT_FOUND),
    ] {
        let response = app
            .get(format!("/projects/{}/issues", project.id))
            .acting_as(user)
            .await;
        assert_eq!(response.status(), status, "{} {}", user.id, project.name);
    }

    teams::set_project_access(&fixture.restricted, true, &[fixture.team.id, search.id]).await?;
    app.get(format!("/projects/{}/issues", fixture.restricted.id))
        .acting_as(&fixture.outsider)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_lists_of_projects_have_no_closed_project(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;

    for (user, expected) in [
        (&fixture.outsider, vec!["Backend"]),
        (&fixture.insider, vec!["Backend", "Payments"]),
        (&fixture.owner, vec!["Backend", "Payments"]),
    ] {
        app.get("/projects")
            .acting_as(user)
            .await
            .assert_ok()
            .assert_inertia()
            .satisfies("projects", |rows: Vec<serde_json::Value>| names(&rows) == expected)
            .satisfies("workspace.projects", |rows: Vec<serde_json::Value>| {
                names(&rows) == expected
            });

        let list = app
            .get("/api/v1/projects")
            .token(&token(user).await?)
            .await
            .assert_ok()
            .json();
        assert_eq!(names(list["data"].as_array().expect("a list")), expected);
    }

    // No page that each member can open names the closed project.
    for page in ["/projects", "/members", "/channels", "/integrations"] {
        let response = app.get(page).acting_as(&fixture.outsider).await;
        response.assert_ok();
        assert!(!response.text().contains("Payments"), "{page} names the closed project");
    }

    Ok(())
}

/// The channels page of a member counts only the rules that the member can read. A total of all the
/// rules shows that a closed project exists.
#[laravel::test]
async fn the_channels_page_does_not_count_the_rules_of_a_closed_project(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let channel = create!(NotificationChannel {
        organization_id: fixture.organization.id,
        channel_type: "slack",
        name: "Errors",
        config: json!({ "url": "https://hooks.slack.com/services/T/B/x" }),
    })
    .await?;
    let rules = |project: &Project| AlertRule::query().filter(AlertRule::project_id.eq(project.id));
    let open = rules(&fixture.open).count().await?;
    let closed = rules(&fixture.restricted).pluck(AlertRule::id).await?;
    assert!(open > 0 && !closed.is_empty(), "a new project has alert rules");

    // Only the rules of the closed project send to the channel.
    for rule_id in &closed {
        db::table("alert_rule_channel")
            .insert(values! { alert_rule_id: *rule_id, notification_channel_id: channel.id })
            .await?;
    }

    for (user, here, others) in [
        (&fixture.outsider, 0, open),
        (&fixture.insider, closed.len() as u64, open),
        (&fixture.owner, closed.len() as u64, open),
    ] {
        app.get("/channels")
            .acting_as(user)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("channels.0.rules_count", here)
            .equals("channels.0.other_rules_count", others);
    }

    Ok(())
}

#[laravel::test]
async fn only_a_member_who_can_open_the_project_is_an_assignee(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let issue = create_issue(fixture.restricted.id, NewIssue::default()).await?;
    let bearer = token(&fixture.owner).await?;

    app.get(format!("/projects/{}/issues/{issue}", fixture.restricted.id))
        .acting_as(&fixture.insider)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("members", |rows: Vec<serde_json::Value>| {
            rows.len() == 2 && rows.iter().all(|row| row["id"] != json!(fixture.outsider.id))
        });

    let members = app
        .get(format!("/api/v1/projects/{}/members", fixture.restricted.id))
        .token(&bearer)
        .await
        .assert_ok()
        .json();
    assert_eq!(members["data"].as_array().map(Vec::len), Some(2), "{members}");

    for body in [
        json!({ "assignee_id": fixture.outsider.id }),
        json!({ "assignee_email": fixture.outsider.email }),
    ] {
        app.patch(format!("/api/v1/issues/{issue}"))
            .token(&bearer)
            .json(body)
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(assignee(issue).await?, None);

    app.patch(format!("/api/v1/issues/{issue}"))
        .token(&bearer)
        .json(json!({ "assignee_email": fixture.insider.email }))
        .await
        .assert_ok();
    assert_eq!(assignee(issue).await?, Some(fixture.insider.id));

    Ok(())
}

/// Each way to lose the access removes the assigned issues of the closed project only.
#[laravel::test]
async fn a_person_who_loses_the_access_keeps_no_assigned_issue(_app: Application) -> laravel::Result<()> {
    // The team loses the person.
    let fixture = restricted_workspace().await?;
    let closed = assigned_issue(&fixture.restricted, &fixture.insider).await?;
    let open = assigned_issue(&fixture.open, &fixture.insider).await?;
    teams::change(&fixture.team, "Payments", &[fixture.outsider.id]).await?;
    assert_eq!(assignee(closed).await?, None);
    assert_eq!(assignee(open).await?, Some(fixture.insider.id));

    // The project loses the team.
    let fixture = restricted_workspace().await?;
    let closed = assigned_issue(&fixture.restricted, &fixture.insider).await?;
    teams::set_project_access(&fixture.restricted, true, &[]).await?;
    assert_eq!(assignee(closed).await?, None);

    // The project becomes restricted.
    let fixture = restricted_workspace().await?;
    let closed = assigned_issue(&fixture.open, &fixture.outsider).await?;
    let kept = assigned_issue(&fixture.open, &fixture.insider).await?;
    teams::set_project_access(&fixture.open, true, &[fixture.team.id]).await?;
    assert_eq!(assignee(closed).await?, None);
    assert_eq!(assignee(kept).await?, Some(fixture.insider.id));

    // An admin becomes a member.
    let fixture = restricted_workspace().await?;
    let admin = member_of(&fixture.organization, Role::Admin).await?;
    let closed = assigned_issue(&fixture.restricted, &admin).await?;
    members::change_role(fixture.organization.id, admin.id, Role::Member).await?;
    assert_eq!(assignee(closed).await?, None);

    // An admin accepts an older invitation for a member.
    let fixture = restricted_workspace().await?;
    let admin = member_of(&fixture.organization, Role::Admin).await?;
    let closed = assigned_issue(&fixture.restricted, &admin).await?;
    let invitation = create!(OrganizationInvitation {
        organization_id: fixture.organization.id,
        email: &admin.email,
        role: Role::Member,
        token_hash: OrganizationInvitation::hash_token(&OrganizationInvitation::new_token()),
        expires_at: laravel::now().plus(7.days()),
    })
    .await?;
    invitations::accept(invitation.id, Joiner::Existing(Box::new(admin))).await?;
    assert_eq!(assignee(closed).await?, None);

    Ok(())
}

/// If the project opened again, the delete of a team would show its errors to each member.
#[laravel::test]
async fn a_project_stays_restricted_after_the_delete_of_its_last_team(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let issue = assigned_issue(&fixture.restricted, &fixture.insider).await?;

    app.delete(format!("/teams/{}", fixture.team.id))
        .acting_as(&fixture.owner)
        .await
        .assert_redirect();

    let path = format!("/projects/{}/issues", fixture.restricted.id);
    app.get(&path).acting_as(&fixture.insider).await.assert_not_found();
    app.get(&path).acting_as(&fixture.outsider).await.assert_not_found();
    app.get(&path).acting_as(&fixture.owner).await.assert_ok();
    assert_eq!(assignee(issue).await?, None);

    Ok(())
}

#[laravel::test]
async fn a_person_who_comes_back_to_the_organization_has_no_team(_app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;

    members::remove(fixture.organization.id, fixture.insider.id).await?;

    let left = TeamUser::query()
        .filter(TeamUser::user_id.eq(fixture.insider.id))
        .count()
        .await?;
    assert_eq!(left, 0);

    Ok(())
}

#[laravel::test]
async fn an_admin_creates_changes_and_deletes_a_team(app: Application) -> laravel::Result<()> {
    let (admin, organization, _) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.post("/teams")
        .acting_as(&admin)
        .json(json!({ "name": "  Mobile  ", "member_ids": [member.id, member.id] }))
        .await
        .assert_redirect();
    let team = Team::query().first().await?.expect("the team exists");
    assert_eq!((team.name.as_str(), team.organization_id), ("Mobile", organization.id));

    app.get("/members")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("teams.0.name", "Mobile")
        .equals("teams.0.member_ids", json!([member.id]))
        .equals("teams.0.projects", json!([]));

    app.patch(format!("/teams/{}", team.id))
        .acting_as(&admin)
        .json(json!({ "name": "Apps", "member_ids": [admin.id] }))
        .await
        .assert_redirect();
    app.get("/members")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("teams.0.name", "Apps")
        .equals("teams.0.member_ids", json!([admin.id]));

    app.delete(format!("/teams/{}", team.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert_eq!(Team::query().count().await?, 0);
    assert_eq!(TeamUser::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_team_needs_a_free_name_and_members_of_the_organization(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let (stranger, other_organization, _) = workspace(Role::Owner).await?;

    for (body, field, message) in [
        (json!({ "name": "PAYMENTS", "member_ids": [] }), "name", NAME_TAKEN),
        (
            json!({ "name": "Search", "member_ids": [stranger.id] }),
            "member_ids",
            NOT_MEMBERS,
        ),
    ] {
        app.post("/teams")
            .acting_as(&fixture.owner)
            .json(body)
            .await
            .assert_invalid_messages(&[(field, message)]);
    }
    assert_eq!(Team::query().count().await?, 1);

    // A team keeps its own name, and two organizations can use one name.
    teams::change(&fixture.team, "payments", &[fixture.insider.id]).await?;
    teams::create(&other_organization, "Payments", &[stranger.id]).await?;

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_change_a_team_or_the_access(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let team = json!({ "name": "Mine", "member_ids": [fixture.insider.id] });

    for request in [
        app.post("/teams").json(team.clone()),
        app.patch(format!("/teams/{}", fixture.team.id)).json(team.clone()),
        app.delete(format!("/teams/{}", fixture.team.id)),
        app.patch(format!("/projects/{}/access", fixture.restricted.id))
            .json(json!({ "is_restricted": false, "team_ids": [] })),
    ] {
        request.acting_as(&fixture.insider).await.assert_forbidden();
    }

    app.get("/members")
        .acting_as(&fixture.insider)
        .await
        .assert_inertia()
        .has_count("teams", 0);

    Ok(())
}

#[laravel::test]
async fn a_team_of_another_organization_does_not_exist(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let (stranger, _, project) = workspace(Role::Owner).await?;

    app.patch(format!("/teams/{}", fixture.team.id))
        .acting_as(&stranger)
        .json(json!({ "name": "Mine", "member_ids": [stranger.id] }))
        .await
        .assert_not_found();
    app.delete(format!("/teams/{}", fixture.team.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.patch(format!("/projects/{}/access", project.id))
        .acting_as(&stranger)
        .json(json!({ "is_restricted": true, "team_ids": [fixture.team.id] }))
        .await
        .assert_invalid_messages(&[("team_ids", NO_TEAM)]);
    assert!(!project.fresh().await?.expect("the project exists").is_restricted);

    Ok(())
}

#[laravel::test]
async fn the_settings_select_who_can_open_the_project(app: Application) -> laravel::Result<()> {
    let fixture = restricted_workspace().await?;
    let settings = format!("/projects/{}/settings", fixture.open.id);
    let access = format!("/projects/{}/access", fixture.open.id);

    app.get(&settings)
        .acting_as(&fixture.owner)
        .await
        .assert_inertia()
        .equals("access.is_restricted", false)
        .equals("access.teams.0.name", "Payments")
        .equals("access.teams.0.members", 1)
        .equals("access.teams.0.selected", false);

    app.patch(&access)
        .acting_as(&fixture.owner)
        .json(json!({ "is_restricted": true, "team_ids": [fixture.team.id] }))
        .await
        .assert_redirect();
    app.get(&settings)
        .acting_as(&fixture.insider)
        .await
        .assert_inertia()
        .equals("access.is_restricted", true)
        .equals("access.teams.0.selected", true);

    app.patch(&access)
        .acting_as(&fixture.owner)
        .json(json!({ "is_restricted": false, "team_ids": [fixture.team.id] }))
        .await
        .assert_redirect();
    let left = ProjectTeam::query()
        .filter(ProjectTeam::project_id.eq(fixture.open.id))
        .count()
        .await?;
    assert_eq!(left, 0);
    app.get(&settings)
        .acting_as(&fixture.outsider)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("access.teams", 0);

    Ok(())
}
