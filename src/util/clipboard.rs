use anyhow::bail;
use base64::Engine;
use std::io::Write;
use std::process::{Command, Stdio};

/// Copy `text` to the clipboard using OSC 52 (`/dev/tty`) and/or native
/// clipboard utilities (`pbcopy`, `wl-copy`, `xclip`, `clip.exe`).
/// Returns a description of the method(s) that succeeded.
pub fn copy(text: &str) -> anyhow::Result<String> {
    let mut methods = Vec::new();

    // Try OSC 52 via /dev/tty (safe even when stdout is piped).
    if let Ok(mut tty) = std::fs::OpenOptions::new().write(true).open("/dev/tty") {
        let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
        let seq = format!("\x1b]52;c;{encoded}\x07");
        if tty.write_all(seq.as_bytes()).is_ok() && tty.flush().is_ok() {
            methods.push("OSC 52 (/dev/tty)");
        }
    }

    // Try native clipboard utilities on PATH.
    let candidates: &[(&str, &[&str])] = &[
        ("pbcopy", &[]),
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("clip.exe", &[]),
    ];

    for (cmd, args) in candidates {
        if let Ok(mut child) = Command::new(cmd)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait()
                && status.success()
            {
                methods.push(cmd);
                break;
            }
        }
    }

    if methods.is_empty() {
        bail!("no clipboard mechanism available (/dev/tty or pbcopy/wl-copy/xclip/clip.exe)")
    } else {
        Ok(methods.join(" + "))
    }
}
