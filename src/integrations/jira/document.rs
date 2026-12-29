//! The body of a ticket as an Atlassian document (ADF), the format of a Jira description.
//!
//! Jira does not read Markdown in a description. The body of a ticket is the draft of
//! `services::issue_tickets`, which a member can change. So [`from_markdown`] reads the Markdown that
//! the draft uses: paragraphs, `**bold**`, code spans, links and fenced code blocks. Any other
//! Markdown stays as text, so nothing gets lost.

use serde_json::{Value, json};

const FENCE: &str = "```";

/// The most bytes between the start and the end of a mark. A longer mark stays as text, so a long line
/// with many open marks takes no long time.
const MAX_MARK_BYTES: usize = 2_048;

/// The Atlassian document of the text.
pub fn from_markdown(text: &str) -> Value {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut lines = text.lines();

    while let Some(line) = lines.next() {
        if line.starts_with(FENCE) {
            push_paragraph(&mut blocks, &mut paragraph);
            let code: Vec<&str> = lines.by_ref().take_while(|line| !line.starts_with(FENCE)).collect();
            blocks.push(code_block(&code.join("\n")));
        } else if line.trim().is_empty() {
            push_paragraph(&mut blocks, &mut paragraph);
        } else {
            paragraph.push(line);
        }
    }

    push_paragraph(&mut blocks, &mut paragraph);

    json!({ "type": "doc", "version": 1, "content": blocks })
}

fn push_paragraph(blocks: &mut Vec<Value>, lines: &mut Vec<&str>) {
    if lines.is_empty() {
        return;
    }

    let mut content = Vec::new();

    for (index, line) in lines.drain(..).enumerate() {
        if index > 0 {
            content.push(json!({ "type": "hardBreak" }));
        }

        push_inline(&mut content, line);
    }

    blocks.push(json!({ "type": "paragraph", "content": content }));
}

/// A text node cannot be empty, so an empty block has no content.
fn code_block(code: &str) -> Value {
    if code.is_empty() {
        return json!({ "type": "codeBlock" });
    }

    json!({ "type": "codeBlock", "content": [{ "type": "text", "text": code }] })
}

/// Adds the nodes of one line. An open mark with no end stays as text.
fn push_inline(content: &mut Vec<Value>, line: &str) {
    let mut plain = String::new();
    let mut rest = line;

    while let Some(char) = rest.chars().next() {
        if let Some((node, length)) = marked(rest) {
            push_text(content, &mut plain);
            content.push(node);
            rest = &rest[length..];
        } else {
            plain.push(char);
            rest = &rest[char.len_utf8()..];
        }
    }

    push_text(content, &mut plain);
}

fn push_text(content: &mut Vec<Value>, plain: &mut String) {
    if !plain.is_empty() {
        content.push(json!({ "type": "text", "text": std::mem::take(plain) }));
    }
}

/// The node of the mark at the start of the text, and the bytes that it takes.
fn marked(text: &str) -> Option<(Value, usize)> {
    if let Some(code) = between(text, "`", "`") {
        return Some((node(code, &json!({ "type": "code" })), code.len() + 2));
    }

    if let Some(bold) = between(text, "**", "**") {
        return Some((node(bold, &json!({ "type": "strong" })), bold.len() + 4));
    }

    let label = between(text, "[", "](")?;
    let url = between(&text[label.len() + 1..], "](", ")")?;

    (url.starts_with("https://") || url.starts_with("http://")).then(|| {
        (
            node(label, &json!({ "type": "link", "attrs": { "href": url } })),
            label.len() + url.len() + 4,
        )
    })
}

/// The text between the start and the end mark, when it is not empty.
fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let inside = text.strip_prefix(start)?;

    inside
        .as_bytes()
        .windows(end.len())
        .take(MAX_MARK_BYTES)
        .position(|bytes| bytes == end.as_bytes())
        .map(|length| &inside[..length])
        .filter(|text| !text.is_empty())
}

fn node(text: &str, mark: &Value) -> Value {
    json!({ "type": "text", "text": text, "marks": [mark] })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraph(text: &str) -> Value {
        let document = from_markdown(text);
        assert_eq!(document["content"].as_array().map(Vec::len), Some(1), "{document}");

        document["content"][0]["content"].clone()
    }

    #[test]
    fn the_draft_of_a_ticket_keeps_its_parts() {
        let draft = "Mothtrap issue [MOTH-7](https://errors.example.com/projects/1/issues/7)\n\n\
                     **Error:** `Card declined`\n**Events:** 3 · **Release:** `1.0`\n\n\
                     App frames (newest first):\n\n```\napp/Pay.php:44  charge\n\napp/Cart.php:9\n```";

        assert_eq!(
            from_markdown(draft),
            json!({ "type": "doc", "version": 1, "content": [
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Mothtrap issue " },
                    { "type": "text", "text": "MOTH-7", "marks": [
                        { "type": "link", "attrs": { "href": "https://errors.example.com/projects/1/issues/7" } },
                    ] },
                ] },
                { "type": "paragraph", "content": [
                    { "type": "text", "text": "Error:", "marks": [{ "type": "strong" }] },
                    { "type": "text", "text": " " },
                    { "type": "text", "text": "Card declined", "marks": [{ "type": "code" }] },
                    { "type": "hardBreak" },
                    { "type": "text", "text": "Events:", "marks": [{ "type": "strong" }] },
                    { "type": "text", "text": " 3 · " },
                    { "type": "text", "text": "Release:", "marks": [{ "type": "strong" }] },
                    { "type": "text", "text": " " },
                    { "type": "text", "text": "1.0", "marks": [{ "type": "code" }] },
                ] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "App frames (newest first):" }] },
                { "type": "codeBlock", "content": [
                    { "type": "text", "text": "app/Pay.php:44  charge\n\napp/Cart.php:9" },
                ] },
            ] })
        );
    }

    #[test]
    fn other_markdown_and_an_open_mark_stay_as_text() {
        for text in [
            "- one **open",
            "a ` b",
            "[label](javascript:alert(1))",
            "[label] (https://example.com)",
            "`` and ****",
            "# Title é 🦋 [",
        ] {
            assert_eq!(paragraph(text), json!([{ "type": "text", "text": text }]), "{text}");
        }
    }

    #[test]
    fn an_empty_body_and_an_open_fence_give_a_valid_document() {
        assert_eq!(
            from_markdown(" \n\n"),
            json!({ "type": "doc", "version": 1, "content": [] })
        );
        assert_eq!(
            from_markdown("```\nlast")["content"],
            json!([{ "type": "codeBlock", "content": [{ "type": "text", "text": "last" }] }])
        );
        assert_eq!(from_markdown("```\n```")["content"], json!([{ "type": "codeBlock" }]));
    }
}
