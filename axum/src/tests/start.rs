//! `start` and `RunningServer::shutdown` over real HTTP, on a port the
//! system gives and a SQLite file of the test's own, its paths set as a
//! program that runs the server sets them.

use std::fs;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::settings::Settings;
use crate::{ServerConfig, start};

#[tokio::test]
async fn start_serves_until_shutdown_frees_the_port() {
    let directory = std::env::temp_dir().join(format!("app_web_start_{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(directory.join("dist")).expect("a temp dir");
    let database_url = format!("sqlite:{}", directory.join("app.db").display());
    let dist = directory.join("dist").display().to_string();
    let mut settings = Settings::from_values(&[("PORT", "0"), ("SERVER_NAME", "start-test")], &[]);
    for (name, value) in [
        ("DATABASE_URL", database_url.as_str()),
        ("SVELTE_DIST", dist.as_str()),
        ("SVELTE_OPS_DIST", dist.as_str()),
    ] {
        settings.set(name, value).expect("a setting");
    }
    let config = ServerConfig::from_settings(&settings).expect("a config");
    let server = start(config).await.expect("started");
    let address = server.address();
    assert_ne!(address.port(), 0);

    let mut stream = TcpStream::connect(address).await.expect("connected");
    stream
        .write_all(
            b"GET /api/servers/current HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("sent");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("answered");
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("start-test"), "{response}");

    server.shutdown(Duration::from_secs(3)).await;
    TcpListener::bind(address).await.expect("the port is free");
    assert!(TcpStream::connect(address).await.is_err());
    let _ = fs::remove_dir_all(&directory);
}
