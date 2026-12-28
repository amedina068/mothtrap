//! The payload of a Google Chat incoming webhook: one card, and a plain text for the notification of
//! a phone.
//!
//! The event text comes from the monitored app. The text of a card is HTML with a few tags, so each
//! value escapes `&`, `<` and `>`. The only tags are the tags of this module. `text` of a message
//! reads the markup of Chat, which has no documented escape, so the message has no `text`. `fallbackText` is
//! the plain text that Chat shows when it cannot show the card.
//!
//! The message has no thread. A reply in a thread notifies only the people who follow the thread, so
//! nobody would see that an old issue came back.

use serde_json::{Value, json};

use crate::alerts::message::AlertMessage;
use crate::alerts::text::card_line;

/// The most UTF-16 units of each part, before the escape. An escaped unit has at most 5 bytes, so
/// the texts of a card have less than 12 KB: 5 × (256 + 512 + 4 × 400) for an issue. The limit of a
/// message is 32,000 bytes.
const HEADLINE_LENGTH: usize = 256;
const SUMMARY_LENGTH: usize = 512;
const FACT_LENGTH: usize = 400;

pub fn payload(message: &AlertMessage) -> Value {
    let headline = card_line(&message.headline(), HEADLINE_LENGTH);
    let summary = card_line(&message.summary(), SUMMARY_LENGTH);
    let mut widgets = vec![paragraph(&format!(
        "<b>{}</b><br>{}",
        escape(&headline),
        escape(&summary)
    ))];

    for (label, value) in message.facts() {
        let value = card_line(&value, FACT_LENGTH);

        // Chat needs a text in this widget.
        if !value.is_empty() {
            widgets.push(json!({
                "decoratedText": { "topLabel": label, "text": escape(&value), "wrapText": true },
            }));
        }
    }

    let issues: Vec<String> = message
        .held_issues()
        .iter()
        .map(|issue| {
            format!(
                "{}: <a href=\"{}\">{}</a>",
                escape(&card_line(&issue.level, 20)),
                escape(&issue.url).replace('"', "&quot;"),
                escape(&card_line(&issue.short_title(), HEADLINE_LENGTH))
            )
        })
        .collect();

    if !issues.is_empty() {
        widgets.push(paragraph(&issues.join("<br>")));
    }

    if let Some(url) = message.url() {
        widgets.push(json!({
            "buttonList": { "buttons": [
                { "text": message.url_label(), "onClick": { "openLink": { "url": url } } },
            ] },
        }));
    }

    json!({
        "fallbackText": no_markup(&format!("{headline}: {summary}")),
        "cardsV2": [{ "cardId": "alert", "card": { "sections": [{ "widgets": widgets }] } }],
    })
}

fn paragraph(html: &str) -> Value {
    json!({ "textParagraph": { "text": html } })
}

/// The three characters that the HTML of a card reads as markup.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The text with other brackets. Chat does not read markup in `fallbackText`. If that changes, no
/// text can make a mention (`<users/all>`) or a named link (`<https://x|y>`).
fn no_markup(text: &str) -> String {
    text.replace('<', "‹").replace('>', "›")
}
