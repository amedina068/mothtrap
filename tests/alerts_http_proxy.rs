//! A proxy from the environment would resolve the host again and skip the pin, so the webhook
//! client never uses one. This file holds one test, because it sets process environment
//! variables.

use std::net::IpAddr;

use app::alerts::webhook_http::{WebhookHttp, WebhookRequest};
use app::alerts::webhook_url::Pin;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[laravel::test]
async fn the_client_ignores_the_proxy_variables(_app: Application) {
    // SAFETY: this test binary runs this one test, so no other thread reads the environment.
    unsafe {
        for name in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            std::env::set_var(name, "http://127.0.0.1:9");
        }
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
