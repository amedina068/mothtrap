//! The banner line when the email alerts stay on this server.

use laravel::config::mail::MailerConfig;

pub const FIX: &str = "Set MAIL_MAILER to a mailer that sends email.";

/// The banner text, or `None` when the mail leaves the server. It reads the config only, because
/// every page shares it.
pub fn message() -> Option<String> {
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
    local_transport().is_none()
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
