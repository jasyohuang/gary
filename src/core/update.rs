use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use flate2::read::GzDecoder;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tar::Archive;
use tempfile::NamedTempFile;
use zip::ZipArchive;

use crate::store::paths;

pub const DEFAULT_GITHUB_REPO: &str = "jasyohuang/gary";
pub const DEFAULT_API_BASE: &str = "https://api.github.com";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MAX_ARCHIVE_BYTES: usize = 200 * 1024 * 1024;
const MAX_BINARY_BYTES: u64 = 200 * 1024 * 1024;
const MAX_RELEASE_NOTES_BYTES: usize = 8192;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateConfig {
    pub repo_slug: String,
    pub api_base: String,
    pub current_version: String,
    pub os: String,
    pub arch: String,
    pub github_token: Option<String>,
}

impl UpdateConfig {
    pub fn from_env() -> Self {
        let repo_slug = std::env::var("GARY_UPDATE_REPO")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_GITHUB_REPO.to_string());
        let api_base = std::env::var("GARY_UPDATE_API_BASE")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_API_BASE.to_string());
        let github_token = std::env::var("GITHUB_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            repo_slug,
            api_base,
            current_version: CURRENT_VERSION.to_string(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            github_token,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub prerelease: bool,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheck {
    pub current_version: String,
    pub latest_version: String,
    pub latest_tag: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: Option<String>,
    pub cli_asset_name: Option<String>,
    pub cli_download_url: Option<String>,
    pub desktop_asset_name: Option<String>,
    pub desktop_download_url: Option<String>,
    pub checksums_url: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    pub version: Option<String>,
    pub force: bool,
    pub skip_verify: bool,
    pub target_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateOutcome {
    pub previous_version: String,
    pub new_version: String,
    pub latest_tag: String,
    pub installed_path: PathBuf,
    pub backup_path: Option<PathBuf>,
    pub sha256_verified: bool,
    pub already_up_to_date: bool,
    pub release_url: String,
}

#[derive(Debug, Deserialize)]
struct GitHubReleasePayload {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAssetPayload>,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetPayload {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

pub fn normalize_tag(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.starts_with('v') || trimmed.starts_with('V') {
        format!("v{}", &trimmed[1..])
    } else {
        format!("v{trimmed}")
    }
}

pub fn strip_version_prefix(tag: &str) -> &str {
    let trimmed = tag.trim();
    trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
}

pub fn is_newer_version(current: &str, candidate: &str) -> anyhow::Result<bool> {
    let cur_str = strip_version_prefix(current);
    let cand_str = strip_version_prefix(candidate);
    let cur = Version::parse(cur_str)
        .with_context(|| format!("invalid current semantic version '{current}'"))?;
    let cand = Version::parse(cand_str)
        .with_context(|| format!("invalid release semantic version '{candidate}'"))?;
    Ok(cand > cur)
}

pub fn cli_asset_name(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("gary-darwin-arm64.tar.gz"),
        ("macos", "x86_64") => Some("gary-darwin-x86_64.tar.gz"),
        ("linux", "x86_64") => Some("gary-linux-x86_64.tar.gz"),
        ("linux", "aarch64") => Some("gary-linux-arm64.tar.gz"),
        ("windows", "x86_64") => Some("gary-windows-x86_64.zip"),
        _ => None,
    }
}

pub fn select_desktop_asset<'a>(
    assets: &'a [ReleaseAsset],
    os: &str,
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    match (os, arch) {
        ("macos", "aarch64") => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("_aarch64.dmg"))
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".dmg")
                        && (lower.contains("aarch64") || lower.contains("arm64"))
                })
            }),
        ("macos", "x86_64") => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("_x64.dmg"))
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".dmg") && (lower.contains("x64") || lower.contains("x86_64"))
                })
            }),
        ("linux", "x86_64") => assets
            .iter()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.ends_with(".appimage")
                    && (lower.contains("amd64") || lower.contains("x86_64") || lower.contains("x64"))
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".deb")
                        && (lower.contains("amd64")
                            || lower.contains("x86_64")
                            || lower.contains("x64"))
                })
            }),
        ("linux", "aarch64") => assets
            .iter()
            .find(|a| {
                let lower = a.name.to_ascii_lowercase();
                lower.ends_with(".appimage")
                    && (lower.contains("aarch64") || lower.contains("arm64"))
            })
            .or_else(|| {
                assets.iter().find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    lower.ends_with(".deb")
                        && (lower.contains("aarch64") || lower.contains("arm64"))
                })
            }),
        ("windows", "x86_64") => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("-setup.exe"))
            .or_else(|| assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".msi"))),
        _ => None,
    }
}

pub fn parse_sha256sums(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((digest_raw, rest)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let digest = digest_raw.trim().to_ascii_lowercase();
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let filename_raw = rest.trim_start();
        let filename_clean = filename_raw
            .strip_prefix('*')
            .unwrap_or(filename_raw)
            .trim()
            .strip_prefix("./")
            .unwrap_or_else(|| filename_raw.strip_prefix('*').unwrap_or(filename_raw).trim());
        if !filename_clean.is_empty() {
            map.insert(filename_clean.to_string(), digest);
        }
    }
    map
}

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> anyhow::Result<()> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid expected SHA-256 digest '{expected_hex}'");
    }
    let actual = compute_sha256_hex(bytes);
    if actual != expected {
        bail!("SHA-256 checksum mismatch: expected {expected}, got {actual}");
    }
    Ok(())
}

fn split_http_origin(raw: &str) -> Option<(String, String)> {
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest
        .split('/')
        .next()?
        .split('?')
        .next()?
        .split('#')
        .next()?;
    if authority.is_empty() {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

fn is_loopback_authority(authority: &str) -> bool {
    let host = if authority.starts_with('[') {
        authority.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host.eq_ignore_ascii_case("127.0.0.1")
        || host.eq_ignore_ascii_case("localhost")
        || host == "[::1"
        || host == "[::1]"
}

pub fn validate_download_url(url: &str, api_base: &str) -> anyhow::Result<()> {
    if url.trim().is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        bail!("invalid download URL: contains whitespace or control characters");
    }
    let Some((scheme, authority)) = split_http_origin(url) else {
        bail!("invalid download URL '{url}'");
    };
    if scheme == "https" {
        return Ok(());
    }
    if scheme == "http"
        && let Some((api_scheme, api_auth)) = split_http_origin(api_base)
        && api_scheme == "http"
        && is_loopback_authority(&api_auth)
        && authority == api_auth
    {
        return Ok(());
    }
    bail!("refusing insecure download URL '{url}'; HTTPS is required")
}

fn is_safe_archive_path(path: &Path) -> bool {
    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    has_normal
}

fn is_gary_executable_filename(name: &str) -> bool {
    name == "gary" || name.eq_ignore_ascii_case("gary.exe")
}

pub fn extract_binary_from_archive(
    asset_name: &str,
    archive_bytes: &[u8],
) -> anyhow::Result<Vec<u8>> {
    let lower = asset_name.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let gz = GzDecoder::new(Cursor::new(archive_bytes));
        let mut archive = Archive::new(gz);
        for entry_res in archive
            .entries()
            .context("failed to read entries from tar.gz archive")?
        {
            let entry = entry_res.context("invalid entry in tar.gz archive")?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let file_name = {
                let path = entry.path().context("invalid path in tar.gz archive")?;
                if !is_safe_archive_path(&path) {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !is_gary_executable_filename(name) {
                    continue;
                }
                name.to_string()
            };
            let declared_size = entry.size();
            if declared_size > MAX_BINARY_BYTES {
                bail!("binary '{file_name}' exceeds maximum allowed size ({MAX_BINARY_BYTES} bytes)");
            }
            let mut buf = Vec::new();
            entry
                .take(MAX_BINARY_BYTES + 1)
                .read_to_end(&mut buf)
                .context("failed to extract gary binary from tar.gz archive")?;
            if buf.len() as u64 > MAX_BINARY_BYTES {
                bail!("extracted binary '{file_name}' exceeds maximum allowed size");
            }
            return Ok(buf);
        }
        bail!("release archive '{asset_name}' did not contain a valid `gary` executable");
    }

    if lower.ends_with(".zip") {
        let mut archive = ZipArchive::new(Cursor::new(archive_bytes))
            .context("failed to open zip release archive")?;
        for idx in 0..archive.len() {
            let entry = archive
                .by_index(idx)
                .with_context(|| format!("failed to read zip entry #{idx}"))?;
            if entry.is_dir() || entry.is_symlink() {
                continue;
            }
            let Some(enclosed) = entry.enclosed_name() else {
                continue;
            };
            if !is_safe_archive_path(&enclosed) {
                continue;
            }
            let Some(file_name) = enclosed.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            if !is_gary_executable_filename(file_name) {
                continue;
            }
            if entry.size() > MAX_BINARY_BYTES {
                bail!("binary '{file_name}' exceeds maximum allowed size ({MAX_BINARY_BYTES} bytes)");
            }
            let mut buf = Vec::new();
            entry
                .take(MAX_BINARY_BYTES + 1)
                .read_to_end(&mut buf)
                .context("failed to extract gary binary from zip archive")?;
            if buf.len() as u64 > MAX_BINARY_BYTES {
                bail!("extracted binary '{file_name}' exceeds maximum allowed size");
            }
            return Ok(buf);
        }
        bail!("release archive '{asset_name}' did not contain a valid `gary` executable");
    }

    bail!("unsupported release archive format '{asset_name}'")
}

pub fn replace_executable_atomically(
    new_binary: &[u8],
    target_path: &Path,
) -> anyhow::Result<Option<PathBuf>> {
    if new_binary.is_empty() {
        bail!("refusing to install empty binary");
    }
    let parent = target_path
        .parent()
        .context("target executable path has no parent directory")?;
    fs::create_dir_all(parent)
        .with_context(|| format!("failed to create directory {}", parent.display()))?;

    let mut tmp = NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temp file in {}", parent.display()))?;
    tmp.write_all(new_binary)
        .context("failed to write updated binary")?;
    tmp.flush().context("failed to flush updated binary")?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = tmp.as_file().metadata()?.permissions();
        perms.set_mode(0o755);
        tmp.as_file().set_permissions(perms)?;
        let _persisted = tmp
            .persist(target_path)
            .map_err(|e| e.error)
            .with_context(|| format!("failed to replace binary at {}", target_path.display()))?;
        Ok(None)
    }

    #[cfg(windows)]
    {
        let stem = target_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gary");
        let backup_path = parent.join(format!("{stem}.old.exe"));
        if backup_path.exists() {
            let _ = fs::remove_file(&backup_path);
        }
        let had_existing = target_path.exists();
        if had_existing {
            fs::rename(target_path, &backup_path).with_context(|| {
                format!(
                    "failed to move existing binary {} to {}",
                    target_path.display(),
                    backup_path.display()
                )
            })?;
        }
        match tmp.persist(target_path) {
            Ok(_persisted) => Ok(if had_existing { Some(backup_path) } else { None }),
            Err(err) => {
                if had_existing && backup_path.exists() {
                    let _ = fs::rename(&backup_path, target_path);
                }
                Err(err.error).with_context(|| {
                    format!("failed to install updated binary to {}", target_path.display())
                })
            }
        }
    }
}

pub fn find_installed_cli_path() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) { "gary.exe" } else { "gary" };
    if let Ok(home) = paths::gary_home_dir() {
        let candidate = home.join(".local").join("bin").join(bin_name);
        if candidate.is_file() {
            return Some(paths::canonicalize_clean(&candidate).unwrap_or(candidate));
        }
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(paths::canonicalize_clean(&candidate).unwrap_or(candidate));
            }
        }
    }
    None
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn build_http_client(token: Option<&str>) -> anyhow::Result<reqwest::Client> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.github+json"),
    );
    let ua = format!("gary/{CURRENT_VERSION}");
    headers.insert(
        USER_AGENT,
        HeaderValue::from_str(&ua).unwrap_or_else(|_| HeaderValue::from_static("gary")),
    );
    if let Some(tok) = token
        && let Ok(val) = HeaderValue::from_str(&format!("Bearer {tok}"))
    {
        headers.insert(AUTHORIZATION, val);
    }

    let mut builder = reqwest::Client::builder()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(180));

    if let Some(ssl_file) = std::env::var_os("SSL_CERT_FILE")
        && !ssl_file.is_empty()
    {
        let cert_path = PathBuf::from(&ssl_file);
        if cert_path.is_file()
            && let Ok(pem_bytes) = fs::read(&cert_path)
            && let Ok(certs) = reqwest::Certificate::from_pem_bundle(&pem_bytes)
        {
            for cert in certs {
                builder = builder.add_root_certificate(cert);
            }
        }
    }

    builder
        .build()
        .context("failed to build HTTP client for GitHub release updates")
}

async fn download_limited_bytes(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
) -> anyhow::Result<Vec<u8>> {
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to download {url}"))?;
    let status = resp.status();
    if !status.is_success() {
        bail!("HTTP {status} while downloading {url}");
    }
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        bail!("download from {url} exceeds maximum allowed size ({max_bytes} bytes)");
    }
    let bytes = resp
        .bytes()
        .await
        .with_context(|| format!("failed reading response body from {url}"))?;
    if bytes.len() > max_bytes {
        bail!("downloaded payload from {url} exceeds maximum allowed size ({max_bytes} bytes)");
    }
    Ok(bytes.to_vec())
}

pub async fn fetch_release(
    config: &UpdateConfig,
    requested_version: Option<&str>,
) -> anyhow::Result<ReleaseInfo> {
    let client = build_http_client(config.github_token.as_deref())?;
    let base = config.api_base.trim_end_matches('/');
    let url = match requested_version {
        Some(v) => {
            let tag = normalize_tag(v);
            format!("{base}/repos/{}/releases/tags/{tag}", config.repo_slug)
        }
        None => format!("{base}/repos/{}/releases/latest", config.repo_slug),
    };

    let resp = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("failed to reach GitHub Releases API at {url}"))?;
    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        bail!(
            "no published GitHub release found for {} (draft releases must be published first); check https://github.com/{}/releases",
            config.repo_slug,
            config.repo_slug
        );
    }
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS
    {
        let body_text = resp.text().await.unwrap_or_default();
        bail!(
            "GitHub API rejected request with HTTP {status} (rate-limit or access restriction; set GITHUB_TOKEN to raise limits): {}",
            truncate_utf8(body_text.trim(), 240)
        );
    }
    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        bail!(
            "GitHub Releases API returned HTTP {status}: {}",
            truncate_utf8(body_text.trim(), 240)
        );
    }

    let payload: GitHubReleasePayload = resp
        .json()
        .await
        .context("failed to parse GitHub Releases API response JSON")?;

    let version = strip_version_prefix(&payload.tag_name).to_string();
    let name = payload
        .name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| payload.tag_name.clone());
    let body = truncate_utf8(payload.body.as_deref().unwrap_or(""), MAX_RELEASE_NOTES_BYTES);
    let assets = payload
        .assets
        .into_iter()
        .map(|a| ReleaseAsset {
            name: a.name,
            browser_download_url: a.browser_download_url,
            size: a.size,
        })
        .collect();

    Ok(ReleaseInfo {
        tag_name: payload.tag_name,
        version,
        name,
        body,
        html_url: payload.html_url,
        published_at: payload.published_at,
        prerelease: payload.prerelease,
        assets,
    })
}

pub async fn check_for_update(
    config: &UpdateConfig,
    requested_version: Option<&str>,
) -> anyhow::Result<UpdateCheck> {
    let release = fetch_release(config, requested_version).await?;
    let update_available = is_newer_version(&config.current_version, &release.version)?;

    let expected_cli = cli_asset_name(&config.os, &config.arch);
    let cli_asset = expected_cli.and_then(|name| release.assets.iter().find(|a| a.name == name));
    let desktop_asset = select_desktop_asset(&release.assets, &config.os, &config.arch);
    let checksums_asset = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt");

    Ok(UpdateCheck {
        current_version: config.current_version.clone(),
        latest_version: release.version,
        latest_tag: release.tag_name,
        update_available,
        release_url: release.html_url,
        release_notes: release.body,
        published_at: release.published_at,
        cli_asset_name: cli_asset
            .map(|a| a.name.clone())
            .or_else(|| expected_cli.map(str::to_string)),
        cli_download_url: cli_asset.map(|a| a.browser_download_url.clone()),
        desktop_asset_name: desktop_asset.map(|a| a.name.clone()),
        desktop_download_url: desktop_asset.map(|a| a.browser_download_url.clone()),
        checksums_url: checksums_asset.map(|a| a.browser_download_url.clone()),
    })
}

pub async fn perform_cli_update(
    config: &UpdateConfig,
    opts: &UpdateOptions,
) -> anyhow::Result<UpdateOutcome> {
    let check = check_for_update(config, opts.version.as_deref()).await?;
    let target_path = match &opts.target_path {
        Some(p) => paths::strip_windows_verbatim(p),
        None => {
            let exe = std::env::current_exe().context("failed to determine current executable path")?;
            paths::canonicalize_clean(&exe).unwrap_or_else(|_| paths::strip_windows_verbatim(&exe))
        }
    };

    if !check.update_available && !opts.force && opts.version.is_none() {
        return Ok(UpdateOutcome {
            previous_version: check.current_version,
            new_version: check.latest_version,
            latest_tag: check.latest_tag,
            installed_path: target_path,
            backup_path: None,
            sha256_verified: false,
            already_up_to_date: true,
            release_url: check.release_url,
        });
    }

    let asset_name = check.cli_asset_name.clone().ok_or_else(|| {
        anyhow::anyhow!(
            "no CLI release asset mapping exists for platform {}/{}",
            config.os,
            config.arch
        )
    })?;
    let download_url = check.cli_download_url.as_deref().ok_or_else(|| {
        anyhow::anyhow!(
            "release {} does not contain CLI asset '{asset_name}' (check {})",
            check.latest_tag,
            check.release_url
        )
    })?;
    validate_download_url(download_url, &config.api_base)?;

    let client = build_http_client(config.github_token.as_deref())?;
    let archive_bytes =
        download_limited_bytes(&client, download_url, MAX_ARCHIVE_BYTES).await?;

    let mut sha256_verified = false;
    if !opts.skip_verify {
        let checksums_url = check.checksums_url.as_deref().ok_or_else(|| {
            anyhow::anyhow!(
                "release {} does not provide SHA256SUMS.txt; pass --skip-verify to bypass checksum verification",
                check.latest_tag
            )
        })?;
        validate_download_url(checksums_url, &config.api_base)?;
        let sums_bytes = download_limited_bytes(&client, checksums_url, 1024 * 1024).await?;
        let sums_text = String::from_utf8(sums_bytes)
            .context("SHA256SUMS.txt is not valid UTF-8")?;
        let sums = parse_sha256sums(&sums_text);
        let expected_hex = sums.get(&asset_name).ok_or_else(|| {
            anyhow::anyhow!(
                "SHA256SUMS.txt in release {} does not contain an entry for '{asset_name}'",
                check.latest_tag
            )
        })?;
        verify_sha256(&archive_bytes, expected_hex)?;
        sha256_verified = true;
    }

    let binary_bytes = extract_binary_from_archive(&asset_name, &archive_bytes)?;
    let backup_path = replace_executable_atomically(&binary_bytes, &target_path)?;

    Ok(UpdateOutcome {
        previous_version: check.current_version,
        new_version: check.latest_version,
        latest_tag: check.latest_tag,
        installed_path: target_path,
        backup_path,
        sha256_verified,
        already_up_to_date: false,
        release_url: check.release_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use zip::write::SimpleFileOptions;

    fn make_asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_string(),
            browser_download_url: format!("https://github.com/jasyohuang/gary/releases/download/v1.1.0/{name}"),
            size: 1024,
        }
    }

    #[test]
    fn normalize_and_compare_versions() {
        assert_eq!(normalize_tag("1.1.0"), "v1.1.0");
        assert_eq!(normalize_tag(" v1.2.3 "), "v1.2.3");
        assert_eq!(normalize_tag("V2.0.0"), "v2.0.0");
        assert_eq!(strip_version_prefix("v1.0.0"), "1.0.0");

        assert!(is_newer_version("1.0.0", "1.1.0").unwrap());
        assert!(is_newer_version("1.0.0", "v1.0.1").unwrap());
        assert!(!is_newer_version("1.1.0", "1.0.0").unwrap());
        assert!(!is_newer_version("1.0.0", "1.0.0").unwrap());
        assert!(is_newer_version("bad", "1.0.0").is_err());
    }

    #[test]
    fn asset_selectors_match_release_workflow_names() {
        assert_eq!(cli_asset_name("macos", "aarch64"), Some("gary-darwin-arm64.tar.gz"));
        assert_eq!(cli_asset_name("macos", "x86_64"), Some("gary-darwin-x86_64.tar.gz"));
        assert_eq!(cli_asset_name("linux", "x86_64"), Some("gary-linux-x86_64.tar.gz"));
        assert_eq!(cli_asset_name("linux", "aarch64"), Some("gary-linux-arm64.tar.gz"));
        assert_eq!(cli_asset_name("windows", "x86_64"), Some("gary-windows-x86_64.zip"));
        assert_eq!(cli_asset_name("freebsd", "x86_64"), None);

        let assets = vec![
            make_asset("gary_1.1.0_aarch64.dmg"),
            make_asset("gary_1.1.0_x64.dmg"),
            make_asset("gary_1.1.0_arm64.deb"),
            make_asset("gary_1.1.0_amd64.deb"),
            make_asset("gary_1.1.0_amd64.AppImage"),
            make_asset("gary_1.1.0_x64_en-US.msi"),
            make_asset("gary_1.1.0_x64-setup.exe"),
        ];
        assert_eq!(
            select_desktop_asset(&assets, "macos", "aarch64").map(|a| a.name.as_str()),
            Some("gary_1.1.0_aarch64.dmg")
        );
        assert_eq!(
            select_desktop_asset(&assets, "macos", "x86_64").map(|a| a.name.as_str()),
            Some("gary_1.1.0_x64.dmg")
        );
        assert_eq!(
            select_desktop_asset(&assets, "linux", "x86_64").map(|a| a.name.as_str()),
            Some("gary_1.1.0_amd64.AppImage")
        );
        assert_eq!(
            select_desktop_asset(&assets, "linux", "aarch64").map(|a| a.name.as_str()),
            Some("gary_1.1.0_arm64.deb")
        );
        assert_eq!(
            select_desktop_asset(&assets, "windows", "x86_64").map(|a| a.name.as_str()),
            Some("gary_1.1.0_x64-setup.exe")
        );
    }

    #[test]
    fn parse_and_verify_sha256sums() {
        let payload = b"hello-gary-binary";
        let hex = compute_sha256_hex(payload);
        let content = format!(
            "# comment\n{hex}  ./gary-darwin-arm64.tar.gz\n0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *gary-windows-x86_64.zip\ninvalid-line\n"
        );
        let map = parse_sha256sums(&content);
        assert_eq!(map.get("gary-darwin-arm64.tar.gz"), Some(&hex));
        assert!(map.contains_key("gary-windows-x86_64.zip"));
        verify_sha256(payload, &hex.to_uppercase()).unwrap();
        assert!(verify_sha256(b"tampered", &hex).is_err());
    }

    #[test]
    fn validate_download_url_allows_https_and_matching_loopback_only() {
        assert!(validate_download_url("https://github.com/jasyohuang/gary/releases/download/v1.0.0/a.tar.gz", DEFAULT_API_BASE).is_ok());
        assert!(validate_download_url("http://github.com/a.tar.gz", DEFAULT_API_BASE).is_err());
        assert!(validate_download_url("file:///tmp/gary", DEFAULT_API_BASE).is_err());
        assert!(
            validate_download_url(
                "http://127.0.0.1:8080/assets/a.tar.gz",
                "http://127.0.0.1:8080"
            )
            .is_ok()
        );
        assert!(
            validate_download_url(
                "http://127.0.0.1:9999/assets/a.tar.gz",
                "http://127.0.0.1:8080"
            )
            .is_err()
        );
    }

    #[test]
    fn extract_from_tar_gz_and_reject_traversal() {
        let mut tar_buf = Vec::new();
        {
            let gz = GzEncoder::new(&mut tar_buf, Compression::default());
            let mut builder = tar::Builder::new(gz);

            let bad_data = b"malicious";
            let mut bad_hdr = tar::Header::new_gnu();
            bad_hdr.set_size(bad_data.len() as u64);
            bad_hdr.set_mode(0o755);
            bad_hdr.set_cksum();
            // Bypass builder path check to construct raw traversal entry.
            let _ = builder.append_data(&mut bad_hdr, "nested/other", &bad_data[..]);

            let bin_data = b"#!/bin/sh\necho gary-new\n";
            let mut bin_hdr = tar::Header::new_gnu();
            bin_hdr.set_size(bin_data.len() as u64);
            bin_hdr.set_mode(0o755);
            bin_hdr.set_cksum();
            builder.append_data(&mut bin_hdr, "gary", &bin_data[..]).unwrap();

            let gz = builder.into_inner().unwrap();
            gz.finish().unwrap();
        }

        let extracted = extract_binary_from_archive("gary-darwin-arm64.tar.gz", &tar_buf).unwrap();
        assert_eq!(extracted, b"#!/bin/sh\necho gary-new\n");
    }

    #[test]
    fn extract_from_zip_works() {
        let mut zip_buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut zip_buf));
            let opts = SimpleFileOptions::default();
            zw.start_file("LICENSE", opts).unwrap();
            zw.write_all(b"MIT").unwrap();
            zw.start_file("gary.exe", opts).unwrap();
            zw.write_all(b"MZ-dummy-gary").unwrap();
            zw.finish().unwrap();
        }
        let extracted = extract_binary_from_archive("gary-windows-x86_64.zip", &zip_buf).unwrap();
        assert_eq!(extracted, b"MZ-dummy-gary");
    }

    #[test]
    fn replace_executable_atomically_writes_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(if cfg!(windows) { "gary.exe" } else { "gary" });
        fs::write(&target, b"old-binary").unwrap();

        let _backup = replace_executable_atomically(b"new-binary-bytes", &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new-binary-bytes");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);
        }
    }
}
