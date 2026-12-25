//! Alerts with no configuration: a new channel joins the rules that have no channel, a new project
//! has two rules with the channels of the organization, and the pages say when nobody gets the
//! alerts.

use std::collections::BTreeMap;

use crate::alerts_support::{channel, event, fake_http, flash, issue, other_organization, rule, signal, workspace};
use app::actions::create_project::create_project;
use app::alerts::webhook_http::FakeAnswer;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{
    AlertRule, AlertRuleChannel, IssueStatus, Level, NotificationChannel, Organization, OrganizationUser, Project,
    ProjectId, Role, SignalKind, User,
};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const SLACK_URL: &str = "https://hooks.slack.com/services/T0/B0/slack-token-123";

fn smtp_app() -> Application {
    app::testing::configure().with_env("MAIL_MAILER", "smtp").create()
}

/// The rules of the project by name, each with its channels.
async fn rules(project_id: ProjectId) -> laravel::Result<Vec<(String, SignalKind, Vec<i64>)>> {
    let mut rules = Vec::new();

    for rule in AlertRule::query()
        .filter(AlertRule::project_id.eq(project_id))
        .order_by(AlertRule::name.asc())
        .get()
        .await?
    {
        let channels = AlertRuleChannel::query()
            .filter(AlertRuleChannel::alert_rule_id.eq(rule.id))
            .order_by(AlertRuleChannel::notification_channel_id.asc())
            .pluck(AlertRuleChannel::notification_channel_id)
            .await?;
        rules.push((rule.name, rule.trigger, channels));
    }

    Ok(rules)
}

fn defaults(channels: &[i64]) -> Vec<(String, SignalKind, Vec<i64>)> {
    vec![
        ("New issues".to_owned(), SignalKind::NewIssue, channels.to_vec()),
        ("Regressions".to_owned(), SignalKind::Regression, channels.to_vec()),
    ]
}

async fn add_slack(app: &Application, user: &User, name: &str, project: Option<ProjectId>) -> (i64, Value) {
    let response = app
        .post("/channels")
        .acting_as(user)
        .json(json!({ "type": "slack", "name": name, "url": SLACK_URL, "project_id": project }))
        .await;
    response.assert_redirect().assert_valid(&["type", "name", "url"]);
    let id = NotificationChannel::query()
        .filter(NotificationChannel::name.eq(name))
        .first()
        .await
        .expect("a query")
        .expect("the channel exists")
        .id;

    (id, flash(&response)["toast"].clone())
}

#[laravel::test]
async fn the_first_channel_gets_the_alerts_of_all_projects(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, first, organization) = workspace(Role::Owner).await?;
    let second = create_project(&organization, "Shop", None).await?;
    let other = other_organization().await?;
    let foreign = create_project(&other, "Foreign", None).await?;
    assert_eq!(rules(first.id).await?, defaults(&[]));

    let (id, toast) = add_slack(&app, &user, "Slack", None).await;

    assert_eq!(
        toast,
        json!({ "type": "success", "message": "Channel added. It gets the alerts of all projects." })
    );
    assert_eq!(rules(first.id).await?, defaults(&[id]));
    assert_eq!(rules(second.id).await?, defaults(&[id]));
    assert_eq!(rules(foreign.id).await?, defaults(&[]));

    Ok(())
}

#[laravel::test]
async fn a_new_channel_does_not_change_a_rule_that_has_a_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Admin).await?;
    let (first, _) = add_slack(&app, &user, "First", None).await;
    let pager = rule(&project, "Pager", SignalKind::Threshold, &[]).await?;

    // One rule has no channel.
    let (second, toast) = add_slack(&app, &user, "Second", None).await;
    assert_eq!(
        toast["message"],
        "Channel added. It gets the alerts of these rules: Pager (Checkout)."
    );
    let mut expected = defaults(&[first]);
    expected.insert(1, ("Pager".to_owned(), SignalKind::Threshold, vec![second]));
    assert_eq!(rules(project.id).await?, expected);

    // Each rule has a channel.
    let (third, toast) = add_slack(&app, &user, "Third", None).await;
    assert_eq!(
        toast["message"],
        "Channel added. It gets no alerts yet, because each alert rule has a channel."
    );
    assert_eq!(rules(project.id).await?, expected);

    // The page of the channels offers the other rules, and one action adds them.
    app.get("/channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("channels.1.name", "Second")
        .equals("channels.1.rules_count", 1)
        .equals("channels.1.other_rules_count", 2)
        .equals("channels.2.rules_count", 0)
        .equals("channels.2.other_rules_count", 3);
    let response = app.post(format!("/channels/{third}/rules")).acting_as(&user).await;
    response.assert_redirect();
    assert_eq!(
        flash(&response)["toast"]["message"],
        "Channel Third saved. It gets the alerts of all projects."
    );
    let pager_channels: Vec<i64> = AlertRuleChannel::query()
        .filter(AlertRuleChannel::alert_rule_id.eq(pager.id))
        .order_by(AlertRuleChannel::notification_channel_id.asc())
        .pluck(AlertRuleChannel::notification_channel_id)
        .await?;
    assert_eq!(pager_channels, [second, third]);
    assert_eq!(rules(project.id).await?[0].2, [first, third]);

    // A second click changes nothing, and the message stays true.
    let response = app.post(format!("/channels/{third}/rules")).acting_as(&user).await;
    assert_eq!(
        flash(&response)["toast"]["message"],
        "Channel Third saved. It gets the alerts of all projects."
    );
    assert_eq!(rules(project.id).await?[0].2, [first, third]);

    // The permissions are the permissions of the other channel actions.
    let member = User::factory().create().await?;
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: member.id,
        role: Role::Member
    })
    .await?;
    app.post(format!("/channels/{first}/rules"))
        .acting_as(&member)
        .await
        .assert_forbidden();
    let foreign = channel(
        &other_organization().await?,
        "slack",
        "Theirs",
        json!({ "url": SLACK_URL }),
    )
    .await?;
    app.post(format!("/channels/{}/rules", foreign.id))
        .acting_as(&user)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_message_names_at_most_three_rules(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, _) = workspace(Role::Owner).await?;
    add_slack(&app, &user, "First", None).await;
    for name in ["A", "B", "C", "D", "E"] {
        rule(&project, name, SignalKind::NewIssue, &[]).await?;
    }

    let (_, toast) = add_slack(&app, &user, "Second", None).await;

    assert_eq!(
        toast["message"],
        "Channel added. It gets the alerts of these rules: A (Checkout), B (Checkout), C (Checkout) and 2 more."
    );

    Ok(())
}

/// The channel joins the rules, so it works when the operator turns the mail on. The message does
/// not say that it gets alerts now.
#[laravel::test]
async fn an_email_channel_on_a_server_with_no_mail_says_so(app: Application) -> laravel::Result<()> {
    let (user, project, _) = workspace(Role::Owner).await?;

    let response = app
        .post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "email", "name": "On call", "address": "oncall@example.com" }))
        .await;

    assert_eq!(
        flash(&response)["toast"],
        json!({
            "type": "warning",
            "message": "Channel added, but it gets no alerts: this server does not send email. Set MAIL_MAILER to a mailer that sends email.",
        })
    );
    assert_eq!(rules(project.id).await?[0].2.len(), 1);
    app.get(format!("/projects/{}/issues", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("silent_alerts.every", true)
        .equals("silent_alerts.has_channel", false);

    // "Add to all alert rules" does not say that it works.
    let email = NotificationChannel::query().first().await?.expect("the email channel");
    let response = app.post(format!("/channels/{}/rules", email.id)).acting_as(&user).await;
    assert_eq!(
        flash(&response)["toast"],
        json!({
            "type": "warning",
            "message": "Channel On call saved, but it gets no alerts: this server does not send email. Set MAIL_MAILER to a mailer that sends email.",
        })
    );

    // The setup guide does not list the email channel.
    app.get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("alerts.channels", json!([]))
        .equals("alerts.choices", json!([]));

    // A webhook of the channels page joins the rules that have only the email channel. The email
    // channel keeps its links, for the day that the server sends email.
    fake_http(&app);
    let queue = queue::fake();
    let (slack, toast) = add_slack(&app, &user, "Slack", None).await;
    assert_eq!(toast["message"], "Channel added. It gets the alerts of all projects.");
    assert_eq!(rules(project.id).await?, defaults(&[email.id, slack]));
    assert_eq!(silent(&app, &user, &project).await, Value::Null);
    let boom = issue(&project, "Boom", Level::Error, IssueStatus::Unresolved).await?;
    signal(&boom, SignalKind::NewIssue, None, None, None).await?;
    app.command("alerts:dispatch").await.assert_successful();
    assert!(
        queue
            .pushed::<SendAlertNotification>()
            .iter()
            .any(|job| job.channel_id == slack)
    );

    Ok(())
}

/// A paused channel is no channel: a new one takes its rules.
#[laravel::test]
async fn a_new_channel_joins_the_rules_that_have_only_a_paused_channel(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Owner).await?;
    let (old, _) = add_slack(&app, &user, "Old", None).await;
    let mut channel = NotificationChannel::find_or_fail(old).await?;
    update!(channel { is_active: false }).await?;

    let (new, toast) = add_slack(&app, &user, "New", None).await;
    assert_eq!(toast["message"], "Channel added. It gets the alerts of all projects.");
    assert_eq!(rules(project.id).await?, defaults(&[old, new]));
    let shop = create_project(&organization, "Shop", None).await?;
    assert_eq!(rules(shop.id).await?, defaults(&[new]));

    let response = app.post(format!("/channels/{old}/rules")).acting_as(&user).await;
    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "warning", "message": "Channel Old saved, but it gets no alerts while it is paused." })
    );

    Ok(())
}

#[laravel::test(app = smtp_app)]
async fn an_email_channel_gets_the_alerts_when_the_server_sends_mail(app: Application) -> laravel::Result<()> {
    let (user, project, _) = workspace(Role::Owner).await?;

    let response = app
        .post("/channels")
        .acting_as(&user)
        .json(json!({ "type": "email", "name": "On call", "address": "oncall@example.com" }))
        .await;

    assert_eq!(
        flash(&response)["toast"]["message"],
        "Channel added. It gets the alerts of all projects."
    );
    app.get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .has_count("alerts.channels", 1)
        .equals("alerts.channels.0.target", "oncall@example.com");

    Ok(())
}

/// The first organization of the user is the current one. The project decides the organization of
/// its channel, and the person needs the admin role there.
#[laravel::test]
async fn the_setup_guide_adds_the_channel_to_the_organization_of_its_project(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Member).await?;
    let agency = other_organization().await?;
    let client = create_project(&agency, "Client", None).await?;
    let mut role = create!(OrganizationUser {
        organization_id: agency.id,
        user_id: user.id,
        role: Role::Admin
    })
    .await?;

    let (id, toast) = add_slack(&app, &user, "Client Slack", Some(client.id)).await;

    assert_eq!(toast["message"], "Channel added. It gets the alerts of Client.");
    assert_eq!(NotificationChannel::find_or_fail(id).await?.organization_id, agency.id);
    assert_eq!(rules(client.id).await?, defaults(&[id]));
    assert_eq!(rules(project.id).await?, defaults(&[]));

    // The test button of the setup guide finds the channel too.
    let test = format!("/projects/{}/channels/{id}/test", client.id);
    let response = app.post(&test).acting_as(&user).await;
    assert_eq!(
        flash(&response)["toast"]["message"],
        "Test notification delivered to Client Slack."
    );
    app.post(format!("/projects/{}/channels/{id}/test", project.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    // A role below admin, a deleted project, a project of another organization and no project.
    let refused = async |project: i64| {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "slack", "name": "No", "url": SLACK_URL, "project_id": project }))
            .await
            .assert_not_found();
    };
    refused(project.id.get()).await;
    let mut deleted = create_project(&agency, "Deleted", None).await?;
    update!(deleted {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;
    refused(deleted.id.get()).await;
    refused(999_999).await;
    update!(role { role: Role::Member }).await?;
    refused(client.id.get()).await;
    app.post(&test).acting_as(&user).await.assert_forbidden();
    role.delete().await?;
    refused(client.id.get()).await;
    assert_eq!(NotificationChannel::query().count().await?, 1);
    let _: Organization = organization;

    Ok(())
}

/// One click on "Use" in a project that no channel works for.
#[laravel::test]
async fn a_project_can_use_a_channel_of_its_organization(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Member).await?;
    let agency = other_organization().await?;
    create!(OrganizationUser {
        organization_id: agency.id,
        user_id: user.id,
        role: Role::Admin
    })
    .await?;
    let config = json!({ "url": SLACK_URL });
    let slack = channel(&agency, "slack", "Shop Slack", config.clone()).await?;
    let pager = channel(&agency, "slack", "Pager", config.clone()).await?;
    let mut paused = channel(&agency, "slack", "Paused", config.clone()).await?;
    update!(paused { is_active: false }).await?;
    let foreign = channel(&organization, "slack", "Foreign", config).await?;
    let shop = create!(Project::factory() { organization_id: agency.id }).await?;
    let other = create!(Project::factory() { organization_id: agency.id }).await?;
    for name in ["New issues", "Regressions"] {
        rule(&shop, name, SignalKind::NewIssue, &[]).await?;
    }
    rule(&shop, "Spikes", SignalKind::Threshold, &[&pager]).await?;
    rule(&other, "Quiet", SignalKind::NewIssue, &[]).await?;

    // The page offers each channel that can deliver, with no secret.
    let page = app.get(format!("/projects/{}/alerts", shop.id)).acting_as(&user).await;
    assert!(!page.text().contains("slack-token-123"));
    page.assert_inertia()
        .equals(
            "alerts.silent",
            json!({
                "rules": ["New issues", "Regressions"],
                "every": false,
                "has_channel": true,
                "paused": [],
                "no_email": [],
            }),
        )
        .equals("alerts.choices.0.name", "Pager")
        .equals("alerts.choices.1.name", "Shop Slack")
        .has_count("alerts.choices", 2);

    let use_channel = async |project: &Project, id: i64| {
        app.post(format!("/projects/{}/channels/{id}", project.id))
            .acting_as(&user)
            .await
    };
    let response = use_channel(&shop, slack.id).await;
    response.assert_redirect();
    assert_eq!(
        flash(&response)["toast"]["message"],
        format!(
            "{} now sends the alerts of these rules to Shop Slack: New issues, Regressions.",
            shop.name
        )
    );
    // Only the rules of this project that reached nobody.
    let channels: Vec<Vec<i64>> = rules(shop.id).await?.into_iter().map(|rule| rule.2).collect();
    assert_eq!(channels, [vec![slack.id], vec![slack.id], vec![pager.id]]);
    assert_eq!(rules(other.id).await?[0].2, Vec::<i64>::new());

    // A second click changes nothing, and the message stays true.
    let response = use_channel(&shop, slack.id).await;
    assert_eq!(
        flash(&response)["toast"]["message"],
        format!("Shop Slack already gets the alerts of 2 alert rules of {}.", shop.name)
    );

    // A channel of another organization, and a project where the user is a member only.
    use_channel(&shop, foreign.id).await.assert_not_found();
    use_channel(&project, foreign.id).await.assert_forbidden();
    assert_eq!(rules(project.id).await?, defaults(&[]));

    Ok(())
}

#[laravel::test]
async fn a_new_project_uses_the_channels_of_the_default_rules(_app: Application) -> laravel::Result<()> {
    let (_, project, organization) = workspace(Role::Owner).await?;
    let config = json!({ "url": SLACK_URL });
    let team = channel(&organization, "slack", "Team", config.clone()).await?;
    let pager = channel(&organization, "slack", "Pager", config.clone()).await?;
    let spikes = channel(&organization, "slack", "Spikes", config).await?;

    // No rule of the other projects has a channel: each channel of the organization.
    let all = create_project(&organization, "All", None).await?;
    assert_eq!(rules(all.id).await?, defaults(&[team.id, pager.id, spikes.id]));
    AlertRule::query()
        .filter(AlertRule::project_id.eq(all.id))
        .delete()
        .await?;

    // A rule with a level or an environment and a threshold rule are for a special channel.
    rule(&project, "Mine", SignalKind::NewIssue, &[&team]).await?;
    let mut fatal = rule(&project, "Fatal", SignalKind::NewIssue, &[&pager]).await?;
    update!(fatal {
        min_level: Some(Level::Fatal)
    })
    .await?;
    rule(&project, "Spikes", SignalKind::Threshold, &[&spikes]).await?;

    let shop = create_project(&organization, "Shop", None).await?;
    assert_eq!(rules(shop.id).await?, defaults(&[team.id]));

    // The channels of another organization stay there.
    let foreign = create_project(&other_organization().await?, "Foreign", None).await?;
    assert_eq!(rules(foreign.id).await?, defaults(&[]));

    Ok(())
}

/// The channels of a new project in an organization with other projects, each with its channels.
struct Agency {
    organization: Organization,
}

impl Agency {
    async fn new() -> laravel::Result<Self> {
        Ok(Self {
            organization: other_organization().await?,
        })
    }

    async fn channel(&self, kind: &str, name: &str) -> laravel::Result<NotificationChannel> {
        let config = json!({ "url": SLACK_URL, "address": "oncall@example.com" });
        channel(&self.organization, kind, name, config).await
    }

    /// A project whose rule "New issues" has the channels.
    async fn project(&self, channels: &[&NotificationChannel]) -> laravel::Result<AlertRule> {
        let project = create!(Project::factory() { organization_id: self.organization.id }).await?;

        rule(&project, "New issues", SignalKind::NewIssue, channels).await
    }

    /// The channels that a new project gets.
    async fn new_project(&self) -> laravel::Result<Vec<i64>> {
        let project = create_project(&self.organization, &laravel::str::random(8), None).await?;
        let created = rules(project.id).await?;
        assert_eq!(created[0].2, created[1].2);
        AlertRule::query()
            .filter(AlertRule::project_id.eq(project.id))
            .delete()
            .await?;

        Ok(created[0].2.clone())
    }
}

/// An agency has one channel for each client. The errors of a new project do not go to the clients.
#[laravel::test]
async fn a_new_project_gets_only_the_channels_that_each_other_project_uses(_app: Application) -> laravel::Result<()> {
    let agency = Agency::new().await?;
    let team = agency.channel("slack", "Team").await?;
    let first = agency.channel("slack", "First client").await?;
    let second = agency.channel("slack", "Second client").await?;

    // No other project has a rule.
    assert_eq!(agency.new_project().await?, [team.id, first.id, second.id]);
    // One other project: its channels. A project with no channel does not count.
    agency.project(&[]).await?;
    let mut one = agency.project(&[&team, &first]).await?;
    assert_eq!(agency.new_project().await?, [team.id, first.id]);
    // Two projects with one common channel.
    let mut two = agency.project(&[&team, &second]).await?;
    assert_eq!(agency.new_project().await?, [team.id]);
    // Two projects with different channels.
    let three = agency.project(&[&second]).await?;
    assert_eq!(agency.new_project().await?, Vec::<i64>::new());
    three.delete().await?;
    // A paused rule does not count.
    update!(two { is_active: false }).await?;
    assert_eq!(agency.new_project().await?, [team.id, first.id]);
    update!(two { is_active: true }).await?;
    update!(one { is_active: false }).await?;
    assert_eq!(agency.new_project().await?, [team.id, second.id]);

    Ok(())
}

#[laravel::test]
async fn a_new_project_does_not_get_a_paused_channel(_app: Application) -> laravel::Result<()> {
    let agency = Agency::new().await?;
    let mut old = agency.channel("slack", "Old").await?;
    let new = agency.channel("slack", "New").await?;
    agency.project(&[&old]).await?;
    update!(old { is_active: false }).await?;
    // The only channel of the other project is paused, so no other project has a channel.
    assert_eq!(agency.new_project().await?, [new.id]);

    agency.project(&[&new]).await?;
    assert_eq!(agency.new_project().await?, [new.id]);

    Ok(())
}

/// The test server sends no email.
#[laravel::test]
async fn a_new_project_does_not_depend_on_an_email_channel_that_cannot_send(_app: Application) -> laravel::Result<()> {
    let agency = Agency::new().await?;
    let email = agency.channel("email", "On call").await?;
    let other_email = agency.channel("email", "Client").await?;
    let first = agency.project(&[&email]).await?;
    agency.project(&[&email, &other_email]).await?;
    // Only email: the common email channel, so it works when the operator turns the mail on.
    assert_eq!(agency.new_project().await?, [email.id]);

    // And each channel that can deliver.
    let slack = agency.channel("slack", "Slack").await?;
    assert_eq!(agency.new_project().await?, [email.id, slack.id]);

    // A project whose channel works decides alone.
    agency.project(&[&slack]).await?;
    assert_eq!(agency.new_project().await?, [slack.id]);
    first.delete().await?;

    Ok(())
}

#[laravel::test(app = smtp_app)]
async fn an_email_channel_counts_when_the_server_sends_mail(_app: Application) -> laravel::Result<()> {
    let agency = Agency::new().await?;
    let email = agency.channel("email", "On call").await?;
    let slack = agency.channel("slack", "Slack").await?;
    agency.project(&[&email]).await?;
    assert_eq!(agency.new_project().await?, [email.id]);
    agency.project(&[&slack]).await?;
    assert_eq!(agency.new_project().await?, Vec::<i64>::new());

    Ok(())
}

/// A client and an internal project: a channel of one project never gets the errors of the other.
#[laravel::test]
async fn a_channel_of_one_project_does_not_join_another_project(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Owner).await?;
    let shop = create_project(&organization, "Shop", None).await?;

    let (id, toast) = add_slack(&app, &user, "Shop Slack", Some(shop.id)).await;

    assert_eq!(
        toast,
        json!({ "type": "success", "message": "Channel added. It gets the alerts of Shop." })
    );
    assert_eq!(rules(shop.id).await?, defaults(&[id]));
    assert_eq!(rules(project.id).await?, defaults(&[]));
    assert_eq!(silent(&app, &user, &shop).await, Value::Null);
    assert_eq!(silent(&app, &user, &project).await["every"], json!(true));

    // The message is about this project, also when the rules of another project reach nobody.
    let (_, toast) = add_slack(&app, &user, "Second", Some(shop.id)).await;
    assert_eq!(
        toast["message"],
        "Channel added. It gets no alerts yet, because each alert rule of Shop has a channel."
    );
    rule(&shop, "Pager", SignalKind::Threshold, &[]).await?;
    let (_, toast) = add_slack(&app, &user, "Third", Some(shop.id)).await;
    assert_eq!(
        toast["message"],
        "Channel added. It gets the alerts of these rules: Pager (Shop)."
    );
    let empty = create!(Project::factory() { organization_id: organization.id, name: "Empty" }).await?;
    let (_, toast) = add_slack(&app, &user, "Fourth", Some(empty.id)).await;
    assert_eq!(
        toast["message"],
        "Channel added. Empty has no alert rule, so it gets no alerts."
    );
    assert_eq!(rules(project.id).await?, defaults(&[]));

    // The other project uses the channel with one click.
    let response = app
        .post(format!("/projects/{}/channels/{id}", project.id))
        .acting_as(&user)
        .await;
    assert_eq!(
        flash(&response)["toast"]["message"],
        "Checkout now sends its alerts to Shop Slack."
    );
    assert_eq!(rules(project.id).await?, defaults(&[id]));

    Ok(())
}

/// The rules of the project that reach nobody, from the issue list, the alert rules and the setup
/// guide. The three pages give one answer.
async fn silent(app: &Application, user: &User, project: &Project) -> Value {
    let mut answers = Vec::new();
    for (page, prop) in [
        ("issues", "silent_alerts"),
        ("alerts", "alerts.silent"),
        ("first-event", "alerts.silent"),
    ] {
        let response = app
            .get(format!("/projects/{}/{page}", project.id))
            .acting_as(user)
            .await;
        answers.push(response.assert_inertia().prop(prop).cloned().expect("the prop"));
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[1], answers[2]);

    answers.remove(0)
}

#[laravel::test]
async fn the_pages_say_when_nobody_gets_the_alerts(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Owner).await?;
    let nobody = |every: bool, has_channel: bool, paused: &[&str]| {
        json!({
            "rules": ["New issues", "Regressions"],
            "every": every,
            "has_channel": has_channel,
            "paused": paused,
            "no_email": [],
        })
    };
    let all = |has_channel: bool| nobody(true, has_channel, &["Slack"]);
    assert_eq!(silent(&app, &user, &project).await, nobody(true, false, &[]));

    let (id, _) = add_slack(&app, &user, "Slack", None).await;
    assert_eq!(silent(&app, &user, &project).await, Value::Null);

    // A paused channel is no channel, and the pages name it.
    let mut slack = NotificationChannel::find_or_fail(id).await?;
    update!(slack { is_active: false }).await?;
    assert_eq!(silent(&app, &user, &project).await, all(false));

    // A channel of a rule for spikes does not get a new error.
    let pager = channel(&organization, "slack", "Pager", json!({ "url": SLACK_URL })).await?;
    let mut spikes = rule(&project, "Spikes", SignalKind::Threshold, &[&pager]).await?;
    assert_eq!(silent(&app, &user, &project).await, nobody(false, true, &["Slack"]));
    update!(spikes { is_active: false }).await?;
    assert_eq!(silent(&app, &user, &project).await, all(true));

    // A paused rule sends nothing, and a person paused it.
    for mut rule in AlertRule::query().get().await? {
        update!(rule { is_active: false }).await?;
    }
    assert_eq!(silent(&app, &user, &project).await, Value::Null);

    Ok(())
}

/// An email channel on a server with no email is not a paused channel: to turn it on changes nothing.
#[laravel::test]
async fn the_pages_name_the_email_channel_that_cannot_send(app: Application) -> laravel::Result<()> {
    let (user, project, organization) = workspace(Role::Owner).await?;
    let config = json!({ "address": "oncall@example.com" });
    let on_call = channel(&organization, "email", "On call", config.clone()).await?;
    let mut old = channel(&organization, "email", "Old", config).await?;
    update!(old { is_active: false }).await?;
    for rule in AlertRule::query().get().await? {
        for channel in [&on_call, &old] {
            create!(AlertRuleChannel {
                alert_rule_id: rule.id,
                notification_channel_id: channel.id
            })
            .await?;
        }
    }

    let answer = silent(&app, &user, &project).await;

    assert_eq!(answer["paused"], json!([]));
    assert_eq!(answer["no_email"], json!(["Old", "On call"]));

    Ok(())
}

/// Two channels can have one name and one visible target, so each choice shows its projects.
#[laravel::test]
async fn each_choice_shows_the_projects_that_use_it(app: Application) -> laravel::Result<()> {
    let (user, project, organization) = workspace(Role::Owner).await?;
    let config = json!({ "url": SLACK_URL });
    let first = channel(&organization, "slack", "Slack", config.clone()).await?;
    let second = channel(&organization, "slack", "Slack", config.clone()).await?;
    let unused = channel(&organization, "slack", "Unused", config).await?;
    for (name, channel) in [
        ("Acme", &first),
        ("Globex", &second),
        ("Initech", &second),
        ("Umbrella", &second),
    ] {
        let client = create!(Project::factory() { organization_id: organization.id, name }).await?;
        rule(&client, "A", SignalKind::NewIssue, &[channel]).await?;
        rule(&client, "B", SignalKind::Regression, &[channel]).await?;
    }
    let mut deleted = create!(Project::factory() { organization_id: organization.id, name: "Aardvark" }).await?;
    rule(&deleted, "A", SignalKind::NewIssue, &[&first, &unused]).await?;
    update!(deleted {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;

    for page in ["alerts", "first-event"] {
        let response = app
            .get(format!("/projects/{}/{page}", project.id))
            .acting_as(&user)
            .await;
        let choices = response
            .assert_inertia()
            .prop("alerts.choices")
            .cloned()
            .expect("choices");
        let used_by: BTreeMap<i64, Value> = choices
            .as_array()
            .expect("a list")
            .iter()
            .map(|choice| (choice["id"].as_i64().expect("an id"), choice["used_by"].clone()))
            .collect();

        assert_eq!(used_by[&first.id], json!({ "project": "Acme", "more": 0 }));
        assert_eq!(used_by[&second.id], json!({ "project": "Globex", "more": 2 }));
        assert_eq!(used_by[&unused.id], Value::Null);
    }

    Ok(())
}

/// The automatic name of a new channel can exist already, also in the same project.
#[laravel::test]
async fn a_channel_of_a_project_gets_a_name_that_no_other_channel_has(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, _) = workspace(Role::Owner).await?;
    let add = async |name: &str, project: Option<ProjectId>| {
        app.post("/channels")
            .acting_as(&user)
            .json(json!({ "type": "slack", "name": name, "url": SLACK_URL, "project_id": project }))
            .await
            .assert_redirect();
    };
    let long = "a".repeat(255);

    for _ in 0..3 {
        add("Slack (Checkout)", Some(project.id)).await;
    }
    add(&long, Some(project.id)).await;
    add(&long, Some(project.id)).await;
    // On the page of the organization, the person writes the name.
    add("Slack (Checkout)", None).await;

    let names = NotificationChannel::query()
        .order_by(NotificationChannel::id.asc())
        .pluck(NotificationChannel::name)
        .await?;
    assert_eq!(
        names,
        [
            "Slack (Checkout)",
            "Slack (Checkout) 2",
            "Slack (Checkout) 3",
            &long,
            &format!("{} 2", "a".repeat(253)),
            "Slack (Checkout)",
        ]
    );

    Ok(())
}

/// The URL of a webhook is a secret, also on the setup guide and after a failed test.
#[laravel::test]
async fn the_setup_guide_never_shows_the_url_of_a_channel(app: Application) -> laravel::Result<()> {
    let http = fake_http(&app);
    let (user, project, _) = workspace(Role::Owner).await?;
    let (id, _) = add_slack(&app, &user, "Slack", Some(project.id)).await;
    http.answer(FakeAnswer::ConnectionError);

    let response = app.post(format!("/channels/{id}/test")).acting_as(&user).await;
    let message =
        "Slack did not answer in 10 seconds, or Mothtrap could not connect to it. Check the URL, then try again.";
    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "error", "message": message })
    );

    let page = app
        .get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .await;
    assert!(!page.text().contains("slack-token-123"));
    page.assert_inertia().equals(
        "alerts",
        json!({
            "has_active_rule": true,
            "channels": [{
                "id": id,
                "name": "Slack",
                "type": "slack",
                "target": "https://hooks.slack.com/services/T0/B0/…",
                "last_error": message,
            }],
            "silent": null,
            "choices": [],
        }),
    );

    Ok(())
}

/// The event of a regression that also raised the level matches the two rules. The channel is in
/// both, and it gets one message with both names.
#[laravel::test]
async fn one_event_sends_one_message_to_a_channel_of_two_rules(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let queue = queue::fake();
    let (user, project, _) = workspace(Role::Owner).await?;
    add_slack(&app, &user, "Slack", None).await;
    let mut new_issues = AlertRule::query()
        .filter(AlertRule::name.eq("New issues"))
        .first()
        .await?
        .expect("the default rule");
    update!(new_issues {
        min_level: Some(Level::Fatal)
    })
    .await?;
    let back = issue(&project, "Boom", Level::Fatal, IssueStatus::Unresolved).await?;
    let event = event(&back, None, None).await?;
    signal(
        &back,
        SignalKind::Regression,
        Some(event.event_id),
        None,
        Some(json!({ "level": "fatal", "previous_level": "error" })),
    )
    .await?;

    app.command("alerts:dispatch").await.assert_successful();

    let jobs = queue.pushed::<SendAlertNotification>();
    assert_eq!(jobs.len(), 1);
    assert_eq!(
        jobs[0].message.rule.as_ref().map(|rule| rule.name.as_str()),
        Some("New issues, Regressions")
    );

    Ok(())
}

/// Each rule has its own window: a storm of new issues does not hide a regression.
#[laravel::test]
async fn a_storm_of_new_issues_does_not_hold_a_regression(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let queue = queue::fake();
    let (user, project, _) = workspace(Role::Owner).await?;
    add_slack(&app, &user, "Slack", None).await;

    for number in 1..=60 {
        let issue = issue(
            &project,
            &format!("Junk {number}"),
            Level::Error,
            IssueStatus::Unresolved,
        )
        .await?;
        let kind = if number % 20 == 0 {
            SignalKind::Regression
        } else {
            SignalKind::NewIssue
        };
        signal(&issue, kind, None, None, None).await?;
    }
    app.command("alerts:dispatch").await.assert_successful();
    // 10 new issues and 3 regressions.
    assert_eq!(queue.pushed::<SendAlertNotification>().len(), 13);

    app.travel(6.minutes());
    app.command("alerts:dispatch").await.assert_successful();
    let jobs = queue.pushed::<SendAlertNotification>();
    assert_eq!(jobs.len(), 14);
    assert_eq!(jobs[13].message.data["count"], 47);

    Ok(())
}
