use std::collections::HashMap;
use std::io::{Cursor, ErrorKind, Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use flate2::Compression;
use flate2::write::GzEncoder;
use gary::core::update::{
    UpdateConfig, UpdateOptions, cli_asset_name, compute_sha256_hex, perform_cli_update,
};
use zip::write::SimpleFileOptions;

struct MockRoute {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

struct MockReleaseServer {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockReleaseServer {
    fn start(routes: HashMap<String, MockRoute>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        listener.set_nonblocking(true).expect("set nonblocking");
        let port = listener.local_addr().expect("local addr").port();
        let base_url = format!("http://127.0.0.1:{port}");

        let routes = Arc::new(routes);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));

        let req_log = Arc::clone(&requests);
        let stop_flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let req_text = String::from_utf8_lossy(&buf[..n]);
                        let path = req_text
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or("/")
                            .to_string();
                        req_log.lock().unwrap().push(path.clone());

                        let (status, ct, body) = match routes.get(&path) {
                            Some(r) => (r.status, r.content_type, r.body.as_slice()),
                            None => (404, "application/json", b"{\"message\":\"Not Found\"}".as_slice()),
                        };
                        let reason = match status {
                            200 => "OK",
                            404 => "Not Found",
                            _ => "Error",
                        };
                        let header = format!(
                            "HTTP/1.1 {status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(body);
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url,
            requests,
            stop,
            handle: Some(handle),
        }
    }

    fn requested_paths(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl Drop for MockReleaseServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn build_cli_archive_bytes(asset_name: &str, payload: &[u8]) -> Vec<u8> {
    if asset_name.ends_with(".zip") {
        let mut zip_buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            zw.start_file("gary.exe", opts).unwrap();
            zw.write_all(payload).unwrap();
            zw.finish().unwrap();
        }
        return zip_buf;
    }

    let mut tar_buf = Vec::new();
    {
        let gz = GzEncoder::new(&mut tar_buf, Compression::default());
        let mut builder = tar::Builder::new(gz);
        let mut hdr = tar::Header::new_gnu();
        hdr.set_size(payload.len() as u64);
        hdr.set_mode(0o755);
        hdr.set_cksum();
        builder.append_data(&mut hdr, "gary", payload).unwrap();
        let gz = builder.into_inner().unwrap();
        gz.finish().unwrap();
    }
    tar_buf
}

fn make_release_json(base_url: &str, tag_name: &str, asset_names: &[&str]) -> Vec<u8> {
    let assets: Vec<serde_json::Value> = asset_names
        .iter()
        .map(|name| {
            serde_json::json!({
                "name": name,
                "browser_download_url": format!("{base_url}/download/{name}"),
                "size": 128
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "tag_name": tag_name,
        "name": format!("G.A.R.Y. {tag_name}"),
        "body": "Release notes for automated update test.",
        "html_url": format!("https://github.com/jasyohuang/gary/releases/tag/{tag_name}"),
        "published_at": "2026-12-17T00:00:00Z",
        "prerelease": false,
        "assets": assets
    }))
    .unwrap()
}

fn test_update_config(api_base: &str) -> UpdateConfig {
    UpdateConfig {
        repo_slug: "jasyohuang/gary".to_string(),
        api_base: api_base.to_string(),
        current_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        github_token: None,
    }
}

#[test]
fn update_check_detects_newer_release_via_cli_json() {
    let asset_name = cli_asset_name(std::env::consts::OS, std::env::consts::ARCH)
        .expect("supported CI/dev test platform");
    let archive = build_cli_archive_bytes(asset_name, b"new-gary");
    let sha = compute_sha256_hex(&archive);
    let sums = format!("{sha}  {asset_name}\n").into_bytes();

    let server = start_server_with_builder(|base| {
        let mut map = HashMap::new();
        map.insert(
            "/repos/jasyohuang/gary/releases/latest".to_string(),
            MockRoute {
                status: 200,
                content_type: "application/json",
                body: make_release_json(base, "v9.9.9", &[asset_name, "SHA256SUMS.txt"]),
            },
        );
        map.insert(
            format!("/download/{asset_name}"),
            MockRoute {
                status: 200,
                content_type: "application/octet-stream",
                body: archive.clone(),
            },
        );
        map.insert(
            "/download/SHA256SUMS.txt".to_string(),
            MockRoute {
                status: 200,
                content_type: "text/plain",
                body: sums.clone(),
            },
        );
        map
    });

    let gary_bin = env!("CARGO_BIN_EXE_gary");
    let out = Command::new(gary_bin)
        .env("GARY_UPDATE_API_BASE", &server.base_url)
        .args(["update", "--check", "--json"])
        .output()
        .expect("run gary update --check --json");

    assert!(
        out.status.success(),
        "gary update --check --json failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&out.stdout).expect("valid JSON output");
    assert_eq!(parsed["update_available"], serde_json::json!(true));
    assert_eq!(parsed["latest_version"], serde_json::json!("9.9.9"));
    assert_eq!(parsed["latest_tag"], serde_json::json!("v9.9.9"));
    assert_eq!(parsed["cli_asset_name"], serde_json::json!(asset_name));
}

fn start_server_with_builder<F>(build_routes: F) -> MockReleaseServer
where
    F: FnOnce(&str) -> HashMap<String, MockRoute>,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let port = listener.local_addr().unwrap().port();
    let base_url = format!("http://127.0.0.1:{port}");
    let routes = Arc::new(build_routes(&base_url));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));

    let req_log = Arc::clone(&requests);
    let stop_flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let path = String::from_utf8_lossy(&buf[..n])
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    req_log.lock().unwrap().push(path.clone());
                    let (status, ct, body) = match routes.get(&path) {
                        Some(r) => (r.status, r.content_type, r.body.as_slice()),
                        None => (404, "application/json", b"{\"message\":\"Not Found\"}".as_slice()),
                    };
                    let reason = if status == 200 { "OK" } else { "Not Found" };
                    let header = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    MockReleaseServer {
        base_url,
        requests,
        stop,
        handle: Some(handle),
    }
}

#[test]
fn perform_cli_update_verifies_sha256_extracts_and_replaces_atomically() {
    let asset_name = cli_asset_name(std::env::consts::OS, std::env::consts::ARCH).unwrap();
    let new_binary = b"gary-updated-v9.9.9-payload";
    let archive = build_cli_archive_bytes(asset_name, new_binary);
    let sha = compute_sha256_hex(&archive);
    let sums = format!("{sha}  {asset_name}\n").into_bytes();

    let server = start_server_with_builder(|base| {
        let mut map = HashMap::new();
        map.insert(
            "/repos/jasyohuang/gary/releases/latest".to_string(),
            MockRoute {
                status: 200,
                content_type: "application/json",
                body: make_release_json(base, "v9.9.9", &[asset_name, "SHA256SUMS.txt"]),
            },
        );
        map.insert(
            format!("/download/{asset_name}"),
            MockRoute {
                status: 200,
                content_type: "application/octet-stream",
                body: archive.clone(),
            },
        );
        map.insert(
            "/download/SHA256SUMS.txt".to_string(),
            MockRoute {
                status: 200,
                content_type: "text/plain",
                body: sums.clone(),
            },
        );
        map
    });

    let dir = tempfile::tempdir().unwrap();
    let target = dir
        .path()
        .join(if cfg!(windows) { "gary.exe" } else { "gary" });
    std::fs::write(&target, b"old-binary").unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cfg = test_update_config(&server.base_url);
    let opts = UpdateOptions {
        version: None,
        force: false,
        skip_verify: false,
        target_path: Some(target.clone()),
    };

    let outcome = rt.block_on(perform_cli_update(&cfg, &opts)).unwrap();
    assert!(outcome.sha256_verified);
    assert!(!outcome.already_up_to_date);
    assert_eq!(outcome.new_version, "9.9.9");
    assert_eq!(std::fs::read(&target).unwrap(), new_binary);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }
}

#[test]
fn perform_cli_update_rejects_bad_sha256_and_preserves_existing_binary() {
    let asset_name = cli_asset_name(std::env::consts::OS, std::env::consts::ARCH).unwrap();
    let archive = build_cli_archive_bytes(asset_name, b"tampered-binary");
    let bad_sums = format!(
        "0000000000000000000000000000000000000000000000000000000000000000  {asset_name}\n"
    )
    .into_bytes();

    let server = start_server_with_builder(|base| {
        let mut map = HashMap::new();
        map.insert(
            "/repos/jasyohuang/gary/releases/latest".to_string(),
            MockRoute {
                status: 200,
                content_type: "application/json",
                body: make_release_json(base, "v9.9.9", &[asset_name, "SHA256SUMS.txt"]),
            },
        );
        map.insert(
            format!("/download/{asset_name}"),
            MockRoute {
                status: 200,
                content_type: "application/octet-stream",
                body: archive.clone(),
            },
        );
        map.insert(
            "/download/SHA256SUMS.txt".to_string(),
            MockRoute {
                status: 200,
                content_type: "text/plain",
                body: bad_sums.clone(),
            },
        );
        map
    });

    let dir = tempfile::tempdir().unwrap();
    let target = dir
        .path()
        .join(if cfg!(windows) { "gary.exe" } else { "gary" });
    std::fs::write(&target, b"original-safe-binary").unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cfg = test_update_config(&server.base_url);
    let opts = UpdateOptions {
        version: None,
        force: false,
        skip_verify: false,
        target_path: Some(target.clone()),
    };

    let err = rt.block_on(perform_cli_update(&cfg, &opts)).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("checksum mismatch"),
        "expected checksum mismatch error, got: {msg}"
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"original-safe-binary");
}

#[test]
fn perform_cli_update_handles_up_to_date_and_404_cleanly() {
    let asset_name = cli_asset_name(std::env::consts::OS, std::env::consts::ARCH).unwrap();

    // 1. Up-to-date release (v0.1.0 < current 1.0.0) should not download archive.
    let srv_old = start_server_with_builder(|base| {
        let mut map = HashMap::new();
        map.insert(
            "/repos/jasyohuang/gary/releases/latest".to_string(),
            MockRoute {
                status: 200,
                content_type: "application/json",
                body: make_release_json(base, "v0.1.0", &[asset_name, "SHA256SUMS.txt"]),
            },
        );
        map
    });

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("gary");
    std::fs::write(&target, b"keep").unwrap();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cfg = test_update_config(&srv_old.base_url);
    let opts = UpdateOptions {
        version: None,
        force: false,
        skip_verify: false,
        target_path: Some(target.clone()),
    };

    let outcome = rt.block_on(perform_cli_update(&cfg, &opts)).unwrap();
    assert!(outcome.already_up_to_date);
    assert_eq!(
        srv_old.requested_paths(),
        vec!["/repos/jasyohuang/gary/releases/latest".to_string()]
    );

    // 2. Empty server (HTTP 404) should give friendly unpublished-release message.
    let srv_404 = MockReleaseServer::start(HashMap::new());
    let cfg_404 = test_update_config(&srv_404.base_url);
    let err = rt.block_on(perform_cli_update(&cfg_404, &opts)).unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("no published GitHub release found")
            && msg.contains("https://github.com/jasyohuang/gary/releases"),
        "expected friendly 404 error, got: {msg}"
    );
}
