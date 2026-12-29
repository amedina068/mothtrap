//! The data of `demo`: one organization with 3 members, an
//! open invitation, 3 channels, and 2 projects with keys, releases, environments, alert rules,
//! issues, hourly counts, events, tags, filter pairs, activity and comments.
//!
//! The issues, the events and the hourly counts have the time format of the ingest
//! (`YYYY-MM-DD HH:MM:SS` in UTC), because the dashboard compares those columns with it. The events
//! come from the templates in `resources/data/demo-events.json`, compiled into the binary. Each
//! template is an event of a Mothtrap SDK in the ingest protocol v1. The normalizer of the ingest
//! turns it into the stored payload, and the default PII rules filter it. So a demo event is an event
//! of the ingest.

use std::collections::{BTreeMap, BTreeSet};

use ingest_core::grouping::Version;
use ingest_core::model::Endpoint;
use ingest_core::normalize::Received;
use ingest_core::normalize::mothtrap::{self, Batch};
use ingest_core::scrub::Scrubber;
use ingest_core::search::{self, UserValues};
use laravel::db::{self, values};
use laravel::hash::Password;
use laravel::model::create;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::{Timestamp, civil};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::actions::alert_rules::{RuleValues, create_alert_rule};
use crate::actions::project_keys::create_mothtrap_keys;
use crate::ingest::store::{ClientNames, PATH, TAG_PREFIX, USER};
use crate::models::{
    Environment, IssueActivity, IssueComment, IssueId, Level, NotificationChannel, Organization, OrganizationId,
    OrganizationInvitation, OrganizationUser, Project, ProjectId, Release, Role, SignalKind, User, UserId,
};
use crate::services::two_factor::random_alphanumeric;
use crate::support::{event_payload, transaction, utc};

pub const ORGANIZATION_SLUG: &str = "example-demo";

const RELEASES: [&str; 4] = ["2026.11.4", "2026.11.5", "2026.12.0", "2026.12.1"];

const DAY: i64 = 86_400;
const HOUR: i64 = 3_600;
const MINUTE: i64 = 60;

/// The event templates of the demo: for each name, the `sdk` object of a batch and the `data` object
/// of one event item (`docs/ingest-v1.md`).
const EVENT_TEMPLATES: &str = include_str!("../../resources/data/demo-events.json");

/// One demo issue: title, culprit, template, level, status, events, users, first seen (days ago).
type IssueSpec = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i64,
    i32,
    i64,
);

const STOREFRONT: [IssueSpec; 16] = [
    (
        "RuntimeException: Invoice 1042 has no customer email.",
        "App\\Services\\InvoiceMailer::send",
        "laravel-queue-job",
        "error",
        "unresolved",
        1240,
        86,
        12,
    ),
    (
        "App\\Exceptions\\PaymentDeclined: The bank declined card [Filtered].",
        "App\\Http\\Controllers\\CheckoutController::pay",
        "laravel-request",
        "error",
        "unresolved",
        412,
        203,
        6,
    ),
    (
        "Illuminate\\Database\\QueryException: SQLSTATE[40001]: Serialization failure: 1213 Deadlock found",
        "App\\Jobs\\SyncInventory::handle",
        "laravel-queue-job",
        "fatal",
        "unresolved",
        57,
        0,
        2,
    ),
    (
        "Symfony\\Component\\HttpKernel\\Exception\\NotFoundHttpException: The route api/v2/carts could not be found.",
        "GET /api/v2/carts",
        "laravel-request",
        "warning",
        "unresolved",
        3021,
        1288,
        13,
    ),
    (
        "Illuminate\\Http\\Client\\ConnectionException: cURL error 28: Operation timed out after 10001 milliseconds",
        "App\\Services\\ShippingRates::quote",
        "laravel-queue-job",
        "error",
        "unresolved",
        96,
        41,
        4,
    ),
    (
        "ErrorException: Undefined array key \"sku\"",
        "App\\Imports\\ProductImport::map",
        "laravel-queue-job",
        "error",
        "unresolved",
        18,
        1,
        1,
    ),
    (
        "Illuminate\\Queue\\MaxAttemptsExceededException: App\\Jobs\\SendInvoiceEmail has been attempted too many times.",
        "App\\Jobs\\SendInvoiceEmail",
        "laravel-queue-job",
        "error",
        "unresolved",
        33,
        0,
        3,
    ),
    (
        "Retrying charge 4 of 5 for order 1042",
        "billing.retry",
        "php-message",
        "warning",
        "unresolved",
        140,
        12,
        9,
    ),
    (
        "Stripe\\Exception\\RateLimitException: Request rate limit exceeded.",
        "App\\Billing\\StripeGateway::refund",
        "laravel-queue-job",
        "error",
        "unresolved",
        9,
        3,
        0,
    ),
    (
        "TypeError: App\\Models\\Coupon::apply(): Argument #1 ($cart) must be of type App\\Models\\Cart, null given",
        "App\\Http\\Controllers\\CouponController::store",
        "laravel-request",
        "error",
        "unresolved",
        264,
        151,
        8,
    ),
    (
        "Illuminate\\Contracts\\Filesystem\\FileNotFoundException: File does not exist at path exports/orders-2026-12.csv",
        "App\\Console\\Commands\\ExportOrders::handle",
        "laravel-queue-job",
        "error",
        "resolved",
        12,
        0,
        10,
    ),
    (
        "Cache store [redis] is not defined.",
        "Illuminate\\Cache\\CacheManager::resolve",
        "php-message",
        "fatal",
        "resolved",
        4,
        0,
        11,
    ),
    (
        "Low disk space on worker-2: 512 MB free",
        "health.disk",
        "php-message",
        "info",
        "muted",
        820,
        0,
        14,
    ),
    (
        "Deprecated: strftime() is deprecated",
        "App\\Support\\Dates::legacy",
        "php-message",
        "debug",
        "muted",
        5032,
        0,
        14,
    ),
    (
        "Illuminate\\Validation\\ValidationException: The email field must be a valid email address.",
        "POST /newsletter",
        "laravel-request",
        "info",
        "resolved",
        77,
        70,
        7,
    ),
    (
        "RedisException: read error on connection to 10.0.0.12:6379",
        "Illuminate\\Redis\\Connections\\PhpRedisConnection::command",
        "laravel-queue-job",
        "fatal",
        "unresolved",
        6,
        0,
        5,
    ),
];

const CHECKOUT: [IssueSpec; 14] = [
    (
        "TypeError: Cannot read properties of undefined (reading 'total')",
        "app/checkout.js in Checkout.pay",
        "vue-error",
        "error",
        "unresolved",
        731,
        402,
        9,
    ),
    (
        "UnhandledRejection: Request failed with status code 502",
        "src/api/client.ts in request",
        "node-rejection",
        "error",
        "unresolved",
        158,
        97,
        3,
    ),
    (
        "ChunkLoadError: Loading chunk 412 failed.",
        "webpack/runtime in jsonp",
        "vue-error",
        "warning",
        "unresolved",
        2290,
        1544,
        12,
    ),
    (
        "ReferenceError: dataLayer is not defined",
        "src/analytics.ts in track",
        "browser-error",
        "error",
        "unresolved",
        45,
        39,
        2,
    ),
    (
        "RefundError: The refund is larger than the payment.",
        "shop.refunds in issue_refund",
        "python-exception-group",
        "error",
        "unresolved",
        21,
        6,
        6,
    ),
    (
        "KeyError: 'currency'",
        "shop.prices in convert",
        "python-chain",
        "error",
        "unresolved",
        88,
        33,
        4,
    ),
    (
        "SecurityError: Failed to read the 'localStorage' property from 'Window'",
        "src/store/cart.ts in load",
        "vue-error",
        "warning",
        "unresolved",
        66,
        61,
        11,
    ),
    (
        "AbortError: The user aborted a request.",
        "src/api/client.ts in request",
        "node-rejection",
        "info",
        "muted",
        4410,
        2210,
        13,
    ),
    (
        "Vue warn: Invalid prop: type check failed for prop \"amount\"",
        "src/components/Price.vue",
        "vue-error",
        "warning",
        "resolved",
        312,
        140,
        10,
    ),
    (
        "Payment widget did not load in 10 seconds",
        "checkout.widget",
        "browser-message",
        "warning",
        "unresolved",
        19,
        17,
        1,
    ),
    (
        "NetworkError when attempting to fetch resource.",
        "src/api/client.ts in request",
        "vue-error",
        "error",
        "resolved",
        140,
        120,
        9,
    ),
    (
        "RangeError: Maximum call stack size exceeded",
        "src/utils/deepClone.ts in clone",
        "vue-error",
        "fatal",
        "unresolved",
        3,
        2,
        0,
    ),
    (
        "TypeError: Failed to fetch dynamically imported module",
        "src/router.ts in lazy",
        "browser-error",
        "error",
        "unresolved",
        52,
        48,
        5,
    ),
    (
        "ValueError: invalid literal for int() with base 10: 'abc'",
        "shop.orders in parse_quantity",
        "python-chain",
        "error",
        "resolved",
        14,
        5,
        8,
    ),
];

/// The result of a seed.
pub struct Seeded {
    pub organization_id: OrganizationId,
    pub owner: User,
    pub owner_created: bool,
    pub projects: u64,
    pub issues: u64,
    pub events: u64,
}

/// The state of one issue that its rows share.
struct IssueTimes<'a> {
    id: IssueId,
    index: i64,
    status: &'a str,
    first_seen: i64,
    last_seen: i64,
    resolved_at: Option<i64>,
    resolved_in_release: Option<&'a str>,
    muted_until: Option<i64>,
    regression: bool,
    first_release: &'a str,
    last_release: &'a str,
}

/// Seeds the demo organization. An existing user with the email becomes its owner.
pub async fn seed(email: &str, password: &str) -> laravel::Result<Seeded> {
    // The login form makes the email lowercase, and the database compares the exact text.
    let email = email.to_lowercase();
    let password = password.to_owned();

    transaction::write(async move |_| Box::pin(seed_rows(&email, &password)).await).await
}

async fn seed_rows(email: &str, password: &str) -> laravel::Result<Seeded> {
    let now = start_of_minute(laravel::now().timestamp().as_second());
    let (owner, owner_created) = user(email, "Ana Example", password).await?;
    let organization = create!(Organization {
        name: "Example Inc",
        slug: ORGANIZATION_SLUG,
    })
    .await?;
    member(organization.id, owner.id, Role::Owner).await?;

    let mut team = vec![owner.clone()];

    for (name, address, role) in [
        ("Ben Example", "ben@example.com", Role::Admin),
        ("Cleo Example", "cleo@example.com", Role::Member),
    ] {
        let (user, _) = user(address, name, &random_alphanumeric(32)?).await?;
        member(organization.id, user.id, role).await?;
        team.push(user);
    }

    create!(OrganizationInvitation {
        organization_id: organization.id,
        email: "dev@example.com",
        role: Role::Member,
        token_hash: OrganizationInvitation::hash_token(&OrganizationInvitation::new_token()),
        invited_by_user_id: Some(owner.id),
        expires_at: timestamp(now + 5 * DAY),
    })
    .await?;

    let email_channel = channel(
        organization.id,
        "email",
        "On-call email",
        json!({ "address": "oncall@example.com" }),
    )
    .await?;
    let slack = channel(
        organization.id,
        "slack",
        "#errors on Slack",
        json!({ "url": "https://hooks.slack.com/services/T0000/B0000/example" }),
    )
    .await?;
    let secret = format!("whsec_{}", random_alphanumeric(40)?);
    let webhook = channel(
        organization.id,
        "webhook",
        "Incident bot",
        json!({ "url": "https://hooks.example.com/mothtrap", "secret": secret }),
    )
    .await?;

    let mut seeded = Seeded {
        organization_id: organization.id,
        owner,
        owner_created,
        projects: 0,
        issues: 0,
        events: 0,
    };
    let mut random = Random::new();

    for (name, platform, issues) in [
        ("Storefront", "laravel", &STOREFRONT[..]),
        ("Checkout web", "vue", &CHECKOUT[..]),
    ] {
        let project = project(&organization, name, platform, now).await?;
        rules(project.id, (email_channel, slack, webhook)).await?;

        for (index, spec) in issues.iter().enumerate() {
            seeded.events += issue(&project, spec, index as i64, now, &team, &mut random).await?;
            seeded.issues += 1;
        }

        seeded.projects += 1;
    }

    Ok(seeded)
}

/// The user with the email, or a new user with a verified email.
async fn user(email: &str, name: &str, password: &str) -> laravel::Result<(User, bool)> {
    if let Some(mut user) = User::query().filter(User::email.eq(email)).first().await? {
        if user.email_verified_at.is_none() {
            laravel::model::update!(user {
                email_verified_at: laravel::now()
            })
            .await?;
        }

        return Ok((user, false));
    }

    let user = create!(User {
        name: name,
        email: email,
        password: Password::from(password),
        email_verified_at: laravel::now(),
    })
    .await?;

    Ok((user, true))
}

async fn member(organization_id: OrganizationId, user_id: UserId, role: Role) -> laravel::Result<()> {
    create!(OrganizationUser {
        organization_id,
        user_id,
        role,
    })
    .await?;

    Ok(())
}

/// A channel with its config, encrypted as the dashboard saves it. The demo URLs never receive a
/// message, because no rule fires for the seeded issues.
async fn channel(organization_id: OrganizationId, kind: &str, name: &str, config: Value) -> laravel::Result<i64> {
    let channel = create!(NotificationChannel {
        organization_id,
        channel_type: kind,
        name: name,
        config: config,
        is_active: true,
    })
    .await?;

    Ok(channel.id)
}

async fn project(organization: &Organization, name: &str, platform: &str, now: i64) -> laravel::Result<Project> {
    let slug = name.ascii().slug();
    let project = create!(Project {
        organization_id: organization.id,
        name: name,
        slug: slug,
        platform: Some(platform.to_owned()),
    })
    .await?;

    create_mothtrap_keys(project.id).await?;

    for (index, version) in RELEASES.iter().enumerate() {
        let created = timestamp(now - (14 - index as i64 * 4) * DAY);

        create!(Release {
            project_id: project.id,
            version: *version,
            created_at: created,
            updated_at: created,
        })
        .await?;
    }

    for environment in ["production", "staging"] {
        create!(Environment {
            project_id: project.id,
            name: environment,
        })
        .await?;
    }

    Ok(project)
}

async fn rules(project_id: ProjectId, (email, slack, webhook): (i64, i64, i64)) -> laravel::Result<()> {
    let rule = |name: &str, trigger: SignalKind, channel_ids: Vec<i64>| RuleValues {
        name: name.to_owned(),
        trigger,
        threshold_count: None,
        threshold_window_minutes: None,
        environment: None,
        min_level: None,
        cooldown_minutes: 60,
        is_active: true,
        channel_ids,
    };

    create_alert_rule(
        project_id,
        RuleValues {
            environment: Some("production".to_owned()),
            ..rule("New issues in production", SignalKind::NewIssue, vec![email, slack])
        },
    )
    .await?;
    create_alert_rule(
        project_id,
        rule("Regressions", SignalKind::Regression, vec![slack, webhook]),
    )
    .await?;
    create_alert_rule(
        project_id,
        RuleValues {
            threshold_count: Some(500),
            threshold_window_minutes: Some(60),
            min_level: Some(Level::Error),
            cooldown_minutes: 120,
            ..rule("Spikes", SignalKind::Threshold, vec![webhook])
        },
    )
    .await?;

    Ok(())
}

/// One issue with its hourly counts, at most 12 stored events, their tags, the filter pairs and
/// the activity. Returns the count of stored events.
async fn issue(
    project: &Project,
    spec: &IssueSpec,
    index: i64,
    now: i64,
    team: &[User],
    random: &mut Random,
) -> laravel::Result<u64> {
    let &(title, culprit, _, level, status, times_seen, users_seen, first_days_ago) = spec;
    let first_seen = now - first_days_ago * DAY - ((index * 7) % 23) * HOUR - ((index * 13) % 59) * MINUTE;
    let last_seen = if status == "resolved" {
        first_seen + (first_days_ago / 2).max(0) * DAY
    } else {
        // The first issue has an event now, and each next issue is a bit older.
        now - index * index * MINUTE
    }
    .max(first_seen);
    let first_release = RELEASES[((14 - first_days_ago) / 4).clamp(0, 3) as usize];
    let last_release = if status == "resolved" {
        first_release
    } else {
        RELEASES[3]
    };
    let regression = status == "unresolved" && matches!(index, 1 | 4);
    let resolved_at = (status == "resolved").then_some(last_seen + HOUR);
    let resolved_in_release = (status == "resolved" && index % 2 == 0).then_some("2026.12.1");
    let muted_until = (status == "muted" && index % 2 == 0).then_some(now + 3 * DAY);
    let assignee = (index % 3 == 0).then(|| &team[(index / 3) as usize % team.len()]);
    let platform = if project.platform.as_deref() == Some("vue") {
        "javascript"
    } else {
        "php"
    };

    let id = db::table("issues")
        .insert_get_id(
            values! {
                project_id: project.id,
                fingerprint: hex::encode(Sha256::digest(format!("{}|{title}", project.id).as_bytes())),
                secondary_hash: hex::encode(Sha256::digest(culprit.as_bytes())),
                grouping_version: Version::CURRENT.number(),
                title: title,
                culprit: culprit,
                level: level,
                platform: platform,
                status: status,
                is_regression: regression,
                regressed_at: regression.then(|| at(now - (5 + index) * HOUR)),
                resolved_at: resolved_at.map(at),
                resolved_in_release: resolved_in_release,
                muted_until: muted_until.map(at),
                assigned_user_id: assignee.map(|user| user.id),
                first_seen: at(first_seen),
                last_seen: at(last_seen),
                times_seen: times_seen,
                users_seen: users_seen,
                first_release: first_release,
                last_release: last_release,
                created_at: at(first_seen),
                updated_at: at(last_seen),
            },
            "id",
        )
        .await?;
    let times = IssueTimes {
        id: IssueId::new(id),
        index,
        status,
        first_seen,
        last_seen,
        resolved_at,
        resolved_in_release,
        muted_until,
        regression,
        first_release,
        last_release,
    };

    hourly_counts(project.id, &times, times_seen, random).await?;
    let stored = events(project, spec, &times, now).await?;
    activity(&times, team, assignee, now).await?;

    Ok(stored)
}

/// The hourly counts spread the events between the first and the last time, with more events
/// near the end. The first and the last hour have an event, so the chart ends at "Last seen".
async fn hourly_counts(
    project_id: ProjectId,
    times: &IssueTimes<'_>,
    times_seen: i64,
    random: &mut Random,
) -> laravel::Result<()> {
    let span = (times.last_seen - times.first_seen) as f64;
    let mut buckets: BTreeMap<i64, i32> = BTreeMap::new();

    for n in 0..times_seen {
        let age = match n {
            0 => 0.0,
            1 => 1.0,
            _ => random.next().powf(2.2),
        };
        let hour = start_of_hour(times.last_seen - (span * age) as i64);
        *buckets.entry(hour).or_default() += 1;
    }

    for (hour, count) in buckets {
        db::table("issue_hourly_counts")
            .insert(values! { issue_id: times.id, project_id: project_id, hour: at(hour), count: count })
            .await?;
    }

    Ok(())
}

async fn events(project: &Project, spec: &IssueSpec, times: &IssueTimes<'_>, now: i64) -> laravel::Result<u64> {
    let &(title, _, name, level, _, times_seen, _, _) = spec;
    let templates: Value = serde_json::from_str(EVENT_TEMPLATES)?;
    let template = templates
        .get(name)
        .ok_or_else(|| laravel::Error::msg(format!("The demo has no event template {name}.")))?;
    let stored = times_seen.min(12);
    let span = ((times.last_seen - times.first_seen) / MINUTE).max(1);
    let mut environments: Vec<&str> = Vec::new();
    let mut clients: BTreeSet<(&str, String)> = BTreeSet::new();
    let mut releases: Vec<String> = vec![times.first_release.to_owned(), times.last_release.to_owned()];
    let mut terms: BTreeSet<(String, String)> = BTreeSet::new();

    for n in 0..stored {
        let time = if n == stored - 1 {
            times.last_seen
        } else {
            times.first_seen + (span as f64 * (n as f64 / (stored - 1).max(1) as f64)) as i64 * MINUTE
        };
        let environment = if n % 4 == 3 { "staging" } else { "production" };
        let release = RELEASES[(3 - ((now - time) / DAY) / 4).clamp(0, 3) as usize];
        let event_id = laravel::str::uuid();
        let normalized = normalized(template, &event_id, time)?;
        let payload = payload(&normalized, title, level, &event_id, time, environment, release, n);
        let user_id = payload["user"]["id"].as_str().map(str::to_owned);
        let platform = payload["platform"].as_str().map(str::to_owned);
        let size = event_payload::json(&payload).len() as i32;
        let is_tag = |key: &str| payload["tags"].get(key).is_some();
        let client = payload.as_object().map(event_payload::client).unwrap_or_default();
        let client = ClientNames::new(client, is_tag);
        let event_row = db::table("events")
            .insert_get_id(
                values! {
                    project_id: project.id,
                    issue_id: times.id,
                    event_id: event_id,
                    received_at: at(time),
                    occurred_at: at(time),
                    environment: environment,
                    release: release,
                    level: level,
                    platform: platform,
                    user_id: user_id,
                    payload: event_payload::encode(&payload),
                    payload_size: size,
                    browser: client.browser.clone(),
                    os: client.os.clone(),
                    device: client.device.clone(),
                },
                "id",
            )
            .await?;

        let mut tags: BTreeMap<String, String> = payload["tags"]
            .as_object()
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            value.as_str().map_or_else(|| value.to_string(), str::to_owned),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        tags.insert("environment".into(), environment.into());
        tags.insert("release".into(), release.into());
        tags.entry("server_name".into()).or_insert_with(|| {
            payload["server_name"]
                .as_str()
                .map_or_else(|| format!("web-{}", n % 3 + 1), str::to_owned)
        });

        let text = |of: &str, key: &str| payload[of][key].as_str();
        let users = UserValues::new(text("user", "id"), text("user", "username"), text("user", "email"));
        terms.extend(
            users
                .key
                .into_iter()
                .chain(users.others)
                .map(|value| (USER.to_owned(), value)),
        );
        terms.extend(
            text("request", "url")
                .and_then(search::path)
                .map(|path| (PATH.to_owned(), path)),
        );

        for (key, value) in tags {
            terms.insert((format!("{TAG_PREFIX}{key}"), value.clone()));
            db::table("event_tags")
                .insert(values! {
                    event_id: event_row,
                    project_id: project.id,
                    issue_id: times.id,
                    key: key,
                    value: value,
                })
                .await?;
        }

        clients.extend(client.values().map(|(key, value)| (key, value.to_owned())));

        if !environments.contains(&environment) {
            environments.push(environment);
        }

        releases.push(release.to_owned());
    }

    // The pairs of the issue filters, as the Rust ingest writes them.
    for environment in environments {
        db::table("issue_environments")
            .insert(values! { project_id: project.id, issue_id: times.id, environment: environment })
            .await?;
    }

    releases.sort();
    releases.dedup();

    for release in releases {
        db::table("issue_releases")
            .insert(values! { project_id: project.id, issue_id: times.id, release: release })
            .await?;
    }

    let last_seen_day = at(times.last_seen - times.last_seen.rem_euclid(DAY));

    // The values that the issue search finds, as the Rust ingest writes them.
    for (kind, value) in terms {
        db::table("issue_terms")
            .insert(values! {
                project_id: project.id,
                issue_id: times.id,
                kind: kind,
                value: value,
                last_seen_day: last_seen_day,
            })
            .await?;
    }

    for (key, value) in clients {
        db::table("issue_clients")
            .insert(values! {
                project_id: project.id,
                issue_id: times.id,
                key: key,
                value: value,
                last_seen_day: last_seen_day,
            })
            .await?;
    }

    Ok(stored as u64)
}

/// The stored payload of one template, as the ingest writes it for a batch of a Mothtrap SDK in a
/// project with the default PII rules. Its source is the source of the ingest: the protocol
/// `rustybar` and the endpoint `batch`.
fn normalized(template: &Value, event_id: &Uuid, time: i64) -> laravel::Result<Value> {
    let batch = Batch {
        sdk: template.get("sdk").cloned(),
        sent_at: None,
    };
    let received = Received {
        event_id: event_id.to_string(),
        received_at: chrono::DateTime::from_timestamp(time, 0).unwrap_or_default(),
        client_ip: None,
        user_agent: None,
        endpoint: Endpoint::Batch,
    };
    let event = mothtrap::normalize(&template["data"], &batch, &received)
        .map_err(|error| laravel::Error::msg(format!("A demo event template is not valid: {error}")))?;
    let event = Scrubber::defaults()
        .scrub(event)
        .map_err(|error| laravel::Error::msg(format!("The filter refused a demo event: {error}")))?;

    Ok(serde_json::to_value(event)?)
}

/// The stored payload with the time, the environment, the release and the error of the demo issue.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is one field of the demo event, and a struct for one caller adds nothing"
)]
fn payload(
    stored: &Value,
    title: &str,
    level: &str,
    event_id: &Uuid,
    time: i64,
    environment: &str,
    release: &str,
    n: i64,
) -> Value {
    let mut payload = stored.clone();
    let iso = |seconds: i64, millis: i64| {
        format!(
            "{}.{:06}Z",
            utc::iso(timestamp(seconds)).trim_end_matches('Z'),
            millis * 1000
        )
    };

    payload["event_id"] = json!(event_id.to_string());
    payload["timestamp"] = json!(iso(time, 0));
    payload["received_at"] = json!(iso(time, 120));
    payload["environment"] = json!(environment);
    payload["release"] = json!(release);
    payload["level"] = json!(level);

    let (kind, value) = match title.split_once(": ") {
        Some((kind, value)) => (Some(kind), value),
        None => (None, title),
    };
    let has_exceptions = payload["exception"]["values"]
        .as_array()
        .is_some_and(|values| !values.is_empty());

    if let (true, Some(kind)) = (has_exceptions, kind) {
        if let Some(last) = payload["exception"]["values"]
            .as_array_mut()
            .and_then(|values| values.last_mut())
        {
            last["type"] = json!(kind);
            last["value"] = json!(value);
        }
    } else if payload.get("message").is_some() {
        payload["message"] = json!({ "formatted": title });
    }

    if payload["user"].get("id").is_some() {
        payload["user"]["id"] = json!((40 + n % 7).to_string());
    }

    if let Some(breadcrumbs) = payload["breadcrumbs"].as_array_mut() {
        let count = breadcrumbs.len() as i64;

        for (index, breadcrumb) in breadcrumbs.iter_mut().enumerate() {
            let before = (count - index as i64) * 850;
            let millis = (1000 - before % 1000) % 1000;
            let seconds = time - (before + 999) / 1000;
            breadcrumb["timestamp"] = json!(iso(seconds, millis));
        }
    }

    payload
}

async fn activity(times: &IssueTimes<'_>, team: &[User], assignee: Option<&User>, now: i64) -> laravel::Result<()> {
    let back = |hours: i64| (times.last_seen - hours * HOUR).max(times.first_seen);
    let mut rows: Vec<(Option<UserId>, &str, Option<Value>, i64)> = Vec::new();

    if let Some(assignee) = assignee {
        rows.push((
            Some(team[0].id),
            "assigned",
            Some(json!({ "assignee_id": assignee.id, "assignee_name": assignee.name })),
            back(20),
        ));
    }

    if times.index % 4 == 0 {
        let author = &team[times.index as usize % team.len()];
        let created = timestamp(back(6));

        create!(IssueComment {
            issue_id: times.id,
            user_id: Some(author.id),
            body: "The job retries three times. Check the queue worker logs on worker-1.",
            created_at: created,
            updated_at: created,
        })
        .await?;
    }

    match times.status {
        "resolved" => rows.push((
            Some(team[1].id),
            if times.resolved_in_release.is_some() {
                "resolved_in_release"
            } else {
                "resolved"
            },
            times.resolved_in_release.map(|release| json!({ "release": release })),
            times.resolved_at.unwrap_or(times.last_seen),
        )),
        "muted" => rows.push((
            Some(team[1].id),
            "muted",
            times
                .muted_until
                .map(|until| json!({ "until": utc::iso(timestamp(until)) })),
            back(2),
        )),
        _ => {}
    }

    if times.regression {
        rows.push((
            None,
            "regressed",
            Some(json!({ "release": times.last_release })),
            now - (5 + times.index) * HOUR,
        ));
    }

    for (user_id, kind, data, created) in rows {
        create!(IssueActivity {
            issue_id: times.id,
            user_id,
            activity_type: kind,
            data,
            created_at: timestamp(created),
        })
        .await?;
    }

    Ok(())
}

fn timestamp(seconds: i64) -> Timestamp {
    Timestamp::from_second(seconds).unwrap_or_else(|_| laravel::now().timestamp())
}

/// A time in the format of the ingest.
fn at(seconds: i64) -> civil::DateTime {
    utc::civil(timestamp(seconds))
}

fn start_of_minute(seconds: i64) -> i64 {
    seconds - seconds.rem_euclid(MINUTE)
}

fn start_of_hour(seconds: i64) -> i64 {
    seconds - seconds.rem_euclid(HOUR)
}

/// A small random source for the spread of the hourly counts. It needs no secret quality.
struct Random(u64);

impl Random {
    fn new() -> Self {
        let mut seed = [0_u8; 8];
        // The demo data needs no secret quality. When the random source fails, the seed stays 0,
        // and `| 1` below still gives a valid xorshift state.
        let _ = getrandom::fill(&mut seed);

        Self(u64::from_le_bytes(seed) | 1)
    }

    /// A number from 0 to 1.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;

        (self.0 >> 11) as f64 / (1_u64 << 53) as f64
    }
}
