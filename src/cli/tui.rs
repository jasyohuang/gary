use std::path::Path;
use std::process::ExitCode;

use clap::Args;

use crate::tui::theme::{ColorMode, TuiConfig};

#[derive(Debug, Args)]
pub struct TuiArgs {
    /// Use plain ASCII borders and symbols instead of Unicode box drawing
    #[arg(long)]
    pub ascii: bool,

    /// Disable idle animations and spinners (`GARY_REDUCED_MOTION=1`)
    #[arg(long)]
    pub reduced_motion: bool,

    /// Disable colors and rely solely on monochrome attributes (`NO_COLOR=1`)
    #[arg(long)]
    pub no_color: bool,
}

pub fn run(repo: &Path, args: TuiArgs) -> ExitCode {
    let mut cfg = TuiConfig::from_env();
    if args.ascii {
        cfg.ascii = true;
    }
    if args.reduced_motion {
        cfg.reduced_motion = true;
    }
    if args.no_color {
        cfg.color_mode = ColorMode::Mono;
    }

    match crate::tui::run_tui_with_config(repo, cfg) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}
