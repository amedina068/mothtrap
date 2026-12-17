//! The `smtp` mail transport. The framework has no SMTP transport, and self-hosters send email
//! through their own SMTP server, so the app adds one with `lettre`.
//!
//! It reads the variables of the PHP app: `MAIL_HOST` (default `127.0.0.1`), `MAIL_PORT` (default
//! `2525`), `MAIL_USERNAME`, `MAIL_PASSWORD`, `MAIL_SCHEME` (`smtp` or `smtps`), the older
//! `MAIL_ENCRYPTION` (`tls` or `ssl`) and `MAIL_EHLO_DOMAIN`.
//!
//! - `MAIL_SCHEME=smtps`, `MAIL_ENCRYPTION=ssl`, or port 465: TLS from the first byte.
//! - Else: STARTTLS when the server offers it, as Symfony Mailer does.
//! - Each SMTP command waits at most 10 seconds, and the whole send at most 30 seconds, so a send
//!   ends before the 60-second job limit.
//! - A permanent refusal (a 5xx reply) fails the job with no other try. A 4xx reply and a network
//!   error give an error, so the queue tries again.

use std::fmt;
use std::time::Duration;

use laravel::config::Env;
use laravel::config::mail::{Mail, MailerConfig};
use laravel::container::Registrar;
use laravel::mail::{Address, Email, SentMessage, Transport};
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// The port when `MAIL_PORT` is not set.
const DEFAULT_PORT: u16 = 2525;

/// The limit of one SMTP command.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// The limit of a whole send.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// The settings of the `smtp` mailer. They live in `laravel::config().mail`, so `Debug` hides the
/// password.
#[derive(Clone, PartialEq, Eq)]
pub struct SmtpSettings {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub implicit_tls: bool,
    pub ehlo_domain: Option<String>,
}

impl fmt::Debug for SmtpSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpSettings")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .field("implicit_tls", &self.implicit_tls)
            .field("ehlo_domain", &self.ehlo_domain)
            .finish()
    }
}

impl SmtpSettings {
    pub fn from_env(env: &Env) -> Self {
        let text = |name: &str| env.get::<String>(name).filter(|value| !value.trim().is_empty());
        // A port that is not a number from 0 to 65535 is an error of the env, so the app does not
        // start. An empty value is the default.
        let port = text("MAIL_PORT")
            .and_then(|_| env.get::<u16>("MAIL_PORT"))
            .unwrap_or(DEFAULT_PORT);
        let scheme = text("MAIL_SCHEME").map(|scheme| scheme.to_ascii_lowercase());
        let encryption = text("MAIL_ENCRYPTION").map(|value| value.to_ascii_lowercase());
        let implicit_tls = match scheme.as_deref() {
            Some("smtps") => true,
            Some(_) => false,
            None => encryption.as_deref() == Some("ssl") || port == 465,
        };
        let app_host = text("APP_URL").and_then(|url| reqwest::Url::parse(&url).ok()?.host_str().map(str::to_owned));

        Self {
            host: text("MAIL_HOST").unwrap_or_else(|| "127.0.0.1".to_owned()),
            port,
            username: text("MAIL_USERNAME"),
            password: text("MAIL_PASSWORD"),
            implicit_tls,
            ehlo_domain: text("MAIL_EHLO_DOMAIN").or(app_host),
        }
    }
}

/// Why the mail server did not take an email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFailure {
    /// The SMTP reply code, when the server answered.
    pub code: Option<u16>,
    /// Whether another try cannot succeed: a 5xx reply.
    pub permanent: bool,
}

impl MailFailure {
    /// The failure in an error of a mailer. An error of another mailer has no code and retries.
    pub fn from_error(error: &laravel::Error) -> Self {
        error
            .chain()
            .find_map(|source| source.downcast_ref::<SmtpError>())
            .map_or(
                Self {
                    code: None,
                    permanent: false,
                },
                |smtp| Self {
                    code: smtp.code,
                    permanent: smtp.permanent,
                },
            )
    }
}

/// An SMTP error. The text never holds the reply of the server, which can repeat an address or a
/// password.
#[derive(Debug, thiserror::Error)]
#[error("The SMTP server did not take the email{}.", code.map(|code| format!(" (code {code})")).unwrap_or_default())]
pub struct SmtpError {
    pub code: Option<u16>,
    pub permanent: bool,
}

pub struct SmtpTransport {
    settings: SmtpSettings,
}

impl SmtpTransport {
    pub fn new(settings: SmtpSettings) -> Self {
        Self { settings }
    }

    fn transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, SmtpError> {
        let settings = &self.settings;
        let failed = |error: lettre::transport::smtp::Error| {
            log_failure("The SMTP transport could not be built.", &error);

            SmtpError {
                code: None,
                permanent: true,
            }
        };
        let parameters = TlsParameters::new(settings.host.clone()).map_err(failed)?;
        let tls = if settings.implicit_tls {
            Tls::Wrapper(parameters)
        } else {
            Tls::Opportunistic(parameters)
        };

        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&settings.host)
            .port(settings.port)
            .tls(tls)
            .timeout(Some(COMMAND_TIMEOUT));

        if let Some(domain) = &settings.ehlo_domain {
            builder = builder.hello_name(ClientId::Domain(domain.clone()));
        }

        if let (Some(username), Some(password)) = (&settings.username, &settings.password) {
            builder = builder
                .credentials(Credentials::new(username.clone(), password.clone()))
                .authentication(vec![Mechanism::Plain, Mechanism::Login]);
        }

        Ok(builder.build())
    }
}

impl Transport for SmtpTransport {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let message = message(email)?;
        let transport = self.transport()?;

        match tokio::time::timeout(SEND_TIMEOUT, transport.send(message)).await {
            Ok(Ok(_)) => Ok(SentMessage::new(email.id())),
            Ok(Err(error)) => {
                log_failure("The SMTP server did not take an email.", &error);

                Err(classify(&error).into())
            }
            Err(_) => {
                tracing::warn!(
                    timeout_seconds = SEND_TIMEOUT.as_secs(),
                    "The SMTP send did not end in time."
                );

                Err(SmtpError {
                    code: None,
                    permanent: false,
                }
                .into())
            }
        }
    }
}

/// Logs the kind of a lettre error. The log never holds the text of the error, because the reply of
/// the server can repeat an address or a password.
fn log_failure(message: &'static str, error: &lettre::transport::smtp::Error) {
    tracing::warn!(
        code = classify(error).code,
        timeout = error.is_timeout(),
        tls = error.is_tls(),
        permanent = error.is_permanent(),
        transient = error.is_transient(),
        "{message}"
    );
}

/// A 5xx reply is permanent. A 4xx reply, a timeout and a network error retry.
fn classify(error: &lettre::transport::smtp::Error) -> SmtpError {
    let code = error.status().and_then(|code| code.to_string().parse::<u16>().ok());

    SmtpError {
        code,
        permanent: error.is_permanent(),
    }
}

fn mailbox(address: &Address) -> laravel::Result<Mailbox> {
    let email = address
        .email()
        .parse()
        .map_err(|_| laravel::Error::msg("An address of the email is not valid."))?;

    Ok(Mailbox::new(address.name().map(str::to_owned), email))
}

/// The email as a MIME message.
fn message(email: &Email) -> laravel::Result<lettre::Message> {
    let mut builder = lettre::Message::builder()
        .from(mailbox(email.from())?)
        .subject(email.subject())
        .message_id(Some(format!("<{}@rustybar>", email.id())));

    for address in email.to() {
        builder = builder.to(mailbox(address)?);
    }

    for address in email.cc() {
        builder = builder.cc(mailbox(address)?);
    }

    for address in email.bcc() {
        builder = builder.bcc(mailbox(address)?);
    }

    for address in email.reply_to() {
        builder = builder.reply_to(mailbox(address)?);
    }

    let text = || {
        SinglePart::builder()
            .header(ContentType::TEXT_PLAIN)
            .body(email.text().unwrap_or_default().to_owned())
    };

    let message = match email.html() {
        Some(html) => builder.multipart(
            MultiPart::alternative().singlepart(text()).singlepart(
                SinglePart::builder()
                    .header(ContentType::TEXT_HTML)
                    .body(html.to_owned()),
            ),
        ),
        None => builder.singlepart(text()),
    };

    message.map_err(|error| laravel::Error::msg(format!("The email could not be built: {error}")))
}

/// Adds the `smtp` mailer and the `failover` mailer of the PHP app (`smtp`, then `log`).
pub fn configure_mail(mail: &mut Mail, env: &Env) {
    mail.add_mailer(
        "smtp",
        MailerConfig::custom("smtp").settings(SmtpSettings::from_env(env)),
    );
    mail.add_mailer("failover", MailerConfig::failover(["smtp", "log"]));
}

/// Registers the `smtp` transport driver.
pub fn register(app: &mut Registrar) {
    app.mail().extend("smtp", async |_app, mailer| {
        let settings = mailer.settings::<SmtpSettings>()?.clone();

        Ok(SmtpTransport::new(settings))
    });
}
