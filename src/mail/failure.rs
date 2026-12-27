//! Why Amazon SES or Resend did not take an email.

use std::collections::BTreeSet;

use laravel::config::mail::MailerConfig;

/// Why the mail service did not take an email. It never holds the reply of the service, which can
/// repeat an address or name the AWS account.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("The mail service did not take the email. {fix}")]
pub struct MailFailure {
    /// What to correct.
    pub fix: &'static str,
    /// Whether another try cannot succeed, because a person must correct the settings first.
    pub permanent: bool,
}

const UNKNOWN: MailFailure = MailFailure {
    fix: "Check the mail settings of this instance, then try again.",
    permanent: false,
};

pub const TIMEOUT: MailFailure = MailFailure {
    fix: "It did not answer in 25 seconds. Try again later.",
    permanent: false,
};

pub const REMOVED: MailFailure = MailFailure {
    fix: "Mothtrap no longer sends with SMTP. Set MAIL_MAILER to ses or resend.",
    permanent: true,
};

/// What to correct for each known text in a reply. Only these causes are permanent: a limit, a
/// fault of the service or a network error gets another try.
const FIXES: [(&[&str], &str); 5] = [
    (
        &["not verified", "NotVerified", "only send testing emails"],
        "Verify the domain of MAIL_FROM_ADDRESS in Amazon SES or Resend. A new Amazon SES account also sends only to verified addresses, until AWS gives it production access.",
    ),
    (
        &["AccessDenied", "not authorized to perform"],
        "The AWS key has no permission to send email. Give it ses:SendEmail and ses:SendRawEmail.",
    ),
    (
        &[
            "InvalidClientTokenId",
            "UnrecognizedClient",
            "SignatureDoesNotMatch",
            "InvalidSignature",
            "API key is invalid",
        ],
        "The key is not correct. Check AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY, or RESEND_API_KEY.",
    ),
    (
        &["no providers in chain provided credentials"],
        "Set AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY.",
    ),
    (&["RESEND_API_KEY"], "Set RESEND_API_KEY."),
];

impl MailFailure {
    /// The failure in an error of `mail::to(...).send(...)`. A failover gives only the error of its
    /// last mailer, so its failure is never permanent.
    pub fn from_error(error: &laravel::Error) -> Self {
        let mail = &laravel::config().mail;
        let failover = matches!(mail.mailers.get(&mail.default), Some(MailerConfig::Failover(_)));
        let failure = error
            .chain()
            .find_map(|source| source.downcast_ref::<Self>())
            .cloned()
            .unwrap_or(UNKNOWN);

        Self {
            permanent: failure.permanent && !failover,
            ..failure
        }
    }

    /// The failure for the reply of the service. The log gets the names of the error types only.
    pub fn from_reply(mailer: &str, error: &laravel::Error) -> Self {
        let reply = error.chain().map(ToString::to_string).collect::<Vec<_>>().join("\n");
        tracing::warn!(mailer, kinds = %kinds(&reply), "The mail service did not take an email.");

        FIXES
            .iter()
            .find(|(signs, _)| signs.iter().any(|sign| reply.contains(sign)))
            .map_or(UNKNOWN, |(_, fix)| Self { fix, permanent: true })
    }
}

/// The names of the error types in a reply, for example `MessageRejected`.
fn kinds(reply: &str) -> String {
    const ENDS: [&str; 5] = ["Exception", "Error", "Failure", "Rejected", "Denied"];

    reply
        .split(|letter: char| !letter.is_ascii_alphanumeric() && !matches!(letter, '@' | '.' | '-' | '_' | '+'))
        .filter(|word| {
            word.len() <= 60
                && word.starts_with(|letter: char| letter.is_ascii_uppercase())
                && word.chars().all(|letter| letter.is_ascii_alphanumeric())
                && ENDS.iter().any(|end| word.ends_with(end))
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(6)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::{MailFailure, UNKNOWN, kinds};

    fn failure(reply: &str) -> MailFailure {
        MailFailure::from_reply("ses", &laravel::Error::msg(reply.to_owned()))
    }

    #[test]
    fn each_known_cause_has_a_fix_and_no_other_try() {
        for (reply, fix) in [
            ("MessageRejected: Email address is not verified.", "Verify the domain"),
            (
                "You can only send testing emails to your own email address",
                "Verify the domain",
            ),
            (
                "AccessDeniedException: User is not authorized to perform",
                "ses:SendRawEmail",
            ),
            (
                "UnrecognizedClientException: The security token is invalid",
                "The key is not correct",
            ),
            ("API key is invalid", "The key is not correct"),
            ("no providers in chain provided credentials", "Set AWS_ACCESS_KEY_ID"),
            (
                "the Resend mailer has no API key; set `RESEND_API_KEY`",
                "Set RESEND_API_KEY",
            ),
        ] {
            let failure = failure(reply);

            assert!(failure.fix.contains(fix), "{reply}: {failure}");
            assert!(failure.permanent, "{reply}");
        }
    }

    #[test]
    fn a_temporary_cause_gets_another_try() {
        for reply in [
            "TooManyRequestsException: Maximum sending rate exceeded.",
            "ServiceError: 500 InternalFailure",
            "dispatch failure: ConnectorError",
        ] {
            assert_eq!(failure(reply), UNKNOWN, "{reply}");
        }
    }

    #[test]
    fn the_kinds_hold_no_address_and_no_account() {
        let text = kinds(
            "MessageRejected: ana@example.com arn:aws:iam::123456789012:user/Ops AccessDeniedException(JoeError@example.com)",
        );

        assert_eq!(text, "AccessDeniedException, MessageRejected");
    }
}
