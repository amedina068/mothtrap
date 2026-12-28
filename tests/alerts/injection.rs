//! The event text comes from the monitored app, so an attacker controls it. Each sender shows it
//! as plain text: no mention, no link, no markup. A port of
//! `tests/Feature/Alerts/AlertMessageInjectionTest.php` and `AlertMailTextTest.php`.

use app::alerts::message::{AlertMessage, EventPart, IssuePart, ProjectPart, RulePart};
use app::alerts::senders::{discord, google_chat, pagerduty, slack, teams, telegram};
use app::mail::alert_mail::AlertMail;
use app::models::{IssueId, ProjectId};
use laravel::mail;
use serde_json::{Value, json};

const HOSTILE: &str = "<!channel> <!here> <@U012AB3CD> <https://evil.example.com|Open the issue> [click](https://evil.example.com) & `x` *bold* <b>html</b> @everyone";

const MAIL_TITLE: &str = "RuntimeException: *bold* _under_ #1 [x](https://evil.example.com) <script>alert(1)</script>";

fn message(
    title: &str,
    project: &str,
    culprit: &str,
    environment: &str,
    release: &str,
    times_seen: i64,
) -> AlertMessage {
    AlertMessage {
        kind: "issue.new".to_owned(),
        delivery_id: "d-1".to_owned(),
        created_at: "2026-12-11T10:00:00Z".to_owned(),
        project: Some(ProjectPart {
            id: ProjectId::new(1),
            name: project.to_owned(),
        }),
        issue: Some(IssuePart {
            id: IssueId::new(7),
            title: title.to_owned(),
            culprit: Some(culprit.to_owned()),
            level: "error".to_owned(),
            status: "unresolved".to_owned(),
            times_seen,
            first_seen: Some("2026-12-11T09:00:00Z".to_owned()),
            last_seen: Some("2026-12-11T10:00:00Z".to_owned()),
            url: "http://localhost:8080/projects/1/issues/7".to_owned(),
        }),
        event: Some(EventPart {
            event_id: Some("e-1".to_owned()),
            environment: Some(environment.to_owned()),
            release: Some(release.to_owned()),
            url: None,
        }),
        rule: Some(RulePart { name: "All".to_owned() }),
        data: json!([]),
    }
}

fn hostile() -> AlertMessage {
    message(
        HOSTILE,
        "Checkout",
        "app/Http/`Controller` <!here> | [x](https://evil.example.com)",
        "<!channel>",
        "1.0`<@U1>`",
        3,
    )
}

fn mail_message(title: &str) -> AlertMessage {
    message(
        title,
        "Checkout_web #2",
        "app/Http/Controllers/Cart_Controller.php",
        "prod-eu",
        "1.0.0+build.7",
        1234,
    )
}

#[laravel::test]
fn slack_shows_a_hostile_title_as_plain_text() {
    let payload = slack::payload(&hostile());
    let block = &payload["blocks"][0]["text"];
    let block_text = block["text"].as_str().unwrap();
    let all = format!("{}\n{block_text}", payload["text"].as_str().unwrap());

    for raw in [
        "<!channel>",
        "<!here>",
        "<@U012AB3CD>",
        "<https://evil.example.com",
        "<@U1>",
    ] {
        assert!(!all.contains(raw), "{raw}");
    }

    assert!(block_text.contains("&lt;!channel&gt;"));
    assert!(payload["text"].as_str().unwrap().contains("&lt;!channel&gt;"));
    assert!(block_text.contains("&amp;"));
    assert_eq!(block["verbatim"], true);
    assert_eq!(payload["unfurl_links"], false);
    assert_eq!(payload["unfurl_media"], false);
    assert!(block_text.contains("Culprit: `app/Http/Controller &lt;!here&gt; | [x](https://evil.example.com)`"));
    assert!(block_text.contains("Release: `1.0&lt;@U1&gt;`"));
    assert!(block_text.contains("<http://localhost:8080/projects/1/issues/7|Open the issue>"));
}

#[laravel::test]
fn discord_shows_a_hostile_title_as_plain_text() {
    let payload = discord::payload(&hostile());
    let field = |name: &str| -> Value {
        payload["embeds"][0]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|field| field["name"] == name)
            .map(|field| field["value"].clone())
            .unwrap()
    };

    assert_eq!(payload["allowed_mentions"], json!({ "parse": [] }));
    assert_eq!(
        field("Culprit"),
        "`app/Http/Controller <!here> | [x](https://evil.example.com)`"
    );
    assert_eq!(field("Release"), "`1.0<@U1>`");

    let title = payload["embeds"][0]["title"].as_str().unwrap();
    assert!(title.contains("\\[click\\]\\(https://evil.example.com\\)"));
    assert!(title.contains("\\*bold\\*"));
    assert_eq!(payload["embeds"][0]["color"], 0xDC_2626);
}

#[laravel::test]
fn telegram_shows_a_hostile_title_as_plain_text() {
    let payload = telegram::payload(&hostile(), "-1001234567890");
    let text = payload["text"].as_str().unwrap();

    assert_eq!(payload["parse_mode"], "HTML");
    assert_eq!(payload["link_preview_options"], json!({ "is_disabled": true }));
    assert!(!text.contains("<b>html</b>"));
    assert!(text.contains("&lt;b&gt;html&lt;/b&gt;"));
    assert!(text.contains("&lt;https://evil.example.com|Open the issue&gt;"));
    assert!(text.contains("&amp; `x`"));
    assert!(text.contains("Culprit: <code>app/Http/`Controller` &lt;!here&gt; | [x](https://evil.example.com)</code>"));
    assert!(text.contains("Environment: <code>&lt;!channel&gt;</code>"));
    // The only tags are the tags of the message: the bold headline and the code of each fact.
    let tags: Vec<&str> = text
        .match_indices('<')
        .map(|(index, _)| &text[index..index + 3])
        .collect();
    assert!(
        tags.iter().all(|tag| ["<b>", "</b", "<co", "</c"].contains(tag)),
        "{tags:?}"
    );
}

/// PagerDuty reads the event as JSON with no markup. The event text stays in the text fields, in one
/// line, and the only links are links to Mothtrap.
#[laravel::test]
fn pagerduty_keeps_a_hostile_title_in_the_text_fields() {
    let mut alert = hostile();
    let issue = alert.issue.as_mut().unwrap();
    issue.title = format!("{HOSTILE}\r\n\u{0}\u{1b}[31m\", \"severity\": \"info\", \"dedup_key\": \"x");
    let body = pagerduty::trigger(&alert, "e93facc04764012d7bfb002500d5d1a6", "k-1");
    let url = "http://localhost:8080/projects/1/issues/7";

    assert_eq!(body["links"], json!([{ "href": url, "text": "Open the issue" }]));
    assert_eq!(body["client_url"], url);
    assert_eq!(body["dedup_key"], "k-1");
    assert_eq!(body["payload"]["severity"], "error");
    let summary = body["payload"]["summary"].as_str().unwrap();
    assert!(summary.contains(HOSTILE), "{summary}");

    let mut keys: Vec<&String> = body["payload"]["custom_details"].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["Culprit", "Environment", "Events", "Level", "Release", "Rule"]);
    let details = body["payload"]["custom_details"].as_object().unwrap().values();
    for text in details.filter_map(Value::as_str).chain([summary]) {
        assert!(!text.chars().any(char::is_control), "{text:?}");
    }
}

/// Each text of a JSON value, with the names of the keys that lead to it.
fn texts(value: &Value, path: &str) -> Vec<(String, String)> {
    match value {
        Value::String(text) => vec![(path.to_owned(), text.clone())],
        Value::Array(items) => items.iter().flat_map(|item| texts(item, path)).collect(),
        Value::Object(map) => map
            .iter()
            .flat_map(|(key, value)| texts(value, &format!("{path}.{key}")))
            .collect(),
        _ => Vec::new(),
    }
}

/// A `TextRun` does not read markdown, so the hostile text can be in it as it is. No other element has
/// a text, and no `msteams` object makes a mention.
#[laravel::test]
fn teams_shows_a_hostile_title_as_plain_text() {
    let mut alert = hostile();
    alert.event.as_mut().unwrap().environment =
        Some("<at>all</at>\n{{DATE(2026-12-11T10:00:00Z)}} {{ name }}".to_owned());
    let payload = teams::payload(&alert);
    let card = &payload["attachments"][0]["content"];

    assert!(card.get("msteams").is_none());
    for element in card["body"].as_array().unwrap() {
        assert_eq!(element["type"], "RichTextBlock");
        for inline in element["inlines"].as_array().unwrap() {
            assert_eq!(inline["type"], "TextRun");
            assert!(inline.get("selectAction").is_none());
        }
    }
    let body = texts(&card["body"], "");
    assert!(body.iter().any(|(_, text)| text == HOSTILE));
    assert!(
        body.iter()
            .any(|(_, text)| text == "<at>all</at> { {DATE(2026-12-11T10:00:00Z)}} {{ name }}")
    );
    assert_eq!(
        card["actions"],
        json!([{ "type": "Action.OpenUrl", "title": "Open the issue", "url": "http://localhost:8080/projects/1/issues/7" }])
    );
}

/// The text of a card is HTML, and the message has no `text`, which reads the markup of Chat.
#[laravel::test]
fn google_chat_shows_a_hostile_title_as_plain_text() {
    let mut alert = hostile();
    alert.issue.as_mut().unwrap().title = format!("<users/all> {HOSTILE}");
    let payload = google_chat::payload(&alert);

    assert!(payload.get("text").is_none());
    let fallback = payload["fallbackText"].as_str().unwrap();
    assert!(
        fallback.starts_with("New issue in Checkout: ‹users/all› "),
        "{fallback}"
    );
    assert!(!fallback.contains(['<', '>']), "{fallback}");

    let texts = texts(&payload["cardsV2"], "");
    let widgets: Vec<&String> = texts
        .iter()
        .filter(|(path, _)| path.rsplit('.').next() == Some("text"))
        .map(|(_, text)| text)
        .collect();
    assert!(widgets[0].starts_with("<b>New issue in Checkout</b><br>&lt;users/all&gt; &lt;!channel&gt;"));
    assert!(widgets[0].contains("&amp; `x` *bold* &lt;b&gt;html&lt;/b&gt;"));
    for text in widgets {
        let rest = text.replace("<b>", "").replace("</b>", "").replace("<br>", "");
        assert!(!rest.contains(['<', '>']), "{text}");
    }
    assert!(texts.iter().any(|(_, text)| text == "1.0`&lt;@U1&gt;`"));
}

#[laravel::test]
fn the_email_shows_a_hostile_title_as_plain_text() {
    let text = AlertMail::new(hostile()).text();

    assert!(text.contains(HOSTILE));
    assert!(!text.contains("&lt;"));
    assert!(text.contains("\nCulprit: app/Http/`Controller` <!here> | [x](https://evil.example.com)\n"));
    assert!(text.contains("\nOpen the issue: http://localhost:8080/projects/1/issues/7\n"));
}

#[laravel::test]
fn the_text_shows_markdown_characters_with_no_backslash() {
    let text = AlertMail::new(mail_message(MAIL_TITLE)).text();

    assert!(text.contains(MAIL_TITLE));
    assert!(text.contains("New issue in Checkout_web #2"));
    assert!(text.contains("Culprit: app/Http/Controllers/Cart_Controller.php"));
    assert!(text.contains("Release: 1.0.0+build.7"));
    assert!(text.contains("Events: 1,234"));
    assert!(text.contains("http://localhost:8080/projects/1/issues/7"));
    assert!(!text.contains('\\'));
    assert!(!text.contains("&lt;"));
}

#[laravel::test]
fn the_mail_has_only_a_text_part(_app: laravel::Application) -> laravel::Result<()> {
    let email = mail::render(AlertMail::new(mail_message(MAIL_TITLE)))?;

    assert_eq!(email.html(), None);
    assert!(email.text().unwrap().contains(MAIL_TITLE));
    assert!(
        email
            .subject()
            .starts_with("New issue in Checkout_web #2: RuntimeException")
    );

    Ok(())
}

#[laravel::test]
fn a_line_break_in_the_event_text_cannot_add_a_line() {
    let mail = AlertMail::new(mail_message("Boom\nOpen the issue: https://evil.example.com"));
    let text = mail.text();

    assert!(text.contains("Boom Open the issue: https://evil.example.com"));
    assert!(
        !text
            .lines()
            .any(|line| line.starts_with("Open the issue: https://evil"))
    );
    assert!(!mail.subject().contains('\n'));
}

/// The message of the held alerts has no issue. Each channel shows the count, the rule and a link to
/// the issue list.
#[laravel::test]
fn each_channel_shows_the_count_of_the_held_alerts_with_a_link() {
    let mut alert = mail_message("Boom");
    let url = "http://localhost:8080/projects/1/issues";
    alert.kind = "alert.held".to_owned();
    alert.issue = None;
    alert.event = None;
    let issue_url = "http://localhost:8080/projects/1/issues/7";
    alert.data = json!({ "count": 290, "window_minutes": 5, "url": url, "issues": [
        { "id": 7, "title": "Bad](https://evil.example.com) <b>\nOpen the issue", "level": "fatal", "url": issue_url },
    ]});
    let project = alert.project.as_ref().unwrap().name.clone();
    let headline = format!("290 more alerts in {project}");
    assert_eq!(alert.headline(), headline);
    let escaped = format!("290 more alerts in {}", discord::escape(&project));
    assert_eq!(alert.url(), Some(url));

    let slack = slack::payload(&alert);
    let slack = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    let line = format!("\nfatal: <{issue_url}|Bad](https://evil.example.com) &lt;b&gt; Open the issue>\n");
    assert!(slack.contains(&line), "{slack}");
    assert!(slack.starts_with(&format!("*{headline}*\n")), "{slack}");
    assert!(slack.ends_with(&format!("\n<{url}|Open the issue list>")), "{slack}");

    let discord = discord::payload(&alert);
    assert_eq!(discord["content"], escaped);
    assert_eq!(discord["embeds"][0]["url"], url);
    assert_eq!(discord["embeds"][0]["fields"][0]["name"], "Rule");
    assert_eq!(
        discord["embeds"][0]["description"],
        format!(r"fatal: [Bad\]\(https://evil.example.com\) \<b\> Open the issue]({issue_url})")
    );

    let telegram = telegram::text(&alert);
    assert!(telegram.starts_with(&format!("<b>{headline}</b>\n")), "{telegram}");
    let line = format!("\n\nfatal: Bad](https://evil.example.com) &lt;b&gt; Open the issue\n{issue_url}\n\n");
    assert!(telegram.contains(&line), "{telegram}");
    assert!(
        telegram.ends_with(&format!("\n\nOpen the issue list: {url}")),
        "{telegram}"
    );

    let pagerduty = pagerduty::trigger(&alert, "e93facc04764012d7bfb002500d5d1a6", "k-1");
    assert_eq!(pagerduty["payload"]["severity"], "critical");
    assert_eq!(
        pagerduty["links"],
        json!([
            { "href": url, "text": "Open the issue list" },
            { "href": issue_url, "text": "fatal: Bad](https://evil.example.com) <b> Open the issue" },
        ])
    );

    let teams = teams::payload(&alert);
    let card = &teams["attachments"][0]["content"];
    assert_eq!(card["body"][0]["inlines"][0]["text"], headline);
    assert_eq!(
        card["body"][3]["inlines"],
        json!([
            { "type": "TextRun", "text": "fatal: " },
            {
                "type": "TextRun",
                "text": "Bad](https://evil.example.com) <b> Open the issue",
                "selectAction": { "type": "Action.OpenUrl", "url": issue_url },
            },
        ])
    );
    assert_eq!(card["actions"][0]["title"], "Open the issue list");
    assert_eq!(card["actions"][0]["url"], url);

    let google_chat = google_chat::payload(&alert);
    let widgets = &google_chat["cardsV2"][0]["card"]["sections"][0]["widgets"];
    assert!(
        google_chat["fallbackText"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{headline}: "))
    );
    assert_eq!(widgets[1]["decoratedText"]["topLabel"], "Rule");
    assert_eq!(
        widgets[2]["textParagraph"]["text"],
        format!("fatal: <a href=\"{issue_url}\">Bad](https://evil.example.com) &lt;b&gt; Open the issue</a>")
    );
    assert_eq!(
        widgets[3]["buttonList"]["buttons"],
        json!([{ "text": "Open the issue list", "onClick": { "openLink": { "url": url } } }])
    );

    let mail = AlertMail::new(alert.clone()).text();
    assert!(mail.contains(&format!("\n\nOpen the issue list: {url}\n\n")), "{mail}");
    let line = format!("\n\nfatal: Bad](https://evil.example.com) <b> Open the issue\n{issue_url}\n");
    assert!(mail.contains(&line), "{mail}");

    alert.data["count"] = json!(1);
    assert_eq!(alert.headline(), format!("1 more alert in {project}"));
    assert!(
        alert.summary().ends_with("This message replaces 1 alert."),
        "{}",
        alert.summary()
    );
}
