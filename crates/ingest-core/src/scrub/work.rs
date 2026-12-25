//! The limit of the work on one text.
//!
//! The text comes from unknown people. A rule that starts a search at each
//! key, for example for the quote that ends a value, can read the same bytes
//! many times. So each search of `fields` and `json` reads through `Source`,
//! which counts the bytes. After too many bytes, a search ends at once, and
//! the rule puts `[Filtered]` in place of the rest of the text.

use std::cell::Cell;
use std::ops::Deref;

/// How many times the searches can read a text. A usual text needs 5 or fewer.
const MAX_READS: usize = 16;

/// The bytes that the searches can read in each text, also in a short one.
const FREE: usize = 1024;

/// The bytes that the searches of one rule read in one text.
pub(super) struct Work {
    read: Cell<usize>,
    limit: usize,
    #[cfg(test)]
    length: usize,
}

impl Work {
    pub(super) fn of(text: &str) -> Self {
        Self {
            read: Cell::new(0),
            limit: text.len().saturating_mul(MAX_READS).saturating_add(FREE),
            #[cfg(test)]
            length: text.len(),
        }
    }

    /// True when the searches read too many bytes. The results of the last
    /// searches are then not correct, so the rule must not use them.
    pub(super) fn is_over(&self) -> bool {
        #[cfg(test)]
        if let Some(limit) = peak::limit() {
            return self.read.get() > limit;
        }
        self.read.get() > self.limit
    }
}

/// A text with the count of its work.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    bytes: &'a [u8],
    work: &'a Work,
}

impl Deref for Source<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.bytes
    }
}

/// The largest work of this thread, for the tests of the limit.
#[cfg(test)]
pub(super) mod peak {
    use std::cell::Cell;

    use super::Work;

    /// A shorter text counts as a text of this length.
    const SHORT: usize = 256;

    thread_local! {
        static READS: Cell<usize> = const { Cell::new(0) };
        static KEY_READS: Cell<usize> = const { Cell::new(0) };
        static LIMIT: Cell<Option<usize>> = const { Cell::new(None) };
        static STEPS: Cell<usize> = const { Cell::new(0) };
    }

    impl Drop for Work {
        fn drop(&mut self) {
            READS.set(READS.get().max(self.read.get() * 100 / self.length.max(SHORT)));
            count_step(self.read.get());
        }
    }

    /// Runs `work` with this limit for each text. It returns how many times
    /// the searches read one text, in hundredths.
    pub(super) fn with_limit(limit: usize, work: impl FnOnce()) -> usize {
        READS.set(0);
        LIMIT.set(Some(limit));
        work();
        LIMIT.set(None);
        READS.get()
    }

    /// Counts the bytes that a rule reads again in a key. The rules of a key
    /// have no limit, because each of their searches has a fixed length.
    pub(in crate::scrub) fn count_key(bytes: usize) {
        KEY_READS.set(KEY_READS.get() + bytes);
    }

    /// The bytes that `work` reads again in the keys.
    pub(super) fn key_reads(work: impl FnOnce()) -> usize {
        KEY_READS.set(0);
        work();
        KEY_READS.get()
    }

    /// Counts the bytes of a key, of a value or of a text that the rules read.
    pub(in crate::scrub) fn count_step(bytes: usize) {
        STEPS.set(STEPS.get().saturating_add(bytes));
    }

    /// The bytes that `work` reads in all the keys, values and texts. No text has a limit.
    pub(super) fn steps(work: impl FnOnce()) -> usize {
        STEPS.set(0);
        with_limit(usize::MAX, work);
        STEPS.get()
    }

    pub(super) fn limit() -> Option<usize> {
        LIMIT.get()
    }
}

impl<'a> Source<'a> {
    pub(super) fn new(text: &'a str, work: &'a Work) -> Self {
        Self {
            bytes: text.as_bytes(),
            work,
        }
    }

    /// The text before `end`.
    pub(super) fn before(self, end: usize) -> Self {
        Self {
            bytes: self.bytes.get(..end).unwrap_or(self.bytes),
            work: self.work,
        }
    }

    pub(super) fn is_over(self) -> bool {
        self.work.is_over()
    }

    /// Counts the bytes that a search read. A search that has its own loop
    /// calls this function at its end.
    pub(super) fn count(self, bytes: usize) {
        self.work.read.set(self.work.read.get().saturating_add(bytes));
    }

    /// The number of bytes from `start` that match.
    pub(super) fn run(self, start: usize, matches: impl Fn(u8) -> bool) -> usize {
        let rest = self.bytes.get(start..).unwrap_or_default();
        if self.is_over() {
            return rest.len();
        }
        let length = rest.iter().take_while(|&&byte| matches(byte)).count();
        self.count(length);
        length
    }

    /// The number of bytes before `end`, and not before `start`, that match.
    pub(super) fn back(self, start: usize, end: usize, matches: impl Fn(u8) -> bool) -> usize {
        let before = self.bytes.get(start..end).unwrap_or_default();
        if self.is_over() {
            return 0;
        }
        let length = before.iter().rev().take_while(|&&byte| matches(byte)).count();
        self.count(length);
        length
    }

    /// The first index from `start`, and before `end`, that matches.
    pub(super) fn find(self, start: usize, end: usize, matches: impl Fn(u8) -> bool) -> Option<usize> {
        let part = self.bytes.get(start..end.min(self.bytes.len()))?;
        if self.is_over() {
            return None;
        }
        let found = part.iter().position(|&byte| matches(byte));
        self.count(found.unwrap_or(part.len()));
        found.map(|found| start + found)
    }

    /// The last index before `end`, and not before `start`, that matches.
    pub(super) fn find_back(self, start: usize, end: usize, matches: impl Fn(u8) -> bool) -> Option<usize> {
        let length = end.saturating_sub(start);
        let back = self.back(start, end, |byte| !matches(byte));
        // A walk over adjacent quotes finds each one at a distance of 0. It
        // counts the byte that it finds, or a long walk has no cost.
        self.count(1);
        (back < length && !self.is_over()).then(|| end - back - 1)
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use serde_json::{Value, json};

    use super::peak;
    use crate::model::Event;
    use crate::scrub::Scrubber;
    use crate::scrub::keys::default_rule;

    /// The parts of a hostile text. The test joins two and three of them.
    const PARTS: [&str; 22] = [
        "'",
        "''",
        "\"",
        "\"\"",
        "\\",
        "\\\"",
        "\\'",
        "{",
        "}",
        "[",
        "]",
        "(",
        "=",
        ":",
        "password",
        "password:",
        "password=",
        "cookie: ",
        "code",
        " ",
        "\n",
        "a",
    ];

    /// More parts. The test joins two of all the parts.
    const MORE: [&str; 32] = [
        "`",
        ")",
        "\t",
        "1",
        "4 ",
        "\u{e9}",
        "=>",
        ":=",
        "&",
        ",",
        ";",
        "<",
        "</a>",
        "<a>",
        "<password>",
        "@",
        "%40",
        ".",
        "--",
        "--password ",
        "://",
        "\"password\":",
        "-----BEGIN PRIVATE KEY-----",
        "authorization: digest ",
        "a:",
        "token:",
        "eyJa.",
        "basic ",
        "$2",
        "\0",
        "0 ",
        "-",
    ];

    /// Each of these texts took a time that grew with the square of its size
    /// in a version of a rule, or it nests a value in a value.
    const FOUND: [&str; 62] = [
        "token:1a[Filtered]",
        "x-api-key:[Filtered]",
        "x-api-key:$argon2id$",
        "authorization:[Filtered]",
        "cookie:x; a=[Filtered]",
        "--token)=(",
        "token:token:1a",
        "a=\"",
        "secretary",
        "dssn=",
        "url=https://a/?",
        "url='https://a/?token=",
        "{\"url\":\"https:\\/\\/a\\/?",
        "token=\" ",
        "token=\\\" token=\" ",
        "\"token=' ",
        "''password:",
        "password:''",
        "password=''",
        "password='a'b",
        "password='a'b''",
        "cookie: ''",
        "x-api-key: ''",
        "a=''x ",
        "\"token\":a=\"b",
        "\"token\":\"a\":",
        "pin=(",
        "-----BEGIN PRIVATE KEY-----a",
        "%40a-a",
        "code=a&",
        "'code'='a',",
        "a:b@",
        "a:b@a.",
        "https://a",
        "https://a:b/",
        "/services/T",
        "https://hook.make.com/",
        "4111 ",
        "null",
        "token:null",
        "\"session\":{",
        "\"auth\":{\"value\":",
        "\"post\":{\"code\":\"a\",",
        "{\"post\":{\"code\":1,\"state\":",
        "\"auth\":{\"access\":",
        "\"token_name\":[",
        "\"token_name\":\"",
        "token_name='",
        "\"errors\":{\"password\":[",
        "\"password\":\"a b c\",",
        "\"pin\":{\"value\":",
        "passwd:",
        "passwd:a,",
        "passwd:a@",
        "password=a,b=",
        "password=@",
        "password=a&b@c,",
        "passcode:a,b@c.dd,",
        "[password]=>a@",
        "secret:[Filtered]@",
        "\"token_usage\":{",
        "\"token_usage\":{\"a\":1},",
    ];

    /// The start of a text, before one part many times.
    const STARTS: [&str; 6] = [
        "",
        "password=\"",
        "{\"password\":[",
        "{\"a\":\"",
        "token:",
        "authorization: digest ",
    ];

    /// The parts of a long key.
    const KEYS: [&str; 16] = [
        "authors",
        "authoring",
        "author",
        "authentic",
        "tokens_count",
        "session",
        "secretar",
        "possession",
        "assessid",
        "password",
        "pass_code",
        "sIDx",
        "aB",
        "dssn",
        "key.",
        "[code]",
    ];

    fn event(fields: Value) -> Event {
        let mut event = json!({
            "event_id": "f0e1d2c3-b4a5-4968-8776-655443322110",
            "timestamp": "2026-12-24T10:40:00.000000Z",
            "received_at": "2026-12-24T10:40:00.120000Z",
            "platform": "php",
            "level": "error",
            "source": {"protocol": "rustybar", "endpoint": "batch"},
        });
        let Value::Object(fields) = fields else {
            panic!("the test event is not an object");
        };
        for (key, value) in fields {
            event[key] = value;
        }
        serde_json::from_value(event).unwrap()
    }

    /// Events with the text in each place that has its own way to the rules:
    /// free text, a header, a URL, a body, a body of JSON that does not
    /// parse, and JSON in a string.
    fn events(text: &str) -> [Event; 2] {
        [
            event(json!({
                "message": {"formatted": text},
                "request": {
                    "url": format!("https://a.test/?q={text}"),
                    "headers": {"X-Note": format!("password=\"{text}")},
                    "data": text,
                },
            })),
            event(json!({
                "extra": {"json": format!("{{\"a\": {text}"), "string": format!("\"{text}\"")},
                "request": {"data": format!("[{text}")},
            })),
        ]
    }

    /// The units that make the searches read one text too many times. There
    /// is no limit, so the test finds the fault and not the limit.
    #[expect(clippy::needless_collect, reason = "all the threads start before the first join")]
    fn slow(units: &[(&str, String)]) -> Vec<String> {
        let threads = thread::available_parallelism().map_or(1, usize::from);
        thread::scope(|scope| {
            let threads: Vec<_> = units
                .chunks(units.len().div_ceil(threads))
                .map(|units| {
                    scope.spawn(move || {
                        let scrubber = Scrubber::defaults();
                        let mut slow = Vec::new();
                        for (start, unit) in units {
                            let text = format!("{start}{}", unit.repeat(384_usize.div_ceil(unit.len())));
                            let reads = peak::with_limit(usize::MAX, || {
                                for event in events(&text) {
                                    scrubber.scrub(event).unwrap();
                                }
                            });
                            if reads > MOST {
                                slow.push(format!("{start:?} {unit:?} {reads}"));
                            }
                        }
                        slow
                    })
                })
                .collect();
            threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
        })
    }

    /// The most reads of a hostile text, in hundredths. The limit is higher.
    const MOST: usize = 1000;

    #[test]
    fn no_hostile_text_is_read_many_times() {
        let mut units: Vec<(&str, String)> = FOUND.map(|unit| ("", unit.to_owned())).to_vec();
        for first in PARTS {
            for second in PARTS {
                units.extend(PARTS.map(|third| ("", format!("{first}{second}{third}"))));
            }
        }
        for first in PARTS.iter().chain(&MORE) {
            units.extend(STARTS.map(|start| (start, (*first).to_owned())));
            units.extend(PARTS.iter().chain(&MORE).map(|second| ("", format!("{first}{second}"))));
        }
        let slow = slow(&units);
        assert!(slow.is_empty(), "{} units\n{}", slow.len(), slow.join("\n"));
    }

    /// The names of a hostile event. The text before `*` repeats, so the name can be long.
    const NAMES: [&str; 18] = [
        "token*_type",
        "x*.password_check",
        "x*.password_policy",
        "token*_tokens",
        "token*_usage",
        "x*.token_id",
        "tokens*_used",
        "session*.timeout",
        "x*.authenticators",
        "x*.cvc_check",
        "x*.code",
        "x*.errors",
        "x*.session",
        "x*.response",
        "password*",
        "aB*",
        "!*auth",
        "\u{e9}*key",
    ];

    /// The names of a parent that changes a rule.
    const PARENTS: [&str; 12] = [
        "",
        "errors",
        "rules",
        "session",
        "auth",
        "authStore",
        "body",
        "query",
        "response",
        "request",
        "tokens",
        "0",
    ];

    /// An item of a long list, or of an object with many keys.
    fn items() -> [Value; 8] {
        [
            json!(1),
            json!("card_declined"),
            json!("The field is required."),
            json!({}),
            json!({"a": 1}),
            json!([1]),
            json!({"code": "a", "state": 1, "access": "b", "password_type": "c", "0": "d"}),
            json!("{\"password\": \"a b\", \"token_usage\": {\"a\": 1}}"),
        ]
    }

    /// The forms of a hostile value with about `size` bytes.
    fn values(item: &Value, name: &str, size: usize) -> [Value; 4] {
        let length = item.to_string().len();
        let count = size / (length + 1);
        let keys: serde_json::Map<String, Value> = (0..size / (length + 8))
            .map(|index| (format!("k{index}"), item.clone()))
            .collect();
        // The normalization and the JSON parser have a limit for the depth.
        let deep = (0..60).fold(json!(vec![item; count]), |value, _| json!([value]));
        let nested = (0..20).fold(json!(vec![item; count]), |value, _| json!({name: value}));
        [json!(vec![item; count]), Value::Object(keys), deep, nested]
    }

    /// The event with the value in each place that has its own way to the rules.
    fn hostile(parent: &str, name: &str, value: &Value) -> [Event; 6] {
        let object = json!({parent: {name: value}});
        let text = object.to_string();
        let pairs =
            format!("{parent}[{name}]=a&").repeat(1 + value.to_string().len() / (parent.len() + name.len() + 6));
        [
            event(json!({"extra": object})),
            event(json!({"contexts": object, "message": {"formatted": text}})),
            event(json!({"request": {"data": object}})),
            event(json!({"request": {"data": text}})),
            event(json!({"extra": {"a": text}, "message": {"formatted": format!("failed {text}")}})),
            event(
                json!({"request": {"data": pairs, "url": format!("https://a.test/?{pairs}"), "query_string": pairs}}),
            ),
        ]
    }

    /// A list of numbers under a long name was read one time for each number. The test counts the
    /// bytes, so it does not need a clock: a text with 4 times the size needs about 4 times the
    /// steps, and a fault of this type needs 16 times the steps.
    #[test]
    #[expect(clippy::needless_collect, reason = "all the threads start before the first join")]
    fn the_work_does_not_grow_faster_than_the_event() {
        const SIZE: usize = 700;
        let scrubber = Scrubber::defaults();
        let steps = |parent: &str, name: &str, item: &Value, form: usize, place: usize, size: usize| {
            let (start, end) = name.split_once('*').unwrap();
            let long = [parent, start].map(|unit| unit.repeat(size / unit.len().max(1)));
            // A long name, a long parent, and a short name with a longer value.
            let names = [
                (parent.to_owned(), format!("{}{end}", long[1])),
                (format!("{}{parent}", long[0]), format!("{start}{end}")),
                (parent.to_owned(), format!("{start}{end}")),
            ];
            names.map(|(parent, name)| {
                let value = &values(item, &format!("{start}{end}"), size)[form];
                let [event] = hostile(&parent, &name, value)
                    .into_iter()
                    .skip(place)
                    .take(1)
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap();
                peak::steps(|| {
                    scrubber.scrub(event).unwrap();
                })
            })
        };
        // Each pair of a name and an item gets each form, with other parents and other places.
        let check = |index: usize, name: &str| {
            let mut wrong = Vec::new();
            for (other, item) in items().iter().enumerate() {
                for form in 0..4 {
                    let place = (index + other + form) % 6;
                    let parent = PARENTS[(index + 5 * other + 7 * form + place) % PARENTS.len()];
                    let small = steps(parent, name, item, form, place, SIZE);
                    let large = steps(parent, name, item, form, place, SIZE * 4);
                    for (kind, (small, large)) in small.into_iter().zip(large).enumerate() {
                        if large > small * 6 + SIZE * 8 {
                            wrong.push(format!(
                                "{name} {parent:?} {item} {form} {place} {kind}: {small} {large}"
                            ));
                        }
                    }
                }
            }
            wrong
        };
        let wrong: Vec<String> = thread::scope(|scope| {
            let threads: Vec<_> = NAMES
                .iter()
                .enumerate()
                .map(|(index, name)| scope.spawn(move || check(index, name)))
                .collect();
            threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
        });
        assert!(wrong.is_empty(), "{} events\n{}", wrong.len(), wrong.join("\n"));
    }

    /// The words of `author` start a search for the end of the word.
    #[test]
    fn no_long_key_is_read_many_times() {
        for unit in KEYS {
            let key = unit.repeat(4096 / unit.len());
            let reads = peak::key_reads(|| {
                default_rule(&key, "");
            });
            assert!(reads < key.len() * 10, "{unit} {reads}");
        }
    }

    /// The limit can stop the rules at each byte. The text after that point
    /// must not stay.
    #[test]
    fn a_text_over_the_limit_keeps_no_secret() {
        // The scan of the signs jumps over `::` and `==`.
        let jumps = ["", "a::b ", "a == b ", "a::b === c "];
        let scrubber = Scrubber::defaults().with_hidden_emails(true);
        for text in [
            "a=1 b: 2 password=\"hunter2\" x",
            "password='a'b' secret=hunter2 token: 'hunter2'",
            r#"{"a": 1, "b": {"password": "hunter2"}, "token": hunter2, "c": 2}"#,
            r#"{"a": "{\"b\": 1, \"password\": \"hunter2\"}"} password="hunter2""#,
            r#""token": a {"pin":"hunter2"}"#,
            "<a>1</a> <password>hunter2</password>",
            "cmd --a 1 --password hunter2 '--token=hunter2 b'",
            "Authorization: Digest a=hunter2 b=hunter2",
            "Key (a, token)=(1, hunter2)",
            "a%40a.test hunter2%40a.test",
            "code=1&code=hunter2&a=1",
            "grant_type=1 code=hunter2",
            "https://a.test/#key=hunter2",
            "-----BEGIN PRIVATE KEY-----hunter2hunter2hunter2-----END PRIVATE KEY-----",
        ]
        .iter()
        .flat_map(|text| jumps.map(|jump| format!("{jump}{text}")))
        // Only JSON text tells the parent of `code`.
        .chain([r#"{"post": {"code": "hunter2", "state": 1}, "auth": {"token": "hunter2"}}"#.to_owned()])
        {
            for limit in 0..text.len() * 8 {
                for (fields, place) in [
                    (json!({"message": {"formatted": text}}), "message"),
                    (json!({"request": {"data": format!("[{text}")}}), "body"),
                    (json!({"extra": {"a": format!("{{\"a\": {text}")}}), "extra"),
                ] {
                    peak::with_limit(limit, || {
                        let scrubbed = serde_json::to_string(&scrubber.scrub(event(fields)).unwrap());
                        let scrubbed = scrubbed.unwrap();
                        assert!(!scrubbed.contains("hunter2"), "{place} {limit} {text}\n{scrubbed}");
                    });
                }
            }
        }
    }

    /// Each form of a quote walks back over all the quotes at the start. The
    /// time grows faster than the text, so the limit must stop it.
    #[test]
    fn a_walk_over_adjacent_quotes_is_counted() {
        let mut text = format!("x {}", "'".repeat(8 * 1024));
        for slashes in 1..60 {
            let quote = "\\".repeat(slashes) + "'";
            text.extend(["password=", &quote, " ", &quote, "y "]);
        }
        let reads = peak::with_limit(usize::MAX, || {
            Scrubber::defaults()
                .scrub(event(json!({"extra": {"a": text}})))
                .unwrap();
        });
        assert!(reads > super::MAX_READS * 100, "{reads}");
    }

    /// A usual text is far from the limit, also one with many keys.
    #[test]
    fn a_usual_text_is_read_a_few_times() {
        let scrubber = Scrubber::defaults();
        for line in [
            r#"{"id": 7, "user": {"name": "O'Brien", "password": "x"}, "note": "it's \"ok\"", "code": 3},"#,
            "INSERT INTO `users` (`id`, `password`, `bio`) VALUES (7, '$2y$12$abc', 'it''s', '', NULL);\n",
            "UPDATE users SET password = '', token = 'a''b' WHERE id = 7 AND session_id = '';\n",
            "DB_PASSWORD= APP_KEY=base64:7 password: '' token=\"\" cookie: a=b; c=7; key=7 code: 7\n",
            "#7 /app/vendor/laravel/src/Foo.php(12): Illuminate\\\\Foo->bar(Object(Closure), 'key', Array)\n",
            "function(e,t){var n=e.key,r={token:t,code:\"a\"};return n===r.code?e[\"key\"]:t(n,'x')}",
            "<a href=\"/reset?token=1&amp;key=2\" class='key'>it's a <code>key</code></a>\n",
        ] {
            let text = line.repeat(16 * 1024 / line.len());
            let reads = peak::with_limit(usize::MAX, || {
                for event in events(&text) {
                    scrubber.scrub(event).unwrap();
                }
            });
            assert!(reads < 500, "{reads} {line}");
        }
    }
}
