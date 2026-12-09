use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct AskArgs {
    /// Query text (e.g. "callers of foo", "impact bar", "brief T001")
    #[arg(required = true)]
    pub query: Vec<String>,

    /// Copy output to clipboard (OSC 52 / OS clipboard)
    #[arg(long)]
    pub copy: bool,

    /// Output compact/pretty JSON
    #[arg(long)]
    pub json: bool,
}

pub fn run(_repo: &Path, _args: AskArgs) -> ExitCode {
    eprintln!("not yet implemented");
    ExitCode::from(2)
}
