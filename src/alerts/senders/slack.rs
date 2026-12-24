//! The payload of a Slack incoming webhook.
//!
//! The event text comes from the monitored app. The payload escapes `&`, `<` and `>`, so the text
//! cannot make a mention (`<!channel>`, `<@U123>`) or a link (`<https://x|y>`). A fact in a code
//! span has no backtick, so it cannot close the span. `verbatim` stops the automatic links and
//! mentions of Slack.

use serde_json::{Value, json};

use crate::alerts::message::{AlertMessage, NOTICE_LINK};

pub fn payload(message: &AlertMessage) -> Value {
    let headline = message.headline();
    let summary = message.summary();
    let mut lines = vec![format!("*{}*", escape(&headline)), escape(&summary)];

    for (label, value) in message.facts() {
        lines.push(format!("{label}: `{}`", escape(&value.replace('`', ""))));
    }

    if let Some(url) = message.url() {
        lines.push(format!("<{}|Open the issue>", escape(url)));
    }

    if let Some(notice) = message.notice() {
        lines.push(format!(
            "\n{} <{}|{NOTICE_LINK}>",
            escape(&notice.text),
            escape(&notice.url)
        ));
    }

    json!({
        "text": escape(&format!("{headline}: {summary}")),
        "unfurl_links": false,
        "unfurl_media": false,
        "blocks": [
            { "type": "section", "text": { "type": "mrkdwn", "text": lines.join("\n"), "verbatim": true } },
        ],
    })
}

/// The three characters that Slack reads as control characters.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
