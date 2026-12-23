//! The GitHub App connection of slice G3 (`.council/github-integration/PLAN.md`, section 10):
//! the JWT, the installation tokens, the SSRF guard, the encrypted credentials, the `doctor`
//! check, the hosts of a repository link and `ExpandReleaseCommit`. Each GitHub call goes to the
//! fake client.

mod github_support;
mod support;

use app::integrations::github::client::{self, Auth, GithubError};
use app::integrations::github::guard;
use app::integrations::github::http::FakeAnswer;
use app::integrations::github::jwt;
use app::integrations::github::tokens::{self, InstallationTokens, Scope};
use app::jobs::expand_release_commit::{self, ExpandReleaseCommit};
use app::models::{GithubApp, GithubInstallation, Release, Role};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use github_support::*;
use laravel::db::{self, col, values};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use reqwest::Method;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};
use serde_json::Value;
use support::workspace;

const FULL_SHA: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";

#[test]
fn the_jwt_verifies_with_the_public_key_and_lives_nine_minutes() {
    let now = 1_797_000_000;
    let token = jwt::app_token("Iv23liTestClient", &private_key(), now).expect("the test key is readable");
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);

    let message = format!("{}.{}", parts[0], parts[1]);
    let signature = URL_SAFE_NO_PAD.decode(parts[2]).expect("base64url");
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, public_key())
        .verify(message.as_bytes(), &signature)
        .expect("the signature verifies with the public key of the test key pair");

    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
    let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(header, json!({ "alg": "RS256", "typ": "JWT" }));
    assert_eq!(claims["iss"], "Iv23liTestClient");
    assert_eq!(claims["iat"], now - 60);
    assert_eq!(claims["exp"], now + 9 * 60);

    // A changed claim does not verify.
    let forged = format!("{}.{}", parts[0], URL_SAFE_NO_PAD.encode(r#"{"iss":"other"}"#));
    assert!(
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, public_key())
            .verify(forged.as_bytes(), &signature)
            .is_err()
    );
}

#[laravel::test]
async fn the_credentials_are_encrypted_at_rest(_app: Application) -> laravel::Result<()> {
    let github = github_app().await?;

    let raw: String = db::table("github_apps")
        .filter(col("id").eq(github.id))
        .value("credentials")
        .await?
        .expect("the row exists");
    assert!(!raw.contains("PRIVATE KEY"), "the raw column holds the key");
    assert!(!raw.contains(WEBHOOK_SECRET));
    assert!(!raw.contains(CLIENT_SECRET));

    let read = GithubApp::find(github.id)
        .await?
        .expect("the row exists")
        .read_credentials();
    assert_eq!(
        read.expect("APP_KEY reads the credentials").webhook_secret,
        WEBHOOK_SECRET
    );
    assert!(!format!("{:?}", credentials()).contains(WEBHOOK_SECRET));

    // A value of another key cannot be read, and the row still loads.
    db::table("github_apps")
        .filter(col("id").eq(github.id))
        .update(values! { credentials: "eyJpdiI6ImJhZCJ9" })
        .await?;
    let broken = GithubApp::find(github.id).await?.expect("the row still loads");
    assert!(broken.read_credentials().is_err());

    Ok(())
}

async fn installation_call(github: &GithubApp, installation: &GithubInstallation) -> Result<String, GithubError> {
    tokens::with_token(github, installation, &Scope::contents_read(REPOSITORY_ID), |token| {
        let url = format!("{}/repos/acme/shop/commits/abc1234", github.api_url);

        async move {
            let answer: Value = client::call(&github.web_url, Method::GET, &url, &Auth::Token(token), None).await?;

            Ok(answer["sha"].as_str().unwrap_or_default().to_owned())
        }
    })
    .await
}

#[laravel::test]
async fn a_token_stays_in_the_cache_for_55_minutes(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    http.on("POST", &token_path(), token_answer("ghs_first")).on(
        "GET",
        "/repos/acme/shop/commits/abc1234",
        FakeAnswer::json(200, &json!({ "sha": FULL_SHA })),
    );
    app.freeze_second();

    assert_eq!(installation_call(&github, &installation).await, Ok(FULL_SHA.to_owned()));
    app.travel(54.minutes());
    assert_eq!(installation_call(&github, &installation).await, Ok(FULL_SHA.to_owned()));

    let token_calls = http.sent_to(&token_path());
    assert_eq!(token_calls.len(), 1, "the second call uses the cached token");
    // The token asks for one repository and one permission, with the JWT of the app.
    assert_eq!(
        token_calls[0].json(),
        json!({ "permissions": { "contents": "read" }, "repository_ids": [REPOSITORY_ID] })
    );
    assert!(token_calls[0].header("authorization").unwrap().starts_with("Bearer ey"));
    assert_eq!(token_calls[0].header("user-agent"), Some(client::user_agent().as_str()));
    assert!(client::user_agent().starts_with("mothtrap/"));
    let commit_calls = http.sent_to("/repos/acme/shop/commits/abc1234");
    assert_eq!(commit_calls[1].header("authorization"), Some("Bearer ghs_first"));
    // The token never shows in a Debug text.
    assert!(!format!("{:?}", commit_calls[1]).contains("ghs_first"));

    // After 55 minutes, the token leaves the cache.
    app.travel(2.minutes());
    installation_call(&github, &installation)
        .await
        .expect("a new token works");
    assert_eq!(http.sent_to(&token_path()).len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_401_drops_the_token_and_tries_one_more_time(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    http.on("POST", &token_path(), token_answer("ghs_old"))
        .on("POST", &token_path(), token_answer("ghs_new"))
        .on(
            "GET",
            "/repos/acme/shop/commits/abc1234",
            FakeAnswer::json(401, &json!({ "message": "Bad credentials" })),
        )
        .on(
            "GET",
            "/repos/acme/shop/commits/abc1234",
            FakeAnswer::json(200, &json!({ "sha": FULL_SHA })),
        );

    assert_eq!(installation_call(&github, &installation).await, Ok(FULL_SHA.to_owned()));

    let calls = http.sent_to("/repos/acme/shop/commits/abc1234");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].header("authorization"), Some("Bearer ghs_old"));
    assert_eq!(calls[1].header("authorization"), Some("Bearer ghs_new"));
    assert_eq!(app.resolve::<InstallationTokens>().await.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_404_on_the_token_call_marks_the_installation_as_removed(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    http.on(
        "POST",
        &token_path(),
        FakeAnswer::json(404, &json!({ "message": "Not Found" })),
    );

    assert_eq!(
        installation_call(&github, &installation).await,
        Err(GithubError::NotFound)
    );
    assert!(installation.fresh().await?.unwrap().removed_at.is_some());

    Ok(())
}

#[laravel::test]
async fn a_rate_limit_gives_the_reset_time(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, _) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    http.on("POST", &token_path(), token_answer("ghs_token")).on(
        "GET",
        "/repos/acme/shop/commits/abc1234",
        FakeAnswer::json(403, &json!({ "message": "API rate limit exceeded" }))
            .header("x-ratelimit-remaining", "0")
            .header("x-ratelimit-reset", "1797003000"),
    );

    let error = installation_call(&github, &installation).await.unwrap_err();
    assert_eq!(
        error,
        GithubError::RateLimited {
            reset_at: Some(1_797_003_000)
        }
    );
    assert_eq!(
        error.to_string(),
        "GitHub limits the requests of this installation. Try again after 15:30 UTC."
    );

    Ok(())
}

#[laravel::test]
async fn the_guard_refuses_metadata_and_link_local_addresses(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);

    for input in [
        "https://169.254.169.254",
        "http://169.254.169.254",
        "169.254.169.254",
        "https://127.0.0.1",
    ] {
        assert!(
            guard::enterprise_urls(&http, input).await.is_err(),
            "{input} must be refused"
        );
    }

    http.dns("metadata.example.com", &["169.254.169.254"])
        .dns("loop.example.com", &["10.0.0.5", "127.0.0.1"])
        .dns("ghe.internal.example.com", &["10.0.0.5"]);
    assert!(guard::enterprise_urls(&http, "metadata.example.com").await.is_err());
    assert!(guard::enterprise_urls(&http, "loop.example.com").await.is_err());
    assert!(
        guard::enterprise_urls(&http, "https://ghe.internal.example.com/path")
            .await
            .is_err()
    );
    assert!(guard::enterprise_urls(&http, "github.com").await.is_err());

    // A private address is allowed for the host that the owner typed.
    assert_eq!(
        guard::enterprise_urls(&http, "ghe.internal.example.com").await,
        Ok((
            "https://ghe.internal.example.com".to_owned(),
            "https://ghe.internal.example.com/api/v3".to_owned()
        ))
    );

    Ok(())
}

#[laravel::test]
async fn a_private_address_is_allowed_for_the_typed_host_only(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.dns("ghe.internal.example.com", &["10.0.0.5"])
        .dns("other.internal.example.com", &["10.0.0.6"])
        .on("GET", "/api/v3/app", FakeAnswer::json(200, &json!({ "id": APP_ID })));
    let enterprise = "https://ghe.internal.example.com";

    let answer: Result<Value, GithubError> = client::call(
        enterprise,
        Method::GET,
        "https://ghe.internal.example.com/api/v3/app",
        &Auth::None,
        None,
    )
    .await;
    assert_eq!(answer.expect("the typed host is allowed")["id"], APP_ID);
    let sent = http.sent();
    assert_eq!(sent.len(), 1);
    let pin = sent[0].pin.as_ref().expect("the request is pinned");
    assert_eq!(pin.addresses, ["10.0.0.5".parse::<std::net::IpAddr>().unwrap()]);

    // Another host of the same network is refused for this app.
    let other: Result<Value, GithubError> = client::call(
        enterprise,
        Method::GET,
        "https://other.internal.example.com/api/v3/app",
        &Auth::None,
        None,
    )
    .await;
    assert!(matches!(other, Err(GithubError::Refused(_))));

    // A github.com app never reaches a private address.
    http.dns("api.github.com", &["10.0.0.7"]);
    let private: Result<Value, GithubError> = client::call(
        "https://github.com",
        Method::GET,
        "https://api.github.com/app",
        &Auth::None,
        None,
    )
    .await;
    assert!(matches!(private, Err(GithubError::Refused(_))));

    // A metadata address is refused for the typed host too.
    http.dns("ghe.internal.example.com", &["169.254.169.254"]);
    let metadata: Result<Value, GithubError> = client::call(
        enterprise,
        Method::GET,
        "https://ghe.internal.example.com/api/v3/app",
        &Auth::None,
        None,
    )
    .await;
    assert!(matches!(metadata, Err(GithubError::Refused(_))));
    assert_eq!(http.sent().len(), 1, "a refused call sends nothing");

    Ok(())
}

#[laravel::test]
async fn a_redirect_answer_is_not_followed(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    http.on(
        "GET",
        "/repositories/9001",
        FakeAnswer::json(301, &json!({ "message": "Moved Permanently" })).header("location", "https://evil.example/x"),
    );

    let answer: Result<Value, GithubError> = client::call(
        "https://github.com",
        Method::GET,
        "https://api.github.com/repositories/9001",
        &Auth::None,
        None,
    )
    .await;

    assert_eq!(answer, Err(GithubError::Moved));
    assert_eq!(http.sent().len(), 1);
    assert!(
        http.sent()
            .iter()
            .all(|request| request.url.host_str() == Some("api.github.com"))
    );

    Ok(())
}

#[laravel::test]
async fn a_repository_link_can_use_the_host_of_a_github_app(app: Application) -> laravel::Result<()> {
    let (admin, _, project) = workspace(Role::Admin).await?;
    let url = format!("/projects/{}/repository", project.id);
    let body = |web_url: &str| json!({ "owner": "acme", "name": "shop", "web_url": web_url, "default_branch": "main", "strip_prefixes": [] });

    app.put(&url)
        .acting_as(&admin)
        .json(body("https://ghe.example.com"))
        .await
        .assert_invalid(&["web_url"]);

    github_app_on("https://ghe.example.com", "https://ghe.example.com/api/v3").await?;

    app.put(&url)
        .acting_as(&admin)
        .header("x-inertia", "true")
        .json(body("https://ghe.example.com/"))
        .await
        .assert_redirect();
    app.put(&url)
        .acting_as(&admin)
        .json(body("https://evil.example"))
        .await
        .assert_invalid(&["web_url"]);

    Ok(())
}

async fn doctor_github(app: &Application) -> Value {
    let run = app.command("doctor --json").await;
    let json: Value = serde_json::from_str(run.output().trim()).expect("doctor writes JSON");

    json["data"]["checks"]
        .as_array()
        .and_then(|checks| checks.iter().find(|check| check["id"] == "github").cloned())
        .expect("the github check exists")
}

fn http_date(seconds_from_now: i64) -> String {
    let time = laravel::now().timestamp() + laravel::time::SignedDuration::from_secs(seconds_from_now);

    time.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

#[laravel::test]
async fn doctor_reports_the_state_of_the_github_app(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    app.freeze_second();

    let none = doctor_github(&app).await;
    assert_eq!(
        (none["status"].clone(), none["github"].clone()),
        (json!("ok"), json!("not_configured"))
    );

    let github = github_app().await?;
    http.on(
        "GET",
        "/app",
        FakeAnswer::json(200, &json!({ "id": APP_ID })).header("date", &http_date(2)),
    );
    let ok = doctor_github(&app).await;
    assert_eq!((ok["status"].clone(), ok["github"].clone()), (json!("ok"), json!("ok")));
    assert!(
        ok["message"]
            .as_str()
            .unwrap()
            .contains("No organization installed the app yet."),
        "{ok}"
    );
    let (_, organization, _) = workspace(Role::Owner).await?;
    installation(&github, &organization).await?;
    let installed = doctor_github(&app).await;
    assert!(!installed["message"].as_str().unwrap().contains("No organization"));
    assert!(
        http.sent_to("/app")[0]
            .header("authorization")
            .unwrap()
            .starts_with("Bearer ")
    );

    http.on(
        "GET",
        "/app",
        FakeAnswer::json(200, &json!({ "id": APP_ID })).header("date", &http_date(-300)),
    );
    let skew = doctor_github(&app).await;
    assert_eq!(
        (skew["status"].clone(), skew["github"].clone()),
        (json!("fail"), json!("clock_skew"))
    );

    db::table("github_apps")
        .filter(col("id").eq(github.id))
        .update(values! { credentials: "eyJpdiI6ImJhZCJ9" })
        .await?;
    let unreadable = doctor_github(&app).await;
    assert_eq!(
        (unreadable["status"].clone(), unreadable["github"].clone()),
        (json!("fail"), json!("key_unreadable"))
    );
    let text = unreadable.to_string();
    assert!(!text.contains("PRIVATE KEY") && !text.contains(WEBHOOK_SECRET));

    Ok(())
}

#[laravel::test]
async fn expand_release_commit_writes_the_full_sha(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, project) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "shop@2026.12.18+a1b2c3d"
    })
    .await?;
    http.on("POST", &token_path(), token_answer("ghs_token")).on(
        "GET",
        "/repos/acme/shop/commits/a1b2c3d",
        FakeAnswer::json(200, &json!({ "sha": FULL_SHA })),
    );

    app.job(ExpandReleaseCommit { release_id: release.id })
        .await
        .assert_succeeded();

    let release = release.fresh().await?.unwrap();
    assert_eq!(release.commit_sha.as_deref(), Some(FULL_SHA));
    assert_eq!(release.commit_source.as_deref(), Some("release_name"));
    assert_eq!(
        http.sent_to(&token_path())[0].json()["permissions"],
        json!({ "contents": "read" })
    );

    Ok(())
}

#[laravel::test]
async fn expand_release_commit_waits_for_a_rate_limit_and_skips_an_unknown_commit(
    app: Application,
) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, project) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "a1b2c3d"
    })
    .await?;
    app.freeze_second();
    let reset = laravel::now().timestamp().as_second() + 120;
    http.on("POST", &token_path(), token_answer("ghs_token")).on(
        "GET",
        "/repos/acme/shop/commits/a1b2c3d",
        FakeAnswer::json(403, &json!({ "message": "rate limit" }))
            .header("x-ratelimit-remaining", "0")
            .header("x-ratelimit-reset", &reset.to_string()),
    );

    app.job(ExpandReleaseCommit { release_id: release.id })
        .await
        .assert_released_after(120.seconds());

    http.on(
        "GET",
        "/repos/acme/shop/commits/a1b2c3d",
        FakeAnswer::json(404, &json!({ "message": "No commit" })),
    );
    app.job(ExpandReleaseCommit { release_id: release.id })
        .await
        .assert_succeeded();
    assert_eq!(release.fresh().await?.unwrap().commit_sha, None);

    Ok(())
}

#[laravel::test]
async fn expand_release_commit_needs_an_active_installation(app: Application) -> laravel::Result<()> {
    let http = fake_github(&app);
    let (_, organization, project) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let mut installation = installation(&github, &organization).await?;
    let link = linked_repository(&project, Some(&installation)).await?;
    let release = create!(Release {
        project_id: project.id,
        version: "a1b2c3d"
    })
    .await?;
    update!(installation {
        removed_at: Some(laravel::now().timestamp())
    })
    .await?;

    app.job(ExpandReleaseCommit { release_id: release.id })
        .await
        .assert_succeeded();
    assert!(http.sent().is_empty());

    // The installation of another organization never serves the link.
    let other = workspace(Role::Owner).await?.1;
    let foreign = installation_with_id(&github, &other, 999).await?;
    let mut link = link;
    update!(link {
        github_installation_id: Some(foreign.id)
    })
    .await?;
    app.job(ExpandReleaseCommit { release_id: release.id })
        .await
        .assert_succeeded();
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test]
async fn the_schedule_queues_one_expansion_for_each_new_release(app: Application) -> laravel::Result<()> {
    let queue = laravel::queue::fake();
    let (_, organization, project) = workspace(Role::Owner).await?;
    let github = github_app().await?;
    let installation = installation(&github, &organization).await?;
    linked_repository(&project, Some(&installation)).await?;
    create!(Release {
        project_id: project.id,
        version: "shop+a1b2c3d"
    })
    .await?;
    create!(Release {
        project_id: project.id,
        version: "20261218"
    })
    .await?;
    create!(Release {
        project_id: project.id,
        version: FULL_SHA
    })
    .await?;
    let (_, _, unlinked) = workspace(Role::Owner).await?;
    create!(Release {
        project_id: unlinked.id,
        version: "b2c3d4e"
    })
    .await?;

    assert_eq!(expand_release_commit::queue_recent().await?, 1);
    assert_eq!(
        expand_release_commit::queue_recent().await?,
        0,
        "a release gets one job each day"
    );
    queue.assert_pushed_times::<ExpandReleaseCommit>(1);
    let _ = app;

    Ok(())
}

#[laravel::test]
async fn integrations_prune_deletes_the_old_deliveries(app: Application) -> laravel::Result<()> {
    let github = github_app().await?;
    let now = app::support::utc::now();
    let old = app::support::utc::civil(laravel::now().timestamp() - laravel::time::SignedDuration::from_hours(8 * 24));

    for (id, received_at) in [("old", old), ("new", now)] {
        db::table("github_webhook_deliveries")
            .insert(values! { delivery_id: id, github_app_id: github.id, event: "ping", received_at: received_at, result: "handled" })
            .await?;
    }

    app.command("integrations:prune")
        .await
        .assert_successful()
        .assert_error_output_contains("Deleted 1 GitHub webhook deliveries.");

    let left: Vec<String> = db::table("github_webhook_deliveries").pluck("delivery_id").await?;
    assert_eq!(left, ["new"]);

    Ok(())
}
