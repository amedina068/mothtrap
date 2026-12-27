//! The mailers of the framework, with a local server in place of Amazon SES.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock, mpsc};

use app::alerts::message::AlertMessage;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::models::{NotificationChannel, Organization, Role};
use app::services::{instance_doctor, mail_health};
use laravel::testing::prelude::*;
use serde_json::json;

use crate::alerts_support::{channel, flash, workspace};

type Requests = Mutex<mpsc::Receiver<String>>;

/// Answers each request with the reply, and gives the text of the requests.
fn fake_ses(status: &'static str, reply: &'static str) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (sender, requests) = mpsc::channel();

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 8192];

            while !is_complete(&request) {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => request.extend_from_slice(&buffer[..read]),
                }
            }

            let _ = sender.send(String::from_utf8_lossy(&request).into_owned());
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}",
                reply.len()
            );
        }
    });

    (endpoint, requests)
}

fn is_complete(request: &[u8]) -> bool {
    let text = String::from_utf8_lossy(request).to_ascii_lowercase();
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return false;
    };
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);

    body.len() >= length
}

fn ses_app(endpoint: &str) -> Application {
    app::testing::configure_with_mail()
        .with_env("AWS_ENDPOINT_URL_SESV2", endpoint)
        .create()
}

static SENT: OnceLock<Requests> = OnceLock::new();

fn working_ses() -> Application {
    let (endpoint, requests) = fake_ses("200 OK", r#"{"MessageId":"m-1"}"#);
    let _ = SENT.set(Mutex::new(requests));

    ses_app(&endpoint)
}

async fn email_channel(organization: &Organization) -> laravel::Result<NotificationChannel> {
    channel(
        organization,
        "email",
        "On call",
        json!({ "address": "oncall@example.com" }),
    )
    .await
}

#[laravel::test(app = working_ses)]
async fn ses_sends_the_email_of_a_channel(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = email_channel(&organization).await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(flash(&response)["toast"]["type"], "success");
    let request = SENT.get().unwrap().lock().unwrap().recv().unwrap();
    assert!(request.starts_with("POST /v2/email/outbound-emails"), "{request}");
    assert!(request.contains("AKIDEXAMPLE/"), "{request}");
    assert!(request.contains("oncall@example.com"), "{request}");
    assert!(!request.contains("secret-of-the-test"), "{request}");

    Ok(())
}

fn unverified_ses() -> Application {
    ses_app(
        &fake_ses(
            "400 Bad Request",
            r#"{"__type":"MessageRejected","message":"Email address is not verified. The following identities failed the check in region US-EAST-1: private@example.com"}"#,
        )
        .0,
    )
}

#[laravel::test(app = unverified_ses)]
async fn a_refusal_of_ses_tells_what_to_correct_and_not_the_reply(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = email_channel(&organization).await?;

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    let message = flash(&response)["toast"]["message"].as_str().unwrap().to_owned();
    assert!(message.contains("Verify the domain of MAIL_FROM_ADDRESS"), "{message}");
    assert!(!message.contains("private@example.com"), "{message}");

    Ok(())
}

#[laravel::test(app = unverified_ses)]
async fn a_refusal_that_a_person_must_correct_does_not_retry(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = email_channel(&organization).await?;

    assert_retry(&app, &saved, false).await
}

fn mail_app() -> Application {
    app::testing::configure_with_mail().create()
}

#[laravel::test(app = mail_app)]
async fn a_service_that_does_not_answer_gets_another_try(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = email_channel(&organization).await?;

    assert_retry(&app, &saved, true).await
}

#[laravel::test]
async fn a_failed_webhook_send_retries(app: Application) -> laravel::Result<()> {
    crate::alerts_support::fake_http(&app).answer(app::alerts::webhook_http::FakeAnswer::Status(503, String::new()));
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "slack",
        "Slack",
        json!({ "url": "https://hooks.slack.com/services/x" }),
    )
    .await?;

    assert_retry(&app, &saved, true).await
}

async fn assert_retry(app: &Application, saved: &NotificationChannel, retry: bool) -> laravel::Result<()> {
    let result = app
        .job(SendAlertNotification {
            channel_id: saved.id,
            message: AlertMessage::test(saved),
        })
        .await;

    result.assert_failed();
    assert!(format!("{result:?}").contains(&format!("retry: {retry}")), "{result:?}");

    Ok(())
}

fn without_a_resend_key() -> Application {
    app::testing::configure().with_env("MAIL_MAILER", "resend").create()
}

async fn mail_check() -> serde_json::Value {
    let checks = serde_json::to_value(instance_doctor::run(false).await).unwrap();

    checks
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["id"] == "mail")
        .unwrap()
        .clone()
}

#[laravel::test(app = without_a_resend_key)]
async fn the_doctor_names_the_missing_key(_app: Application) -> laravel::Result<()> {
    let check = mail_check().await;

    assert_eq!(check["status"], "warn");
    assert!(check["message"].as_str().unwrap().contains("RESEND_API_KEY is not set"));
    // The banner names the exact problem too, not only that email is not set up.
    assert_eq!(
        mail_health::banner().as_deref(),
        Some("The mailer is resend, but RESEND_API_KEY is not set. Email alerts are not sent.")
    );

    Ok(())
}

fn old_smtp() -> Application {
    app::testing::configure().with_env("MAIL_MAILER", "smtp").create()
}

/// An upgrade must not stop the ingest of an instance that still has the removed mailer.
#[laravel::test(app = old_smtp)]
async fn the_app_starts_with_the_removed_mailer_and_says_that_no_email_leaves(
    _app: Application,
) -> laravel::Result<()> {
    let check = mail_check().await;

    assert_eq!(check["status"], "warn");
    assert!(
        check["message"]
            .as_str()
            .unwrap()
            .contains("Mail is set to smtp, and Mothtrap no longer sends")
    );
    assert!(!mail_health::sends());

    // The email can hold a link that lets a person in, so the log must not get it.
    let error = laravel::mail::to("ana@example.com")
        .send(laravel::mail::Message::new().subject("Hi").text("Hi"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("no longer sends with SMTP"), "{error}");

    Ok(())
}

fn failover_with_no_key() -> Application {
    app::testing::configure().with_env("MAIL_MAILER", "failover").create()
}

fn failover_with_one_key() -> Application {
    app::testing::configure_with_mail()
        .with_env("MAIL_MAILER", "failover")
        .create()
}

#[laravel::test(app = failover_with_no_key)]
async fn a_failover_with_no_key_does_not_send(_app: Application) -> laravel::Result<()> {
    assert!(!mail_health::sends());
    assert_eq!(mail_check().await["status"], "warn");

    Ok(())
}

#[laravel::test(app = failover_with_one_key)]
fn a_failover_needs_only_one_mailer_that_can_send(_app: Application) {
    assert!(mail_health::sends());
}

fn busy_ses() -> Application {
    ses_app(
        &fake_ses(
            "429 Too Many Requests",
            r#"{"__type":"TooManyRequestsException","message":"Maximum sending rate exceeded."}"#,
        )
        .0,
    )
}

#[laravel::test(app = busy_ses)]
async fn a_limit_of_ses_gets_another_try(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = email_channel(&organization).await?;

    assert_retry(&app, &saved, true).await
}

/// The framework stores the text of this error in `failed_jobs` and in the log.
#[laravel::test(app = unverified_ses)]
async fn no_error_of_a_send_holds_the_reply(_app: Application) -> laravel::Result<()> {
    let error = laravel::mail::to("oncall@example.com")
        .send(laravel::mail::Message::new().subject("Hi").text("Hi"))
        .await
        .unwrap_err();

    for text in [format!("{error}"), format!("{error:#}"), format!("{error:?}")] {
        assert!(!text.contains("private@example.com"), "{text}");
        assert!(!text.contains("US-EAST-1"), "{text}");
    }

    Ok(())
}

/// A server that takes the connection and never answers.
fn silent_ses() -> Application {
    let listener = Box::leak(Box::new(TcpListener::bind("127.0.0.1:0").unwrap()));

    ses_app(&format!("http://{}", listener.local_addr().unwrap()))
}

#[laravel::test(app = silent_ses)]
async fn a_send_ends_after_25_seconds(_app: Application) -> laravel::Result<()> {
    // The paused clock goes to the next timer when all the tasks wait, so the test does not wait.
    tokio::time::pause();
    let start = tokio::time::Instant::now();

    let error = laravel::mail::to("oncall@example.com")
        .send(laravel::mail::Message::new().subject("Hi").text("Hi"))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("did not answer in 25 seconds"), "{error}");
    assert!(start.elapsed() < std::time::Duration::from_secs(26));

    Ok(())
}
