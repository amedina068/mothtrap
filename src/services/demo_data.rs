//! A demo organization with two projects and 30 issues, as `App\Support\DemoData` in the PHP app.
//!
//! The events come from the fixtures in `tests/fixtures/events`, with spread times, so the pages
//! look like a real instance. Each name and address uses example.com. The binary holds the
//! fixtures, so the seed does not need the `tests` folder.
//!
//! The hidden command `e2e:seed` calls [`seed`]. The `rustybar:demo` command of the CLI slice can
//! call [`seed`] too. The rows of the ingest tables go in as the ingest writes them: times as
//! `YYYY-MM-DD HH:MM:SS` in UTC, and the payload as gzip JSON.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil, tz};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::models::{
    AlertRule, AlertRuleChannel, IssueActivity, IssueComment, KeyKind, KeyScope, Level, NotificationChannel,
    Organization, OrganizationInvitation, OrganizationUser, Project, ProjectKey, Role, SignalKind, User,
};
use crate::services::random;
use crate::support::{event_payload, utc};

/// The slug of the demo organization.
pub const ORGANIZATION_SLUG: &str = "example-demo";

const RELEASES: [&str; 4] = ["2026.11.4", "2026.11.5", "2026.12.0", "2026.12.1"];

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

/// One issue: title, culprit, fixture, level, status, events, users, first seen (days ago).
type IssueDefinition = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i64,
    i32,
    i64,
);

#[rustfmt::skip]
const STOREFRONT: [IssueDefinition; 16] = [
    ("RuntimeException: Invoice 1042 has no customer email.", "App\\Services\\InvoiceMailer::send", "php-laravel-queue-job", "error", "unresolved", 1240, 86, 12),
    ("App\\Exceptions\\PaymentDeclined: The bank declined card [Filtered].", "App\\Http\\Controllers\\CheckoutController::pay", "pii-scrubbed", "error", "unresolved", 412, 203, 6),
    ("Illuminate\\Database\\QueryException: SQLSTATE[40001]: Serialization failure: 1213 Deadlock found", "App\\Jobs\\SyncInventory::handle", "php-laravel-queue-job", "fatal", "unresolved", 57, 0, 2),
    ("Symfony\\Component\\HttpKernel\\Exception\\NotFoundHttpException: The route api/v2/carts could not be found.", "GET /api/v2/carts", "pii-scrubbed", "warning", "unresolved", 3021, 1288, 13),
    ("Illuminate\\Http\\Client\\ConnectionException: cURL error 28: Operation timed out after 10001 milliseconds", "App\\Services\\ShippingRates::quote", "php-laravel-queue-job", "error", "unresolved", 96, 41, 4),
    ("ErrorException: Undefined array key \"sku\"", "App\\Imports\\ProductImport::map", "php-laravel-queue-job", "error", "unresolved", 18, 1, 1),
    ("Illuminate\\Queue\\MaxAttemptsExceededException: App\\Jobs\\SendInvoiceEmail has been attempted too many times.", "App\\Jobs\\SendInvoiceEmail", "php-laravel-queue-job", "error", "unresolved", 33, 0, 3),
    ("Retrying charge 4 of 5 for order 1042", "billing.retry", "message-only", "warning", "unresolved", 140, 12, 9),
    ("Stripe\\Exception\\RateLimitException: Request rate limit exceeded.", "App\\Billing\\StripeGateway::refund", "php-laravel-queue-job", "error", "unresolved", 9, 3, 0),
    ("TypeError: App\\Models\\Coupon::apply(): Argument #1 ($cart) must be of type App\\Models\\Cart, null given", "App\\Http\\Controllers\\CouponController::store", "pii-scrubbed", "error", "unresolved", 264, 151, 8),
    ("Illuminate\\Contracts\\Filesystem\\FileNotFoundException: File does not exist at path exports/orders-2026-12.csv", "App\\Console\\Commands\\ExportOrders::handle", "php-laravel-queue-job", "error", "resolved", 12, 0, 10),
    ("Cache store [redis] is not defined.", "Illuminate\\Cache\\CacheManager::resolve", "message-only", "fatal", "resolved", 4, 0, 11),
    ("Low disk space on worker-2: 512 MB free", "health.disk", "rollbar-message", "info", "muted", 820, 0, 14),
    ("Deprecated: strftime() is deprecated", "App\\Support\\Dates::legacy", "message-only", "debug", "muted", 5032, 0, 14),
    ("Illuminate\\Validation\\ValidationException: The email field must be a valid email address.", "POST /newsletter", "pii-scrubbed", "info", "resolved", 77, 70, 7),
    ("RedisException: read error on connection to 10.0.0.12:6379", "Illuminate\\Redis\\Connections\\PhpRedisConnection::command", "php-laravel-queue-job", "fatal", "unresolved", 6, 0, 5),
];

#[rustfmt::skip]
const CHECKOUT_WEB: [IssueDefinition; 14] = [
    ("TypeError: Cannot read properties of undefined (reading 'total')", "app/checkout.js in Checkout.pay", "js-browser-breadcrumbs", "error", "unresolved", 731, 402, 9),
    ("UnhandledRejection: Request failed with status code 502", "src/api/client.ts in request", "node-unhandled-rejection", "error", "unresolved", 158, 97, 3),
    ("ChunkLoadError: Loading chunk 412 failed.", "webpack/runtime in jsonp", "js-browser-breadcrumbs", "warning", "unresolved", 2290, 1544, 12),
    ("ReferenceError: dataLayer is not defined", "src/analytics.ts in track", "rollbar-js-trace-telemetry", "error", "unresolved", 45, 39, 2),
    ("RefundError: The refund is larger than the payment.", "shop.refunds in issue_refund", "python-chained-exception", "error", "unresolved", 21, 6, 6),
    ("KeyError: 'currency'", "shop.prices in convert", "rollbar-trace-chain", "error", "unresolved", 88, 33, 4),
    ("SecurityError: Failed to read the 'localStorage' property from 'Window'", "src/store/cart.ts in load", "js-browser-breadcrumbs", "warning", "unresolved", 66, 61, 11),
    ("AbortError: The user aborted a request.", "src/api/client.ts in request", "node-unhandled-rejection", "info", "muted", 4410, 2210, 13),
    ("Vue warn: Invalid prop: type check failed for prop \"amount\"", "src/components/Price.vue", "rollbar-js-trace-telemetry", "warning", "resolved", 312, 140, 10),
    ("Payment widget did not load in 10 seconds", "checkout.widget", "rollbar-message", "warning", "unresolved", 19, 17, 1),
    ("NetworkError when attempting to fetch resource.", "src/api/client.ts in request", "js-browser-breadcrumbs", "error", "resolved", 140, 120, 9),
    ("RangeError: Maximum call stack size exceeded", "src/utils/deepClone.ts in clone", "js-browser-breadcrumbs", "fatal", "unresolved", 3, 2, 0),
    ("TypeError: Failed to fetch dynamically imported module", "src/router.ts in lazy", "rollbar-js-trace-telemetry", "error", "unresolved", 52, 48, 5),
    ("ValueError: invalid literal for int() with base 10: 'abc'", "shop.orders in parse_quantity", "rollbar-trace-chain", "error", "resolved", 14, 5, 8),
];

/// What [`seed`] made.
#[derive(Debug, Clone)]
pub struct DemoTotals {
    pub organization: Organization,
    pub owner: User,
    /// Whether the seed created the owner. A seed reuses a user with the same email.
    pub owner_created: bool,
    pub projects: u64,
    pub issues: u64,
    pub events: u64,
}

/// Seeds the demo organization in one transaction. A user with `email` is reused. A new owner
/// gets `password`. The caller checks first that no organization has the slug
/// [`ORGANIZATION_SLUG`].
pub async fn seed(email: &str, password: &str) -> laravel::Result<DemoTotals> {
    let email = email.to_owned();
    let password = password.to_owned();

    db::transaction(async move |_| seed_rows(&email, &password).await).await
}

async fn seed_rows(email: &str, password: &str) -> laravel::Result<DemoTotals> {
    let now = (laravel::now().timestamp().as_second() / MINUTE) * MINUTE;

    let (owner, owner_created) = user(email, "Ana Example", password, now).await?;

    let organization = create!(Organization {
        name: "Example Inc",
        slug: ORGANIZATION_SLUG,
    })
    .await?;
    member(&organization, &owner, Role::Owner).await?;

    let mut assignees = vec![owner.clone()];

    for (name, address, role) in [
        ("Ben Example", "ben@example.com", Role::Admin),
        ("Cleo Example", "cleo@example.com", Role::Member),
    ] {
        let (user, _) = user(address, name, &random::hex(16)?, now).await?;
        member(&organization, &user, role).await?;
        assignees.push(user);
    }

    create!(OrganizationInvitation {
        organization_id: organization.id,
        email: "dev@example.com",
        role: Role::Member,
        token_hash: OrganizationInvitation::hash_token(&OrganizationInvitation::new_token()),
        invited_by_user_id: owner.id,
        expires_at: timestamp(now + 5 * DAY)?,
    })
    .await?;

    let email_channel = channel(
        &organization,
        "email",
        "On-call email",
        json!({ "address": "oncall@example.com" }),
    )
    .await?;
    let slack = channel(
        &organization,
        "slack",
        "#errors on Slack",
        json!({ "url": "https://hooks.slack.com/services/T0000/B0000/example" }),
    )
    .await?;
    let webhook_secret = format!("whsec_{}", laravel::str::random(40));
    let webhook = channel(
        &organization,
        "webhook",
        "Incident bot",
        json!({ "url": "https://hooks.example.com/rustybar", "secret": webhook_secret }),
    )
    .await?;

    let mut totals = DemoTotals {
        organization: organization.clone(),
        owner,
        owner_created,
        projects: 0,
        issues: 0,
        events: 0,
    };

    for (name, platform, issues) in [
        ("Storefront", "laravel", &STOREFRONT[..]),
        ("Checkout web", "vue", &CHECKOUT_WEB[..]),
    ] {
        let project = project(&organization, name, platform, now).await?;

        let rules = [
            NewRule {
                name: "New issues in production",
                trigger: Some(SignalKind::NewIssue),
                environment: Some("production"),
                cooldown_minutes: 60,
                channels: vec![email_channel, slack],
                ..NewRule::default()
            },
            NewRule {
                name: "Regressions",
                trigger: Some(SignalKind::Regression),
                cooldown_minutes: 60,
                channels: vec![slack, webhook],
                ..NewRule::default()
            },
            NewRule {
                name: "Spikes",
                trigger: Some(SignalKind::Threshold),
                threshold_count: Some(500),
                threshold_window_minutes: Some(60),
                min_level: Some(Level::Error),
                cooldown_minutes: 120,
                channels: vec![webhook],
                ..NewRule::default()
            },
        ];

        for rule in rules {
            create_rule(&project, rule).await?;
        }

        for (index, definition) in issues.iter().enumerate() {
            totals.events += issue(&project, definition, index as i64, now, &assignees).await?;
            totals.issues += 1;
        }

        totals.projects += 1;
    }

    Ok(totals)
}

/// The user with this email, or a new verified user. The bool is true for a new user.
async fn user(email: &str, name: &str, password: &str, now: i64) -> laravel::Result<(User, bool)> {
    if let Some(mut user) = User::query().filter(User::email.eq(email)).first().await? {
        if user.email_verified_at.is_none() {
            update!(user {
                email_verified_at: timestamp(now)?
            })
            .await?;
        }

        return Ok((user, false));
    }

    let user = create!(User {
        name,
        email,
        password,
        email_verified_at: timestamp(now)?,
    })
    .await?;

    Ok((user, true))
}

async fn member(organization: &Organization, user: &User, role: Role) -> laravel::Result<()> {
    if OrganizationUser::role_of(organization.id, user.id).await?.is_none() {
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: user.id,
            role,
        })
        .await?;
    }

    Ok(())
}

async fn channel(organization: &Organization, channel_type: &str, name: &str, config: Value) -> laravel::Result<i64> {
    let channel = create!(NotificationChannel {
        organization_id: organization.id,
        channel_type,
        name,
        config,
        is_active: true,
    })
    .await?;

    Ok(channel.id)
}

/// A project with its keys, its releases and its environments.
async fn project(organization: &Organization, name: &str, platform: &str, now: i64) -> laravel::Result<Project> {
    let project = create!(Project {
        organization_id: organization.id,
        name,
        slug: name.ascii().slug(),
        platform: platform.to_owned(),
    })
    .await?;

    let keys = [
        ("Default", KeyKind::Sentry, None, None),
        ("Server token", KeyKind::Rollbar, Some(KeyScope::PostServerItem), None),
        (
            "Browser token",
            KeyKind::Rollbar,
            Some(KeyScope::PostClientItem),
            Some(600),
        ),
    ];

    for (key_name, kind, scope, limit) in keys {
        create!(ProjectKey {
            project_id: project.id,
            name: key_name,
            kind,
            public_key: random::hex(16)?,
            scope,
            rate_limit_per_minute: limit,
        })
        .await?;
    }

    for (index, version) in RELEASES.iter().enumerate() {
        let created = civil_at(now - (14 - index as i64 * 4) * DAY)?;

        db::table("releases")
            .insert(values! {
                project_id: project.id,
                version: *version,
                created_at: created,
                updated_at: created,
            })
            .await?;
    }

    let created = civil_at(now)?;

    for environment in ["production", "staging"] {
        db::table("environments")
            .insert(values! {
                project_id: project.id,
                name: environment,
                is_hidden: false,
                created_at: created,
                updated_at: created,
            })
            .await?;
    }

    Ok(project)
}

/// The values of one demo alert rule.
#[derive(Default)]
struct NewRule {
    name: &'static str,
    trigger: Option<SignalKind>,
    environment: Option<&'static str>,
    threshold_count: Option<i32>,
    threshold_window_minutes: Option<i32>,
    min_level: Option<Level>,
    cooldown_minutes: i32,
    channels: Vec<i64>,
}

async fn create_rule(project: &Project, rule: NewRule) -> laravel::Result<()> {
    let created = create!(AlertRule {
        project_id: project.id,
        name: rule.name,
        trigger: rule.trigger.unwrap_or(SignalKind::NewIssue),
        environment: rule.environment.map(str::to_owned),
        threshold_count: rule.threshold_count,
        threshold_window_minutes: rule.threshold_window_minutes,
        min_level: rule.min_level,
        cooldown_minutes: rule.cooldown_minutes,
    })
    .await?;

    for channel_id in rule.channels {
        create!(AlertRuleChannel {
            alert_rule_id: created.id,
            notification_channel_id: channel_id,
        })
        .await?;
    }

    Ok(())
}

/// The columns of an issue that its events and its activity read.
struct IssueState {
    id: i64,
    project_id: i64,
    status: &'static str,
    first_seen: i64,
    last_seen: i64,
    first_release: &'static str,
    last_release: &'static str,
    regressed_at: Option<i64>,
    resolved_at: Option<i64>,
    resolved_in_release: Option<&'static str>,
    muted_until: Option<i64>,
    assigned: Option<User>,
}

/// One issue with its hourly counts, at most 12 events, the tags, the filter pairs and the
/// activity. Returns the number of stored events.
async fn issue(
    project: &Project,
    definition: &IssueDefinition,
    index: i64,
    now: i64,
    assignees: &[User],
) -> laravel::Result<u64> {
    let &(title, culprit, fixture_name, level, status, times_seen, users_seen, first_days_ago) = definition;

    let first_seen = now - first_days_ago * DAY - ((index * 7) % 23) * HOUR - ((index * 13) % 59) * MINUTE;
    let last_seen = if status == "resolved" {
        first_seen + (first_days_ago / 2).max(0) * DAY
    } else {
        now - (3 + (index * 11) % 300) * MINUTE
    };
    let last_seen = last_seen.max(first_seen);
    let first_release = RELEASES[((14 - first_days_ago) / 4).min(3) as usize];
    let regression = status == "unresolved" && (index == 1 || index == 4);
    let platform = if project.platform.as_deref() == Some("vue") {
        "javascript"
    } else {
        "php"
    };

    let mut state = IssueState {
        id: 0,
        project_id: project.id,
        status,
        first_seen,
        last_seen,
        first_release,
        last_release: if status == "resolved" {
            first_release
        } else {
            RELEASES[3]
        },
        regressed_at: regression.then_some(now - (5 + index) * HOUR),
        resolved_at: (status == "resolved").then_some(last_seen + HOUR),
        resolved_in_release: (status == "resolved" && index % 2 == 0).then_some("2026.12.1"),
        muted_until: (status == "muted" && index % 2 == 0).then_some(now + 3 * DAY),
        assigned: (index % 3 == 0).then(|| assignees[(index / 3) as usize % assignees.len()].clone()),
    };

    state.id = db::table("issues")
        .insert_get_id(
            values! {
                project_id: project.id,
                fingerprint: sha256(&format!("{}|{title}", project.id)),
                secondary_hash: sha256(culprit),
                grouping_version: 1,
                title: title,
                culprit: culprit,
                level: level,
                platform: platform,
                status: status,
                is_regression: regression,
                regressed_at: civil_opt(state.regressed_at)?,
                resolved_at: civil_opt(state.resolved_at)?,
                resolved_in_release: state.resolved_in_release,
                muted_until: civil_opt(state.muted_until)?,
                assigned_user_id: state.assigned.as_ref().map(|user| user.id),
                first_seen: civil_at(first_seen)?,
                last_seen: civil_at(last_seen)?,
                times_seen: times_seen,
                users_seen: users_seen,
                first_release: first_release,
                last_release: state.last_release,
                created_at: civil_at(first_seen)?,
                updated_at: civil_at(last_seen)?,
            },
            "id",
        )
        .await?;

    hourly_counts(&state, times_seen).await?;
    let stored = events(&state, title, level, fixture_name, times_seen.min(12), now).await?;
    activity(&state, assignees, index).await?;

    Ok(stored)
}

/// The hourly counts spread the events between the first and the last time, with more events
/// near the end.
async fn hourly_counts(issue: &IssueState, times_seen: i64) -> laravel::Result<()> {
    let hours = ((issue.last_seen - issue.first_seen) / HOUR).max(1);
    let mut buckets: BTreeMap<i64, i64> = BTreeMap::new();

    for _ in 0..times_seen {
        let offset = (hours as f64 * (1.0 - unit_random()?.powf(2.2))).floor() as i64;
        let time = issue.first_seen + offset.min(hours) * HOUR;
        *buckets.entry(time - time.rem_euclid(HOUR)).or_default() += 1;
    }

    let mut rows = Vec::with_capacity(buckets.len());

    for (hour, count) in buckets {
        rows.push(values! {
            issue_id: issue.id,
            project_id: issue.project_id,
            hour: civil_at(hour)?,
            count: count,
        });
    }

    for chunk in rows.chunks(500) {
        db::table("issue_hourly_counts").insert(chunk.to_vec()).await?;
    }

    Ok(())
}

/// The stored events of an issue, the newest one at `last_seen`, with their tags and the filter
/// pairs. Returns the number of events.
async fn events(
    issue: &IssueState,
    title: &str,
    level: &str,
    fixture_name: &str,
    stored: i64,
    now: i64,
) -> laravel::Result<u64> {
    let template: Value = serde_json::from_str(fixture(fixture_name))?;
    let span = ((issue.last_seen - issue.first_seen) / MINUTE).max(1);
    let mut environments = BTreeSet::new();
    let mut releases = BTreeSet::from([issue.first_release, issue.last_release]);

    for n in 0..stored {
        let time = if n == stored - 1 {
            issue.last_seen
        } else {
            issue.first_seen + (span * n / (stored - 1).max(1)) * MINUTE
        };
        let environment = if n % 4 == 3 { "staging" } else { "production" };
        let release = RELEASES[(3 - (now - time) / DAY / 4).clamp(0, 3) as usize];
        let event_id = laravel::str::uuid();
        let event = EventFields {
            title,
            level,
            event_id: event_id.to_string(),
            time,
            environment,
            release,
            n,
        };
        let payload = payload(&template, &event)?;
        let user_id = payload.pointer("/user/id").and_then(Value::as_str).map(str::to_owned);
        let platform = payload.get("platform").and_then(Value::as_str).map(str::to_owned);
        let at = civil_at(time)?;

        let row = db::table("events")
            .insert_get_id(
                values! {
                    project_id: issue.project_id,
                    issue_id: issue.id,
                    event_id: event_id,
                    received_at: at,
                    occurred_at: at,
                    environment: environment,
                    release: release,
                    level: level,
                    platform: platform,
                    user_id: user_id,
                    payload: event_payload::encode(&payload),
                    payload_size: event_payload::json(&payload).len() as i64,
                },
                "id",
            )
            .await?;

        environments.insert(environment);
        releases.insert(release);

        let tag_rows: Vec<_> = tags(&payload, environment, release, n)
            .into_iter()
            .map(|(key, value)| {
                values! {
                    event_id: row,
                    project_id: issue.project_id,
                    issue_id: issue.id,
                    key: key,
                    value: value,
                }
            })
            .collect();

        db::table("event_tags").insert(tag_rows).await?;
    }

    for environment in environments {
        db::table("issue_environments")
            .insert(values! { project_id: issue.project_id, issue_id: issue.id, environment: environment })
            .await?;
    }

    for release in releases {
        db::table("issue_releases")
            .insert(values! { project_id: issue.project_id, issue_id: issue.id, release: release })
            .await?;
    }

    Ok(stored as u64)
}

/// The fixture event from `tests/fixtures/events`.
fn fixture(name: &str) -> &'static str {
    match name {
        "js-browser-breadcrumbs" => include_str!("../../tests/fixtures/events/js-browser-breadcrumbs.json"),
        "message-only" => include_str!("../../tests/fixtures/events/message-only.json"),
        "node-unhandled-rejection" => include_str!("../../tests/fixtures/events/node-unhandled-rejection.json"),
        "php-laravel-queue-job" => include_str!("../../tests/fixtures/events/php-laravel-queue-job.json"),
        "pii-scrubbed" => include_str!("../../tests/fixtures/events/pii-scrubbed.json"),
        "python-chained-exception" => include_str!("../../tests/fixtures/events/python-chained-exception.json"),
        "rollbar-js-trace-telemetry" => include_str!("../../tests/fixtures/events/rollbar-js-trace-telemetry.json"),
        "rollbar-message" => include_str!("../../tests/fixtures/events/rollbar-message.json"),
        "rollbar-trace-chain" => include_str!("../../tests/fixtures/events/rollbar-trace-chain.json"),
        _ => unreachable!("each demo issue names a known fixture"),
    }
}

/// The values that change from one stored event to the next.
struct EventFields<'a> {
    title: &'a str,
    level: &'a str,
    event_id: String,
    time: i64,
    environment: &'a str,
    release: &'a str,
    n: i64,
}

/// The fixture with the id, the times, the title and the user of one event.
fn payload(template: &Value, fields: &EventFields<'_>) -> laravel::Result<Value> {
    let mut payload = template.clone();
    let event = payload
        .as_object_mut()
        .ok_or_else(|| laravel::Error::msg("a demo fixture is not a JSON object"))?;

    event.insert("event_id".into(), json!(fields.event_id));
    event.insert("timestamp".into(), json!(iso_micros(fields.time * 1000)?));
    event.insert("received_at".into(), json!(iso_micros(fields.time * 1000 + 120)?));
    event.insert("environment".into(), json!(fields.environment));
    event.insert("release".into(), json!(fields.release));
    event.insert("level".into(), json!(fields.level));

    let last_exception = event
        .get_mut("exception")
        .and_then(|exception| exception.get_mut("values"))
        .and_then(Value::as_array_mut)
        .and_then(|values| values.last_mut());

    match (last_exception, fields.title.split_once(": ")) {
        (Some(last), Some((exception_type, value))) => {
            last["type"] = json!(exception_type);
            last["value"] = json!(value);
        }
        _ => {
            if event.contains_key("message") {
                event.insert("message".into(), json!({ "formatted": fields.title }));
            }
        }
    }

    if let Some(user) = event.get_mut("user").and_then(Value::as_object_mut)
        && user.contains_key("id")
    {
        user.insert("id".into(), json!((40 + fields.n % 7).to_string()));
    }

    if let Some(breadcrumbs) = event.get_mut("breadcrumbs").and_then(Value::as_array_mut) {
        let count = breadcrumbs.len() as i64;

        for (i, breadcrumb) in breadcrumbs.iter_mut().enumerate() {
            if let Some(breadcrumb) = breadcrumb.as_object_mut() {
                let at = fields.time * 1000 - (count - i as i64) * 850;
                breadcrumb.insert("timestamp".into(), json!(iso_micros(at)?));
            }
        }
    }

    Ok(payload)
}

/// The tags of the event, then `environment`, `release` and `server_name` when the event has no
/// tag with that key.
fn tags(payload: &Value, environment: &str, release: &str, n: i64) -> Vec<(String, String)> {
    let mut tags: Vec<(String, String)> = payload
        .get("tags")
        .and_then(Value::as_object)
        .map(|tags| tags.iter().map(|(key, value)| (key.clone(), text(value))).collect())
        .unwrap_or_default();

    let server_name = payload
        .get("server_name")
        .and_then(Value::as_str)
        .map_or_else(|| format!("web-{}", n % 3 + 1), str::to_owned);

    for (key, value) in [
        ("environment", environment.to_owned()),
        ("release", release.to_owned()),
        ("server_name", server_name),
    ] {
        if !tags.iter().any(|(existing, _)| existing == key) {
            tags.push((key.to_owned(), value));
        }
    }

    tags
}

/// A tag value as PHP `(string)` writes it.
fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(true) => "1".to_owned(),
        Value::Bool(false) | Value::Null => String::new(),
        other => other.to_string(),
    }
}

async fn activity(issue: &IssueState, users: &[User], index: i64) -> laravel::Result<()> {
    let at = |hours: i64| (issue.last_seen - hours * HOUR).max(issue.first_seen);

    if let Some(assignee) = &issue.assigned {
        let data = json!({ "assignee_id": assignee.id, "assignee_name": assignee.name });
        record(issue.id, Some(users[0].id), "assigned", Some(data), at(20)).await?;
    }

    if index % 4 == 0 {
        create!(IssueComment {
            issue_id: issue.id,
            user_id: users[index as usize % users.len()].id,
            body: "The job retries three times. Check the queue worker logs on worker-1.",
            created_at: timestamp(at(6))?,
            updated_at: timestamp(at(6))?,
        })
        .await?;
    }

    let status_activity = match (issue.status, issue.resolved_in_release, issue.muted_until) {
        ("resolved", Some(release), _) => Some(("resolved_in_release", Some(json!({ "release": release })))),
        ("resolved", None, _) => Some(("resolved", None)),
        ("muted", _, Some(until)) => Some(("muted", Some(json!({ "until": utc::iso(timestamp(until)?) })))),
        ("muted", _, None) => Some(("muted", None)),
        _ => None,
    };

    if let Some((activity_type, data)) = status_activity {
        let created = match issue.resolved_at {
            Some(resolved_at) if issue.status == "resolved" => resolved_at,
            _ => at(2),
        };

        record(issue.id, Some(users[1].id), activity_type, data, created).await?;
    }

    if let Some(regressed_at) = issue.regressed_at {
        let data = json!({ "release": issue.last_release });
        record(issue.id, None, "regression", Some(data), regressed_at).await?;
    }

    Ok(())
}

async fn record(
    issue_id: i64,
    user_id: Option<i64>,
    activity_type: &str,
    data: Option<Value>,
    at: i64,
) -> laravel::Result<()> {
    create!(IssueActivity {
        issue_id,
        user_id,
        activity_type,
        data,
        created_at: timestamp(at)?,
    })
    .await?;

    Ok(())
}

fn sha256(text: &str) -> String {
    ::hex::encode(Sha256::digest(text.as_bytes()))
}

/// A random number from 0 to 1.
fn unit_random() -> laravel::Result<f64> {
    let mut bytes = [0_u8; 8];
    getrandom::fill(&mut bytes).map_err(|error| laravel::Error::msg(error.to_string()))?;

    Ok((u64::from_le_bytes(bytes) >> 11) as f64 / (1_u64 << 53) as f64)
}

/// A Unix time in seconds as a `Timestamp`.
fn timestamp(seconds: i64) -> laravel::Result<Timestamp> {
    Ok(Timestamp::from_second(seconds)?)
}

/// A Unix time in seconds as a wall-clock time in UTC, as the ingest writes it.
fn civil_at(seconds: i64) -> laravel::Result<civil::DateTime> {
    Ok(tz::Offset::UTC.to_datetime(timestamp(seconds)?))
}

fn civil_opt(seconds: Option<i64>) -> laravel::Result<Option<civil::DateTime>> {
    seconds.map(civil_at).transpose()
}

/// A Unix time in milliseconds as `YYYY-MM-DDTHH:MM:SS.uuuuuuZ`, as PHP `Y-m-d\TH:i:s.u\Z`.
fn iso_micros(milliseconds: i64) -> laravel::Result<String> {
    let time = civil_at(milliseconds.div_euclid(1000))?;

    Ok(format!(
        "{}.{:06}Z",
        time.strftime("%Y-%m-%dT%H:%M:%S"),
        milliseconds.rem_euclid(1000) * 1000
    ))
}
