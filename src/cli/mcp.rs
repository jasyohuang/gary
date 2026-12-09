use std::path::Path;
use std::process::ExitCode;

use clap::Args;

#[derive(Debug, Args)]
pub struct McpArgs {}

pub fn run(repo: &Path, _args: McpArgs) -> ExitCode {
    let repo_buf = repo.to_path_buf();
    let res = tokio::runtime::Runtime::new().and_then(|rt| {
        rt.block_on(crate::mcp::serve(repo_buf))
            .map_err(std::io::Error::other)
    });
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(1)
        }
    }
}
