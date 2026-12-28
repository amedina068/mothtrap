//! The Slack, Discord, webhook and email bodies must stay byte-identical to the PHP app.
//! `tests/fixtures/alerts/golden-payloads.json` holds the bodies that the PHP code (`php-final`)
//! made for five messages. The file is a fixed record. Change it by hand when a body changes.

use app::alerts::message::AlertMessage;
use app::alerts::senders::{discord, google_chat, slack, teams, telegram, webhook};
use app::alerts::{json, signature};
use app::mail::alert_mail::AlertMail;
use serde_json::Value;

fn cases() -> Vec<(String, Value)> {
    let text = include_str!("../fixtures/alerts/golden-payloads.json");
    let golden: Value = serde_json::from_str(text).expect("the golden file is JSON");

    golden["cases"]
        .as_object()
        .expect("cases")
        .iter()
        .map(|(name, case)| (name.clone(), case.clone()))
        .collect()
}

fn message(case: &Value) -> AlertMessage {
    serde_json::from_str(case["message"].as_str().unwrap()).expect("the message decodes")
}

#[laravel::test]
fn the_golden_file_has_each_case() {
    let names: Vec<String> = cases().into_iter().map(|(name, _)| name).collect();

    assert_eq!(
        names,
        [
            "new_issue",
            "threshold_injection",
            "regression_fatal",
            "debug_no_rule",
            "test"
        ]
    );
}

#[laravel::test]
fn the_message_encodes_as_the_php_array() {
    for (name, case) in cases() {
        assert_eq!(
            json::encode(&message(&case)).unwrap(),
            case["message"].as_str().unwrap(),
            "{name}"
        );
    }
}

#[laravel::test]
fn the_slack_payload_is_byte_identical() {
    for (name, case) in cases() {
        let body = json::encode(&slack::payload(&message(&case))).unwrap();

        assert_eq!(body, case["slack"].as_str().unwrap(), "{name}");
    }
}

#[laravel::test]
fn the_discord_payload_is_byte_identical() {
    for (name, case) in cases() {
        let body = json::encode(&discord::payload(&message(&case))).unwrap();

        assert_eq!(body, case["discord"].as_str().unwrap(), "{name}");
    }
}

#[laravel::test]
fn the_webhook_body_and_signature_are_byte_identical() {
    for (name, case) in cases() {
        let message = message(&case);
        let body = webhook::body(&message).unwrap();

        assert_eq!(body, case["webhook"].as_str().unwrap(), "{name}");
        assert_eq!(
            signature::sign("1765706400", &body, "whsec_golden"),
            case["webhook_signature"].as_str().unwrap(),
            "{name}"
        );
        assert!(signature::verify(
            case["webhook_signature"].as_str().unwrap(),
            "1765706400",
            &body,
            "whsec_golden"
        ));

        let headers = webhook::headers(&message, &body, "whsec_golden", 1_765_706_400);
        let header = |key: &str| {
            headers
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };

        assert_eq!(header("User-Agent"), Some("mothtrap-webhook/1.0"));
        // The headers of v0.4.0 have the same values until v1.0.0.
        for prefix in ["X-Mothtrap-", "X-Mothtrap-"] {
            assert_eq!(header(&format!("{prefix}Event")), Some(message.kind.as_str()));
            assert_eq!(header(&format!("{prefix}Delivery")), Some(message.delivery_id.as_str()));
            assert_eq!(header(&format!("{prefix}Timestamp")), Some("1765706400"));
            assert_eq!(
                header(&format!("{prefix}Signature")),
                case["webhook_signature"].as_str()
            );
        }
    }
}

/// The PHP app had no Telegram channel, so `golden-telegram.json` is the record of the first Rust
/// version. It holds the body of each case of the PHP file for the chat `-1001234567890`.
#[laravel::test]
fn the_telegram_payload_matches_its_golden_record() {
    let golden: Value = serde_json::from_str(include_str!("../fixtures/alerts/golden-telegram.json"))
        .expect("the Telegram golden file is JSON");
    let names: Vec<String> = cases().into_iter().map(|(name, _)| name).collect();
    let telegram_names: Vec<String> = golden["cases"].as_object().expect("cases").keys().cloned().collect();

    assert_eq!(telegram_names, names);

    for (name, case) in cases() {
        let body = json::encode(&telegram::payload(&message(&case), "-1001234567890")).unwrap();

        assert_eq!(body, golden["cases"][&name].as_str().unwrap(), "{name}");
    }
}

/// `golden-cards.json` is the record of the first cards of Teams and Google Chat. The Teams cards pass
/// the official schema of Adaptive Cards, so check a changed card with the schema again.
#[laravel::test]
fn the_teams_and_google_chat_cards_match_their_golden_record() {
    let golden: Value =
        serde_json::from_str(include_str!("../fixtures/alerts/golden-cards.json")).expect("the golden file is JSON");

    for (name, case) in cases() {
        let message = message(&case);

        assert_eq!(teams::payload(&message), golden["teams"][&name], "{name}");
        assert_eq!(google_chat::payload(&message), golden["google_chat"][&name], "{name}");
    }
}

#[laravel::test]
fn the_mail_subject_and_text_are_byte_identical() {
    for (name, case) in cases() {
        let mail = AlertMail::new(message(&case));

        assert_eq!(mail.subject(), case["mail_subject"].as_str().unwrap(), "{name}");
        assert_eq!(mail.text(), case["mail_text"].as_str().unwrap(), "{name}");
    }
}

#[laravel::test]
fn a_changed_body_fails_the_signature() {
    let signature = signature::sign("1765706400", "{}", "whsec_golden");

    assert!(!signature::verify(&signature, "1765706400", "{ }", "whsec_golden"));
    assert!(!signature::verify(&signature, "1765706401", "{}", "whsec_golden"));
    assert!(!signature::verify(&signature, "1765706400", "{}", "whsec_other"));
    assert!(!signature::verify("md5=00", "1765706400", "{}", "whsec_golden"));
}
