//! The payload of a Microsoft Teams workflow: a message with one Adaptive Card.
//!
//! The workflow has the trigger "When a Teams webhook request is received". The card has version
//! 1.2, the first version with `RichTextBlock`. Teams supports it on desktop and on mobile.
//!
//! The event text comes from the monitored app. `TextBlock` and `FactSet` read markdown, and
//! the documentation of Microsoft gives no escape for it. So each text is a `TextRun`, which does not read markdown. A
//! mention needs `msteams.entities`, and the card never has it. The cuts keep the message under the
//! limit of Teams, which is 28 KB.

use serde_json::{Value, json};

use crate::alerts::message::AlertMessage;
use crate::alerts::text::card_line;

/// The most UTF-16 units of each part. A unit has at most 3 bytes, so the texts of a card have less
/// than 8 KB: 3 × (256 + 512 + 4 × 400) for an issue.
const HEADLINE_LENGTH: usize = 256;
const SUMMARY_LENGTH: usize = 512;
const FACT_LENGTH: usize = 400;

pub fn payload(message: &AlertMessage) -> Value {
    let headline = json!({
        "type": "TextRun",
        "text": plain(&message.headline(), HEADLINE_LENGTH),
        "weight": "Bolder",
        "size": "Medium",
    });
    let mut body = vec![block(&[headline], "Default")];
    let summary = plain(&message.summary(), SUMMARY_LENGTH);

    // A text of only spaces is empty here. A `TextRun` needs a text, and a workflow does not tell
    // that Teams refused the card.
    if !summary.is_empty() {
        body.push(block(&[run(&summary)], "Small"));
    }

    let facts = message
        .facts()
        .into_iter()
        .map(|(label, value)| (label, plain(&value, FACT_LENGTH)))
        .filter(|(_, value)| !value.is_empty());

    for (index, (label, value)) in facts.enumerate() {
        let label = json!({ "type": "TextRun", "text": format!("{label}: "), "isSubtle": true });
        let spacing = if index == 0 { "Medium" } else { "None" };

        body.push(block(&[label, run(&value)], spacing));
    }

    for (index, issue) in message.held_issues().iter().enumerate() {
        let title = plain(&issue.short_title(), HEADLINE_LENGTH);
        let link = json!({
            "type": "TextRun",
            "text": if title.is_empty() { "(no title)" } else { &title },
            "selectAction": { "type": "Action.OpenUrl", "url": issue.url },
        });
        let spacing = if index == 0 { "Medium" } else { "None" };

        body.push(block(&[run(&format!("{}: ", plain(&issue.level, 20))), link], spacing));
    }

    let mut card = json!({
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "type": "AdaptiveCard",
        "version": "1.2",
        "body": body,
    });

    if let Some(url) = message.url() {
        card["actions"] = json!([{ "type": "Action.OpenUrl", "title": message.url_label(), "url": url }]);
    }

    json!({
        "type": "message",
        "attachments": [{
            "contentType": "application/vnd.microsoft.card.adaptive",
            "contentUrl": null,
            "content": card,
        }],
    })
}

/// What to do after the workflow refused a request. The default trigger setting of a new flow can
/// ask for a login, and Mothtrap has no login.
pub fn refusal_fix(status: u16) -> &'static str {
    match status {
        401 | 403 => {
            "Open the workflow, and let \"Anyone\" trigger it. Then copy its webhook URL again and save it in this channel."
        }
        _ => "Copy the webhook URL of the workflow again and save it in this channel.",
    }
}

fn block(inlines: &[Value], spacing: &str) -> Value {
    json!({ "type": "RichTextBlock", "inlines": inlines, "spacing": spacing })
}

fn run(text: &str) -> Value {
    json!({ "type": "TextRun", "text": text })
}

/// One line of event text. An Adaptive Card replaces `{{DATE(...)}}` and `{{TIME(...)}}` with a
/// date, so a space breaks these two forms. Other braces stay, because an error text can have them.
fn plain(value: &str, max: usize) -> String {
    card_line(value, max)
        .replace("{{DATE(", "{ {DATE(")
        .replace("{{TIME(", "{ {TIME(")
}
