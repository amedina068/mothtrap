//! The banner line when the email alerts stay on this server.

use laravel::config::mail::MailerConfig;

pub const FIX: &str = "Set MAIL_MAILER to a mailer that sends email.";

/// The variables of each mailer that sends email, for the doctor and the MCP tools.
pub const SETUP: &str = "Set MAIL_FROM_ADDRESS and one mailer. For Amazon SES, set MAIL_MAILER=ses, AWS_DEFAULT_REGION, AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY. For Resend, set MAIL_MAILER=resend and RESEND_API_KEY.";

/// The variable that the mailer needs and that is not set. SES can also find its keys in the role of
/// the server, so only its region counts. The app does not start with an unknown mailer.
fn incomplete() -> Option<String> {
    let mail = &laravel::config().mail;

    match mail.mailers.get(&mail.default) {
        Some(MailerConfig::Resend(resend)) if resend.key.trim().is_empty() => {
            Some("The mailer is resend, but RESEND_API_KEY is not set.".to_owned())
        }
        Some(MailerConfig::Ses(ses)) if ses.region.is_none() && std::env::var_os("AWS_REGION").is_none() => {
            Some("The mailer is ses, but AWS_DEFAULT_REGION is not set.".to_owned())
        }
        _ => None,
    }
}

/// The banner text, or `None` when the mail leaves the server. It reads the config only, because
/// every page shares it.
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
