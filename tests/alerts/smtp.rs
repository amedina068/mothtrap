//! The SMTP transport against a small fake SMTP server: a sent email, a permanent refusal (5xx)
//! that fails the job for good, and a temporary refusal (4xx) that the queue tries again.

use std::sync::OnceLock;

use crate::alerts_support::{channel, flash, workspace};
use app::alerts::message::AlertMessage;
use app::jobs::send_alert_notification::SendAlertNotification;
use app::mail::alert_mail::AlertMail;
use app::mail::smtp::{MailFailure, SmtpError, SmtpSettings, SmtpTransport};
use app::models::Role;
use laravel::mail::{self, Mailable, Message, Transport};
use laravel::testing::prelude::*;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// Starts a fake SMTP server that answers `MAIL FROM` with `mail_reply`, and returns its port and
/// the bodies of the emails that it took.
async fn fake_server(mail_reply: &'static str) -> (u16, mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, receiver) = mpsc::unbounded_channel();

    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let sender = sender.clone();
            tokio::spawn(serve(stream, mail_reply, sender));
        }
    });

    (port, receiver)
}

async fn serve(stream: tokio::net::TcpStream, mail_reply: &'static str, sender: mpsc::UnboundedSender<String>) {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let _ = write.write_all(b"220 fake.test ESMTP\r\n").await;

    while let Ok(Some(line)) = lines.next_line().await {
        let command = line.to_ascii_uppercase();
        let reply: String = if command.starts_with("EHLO") || command.starts_with("HELO") {
            "250-fake.test\r\n250 8BITMIME\r\n".to_owned()
        } else if command.starts_with("MAIL FROM") {
            format!("{mail_reply}\r\n")
        } else if command.starts_with("RCPT TO") {
            "250 OK\r\n".to_owned()
        } else if command.starts_with("DATA") {
            let _ = write.write_all(b"354 Go ahead\r\n").await;
            let mut body = String::new();

            while let Ok(Some(data)) = lines.next_line().await {
                if data == "." {
                    break;
                }

                body.push_str(&data);
                body.push('\n');
            }

            let _ = sender.send(body);
            "250 Queued\r\n".to_owned()
        } else if command.starts_with("QUIT") {
            let _ = write.write_all(b"221 Bye\r\n").await;
            return;
        } else {
            "250 OK\r\n".to_owned()
        };

        let _ = write.write_all(reply.as_bytes()).await;
    }
}

fn settings(port: u16) -> SmtpSettings {
    SmtpSettings {
        host: "127.0.0.1".to_owned(),
        port,
        username: None,
        password: None,
        implicit_tls: false,
        ehlo_domain: Some("rustybar.test".to_owned()),
    }
}

fn test_message() -> AlertMessage {
    serde_json::from_value(json!({
        "type": "test", "delivery_id": "d-1", "created_at": "2026-12-14T10:00:00Z",
        "project": null, "issue": null, "event": null, "rule": null, "data": { "channel": "On call" },
    }))
    .unwrap()
}

/// The alert email with a recipient, as `mail::to` gives it.
struct Addressed(AlertMail);

impl Mailable for Addressed {
    fn build(&self) -> laravel::Result<Message> {
        Ok(self.0.build()?.to("oncall@example.com"))
    }
}

fn email() -> laravel::Result<laravel::mail::Email> {
    mail::render(Addressed(AlertMail::new(test_message())))
}

#[laravel::test]
async fn the_transport_sends_a_plain_text_email(_app: Application) -> laravel::Result<()> {
    let (port, mut bodies) = fake_server("250 OK").await;
    let email = email()?;

    SmtpTransport::new(settings(port)).send(&email).await?;

    let body = bodies.recv().await.unwrap();
    assert!(body.contains("Subject: Test notification from rustybar"));
    assert!(body.contains("To: oncall@example.com"));
    assert!(body.contains("Content-Type: text/plain"));
    assert!(body.contains("works. Real alerts will look like this."));
    assert!(!body.contains("text/html"));

    Ok(())
}

#[laravel::test]
async fn a_5xx_reply_is_a_permanent_failure_with_its_code(_app: Application) -> laravel::Result<()> {
    let (port, _) = fake_server("550 5.7.1 Relaying denied for secret@example.com").await;
    let email = email()?;

    let error = SmtpTransport::new(settings(port)).send(&email).await.unwrap_err();
    let failure = MailFailure::from_error(&error);

    assert_eq!(
        failure,
        MailFailure {
            code: Some(550),
            permanent: true
        }
    );
    assert!(!error.to_string().contains("secret@example.com"));
    assert!(error.downcast_ref::<SmtpError>().is_some());

    Ok(())
}

#[laravel::test]
async fn a_4xx_reply_is_a_temporary_failure(_app: Application) -> laravel::Result<()> {
    let (port, _) = fake_server("451 4.3.0 Try again later").await;
    let email = email()?;

    let error = SmtpTransport::new(settings(port)).send(&email).await.unwrap_err();

    assert_eq!(
        MailFailure::from_error(&error),
        MailFailure {
            code: Some(451),
            permanent: false
        }
    );

    Ok(())
}

#[laravel::test]
async fn a_closed_port_is_a_temporary_failure(_app: Application) -> laravel::Result<()> {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let email = email()?;

    let error = SmtpTransport::new(settings(port)).send(&email).await.unwrap_err();

    assert_eq!(
        MailFailure::from_error(&error),
        MailFailure {
            code: None,
            permanent: false
        }
    );

    Ok(())
}

#[laravel::test]
fn the_settings_read_the_laravel_variables() {
    let env = |pairs: &[(&str, &str)]| laravel::config::Env::from_iter(pairs.iter().copied());

    let defaults = SmtpSettings::from_env(&env(&[("APP_URL", "https://errors.example.com")]));
    assert_eq!(defaults.host, "127.0.0.1");
    assert_eq!(defaults.port, 2525);
    assert!(!defaults.implicit_tls);
    assert_eq!(defaults.ehlo_domain.as_deref(), Some("errors.example.com"));

    let smtps = SmtpSettings::from_env(&env(&[("MAIL_SCHEME", "smtps"), ("MAIL_PORT", "2465")]));
    assert!(smtps.implicit_tls);

    let port_465 = SmtpSettings::from_env(&env(&[("MAIL_PORT", "465")]));
    assert!(port_465.implicit_tls);

    let ssl = SmtpSettings::from_env(&env(&[("MAIL_ENCRYPTION", "ssl"), ("MAIL_PORT", "2525")]));
    assert!(ssl.implicit_tls);

    let starttls = SmtpSettings::from_env(&env(&[
        ("MAIL_SCHEME", "smtp"),
        ("MAIL_PORT", "465"),
        ("MAIL_HOST", "smtp.example.com"),
        ("MAIL_USERNAME", "user"),
        ("MAIL_PASSWORD", "pass"),
    ]));
    assert!(!starttls.implicit_tls);
    assert_eq!(starttls.host, "smtp.example.com");
    assert_eq!(starttls.username.as_deref(), Some("user"));

    let empty_port = env(&[("MAIL_PORT", " ")]);
    assert_eq!(SmtpSettings::from_env(&empty_port).port, 2525);
    assert!(empty_port.validate().is_ok());
}

#[test]
fn the_app_does_not_start_with_a_bad_mail_port() {
    match app::testing::configure().with_env("MAIL_PORT", "abc").try_create() {
        Ok(_) => panic!("the app started with MAIL_PORT=abc"),
        Err(error) => assert!(error.to_string().contains("MAIL_PORT"), "{error}"),
    }
}

#[laravel::test]
fn a_mail_port_that_is_not_a_port_stops_the_start() {
    for value in ["abc", "70000", "-25"] {
        let env = laravel::config::Env::from_iter([("MAIL_PORT", value)]);
        let _ = SmtpSettings::from_env(&env);

        let error = env.validate().unwrap_err().to_string();
        assert!(error.contains("MAIL_PORT"), "{value}: {error}");
    }
}

/// The port of a fake server that refuses each email with 535, for the app factory below.
fn refusing_port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();

    *PORT.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();

        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let (port, _bodies) = fake_server("535 5.7.8 Authentication failed for remote-secret-7f3a").await;
                sender.send(port).unwrap();
                std::future::pending::<()>().await;
            });
        });

        receiver.recv().unwrap()
    })
}

fn refusing_app() -> Application {
    app::testing::configure()
        .with_env("MAIL_MAILER", "smtp")
        .with_env("MAIL_HOST", "127.0.0.1")
        .with_env("MAIL_PORT", refusing_port().to_string())
        .create()
}

#[laravel::test(app = refusing_app)]
async fn a_mail_server_error_shows_and_keeps_the_code_and_not_the_text(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "email",
        "On call",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;
    let message = "The mail server refused the email (code 535). Check the MAIL_* settings of this instance.";

    let response = app.post(format!("/channels/{}/test", saved.id)).acting_as(&user).await;

    assert_eq!(
        flash(&response)["toast"],
        json!({ "type": "error", "message": message })
    );
    assert_eq!(saved.fresh().await?.unwrap().last_error.as_deref(), Some(message));

    Ok(())
}

#[laravel::test(app = refusing_app)]
async fn a_permanent_refusal_fails_the_job_with_no_retry(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Admin).await?;
    let saved = channel(
        &organization,
        "email",
        "On call",
        json!({ "address": "alerts@example.com" }),
    )
    .await?;

    let result = app
        .job(SendAlertNotification {
            channel_id: saved.id,
            message: AlertMessage::test(&saved),
        })
        .await;

    result.assert_failed();
    assert!(format!("{result:?}").contains("retry: false"), "{result:?}");

    Ok(())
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

    let result = app
        .job(SendAlertNotification {
            channel_id: saved.id,
            message: AlertMessage::test(&saved),
        })
        .await;

    result.assert_failed();
    assert!(format!("{result:?}").contains("retry: true"), "{result:?}");

    Ok(())
}

#[test]
fn the_debug_text_of_the_settings_hides_the_password() {
    let with_password = SmtpSettings {
        username: Some("mailer".to_owned()),
        password: Some("pA55w0rd-secret".to_owned()),
        ..settings(587)
    };
    let debug = format!("{with_password:?}");

    assert!(!debug.contains("pA55w0rd-secret"), "{debug}");
    assert!(debug.contains("[redacted]"), "{debug}");
    assert!(debug.contains("mailer"), "{debug}");
    assert!(format!("{:?}", settings(587)).contains("password: None"));
}
