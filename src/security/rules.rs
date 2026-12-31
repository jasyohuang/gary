//! What the built-in check looks for, and the words people and agents see about it.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Stops submitting and merging.
    MustFix,
    ShouldFix,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::MustFix => "must_fix",
            Severity::ShouldFix => "should_fix",
        }
    }

    pub fn parse(text: &str) -> Severity {
        match text {
            "must_fix" => Severity::MustFix,
            _ => Severity::ShouldFix,
        }
    }

    /// The words shown to people.
    pub fn label(self) -> &'static str {
        match self {
            Severity::MustFix => "Must fix",
            Severity::ShouldFix => "Should fix",
        }
    }
}

/// Groups of the "What was checked" list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Secrets,
    Code,
    Settings,
}

impl Group {
    pub fn as_str(self) -> &'static str {
        match self {
            Group::Secrets => "secrets",
            Group::Code => "code",
            Group::Settings => "settings",
        }
    }
}

#[derive(Debug)]
pub struct Rule {
    pub id: &'static str,
    pub group: Group,
    pub severity: Severity,
    /// OWASP Top 10:2025 category.
    pub owasp: &'static str,
    pub title: &'static str,
    pub why: &'static str,
    pub fix: &'static str,
}

use Group::{Code, Secrets, Settings};
use Severity::{MustFix, ShouldFix};

macro_rules! rules {
    ($($name:ident: $id:literal, $group:ident, $severity:ident, $owasp:literal, $title:literal, $why:literal, $fix:literal;)*) => {
        $(pub static $name: Rule = Rule {
            id: $id, group: $group, severity: $severity, owasp: $owasp,
            title: $title, why: $why, fix: $fix,
        };)*
        pub static ALL: &[&Rule] = &[$(&$name),*];
    };
}

rules! {
    SECRET_KEY: "secret-key", Secrets, MustFix, "A04",
        "A secret key is written in the code",
        "Anyone who can read the repository or its history can use the key.",
        "Read the key from an environment variable or a secret store. If it was ever pushed or shared, revoke it and create a new one.";
    SECRET_VALUE: "secret-value", Secrets, MustFix, "A04",
        "A password or token is written in the code",
        "Anyone who can read the repository or its history can use it.",
        "Read it from an environment variable or a secret store. If it is real, change it.";
    SECRET_IN_URL: "secret-in-url", Secrets, ShouldFix, "A04",
        "A web address contains a password",
        "The password can be read by anyone who can read the repository.",
        "Read the whole address from an environment variable.";
    ENV_FILE: "env-file", Secrets, MustFix, "A02",
        "A file with private settings would be shared",
        "Files such as .env hold passwords and keys, and git keeps every version for good.",
        "Add the file to .gitignore, take it out of git with `git rm --cached`, and commit an .env.example without values.";
    PUBLIC_SECRET: "public-secret", Secrets, MustFix, "A02",
        "A secret setting is sent to every visitor's browser",
        "Settings with this prefix are built into the web page, where anyone can read them.",
        "Drop the public prefix and use the value only in code that runs on the server.";
    SQL_INJECTION: "sql-injection", Code, MustFix, "A05",
        "A value goes straight into a database query",
        "Someone can type part of a query and read, change or delete other data.",
        "Pass values separately, as query parameters (`?` or `$1`), instead of adding them to the text.";
    SQL_TEXT: "sql-text", Code, ShouldFix, "A05",
        "A database query is glued together from text",
        "If any part comes from a user, they can change what the query does.",
        "Use query parameters for values. Pick table and column names from a fixed list.";
    COMMAND_INJECTION: "command-injection", Code, MustFix, "A05",
        "A system command is built from changing text",
        "If any part comes from a user, they can run their own commands on the computer.",
        "Start the program directly with a list of arguments (`execFile`, `subprocess.run([...])`), without a shell.";
    COMMAND_SHELL: "command-shell", Code, ShouldFix, "A05",
        "A system command runs through a shell",
        "If any part comes from a user, they can run their own commands on the computer.",
        "Start the program directly with a list of arguments, without a shell.";
    CODE_EVAL: "code-eval", Code, MustFix, "A05",
        "Changing text is run as code",
        "Whoever controls the text controls the program.",
        "Read data with a parser such as `JSON.parse` or `ast.literal_eval`, or choose from a fixed list of actions.";
    UNSAFE_HTML: "unsafe-html", Code, ShouldFix, "A05",
        "Unchecked text is put into a web page as HTML",
        "Text from one user can run scripts in another user's browser.",
        "Show it as plain text (`textContent`), or clean it with a library such as DOMPurify first.";
    UNSAFE_LOAD: "unsafe-load", Code, ShouldFix, "A08",
        "Data is loaded in a way that can run code",
        "A prepared file can run commands as soon as it is opened.",
        "Use JSON, or `yaml.safe_load` for YAML. Never unpickle data from outside.";
    TLS_OFF: "tls-off", Code, MustFix, "A04",
        "Certificate checks are switched off",
        "Someone on the network can pose as the server and read or change the data.",
        "Remove the setting. For a private certificate, add it to the trusted ones instead.";
    WEAK_PASSWORD_HASH: "weak-password-hash", Code, MustFix, "A04",
        "Passwords are stored with a fast hash",
        "Fast hashes can be guessed by the billion if the database leaks.",
        "Use a password hash made for this: Argon2id, scrypt or bcrypt.";
    WEAK_RANDOM: "weak-random", Code, ShouldFix, "A04",
        "A secret value is made with a guessable random number",
        "This kind of random number can be predicted.",
        "Use `crypto.randomUUID`, `crypto.randomBytes`, Python's `secrets`, or your language's secure generator.";
    TOKEN_UNCHECKED: "token-unchecked", Code, MustFix, "A07",
        "A sign-in token is accepted without checking its signature",
        "Anyone can write their own token and sign in as someone else.",
        "Verify the signature and name the exact algorithm you expect.";
    UNSAFE_C: "unsafe-c", Code, MustFix, "A05",
        "Input is read without a length limit",
        "Long input overwrites memory and can take over the program.",
        "Use `fgets` with the size of the buffer.";
    OPEN_CORS: "open-cors", Settings, ShouldFix, "A02",
        "Any website can call this API",
        "Other sites can use the API from your visitors' browsers.",
        "List the web addresses that may call it. Keep it open only for data meant for everyone.";
    DEBUG_ON: "debug-on", Settings, ShouldFix, "A02",
        "Debug mode is switched on",
        "Error pages can show code and settings, and some let visitors run code.",
        "Switch it on through an environment variable that is off by default.";
    COOKIE_OPEN: "cookie-open", Settings, ShouldFix, "A02",
        "A cookie has a protection switched off",
        "Scripts or people on the network may be able to read it and take over a sign-in.",
        "Set `httpOnly`, `secure` and `sameSite`.";
    OPEN_DATABASE: "open-database", Settings, MustFix, "A01",
        "Anyone can change the database",
        "The rule allows everyone, signed in or not, to write data.",
        "Allow only signed-in people, and only for their own records.";
    READABLE_DATABASE: "readable-database", Settings, ShouldFix, "A01",
        "Anyone can read the database",
        "The rule allows everyone, signed in or not, to read this data.",
        "Allow only the people who need it, unless the data is public.";
    ROW_SECURITY_OFF: "row-security-off", Settings, ShouldFix, "A01",
        "Protection of single records is switched off",
        "Everyone who can reach the table can see every record in it.",
        "Leave row level security on, and add a rule for who may see what.";
    OPEN_PERMISSIONS: "open-permissions", Settings, ShouldFix, "A02",
        "Everyone on the computer may change a file",
        "Any other program or user can replace its content.",
        "Give only the owner write access, for example 755 or 644.";
    ENV_NOT_IGNORED: "env-not-ignored", Settings, ShouldFix, "A02",
        "A file with private settings is not ignored by git",
        "The next commit that adds everything would share it.",
        "Add the file to .gitignore.";
}

pub fn by_id(id: &str) -> Option<&'static Rule> {
    ALL.iter().copied().find(|r| r.id == id)
}
