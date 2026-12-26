//! Why Amazon SES or Resend did not take an email.

/// Why the mail service did not take an email.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFailure {
    /// What to correct, when the reply of the service tells it. It is never the reply itself, which
    /// can repeat an address.
    pub hint: Option<&'static str>,
}

/// What to correct for each known text in a reply of SES or Resend.
const HINTS: [(&[&str], &str); 4] = [
    (
        &["not verified", "NotVerified"],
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
    (&["RESEND_API_KEY"], "Set RESEND_API_KEY."),
];

fn hint(error: &laravel::Error) -> Option<&'static str> {
    let text = error.chain().map(ToString::to_string).collect::<Vec<_>>().join("\n");

    HINTS
        .iter()
        .find(|(signs, _)| signs.iter().any(|sign| text.contains(sign)))
        .map(|(_, hint)| *hint)
}

impl MailFailure {
    pub fn from_error(error: &laravel::Error) -> Self {
        Self { hint: hint(error) }
    }

    /// Whether another try cannot succeed: a person must correct the settings first.
    pub fn is_permanent(&self) -> bool {
        self.hint.is_some()
    }
}
