//! The hidden commands of the Playwright e2e suite. `playwright.config.ts` runs them before it
//! starts each app server.
//!
//! - `e2e:seed` deletes every table, runs the migrations, seeds the demo data and the e2e records,
//!   and writes `tests/e2e/.state/fixtures.json` for `tests/e2e/fixtures.ts`.
//! - `e2e:first-run fresh` makes the empty database of the first-run journey and writes the setup
//!   URL to `tests/e2e/.state/first-run.json`.
//! - `e2e:first-run event <project id>` writes the first event of a project, as the ingest does.
//!
//! Each command refuses to run without `MOTHTRAP_E2E=1`, and on a database whose name does not
//! contain `e2e`, so it cannot delete a development database.

use std::path::PathBuf;

use ingest_core::grouping::Version;
use laravel::cache;
use laravel::config::database::Source;
use laravel::console::{Console, command};
use laravel::db::{self, Driver, values};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::console::{demo_data, e2e_github};
use crate::models::{Issue, IssueId, IssueStatus, Organization, OrganizationUser, Project, ProjectId, Role, User};
use crate::services::{instance_setup, login_link, two_factor};
use crate::support::{event_payload, utc};

/// The password of each e2e user.
const PASSWORD: &str = "e2e-password-example";

/// Well-known base32 example secrets, one for each two-factor user. A login uses up the code of
/// the current window for that user, so the two users need different secrets.
const TWO_FACTOR_SECRETS: [&str; 2] = ["JBSWY3DPEHPK3PXP", "GEZDGNBVGY3TQOJQ"];

/// The login links and the reset tokens work for the whole run of the suite.
const LINK_MINUTES: i64 = 180;

/// Delete every table and seed the database of the e2e suite.
#[command("e2e:seed", hide = true)]
pub async fn seed(console: &mut Console) -> laravel::Result<()> {
    guard().await?;
    migrate_fresh()?;

    let demo = demo_data::seed("ana@example.com", PASSWORD).await?;
    let organization = Organization::find(demo.organization_id)
        .await?
        .ok_or_else(|| laravel::Error::msg("The demo seed made no organization."))?;
    let fixtures = e2e_records(&organization, &demo.owner).await?;
    let state = state_dir()?;

    std::fs::write(
        state.join("fixtures.json"),
        serde_json::to_string_pretty(&fixtures)? + "\n",
    )?;
    console.line("Seeded the e2e database.");

    Ok(())
}

/// Make the empty database of the first-run journey, or write the first event of a project.
#[command("e2e:first-run", hide = true)]
pub async fn first_run(
    /// `fresh` or `event`.
    action: String,
    /// The project of `event`.
    project: Option<i64>,
    console: &mut Console,
) -> laravel::Result<()> {
    guard().await?;

    match (action.as_str(), project) {
        ("fresh", _) => {
            migrate_fresh()?;
            let state = state_dir()?;
            let body = json!({ "setup_url": instance_setup::url()? }).to_string() + "\n";

            std::fs::write(state.join("first-run.json"), body)?;
            console.line("Made the first-run database.");
        }
        ("event", Some(project_id)) => {
            let project = Project::find(ProjectId::new(project_id))
                .await?
                .ok_or_else(|| laravel::Error::msg(format!("The project {project_id} does not exist.")))?;

            first_event(&project).await?;
            console.line(format!("Wrote the first event of project {project_id}."));
        }
        _ => {
            return Err(laravel::Error::msg(
                "Usage: e2e:first-run fresh | e2e:first-run event <project id>",
            ));
        }
    }

    Ok(())
}

/// Stops the command unless `MOTHTRAP_E2E=1` and the database name contains `e2e`.
async fn guard() -> laravel::Result<()> {
    if std::env::var("MOTHTRAP_E2E").as_deref() != Ok("1") {
        return Err(laravel::Error::msg(
            "Set MOTHTRAP_E2E=1 to use the e2e database. This command deletes every table.",
        ));
    }

    let database = database_name().await?;
    let file_name = database.rsplit(['/', '\\']).next().unwrap_or(&database);

    if !file_name.contains("e2e") {
        return Err(laravel::Error::msg(format!(
            "The e2e command stopped: the database \"{database}\" is not an e2e database. Its name must contain \"e2e\".",
        )));
    }

    Ok(())
}

/// The name of the database that the app really uses.
///
/// A Postgres database that does not exist yet has no name to read. Then the name comes from the
/// resolved connection config, that is `DATABASE_URL` or `DB_DATABASE`. `migrate:fresh` creates
/// the database. Any other error stops the command, so a connection problem cannot hide the real
/// database behind a name from the environment.
async fn database_name() -> laravel::Result<String> {
    let connection = db::default_connection()?;
    let driver = connection.driver();
    let sql = match driver {
        Driver::Postgres => db::query!("SELECT current_database()"),
        _ => db::query!("SELECT file FROM pragma_database_list WHERE name = 'main'"),
    };

    match sql.select_as::<String>().await {
        Ok(names) => Ok(names.into_iter().next().unwrap_or_default()),
        Err(error) if driver == Driver::Postgres => {
            let sqlstate = error
                .downcast_ref::<db::DatabaseError>()
                .and_then(db::DatabaseError::as_server_error)
                .and_then(|server| server.code.clone());

            name_of_missing_database(sqlstate.as_deref(), &connection.configuration().source).ok_or(error)
        }
        Err(error) => Err(error),
    }
}

/// The Postgres SQLSTATE `invalid_catalog_name`: the database does not exist.
const MISSING_DATABASE: &str = "3D000";

/// The configured database name when the Postgres error says that the database does not exist.
/// `None` for every other error, and when the config names no database.
fn name_of_missing_database(sqlstate: Option<&str>, source: &Source) -> Option<String> {
    if sqlstate != Some(MISSING_DATABASE) {
        return None;
    }

    configured_database(source)
}

/// The database name of a Postgres connection config: the path of the URL, or the typed option.
fn configured_database(source: &Source) -> Option<String> {
    match source {
        Source::Url(url) => url::Url::parse(url)
            .ok()?
            .path_segments()?
            .next()
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        Source::Postgres(options) => options.database.clone(),
        _ => None,
    }
}

/// Runs `migrate:fresh --force` in a child process of this binary, with the same environment.
fn migrate_fresh() -> laravel::Result<()> {
    let output = std::process::Command::new(std::env::current_exe()?)
        .args(["migrate:fresh", "--force"])
        .output()?;

    if !output.status.success() {
        return Err(laravel::Error::msg(format!(
            "migrate:fresh failed with {}: {}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        )));
    }

    Ok(())
}

/// The folder of the state files. The server of the single sign-on tests has its own seed, so it
/// sets `MOTHTRAP_E2E_STATE_DIR`.
fn state_dir() -> laravel::Result<PathBuf> {
    let state = std::env::var_os("MOTHTRAP_E2E_STATE_DIR").map_or_else(
        || laravel::config().app.base_path.join("tests/e2e/.state"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&state)?;

    Ok(state)
}

#[derive(Serialize)]
struct E2eUser {
    email: String,
    name: String,
}

impl From<&User> for E2eUser {
    fn from(user: &User) -> Self {
        Self {
            email: user.email.clone(),
            name: user.name.clone(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TwoFactorUser {
    email: String,
    name: String,
    secret: &'static str,
    login_link: String,
}

#[derive(Serialize)]
struct ResetUser {
    email: String,
    name: String,
    token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Users {
    owner: E2eUser,
    member: E2eUser,
    two_factor: Vec<TwoFactorUser>,
    no_projects: E2eUser,
    instance_owner: E2eUser,
    resets: Vec<ResetUser>,
    unverified: E2eUser,
}

#[derive(Serialize)]
struct ProjectRow {
    id: ProjectId,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Issues {
    muted: IssueId,
    javascript_url: IssueId,
    system_frames: IssueId,
}

/// The shape of `tests/e2e/.state/fixtures.json` (the `E2eFixtures` type of `fixtures.ts`).
#[derive(Serialize)]
struct Fixtures {
    password: &'static str,
    users: Users,
    projects: Vec<ProjectRow>,
    issues: Issues,
    github: e2e_github::GithubFixtures,
}

/// The records that the demo does not have, as `tests/e2e/seed.php` added them.
async fn e2e_records(organization: &Organization, owner: &User) -> laravel::Result<Fixtures> {
    let now = laravel::now().timestamp();
    let storefront = project_named(organization, "Storefront").await?;

    // The demo member has a random password. The suite logs in with a known one.
    let mut member = User::query()
        .filter(User::email.eq("cleo@example.com"))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("The demo has no member cleo@example.com."))?;
    update!(member { password: PASSWORD }).await?;

    // A user whose organization has no project: the empty state of Projects.
    let no_projects = verified_user("Noa Example", "noa@example.com", now).await?;
    let empty_organization = create!(Organization {
        name: "Empty Example",
        slug: "example-empty",
    })
    .await?;
    join(&empty_organization, &no_projects, Role::Owner).await?;

    // The instance owner, in an organization with one project and no GitHub installation: the start
    // of the GitHub setup. The other organizations do not change.
    let mut instance_owner = verified_user("Ivo Example", "ivo@example.com", now).await?;
    update!(instance_owner { is_owner: true }).await?;
    let setup_organization = create!(Organization {
        name: "Setup Example",
        slug: "example-setup",
    })
    .await?;
    join(&setup_organization, &instance_owner, Role::Owner).await?;
    create!(Project {
        organization_id: setup_organization.id,
        name: "Checkout",
        slug: "checkout",
    })
    .await?;

    // Users with two-factor authentication on. A login uses up the code of the current window,
    // so a test retry takes the second user. The second user is in the empty organization, so the
    // member lists of Example Inc do not change.
    let mut two_factor_users = Vec::new();
    let teams = [
        ("Tia Example", "tia@example.com", organization),
        ("Tom Example", "tom@example.com", &empty_organization),
    ];

    for ((name, email, team), secret) in teams.into_iter().zip(TWO_FACTOR_SECRETS) {
        let codes = ["e2e-recovery-code-1".to_owned(), "e2e-recovery-code-2".to_owned()];
        let user = create!(User {
            name,
            email,
            password: PASSWORD,
            email_verified_at: now,
            two_factor_secret: Some(two_factor::encrypt(secret)?),
            two_factor_recovery_codes: Some(two_factor::encrypt_recovery_codes(&codes)?),
            two_factor_confirmed_at: now,
        })
        .await?;
        join(team, &user, Role::Member).await?;

        two_factor_users.push(TwoFactorUser {
            email: user.email.clone(),
            name: user.name.clone(),
            secret,
            login_link: login_path(&user).await?,
        });
    }

    // Users with a password reset token: the status message of the login page. A reset uses up
    // the token, so a test retry takes the second user.
    let mut resets = Vec::new();

    for (name, email) in [("Rae Example", "rae@example.com"), ("Ray Example", "ray@example.com")] {
        let user = verified_user(name, email, now).await?;

        resets.push(ResetUser {
            email: user.email.clone(),
            name: user.name.clone(),
            token: reset_token(&user).await?,
        });
    }

    // A user who did not verify the email address: the verify email page.
    let unverified = create!(User {
        name: "Uma Example",
        email: "uma@example.com",
        password: PASSWORD,
        email_verified_at: None::<Timestamp>,
    })
    .await?;

    let javascript_url = issue_with_event(
        &storefront,
        "LinkError: event with a javascript URL",
        json!({
            "message": { "formatted": "LinkError: event with a javascript URL" },
            "request": {
                "url": "javascript:alert(1)",
                "method": "GET",
                "headers": { "Referer": "javascript:alert(2)" },
            },
        }),
    )
    .await?;

    let mut frames: Vec<Value> = (1..=12)
        .map(|n| {
            json!({
                "filename": format!("vendor/example/framework/src/Layer{n}.php"),
                "function": format!("handle{n}"),
                "lineno": 10 + n,
                "in_app": false,
            })
        })
        .collect();
    frames.push(json!({
        "filename": "app/Http/Controllers/CheckoutController.php",
        "function": "store",
        "lineno": 42,
        "in_app": true,
    }));

    let system_frames = issue_with_event(
        &storefront,
        "RuntimeException: trace with 12 system frames",
        json!({
            "exception": { "values": [{
                "type": "RuntimeException",
                "value": "trace with 12 system frames",
                "stacktrace": { "frames": frames },
            }] },
        }),
    )
    .await?;

    // The demo has 4 releases for each project. 22 more releases with no events give the releases
    // page of "Checkout web" a second page (25 rows on each page).
    let checkout = project_named(organization, "Checkout web").await?;

    for n in 2..=23_i64 {
        let created = utc::civil(Timestamp::from_second(now.as_second() - (24 - n) * 3600)?);

        db::table("releases")
            .insert(values! {
                project_id: checkout.id,
                version: format!("2026.12.{n}"),
                created_at: created,
                updated_at: created,
            })
            .await?;
    }

    let github = e2e_github::seed(organization, owner, &storefront).await?;

    let muted = Issue::query()
        .filter(Issue::project_id.eq(storefront.id) & Issue::status.eq(IssueStatus::Muted))
        .order_by(Issue::id)
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("The demo has no muted Storefront issue."))?;

    let projects = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::name)
        .get()
        .await?
        .into_iter()
        .map(|project| ProjectRow {
            id: project.id,
            name: project.name,
        })
        .collect();

    Ok(Fixtures {
        password: PASSWORD,
        users: Users {
            owner: owner.into(),
            member: (&member).into(),
            two_factor: two_factor_users,
            no_projects: (&no_projects).into(),
            instance_owner: (&instance_owner).into(),
            resets,
            unverified: (&unverified).into(),
        },
        projects,
        issues: Issues {
            muted: muted.id,
            javascript_url,
            system_frames,
        },
        github,
    })
}

async fn project_named(organization: &Organization, name: &str) -> laravel::Result<Project> {
    Project::query()
        .filter(Project::organization_id.eq(organization.id) & Project::name.eq(name))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg(format!("The demo has no project {name}.")))
}

async fn verified_user(name: &str, email: &str, now: Timestamp) -> laravel::Result<User> {
    create!(User {
        name,
        email,
        password: PASSWORD,
        email_verified_at: now,
    })
    .await
}

async fn join(organization: &Organization, user: &User, role: Role) -> laravel::Result<()> {
    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok(())
}

/// A one-time login link as a path and a query. The e2e server can run on a different host than
/// `APP_URL` of this command.
async fn login_path(user: &User) -> laravel::Result<String> {
    let link = url::Url::parse(&login_link::create_for(user, LINK_MINUTES).await?)?;

    Ok(format!("{}?{}", link.path(), link.query().unwrap_or_default()))
}

/// The cache entry of a password reset token, in the form of the framework `Passwords` broker.
#[derive(Serialize)]
struct ResetEntry {
    /// The HMAC-SHA256 of `"{token}\n{email}"` with the app key, in hex.
    hash: String,
    /// When the token was made, in milliseconds since the Unix epoch.
    created: u128,
}

/// A password reset token for the user, as `Passwords::send_reset_link` stores it: the cache key
/// `password_reset:web:{id}` holds the keyed hash of the token and the email. The broker has no
/// API outside a request, so the seed writes the entry itself.
pub async fn reset_token(user: &User) -> laravel::Result<String> {
    let token = two_factor::random_alphanumeric(43)?;
    let encrypter = laravel::crypt::Encrypter::from_config(&laravel::config().app)?;
    let entry = ResetEntry {
        hash: crate::support::crypto::hmac_sha256_hex(encrypter.key(), format!("{token}\n{}", user.email).as_bytes()),
        created: laravel::now().timestamp().as_millisecond() as u128,
    };

    cache::put(
        &format!("password_reset:web:{}", user.id),
        entry,
        LINK_MINUTES.minutes(),
    )
    .await?;

    Ok(token)
}

/// An issue with one PHP event of release `2026.12.1` in the project, as the ingest writes them. It
/// writes no filter pair, as `tests/e2e/seed.php` did.
async fn issue_with_event(project: &Project, title: &str, extra: Value) -> laravel::Result<IssueId> {
    issue_with_event_on(project, title, "php", "2026.12.1", extra).await
}

/// An issue with one event of the platform and the release in the project, and its environment and
/// release pairs.
pub(crate) async fn issue_with_event_on(
    project: &Project,
    title: &str,
    platform: &str,
    release: &str,
    extra: Value,
) -> laravel::Result<IssueId> {
    let now = utc::now();
    let event_id = laravel::str::uuid();
    let mut payload = json!({
        "event_id": event_id.to_string(),
        "timestamp": format!("{}.000000Z", now.strftime("%Y-%m-%dT%H:%M:%S")),
        "platform": platform,
        "level": "error",
        "environment": "production",
        "release": release,
    });

    if let (Some(payload), Value::Object(extra)) = (payload.as_object_mut(), extra) {
        payload.extend(extra);
    }

    let issue_id = db::table("issues")
        .insert_get_id(
            values! {
                project_id: project.id,
                fingerprint: ::hex::encode(Sha256::digest(format!("{}|{title}", project.id))),
                grouping_version: Version::CURRENT.number(),
                title: title,
                culprit: "e2e",
                level: "error",
                platform: platform,
                status: "unresolved",
                first_seen: now,
                last_seen: now,
                times_seen: 1,
                users_seen: 0,
                first_release: release,
                last_release: release,
                created_at: now,
                updated_at: now,
            },
            "id",
        )
        .await?;

    db::table("events")
        .insert(values! {
            project_id: project.id,
            issue_id: issue_id,
            event_id: event_id,
            received_at: now,
            occurred_at: now,
            environment: "production",
            release: release,
            level: "error",
            platform: platform,
            user_id: None::<String>,
            payload: event_payload::encode(&payload),
            payload_size: event_payload::json(&payload).len() as i64,
        })
        .await?;

    // The pairs of the issue filters, as the ingest writes them.
    db::table("issue_environments")
        .insert(values! { project_id: project.id, issue_id: issue_id, environment: "production" })
        .await?;
    db::table("issue_releases")
        .insert(values! { project_id: project.id, issue_id: issue_id, release: release })
        .await?;

    Ok(IssueId::new(issue_id))
}

/// The first event of a project. The title is the title of the PHP `IssueFactory`, which
/// `first-run.spec.ts` checks.
async fn first_event(project: &Project) -> laravel::Result<()> {
    issue_with_event(
        project,
        "RuntimeException: Invoice 1042 has no customer email.",
        json!({
            "exception": { "values": [{ "type": "RuntimeException", "value": "Invoice 1042 has no customer email." }] },
        }),
    )
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use laravel::config::database::{PostgresOptions, Source};

    use super::name_of_missing_database;

    fn url(text: &str) -> Source {
        Source::Url(text.to_owned())
    }

    #[test]
    fn a_missing_database_takes_the_name_from_the_url() {
        let source = url("postgres://app:secret@db:5432/mothtrap_e2e?sslmode=disable");

        assert_eq!(
            name_of_missing_database(Some("3D000"), &source),
            Some("mothtrap_e2e".to_owned())
        );
    }

    #[test]
    fn a_missing_database_takes_the_name_from_the_typed_options() {
        let source = Source::Postgres(PostgresOptions::new().database("mothtrap_e2e"));

        assert_eq!(
            name_of_missing_database(Some("3D000"), &source),
            Some("mothtrap_e2e".to_owned())
        );
    }

    #[test]
    fn other_errors_give_no_name() {
        let source = url("postgres://app:secret@db/mothtrap_e2e");

        assert_eq!(name_of_missing_database(Some("28P01"), &source), None);
        assert_eq!(name_of_missing_database(Some("57P03"), &source), None);
        assert_eq!(name_of_missing_database(None, &source), None);
    }

    #[test]
    fn a_url_without_a_database_gives_no_name() {
        assert_eq!(
            name_of_missing_database(Some("3D000"), &url("postgres://app:secret@db:5432")),
            None
        );
        assert_eq!(
            name_of_missing_database(Some("3D000"), &url("postgres://app:secret@db:5432/")),
            None
        );
    }

    #[test]
    fn the_url_wins_over_a_different_db_database() {
        // `apply_env` puts `DATABASE_URL` into the source, so `DB_DATABASE` never reaches it.
        let source = url("postgres://app:secret@db/production");

        assert_eq!(
            name_of_missing_database(Some("3D000"), &source),
            Some("production".to_owned())
        );
    }
}
