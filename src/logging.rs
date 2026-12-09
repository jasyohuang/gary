use std::fs::OpenOptions;
use std::path::Path;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogMode {
    Mcp,
    Tui,
    Cli,
}

/// Initialize `tracing` subscriber according to mode.
/// - `Mcp`: writes to `<logs_dir>/mcp.log`, plus `stderr` only if `GARY_LOG` is set. Never stdout.
/// - `Tui`: writes to `<logs_dir>/tui.log` only.
/// - `Cli`: writes to `stderr`.
pub fn init_logging(mode: LogMode, logs_dir: Option<&Path>) -> anyhow::Result<()> {
    let env_set = std::env::var_os("GARY_LOG").is_some();
    let filter = EnvFilter::try_from_env("GARY_LOG").unwrap_or_else(|_| EnvFilter::new("warn"));

    match mode {
        LogMode::Mcp => {
            let log_file = if let Some(dir) = logs_dir {
                std::fs::create_dir_all(dir)?;
                let path = dir.join("mcp.log");
                Some(
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)?,
                )
            } else {
                None
            };

            let file_layer = log_file.map(|f| {
                fmt::layer()
                    .with_ansi(false)
                    .with_writer(std::sync::Mutex::new(f))
            });
            let stderr_layer = if env_set {
                Some(
                    fmt::layer()
                        .with_ansi(false)
                        .with_writer(std::io::stderr),
                )
            } else {
                None
            };

            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(file_layer)
                .with(stderr_layer)
                .try_init();
        }
        LogMode::Tui => {
            let log_file = if let Some(dir) = logs_dir {
                std::fs::create_dir_all(dir)?;
                let path = dir.join("tui.log");
                Some(
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)?,
                )
            } else {
                None
            };

            let file_layer = log_file.map(|f| {
                fmt::layer()
                    .with_ansi(false)
                    .with_writer(std::sync::Mutex::new(f))
            });

            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(file_layer)
                .try_init();
        }
        LogMode::Cli => {
            let stderr_layer = fmt::layer().with_writer(std::io::stderr);
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(stderr_layer)
                .try_init();
        }
    }

    Ok(())
}
