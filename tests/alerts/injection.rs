//! The event text comes from the monitored app, so an attacker controls it. Each sender shows it
//! as plain text: no mention, no link, no markup. A port of
//! `tests/Feature/Alerts/AlertMessageInjectionTest.php` and `AlertMailTextTest.php`.

use app::alerts::message::{AlertMessage, EventPart, IssuePart, ProjectPart, RulePart};
use app::alerts::senders::{discord, slack, telegram};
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

/// The notice of the limit is not a fact of the issue. It has a line of its own, outside a code
/// span, with a link to the issue list.
#[laravel::test]
fn each_channel_shows_the_notice_of_the_limit_with_a_link() {
    let mut alert = mail_message("Boom");
    alert.kind = "issue.threshold".to_owned();
    alert.data = json!({
        "count": 20,
        "window_minutes": 60,
        "rule_limit": { "alerts": 10, "cooldown_minutes": 30 },
    });
    let notice = alert.notice().unwrap();
    let (text, url) = (&notice.text, &notice.url);
    assert!(text.starts_with("This is alert 10 of 10 for this rule in 30 minutes."));
    assert!(url.ends_with("/projects/1/issues"));
    assert!(alert.facts().iter().all(|(_, value)| !value.contains("10 of 10")));

    let slack = slack::payload(&alert);
    let slack = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    assert!(slack.ends_with(&format!("\n\n{text} <{url}|See all the issues of the project>")));

    let discord = discord::payload(&alert);
    assert_eq!(
        discord["embeds"][0]["description"],
        format!("{text} [See all the issues of the project]({url})")
    );

    let telegram = telegram::text(&alert);
    assert!(telegram.ends_with(&format!("\n\n{text}\nSee all the issues of the project: {url}")));

    let mail = AlertMail::new(alert).text();
    assert!(mail.contains(&format!("\n\n{text}\nSee all the issues of the project: {url}\n\n")));
}
