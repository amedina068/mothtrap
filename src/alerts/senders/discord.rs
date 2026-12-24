//! The payload of a Discord webhook: one embed.
//!
//! The event text comes from the monitored app. `allowed_mentions` stops each ping. The title
//! and the description escape the markdown characters, and each field is one code span with no
//! backtick. Then the text cannot make a masked link.

use serde_json::{Map, Value, json};

use crate::alerts::message::AlertMessage;
use crate::alerts::text;

/// The embed color of a level.
pub fn color(level: &str) -> u32 {
    match level {
        "fatal" | "critical" => 0xB9_1C1C,
        "error" => 0xDC_2626,
        "warning" => 0xD9_7706,
        "debug" => 0x73_7373,
        _ => 0x25_63EB,
    }
}

pub fn payload(message: &AlertMessage) -> Value {
    let fields: Vec<Value> = message
        .facts()
        .into_iter()
        .map(|(label, value)| {
            json!({
                "name": label,
                "value": format!("`{}`", text::limit(&value.replace('`', ""), 1000)),
                "inline": true,
            })
        })
        .collect();

    let mut embed = Map::new();
    embed.insert("title".to_owned(), json!(text::limit(&escape(&message.summary()), 250)));

    if let Some(url) = message.url() {
        embed.insert("url".to_owned(), json!(url));
    }

    let issues: Vec<String> = message
        .held_issues()
        .iter()
        .map(|issue| {
            format!(
                "{}: [{}]({})",
                escape(&issue.level),
                escape(&issue.short_title()),
                issue.url
            )
        })
        .collect();

    if !issues.is_empty() {
        embed.insert("description".to_owned(), json!(issues.join("\n")));
    }

    embed.insert("color".to_owned(), json!(color(message.level().unwrap_or("info"))));

    if !fields.is_empty() {
        embed.insert("fields".to_owned(), Value::Array(fields));
    }

    json!({
        "content": escape(&message.headline()),
        "allowed_mentions": { "parse": [] },
        "embeds": [embed],
    })
}

/// Puts a backslash before each markdown character of Discord.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for character in text.chars() {
        if matches!(
            character,
            '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '[' | ']' | '(' | ')' | '#' | '<' | '-'
        ) {
            escaped.push('\\');
        }

        escaped.push(character);
    }

    escaped
}
