//! The abuse paths: the key check before the decode, the decode limits, the
//! default rate limit, the limit on invalid keys for each client IP, the
//! share of the spool for each project, and the public health answer.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "the test helpers stop the test on the first failure"
)]

use std::io::Write;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::ingest_support::*;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use ingest_core::limits::http;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const UNKNOWN_KEY: &str = "00000000000000000000000000000000";
const MIB: usize = 1024 * 1024;

/// A gzip body that decodes to about `mib` MiB of `{}` lines: a
/// small envelope header and millions of empty items. It is many copies of
/// one gzip member, so the test makes it fast.
fn bomb(mib: usize) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&b"{}\n".repeat(MIB / 3 + 1)).unwrap();
    let member = encoder.finish().unwrap();
    member.repeat(mib)
}

fn gzip_post(uri: &str, extra: &[(&str, &str)], body: Vec<u8>) -> Request<Body> {
    let mut headers = vec![
        ("content-type", "application/x-sentry-envelope"),
        ("content-encoding", "gzip"),
    ];
    headers.extend_from_slice(extra);
    post_with(uri, &headers, body)
}

fn small_event() -> Value {
    json!({"message": "Hello", "platform": "python"})
}

fn store_from(ip: &str, key: &str) -> Request<Body> {
    post_with(
        &format!("/api/1/store/?sentry_key={key}"),
        &[("content-type", "application/json"), ("x-forwarded-for", ip)],
        serde_json::to_vec(&small_event()).unwrap(),
    )
}

// ---- Finding 1: the key check comes before the decode ----

#[laravel::test]
async fn a_bomb_with_no_valid_key_is_refused_before_the_decode(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let body = bomb(24);
    assert!(body.len() < MIB, "the bomb is small: {}", body.len());
    let unknown_auth = format!("Sentry sentry_key={UNKNOWN_KEY}");

    let cases: Vec<(&str, Request<Body>, StatusCode)> = vec![
        (
            "envelope with no key",
            gzip_post("/api/1/envelope/", &[], body.clone()),
            StatusCode::FORBIDDEN,
        ),
        (
            "envelope with an unknown key in the query",
            gzip_post(&format!("/api/1/envelope/?sentry_key={UNKNOWN_KEY}"), &[], body.clone()),
            StatusCode::FORBIDDEN,
        ),
        (
            "envelope with an unknown key in the header",
            gzip_post("/api/1/envelope/", &[("x-sentry-auth", &unknown_auth)], body.clone()),
            StatusCode::FORBIDDEN,
        ),
        (
            "store with an unknown key",
            gzip_post(&format!("/api/1/store/?sentry_key={UNKNOWN_KEY}"), &[], body.clone()),
            StatusCode::FORBIDDEN,
        ),
        (
            "Rollbar item with an unknown token",
            gzip_post("/api/1/item/", &[("x-rollbar-access-token", UNKNOWN_KEY)], body.clone()),
            StatusCode::FORBIDDEN,
        ),
    ];
    for (name, request, status) in cases {
        let started = Instant::now();
        let answer = app.send(request).await;
        let elapsed = started.elapsed();
        assert_eq!(answer.status, status, "{name}: {}", answer.json);
        // The decoded byte count below is the real check. The time bound is wide, so a slow CI
        // machine does not fail it.
        assert!(elapsed < Duration::from_secs(5), "{name}: {elapsed:?}");
    }

    // Only the envelope with no key decoded its first line. No request
    // decoded the bomb.
    let decoded = app.state.metrics().decoded_bytes.total();
    assert!(
        decoded <= http::MAX_ENVELOPE_HEADER_BYTES as u64,
        "the ingest decoded {decoded} bytes"
    );
    assert_eq!(app.state.spool().pending(), 0);
}

/// One decoder for each content coding used one stack frame and one buffer
/// for each coding. 40,000 codings overflowed the stack of a blocking
/// thread and stopped the process, before the key check. Now the handler
/// counts the codings from the header before it reads the body.
#[laravel::test]
async fn a_long_list_of_codings_gets_400_before_the_read(laravel: Application) {
    assert_eq!(http::MAX_CODINGS, 2);
    let app = TestApp::new(&laravel).await;
    let long = vec!["gzip"; 50_000].join(",");
    let sentry_auth = format!("Sentry sentry_key={SENTRY_KEY}");
    let cases: Vec<(&str, Request<Body>)> = vec![
        (
            "envelope with no key",
            post_with(
                "/api/1/envelope/",
                &[
                    ("content-type", "application/x-sentry-envelope"),
                    ("content-encoding", &long),
                ],
                b"{}\n".to_vec(),
            ),
        ),
        (
            "envelope with a valid key",
            post_with(
                "/api/1/envelope/",
                &[("x-sentry-auth", &sentry_auth), ("content-encoding", &long)],
                b"{}\n".to_vec(),
            ),
        ),
        (
            "store with a valid key",
            post_with(
                &format!("/api/1/store/?sentry_key={SENTRY_KEY}"),
                &[("content-type", "application/json"), ("content-encoding", &long)],
                b"{}".to_vec(),
            ),
        ),
        (
            "Rollbar item with no header token",
            post_with(
                "/api/1/item/",
                &[("content-type", "application/json"), ("content-encoding", &long)],
                b"{}".to_vec(),
            ),
        ),
        (
            "Rollbar item with a valid token",
            post_with(
                "/api/1/item/",
                &[("x-rollbar-access-token", ROLLBAR_SERVER), ("content-encoding", &long)],
                b"{}".to_vec(),
            ),
        ),
    ];
    for (name, request) in cases {
        let started = Instant::now();
        let answer = app.send(request).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{name}: {}", answer.json);
        assert!(
            answer.text.contains("more than 2 content encodings"),
            "{name}: {}",
            answer.text
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{name}: {:?}",
            started.elapsed()
        );
    }
    assert_eq!(app.state.metrics().decoded_bytes.total(), 0);

    // The Sentry answer has the same shape as for an unknown coding.
    let answer = app
        .send(post_with(
            "/api/1/envelope/",
            &[("content-encoding", "gzip, gzip, gzip")],
            b"{}\n".to_vec(),
        ))
        .await;
    assert_eq!(answer.json["detail"], "the request has more than 2 content encodings");
    assert_eq!(
        answer.header("x-sentry-error"),
        Some("the request has more than 2 content encodings")
    );
    let answer = app
        .send(post_with(
            "/api/1/envelope/",
            &[("content-encoding", "lzma")],
            b"{}\n".to_vec(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.json["detail"], "the content encoding \"lzma\" is not supported");

    // Two codings still decode.
    let id = new_id();
    let header = json!({"event_id": id, "dsn": format!("http://{SENTRY_KEY}@localhost/1")});
    let mut inner = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    inner.write_all(&envelope(&header, &small_event())).unwrap();
    let mut outer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    outer.write_all(&inner.finish().unwrap()).unwrap();
    let answer = app
        .send(post_with(
            "/api/1/envelope/",
            &[("content-encoding", "gzip, gzip")],
            outer.finish().unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(answer.json["id"], id);
}

/// A form body of 20 MiB of `a&` is 10 million pairs. The ingest kept each
/// pair in memory (about 800 MB). Now it reads the pairs one at a time. The
/// tests run with no optimization, so these bodies are smaller.
#[laravel::test]
async fn a_form_with_many_pairs_gives_the_same_answer(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let form = "application/x-www-form-urlencoded";
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let answer = app.send(post(&uri, form, b"a&".repeat(MIB))).await;
    // The body itself is the payload, and it is not an envelope.
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.json);

    // Rollbar with the token only in the body: 1 MiB before the token check.
    let mut body = b"a&".repeat(MIB / 2 - 64);
    body.extend_from_slice(b"payload=%7B%7D");
    let answer = app.send(post("/api/1/item/", form, body)).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.json);
}

#[laravel::test]
async fn the_dsn_key_comes_from_the_first_line_only(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let id = new_id();
    let header = json!({"event_id": id, "dsn": format!("http://{SENTRY_KEY}@localhost/1")});
    let body = envelope(&header, &json!({"message": "from the DSN"}));
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&body).unwrap();

    let answer = app
        .send(gzip_post("/api/1/envelope/", &[], encoder.finish().unwrap()))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(answer.json["id"], id);
    assert_eq!(app.process().await, 1);

    // A first line that is longer than the limit is refused.
    let long = format!(
        "{{\"dsn\":\"http://{SENTRY_KEY}@localhost/1\",\"pad\":\"{}\"}}\n",
        "x".repeat(http::MAX_ENVELOPE_HEADER_BYTES)
    );
    let answer = app.send(post("/api/1/envelope/", "text/plain", long)).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.json);
}

#[laravel::test]
async fn a_valid_key_decodes_at_most_20_mib(laravel: Application) {
    assert_eq!(http::MAX_ENVELOPE_BYTES, 20 * MIB);
    let app = TestApp::new(&laravel).await;
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");

    let answer = app.send(gzip_post(&uri, &[], bomb(21))).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", answer.json);
    let decoded = app.state.metrics().decoded_bytes.total();
    assert!(decoded <= (20 * MIB + 1) as u64, "decoded {decoded}");

    // An attachment of 19 MiB fits. The ingest drops it.
    let attachment = 19 * MIB;
    let mut body = format!("{{}}\n{{\"type\":\"attachment\",\"length\":{attachment}}}\n").into_bytes();
    body.resize(body.len() + attachment, b'a');
    body.push(b'\n');
    let answer = app.send(post(&uri, "application/x-sentry-envelope", body)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);

    // A body of 21 MiB is too large before the decode.
    let answer = app
        .send(post(&uri, "application/x-sentry-envelope", vec![b' '; 21 * MIB]))
        .await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
}

/// The largest zstd block: 128 KiB.
const ZSTD_BLOCK: usize = 128 * 1024;

/// A zstd frame that decodes to `head` and then `blocks` RLE blocks of
/// 128 KiB of `fill`. Each RLE block is 4 bytes, so 1 GiB of output is
/// 32 KiB of body: a ratio of about 32768 to 1. The frame header gives no
/// content size and a window of 128 KiB.
fn zstd_bomb(head: &[u8], fill: u8, blocks: usize) -> Vec<u8> {
    fn block_header(last: bool, kind: u32, size: usize) -> [u8; 3] {
        let value = u32::from(last) | (kind << 1) | (u32::try_from(size).unwrap() << 3);
        let bytes = value.to_le_bytes();
        [bytes[0], bytes[1], bytes[2]]
    }
    // The magic number, a frame header descriptor with no flags, and a
    // window descriptor of 2^17 bytes.
    let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 0x38];
    if !head.is_empty() {
        // A raw block.
        frame.extend_from_slice(&block_header(false, 0, head.len()));
        frame.extend_from_slice(head);
    }
    for index in 0..blocks {
        // An RLE block: one byte, repeated `ZSTD_BLOCK` times.
        frame.extend_from_slice(&block_header(index + 1 == blocks, 1, ZSTD_BLOCK));
        frame.push(fill);
    }
    frame
}

fn zstd_post(uri: &str, content_type: &str, extra: &[(&str, &str)], body: Vec<u8>) -> Request<Body> {
    let mut headers = vec![("content-type", content_type), ("content-encoding", "zstd")];
    headers.extend_from_slice(extra);
    post_with(uri, &headers, body)
}

/// ruzstd 0.8.3 had a zstd decompression bomb (RUSTSEC-2026-0344). With a
/// valid key, the ingest decodes a zstd body only up to the decoded size
/// limit (`take` in `body::decode`) and answers 413. The decoded bytes stay
/// at the limit, not at the 1 GiB of the bomb, so the memory stays bounded.
#[laravel::test]
async fn a_zstd_bomb_with_a_valid_key_stops_at_the_decoded_limit(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let gib_blocks = 1024 * MIB / ZSTD_BLOCK;
    let dsn_header = format!("{{\"dsn\":\"http://{SENTRY_KEY}@localhost/1\"}}\n");
    let query_uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");

    // The decoder accepts the frame, so a 413 is the size limit and not a
    // decode error.
    let sample = zstd_bomb(b"{}\n", b' ', 2);
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(sample.as_slice()).unwrap();
    let mut plain = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut plain).unwrap();
    assert_eq!(plain.len(), 3 + 2 * ZSTD_BLOCK);

    let cases = [
        (
            "envelope with the key in the query",
            query_uri.as_str(),
            "application/x-sentry-envelope",
            &[][..],
            zstd_bomb(b"{}\n", b' ', gib_blocks),
            http::MAX_ENVELOPE_BYTES,
        ),
        (
            "envelope with the key only in the DSN",
            "/api/1/envelope/",
            "application/x-sentry-envelope",
            &[][..],
            zstd_bomb(dsn_header.as_bytes(), b'\n', gib_blocks),
            http::MAX_ENVELOPE_BYTES,
        ),
        (
            "Rollbar item with a valid token",
            "/api/1/item/",
            "application/json",
            &[("x-rollbar-access-token", ROLLBAR_SERVER)][..],
            zstd_bomb(b"{\"data\":{\"pad\":\"", b'x', gib_blocks),
            http::MAX_EVENT_BODY_BYTES,
        ),
    ];
    for (name, uri, content_type, extra, body, limit) in cases {
        assert!(body.len() < 40 * 1024, "{name}: the bomb is small: {}", body.len());
        let before = app.state.metrics().decoded_bytes.total();
        let started = Instant::now();
        let answer = app.send(zstd_post(uri, content_type, extra, body)).await;
        let elapsed = started.elapsed();
        let decoded = app.state.metrics().decoded_bytes.total() - before;
        assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{name}: {}", answer.json);
        // The DSN case also decodes the first line before the key check.
        let bound = (limit + 1 + http::MAX_ENVELOPE_HEADER_BYTES) as u64;
        assert!(decoded <= bound, "{name}: the ingest decoded {decoded} bytes");
        assert!(
            decoded > limit as u64,
            "{name}: the ingest decoded only {decoded} bytes"
        );
        assert!(elapsed < Duration::from_secs(5), "{name}: {elapsed:?}");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

/// A zstd frame with one compressed block that makes about 1 GiB of output,
/// the shape of RUSTSEC-2026-0344. The block has `count` sequences (128 to
/// 32511). Each sequence copies 1 literal (an RLE literals section of
/// `count` bytes of `x`) and then a match of 131,074 bytes at offset 1. The
/// three code tables are in RLE mode (literal length code 1, offset code 2,
/// match length code 52), so each sequence is 18 bits of the bitstream: 16
/// bits of 1 for the match length and 2 bits of 0 for the offset. A block
/// may make at most 128 KiB (RFC 8878, Block_Maximum_Size). ruzstd 0.8.3 did
/// not check this, and made the whole output of the block in memory.
fn zstd_one_block_bomb(count: usize) -> Vec<u8> {
    assert!((128..0x7F00).contains(&count));
    let mut block = Vec::new();
    // The literals section: RLE literals with a 20-bit size, then the byte.
    let header = 1 | (3 << 2) | (u32::try_from(count).unwrap() << 4);
    block.extend_from_slice(&header.to_le_bytes()[..3]);
    block.push(b'x');
    // The sequences section header: the count in 2 bytes, then RLE mode for
    // the three tables and the one code of each table.
    block.extend_from_slice(&[0x80 + (count >> 8) as u8, (count & 0xFF) as u8, 0x54, 1, 2, 52]);
    // The bitstream. The decoder reads it from the end, so in each
    // sequence the bits of the offset come last. The states use no bits.
    let mut bits: Vec<bool> = Vec::with_capacity(count * 18 + 8);
    for _ in 0..count {
        bits.extend([true; 16]);
        bits.extend([false; 2]);
    }
    bits.push(true);
    for chunk in bits.chunks(8) {
        block.push(chunk.iter().enumerate().map(|(bit, set)| u8::from(*set) << bit).sum());
    }
    // The magic number, no flags, a window of 128 KiB, and one last
    // compressed block.
    let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x00, 0x38];
    let header = 1 | (2 << 1) | (u32::try_from(block.len()).unwrap() << 3);
    frame.extend_from_slice(&header.to_le_bytes()[..3]);
    frame.extend_from_slice(&block);
    frame
}

/// The exact shape of RUSTSEC-2026-0344: one zstd block of 18 KB that makes
/// 1 GiB. ruzstd 0.8.3 decoded all of it in one step, so the limit of the
/// decoded size in `body::decode` came too late. ruzstd 0.9.1 refuses the
/// block after 128 KiB. The ingest answers 400 at once, with bounded memory.
#[laravel::test]
async fn a_zstd_block_that_makes_a_gigabyte_is_refused(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let count = 8000;
    let body = zstd_one_block_bomb(count);
    assert!(body.len() < 20 * 1024, "the bomb is small: {}", body.len());

    // The decoder reads the frame header and refuses the block for the size
    // of its output, so the 400 is the fix of the advisory.
    let error = std::io::Read::read_to_end(
        &mut ruzstd::decoding::StreamingDecoder::new(body.as_slice()).unwrap(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("TooManyBytesGenerated"), "{error}");

    let query_uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let cases = [
        (
            "envelope with the key in the query",
            query_uri.as_str(),
            "application/x-sentry-envelope",
            &[][..],
        ),
        (
            "Rollbar item with a valid token",
            "/api/1/item/",
            "application/json",
            &[("x-rollbar-access-token", ROLLBAR_SERVER)][..],
        ),
    ];
    for (name, uri, content_type, extra) in cases {
        let before = app.state.metrics().decoded_bytes.total();
        let started = Instant::now();
        let answer = app.send(zstd_post(uri, content_type, extra, body.clone())).await;
        let elapsed = started.elapsed();
        let decoded = app.state.metrics().decoded_bytes.total() - before;
        assert!(
            [StatusCode::BAD_REQUEST, StatusCode::PAYLOAD_TOO_LARGE].contains(&answer.status),
            "{name}: {} {}",
            answer.status,
            answer.text
        );
        assert!(
            decoded <= ZSTD_BLOCK as u64,
            "{name}: the ingest decoded {decoded} bytes"
        );
        assert!(elapsed < Duration::from_secs(5), "{name}: {elapsed:?}");
    }
    assert_eq!(app.state.spool().pending(), 0);
}

#[laravel::test]
async fn an_envelope_with_more_than_100_items_is_413(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let items = |count: usize| {
        let mut body = b"{}\n".to_vec();
        for _ in 0..count {
            body.extend_from_slice(b"{\"type\":\"session\"}\n{\"sid\":\"x\"}\n");
        }
        body
    };
    let answer = app.send(post(&uri, "text/plain", items(100))).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    let answer = app.send(post(&uri, "text/plain", items(101))).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", answer.json);
}

#[laravel::test]
async fn a_busy_decoder_answers_429(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| {
            s.decode_slots = 0;
            s.decode_wait = Duration::from_millis(50);
        })
        .await;

    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("retry-after"), Some("1"));
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("1::organization"));

    let item = json!({"data": {"body": {"message": {"body": "x"}}}});
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-rollbar-access-token", ROLLBAR_SERVER),
            ],
            serde_json::to_vec(&item).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.json["err"], 1);
    assert_eq!(answer.header("retry-after"), Some("1"));
    assert_eq!(app.state.spool().pending(), 0);
}

/// The test runtime has one thread, as a busy server has no free HTTP
/// thread. Each bomb has a valid key, so the ingest decodes it up to the
/// limit. The decode runs on the blocking threads, so `/healthz` does not
/// wait for the bombs.
#[laravel::test]
async fn healthz_answers_while_bombs_run(laravel: Application) {
    let app = Arc::new(TestApp::new(&laravel).await);
    let body = bomb(21);
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let mut bombs = Vec::new();
    for index in 0..16 {
        let app = Arc::clone(&app);
        let request = if index % 4 == 3 {
            gzip_post("/api/1/envelope/", &[], body.clone())
        } else {
            gzip_post(&uri, &[], body.clone())
        };
        bombs.push(tokio::spawn(async move { app.send(request).await.status }));
    }
    // Each check is a new task behind the bombs in the queue of the one
    // thread.
    for _ in 0..5 {
        let app = Arc::clone(&app);
        let started = Instant::now();
        let status = tokio::spawn(async move {
            app.send(Request::get("/healthz").body(Body::empty()).unwrap())
                .await
                .status
        })
        .await
        .unwrap();
        let elapsed = started.elapsed();
        assert_eq!(status, StatusCode::OK);
        // The in-process test client copies each 21 MiB bomb body on the test thread, so the
        // bound is wider than on a real server. A decode on the request thread takes seconds.
        assert!(elapsed < Duration::from_millis(1000), "healthz took {elapsed:?}");
    }
    for task in bombs {
        let status = task.await.unwrap();
        assert!(
            [
                StatusCode::PAYLOAD_TOO_LARGE,
                StatusCode::FORBIDDEN,
                StatusCode::TOO_MANY_REQUESTS
            ]
            .contains(&status),
            "{status}"
        );
    }
}

// ---- Finding 2: the default rate limit and the abuse limits ----

#[laravel::test]
async fn the_default_rate_limit_applies_when_no_limit_is_set(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.default_rate_limit = Some(3))
        .await;

    for _ in 0..3 {
        assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    }
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("20::project"));

    // A key with its own limit does not get the default.
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 100 WHERE id = 2")
        .await;
    app.reload().await;
    let item = json!({"data": {"platform": "linux", "body": {"message": {"body": "x"}}}});
    for _ in 0..5 {
        let answer = app
            .send(post_with(
                "/api/1/item/",
                &[
                    ("content-type", "application/json"),
                    ("x-rollbar-access-token", ROLLBAR_SERVER),
                ],
                serde_json::to_vec(&item).unwrap(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    }
}

#[laravel::test]
async fn the_default_rate_limit_is_1000_events_each_minute(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    assert_eq!(app.settings.default_rate_limit, Some(1000));
}

#[laravel::test]
async fn invalid_keys_from_one_ip_get_429_after_60(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let scanner = "203.0.113.7";

    for attempt in 0..60 {
        let answer = app.send(store_from(scanner, UNKNOWN_KEY)).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "attempt {attempt}");
    }
    let answer = app.send(store_from(scanner, UNKNOWN_KEY)).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(answer.header("retry-after").is_some());

    // The other routes share the limit of the IP address.
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-forwarded-for", scanner),
                ("x-rollbar-access-token", UNKNOWN_KEY),
            ],
            "{}",
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.json["err"], 1);
    let answer = app
        .send(post_with(
            "/api/1/envelope/",
            &[("content-type", "text/plain"), ("x-forwarded-for", scanner)],
            envelope(&json!({}), &small_event()),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);

    // Another IP address gets 403. A valid key from the same address
    // still works.
    let answer = app.send(store_from("203.0.113.8", UNKNOWN_KEY)).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    let answer = app.send(store_from(scanner, SENTRY_KEY)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);

    // One minute later the address can try again.
    app.set_time("2026-12-11T10:01:00Z");
    let answer = app.send(store_from(scanner, UNKNOWN_KEY)).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
}

#[laravel::test]
async fn a_blocked_address_with_no_key_gets_413_before_429(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let scanner = "203.0.113.9";
    for _ in 0..61 {
        app.send(store_from(scanner, UNKNOWN_KEY)).await;
    }
    let rollbar = |body: Vec<u8>| {
        post_with(
            "/api/1/item/",
            &[("content-type", "application/json"), ("x-forwarded-for", scanner)],
            body,
        )
    };
    let sentry = |body: Vec<u8>| {
        post_with(
            "/api/1/envelope/",
            &[("content-type", "text/plain"), ("x-forwarded-for", scanner)],
            body,
        )
    };

    // A body over the limit of the route gets 413 first.
    let answer = app.send(rollbar(vec![b' '; http::MAX_EVENT_BODY_BYTES + 1])).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", answer.text);
    assert_eq!(answer.json["err"], 1);
    let answer = app.send(sentry(vec![b' '; http::MAX_ENVELOPE_BYTES + 1])).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(answer.header("x-sentry-error").is_some());

    // A body in the limit gets the 429 of the protocol.
    let answer = app.send(rollbar(b"{}".to_vec())).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.json["err"], 1);
    assert!(answer.header("retry-after").is_some());
    let answer = app.send(sentry(envelope(&json!({}), &small_event()))).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(answer.header("x-sentry-rate-limits").is_some());
}

#[laravel::test]
async fn a_project_cannot_fill_more_than_its_share_of_the_spool(laravel: Application) {
    let mut app = TestApp::new(&laravel)
        .await
        .with_settings(|s| {
            s.spool_max_bytes = 4000;
            s.spool_project_max_percent = 50;
        })
        .await;

    let mut accepted = 0;
    let limited = loop {
        let answer = send_event(&app, &small_event()).await;
        if answer.status != StatusCode::OK {
            break answer;
        }
        accepted += 1;
        assert!(accepted < 20, "project 1 filled the spool");
    };
    assert!(accepted > 0);
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.header("x-sentry-rate-limits"), Some("10::project"));
    // The share check comes before the write, so one request can go a
    // little over the share. The spool is not full.
    assert!(app.state.spool().project_bytes(1) < 2500);
    assert!(!app.state.spool().is_full());

    // Project 2 still has its share.
    let answer = app
        .send(post(
            &format!("/api/2/store/?sentry_key={OTHER_PROJECT_KEY}"),
            "application/json",
            serde_json::to_vec(&small_event()).unwrap(),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);

    // When the worker writes the events, project 1 can send again.
    app.process().await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
}

// ---- Finding 4: the public health answer ----

fn health_from(peer: &str, forwarded: Option<&str>) -> Request<Body> {
    let mut builder = Request::get("/healthz");
    if let Some(forwarded) = forwarded {
        builder = builder.header("x-forwarded-for", forwarded);
    }
    let mut request = builder.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ConnectInfo::<SocketAddr>(peer.parse().unwrap()));
    request
}

#[laravel::test]
async fn healthz_gives_the_detail_only_to_the_loopback(laravel: Application) {
    let app = TestApp::new(&laravel).await;

    // The app calls 127.0.0.1:8081 directly.
    let local = app.send(health_from("127.0.0.1:40000", None)).await;
    assert_eq!(local.status, StatusCode::OK);
    assert_eq!(local.json["version"], env!("CARGO_PKG_VERSION"));
    assert!(local.json["ingest"]["spool"].is_object());
    let local = app.send(health_from("[::1]:40000", None)).await;
    assert!(local.json["ingest"].is_object());

    // NGINX sends /ingest/healthz from 127.0.0.1 with X-Forwarded-For.
    let proxied = app.send(health_from("127.0.0.1:40000", Some("203.0.113.9"))).await;
    assert_eq!(proxied.status, StatusCode::OK);
    assert_eq!(proxied.json, json!({"status": "ok"}));

    let remote = app.send(health_from("198.51.100.2:40000", None)).await;
    assert_eq!(remote.json, json!({"status": "ok"}));

    laravel::db::default_connection().unwrap().close().await;
    let remote = app.send(health_from("198.51.100.2:40000", None)).await;
    assert_eq!(remote.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(remote.json, json!({"status": "fail"}));
}

// ---- The bodies before the key check: a time limit and a shared byte budget ----

/// A body that sends `chunks` and then never ends, as a slow client.
fn stalled(chunks: Vec<Vec<u8>>) -> Body {
    let chunks = futures_util::stream::iter(
        chunks
            .into_iter()
            .map(|chunk| Ok::<_, std::io::Error>(bytes::Bytes::from(chunk))),
    );
    Body::from_stream(futures_util::StreamExt::chain(chunks, futures_util::stream::pending()))
}

/// Calls the handler with a streamed body. The test app collects the body before it sends it, so
/// it cannot send a slow body.
async fn stream_to(app: &TestApp, route: &str, headers: &[(&str, &str)], body: Body) -> axum::response::Response {
    let request = post_with(route, headers, body);
    let ip = Some("198.51.100.4".to_string());
    let call = async {
        if route.starts_with("/api/1/item/") {
            app::ingest::http::rollbar::item(&app.state, request, ip).await
        } else if route.contains("/store/") {
            app::ingest::http::sentry::store(&app.state, request, ip).await
        } else {
            app::ingest::http::sentry::envelope(&app.state, request, ip).await
        }
    };
    tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .unwrap_or_else(|_| panic!("{route}: the handler waited for the body with no time limit"))
}

/// A name, a route and the headers of a request.
type Case<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>);

#[laravel::test]
async fn a_slow_body_gets_408_and_holds_no_bytes(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.body_timeout = Duration::from_millis(200))
        .await;
    let store_route = format!("/api/1/store/?sentry_key={SENTRY_KEY}");
    let cases: [Case<'_>; 4] = [
        (
            "an envelope with no key",
            "/api/1/envelope/",
            vec![("content-type", "text/plain")],
        ),
        (
            "an envelope with a key",
            "/api/1/envelope/",
            vec![
                ("content-type", "text/plain"),
                ("x-sentry-auth", "Sentry sentry_key=5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c"),
            ],
        ),
        (
            "a store event with a key",
            &store_route,
            vec![("content-type", "application/json")],
        ),
        (
            "a Rollbar item with no token",
            "/api/1/item/",
            vec![("content-type", "application/json")],
        ),
    ];
    for (name, route, headers) in cases {
        let response = stream_to(&app, route, &headers, stalled(vec![b"{".to_vec(); 3])).await;
        assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT, "{name}");
        assert_eq!(app.state.unverified_bytes(), 0, "{name}");
    }
}

#[laravel::test]
async fn an_envelope_with_no_key_holds_only_its_first_bytes(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    // An envelope with a DSN of an unknown key and 10 MiB of items. The stream reads the bytes
    // that the handler holds before the key check while it sends the body.
    let header = format!("{{\"dsn\":\"http://{UNKNOWN_KEY}@localhost/1\"}}\n");
    let state = app.state.clone();
    let peak = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = Arc::clone(&peak);
    let chunks = std::iter::once(header.into_bytes()).chain((0..160).map(|_| b"{}\n".repeat(64 * 1024 / 3)));
    let body = Body::from_stream(futures_util::stream::iter(chunks.map(move |chunk| {
        seen.fetch_max(state.unverified_bytes(), std::sync::atomic::Ordering::Relaxed);
        Ok::<_, std::io::Error>(bytes::Bytes::from(chunk))
    })));

    let response = stream_to(&app, "/api/1/envelope/", &[("content-type", "text/plain")], body).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let peak = peak.load(std::sync::atomic::Ordering::Relaxed);
    assert!(peak <= 256 * 1024, "the handler held {peak} bytes before the key check");
    assert_eq!(app.state.unverified_bytes(), 0);

    // An envelope with a valid DSN key reads the whole body after the key check.
    let id = new_id();
    let header = json!({"event_id": id, "dsn": format!("http://{SENTRY_KEY}@localhost/1")});
    let mut body = envelope(&header, &small_event());
    body.extend(std::iter::repeat_n(b'\n', 300 * 1024));
    let answer = app.send(post("/api/1/envelope/", "text/plain", body)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(answer.json["id"], id);
}

#[laravel::test]
async fn bodies_with_no_key_share_a_byte_budget(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.unverified_body_bytes = 256 * 1024)
        .await;

    // A slow Rollbar item with no token holds 200 KiB.
    let state = app.state.clone();
    let slow = tokio::spawn(async move {
        let request = post_with(
            "/api/1/item/",
            &[("content-type", "application/json")],
            stalled(vec![vec![b' '; 200 * 1024]]),
        );
        app::ingest::http::rollbar::item(&state, request, None).await
    });
    let started = Instant::now();
    while app.state.unverified_bytes() < 200 * 1024 {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the slow item holds no bytes"
        );
        tokio::task::yield_now().await;
    }

    // Another request with no key gets 429 when the budget has no room for its body.
    let answer = app
        .send(post_with(
            "/api/1/item/",
            &[("content-type", "application/json")],
            vec![b' '; 100 * 1024],
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.text);
    assert_eq!(answer.json["err"], 1);
    assert_eq!(answer.header("retry-after"), Some("1"));
    let mut big = envelope(&json!({}), &small_event());
    big.extend(std::iter::repeat_n(b'\n', 100 * 1024));
    let answer = app.send(post("/api/1/envelope/", "text/plain", big.clone())).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.text);
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("1::organization"));

    // A request with a valid key in a header does not use the budget.
    let answer = app
        .send(post_with(
            &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
            &[("content-type", "text/plain")],
            big,
        ))
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);

    // The bytes go back when the slow request stops.
    slow.abort();
    let _ = slow.await;
    assert_eq!(app.state.unverified_bytes(), 0);
}

// ---- The abuse limits of the review of 2026-12-16 ----

/// Before the key check, a body that is not valid cost a decode and did not
/// count in the failure limit. One client with no key could send such bodies
/// in a loop. Now each refusal before the key check counts.
#[laravel::test]
async fn refusals_before_the_key_check_count_as_failures(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let sender = "203.0.113.20";
    let sentry = || {
        post_with(
            "/api/1/envelope/",
            &[("content-type", "text/plain"), ("x-forwarded-for", sender)],
            b"not json\n{}\n".to_vec(),
        )
    };
    for attempt in 0..60 {
        let answer = app.send(sentry()).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "attempt {attempt}");
        assert_eq!(
            answer.json["detail"],
            "The envelope is not valid: the envelope header is not a JSON object."
        );
    }
    let answer = app.send(sentry()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert!(answer.header("x-sentry-rate-limits").is_some());
    // A valid key from the same address still works.
    let answer = app.send(store_from(sender, SENTRY_KEY)).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);

    // Rollbar with the token only in the body: a body that is not JSON, and
    // a coding that is not known.
    let other = "203.0.113.21";
    let rollbar = |encoding: &'static str| {
        post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("content-encoding", encoding),
                ("x-forwarded-for", other),
            ],
            b"not json".to_vec(),
        )
    };
    for attempt in 0..30 {
        let answer = app.send(rollbar("identity")).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "attempt {attempt}");
        assert_eq!(answer.json["message"], "The request body is not a JSON object.");
        let answer = app.send(rollbar("lzma")).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "attempt {attempt}");
    }
    let answer = app.send(rollbar("identity")).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert_eq!(answer.json["err"], 1);

    // After the key check, a body that is not valid does not count.
    let checked = "203.0.113.22";
    for attempt in 0..70 {
        let answer = app
            .send(post_with(
                "/api/1/item/",
                &[
                    ("content-type", "application/json"),
                    ("x-rollbar-access-token", ROLLBAR_SERVER),
                    ("x-forwarded-for", checked),
                ],
                b"not json".to_vec(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "attempt {attempt}");
    }
}

/// The Rollbar handler reads only `access_token` before the token check.
/// The answers are the same as with the full parse.
#[laravel::test]
async fn the_rollbar_body_token_is_checked_before_the_item_is_built(laravel: Application) {
    let mut app = TestApp::new(&laravel).await;
    let send = |body: Vec<u8>| post("/api/1/item/", "application/json", body);
    let item = |token: Value| {
        serde_json::to_vec(&json!({
            "access_token": token,
            "data": {"platform": "linux", "body": {"message": {"body": "x"}}, "big": "y".repeat(100_000)}
        }))
        .unwrap()
    };
    let answer = app.send(send(item(json!(UNKNOWN_KEY)))).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.json);
    let answer = app.send(send(item(json!(42)))).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.json);
    let answer = app.send(send(item(Value::Null))).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.json);
    let answer = app.send(send(b"[1]".to_vec())).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.json);

    // An escaped token and a repeated key work as before.
    let escaped = format!(
        r#"{{"access_token":"1{}","data":{{"body":{{"message":{{"body":"x"}}}}}}}}"#,
        &ROLLBAR_SERVER[1..]
    );
    let answer = app.send(send(escaped.into_bytes())).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    let repeated = format!(
        r#"{{"access_token":"{UNKNOWN_KEY}","access_token":"{ROLLBAR_SERVER}","data":{{"body":{{"message":{{"body":"x"}}}}}}}}"#
    );
    let answer = app.send(send(repeated.into_bytes())).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    assert_eq!(app.process().await, 2);
}

/// A key over its rate limit got 429 only after the full read and decode.
/// Now it gets 429 before the read, with the same headers.
#[laravel::test]
async fn a_key_over_its_rate_limit_gets_429_before_the_read(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 1 WHERE id IN (1, 2)")
        .await;
    app.reload().await;

    // Sentry: one event, then a bomb with the key in the query.
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::OK);
    let decoded = app.state.metrics().decoded_bytes.total();
    let uri = format!("/api/1/envelope/?sentry_key={SENTRY_KEY}");
    let answer = app.send(gzip_post(&uri, &[], bomb(8))).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("60::key"));
    assert_eq!(answer.header("retry-after"), Some("60"));
    assert_eq!(answer.json["detail"], "The key or the project is over its rate limit.");
    let answer = app
        .send(gzip_post(
            &format!("/api/1/store/?sentry_key={SENTRY_KEY}"),
            &[],
            bomb(1),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert_eq!(app.state.metrics().decoded_bytes.total(), decoded);

    // The key only in the DSN: the handler decodes only the first line.
    let header = json!({"dsn": format!("http://{SENTRY_KEY}@localhost/1")});
    let answer = app
        .send(post(
            "/api/1/envelope/",
            "application/x-sentry-envelope",
            envelope(&header, &small_event()),
        ))
        .await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert_eq!(answer.header("x-sentry-rate-limits"), Some("60::key"));

    // Rollbar with the token in the header.
    let item = json!({"data": {"platform": "linux", "body": {"message": {"body": "x"}}}});
    let rollbar = |body: Vec<u8>| {
        post_with(
            "/api/1/item/",
            &[
                ("content-type", "application/json"),
                ("x-rollbar-access-token", ROLLBAR_SERVER),
            ],
            body,
        )
    };
    let answer = app.send(rollbar(serde_json::to_vec(&item).unwrap())).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.json);
    let decoded = app.state.metrics().decoded_bytes.total();
    let answer = app.send(rollbar(b"not json".to_vec())).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS, "{}", answer.json);
    assert_eq!(answer.json["message"], "The access token is over its rate limit.");
    assert_eq!(answer.header("x-rate-limit-limit"), Some("1"));
    assert_eq!(answer.header("x-rate-limit-remaining"), Some("0"));
    assert_eq!(answer.header("retry-after"), Some("60"));
    assert!(answer.header("x-rate-limit-reset").is_some());
    assert_eq!(answer.header("x-rate-limit-remaining-seconds"), Some("60"));
    assert_eq!(app.state.metrics().decoded_bytes.total(), decoded);
}

/// A client report gives any `quantity`. Two reports of `u64::MAX` wrapped
/// the counter in a release build, and stopped the request with a panic in
/// a debug build. Now the counts saturate.
#[laravel::test]
async fn a_huge_client_report_quantity_saturates(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let max = u64::MAX;
    let report = format!(r#"{{"discarded_events":[{{"quantity":{max}}},{{"quantity":{max}}}]}}"#);
    let body = format!("{{}}\n{{\"type\":\"client_report\"}}\n{report}\n{{\"type\":\"client_report\"}}\n{report}\n");
    for _ in 0..2 {
        let answer = app
            .send(post(
                &format!("/api/1/envelope/?sentry_key={SENTRY_KEY}"),
                "application/x-sentry-envelope",
                body.clone(),
            ))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.text);
    }
    let health = app.send(health_from("127.0.0.1:40000", None)).await;
    assert_eq!(health.status, StatusCode::OK, "{}", health.text);
    let ingest = &health.json["ingest"];
    assert_eq!(ingest["totals"]["client_discarded"], json!(max), "{ingest}");
    assert_eq!(ingest["last_minute"]["client_discarded"], json!(max), "{ingest}");
}
