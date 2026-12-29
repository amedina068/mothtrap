//! Two requests of one person at the same time: the change of an email and an old verification link,
//! and two first logins with single sign-on.
//!
//! The tests need two connections, so each write commits. On Postgres each test has its own schema in
//! the database of `TEST_DATABASE_URL`. On SQLite each test has its own file.

use std::path::PathBuf;
use std::time::Duration;

use app::actions::sso_login::{self, Entry, Person};
use app::mail::email_changed_mail::EmailChangedMail;
use app::models::{Organization, OrganizationInvitation, OrganizationUser, Role, User};
use laravel::auth::VerificationEmail;
use laravel::db::{self, AssertSqlSafe, Driver};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;

const ISSUER: &str = "https://id.example.com";

fn folder(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("target/testing/{name}-{}", std::process::id()))
}

/// The slow hash gives the other request the time to run.
fn email_link() -> Application {
    app_with_commits("mothtrap_email_link", &[])
}

fn email_form() -> Application {
    app_with_commits("mothtrap_email_form", &[("BCRYPT_ROUNDS", "12")])
}

fn first_login() -> Application {
    app_with_commits(
        "mothtrap_first_login",
        &[
            ("OIDC_ISSUER", ISSUER),
            ("OIDC_CLIENT_ID", "mothtrap"),
            ("OIDC_CLIENT_SECRET", "secret"),
        ],
    )
}

fn app_with_commits(name: &'static str, envs: &[(&str, &str)]) -> Application {
    let app = app::testing::configure_without_refresh().with_envs(envs.iter().copied());

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        return app
            .with_config(move |config, _| {
                let connections = &mut config.database.connections;
                if let Some(postgres) = connections.remove("pgsql") {
                    let postgres = postgres.initialize(AssertSqlSafe(format!("SET search_path TO {name}")));
                    connections.insert("pgsql".to_owned(), postgres);
                }
            })
            .create();
    }

    let _ = std::fs::remove_dir_all(folder(name));
    std::fs::create_dir_all(folder(name)).expect("make the database folder");
    let url = format!("sqlite://{}?mode=rwc", folder(name).join("database.sqlite").display());

    app.with_env("DB_CONNECTION", "sqlite")
        .with_env("DATABASE_URL", url.as_str())
        .create()
}

async fn migrate(app: &Application, schema: &str) -> laravel::Result<()> {
    let connection = db::default_connection()?;

    if connection.driver() == Driver::Postgres {
        for statement in [
            format!("DROP SCHEMA IF EXISTS {schema} CASCADE"),
            format!("CREATE SCHEMA {schema}"),
        ] {
            connection.query(AssertSqlSafe(statement)).statement().await?;
        }
        let current: Option<String> = connection
            .query("SELECT CAST(current_schema() AS TEXT)")
            .scalar()
            .await?;
        assert_eq!(
            current.as_deref(),
            Some(schema),
            "the test must not write to another schema"
        );
    }

    app.command("migrate --force").await.assert_successful();

    Ok(())
}

/// The path of the verification link in the mail to the user.
async fn verification_link(app: &Application, user: &User) -> String {
    let mail = mail::fake();
    app.post("/email/verification-notification").acting_as(user).await;
    let url = mail.queued::<VerificationEmail>()[0].mailable().url.clone();

    url.strip_prefix("http://localhost").unwrap_or(&url).to_owned()
}

#[laravel::test(app = email_link)]
async fn an_old_link_does_not_verify_an_email_that_changes_now(app: Application) -> laravel::Result<()> {
    migrate(&app, "mothtrap_email_link").await?;
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &user).await;

    // The change of the email is not committed, so the link still sees the old address.
    let mut change = db::begin().await?;
    change
        .query("UPDATE users SET email = 'victim@example.com'")
        .statement()
        .await?;
    let open = async { app.get(&link).acting_as(&user).await };
    let commit = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        change.commit().await
    };
    let (answer, committed) = tokio::join!(open, commit);
    committed?;

    answer.assert_status(403);
    let found = User::find_or_fail(user.id).await?;
    assert_eq!(found.email, "victim@example.com");
    assert_eq!(found.email_verified_at, None);

    Ok(())
}

/// The form loads the user before the link verifies the old address, and saves after it.
#[laravel::test(app = email_form)]
async fn a_new_email_is_never_verified_by_the_link_of_the_old_one(app: Application) -> laravel::Result<()> {
    migrate(&app, "mothtrap_email_form").await?;
    let user = User::factory().unverified().create().await?;
    let link = verification_link(&app, &user).await;
    let mail = mail::fake();

    let change = async {
        app.patch("/settings/profile")
            .acting_as(&user)
            .from("/settings/profile")
            .form([
                ("name", "Eve"),
                ("email", "victim@example.com"),
                ("password", "password"),
            ])
            .await
    };
    let open = async {
        tokio::time::sleep(Duration::from_millis(40)).await;
        app.get(&link).acting_as(&user).await
    };
    let (changed, _) = tokio::join!(change, open);

    changed.assert_valid(&[]);
    let found = User::find_or_fail(user.id).await?;
    assert_eq!(found.email, "victim@example.com");
    assert_eq!(found.email_verified_at, None);
    // The notice goes to the old address.
    mail.assert_queued_where::<EmailChangedMail>(|notice| {
        notice.has_to(&user.email) && notice.mailable().new_email == "victim@example.com"
    });

    Ok(())
}

/// The first tab accepts the invitation while the second tab waits for its lock.
#[laravel::test(app = first_login)]
async fn two_first_logins_with_an_invitation_both_work(app: Application) -> laravel::Result<()> {
    migrate(&app, "mothtrap_first_login").await?;
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;

    for number in 0..8 {
        let email = format!("person-{number}@example.com");
        create!(OrganizationInvitation {
            organization_id: organization.id,
            email: &email,
            role: Role::Admin,
            token_hash: OrganizationInvitation::hash_token(&email),
            expires_at: laravel::now().plus(7.days()),
        })
        .await?;
        let person = Person {
            issuer: ISSUER.to_owned(),
            subject: email.clone(),
            email: Some(email.clone()),
            name: None,
        };

        let (first, second) = tokio::join!(sso_login::enter(&person, None), sso_login::enter(&person, None));

        let mut ids = Vec::new();
        for entry in [first?, second?] {
            match entry {
                Entry::User(user) | Entry::Joined(user, _) => ids.push(user.id),
                Entry::Refused(failure) => panic!("{email}: {failure:?}"),
            }
        }
        assert_eq!(ids[0], ids[1]);
        assert_eq!(
            OrganizationUser::role_of(organization.id, ids[0]).await?,
            Some(Role::Admin)
        );
    }

    Ok(())
}
