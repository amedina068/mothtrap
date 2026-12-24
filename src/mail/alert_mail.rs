//! The plain-text email of an alert.
//!
//! The alert is plain text, so the event text needs no escape: a mail client does not render
//! Markdown or HTML in a `text/plain` part. Each run of white space in the event text becomes one
//! space, so the text cannot add a line, for example a false "Open the issue" link.

use std::fmt::Write as _;

use laravel::mail::{Mailable, Message};

use crate::alerts::message::{AlertMessage, KIND_HELD};
use crate::alerts::text;

pub struct AlertMail {
    pub alert: AlertMessage,
}

impl AlertMail {
    pub fn new(alert: AlertMessage) -> Self {
        Self { alert }
    }

    /// `<headline>: <summary>`, at most 180 columns. The mail of the held alerts has the name of the
    /// rule in place of the summary. A line break becomes a space, because a mail header cannot hold
    /// one.
    pub fn subject(&self) -> String {
        let detail = match &self.alert.rule {
            Some(rule) if self.alert.kind == KIND_HELD => rule.name.clone(),
            _ => self.alert.summary(),
        };
        let subject = text::limit(&format!("{}: {detail}", self.alert.headline()), 180);

        if subject.contains(['\r', '\n']) {
            text::one_line(&subject)
        } else {
            subject
        }
    }

    /// The text body, with the lines of the PHP view `mail/alert.blade.php`.
    pub fn text(&self) -> String {
        let mut body = format!(
            "{}\n\n{}\n\n",
            text::one_line(&self.alert.headline()),
            text::one_line(&self.alert.summary())
        );

        for (label, value) in self.alert.facts() {
            let _ = writeln!(body, "{label}: {}", text::one_line(&value));
        }

        for issue in self.alert.held_issues() {
            let _ = write!(body, "\n{}: {}\n{}\n", issue.level, issue.short_title(), issue.url);
        }

        if let Some(url) = self.alert.url().filter(|url| !url.is_empty()) {
            let _ = write!(body, "\n{}: {url}\n", self.alert.url_label());
        }

        body.push_str("\nYou get this email because a Mothtrap alert rule sends to this address.\n");

        body
    }
}

impl Mailable for AlertMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text()))
    }
}
