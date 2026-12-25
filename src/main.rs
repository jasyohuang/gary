use std::process::ExitCode;

fn main() -> ExitCode {
    exit_quietly_on_closed_pipe();
    gary::cli::run()
}

/// `println!` panics when its reader goes away, as in `gary ask tasks | head`.
/// Treat that as a normal end instead of printing a crash report.
fn exit_quietly_on_closed_pipe() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let closed_pipe = info
            .payload()
            .downcast_ref::<String>()
            .is_some_and(|msg| msg.starts_with("failed printing to stdout"));
        if closed_pipe {
            std::process::exit(0);
        }
        default_hook(info);
    }));
}
