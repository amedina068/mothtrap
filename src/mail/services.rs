//! The mail services of the framework, Amazon SES and Resend, behind one guard.
//!
//! An error of the framework holds the whole reply of the service. The framework stores it in
//! `failed_jobs` and in the log, and the MCP tools read both. The guard gives a fixed text in place
//! of the reply, and ends a send after 25 seconds.

use std::time::Duration;

use laravel::config::mail::{Mail, MailerConfig};
use laravel::container::Registrar;
use laravel::mail::{self, Email, Message, SentMessage, Transport};

use super::failure::{self, MailFailure};

/// The limit of a send. The two sends of a failover end before the 60-second job limit, so the job
/// can save the error.
const SEND_TIMEOUT: Duration = Duration::from_secs(25);

const DRIVER: &str = "guarded";
/// The old mailer. v0.11 was the last version that had it.
pub const REMOVED: &str = "smtp";
const GUARDED: [&str; 2] = ["ses", "resend"];

/// The name of the framework mailer behind the guarded mailer `name`.
pub fn direct(name: &str) -> String {
    format!("{name}-direct")
}

/// Puts the guard before each mail service. Also keeps the old name `smtp`, as a mailer that refuses
/// each email: an instance that still has `MAIL_MAILER=smtp` must start and take events. It does not
/// write the email to the log, because an email can hold an invitation link or a reset link.
pub fn configure(mail: &mut Mail) {
    for name in GUARDED {
        if let Some(service) = mail.mailers.remove(name) {
            mail.add_mailer(direct(name), service);
            mail.add_mailer(name, MailerConfig::custom(DRIVER));
        }
    }

    mail.add_mailer(REMOVED, MailerConfig::custom(REMOVED));
}

pub fn register(app: &mut Registrar) {
    app.mail().extend(DRIVER, async |_app, mailer| {
        Ok(Guarded {
            name: mailer.name().to_owned(),
        })
    });
    app.mail().extend(REMOVED, async |_app, _mailer| Ok(Removed));
}

struct Removed;

impl Transport for Removed {
    fn send(&self, _: &Email) -> impl Future<Output = laravel::Result<SentMessage>> + Send {
        std::future::ready(Err(failure::REMOVED.into()))
    }
}

struct Guarded {
    name: String,
}

impl Transport for Guarded {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let send = mail::mailer(direct(&self.name)).send(copy(email));

        match tokio::time::timeout(SEND_TIMEOUT, send.into_future()).await {
            Ok(Ok(sent)) => Ok(sent),
            Ok(Err(error)) => Err(MailFailure::from_reply(&self.name, &error).into()),
            Err(_) => {
                tracing::warn!(mailer = self.name, "The mail service did not answer in time.");

                Err(failure::TIMEOUT.into())
            }
        }
    }
}

/// The parts of an email that Mothtrap uses. No email of Mothtrap has an attachment or a header.
fn copy(email: &Email) -> Message {
    let mut message = Message::new()
        .from(email.from().clone())
        .to(email.to().to_vec())
        .cc(email.cc().to_vec())
        .bcc(email.bcc().to_vec())
        .reply_to(email.reply_to().to_vec())
        .subject(email.subject());

    if let Some(html) = email.html() {
        message = message.html(html.to_owned());
    }

    if let Some(text) = email.text() {
        message = message.text(text.to_owned());
    }

    message
}
