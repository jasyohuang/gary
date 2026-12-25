//! Confirmation by a person for commands that loosen a safeguard.
//!
//! This is a guardrail, not a security boundary: a program that can drive a terminal or
//! edit the database can still get around it. There is deliberately no flag, environment
//! variable or other switch that skips the question.

use std::io::{self, BufRead, IsTerminal, Write};

use anyhow::{Context, bail};

/// Longest text shown from one untrusted value, in characters.
const MAX_SHOWN_CHARS: usize = 300;

/// What a person is asked to agree to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Names the action in error messages, e.g. "changing merge_policy".
    pub action: String,
    /// Everything that will change. Pass text that may come from an agent through [`quoted`].
    pub details: String,
    /// Another place where a person can make this change, e.g. "in the Desktop App settings".
    pub elsewhere: Option<&'static str>,
}

/// Which standard streams are terminals.
#[derive(Debug, Clone, Copy)]
pub struct Terminals {
    pub stdin: bool,
    pub stdout: bool,
}

/// Ask on this process's stdin and stdout. Returns `Ok` only if a person typed "yes".
pub fn confirm(request: &Request) -> anyhow::Result<()> {
    let terminals = Terminals {
        stdin: io::stdin().is_terminal(),
        stdout: io::stdout().is_terminal(),
    };
    confirm_with(request, terminals, &mut io::stdin().lock(), &mut io::stdout().lock())
}

/// [`confirm`] with the terminal state, input and output supplied by the caller.
pub fn confirm_with(
    request: &Request,
    terminals: Terminals,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> anyhow::Result<()> {
    let action = &request.action;
    if !(terminals.stdin && terminals.stdout) {
        let elsewhere = match request.elsewhere {
            Some(place) => format!(", or to make the change {place}"),
            None => String::new(),
        };
        bail!(
            "{action} must be confirmed by a person, and this command is not running in an \
             interactive terminal. Ask a person to run it in a terminal{elsewhere}"
        );
    }

    write!(
        output,
        "\n{}\n\nType \"yes\" to confirm. Anything else cancels [default: no]: ",
        request.details
    )?;
    output.flush()?;

    let mut answer = Vec::new();
    input
        .read_until(b'\n', &mut answer)
        .with_context(|| format!("{action} was not confirmed"))?;
    // The line ending is required, so input that ends early never counts as an answer.
    if !matches!(answer.as_slice(), b"yes\n" | b"yes\r\n") {
        bail!("{action} was not confirmed");
    }
    Ok(())
}

/// Quote text for display on one line. Line breaks, terminal escape sequences, and invisible
/// or direction-changing characters are shown as escapes, and long text is cut, so the text
/// cannot hide or imitate the question.
pub fn quoted(text: &str) -> String {
    let total = text.chars().count();
    if total <= MAX_SHOWN_CHARS {
        return format!("{text:?}");
    }
    let start: String = text.chars().take(MAX_SHOWN_CHARS).collect();
    format!("{start:?} (cut, {} more characters)", total - MAX_SHOWN_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TERMINAL: Terminals = Terminals { stdin: true, stdout: true };

    fn request() -> Request {
        Request {
            action: "changing the thing".into(),
            details: "The thing will change from A to B.".into(),
            elsewhere: Some("in the settings"),
        }
    }

    fn ask(answer: &[u8]) -> (anyhow::Result<()>, String) {
        let mut output = Vec::new();
        let result = confirm_with(&request(), TERMINAL, &mut &answer[..], &mut output);
        (result, String::from_utf8(output).unwrap())
    }

    #[test]
    fn without_both_terminals_it_refuses_and_reads_and_prints_nothing() {
        for (stdin, stdout) in [(false, false), (true, false), (false, true)] {
            let mut input: &[u8] = b"yes\n";
            let mut output = Vec::new();
            let err =
                confirm_with(&request(), Terminals { stdin, stdout }, &mut input, &mut output)
                    .unwrap_err()
                    .to_string();
            assert_eq!(input, b"yes\n", "input was read");
            assert!(output.is_empty(), "a question was printed");
            for needle in ["changing the thing", "person", "terminal", "in the settings"] {
                assert!(err.contains(needle), "missing {needle:?} in {err}");
            }
        }
    }

    #[test]
    fn only_a_typed_yes_is_accepted() {
        for yes in ["yes\n", "yes\r\n"] {
            ask(yes.as_bytes()).0.unwrap_or_else(|e| panic!("{yes:?}: {e}"));
        }
        let refused: [&[u8]; 12] = [
            b"", b"\n", b"\r\n", b"y\n", b"Y\n", b"no\n", b"yes", b"yes please\n", b"YES\n",
            b"\nyes\n", b"no\nyes\n", b"\xff\xfe\n",
        ];
        for answer in refused {
            let err = ask(answer).0.expect_err("must be refused").to_string();
            assert!(err.contains("changing the thing was not confirmed"), "{answer:?}: {err}");
        }
    }

    #[test]
    fn prompt_says_what_will_change_and_what_to_type() {
        let (_, prompt) = ask(b"no\n");
        assert!(prompt.contains("The thing will change from A to B."), "{prompt}");
        assert!(prompt.ends_with("Type \"yes\" to confirm. Anything else cancels [default: no]: "));
    }

    #[test]
    fn quoted_text_stays_on_one_visible_line() {
        let hostile = "a\r\n\x1b[2J\x1b[8m\u{9b}2J\x08\u{7f}\u{202e}\u{200b}\u{2028}\"b";
        let shown = quoted(hostile);
        assert!(shown.chars().all(|c| c.is_ascii_graphic()), "{shown:?}");
        assert!(shown.starts_with("\"a\\r\\n\\u{1b}[2J") && shown.ends_with("\\\"b\""), "{shown}");
        assert_eq!(quoted("freeze the API é 日本"), "\"freeze the API é 日本\"");
    }

    #[test]
    fn long_text_is_cut_and_says_so() {
        let shown = quoted(&" ".repeat(100_000));
        assert!(shown.chars().count() < 400, "{}", shown.len());
        assert!(shown.ends_with("(cut, 99700 more characters)"), "{shown}");
    }
}
