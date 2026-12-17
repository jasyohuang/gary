use std::process::{Command, ExitCode};

use anyhow::Context;
use clap::Args;
use serde::Serialize;

use crate::core::update::{
    UpdateConfig, UpdateOptions, check_for_update, perform_cli_update,
};

#[derive(Debug, Args)]
pub struct UpdateArgs {
    /// Only check if a newer GitHub release is available without modifying anything
    #[arg(long)]
    pub check: bool,

    /// Install a specific release tag (e.g. v1.1.0 or 1.1.0)
    #[arg(long, value_name = "TAG")]
    pub version: Option<String>,

    /// Reinstall even if already on the latest or requested version
    #[arg(long)]
    pub force: bool,

    /// Skip running `gary setup` after updating to refresh MCP configs and skills
    #[arg(long)]
    pub no_setup: bool,

    /// Skip SHA-256 checksum verification against SHA256SUMS.txt (not recommended)
    #[arg(long, hide = true)]
    pub skip_verify: bool,

    /// Output JSON instead of human-readable text
    #[arg(long)]
    pub json: bool,

    /// Override the GitHub repository slug (defaults to jasyohuang/gary)
    #[arg(long, value_name = "OWNER/REPO")]
    pub repo_slug: Option<String>,
}

#[derive(Debug, Serialize)]
struct UpdateApplyJson {
    previous_version: String,
    new_version: String,
    latest_tag: String,
    installed_path: String,
    backup_path: Option<String>,
    sha256_verified: bool,
    already_up_to_date: bool,
    skills_refreshed: bool,
    setup_warning: Option<String>,
    release_url: String,
}

pub fn run(args: UpdateArgs) -> ExitCode {
    match run_inner(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}

fn run_inner(args: UpdateArgs) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to initialize async runtime for update")?;

    let mut config = UpdateConfig::from_env();
    if let Some(slug) = args.repo_slug.as_deref() {
        let trimmed = slug.trim();
        if !trimmed.is_empty() {
            config.repo_slug = trimmed.to_string();
        }
    }

    if args.check {
        let check = rt.block_on(check_for_update(&config, args.version.as_deref()))?;
        if args.json {
            println!("{}", serde_json::to_string_pretty(&check)?);
            return Ok(());
        }
        println!("Current version : v{}", check.current_version);
        println!("Latest release  : v{} ({})", check.latest_version, check.latest_tag);
        println!("Release page    : {}", check.release_url);
        if let Some(asset) = &check.cli_asset_name {
            println!("CLI asset       : {asset}");
        }
        if let Some(desktop_asset) = &check.desktop_asset_name {
            println!("Desktop asset   : {desktop_asset}");
        }
        if check.update_available {
            println!();
            println!(
                "Update available: v{} -> v{}",
                check.current_version, check.latest_version
            );
            println!("Run `gary update` to install.");
        } else {
            println!();
            println!("gary v{} is already up to date.", check.current_version);
        }
        return Ok(());
    }

    let opts = UpdateOptions {
        version: args.version.clone(),
        force: args.force,
        skip_verify: args.skip_verify,
        target_path: None,
    };

    let outcome = rt.block_on(perform_cli_update(&config, &opts))?;
    if outcome.already_up_to_date {
        if args.json {
            let payload = UpdateApplyJson {
                previous_version: outcome.previous_version,
                new_version: outcome.new_version,
                latest_tag: outcome.latest_tag,
                installed_path: outcome.installed_path.display().to_string(),
                backup_path: outcome.backup_path.map(|p| p.display().to_string()),
                sha256_verified: outcome.sha256_verified,
                already_up_to_date: true,
                skills_refreshed: false,
                setup_warning: None,
                release_url: outcome.release_url,
            };
            println!("{}", serde_json::to_string_pretty(&payload)?);
        } else {
            println!(
                "gary v{} is already up to date (latest: v{}).",
                outcome.previous_version, outcome.new_version
            );
        }
        return Ok(());
    }

    let mut skills_refreshed = false;
    let mut setup_warning: Option<String> = None;
    if !args.no_setup {
        match Command::new(&outcome.installed_path).arg("setup").output() {
            Ok(out) if out.status.success() => {
                skills_refreshed = true;
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                setup_warning = Some(if stderr.is_empty() {
                    format!("`gary setup` exited with status {}", out.status)
                } else {
                    format!("`gary setup` exited with status {}: {stderr}", out.status)
                });
            }
            Err(err) => {
                setup_warning = Some(format!("failed to invoke `gary setup`: {err}"));
            }
        }
    }

    if args.json {
        let payload = UpdateApplyJson {
            previous_version: outcome.previous_version,
            new_version: outcome.new_version,
            latest_tag: outcome.latest_tag,
            installed_path: outcome.installed_path.display().to_string(),
            backup_path: outcome.backup_path.map(|p| p.display().to_string()),
            sha256_verified: outcome.sha256_verified,
            already_up_to_date: false,
            skills_refreshed,
            setup_warning,
            release_url: outcome.release_url,
        };
        println!("{}", serde_json::to_string_pretty(&payload)?);
        return Ok(());
    }

    println!(
        "Updated gary: v{} -> v{} ({})",
        outcome.previous_version, outcome.new_version, outcome.latest_tag
    );
    println!("  Binary   : {}", outcome.installed_path.display());
    println!(
        "  Checksum : {}",
        if outcome.sha256_verified {
            "SHA-256 verified"
        } else {
            "skipped (--skip-verify)"
        }
    );
    if args.no_setup {
        println!("  Skills   : skipped (--no-setup; run `gary setup` to refresh)");
    } else if skills_refreshed {
        println!("  Skills   : refreshed via `gary setup`");
    } else if let Some(warn) = setup_warning {
        println!("  Skills   : warning — {warn}");
    }
    println!("  Release  : {}", outcome.release_url);
    println!();
    println!("Restart any running AI CLI or IDE session so it reloads the updated `gary mcp` binary.");
    Ok(())
}
