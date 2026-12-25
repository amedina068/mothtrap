//! Alerts with no configuration: a new channel joins the rules that have no channel, a new project
//! has two rules with the channels of the organization, and the pages say when nobody gets the
//! alerts.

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
        .equals("alerts_reach_nobody", true);

    // The setup guide does not list the email channel. Its form adds a channel that works, also to
    // the rules that have only the email channel.
    fake_http(&app);
    app.get(format!("/projects/{}/first-event", project.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("alerts", json!({ "has_active_rule": true, "channels": [] }));
    let (_, toast) = add_slack(&app, &user, "Slack", Some(project.id)).await;
    assert_eq!(toast["message"], "Channel added. It gets the alerts of all projects.");
    assert_eq!(rules(project.id).await?[0].2.len(), 2);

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

#[laravel::test]
async fn the_setup_guide_adds_the_channel_to_each_rule_of_its_project_only(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Owner).await?;
    let (first, _) = add_slack(&app, &user, "First", None).await;
    let shop = create_project(&organization, "Shop", None).await?;
    let foreign = create_project(&other_organization().await?, "Foreign", None).await?;

    let (second, toast) = add_slack(&app, &user, "Second", Some(shop.id)).await;
    assert_eq!(
        toast["message"],
        "Channel added. It gets the alerts of these rules: New issues (Shop), Regressions (Shop)."
    );
    assert_eq!(rules(shop.id).await?, defaults(&[first, second]));
    assert_eq!(rules(project.id).await?, defaults(&[first]));

    add_slack(&app, &user, "Third", Some(foreign.id)).await;
    assert_eq!(rules(foreign.id).await?, defaults(&[]));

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

async fn nobody(app: &Application, user: &User, project: &Project) -> bool {
    let mut answers = Vec::new();
    for page in ["issues", "alerts"] {
        let response = app
            .get(format!("/projects/{}/{page}", project.id))
            .acting_as(user)
            .await;
        answers.push(response.assert_inertia().prop("alerts_reach_nobody") == Some(&json!(true)));
    }
    assert_eq!(answers[0], answers[1]);

    answers[0]
}

#[laravel::test]
async fn the_pages_say_when_nobody_gets_the_alerts(app: Application) -> laravel::Result<()> {
    fake_http(&app);
    let (user, project, organization) = workspace(Role::Owner).await?;
    assert!(nobody(&app, &user, &project).await);

    let (id, _) = add_slack(&app, &user, "Slack", None).await;
    assert!(!nobody(&app, &user, &project).await);

    // A person paused the channel or the rules. The page does not repeat it.
    let mut slack = NotificationChannel::find_or_fail(id).await?;
    update!(slack { is_active: false }).await?;
    assert!(!nobody(&app, &user, &project).await);
    slack.delete().await?;
    assert!(nobody(&app, &user, &project).await);
    for mut rule in AlertRule::query().get().await? {
        update!(rule { is_active: false }).await?;
    }
    assert!(!nobody(&app, &user, &project).await);

    let _: Organization = organization;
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
                "is_active": true,
                "last_error": message,
            }],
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

/// The new rule changes no limit: the regressions of a storm do not use the window of the new
/// issues, and the new issues do not hold a regression.
#[laravel::test]
async fn a_storm_keeps_its_limit_with_the_two_default_rules(app: Application) -> laravel::Result<()> {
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
