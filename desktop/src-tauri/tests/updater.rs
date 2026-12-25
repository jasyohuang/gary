//! Drives the self-updater against a local release server, up to the point
//! where the package would be installed.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use serde_json::{Value, json};
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Signed as version 9.9.9 with a throwaway key whose private half was discarded.
const PACKAGE: &[u8] = b"pretend this is gary.app.tar.gz v9.9.9\n";
const SIGNATURE: &str = include_str!("fixtures/updater/package.bin.sig");
const TEST_PUBKEY: &str = include_str!("fixtures/updater/test.pubkey");

fn shipped_updater_config() -> Value {
    let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    conf["plugins"]["updater"].clone()
}

/// An app at version 1.4.0, set up with the updater the way `run()` does it.
fn app(updater_config: Value) -> tauri::App<MockRuntime> {
    let mut context = mock_context(noop_assets());
    context.config_mut().version = Some("1.4.0".to_string());
    context.package_info_mut().version = "1.4.0".parse().unwrap();
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".to_string(), updater_config);
    mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("app starts with this updater config")
}

/// Serves `/latest.json` and `/package` until the test process exits.
fn serve_release(version: &str, platform: &str, package: &[u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut platforms = serde_json::Map::new();
    platforms.insert(
        platform.to_string(),
        json!({ "signature": SIGNATURE.trim(), "url": format!("{base}/package") }),
    );
    let manifest = json!({
        "version": version,
        "notes": "notes",
        "pub_date": "2026-12-22T00:00:00Z",
        "platforms": platforms,
    })
    .to_string()
    .into_bytes();
    let package = package.to_vec();

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
            let body = if request.starts_with("GET /latest.json ") {
                &manifest
            } else {
                &package
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        }
    });
    base
}

fn this_platform() -> String {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        std::env::consts::OS
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

fn check(base: &str, pubkey: &str) -> Result<Option<Update>, tauri_plugin_updater::Error> {
    let app = app(shipped_updater_config());
    let updater = app
        .updater_builder()
        .endpoints(vec![format!("{base}/latest.json").parse().unwrap()])
        .unwrap()
        .pubkey(pubkey)
        .no_proxy()
        .build()
        .unwrap();
    tauri::async_runtime::block_on(updater.check())
}

fn download(update: &Update) -> Result<Vec<u8>, tauri_plugin_updater::Error> {
    tauri::async_runtime::block_on(update.download(|_, _| {}, || {}))
}

fn shipped_pubkey() -> String {
    shipped_updater_config()["pubkey"].as_str().unwrap().to_string()
}

#[test]
fn shipped_updater_config_is_accepted() {
    let app = app(shipped_updater_config());
    app.updater().expect("updater builds from tauri.conf.json");
}

#[test]
fn newer_signed_release_is_found_and_downloaded() {
    let base = serve_release("9.9.9", &this_platform(), PACKAGE);
    let update = check(&base, TEST_PUBKEY).unwrap().expect("update offered");
    assert_eq!(update.version, "9.9.9");
    assert_eq!(update.current_version, "1.4.0");
    assert_eq!(download(&update).unwrap(), PACKAGE);
}

#[test]
fn same_or_older_release_is_not_offered() {
    for version in ["1.4.0", "1.3.0"] {
        let base = serve_release(version, &this_platform(), PACKAGE);
        assert!(check(&base, TEST_PUBKEY).unwrap().is_none(), "{version}");
    }
}

#[test]
fn release_without_this_platform_is_an_error_not_an_update() {
    let base = serve_release("9.9.9", "plan9-mips", PACKAGE);
    assert!(check(&base, TEST_PUBKEY).is_err());
}

#[test]
fn altered_package_is_rejected() {
    let mut altered = PACKAGE.to_vec();
    altered[0] ^= 1;
    let base = serve_release("9.9.9", &this_platform(), &altered);
    let update = check(&base, TEST_PUBKEY).unwrap().unwrap();
    assert!(download(&update).is_err());
}

#[test]
fn package_signed_with_another_key_is_rejected_by_the_shipped_key() {
    let base = serve_release("9.9.9", &this_platform(), PACKAGE);
    let update = check(&base, &shipped_pubkey()).unwrap().unwrap();
    assert!(download(&update).is_err());
}
