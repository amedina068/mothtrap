//! The real webhook client against a local listener: the pin, no redirect, the status of an
//! error, and a big answer that the client does not read to the end.

use std::net::IpAddr;

use app::alerts::webhook_http::{HttpFailure, WebhookHttp, WebhookRequest, client, safe_cause};
use app::alerts::webhook_url::{CheckedUrl, Pin};
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

/// A listener that answers each request with `answer` and sends the request text to the test.
async fn listener(answer: Vec<u8>) -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, receiver) = mpsc::channel(16);

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let sender = sender.clone();
            let answer = answer.clone();

            tokio::spawn(async move {
                let mut buffer = vec![0; 16 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let _ = sender.send(String::from_utf8_lossy(&buffer[..read]).into_owned()).await;
                let _ = stream.write_all(&answer).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    (port, receiver)
}

fn pin(host: &str, port: u16) -> Pin {
    Pin {
        host: host.to_owned(),
        port,
        addresses: vec!["127.0.0.1".parse::<IpAddr>().unwrap()],
    }
}

fn request(url: &str, pin: Option<Pin>) -> WebhookRequest {
    WebhookRequest {
        url: url.parse().unwrap(),
        pin,
        headers: vec![("X-Mothtrap-Event".to_owned(), "test".to_owned())],
        body: "{\"type\":\"test\"}".to_owned(),
    }
}

#[laravel::test]
async fn the_pin_connects_to_the_checked_address_with_no_dns_lookup(_app: Application) {
    let (port, mut requests) = listener(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
    // The name does not resolve: only the pin can connect it.
    let url = format!("http://hooks.mothtrap.invalid:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert_eq!(result, Ok(()));
    let sent = requests.recv().await.unwrap();
    assert!(sent.starts_with("POST /hook HTTP/1.1"));
    assert!(
        sent.to_ascii_lowercase()
            .contains(&format!("host: hooks.mothtrap.invalid:{port}"))
    );
    assert!(sent.to_ascii_lowercase().contains("content-type: application/json"));
    assert!(sent.contains("x-mothtrap-event: test") || sent.contains("X-Mothtrap-Event: test"));
    assert!(sent.ends_with("{\"type\":\"test\"}"));
}

/// The framework turns on HTTP/2 for each client of the build. The webhook client keeps HTTP/1.1: its
/// TLS hello offers no other protocol.
#[laravel::test]
async fn the_tls_hello_offers_http_1_1_only(_app: Application) {
    let (port, mut requests) = listener(Vec::new()).await;
    let url = format!("https://hooks.mothtrap.invalid:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert!(result.is_err());
    let hello = requests.recv().await.unwrap();
    // The protocol list has one entry of 8 bytes: the length of the list, of the name, and the name.
    assert!(hello.contains("\0\u{9}\u{8}http/1.1"), "{hello:?}");
}

#[laravel::test]
async fn a_redirect_is_not_followed(_app: Application) {
    let (port, mut requests) = listener(
        b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data\r\nContent-Length: 0\r\n\r\n"
            .to_vec(),
    )
    .await;
    let url = format!("http://hooks.mothtrap.invalid:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert_eq!(result, Err(HttpFailure::Status(302)));
    assert!(requests.recv().await.is_some());
    assert!(requests.try_recv().is_err());
}

#[laravel::test]
async fn an_error_status_and_a_big_answer_give_only_the_status(_app: Application) {
    let mut answer = b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 2000000\r\n\r\n".to_vec();
    answer.extend(std::iter::repeat_n(b'x', 2_000_000));
    let (port, _) = listener(answer).await;
    let url = format!("http://hooks.mothtrap.invalid:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert_eq!(result, Err(HttpFailure::Status(500)));
}

#[laravel::test]
async fn a_closed_port_is_a_connection_failure(_app: Application) {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let url = format!("http://hooks.mothtrap.invalid:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert_eq!(result, Err(HttpFailure::Connection));
}

#[laravel::test]
fn the_client_builds_with_and_without_a_pin(_app: Application) {
    assert!(client(None).is_ok());
    assert!(client(Some(&pin("hooks.example.com", 443))).is_ok());
}

#[laravel::test]
async fn a_host_that_is_not_pinned_never_reaches_the_system_dns(_app: Application) {
    let (port, mut requests) = listener(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
    // "localhost" resolves on every machine, but the pin names another host.
    let url = format!("http://localhost:{port}/hook");

    let result = WebhookHttp::live()
        .post(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await;

    assert_eq!(result, Err(HttpFailure::Connection));
    assert!(requests.try_recv().is_err());

    let unpinned = WebhookHttp::live().post(request(&url, None)).await;
    assert_eq!(unpinned, Err(HttpFailure::Connection));
}

#[laravel::test]
fn the_debug_text_of_a_request_and_a_checked_url_hides_the_token(_app: Application) {
    let url = "https://hooks.slack.com/services/T000/B000/sEcReTtOkEn";
    let debug = format!("{:?}", request(url, None));

    assert!(!debug.contains("sEcReTtOkEn"), "{debug}");
    assert!(
        debug.contains("https://hooks.slack.com/services/T000/B000/…"),
        "{debug}"
    );

    let checked = CheckedUrl {
        url: url.parse().unwrap(),
        pin: Some(pin("hooks.slack.com", 443)),
    };
    let debug = format!("{checked:?}");

    assert!(!debug.contains("sEcReTtOkEn"), "{debug}");
    assert!(debug.contains("hooks.slack.com"), "{debug}");

    // The bot token of Telegram is the first path segment, not the last.
    let url = "https://api.telegram.org/bot123456789:sEcReTtOkEn-ABCDEFGHIJKLMNOPQRSTUVWXYZ/sendMessage";
    let debug = format!("{:?}", request(url, None));

    assert!(!debug.contains("sEcReTtOkEn"), "{debug}");
    assert!(!debug.contains("123456789"), "{debug}");
    assert!(debug.contains("https://api.telegram.org/bot…"), "{debug}");
}

#[laravel::test]
async fn a_failed_post_keeps_the_start_of_the_answer_for_the_sender(_app: Application) {
    let body = "{\"ok\":false,\"parameters\":{\"retry_after\":17}}";
    let mut answer = format!(
        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )
    .into_bytes();
    answer.extend_from_slice(body.as_bytes());
    let (port, _) = listener(answer).await;
    let url = format!("http://hooks.mothtrap.invalid:{port}/hook");

    let failed = WebhookHttp::live()
        .post_with_answer(request(&url, Some(pin("hooks.mothtrap.invalid", port))))
        .await
        .expect_err("the answer is 429");

    assert_eq!(failed.failure, HttpFailure::Status(429));
    assert_eq!(failed.answer, body);
    // The debug text never shows the answer.
    assert!(!format!("{failed:?}").contains("retry_after"), "{failed:?}");
}

#[laravel::test]
async fn the_logged_cause_of_a_failed_send_holds_no_url(_app: Application) {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let error = client(None)
        .unwrap()
        .post(format!("http://127.0.0.1:{port}/api/webhooks/1/sEcReTtOkEn"))
        .send()
        .await
        .expect_err("the port is closed");
    assert!(error.to_string().contains("sEcReTtOkEn"), "reqwest shows the URL");

    let cause = safe_cause(error);

    assert!(!cause.contains("sEcReTtOkEn"), "{cause}");
    assert_ne!(cause, "");
}
