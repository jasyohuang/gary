//! The security rules a worker gets with a task.
//!
//! Short and specific on purpose: long general advice makes agents add code and packages the
//! app does not need.

use std::path::Path;

use crate::core::brief::TaskRecord;
use crate::graph::languages::{LangId, detect_language};

const ALWAYS: &[&str] = &[
    "Never write passwords, keys or tokens into code, tests, logs or commits. Read them from the environment, and list new names in .env.example without values.",
    "Add no sign-in, package or service the task does not ask for. If a package is needed, use a well-known one, check that it exists, and pin its version.",
];

/// Words in a task that make a rule matter, and the rule.
const TOPICS: &[(&[&str], &str)] = &[
    (
        &["user", "account", "auth", "admin", "role", "permission", "owner", "order", "profile", "tenant", "endpoint", "api", "route"],
        "On the server, check for every request that this person may see or change this record. Hiding a button is not enough. Test that another user is refused.",
    ),
    (
        &["password", "sign in", "sign-in", "signin", "sign up", "signup", "login", "log in", "register", "auth"],
        "Store passwords only with Argon2id, scrypt or bcrypt from a known library. Limit sign-in attempts, and give the same answer for a wrong name and a wrong password.",
    ),
    (
        &["session", "cookie", "jwt", "token", "oauth", "login", "sign in", "sign-in"],
        "Create tokens with the secure random generator. Verify signatures with one fixed algorithm, let tokens expire, and set httpOnly, secure and sameSite on cookies.",
    ),
    (
        &["sql", "database", "db", "query", "postgres", "mysql", "sqlite", "search", "table", "orm", "supabase", "prisma"],
        "Pass values to the database as query parameters, never inside the query text. Pick table and column names from a fixed list.",
    ),
    (
        &["html", "page", "ui", "component", "render", "markdown", "comment", "template", "frontend", "web"],
        "Show text from people as text, not as HTML. If HTML is needed, clean it with a known library first. Anything sent to the browser can be read by everyone.",
    ),
    (
        &["upload", "file", "image", "attachment", "download", "path", "zip", "import", "export"],
        "Limit the size and type of uploaded files, choose the stored name yourself, and refuse paths that lead outside the intended folder.",
    ),
    (
        &["payment", "checkout", "price", "stripe", "invoice", "billing", "subscription", "webhook"],
        "Take prices and totals from the server, never from the browser. Verify the signature of every webhook, and never store card numbers.",
    ),
    (
        &["api", "endpoint", "route", "server", "form", "input", "request", "webhook", "graphql", "http"],
        "Check type, length and range of all input on the server. Do not show internal errors to users, and allow only the web addresses that need the API.",
    ),
    (
        &["fetch", "url", "proxy", "link", "preview", "scrape", "crawl", "webhook"],
        "When the server opens an address a person typed, allow only http and https, and refuse addresses inside your own network.",
    ),
    (
        &["command", "shell", "exec", "spawn", "script", "process", "cli"],
        "Start programs with a list of arguments, never by building a shell command from text.",
    ),
    (
        &["email", "personal", "address", "phone", "health", "privacy", "customer", "profile", "analytics", "log"],
        "Keep personal data out of logs and error messages, and store only what the feature needs.",
    ),
    (
        &["ai", "llm", "prompt", "chatbot", "agent", "openai", "claude"],
        "Treat text from users, web pages and AI models as untrusted: it must not decide which data or actions are allowed. Call AI services from the server only, so the key stays private.",
    ),
];

const MAX_TOPIC_RULES: usize = 6;

fn language_rule(lang: LangId) -> Option<&'static str> {
    match lang {
        LangId::JavaScript | LangId::TypeScript | LangId::Tsx => Some(
            "JavaScript: no `eval`, no `innerHTML` with changing text, and `execFile` instead of `exec`. Settings starting with NEXT_PUBLIC_ or VITE_ are public.",
        ),
        LangId::Python => Some(
            "Python: `subprocess.run([...])` without `shell=True`, `yaml.safe_load`, `secrets` instead of `random` for tokens, and no `pickle` for data from outside.",
        ),
        LangId::Go => Some("Go: `crypto/rand` instead of `math/rand` for tokens, `html/template` for pages, and time limits on servers and clients."),
        LangId::Java => Some("Java: `PreparedStatement` for queries, `SecureRandom` for tokens, and external entities switched off in XML parsers."),
        LangId::Rust => Some("Rust: no new `unsafe` without a stated reason, and no `unwrap` on input from outside."),
        LangId::C | LangId::Cpp => Some("C and C++: check every length before copying, and never use `gets`, `strcpy` or `sprintf`."),
        LangId::Bash => Some("Shell: quote every variable, and never pass outside text to `eval`."),
    }
}

/// The rules that fit this task, the most general first.
pub fn rules_for(task: &TaskRecord) -> Vec<String> {
    let text = format!(" {} {} {} {} ", task.title, task.spec, task.acceptance_criteria, task.modules.join(" "))
        .to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    // Short words only count whole: "ai" is not in "maintain".
    let mentions = |topic: &&str| {
        if topic.contains([' ', '-']) {
            return text.contains(*topic);
        }
        words.iter().any(|w| w == topic || (topic.len() >= 4 && w.starts_with(*topic)) || w.strip_suffix('s') == Some(topic))
    };
    let mut rules: Vec<String> = ALWAYS.iter().map(|r| r.to_string()).collect();
    let mut fitting: Vec<(usize, &str)> = TOPICS
        .iter()
        .map(|(topics, rule)| (topics.iter().filter(|t| mentions(t)).count(), *rule))
        .filter(|(n, _)| *n > 0)
        .collect();
    fitting.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    rules.extend(fitting.into_iter().take(MAX_TOPIC_RULES).map(|(_, r)| r.to_string()));
    for module in &task.modules {
        if let Some(rule) = detect_language(Path::new(module)).and_then(language_rule)
            && !rules.iter().any(|r| r == rule)
        {
            rules.push(rule.to_string());
        }
    }
    rules
}

const MAX_NEEDS: usize = 12;

/// The points under "Security needs" in the project's blueprint.
pub fn needs(root: &Path) -> Vec<String> {
    ["docs/BLUEPRINT.md", "BLUEPRINT.md"]
        .iter()
        .find_map(|p| std::fs::read_to_string(root.join(p)).ok())
        .map(|text| needs_in(&text))
        .unwrap_or_default()
}

fn needs_in(blueprint: &str) -> Vec<String> {
    let mut level = None;
    let mut out = Vec::new();
    for line in blueprint.lines() {
        let line = line.trim();
        let hashes = line.chars().take_while(|c| *c == '#').count();
        if hashes > 0 && line[hashes..].starts_with(' ') {
            if level.is_some_and(|l| hashes <= l) {
                break;
            }
            if level.is_none() && line.to_lowercase().contains("security needs") {
                level = Some(hashes);
            }
            continue;
        }
        if level.is_some()
            && let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
        {
            let item = item.replace("**", "");
            out.push(item.trim().chars().take(200).collect());
            if out.len() == MAX_NEEDS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, spec: &str, modules: &[&str]) -> TaskRecord {
        TaskRecord {
            task_id: "T001".into(),
            title: title.into(),
            spec: spec.into(),
            modules: modules.iter().map(|m| m.to_string()).collect(),
            acceptance_criteria: String::new(),
            status: "ready".into(),
            depends_on: Vec::new(),
            assigned_session_id: None,
            worktree_path: None,
            branch_name: None,
            priority: 0,
            created_at: 0,
            updated_at: 0,
            plan_id: None,
            complexity: None,
            recommended_model: None,
        }
    }

    #[test]
    fn a_task_gets_only_the_rules_that_fit() {
        let login = rules_for(&task("Add login", "Check the password", &["src/auth.py"])).join("\n");
        assert!(login.contains("Argon2id"), "{login}");
        assert!(login.contains("Python:"), "{login}");
        assert!(!login.contains("card numbers") && !login.contains("JavaScript"), "{login}");

        let docs = rules_for(&task("Maintain the changelog", "Reword the intro", &["CHANGELOG.md"]));
        assert_eq!(docs.len(), ALWAYS.len(), "{docs:?}");
    }

    #[test]
    fn needs_come_from_their_section_only() {
        let text = "# Plan\n- no\n## 9. Security needs\nIntro\n- **Sign-in:** by email\n### Data\n* Stores addresses\n## Next\n- no\n";
        assert_eq!(needs_in(text), ["Sign-in: by email", "Stores addresses"]);
        assert!(needs_in("# Plan\n- no\n").is_empty());
    }
}
