//! The default PII rules against the shared tables of the Mothtrap SDKs: the key names, the usual
//! messages, the token forms, and the forms of a key with a value in a text. No text has a real
//! secret. The tests join the tokens from two parts, so that a secret scanner does not report them.

#![expect(clippy::unwrap_used, reason = "the test helpers stop the test on the first failure")]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use ingest_core::model::{Event, FILTERED};
use ingest_core::scrub::Scrubber;
use serde_json::{Map, Value, json};

fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/scrub");
    serde_json::from_str(&fs::read_to_string(path.join(name)).unwrap()).unwrap()
}

fn event(fields: Value) -> Event {
    let mut base = json!({
        "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
        "timestamp": "2026-12-24T10:40:00.000000Z",
        "received_at": "2026-12-24T10:40:00.120000Z",
        "platform": "php",
        "level": "error",
        "source": {"protocol": "rustybar", "endpoint": "batch"},
    });
    let Value::Object(fields) = fields else {
        unreachable!("the test event is an object");
    };
    base.as_object_mut().unwrap().extend(fields);
    serde_json::from_value(base).unwrap()
}

fn scrub_with(scrubber: &Scrubber, fields: Value) -> Value {
    serde_json::to_value(scrubber.scrub(event(fields)).unwrap()).unwrap()
}

fn scrub(fields: Value) -> Value {
    scrub_with(&Scrubber::defaults(), fields)
}

fn message(text: &str) -> String {
    message_with(&Scrubber::defaults(), text)
}

fn message_with(scrubber: &Scrubber, text: &str) -> String {
    let scrubbed = scrub_with(scrubber, json!({"message": {"formatted": text}}));
    scrubbed["message"]["formatted"].as_str().unwrap().to_owned()
}

/// Each case is a text and the text after the rules.
fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(text, expected)| {
            let actual = message(text);
            (actual != *expected).then(|| format!("{text}\n   expected {expected}\n   actual   {actual}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn names(table: &Value, list: &str) -> Vec<String> {
    serde_json::from_value(table[list].clone()).unwrap()
}

/// The names of the table whose value the scrubber keeps.
fn kept(names: &[String]) -> Vec<String> {
    let extra: Map<String, Value> = names.iter().map(|name| (name.clone(), json!("x"))).collect();
    let scrubbed = scrub(json!({"extra": extra}));
    names
        .iter()
        .filter(|name| scrubbed["extra"][name.as_str()] == "x")
        .cloned()
        .collect()
}

#[test]
fn the_key_table_of_the_sdks() {
    let table = fixture("keys.json");
    assert_eq!(kept(&names(&table, "filtered")), Vec::<String>::new(), "a secret stays");
    for list in ["sent", "user_stays"] {
        let names = names(&table, list);
        assert_eq!(kept(&names), names, "{list}");
    }
}

/// `ssn` is a word in `userssn` and not in `className`, and `secretary` is not a `secret`.
#[test]
fn a_short_word_in_a_usual_word_is_not_a_secret() {
    let table = fixture("short-words.json");
    assert_eq!(kept(&names(&table, "filtered")), Vec::<String>::new(), "a secret stays");
    let stays = names(&table, "stays");
    assert_eq!(kept(&stays), stays);
}

/// The app decides to send these fields, and the SDK has the options for them. So the server has no
/// rule for them.
#[test]
fn the_server_keeps_the_fields_of_the_user() {
    let table = fixture("keys.json");
    for list in [
        "user_name_option",
        "user_email_option",
        "user_ip_option",
        "user_contact_filtered",
    ] {
        let names = names(&table, list);
        assert_eq!(kept(&names), names, "{list}");
    }
}

#[test]
fn the_parent_tells_that_a_code_or_a_key_is_usual() {
    let scrubbed = scrub(json!({
        "extra": {
            "country": {"code": "MX"},
            "paymentError": {"code": "card_declined"},
            "errors": [{"code": "E1"}, {"code": "E2"}],
            "sort": {"key": "price"},
            "coupon": {"code": "SAVE10"},
            "redis": {"key": "k"},
            "country[code]": "MX",
            "coupon[code]": "SAVE10",
        },
        "contexts": {"exception": {"code": 1045}, "login": {"code": "123456"}},
    }));
    let extra = &scrubbed["extra"];

    assert_eq!(extra["country"]["code"], "MX");
    assert_eq!(extra["paymentError"]["code"], "card_declined");
    assert_eq!(extra["errors"], json!([{"code": "E1"}, {"code": "E2"}]));
    assert_eq!(extra["sort"]["key"], "price");
    assert_eq!(extra["country[code]"], "MX");
    assert_eq!(extra["coupon"]["code"], "SAVE10");
    assert_eq!(extra["redis"]["key"], "k");
    assert_eq!(extra["coupon[code]"], "SAVE10");
    assert_eq!(scrubbed["contexts"]["exception"]["code"], 1045);
    assert_eq!(scrubbed["contexts"]["login"]["code"], FILTERED);
}

#[test]
fn the_known_token_forms_are_filtered() {
    let long = "a1B2c3D4e5F6g7H8i9J0".repeat(3);
    let tokens = [
        format!("mts_{}", "0123456789abcdef".repeat(2)),
        format!("AKI{}", "AIOSFODNN7EXAMPLE"),
        format!("ASI{}", "AIOSFODNN7EXAMPLE"),
        format!("sk_{}{}", "live_", &long[..24]),
        format!("rk_{}{}", "test_", &long[..24]),
        format!("whse{}{}", "c_", &long[..32]),
        format!("gh{}{}", "p_", &long[..36]),
        format!("gh{}{}", "s_", &long[..36]),
        format!("github{}{}", "_pat_", &long[..40]),
        format!("xox{}{}", "b-", "123456789012-abcdefABCDEF"),
        format!("xap{}{}", "p-", "1-A012345-678901-abcdef"),
        format!("sk{}{}", "-proj-", &long[..40]),
        format!("sk{}{}", "-ant-", &long[..40]),
        format!("sk{}{}", "-", &long[..48]),
        format!("AIz{}{}", "a", &long[..35]),
        format!("glpat{}{}", "-", &long[..20]),
        format!("base64{}{}=", ":", &long[..43]),
        format!("eyJ{}.eyJ{}.{}", "hbGciOiJIUzI1NiJ9", "zdWIiOiIxIn0", "c2ln"),
    ];
    for token in &tokens {
        assert_eq!(
            message(&format!("the value {token} is bad")),
            "the value [Filtered] is bad"
        );
        assert_eq!(message(&format!("({token})")), "([Filtered])");
    }
}

#[test]
fn a_private_key_is_filtered() {
    let (begin, end) = ("-----BEGIN RSA PRIVATE", "-----END RSA PRIVATE KEY-----");
    let body = "MIIEpAIBAAKCAQEA0123456789abcdef\nABCDEF0123456789+/=\n";
    assert_eq!(
        message(&format!("bad key {begin} KEY-----\n{body}{end} here")),
        "bad key [Filtered] here"
    );
    // The SDK cut the text.
    assert_eq!(
        message(&format!("bad key {begin} KEY-----\n{body}")),
        "bad key [Filtered]"
    );
    // The new lines have a backslash.
    let escaped = body.replace('\n', "\\n");
    assert_eq!(
        message(&format!("bad key {begin} KEY-----\\n{escaped}")),
        "bad key [Filtered]"
    );
    // Prose about a key stays.
    let prose = format!("no line with {begin} KEY----- in the file");
    assert_eq!(message(&prose), prose);

    // A JSON body can have each line in its own string.
    let lines: Vec<String> = [format!("{begin} KEY-----")]
        .into_iter()
        .chain(body.lines().map(str::to_owned))
        .chain([end.to_owned()])
        .collect();
    let body = json!({"lines": lines, "plan": "pro"}).to_string();
    let scrubbed = scrub(json!({"request": {"data": body}}));
    assert_eq!(scrubbed["request"]["data"], r#"{"lines":["[Filtered]"],"plan":"pro"}"#);
}

#[test]
fn a_basic_value_and_an_encoded_email_are_filtered() {
    check(&[
        // `ana:hunter2` in base64.
        ("curl basic YW5hOmh1bnRlcjI= failed", "curl basic [Filtered] failed"),
        ("Basic authentication failed", "Basic authentication failed"),
        ("Basic YW5h is no user", "Basic YW5h is no user"),
        ("GET /u/ana%40example.com 404", "GET /u/ana%40example.com 404"),
        (
            r"dsn postgres:\/\/app:hunter2@db\/app",
            r"dsn postgres:\/\/app:[Filtered]@db\/app",
        ),
    ]);
}

#[test]
fn the_value_of_a_key_in_a_text_is_filtered() {
    check(&[
        // A quoted key.
        (
            r#"body {"password":"hunter2","a":1}"#,
            r#"body {"password":"[Filtered]","a":1}"#,
        ),
        (
            r#"body {"password": 12345678, "a":1}"#,
            r#"body {"password": "[Filtered]", "a":1}"#,
        ),
        (
            r#"body {"tokens":["a1","b2"],"a":1}"#,
            r#"body {"tokens":"[Filtered]","a":1}"#,
        ),
        (r"{'Client Secret': 'x y'}", r"{'Client Secret': '[Filtered]'}"),
        (
            "['password' => 'hunter2', 'a' => 'b']",
            "['password' => '[Filtered]', 'a' => 'b']",
        ),
        (
            r#"{:password=>"hunter2", :a=>"b"}"#,
            r#"{:password=>"[Filtered]", :a=>"b"}"#,
        ),
        (
            "SET `password` = 'hunter2' WHERE",
            "SET `password` = '[Filtered]' WHERE",
        ),
        // The value has no end, because the SDK cut the text.
        (
            r#"body {"a":1,"password":"hunt"#,
            r#"body {"a":1,"password":"[Filtered]"#,
        ),
        // A key with no quotes and a quoted value.
        ("{ password: 'hunter2', a: 'b' }", "{ password: '[Filtered]', a: 'b' }"),
        (r#"token: { value: "abc" } end"#, "token: [Filtered] end"),
        // key=value.
        ("password = hunter2", "password = [Filtered]"),
        ("password := hunter2", "password := [Filtered]"),
        ("2fa_token=abc", "2fa_token=[Filtered]"),
        ("DB_PASS=hunter2 php run", "DB_PASS=[Filtered] php run"),
        ("user=ana,password=a,b!c, next", "user=ana,password=[Filtered], next"),
        ("a=1,password=x,user=ana", "a=1,password=[Filtered],user=ana"),
        (
            "url=https://a.test/?token=abc&page=2",
            "url=https://a.test/?token=[Filtered]&page=2",
        ),
        ("(password=x).", "(password=[Filtered])."),
        ("user%5Bpassword%5D=x", "user%5Bpassword%5D=[Filtered]"),
        (
            "authorization=Basic YW5hOmh1bnRlcjI= end",
            "authorization=[Filtered] end",
        ),
        (
            "Key (user_id, token)=(5, abc) exists",
            "Key (user_id, token)=([Filtered]) exists",
        ),
        ("a=1&password=ab#c d", "a=1&password=[Filtered] d"),
        ("Unexpected token: '}' at 5", "Unexpected token: '}' at 5"),
        // key: value, only for a strong word and a value that is not a word.
        ("password: hunter2 bad", "password: [Filtered] bad"),
        ("Access key: abc12345", "Access key: [Filtered]"),
        ("token: abcdef0123456789", "token: [Filtered]"),
        ("Unexpected token: name42", "Unexpected token: name42"),
        // XML and the options of a command.
        (
            "<a><password>hunter2</password></a>",
            "<a><password>[Filtered]</password></a>",
        ),
        (
            "run --password hunter2 --user ana",
            "run --password [Filtered] --user ana",
        ),
        ("run '--password' 'a b' x", "run '--password' '[Filtered]' x"),
        ("run --password='a b' x", "run --password='[Filtered]' x"),
        ("The --token option is required", "The --token option is required"),
    ]);
}

/// The value of a key that has no secret can have a key that has one.
#[test]
fn a_secret_in_the_value_of_a_usual_key_is_filtered() {
    for (text, expected) in [
        (
            "message='Unauthorized', url='https://x.test/?api_key=Xa1&password=Yb2'",
            "message='Unauthorized', url='https://x.test/?api_key=[Filtered]&password=[Filtered]'",
        ),
        (
            r#"{"url":"https://x.test/?token=Xa1&b=2"}"#,
            r#"{"url":"https://x.test/?token=[Filtered]&b=2"}"#,
        ),
        (
            r"{'url': 'https://x.test/?token=Xa1&b=2'}",
            r"{'url': 'https://x.test/?token=[Filtered]&b=2'}",
        ),
        (
            "url=https://x.test/?token=Xa1&b=2",
            "url=https://x.test/?token=[Filtered]&b=2",
        ),
        (
            r#"call(url="https://x.test/?a=1&password=Yb2")"#,
            r#"call(url="https://x.test/?a=1&password=[Filtered]")"#,
        ),
        (
            "URL('https://x.test/?token=Xa1&b=2')",
            "URL('https://x.test/?token=[Filtered]&b=2')",
        ),
        (
            r#"{"url":"https:\/\/x.test\/?token=Xa1&b=2"}"#,
            r#"{"url":"https:\/\/x.test\/?token=[Filtered]&b=2"}"#,
        ),
        (
            r#"{"a":"{\"url\":\"https:\\/\\/x.test\\/?token=Xa1&b=2\"}"}"#,
            r#"{"a":"{\"url\":\"https:\\/\\/x.test\\/?token=[Filtered]&b=2\"}"}"#,
        ),
        (r#"data="password=x""#, r#"data="password=[Filtered]""#),
        (r#"a="b="c=password=x""#, r#"a="b="c=password=[Filtered]""#),
    ] {
        assert_eq!(message(text), expected, "{text}");
    }
}

/// The quote after an empty value can be the end of the value around it.
#[test]
fn an_empty_value_does_not_hide_the_next_secret() {
    check(&[
        (
            r#"GET failed url="https://h.test/reset?token=" password="hunter2""#,
            r#"GET failed url="https://h.test/reset?token=" password="[Filtered]""#,
        ),
        (
            r#"{"url":"https://h.test/?token=","password":"hunter2"}"#,
            r#"{"url":"https://h.test/?token=","password":"[Filtered]"}"#,
        ),
        (
            "call(url='https://h.test/?token=', secret='SECRET99')",
            "call(url='https://h.test/?token=', secret='[Filtered]')",
        ),
        (
            r#"got "{\"url\":\"https://h.test/?token=\",\"password\":\"hunter2\"}" now"#,
            r#"got "{\"url\":\"https://h.test/?token=\",\"password\":\"[Filtered]\"}" now"#,
        ),
        (
            r#"a "password=" and secret="x""#,
            r#"a "password=" and secret="[Filtered]""#,
        ),
        (
            "don't use password='a b' or secret='c'",
            "don't use password='[Filtered]' or secret='[Filtered]'",
        ),
        (
            r#"error "login password="hunter2" failed""#,
            r#"error "login password="[Filtered]" failed""#,
        ),
    ]);
}

#[test]
fn a_value_with_an_escaped_quote_and_a_different_end_is_filtered() {
    check(&[
        (
            r#"Login failed: password=\"hunter2""#,
            r#"Login failed: password=\"[Filtered]""#,
        ),
        (
            r#"Order 512 failed, the API got "{\"user\":\"ana\",\"password\":\"hunt""#,
            r#"Order 512 failed, the API got "{\"user\":\"ana\",\"password\":\"[Filtered]""#,
        ),
    ]);
    let text = r#"log=login password=\"hunter2"#;
    let scrubbed = scrub(json!({"request": {
        "url": format!("https://h.test/?{text}"),
        "query_string": text,
        "data": text,
        "headers": {"Content-Type": "application/x-www-form-urlencoded"},
    }}));
    assert!(!scrubbed.to_string().contains("hunter2"), "{scrubbed}");
}

#[test]
fn a_header_in_a_text_is_filtered() {
    check(&[
        ("Authorization: Basic c2VjcmV0", "Authorization: Basic [Filtered]"),
        ("Authorization: abc123 sent", "Authorization: [Filtered] sent"),
        (
            "Authorization: Digest username=\"ana\", response=\"66ff\"\nHost: a.test",
            "Authorization: Digest [Filtered]\nHost: a.test",
        ),
        ("Cookie: a=b; c=d\nHost: a.test", "Cookie: [Filtered]\nHost: a.test"),
        ("Set-Cookie: id=1; Path=/", "Set-Cookie: [Filtered]"),
        ("X-Api-Key: 12345", "X-Api-Key: [Filtered]"),
        ("Authorization: missing", "Authorization: missing"),
        ("Cookie: blocked by the browser", "Cookie: blocked by the browser"),
    ]);
}

#[test]
fn a_value_that_tells_nothing_stays() {
    let usual = [
        "where token=? and password=:password",
        "where token = $1 and secret=%s",
        "token=null session=undefined secret=None",
        r#"{"token":null,"authenticated":false}"#,
        "max_tokens=4096 prompt_tokens=5",
        "max_tokens: 4096",
        "http://my-secret:8200/v1 is down",
        "if (password == other) return",
    ];
    for text in usual {
        assert_eq!(message(text), text);
    }
}

#[test]
fn json_text_gets_the_rules_of_an_object() {
    let object = json!({
        "password": "p",
        "errors": {"code": "E1", "password": "q"},
        "coupon": {"code": "SAVE10"},
        "items": [{"token": "t", "id": 1}],
        "author": "Ana",
    });
    let scrubbed = scrub(json!({"extra": {
        "object": object,
        "text": object.to_string(),
        "twice": json!({"body": object.to_string(), "id": 1}).to_string(),
        "three": json!({"a": json!({"b": object.to_string()}).to_string()}).to_string(),
    }}));
    let extra = &scrubbed["extra"];
    let parse = |value: &Value| -> Value { serde_json::from_str(value.as_str().unwrap()).unwrap() };

    assert_eq!(extra["object"]["errors"], json!({"code": "E1", "password": FILTERED}));
    assert_eq!(extra["object"]["coupon"]["code"], "SAVE10");
    assert_eq!(parse(&extra["text"]), extra["object"]);
    assert_eq!(parse(&parse(&extra["twice"])["body"]), extra["object"]);
    assert_eq!(parse(&parse(&parse(&extra["three"])["a"])["b"]), extra["object"]);

    check(&[
        // JSON in the middle of a text, with its quotes escaped.
        (
            r#"API said "{\"password\":\"p\",\"a\":1}" now"#,
            r#"API said "{\"password\":\"[Filtered]\",\"a\":1}" now"#,
        ),
        // A number of three digits is a status, and not a code of one use.
        (r#"{"code":404,"message":"no"}"#, r#"{"code":404,"message":"no"}"#),
        (r#"{"code":123456}"#, r#"{"code":123456}"#),
        (r#"{"api":{"key":123456}}"#, r#"{"api":{"key":"[Filtered]"}}"#),
    ]);
}

#[test]
fn json_of_a_body_gets_the_text_rules_on_its_keys_and_numbers() {
    let body = r#"{"4111111111111111":1,"card":4111111111111111,"id":42}"#;
    let scrubbed = scrub(json!({"request": {"data": body}}));

    assert_eq!(
        scrubbed["request"]["data"],
        r#"{"[Filtered]":1,"card":"[Filtered]","id":42}"#
    );
}

#[test]
fn an_id_and_a_time_are_not_a_card() {
    check(&[
        ("card 4111111111111111 bad", "card [Filtered] bad"),
        ("card 5555-5555-5555-4444 bad", "card [Filtered] bad"),
        // The check of a card number accepts each of these numbers.
        ("at 1766551234565 now", "at 1766551234565 now"),
        ("id 0000000000000000 now", "id 0000000000000000 now"),
        ("order 2045123412341235 bad", "order 2045123412341235 bad"),
        ("2026-12-24 102030457", "2026-12-24 102030457"),
        // A date or a number can be before a card number.
        ("2026-12-24 4111111111111111", "2026-12-24 [Filtered]"),
        ("1 4111 1111 1111 1111", "1 [Filtered]"),
    ]);
    // Some digits of this id pass the check of a card number.
    let text = "job aaaaaaa4-1111-1111-4111-100aaaaaaaaa failed";
    assert_eq!(message(text), text);
}

/// The messages that a user reads each day. Only a value in quotes or after `=` can change.
#[test]
fn the_usual_messages_keep_their_meaning() {
    let messages: Vec<String> = serde_json::from_value(fixture("usual-messages.json")).unwrap();
    assert_eq!(messages.len(), 146);
    let changed: Vec<(String, String)> = messages
        .into_iter()
        .map(|text| (message(&text), text))
        .filter(|(scrubbed, text)| scrubbed != text)
        .map(|(scrubbed, text)| (text, scrubbed))
        .collect();
    let expected = [
        (
            r#"{"password":["The password field is required."]}"#,
            r#"{"password":"[Filtered]"}"#,
        ),
        (
            r#"E11000 duplicate key error collection: app.sessions index: token_1 dup key: { token: "abc" }"#,
            r#"E11000 duplicate key error collection: app.sessions index: token_1 dup key: { token: "[Filtered]" }"#,
        ),
        (
            r#"Key (session_id)=(5) is not present in table "sessions"."#,
            r#"Key (session_id)=([Filtered]) is not present in table "sessions"."#,
        ),
        (
            "https://a.test/login?next=/x&code=5",
            "https://a.test/login?next=/x&code=[Filtered]",
        ),
        (
            "https://a.test/items?key=price&sort=asc",
            "https://a.test/items?key=[Filtered]&sort=asc",
        ),
        ("signature=invalid", "signature=[Filtered]"),
        ("Login error: password=empty", "Login error: password=[Filtered]"),
    ]
    .map(|(text, scrubbed)| (text.to_owned(), scrubbed.to_owned()));

    for (change, expected) in changed.iter().zip(&expected) {
        assert_eq!(change, expected);
    }
    assert_eq!(changed.len(), expected.len());
}

/// `{key}` can be the name of a setting, but not after `api`, and not when the project has the word.
#[test]
fn a_route_parameter_obeys_the_words_of_the_project() {
    let url = |rules: Option<Value>, route: &str, url: &str| {
        let scrubber = Scrubber::new(true, rules.as_ref());
        let scrubbed = scrub_with(&scrubber, json!({"transaction": route, "request": {"url": url}}));
        scrubbed["request"]["url"].as_str().unwrap().to_owned()
    };
    let word = || Some(json!(["key", "session"]));
    assert_eq!(
        url(None, "/s/{key}", "https://a.test/s/site_name"),
        "https://a.test/s/site_name"
    );
    assert_eq!(
        url(word(), "/s/{key}", "https://a.test/s/site_name"),
        "https://a.test/s/[Filtered]"
    );
    assert_eq!(
        url(word(), "/s/{session}", "https://a.test/s/88"),
        "https://a.test/s/[Filtered]"
    );
    assert_eq!(
        url(None, "/api/{key}", "https://a.test/api/4821"),
        "https://a.test/api/[Filtered]"
    );
}

/// The text of a breadcrumb, of a log record and of each exception in the tree gets the rules.
#[test]
fn the_rules_apply_to_each_message() {
    let text = r#"sent {\"token\": \"abc\"} with DB_PASS=x"#;
    let clean = r#"sent {\"token\": \"[Filtered]\"} with DB_PASS=[Filtered]"#;
    let scrubbed = scrub(json!({
        "message": {"formatted": text, "message": text},
        "exception": {"values": [
            {"type": "A", "value": text, "mechanism": {"type": "chained", "description": text}},
            {"type": "B", "value": text},
            {"type": "C", "value": text},
        ]},
        "breadcrumbs": [{"timestamp": "2026-12-24T10:39:59.000000Z", "level": "info", "type": "log", "message": text}],
        "extra": {"log_message": text, "notes": [text]},
    }));

    assert_eq!(scrubbed["message"], json!({"formatted": clean, "message": clean}));
    for index in 0..3 {
        assert_eq!(scrubbed["exception"]["values"][index]["value"], clean);
    }
    assert_eq!(scrubbed["exception"]["values"][0]["mechanism"]["description"], clean);
    assert_eq!(scrubbed["breadcrumbs"][0]["message"], clean);
    assert_eq!(scrubbed["extra"], json!({"log_message": clean, "notes": [clean]}));
}

#[test]
fn an_allowed_key_keeps_its_value() {
    let allowed = json!(["session-kind", "authProvider", "author_token"]);
    let scrubber = Scrubber::defaults().with_allowed(Some(&allowed));
    let scrubbed = scrub_with(
        &scrubber,
        json!({
            "extra": {
                "session_kind": "web",
                "SessionKind": "web",
                "auth_provider": {"name": "ldap", "password": "p"},
                // The name is exact.
                "session_kind_id": "5",
                "session": "s",
            },
            "request": {"query_string": "authProvider=ldap&auth=x"},
        }),
    );
    let extra = &scrubbed["extra"];

    assert_eq!(extra["session_kind"], "web");
    assert_eq!(extra["SessionKind"], "web");
    assert_eq!(extra["auth_provider"], json!({"name": "ldap", "password": FILTERED}));
    assert_eq!(extra["session_kind_id"], FILTERED);
    assert_eq!(extra["session"], FILTERED);
    assert_eq!(scrubbed["request"]["query_string"], "authProvider=ldap&auth=[Filtered]");
    assert_eq!(
        message_with(&scrubber, "authProvider=ldap auth=x"),
        "authProvider=ldap auth=[Filtered]"
    );
}

#[test]
fn the_value_rules_apply_to_an_allowed_key() {
    let allowed = json!(["session_kind", "authorization", "cookie"]);
    let scrubber = Scrubber::defaults().with_allowed(Some(&allowed));
    let scrubbed = scrub_with(
        &scrubber,
        json!({
            "extra": {
                "session_kind": "4111111111111111",
                "authorization": "Bearer abc.def-123456",
            },
            "request": {"headers": {"Authorization": "x", "Cookie": "a=b"}, "cookies": {"a": "b"}},
        }),
    );

    assert_eq!(scrubbed["extra"]["session_kind"], FILTERED);
    assert_eq!(scrubbed["extra"]["authorization"], "Bearer [Filtered]");
    // The headers of a login and the cookies are not key rules.
    assert_eq!(
        scrubbed["request"],
        json!({"headers": {"Authorization": FILTERED, "Cookie": FILTERED}, "cookies": {"a": FILTERED}})
    );
}

#[test]
fn a_key_word_of_the_project_wins_over_the_allow_list() {
    let rules = json!(["session"]);
    let allowed = json!(["session_kind", "auth_kind", 5, "", " "]);
    let scrubber = Scrubber::new(true, Some(&rules)).with_allowed(Some(&allowed));
    let scrubbed = scrub_with(
        &scrubber,
        json!({"extra": {"session_kind": "web", "auth_kind": "ldap", "": "x"}}),
    );

    assert_eq!(
        scrubbed["extra"],
        json!({"session_kind": FILTERED, "auth_kind": "ldap", "": "x"})
    );
}

/// JSON text in a string of other JSON text, as the escapes that `\\u` makes. Each level adds five
/// characters for one quote.
fn json_in_json(levels: usize, text: &str) -> String {
    (0..levels).fold(text.to_owned(), |text, _| {
        let text = text.replace('\\', "\\u005c").replace('"', "\\u0022");
        format!("[\"{text}\"]")
    })
}

/// The usual form of a JSON string doubles the backslashes at each level. So 22 levels in 4,480
/// characters became a text of more than 1 GB, and the process stopped.
#[test]
fn json_in_json_does_not_grow() {
    for inner in [
        "password=hunter2",
        r#"{"password":"hunter2"}"#,
        r#"["a","password=hunter2"]"#,
        "https://a.test/?token=hunter2",
        r#"{"a":"b"}"#,
        "no secret",
    ] {
        for levels in [3, 5, 8, 12, 16, 22] {
            let text = json_in_json(levels, inner);
            for input in [
                json!({"request": {"data": text}}),
                json!({"request": {"data": {"a": text}, "headers": {"X-A": text}, "env": {"A": text}}}),
                json!({"request": {"url": format!("https://a.test/?q={text}"), "query_string": text}}),
                json!({"extra": {"v": text}, "contexts": {"app": {"v": text}}, "user": {"data": {"v": text}}}),
                json!({"message": {"formatted": text, "params": [text]}}),
                json!({"breadcrumbs": [{"timestamp": "2026-12-24T10:40:00.000000Z", "type": "default", "level": "info", "message": text, "data": {"url": text, "v": text}}]}),
                json!({"exception": {"values": [{
                    "type": "E",
                    "value": text,
                    "stacktrace": {"frames": [{"in_app": true, "vars": {"v": text}}]},
                    "mechanism": {"type": "x", "description": text, "data": {"v": text}},
                }]}}),
            ] {
                let place = input.to_string().chars().take(24).collect::<String>();
                let size = input.to_string().len();
                let scrubbed = scrub(input).to_string();
                // In a URL, the JSON is not the start of the text, and `\u0022` is not a quote.
                if !scrubbed.contains("https://a.test/?q=") {
                    assert!(!scrubbed.contains("hunter2"), "{place} {levels} {inner}");
                }
                assert!(
                    scrubbed.len() < 8 * size + 1024,
                    "{place} {levels} {inner}: {}",
                    scrubbed.len()
                );
            }
        }
    }
    // An app that encodes JSON text two times keeps its text.
    let twice = serde_json::to_string(&json!({"user": "ana", "token": "abc123"}).to_string()).unwrap();
    assert_eq!(message(&twice), twice.replace("abc123", "[Filtered]"));
}

#[test]
fn a_json_text_with_a_value_that_is_not_json_is_filtered() {
    check(&[
        (r#"{"password": 'correct horse X'}"#, r#"{"password": "[Filtered]"}"#),
        (
            r#"{"password": 'a, b} c', "n": 1}"#,
            r#"{"password": "[Filtered]", "n": 1}"#,
        ),
        (
            r#"{"password": correct horse X, "n": 1}"#,
            r#"{"password": "[Filtered]", "n": 1}"#,
        ),
        (
            r#"{"Authorization": Basic dXNlcjpwYXNz}"#,
            r#"{"Authorization": "[Filtered]"}"#,
        ),
        (r#"{"token": null, "n": 1}"#, r#"{"token": null, "n": 1}"#),
        (
            "{'grant_type': 'authorization_code', 'code': 'X'}",
            "{'grant_type': 'authorization_code', 'code': '[Filtered]'}",
        ),
        ("password='it's x' now", "password='[Filtered]' now"),
        ("['key': 'X']", "['key': 'X']"),
        ("['token': 'X']", "['token': '[Filtered]']"),
        (
            r#"["a"] don\"t use password="x y""#,
            r#"["a"] don\"t use password="[Filtered]""#,
        ),
        (r#""token": user[password]=X"#, r#""token": "[Filtered]""#),
        (r#""token": a {"pin":"X"}"#, r#""token": "[Filtered]"}"#),
        (r#""token": \"\ "user[pin]":"X""#, r#""token": "[Filtered]""#),
        (r#""token": pin=" X"(a"#, r#""token": "[Filtered]""#),
        (r#"{"n":1} "code": "X""#, r#"{"n":1} "code": "X""#),
        (r#"{"n":1} "pin": "X""#, r#"{"n":1} "pin": "[Filtered]""#),
        (r#"{"token": \"{"a":"X"}\"}"#, r#"{"token": "[Filtered]"}"#),
        (
            "{\"country\":{\"code\":\"MX\"}}\n{\"country\":{\"code\":\"US\"}}",
            "{\"country\":{\"code\":\"MX\"}}\n{\"country\":{\"code\":\"US\"}}",
        ),
    ]);
}

#[test]
fn a_symbol_before_a_key_does_not_hide_it() {
    check(&[
        ("$pin = '4821'", "$pin = '[Filtered]'"),
        ("$otp='X'", "$otp='[Filtered]'"),
        ("$code = 'X'", "$code = 'X'"),
        ("\u{201c}pin=X\u{201d}", "\u{201c}pin=[Filtered]"),
        ("%token=X", "%token=[Filtered]"),
        ("-pin=4821", "-pin=[Filtered]"),
    ]);
}

#[test]
fn a_password_with_marks_is_not_a_placeholder() {
    check(&[
        (r"password=Pa55\!rest", "password=[Filtered]"),
        ("password=:s3cretPass", "password=[Filtered]"),
        ("password=$123456789012", "password=[Filtered]"),
        ("pin=$4821", "pin=[Filtered]"),
        ("password={Hunter22}", "password=[Filtered]"),
        ("password=:password", "password=:password"),
        ("password=:new_password", "password=:new_password"),
        ("password=$1 and token=$12", "password=$1 and token=$12"),
        ("password={password}", "password={password}"),
        ("password=%s", "password=%s"),
    ]);
}

/// The largest time for a hostile event in a debug build on a slow computer. A rule that reads a
/// long name again for each child needs minutes.
const MAX_TIME: Duration = Duration::from_secs(20);

fn check_time(name: &str, fields: Value) {
    let scrubber = Scrubber::defaults().with_hidden_emails(true);
    let event = event(fields);
    let start = Instant::now();
    scrubber.scrub(event).unwrap();
    let time = start.elapsed();
    assert!(time < MAX_TIME, "{name}: {time:?}");
}

#[test]
fn a_long_name_is_not_read_again_for_each_child() {
    let child = json!({"a": 1, "code": 1, "access": "x", "0": "4111", "b": [41], "token_name": ["a"], "password": "a b c", "pin": {"id": 1}});
    for unit in ["!", ".", "aB", "\u{e9}"] {
        let long = unit.repeat(200_000 / unit.len());
        let list = json!({long.clone(): vec![&child; 2_000]});
        let object: Map<String, Value> = (0..2_000).map(|index| (format!("k{index}"), child.clone())).collect();
        let object = json!({long: object});
        check_time(
            unit,
            json!({"extra": list, "contexts": object, "request": {"data": object.to_string()}}),
        );
        check_time(
            unit,
            json!({"extra": {"a": list.to_string()}, "request": {"data": list}}),
        );
    }
}

#[test]
fn a_long_list_of_names_and_a_long_login_take_a_linear_time() {
    // Each key gets the same new name.
    let keys: Map<String, Value> = (0..20_000)
        .map(|index| (format!("a{index}@b.test"), json!(1)))
        .collect();
    let data = Value::Object(keys);
    check_time("keys", json!({"extra": data, "request": {"data": data.to_string()}}));
    for unit in [
        "a://",
        "a://b:c@d",
        "a://b:c@d/",
        "a://b:c/",
        "a://b:c@d,",
        "://a:b?@",
        "a:b@c,",
        "a:b@c.dd,",
        ":a@b.cc;",
        "a%3A%2F%2F",
        "a%3A%2F%2Fb%3Ac%40d%2F",
        "%25",
        "%2540",
        "%3Aa%40",
        "a%3Ab%40c.dd",
        "@",
        "a@",
        "9400 ",
    ] {
        let text = unit.repeat(200_000 / unit.len());
        check_time(
            unit,
            json!({"message": {"formatted": text}, "request": {"query_string": text, "url": text}}),
        );
        check_time(unit, json!({"message": {"formatted": format!("a://b:c{text}")}}));
        check_time(unit, json!({"extra": {text: 1}}));
    }
    let route = "/{slug}".repeat(20_000);
    let path = "/a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8".repeat(20_000);
    check_time(
        "route",
        json!({"transaction": format!("GET {route}"), "request": {"url": path}}),
    );
}

#[test]
fn two_names_that_become_equal_keep_their_values() {
    let scrubber = Scrubber::defaults().with_hidden_emails(true);
    let data = json!({"a@b.test": 1, "[Filtered] 2": 2, "c@b.test": 3, "n": 4, "d@b.test": 5, "x a@b.test": 6});
    let expected =
        json!({"[Filtered]": 1, "[Filtered] 2": 2, "[Filtered] 3": 3, "n": 4, "[Filtered] 4": 5, "x [Filtered]": 6});
    let scrubbed = scrub_with(&scrubber, json!({"extra": data, "request": {"data": data.to_string()}}));
    assert_eq!(scrubbed["extra"], expected);
    assert_eq!(scrubbed["extra"].to_string(), expected.to_string(), "the order stays");
    assert_eq!(scrubbed["request"]["data"], expected.to_string());
    // The second time, no name changes.
    let again = scrub_with(&scrubber, json!({"extra": scrubbed["extra"]}));
    assert_eq!(again["extra"], expected);

    // A token in the name of a key of a body does not hide another value.
    let key = |last: char| format!("sk_live_{}{last}", "a1".repeat(12));
    let body = json!({key('a'): 1, key('b'): 2}).to_string();
    let scrubbed = scrub(json!({"request": {"data": body}}));
    assert_eq!(scrubbed["request"]["data"], r#"{"[Filtered]":1,"[Filtered] 2":2}"#);
}

#[test]
fn a_filtered_name_keeps_its_maximum_length() {
    let scrubber = Scrubber::defaults().with_hidden_emails(true);
    let name = "a@b.cc ".repeat(28);
    let scrubbed = scrub_with(&scrubber, json!({"transaction": name}));
    let transaction = scrubbed["transaction"].as_str().unwrap();
    assert!(transaction.chars().count() <= 200, "{transaction}");
    assert!(!transaction.contains('@'), "{transaction}");
}

#[test]
fn the_tokens_of_an_allowed_object_are_filtered() {
    let scrubber = Scrubber::defaults().with_allowed(Some(&json!(["tokens"])));
    let scrubbed = scrub_with(
        &scrubber,
        json!({"extra": {"tokens": {"access": "a1b2c3d4e5f6a7b8", "refresh": "daily", "count": 2}}}),
    );
    assert_eq!(
        scrubbed["extra"]["tokens"],
        json!({"access": FILTERED, "refresh": "daily", "count": 2})
    );
}

/// The URL of a Teams workflow has its secret in `sig`, and the URL of Google Chat has it in `token`.
/// A log line or an error text can hold the URL in more than one form.
#[test]
fn the_secret_of_a_teams_or_google_chat_webhook_never_stays() {
    let sig = ["AbC-dEf", "_123ghiJKL456mnoPQR789stuVWX0yzABC"].concat();
    let token = ["tOkEnAbC", "dEf_123-ghiJKL456mnoPQR789stu"].concat();
    let encode = |text: &str| {
        text.bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(byte).to_string(),
                _ => format!("%{byte:02X}"),
            })
            .collect::<String>()
    };
    let workflow = "triggers/manual/paths/invoke?api-version=1&sp=%2Ftriggers%2Fmanual%2Frun&sv=1.0";
    let urls = [
        format!("https://default0a1b.c2.environment.api.powerplatform.com:443/workflows/0a1b/{workflow}&sig={sig}"),
        format!("https://prod-12.westus.logic.azure.com:443/workflows/0a1b/{workflow}&sig={sig}"),
        format!("https://chat.googleapis.com/v1/spaces/AAAAbCdEfGh/messages?key={sig}&token={token}%3D"),
    ];

    for url in urls {
        for form in [
            url.clone(),
            url.replace('&', "\\u0026"),
            url.replace('&', "&amp;"),
            url.replace('/', "\\/"),
            encode(&url),
            encode(&encode(&url)),
        ] {
            for text in [
                format!("POST {form} failed (400), stop"),
                format!("{{\"url\":\"{form}\"}}"),
                format!("Get \"{form}\": dial tcp"),
                format!("https://proxy.test/?u={form}"),
            ] {
                let scrubbed = message(&text);
                assert!(!scrubbed.contains(&sig) && !scrubbed.contains(&token), "{scrubbed}");
            }
        }

        let data = json!({"url": url, "method": "POST"});
        let scrubbed = scrub(json!({
            "request": {"url": url, "method": "POST"},
            "breadcrumbs": [{"timestamp": "2026-12-24T10:39:59.000000Z", "level": "info", "type": "http", "data": data}],
            "extra": {"hook": url},
        }))
        .to_string();
        assert!(!scrubbed.contains(&sig) && !scrubbed.contains(&token), "{scrubbed}");
    }
}

/// The smallest number has no positive form in 64 bits.
#[test]
fn the_smallest_number_under_a_password_policy_is_filtered() {
    let scrubbed = scrub(json!({"extra": {"password_policy": {"min": i64::MIN}}}));
    assert_eq!(scrubbed["extra"]["password_policy"], FILTERED);
    let small = json!({"extra": {"password_policy": {"min": -8}}});
    assert_eq!(scrub(small)["extra"]["password_policy"]["min"], -8);
}
