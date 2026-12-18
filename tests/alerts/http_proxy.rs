//! A proxy from the environment would resolve the host again and skip the pin, so the webhook
//! client never uses one.
//!
//! The test needs the proxy variables in the process environment. Other tests of this binary run
//! on other threads, so the test does not change its own environment. It starts this test binary
//! again as a child process with the variables set, and the child runs only the ignored inner test.

use std::net::IpAddr;
use std::process::Command;

use app::alerts::webhook_http::{WebhookHttp, WebhookRequest};
use app::alerts::webhook_url::Pin;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// The full name of the inner test, for the `--exact` filter of the child process.
const INNER_TEST: &str = "http_proxy::the_client_ignores_the_proxy_variables_in_the_child";

/// The variable that tells the inner test that it runs in the child process.
const CHILD_MARKER: &str = "MOTHTRAP_PROXY_TEST_CHILD";

const PROXY_VARIABLES: [&str; 6] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
];

#[test]
fn the_client_ignores_the_proxy_variables() {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([INNER_TEST, "--exact", "--ignored", "--test-threads=1"])
        .env(CHILD_MARKER, "1");
    for name in PROXY_VARIABLES {
        child.env(name, "http://127.0.0.1:9");
    }

    let output = child.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(output.status.success(), "the child test failed:\n{stdout}\n{stderr}");
    // An `--exact` filter that matches no test also exits with success.
    assert!(
        stdout.contains("1 passed"),
        "the child ran no test:\n{stdout}\n{stderr}"
    );
}

#[laravel::test]
#[ignore = "the_client_ignores_the_proxy_variables runs it in a child process with the proxy variables set"]
async fn the_client_ignores_the_proxy_variables_in_the_child(_app: Application) {
    if std::env::var_os(CHILD_MARKER).is_none() {
        return;
    }
    for name in PROXY_VARIABLES {
        assert_eq!(
            std::env::var(name).as_deref(),
            Ok("http://127.0.0.1:9"),
            "the parent test must set {name}"
        );
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0; 4096];
        let _ = stream.read(&mut buffer).await;
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await;
    });

    let result = WebhookHttp::live()
        .post(WebhookRequest {
            url: format!("http://hooks.rustybar.invalid:{port}/hook").parse().unwrap(),
            pin: Some(Pin {
                host: "hooks.rustybar.invalid".to_owned(),
                port,
                addresses: vec!["127.0.0.1".parse::<IpAddr>().unwrap()],
            }),
            headers: Vec::new(),
            body: "{}".to_owned(),
        })
        .await;

    assert_eq!(result, Ok(()));
}
