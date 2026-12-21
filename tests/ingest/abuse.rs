//! The abuse paths: the key check before the decode, the decode limits, the default rate limit,
//! the share of the spool for each project, and the public health answer.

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
use axum::http::Request;
use ingest_core::limits::http;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const UNKNOWN_KEY: &str = "mts_ffffffffffffffffffffffffffffffff";
const MIB: usize = 1024 * 1024;

/// A gzip body that decodes to about `mib` MiB of spaces. It is many copies of one gzip member,
/// so the test makes it fast.
fn bomb(mib: usize) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&vec![b' '; MIB]).unwrap();
    let member = encoder.finish().unwrap();
    member.repeat(mib)
}

/// A v1 request with an encoded body. `key` goes into the `Authorization` header.
fn encoded_post(key: Option<&str>, encoding: &str, body: Vec<u8>) -> Request<Body> {
    let authorization = key.map(|key| format!("Bearer {key}"));
    let mut headers = vec![("content-type", "application/json"), ("content-encoding", encoding)];
    if let Some(authorization) = &authorization {
        headers.push(("authorization", authorization.as_str()));
    }
    post_with(BATCH_URI, &headers, body)
}

fn small_event() -> Value {
    json!({"message": "Hello", "platform": "python"})
}

// ---- Finding 1: the key check comes before the decode ----

#[laravel::test]
async fn a_bomb_with_no_valid_key_is_refused_before_the_decode(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let body = bomb(24);
    assert!(body.len() < MIB, "the bomb is small: {}", body.len());

    let cases = [
        ("no key", None, StatusCode::UNAUTHORIZED),
        ("an unknown key", Some(UNKNOWN_KEY), StatusCode::FORBIDDEN),
        ("a disabled key", Some(DISABLED_KEY), StatusCode::FORBIDDEN),
        ("an old Sentry key", Some(OLD_SENTRY_KEY), StatusCode::UNAUTHORIZED),
    ];
    for (name, key, status) in cases {
        let started = Instant::now();
        let answer = app.send(encoded_post(key, "gzip", body.clone())).await;
        let elapsed = started.elapsed();
        assert_eq!(answer.status, status, "{name}: {}", answer.json);
        // The decoded byte count below is the real check. The time bound is wide, so a slow CI
        // machine does not fail it.
        assert!(elapsed < Duration::from_secs(5), "{name}: {elapsed:?}");
    }

    assert_eq!(
        app.state.metrics().decoded_bytes.total(),
        0,
        "no request decoded the bomb"
    );
    assert_eq!(app.state.spool().pending(), 0);
}

/// One decoder for each content coding used one stack frame and one buffer for each coding.
/// 40,000 codings overflowed the stack of a blocking thread and stopped the process. Now the
/// handler counts the codings from the header before it reads the body.
#[laravel::test]
async fn a_long_list_of_codings_is_refused_before_the_read(laravel: Application) {
    assert_eq!(http::MAX_CODINGS, 2);
    let app = TestApp::new(&laravel).await;
    let long = vec!["gzip"; 50_000].join(",");

    let started = Instant::now();
    let answer = app.send(encoded_post(Some(INGEST_KEY), &long, b"{}".to_vec())).await;
    assert_eq!(answer.status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{}", answer.text);
    assert_eq!(answer.json["error"]["code"], "unsupported_encoding");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(app.state.metrics().decoded_bytes.total(), 0);
}

#[laravel::test]
async fn a_valid_key_decodes_at_most_20_mib(laravel: Application) {
    assert_eq!(http::MAX_BATCH_BYTES, 20 * MIB);
    let app = TestApp::new(&laravel).await;

    let answer = app.send(encoded_post(Some(INGEST_KEY), "gzip", bomb(21))).await;
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", answer.json);
    let decoded = app.state.metrics().decoded_bytes.total();
    assert!(decoded <= (20 * MIB + 1) as u64, "decoded {decoded}");
    assert_eq!(app.state.spool().pending(), 0);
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

/// ruzstd 0.8.3 had a zstd decompression bomb (RUSTSEC-2026-0344). With a valid key, the ingest
/// decodes a zstd body only up to the decoded size limit (`take` in `body::decode`) and answers
/// 413. The decoded bytes stay at the limit, not at the 1 GiB of the bomb, so the memory stays
/// bounded.
#[laravel::test]
async fn a_zstd_bomb_with_a_valid_key_stops_at_the_decoded_limit(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let gib_blocks = 1024 * MIB / ZSTD_BLOCK;

    // The decoder accepts the frame, so a 413 is the size limit and not a decode error.
    let sample = zstd_bomb(b"{}\n", b' ', 2);
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(sample.as_slice()).unwrap();
    let mut plain = Vec::new();
    std::io::Read::read_to_end(&mut decoder, &mut plain).unwrap();
    assert_eq!(plain.len(), 3 + 2 * ZSTD_BLOCK);

    let body = zstd_bomb(b"{\"items\":[], \"pad\":\"", b'x', gib_blocks);
    assert!(body.len() < 40 * 1024, "the bomb is small: {}", body.len());
    let started = Instant::now();
    let answer = app.send(encoded_post(Some(INGEST_KEY), "zstd", body)).await;
    let elapsed = started.elapsed();
    let decoded = app.state.metrics().decoded_bytes.total();
    assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", answer.json);
    let limit = http::MAX_BATCH_BYTES;
    assert!(decoded <= (limit + 1) as u64, "the ingest decoded {decoded} bytes");
    assert!(decoded > limit as u64, "the ingest decoded only {decoded} bytes");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert_eq!(app.state.spool().pending(), 0);
}

/// A zstd frame with one compressed block that makes about 1 GiB of output,
/// the shape of RUSTSEC-2026-0344. The block has `count` sequences (128 to
/// 32511). Each sequence copies 1 literal (an RLE literals section of
/// `count` bytes of `x`) and then a match of 131,074 bytes at offset 1. The
/// three code tables are in RLE mode (literal length code 1, offset code 2,
/// match length code 52), so each sequence is 18 bits of the bitstream: 16
/// bits of 1 for the match length and 2 bits of 0 for the offset. A block
/// may make at most 128 KiB (RFC 8878, `Block_Maximum_Size`). ruzstd 0.8.3 did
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

/// The exact shape of RUSTSEC-2026-0344: one zstd block of 18 KB that makes 1 GiB. ruzstd 0.8.3
/// decoded all of it in one step, so the limit of the decoded size in `body::decode` came too
/// late. ruzstd 0.9.1 refuses the block after 128 KiB. The ingest answers at once, with bounded
/// memory.
#[laravel::test]
async fn a_zstd_block_that_makes_a_gigabyte_is_refused(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    let body = zstd_one_block_bomb(8000);
    assert!(body.len() < 20 * 1024, "the bomb is small: {}", body.len());

    // The decoder reads the frame header and refuses the block for the size of its output, so the
    // refusal is the fix of the advisory.
    let error = std::io::Read::read_to_end(
        &mut ruzstd::decoding::StreamingDecoder::new(body.as_slice()).unwrap(),
        &mut Vec::new(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("TooManyBytesGenerated"), "{error}");

    let started = Instant::now();
    let answer = app.send(encoded_post(Some(INGEST_KEY), "zstd", body)).await;
    let elapsed = started.elapsed();
    let decoded = app.state.metrics().decoded_bytes.total();
    assert!(
        [StatusCode::UNSUPPORTED_MEDIA_TYPE, StatusCode::PAYLOAD_TOO_LARGE].contains(&answer.status),
        "{} {}",
        answer.status,
        answer.text
    );
    assert!(decoded <= ZSTD_BLOCK as u64, "the ingest decoded {decoded} bytes");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert_eq!(app.state.spool().pending(), 0);
}

/// The decode runs on the blocking threads, so the health route answers while bombs with valid
/// keys and with no key decode or wait for the bombs.
#[laravel::test]
async fn healthz_answers_while_bombs_run(laravel: Application) {
    let app = Arc::new(TestApp::new(&laravel).await);
    let body = bomb(21);
    let mut bombs = Vec::new();
    for index in 0..16 {
        let app = Arc::clone(&app);
        let key = if index % 4 == 3 { None } else { Some(INGEST_KEY) };
        let request = encoded_post(key, "gzip", body.clone());
        bombs.push(tokio::spawn(async move { app.send(request).await.status }));
    }
    // Each check is a new task behind the bombs in the queue of the one thread.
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
                StatusCode::UNAUTHORIZED,
                StatusCode::TOO_MANY_REQUESTS
            ]
            .contains(&status),
            "{status}"
        );
    }
}

// ---- Finding 2: the default rate limit and the spool share ----

#[laravel::test]
async fn the_default_rate_limit_applies_when_no_limit_is_set(laravel: Application) {
    let app = TestApp::new(&laravel)
        .await
        .with_settings(|s| s.default_rate_limit = Some(3))
        .await;

    for _ in 0..3 {
        assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::ACCEPTED);
    }
    let answer = send_event(&app, &small_event()).await;
    assert_eq!(answer.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(answer.header("ratelimit-limit"), Some("3"));

    // A key with its own limit does not get the default. Project 2 has its own bucket.
    app.exec("UPDATE project_keys SET rate_limit_per_minute = 100 WHERE id = 4")
        .await;
    app.reload().await;
    for _ in 0..5 {
        let answer = app.send(batch_request(OTHER_PROJECT_KEY, &[small_event()])).await;
        assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.json);
    }
}

#[laravel::test]
async fn the_default_rate_limit_is_1000_events_each_minute(laravel: Application) {
    let app = TestApp::new(&laravel).await;
    assert_eq!(app.settings.default_rate_limit, Some(1000));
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
        if answer.status != StatusCode::ACCEPTED {
            break answer;
        }
        accepted += 1;
        assert!(accepted < 20, "project 1 filled the spool");
    };
    assert!(accepted > 0);
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS, "{}", limited.text);
    // The share check comes before the write, so one request can go a little over the share. The
    // spool is not full.
    assert!(app.state.spool().project_bytes(1) < 2500);
    assert!(!app.state.spool().is_full());

    // Project 2 still has its share.
    let answer = app.send(batch_request(OTHER_PROJECT_KEY, &[small_event()])).await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.json);

    // When the worker writes the events, project 1 can send again.
    app.process().await;
    assert_eq!(send_event(&app, &small_event()).await.status, StatusCode::ACCEPTED);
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
