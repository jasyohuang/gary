//! Other scanners that know more than Gary, used only if the person installed them.
//!
//! Both work offline here. The one download, the list of known flaws in packages, happens only
//! when a person asks for it, and asks for whole lists, so no package names leave the computer.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::rules::{self, Severity};
use super::{BETTERLEAKS, Finding, OSV, finding_id};
use crate::store::paths::{gary_data_dir, gary_home_dir};

const SCAN_LIMIT: Duration = Duration::from_secs(180);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(1200);

/// What happened with the other scanners in the last check. `None`: not installed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ToolRuns {
    pub osv: Option<ToolRun>,
    pub betterleaks: Option<ToolRun>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ToolRun {
    /// Why it gave no result.
    pub error: Option<String>,
}

/// The path of an installed program. Apps started from a desktop often get a short PATH, so
/// the usual folders are searched too.
fn installed(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Ok(home) = gary_home_dir() {
        folders.extend(["go/bin", ".local/bin"].map(|f| home.join(f)));
    }
    // A relative folder would depend on the project being checked.
    folders.into_iter().filter(|f| f.is_absolute()).map(|f| f.join(&file)).find(|f| f.is_file())
}

pub fn has_osv() -> bool {
    installed(OSV).is_some()
}

struct Output {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

fn run(cmd: &mut Command, limit: Duration) -> anyhow::Result<Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("it could not be started")?;
    let (mut out, mut err) = (child.stdout.take().context("no output")?, child.stderr.take().context("no output")?);
    let out = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let err = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = err.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            bail!("it took longer than {} minutes", limit.as_secs() / 60);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok(Output {
        code: status.code(),
        stdout: out.join().unwrap_or_default(),
        stderr: String::from_utf8_lossy(&err.join().unwrap_or_default()).trim().to_string(),
    })
}

fn last_line(text: &str) -> String {
    let line = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no reason given");
    super::scan::shown(line)
}

/// Run every installed scanner over the project.
pub fn run_all(root: &Path) -> (Vec<Finding>, ToolRuns) {
    let mut findings = Vec::new();
    let mut take = |result: anyhow::Result<Vec<Finding>>| match result {
        Ok(found) => {
            findings.extend(found);
            ToolRun::default()
        }
        Err(e) => ToolRun { error: Some(format!("{e:#}")) },
    };
    let runs = ToolRuns {
        osv: installed(OSV).map(|bin| take(run_osv(&bin, root, false))),
        betterleaks: installed(BETTERLEAKS).map(|bin| take(run_betterleaks(&bin, root))),
    };
    (findings, runs)
}

// Known flaws in packages --------------------------------------------------------------------

fn osv_folder() -> anyhow::Result<PathBuf> {
    Ok(gary_data_dir()?.join("osv"))
}

/// When the oldest part of the downloaded list was saved, in milliseconds.
pub fn list_saved_at() -> Option<i64> {
    let folder = osv_folder().ok()?.join("osv-scalibr");
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| std::fs::metadata(e.path().join("all.zip")).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .min()
}

/// Download the list of known flaws for the kinds of packages this project uses.
/// Only when a person asks for it.
pub fn update_list(root: &Path) -> anyhow::Result<()> {
    let Some(bin) = installed(OSV) else {
        bail!("OSV-Scanner is not installed. Get it from https://google.github.io/osv-scanner/installation/");
    };
    run_osv(&bin, root, true).context("the list of known flaws could not be updated")?;
    Ok(())
}

fn run_osv(bin: &Path, root: &Path, download: bool) -> anyhow::Result<Vec<Finding>> {
    let folder = osv_folder()?;
    if !download && list_saved_at().is_none() {
        bail!("the list of known flaws was not downloaded yet");
    }
    std::fs::create_dir_all(&folder)?;
    let mut cmd = Command::new(bin);
    cmd.args(["scan", "source", "--no-resolve", "--format", "json", "--offline-vulnerabilities"]);
    if download {
        cmd.arg("--download-offline-databases");
    } else {
        cmd.arg("--offline");
    }
    cmd.arg("-r").arg(root).env("OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY", &folder);
    let out = run(&mut cmd, if download { DOWNLOAD_LIMIT } else { SCAN_LIMIT })?;
    match out.code {
        // 1: flaws were found. 128: the project uses no packages.
        Some(0 | 1) => parse_osv(&out.stdout, root),
        Some(128) => Ok(Vec::new()),
        _ => bail!("{}", last_line(&out.stderr)),
    }
}

fn parse_osv(json: &[u8], root: &Path) -> anyhow::Result<Vec<Finding>> {
    let report: Value = serde_json::from_slice(json).context("its answer could not be read")?;
    let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut findings = Vec::new();
    for result in list(&report, "results") {
        let path = relative(&text(&result["source"]["path"]), root);
        if path.split('/').any(|p| matches!(p, ".gary" | "node_modules")) {
            continue;
        }
        for package in list(&result, "packages") {
            let (name, version) = (text(&package["package"]["name"]), text(&package["package"]["version"]));
            let flaws = list(&package, "vulnerabilities");
            let groups = list(&package, "groups");
            if flaws.is_empty() {
                continue;
            }
            let count = groups.len().max(1);
            let score = groups
                .iter()
                .filter_map(|g| g["max_severity"].as_str()?.parse::<f64>().ok())
                .fold(0.0, f64::max);
            let mut why: Vec<String> = Vec::new();
            for group in &groups {
                let ids: Vec<String> = list(group, "ids").iter().map(&text).collect();
                let summary = flaws.iter().find(|f| ids.contains(&text(&f["id"]))).map(|f| text(&f["summary"]));
                why.push(match summary.filter(|s| !s.is_empty()) {
                    Some(s) => format!("{s} ({})", ids.first().cloned().unwrap_or_default()),
                    None => ids.first().cloned().unwrap_or_default(),
                });
            }
            let more = why.len().saturating_sub(3);
            why.truncate(3);
            let mut why = why.join("; ");
            if more > 0 {
                why.push_str(&format!("; and {more} more"));
            }
            if score > 0.0 {
                why.push_str(&format!(". Highest score: {score:.1} of 10"));
            }
            let fixed: Option<Vec<String>> = flaws.iter().map(|f| fixed_in(f, &name, &version)).collect();
            let fix = match fixed.and_then(|v| v.into_iter().max_by(|a, b| numbers(a).cmp(&numbers(b)))) {
                Some(v) => format!("Update {name} to {v} or later."),
                None => format!("Look for a version of {name} without the flaw, or for another package."),
            };
            findings.push(Finding {
                finding_id: finding_id(&[OSV, &path, &name, &version]),
                rule_id: "known-flaw".to_string(),
                source: OSV.to_string(),
                severity: Severity::ShouldFix,
                title: if count == 1 {
                    format!("{name} {version} has a known flaw")
                } else {
                    format!("{name} {version} has {count} known flaws")
                },
                why,
                fix,
                owasp: "A03".to_string(),
                file_path: path.clone(),
                line: None,
                snippet: String::new(),
                task_id: None,
                from_before: false,
                ignored_reason: None,
                first_seen: 0,
            });
        }
    }
    Ok(findings)
}

/// The first version after `version` in which `flaw` is fixed.
fn fixed_in(flaw: &Value, name: &str, version: &str) -> Option<String> {
    flaw["affected"]
        .as_array()?
        .iter()
        .filter(|a| a["package"]["name"].as_str().is_none_or(|n| n == name))
        .flat_map(|a| a["ranges"].as_array().cloned().unwrap_or_default())
        .filter(|r| r["type"] != "GIT")
        .flat_map(|r| r["events"].as_array().cloned().unwrap_or_default())
        .filter_map(|e| e["fixed"].as_str().map(String::from))
        .filter(|fixed| numbers(fixed) > numbers(version))
        .min_by_key(|fixed| numbers(fixed))
}

fn numbers(version: &str) -> Vec<u64> {
    let core = version.trim_start_matches('v').split(['-', '+']).next().unwrap_or("");
    core.split('.').map(|n| n.parse().unwrap_or(0)).collect()
}

fn relative(path: &str, root: &Path) -> String {
    let full = Path::new(path);
    let real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    full.strip_prefix(root)
        .or_else(|_| full.strip_prefix(&real))
        .unwrap_or(full)
        .to_string_lossy()
        .replace('\\', "/")
}

// More kinds of keys -------------------------------------------------------------------------

/// Leaves out folders that hold other people's code or Gary's own copies.
const BETTERLEAKS_CONFIG: &str = r#"[extend]
useDefault = true

[[allowlists]]
description = "Folders that are not part of the project"
paths = ['''(^|/)(\.git|\.gary|node_modules|target|dist|build|vendor|\.venv|venv|\.next)/''']
"#;

fn run_betterleaks(bin: &Path, root: &Path) -> anyhow::Result<Vec<Finding>> {
    let folder = gary_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    let config = folder.join("betterleaks.toml");
    std::fs::write(&config, BETTERLEAKS_CONFIG)?;
    // Never with --validation, which would send the keys to the services they belong to.
    let mut cmd = Command::new(bin);
    cmd.current_dir(root)
        .args(["dir", ".", "--no-banner", "--no-color", "--redact=100", "--exit-code", "0", "--max-target-megabytes", "1"])
        .args(["--report-format", "json", "--report-path", "-", "--config"])
        .arg(&config);
    let out = run(&mut cmd, SCAN_LIMIT)?;
    if out.code != Some(0) {
        bail!("{}", last_line(&out.stderr));
    }
    parse_betterleaks(&out.stdout)
}

fn parse_betterleaks(json: &[u8]) -> anyhow::Result<Vec<Finding>> {
    if json.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    let report: Value = serde_json::from_slice(json).context("its answer could not be read")?;
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut findings: Vec<Finding> = Vec::new();
    for leak in report.as_array().into_iter().flatten() {
        let path = text(&leak["File"]).replace('\\', "/").trim_start_matches("./").to_string();
        let (rule, line) = (text(&leak["RuleID"]), leak["StartLine"].as_i64());
        // The key itself is hidden, so the line is all that tells two of them apart.
        let id = finding_id(&[BETTERLEAKS, &path, &rule, &line.unwrap_or(0).to_string()]);
        if findings.iter().any(|f| f.finding_id == id) {
            continue;
        }
        findings.push(Finding {
            finding_id: id,
            rule_id: rule.clone(),
            source: BETTERLEAKS.to_string(),
            severity: Severity::ShouldFix,
            title: format!("Possible key in the code ({rule})"),
            why: text(&leak["Description"]),
            fix: rules::SECRET_KEY.fix.to_string(),
            owasp: rules::SECRET_KEY.owasp.to_string(),
            file_path: path,
            line,
            snippet: String::new(),
            task_id: None,
            from_before: false,
            ignored_reason: None,
            first_seen: 0,
        });
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_flaws_become_one_finding_per_package() {
        let json = r#"{"results":[{"source":{"path":"/p/web/package-lock.json","type":"lockfile"},"packages":[{
            "package":{"name":"lodash","version":"4.17.15","ecosystem":"npm"},
            "groups":[{"ids":["GHSA-a"],"max_severity":"5.3"},{"ids":["GHSA-b"],"max_severity":"8.1"}],
            "vulnerabilities":[
              {"id":"GHSA-a","summary":"Slow input","affected":[{"package":{"name":"lodash"},"ranges":[{"type":"SEMVER","events":[{"introduced":"4.0.0"},{"fixed":"4.17.21"}]}]}]},
              {"id":"GHSA-b","summary":"Runs code","affected":[{"package":{"name":"lodash"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"},{"fixed":"3.10.2"},{"introduced":"4.0.0"},{"fixed":"4.17.19"}]}]}]}
            ]}]}]}"#;
        let found = parse_osv(json.as_bytes(), Path::new("/p")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "lodash 4.17.15 has 2 known flaws");
        assert_eq!(found[0].file_path, "web/package-lock.json");
        assert_eq!(found[0].fix, "Update lodash to 4.17.21 or later.");
        assert!(found[0].why.contains("Runs code (GHSA-b)") && found[0].why.contains("8.1"), "{}", found[0].why);
        assert!(!found[0].is_blocking());
    }

    #[test]
    fn leaks_without_the_key() {
        let json = r#"[{"RuleID":"gitlab-pat","Description":"A token","StartLine":3,"Secret":"REDACTED","File":"./a.py"}]"#;
        let found = parse_betterleaks(json.as_bytes()).unwrap();
        assert_eq!((found[0].file_path.as_str(), found[0].line), ("a.py", Some(3)));
        assert!(parse_betterleaks(b"").unwrap().is_empty());
    }
}
