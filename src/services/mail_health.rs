//! Why the email alerts stay on this server, for the banner, the doctor and the agents.

use laravel::config::mail::MailerConfig;

use crate::mail::services::{REMOVED, direct};

const NOT_SET_UP: &str = "Email is not set up, so email alerts are not sent.";

pub const FIX: &str = "Set MAIL_MAILER to a mailer that sends email.";

/// The variables of each mailer that sends email, for the doctor and the MCP tools.
pub const SETUP: &str = "Set MAIL_FROM_ADDRESS and one mailer. For Amazon SES, set MAIL_MAILER=ses, AWS_DEFAULT_REGION, AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY. For Resend, set MAIL_MAILER=resend and RESEND_API_KEY.";

/// Why the default mailer cannot send: a removed mailer, or a variable that is not set.
fn incomplete() -> Option<String> {
    let name = &laravel::config().mail.default;

    if name == REMOVED {
        return Some(format!(
            "Mail is set to {REMOVED}, and Mothtrap no longer sends with SMTP. Set MAIL_MAILER to ses or resend."
        ));
    }

    missing(name).map(|variable| format!("The mailer is {name}, but {variable} is not set."))
}

/// The variable that a mailer needs and that is not set. SES can also find its keys in the role of
/// the server, so only its region counts. A failover needs only one mailer that can send.
fn missing(name: &str) -> Option<&'static str> {
    let mailers = &laravel::config().mail.mailers;

    match mailers.get(&direct(name)).or_else(|| mailers.get(name))? {
        MailerConfig::Resend(resend) => resend.key.trim().is_empty().then_some("RESEND_API_KEY"),
        MailerConfig::Ses(ses) => {
            (ses.region.is_none() && std::env::var_os("AWS_REGION").is_none()).then_some("AWS_DEFAULT_REGION")
        }
        MailerConfig::Failover(failover) => {
            let missing: Option<Vec<_>> = failover.mailers.iter().map(|name| missing(name)).collect();

            missing?.first().copied()
        }
        _ => None,
    }
}

/// Why the mail does not leave the server, and the fix, or `None` when it leaves. It reads the
/// config only, because every page needs it.
pub fn message() -> Option<String> {
    if let Some(problem) = incomplete() {
        return Some(format!("{problem} Email alerts are not sent."));
    }

    let mail = &laravel::config().mail;
    let transport = local_transport()?;
    let set_to = if mail.default == transport {
        format!("Mail is set to {transport}.")
    } else {
        format!("Mail is set to {}, and its first mailer is {transport}.", mail.default)
    };

    Some(format!("{set_to} Email alerts are written to the log, not sent. {FIX}"))
}

/// The line of the banner, or `None` when the mail leaves the server. The page links to the setup, so
/// a server with no mailer gets one short sentence. A mailer with a problem gets its exact problem.
pub fn banner() -> Option<String> {
    let message = message()?;

    Some(if is_incomplete() {
        message
    } else {
        NOT_SET_UP.to_owned()
    })
}

/// Whether somebody chose a mailer that cannot send, for example Resend with no key.
pub fn is_incomplete() -> bool {
    incomplete().is_some()
}

/// Whether the mail leaves this server.
pub fn sends() -> bool {
    local_transport().is_none() && incomplete().is_none()
}

/// The mailer that keeps the mail on this server (`log`), or `None`. A failover mailer uses its
/// next mailer only when a mailer fails, and the log mailer never fails, so the first mailer of a
/// failover decides.
pub fn local_transport() -> Option<String> {
    let mail = &laravel::config().mail;
    let mut name = mail.default.clone();
    let mut seen = Vec::new();

    while !seen.contains(&name) {
        seen.push(name.clone());

        match mail.mailers.get(&name) {
            Some(MailerConfig::Log) => return Some(name),
            None if name == "log" => return Some(name),
            Some(MailerConfig::Failover(failover)) => name.clone_from(failover.mailers.first()?),
            _ => return None,
        }
    }

    None
}
