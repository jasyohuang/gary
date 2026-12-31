//! The built-in check of one file. Works offline and never runs or changes the code.
//!
//! It finds common patterns, not every flaw: values are followed through one variable in the
//! same file at most.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use tree_sitter::{Node, Parser};

use super::rules::{self, Rule, Severity};
use crate::graph::languages::{self, LangId};

/// Larger files are generated or data; reading them would only slow the check down.
pub const MAX_FILE_BYTES: usize = 1_048_576;
const MAX_SNIPPET_CHARS: usize = 160;
const MAX_LINE_BYTES: usize = 4_000;

/// One problem in one file.
#[derive(Debug, Clone)]
pub struct Hit {
    pub rule: &'static Rule,
    /// Usually the severity of the rule; lower where the pattern is often harmless.
    pub severity: Severity,
    /// Counted from 1.
    pub line: usize,
    /// The line, with secrets hidden.
    pub snippet: String,
    /// The same for the same code, wherever it stands and whatever file it is in.
    pub content_key: String,
}

fn hit(rule: &'static Rule, severity: Severity, line: usize, snippet: &str, basis: &str) -> Hit {
    let basis = basis.split_whitespace().collect::<Vec<_>>().join(" ");
    let hash = blake3::hash(format!("{}\0{basis}", rule.id).as_bytes());
    Hit { rule, severity, line, snippet: shown(snippet), content_key: hash.to_hex()[..32].to_string() }
}

macro_rules! re {
    ($pattern:expr) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($pattern).expect("built-in pattern"))
    }};
}

/// Check one file. `path` is relative to the repository, with forward slashes.
pub fn scan_file(path: &str, bytes: &[u8]) -> Vec<Hit> {
    let mut kind = FileKind::of(path);
    if kind.skip || bytes.len() > MAX_FILE_BYTES || bytes.iter().take(8_000).any(|b| *b == 0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(bytes);
    // Lines this long are written by a build, not by a person.
    kind.generated |= text.len() / text.lines().count().max(1) > 400;
    let mut hits = secrets(path, &text, &kind);
    hits.extend(config_files(path, &text));
    if !kind.test && !kind.generated {
        hits.extend(code(path, &text, &kind));
    }
    hits.sort_by_key(|h| h.line);
    hits
}

/// Check one file for passwords and keys only.
pub fn scan_secrets(path: &str, bytes: &[u8]) -> Vec<Hit> {
    let kind = FileKind::of(path);
    if kind.skip || bytes.len() > MAX_FILE_BYTES || bytes.iter().take(8_000).any(|b| *b == 0) {
        return Vec::new();
    }
    secrets(path, &String::from_utf8_lossy(bytes), &kind)
}

struct FileKind {
    skip: bool,
    test: bool,
    /// Tests, and code that only shows how something is used.
    sample: bool,
    generated: bool,
    /// Build and helper scripts, whose input is normally the developer's own.
    tooling: bool,
    lockfile: bool,
    prose: bool,
}

impl FileKind {
    fn of(path: &str) -> Self {
        let lower = path.to_ascii_lowercase();
        let name = lower.rsplit('/').next().unwrap_or(&lower);
        let folder = |names: &[&str]| {
            lower.rsplit_once('/').is_some_and(|(dirs, _)| dirs.split('/').any(|d| names.contains(&d)))
        };
        let test = folder(&["test", "tests", "__tests__", "spec", "e2e", "fixtures", "testdata", "__mocks__"])
            || name.starts_with("test_")
            || name == "conftest.py"
            || re!(r"[._-](test|tests|spec|stories)\.[a-z]+$").is_match(name)
            || (path.ends_with("Test.java") || path.ends_with("Tests.java"));
        Self {
            sample: test || folder(&["example", "examples", "sample", "samples", "demo", "docs", "t"]),
            test,
            skip: folder(&["node_modules", ".git", ".gary"]),
            generated: folder(&["vendor", "third_party", "dist", "build", "out", ".next", "target"])
                || name.contains(".min."),
            tooling: folder(&["scripts", "script", "tools", "tooling", "bin", ".github", "ci"])
                || name.contains(".config.")
                || matches!(name, "build.rs" | "setup.py" | "gulpfile.js" | "gruntfile.js"),
            lockfile: name.ends_with(".lock")
                || name.ends_with("-lock.json")
                || matches!(name, "pnpm-lock.yaml" | "go.sum" | "npm-shrinkwrap.json"),
            prose: [".md", ".mdx", ".txt", ".rst", ".adoc", ".svg"].iter().any(|e| name.ends_with(e)),
        }
    }
}

// Secrets ------------------------------------------------------------------------------------

/// Key formats that are recognizable by themselves.
fn known_key() -> &'static Regex {
    re!(concat!(
        r"\b(?:",
        r"(?:AKIA|ASIA)[0-9A-Z]{16}",
        r"|gh[pousr]_[A-Za-z0-9]{36,}",
        r"|github_pat_[A-Za-z0-9_]{50,}",
        r"|glpat-[A-Za-z0-9_-]{20,}",
        r"|(?:sk|rk)_live_[A-Za-z0-9]{16,}",
        r"|whsec_[A-Za-z0-9]{24,}",
        r"|sk-(?:proj|svcacct|admin|ant|or)-[A-Za-z0-9_-]{20,}",
        r"|sk-[A-Za-z0-9]{40,}",
        r"|AIza[A-Za-z0-9_-]{35}",
        r"|GOCSPX-[A-Za-z0-9_-]{20,}",
        r"|xox[abeoprs]-[A-Za-z0-9-]{20,}",
        r"|SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{30,}",
        r"|npm_[A-Za-z0-9]{36}",
        r"|pypi-[A-Za-z0-9_-]{50,}",
        r"|hf_[A-Za-z0-9]{30,}",
        r"|dop_v1_[a-f0-9]{64}",
        r"|shp(?:at|ss|ca|pa)_[a-fA-F0-9]{32}",
        r"|sb_secret_[A-Za-z0-9_-]{20,}",
        r")"
    ))
}

fn jwt() -> &'static Regex {
    re!(r"\beyJ[A-Za-z0-9_-]{10,}\.(eyJ[A-Za-z0-9_-]{10,})\.[A-Za-z0-9_-]{10,}")
}

fn assigned_secret() -> &'static Regex {
    re!(concat!(
        r"(?i)\b([\w.-]*(?:password|passwd|pwd|passphrase|secret|token|api[_-]?key|private[_-]?key|access[_-]?key|credential)[\w-]*)",
        r#"["'\]]*\s*(?::\s*[\w<>&'?| ]{1,30})?\s*(?::=|=>|=|:)\s*(?:["'`])([^"'`\s]{8,300})["'`]"#
    ))
}

fn url_password() -> &'static Regex {
    re!(r#"\b[a-z][a-z0-9+.-]{2,20}://[^\s:/@"'`<>]{1,64}:([^\s@/"'`<>]{3,100})@([^\s/:"'`<>?]+)"#)
}

fn public_secret() -> &'static Regex {
    re!(r"\b(?:NEXT_PUBLIC|VITE|REACT_APP|EXPO_PUBLIC|NUXT_PUBLIC|GATSBY)_[A-Z0-9_]*(?:SECRET|SERVICE_ROLE|PRIVATE_KEY|PASSWORD)[A-Z0-9_]*")
}

const KEY_BLOCK: &str = r"-----BEGIN (?:[A-Z]+ )*PRIVATE KEY(?: BLOCK)?-----";

fn secrets(path: &str, text: &str, kind: &FileKind) -> Vec<Hit> {
    let mut hits = Vec::new();
    if let Some(found) = env_file(path, text) {
        hits.push(found);
    }
    let private_key = re!(KEY_BLOCK);
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let n = i + 1;
        if line.len() > MAX_LINE_BYTES && kind.generated {
            continue;
        }
        let mut found = false;
        for m in known_key().find_iter(line) {
            if !placeholder(m.as_str()) {
                hits.push(hit(&rules::SECRET_KEY, Severity::MustFix, n, line, m.as_str()));
                found = true;
            }
        }
        // The header alone is also how code recognizes such files, so the key must follow it.
        if private_key.is_match(line)
            && (re!(r"-----(?:\\n|\\r|\s)*[A-Za-z0-9+/=]{30,}").is_match(line)
                || lines.iter().skip(n).take(4).any(|l| re!(r#"^[\s"'+]*[A-Za-z0-9+/=]{40,}"#).is_match(l)))
        {
            let key = lines.iter().skip(i).take(3).copied().collect::<Vec<_>>().join(" ");
            // Tests and examples often come with a certificate made for them.
            let severity = if kind.sample { Severity::ShouldFix } else { Severity::MustFix };
            hits.push(hit(&rules::SECRET_KEY, severity, n, line, &key));
            found = true;
        }
        for c in jwt().captures_iter(line) {
            if service_role(&c[1]) {
                hits.push(hit(&rules::SECRET_KEY, Severity::MustFix, n, line, &c[0]));
                found = true;
            }
        }
        if kind.lockfile {
            continue;
        }
        if !kind.prose
            && let Some(m) = public_secret().find(line)
        {
            hits.push(hit(&rules::PUBLIC_SECRET, Severity::MustFix, n, line, m.as_str()));
        }
        if found || kind.prose || kind.generated {
            continue;
        }
        if let Some(c) = assigned_secret().captures(line)
            && let Some(severity) = assigned_severity(&c[1], &c[2])
        {
            if !kind.sample && !re!(r"^\s*(?:\*|//|#|--)").is_match(line) {
                hits.push(hit(&rules::SECRET_VALUE, severity, n, line, &c[0]));
            } else if severity == Severity::MustFix {
                hits.push(hit(&rules::SECRET_VALUE, Severity::ShouldFix, n, line, &c[0]));
            }
            continue;
        }
        if !kind.test
            && let Some(c) = url_password().captures(line)
            && !placeholder(&c[1])
            && !matches!(&c[1], "postgres" | "password" | "pass" | "root" | "admin" | "guest" | "secret" | "pwd" | "tiger" | "user" | "passwd")
            && !c[1].contains(['$', '{', '%', '*'])
            && !local_host(&c[2])
        {
            hits.push(hit(&rules::SECRET_IN_URL, Severity::ShouldFix, n, line, &c[0]));
        }
    }
    hits
}

fn local_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "db" | "host" | "postgres" | "redis" | "mysql")
        || host.starts_with("example.")
        || host.ends_with(".example.com")
}

/// How sure it is that `value`, assigned to `name`, is a real secret. `None`: it is not one.
fn assigned_severity(name: &str, value: &str) -> Option<Severity> {
    let lower = name.to_ascii_lowercase();
    let other = re!(
        r"(?:name|_id|url|uri|path|file|field|header|type|label|placeholder|prefix|env|hash|error|message|hint|regex|pattern|selector|title|text|limit|count|length|class|version|expiry|expires|expiresin|endpoint|algorithm|public_?key)$"
    );
    if lower.ends_with("page_token") || lower.contains("csrf") || other.is_match(&lower) || placeholder(value) {
        return None;
    }
    // References and patterns, such as "${TOKEN}", "$TOKEN", "{{ token }}" or "\d+".
    if value.contains(['{', '}', '<', '>', '\\', '(', ')', ' ']) || value.starts_with(['$', '%', '/', '.', '#', '@']) {
        return None;
    }
    if value.contains("://") || value.starts_with("process.env") || value.starts_with("env:") {
        return None;
    }
    let digits = value.chars().any(|c| c.is_ascii_digit());
    let letters = value.chars().any(|c| c.is_ascii_alphabetic());
    if !digits || !letters {
        return None;
    }
    // Names made of words: "access_token_v2", "x-api-key-2".
    if re!(r"^(?:[a-z]+|[a-z]*\d{1,2}[a-z]{0,2})(?:[_.:-](?:[a-z]+|[a-z]*\d{1,2}[a-z]{0,2}))+$").is_match(value) {
        return None;
    }
    Some(if value.len() >= 20 && entropy(value) >= 3.5 { Severity::MustFix } else { Severity::ShouldFix })
}

fn placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    ["example", "placeholder", "your", "changeme", "change_me", "change-me", "replace", "dummy", "fake", "sample", "redacted", "xxxx", "0000000", "1234567890", "abcdef123", "todo", "insert", "..."]
        .iter()
        .any(|p| lower.contains(p))
        || lower.chars().skip(if lower.len() >= 16 { 4 } else { 0 }).collect::<HashSet<_>>().len() <= 3
}

fn entropy(text: &str) -> f64 {
    let mut counts: HashMap<char, usize> = HashMap::new();
    for c in text.chars() {
        *counts.entry(c).or_default() += 1;
    }
    let total = text.chars().count() as f64;
    counts.values().map(|n| *n as f64 / total).map(|p| -p * p.log2()).sum()
}

/// A Supabase key that skips every access rule. Its public counterpart is meant to be shared.
fn service_role(payload: &str) -> bool {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .is_ok_and(|json| String::from_utf8_lossy(&json).replace(' ', "").contains(r#""role":"service_role""#))
}

pub fn is_env_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    (name == ".env" || name.starts_with(".env."))
        && !["example", "sample", "template", "dist", "defaults", "schema"].iter().any(|e| name.contains(e))
}

fn env_file(path: &str, text: &str) -> Option<Hit> {
    if !is_env_file(path) {
        return None;
    }
    let secret_name = re!(r"(?i)password|passwd|pwd|secret|token|key|credential|dsn|database_url");
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        let Some((name, value)) = line.split_once('=') else { continue };
        let value = value.trim().trim_matches(['"', '\'']);
        if line.starts_with('#') || value.is_empty() || placeholder(value) || value.starts_with('$') {
            continue;
        }
        if secret_name.is_match(name) {
            let snippet = format!("{}=…", name.trim());
            return Some(hit(&rules::ENV_FILE, Severity::MustFix, i + 1, &snippet, path));
        }
    }
    None
}

/// `text` on one line, short enough to show, with every secret in it hidden.
pub fn shown(text: &str) -> String {
    let line = text.trim();
    let mut end = line.len().min(MAX_LINE_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = known_key()
        .replace_all(&line[..end], |c: &regex::Captures| format!("{}…", c[0].chars().take(4).collect::<String>()))
        .into_owned();
    out = jwt().replace_all(&out, "eyJ…").into_owned();
    out = re!(r"-----BEGIN .*").replace_all(&out, "-----BEGIN PRIVATE KEY…").into_owned();
    for (pattern, group) in [(assigned_secret(), 2), (url_password(), 1)] {
        while let Some(range) = pattern
            .captures(&out)
            .and_then(|c| c.get(group))
            .filter(|m| !m.as_str().contains('…'))
            .map(|m| m.range())
        {
            out.replace_range(range, "………");
        }
    }
    let out: String = out.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if out.chars().count() > MAX_SNIPPET_CHARS {
        return out.chars().take(MAX_SNIPPET_CHARS).collect::<String>() + "…";
    }
    out
}

// Files that are not programs ----------------------------------------------------------------

fn config_files(path: &str, text: &str) -> Vec<Hit> {
    let lower = path.to_ascii_lowercase();
    let mut hits = Vec::new();
    let mut check = |pattern: &Regex, rule: &'static Rule| {
        for (i, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if code.starts_with("//") || code.starts_with('#') || code.starts_with("--") {
                continue;
            }
            if let Some(m) = pattern.find(line) {
                hits.push(hit(rule, rule.severity, i + 1, line, m.as_str()));
            }
        }
    };
    if lower.ends_with(".rules") {
        check(re!(r"allow\s+[a-z, ]*\b(?:write|create|update|delete)\b[a-z, ]*:\s*if\s+true\b"), &rules::OPEN_DATABASE);
        check(re!(r"allow\s+(?:read|get|list)(?:\s*,\s*(?:read|get|list))*\s*:\s*if\s+true\b"), &rules::READABLE_DATABASE);
    }
    if lower.ends_with("rules.json") {
        check(re!(r#""\.write"\s*:\s*"?true"#), &rules::OPEN_DATABASE);
        check(re!(r#""\.read"\s*:\s*"?true"#), &rules::READABLE_DATABASE);
    }
    if lower.ends_with(".sql") {
        check(re!(r"(?i)\bdisable\s+row\s+level\s+security\b"), &rules::ROW_SECURITY_OFF);
    }
    if [".json", ".yml", ".yaml", ".toml", ".conf"].iter().any(|e| lower.ends_with(e)) {
        check(re!(r#"Access-Control-Allow-Origin["']?\s*[,: ]\s*(?:["']?value["']?\s*:\s*)?["']?\*"#), &rules::OPEN_CORS);
    }
    hits
}

// Programs -----------------------------------------------------------------------------------

fn code(path: &str, text: &str, kind: &FileKind) -> Vec<Hit> {
    let Some(lang) = languages::detect_language(Path::new(path)) else {
        return Vec::new();
    };
    let mut parser = Parser::new();
    if parser.set_language(&lang.ts_language()).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let mut walk = Walk::new(lang, text, kind);
    walk.run(tree.root_node());
    walk.finish()
}

#[derive(Default)]
struct Blank {
    comments: Vec<Range<usize>>,
    strings: Vec<Range<usize>>,
    /// Unit tests inside the program's own files.
    tests: Vec<Range<usize>>,
}

struct Walk<'t> {
    lang: LangId,
    text: &'t str,
    kind: &'t FileKind,
    lines: Vec<&'t str>,
    hits: Vec<Hit>,
    blank: Blank,
    /// Text built from changing parts, by the variable that holds it.
    built: HashMap<String, Vec<Built>>,
    /// Queries built from changing parts that were already reported.
    reported: HashSet<usize>,
    loose_sql: Vec<(usize, usize, String, bool)>,
    run_as_sql: HashSet<String>,
    run_as_command: HashSet<String>,
}

struct Built {
    start: usize,
    line: usize,
    basis: String,
    sql: bool,
    /// Only names of tables, columns and the like change.
    structural: bool,
}

impl<'t> Walk<'t> {
    fn new(lang: LangId, text: &'t str, kind: &'t FileKind) -> Self {
        Self {
            lang,
            text,
            kind,
            lines: text.lines().collect(),
            hits: Vec::new(),
            blank: Blank::default(),
            built: HashMap::new(),
            reported: HashSet::new(),
            loose_sql: Vec::new(),
            run_as_sql: HashSet::new(),
            run_as_command: HashSet::new(),
        }
    }

    fn str(&self, node: Node) -> &'t str {
        self.text.get(node.byte_range()).unwrap_or("")
    }

    fn line_text(&self, line: usize) -> &'t str {
        self.lines.get(line - 1).copied().unwrap_or("")
    }

    fn add(&mut self, rule: &'static Rule, severity: Severity, node: Node) {
        let line = node.start_position().row + 1;
        let snippet = self.line_text(line);
        self.hits.push(hit(rule, severity, line, snippet, self.str(node)));
    }

    /// Serious in the product, less so in the developer's own scripts.
    fn serious(&self, rule: &'static Rule) -> Severity {
        if self.kind.tooling { Severity::ShouldFix } else { rule.severity }
    }

    fn run(&mut self, root: Node<'t>) {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            let kind = node.kind();
            if kind.contains("comment") {
                self.blank.comments.push(node.byte_range());
                continue;
            }
            if self.lang == LangId::Rust && kind == "mod_item" && self.is_test_module(node) {
                self.blank.tests.push(node.byte_range());
                continue;
            }
            if is_string(kind) {
                self.blank.strings.push(node.byte_range());
            }
            self.visit(node);
            for i in (0..node.child_count()).rev() {
                if let Some(child) = node.child(i as u32) {
                    stack.push(child);
                }
            }
        }
    }

    fn is_test_module(&self, node: Node) -> bool {
        let mut prev = node.prev_sibling();
        while let Some(p) = prev.filter(|p| p.kind() == "attribute_item" || p.kind().contains("comment")) {
            if self.str(p).contains("cfg(test)") {
                return true;
            }
            prev = p.prev_sibling();
        }
        false
    }

    fn visit(&mut self, node: Node<'t>) {
        if let Some((callee, args)) = self.call(node) {
            self.visit_call(node, &callee, &args);
        }
        if let Some((name, value)) = self.assignment(node) {
            if let Some(structural) = self.changing(value) {
                let text = self.str(value);
                let built = Built {
                    start: unwrap(value).start_byte(),
                    line: value.start_position().row + 1,
                    basis: text.to_string(),
                    sql: is_sql(text),
                    structural,
                };
                self.built.entry(name.to_string()).or_default().push(built);
            }
            let target = name.rsplit('.').next().unwrap_or(name);
            if matches!(target, "innerHTML" | "outerHTML") && !self.fixed(value) && !cleaned(self.str(value)) {
                self.add(&rules::UNSAFE_HTML, Severity::ShouldFix, node);
            }
        }
        if node.kind() == "jsx_attribute" && self.str(node).starts_with("dangerouslySetInnerHTML") {
            let text = self.str(node);
            if !cleaned(text) && !re!(r#"__html:\s*["'][^"']*["']"#).is_match(text) {
                self.add(&rules::UNSAFE_HTML, Severity::ShouldFix, node);
            }
        }
        // The outermost expression only: its parts are the same finding.
        // sql`...${value}` passes values separately.
        let tagged = node.kind() == "template_string" && node.parent().is_some_and(|p| p.kind() == "call_expression");
        if !tagged
            && !node.parent().is_some_and(|p| is_concat(p.kind()))
            && let Some(structural) = self.changing_here(node)
            && upper_sql(self.str(node))
        {
            let line = node.start_position().row + 1;
            self.loose_sql.push((node.start_byte(), line, self.str(node).to_string(), structural));
        }
    }

    /// The name of what is called and its arguments.
    fn call(&self, node: Node<'t>) -> Option<(String, Vec<Node<'t>>)> {
        let field = |name| node.child_by_field_name(name);
        let callee = match node.kind() {
            "call_expression" | "call" => self.str(field("function")?).to_string(),
            "new_expression" => format!("new {}", self.str(field("constructor")?)),
            "method_invocation" => {
                let name = self.str(field("name")?);
                field("object").map_or(name.to_string(), |o| format!("{}.{name}", self.str(o)))
            }
            _ => return None,
        };
        let args = field("arguments")?;
        // sql`...${value}` passes values separately, which is safe.
        if args.kind() == "template_string" {
            return None;
        }
        let mut cursor = args.walk();
        let args = args.named_children(&mut cursor).filter(|n| !n.kind().contains("comment")).collect();
        Some((callee, args))
    }

    fn assignment(&self, node: Node<'t>) -> Option<(&'t str, Node<'t>)> {
        let (name, value) = match node.kind() {
            "variable_declarator" => ("name", "value"),
            "assignment_expression" | "assignment" | "short_var_declaration" | "assignment_statement" => ("left", "right"),
            "let_declaration" => ("pattern", "value"),
            _ => return None,
        };
        let mut value = node.child_by_field_name(value)?;
        if value.kind() == "expression_list" && value.named_child_count() == 1 {
            value = value.named_child(0)?;
        }
        Some((self.str(node.child_by_field_name(name)?), value))
    }

    fn visit_call(&mut self, node: Node<'t>, callee: &str, args: &[Node<'t>]) {
        let flat: String = callee.split_whitespace().collect::<Vec<_>>().join(" ");
        let last = flat.rsplit(['.', ':']).next().unwrap_or(&flat);
        let last = last.split('<').next().unwrap_or(last);
        let first = args.first().copied();

        if RUNS_SQL.contains(&last) {
            for arg in args {
                if let Some(structural) = self.changing(*arg)
                    && is_sql(self.str(*arg))
                {
                    self.reported.insert(unwrap(*arg).start_byte());
                    if structural {
                        self.add(&rules::SQL_TEXT, Severity::ShouldFix, *arg);
                    } else {
                        self.add(&rules::SQL_INJECTION, self.serious(&rules::SQL_INJECTION), *arg);
                    }
                }
                self.run_as_sql.insert(self.str(unwrap(*arg)).to_string());
            }
        }

        let js = matches!(self.lang, LangId::JavaScript | LangId::TypeScript | LangId::Tsx);
        let python = self.lang == LangId::Python;
        let whole = self.str(node);
        let shell_true = python && re!(r"\bshell\s*=\s*True\b").is_match(whole);
        let shell = match self.lang {
            _ if js => {
                last == "execSync"
                    || (last == "exec" && (flat == "exec" || flat.contains("child_process") || flat.starts_with("cp.")))
            }
            LangId::Python => {
                matches!(flat.as_str(), "os.system" | "os.popen")
                    || (shell_true && (flat.starts_with("subprocess.") || matches!(flat.as_str(), "run" | "Popen" | "call" | "check_output" | "check_call")))
            }
            LangId::Go => {
                last.starts_with("Command")
                    && flat.starts_with("exec.")
                    && args.iter().any(|a| matches!(self.str(*a), "\"-c\"" | "`-c`" | "\"/C\"" | "\"/c\""))
            }
            LangId::Java => last == "exec" && flat.contains("untime"),
            LangId::C | LangId::Cpp => matches!(flat.as_str(), "system" | "popen"),
            _ => false,
        };
        if shell {
            let command = if self.lang == LangId::Go { args.last().copied() } else { first };
            if let Some(command) = command {
                if self.changing(command).is_some() {
                    self.add(&rules::COMMAND_INJECTION, self.serious(&rules::COMMAND_INJECTION), node);
                } else if !self.fixed(command) {
                    let name = self.str(unwrap(command)).to_string();
                    self.run_as_command.insert(name.clone());
                    if shell_true || matches!(self.lang, LangId::C | LangId::Cpp) {
                        self.add(&rules::COMMAND_SHELL, Severity::ShouldFix, node);
                    }
                }
            }
        }

        let runs_code = (js && matches!(flat.as_str(), "eval" | "new Function" | "window.eval" | "globalThis.eval"))
            || (python && matches!(flat.as_str(), "eval" | "exec"));
        if runs_code && args.last().is_some_and(|a| !self.fixed(*a)) {
            // With names of its own, or a compiled file, it is code the program made itself.
            let own = python
                && (args.len() > 1 || self.str(args[0]).starts_with("compile("))
                && !whole.contains("__builtins__")
                && !from_outside(whole);
            let severity = if own { Severity::ShouldFix } else { self.serious(&rules::CODE_EVAL) };
            self.add(&rules::CODE_EVAL, severity, node);
        }
        if js && matches!(flat.as_str(), "document.write" | "document.writeln") && first.is_some_and(|a| !self.fixed(a)) {
            self.add(&rules::UNSAFE_HTML, Severity::ShouldFix, node);
        }
        if js && last == "insertAdjacentHTML" && args.get(1).is_some_and(|a| !self.fixed(*a) && !cleaned(self.str(*a))) {
            self.add(&rules::UNSAFE_HTML, Severity::ShouldFix, node);
        }
        if python {
            let unsafe_yaml = flat == "yaml.load" && !whole.contains("SafeLoader");
            if unsafe_yaml || matches!(flat.as_str(), "pickle.load" | "pickle.loads" | "cPickle.loads" | "dill.loads" | "marshal.loads") {
                self.add(&rules::UNSAFE_LOAD, Severity::ShouldFix, node);
            }
        }
        if matches!(self.lang, LangId::C | LangId::Cpp) && flat == "gets" {
            self.add(&rules::UNSAFE_C, Severity::MustFix, node);
        }
        self.visit_hash(node, &flat, args);
    }

    /// `md5(password)`, `hashlib.sha256(password.encode())`, `createHash("sha256").update(password)`.
    fn visit_hash(&mut self, node: Node<'t>, callee: &str, args: &[Node<'t>]) {
        let fast = re!(r"(?i)(?:^|[.:_])(?:md5|sha1|sha224|sha256|sha384|sha512|sum256|sum512)(?:[.:](?:new|digest|sum|hexdigest))?$").is_match(callee)
            || re!(r#"(?i)createHash\(\s*["'](?:md5|sha-?\d+)["']\s*\)\.update$"#).is_match(callee);
        let password = |a: &Node| re!(r"(?i)\b\w*(?:password|passwd|passphrase|pwd)\b").is_match(self.str(*a));
        if fast && args.iter().any(password) {
            self.add(&rules::WEAK_PASSWORD_HASH, self.serious(&rules::WEAK_PASSWORD_HASH), node);
        }
    }

    /// The text is written out in the code, so nobody can change it.
    fn fixed(&self, node: Node) -> bool {
        let node = unwrap(node);
        let kind = node.kind();
        if is_string(kind) || is_concat(kind) {
            return self.parts(node).is_some_and(|parts| parts.iter().all(|p| constant(p)));
        }
        kind.contains("literal") || matches!(kind, "number" | "null" | "none" | "true" | "false")
    }

    /// Text put together from parts that can change. `Some(true)` if, read as a query, only names
    /// of tables, columns or finished pieces of it change, `None` if nothing does.
    fn changing(&self, node: Node<'t>) -> Option<bool> {
        self.changing_here(unwrap(node))
    }

    fn changing_here(&self, node: Node<'t>) -> Option<bool> {
        let parts: Vec<String> =
            self.parts(node)?.into_iter().filter(|p| !constant(p) && !harmless(p)).collect();
        if parts.is_empty() {
            return None;
        }
        Some(!parts.iter().any(|p| from_outside(p)) && !changes_value(self.str(node)))
    }

    /// The parts of a text that are not written out, or `None` if `node` does not build a text.
    fn parts(&self, node: Node) -> Option<Vec<String>> {
        let text = self.str(node);
        match node.kind() {
            "template_string" | "string" | "concatenated_string" | "string_literal" | "interpreted_string_literal"
            | "raw_string_literal" => {
                let mut parts = Vec::new();
                let mut stack = vec![node];
                while let Some(n) = stack.pop() {
                    if matches!(n.kind(), "template_substitution" | "interpolation") {
                        let inner = self.str(n).trim_start_matches('$');
                        parts.push(inner.trim_matches(['{', '}']).trim().to_string());
                        continue;
                    }
                    stack.extend((0..n.child_count()).filter_map(|i| n.child(i as u32)));
                }
                Some(parts)
            }
            "binary_expression" | "binary_operator" => {
                let op = node.child_by_field_name("operator").map(|o| self.str(o)).unwrap_or("");
                if op != "+" && !(op == "%" && self.lang == LangId::Python) {
                    return None;
                }
                let (left, right) = (node.child_by_field_name("left")?, node.child_by_field_name("right")?);
                let (l, r) = (self.parts(unwrap(left)), self.parts(unwrap(right)));
                if l.is_none() && r.is_none() {
                    return None;
                }
                let side = |parts: Option<Vec<String>>, n: Node| parts.unwrap_or_else(|| vec![self.str(n).to_string()]);
                Some([side(l, left), side(r, right)].concat())
            }
            "call" | "call_expression" | "method_invocation" => {
                let (callee, args) = self.call_text(node)?;
                let skip = match callee.as_str() {
                    "fmt.Sprintf" | "String.format" => 1,
                    c if self.lang == LangId::Python && c.ends_with(".format") && c.starts_with(['"', '\'']) => 0,
                    _ => return None,
                };
                Some(args.into_iter().skip(skip).collect())
            }
            "macro_invocation" if text.starts_with("format!") => {
                let mut parts: Vec<String> = re!(r"\{([A-Za-z_][\w.]*)(?::[^}]*)?\}")
                    .captures_iter(text)
                    .map(|c| c[1].to_string())
                    .collect();
                if re!(r"\{(?::[^}]*)?\}").is_match(text) {
                    let args = text.rsplit_once('"').map_or("", |(_, rest)| rest);
                    let args = args.trim_end_matches([')', ']', '}']);
                    parts.extend(args.split(',').map(str::trim).filter(|a| !a.is_empty()).map(String::from));
                }
                Some(parts)
            }
            _ => None,
        }
    }

    fn call_text(&self, node: Node) -> Option<(String, Vec<String>)> {
        let args = node.child_by_field_name("arguments")?;
        let callee = match node.child_by_field_name("function") {
            Some(f) => self.str(f).to_string(),
            None => {
                let name = self.str(node.child_by_field_name("name")?);
                node.child_by_field_name("object").map_or(name.to_string(), |o| format!("{}.{name}", self.str(o)))
            }
        };
        let mut cursor = args.walk();
        Some((callee, args.named_children(&mut cursor).map(|a| self.str(a).to_string()).collect()))
    }

    fn finish(mut self) -> Vec<Hit> {
        let mut found = Vec::new();
        for (name, all) in &self.built {
            for b in all {
                let (rule, severity) = if b.sql && self.run_as_sql.contains(name) && !b.structural {
                    (&rules::SQL_INJECTION, self.serious(&rules::SQL_INJECTION))
                } else if self.run_as_command.contains(name) {
                    (&rules::COMMAND_INJECTION, self.serious(&rules::COMMAND_INJECTION))
                } else {
                    continue;
                };
                if self.reported.insert(b.start) {
                    found.push(hit(rule, severity, b.line, self.line_text(b.line), &b.basis));
                }
            }
        }
        for (start, line, basis, _) in std::mem::take(&mut self.loose_sql) {
            if self.reported.insert(start) {
                found.push(hit(&rules::SQL_TEXT, Severity::ShouldFix, line, self.line_text(line), &basis));
            }
        }
        self.hits.extend(found);
        let lines = self.line_rules();
        self.hits.extend(lines);
        let tests = &self.blank.tests;
        if !tests.is_empty() {
            let starts = line_starts(self.text);
            self.hits.retain(|h| {
                let at = starts.get(h.line - 1).copied().unwrap_or(0);
                !tests.iter().any(|t| t.contains(&at))
            });
        }
        self.hits
    }

    /// Settings that are easiest to recognize as one line of text.
    fn line_rules(&self) -> Vec<Hit> {
        let code = blanked(self.text, &[&self.blank.comments, &self.blank.tests]);
        let bare = blanked(&code, &[&self.blank.strings]);
        let raw: Vec<&str> = self.text.lines().collect();
        let mut hits = Vec::new();
        for (i, (code, bare)) in code.lines().zip(bare.lines()).enumerate() {
            let shown = raw.get(i).copied().unwrap_or("");
            let mut add = |rule: &'static Rule| {
                let severity = if self.kind.tooling { Severity::ShouldFix } else { rule.severity };
                hits.push(hit(rule, severity, i + 1, shown, shown));
            };
            if re!(r"\bverify=False\b|\.verify\s*=\s*False\b|\brejectUnauthorized\s*:\s*false\b|\bInsecureSkipVerify\s*:\s*true\b|\bdanger_accept_invalid_(?:certs|hostnames)\(\s*true|\b_create_unverified_context\b").is_match(bare)
                || re!(r#"NODE_TLS_REJECT_UNAUTHORIZED["'\]]*\s*=\s*["']?0"#).is_match(code)
            {
                add(&rules::TLS_OFF);
            }
            if self.lang == LangId::Bash {
                if re!(r"\bcurl\b[^|;&]*\s(?:-[a-zA-Z]*k[a-zA-Z]*|--insecure)\b|\bwget\b[^|;&]*--no-check-certificate").is_match(bare) {
                    hits.push(hit(&rules::TLS_OFF, Severity::ShouldFix, i + 1, shown, shown));
                }
                if re!(r"\bchmod\s+(?:-R\s+)?0?777\b").is_match(bare) {
                    hits.push(hit(&rules::OPEN_PERMISSIONS, Severity::ShouldFix, i + 1, shown, shown));
                }
                continue;
            }
            if re!(r#"verify_signature["']?\s*[:=]\s*(?:False|false)|\balgorithms?["']?\s*[:=]\s*\[?\s*["']none["']"#).is_match(code) {
                add(&rules::TOKEN_UNCHECKED);
            }
            if re!(r"\bMath\.random\(|\brandom\.(?:random|randint|randrange|choices?|getrandbits)\(|\brand\.(?:Int|Intn|Int63)\(").is_match(bare)
                && re!(r"(?i)token|secret|session_?id|password|passcode|\botp|api_?key|reset_?code|invite_?code").is_match(bare)
            {
                add(&rules::WEAK_RANDOM);
            }
            if re!(r#"\bcors\(\s*\)|\borigin\s*:\s*["']\*["']|Access-Control-Allow-Origin["']\s*[,:\]]\s*=?\s*["']\*|\ballow_origins\s*=\s*\[\s*["']\*|\bCORS\(\s*app\s*\)|\bCORS_(?:ALLOW_ALL_ORIGINS|ORIGIN_ALLOW_ALL)\s*=\s*True|\bAllowAllOrigins\s*:\s*true|CorsLayer::(?:permissive|very_permissive)\("#).is_match(code) {
                add(&rules::OPEN_CORS);
            }
            if re!(r"\.run\([^)]*\bdebug\s*=\s*True\b|^DEBUG\s*=\s*True\b").is_match(bare) {
                add(&rules::DEBUG_ON);
            }
            if re!(r"\bhttp_?[oO]nly\s*[:=]\s*[fF]alse\b").is_match(bare)
                || (re!(r"\bsecure\s*[:=]\s*[fF]alse\b").is_match(bare) && re!(r"(?i)cookie|session|samesite|httponly").is_match(&nearby(&raw, i)))
            {
                // The default of a function that sets cookies is not a cookie.
                if raw[i.saturating_sub(14)..=i].iter().any(|l| re!(r"\bdef \w*cookie").is_match(l)) {
                    continue;
                }
                add(&rules::COOKIE_OPEN);
            }
        }
        hits
    }
}

fn nearby(lines: &[&str], i: usize) -> String {
    lines[i.saturating_sub(5)..(i + 4).min(lines.len())].join("\n")
}

/// Functions that send their text to a database.
const RUNS_SQL: &[&str] = &[
    "query", "execute", "executemany", "executescript", "execute_batch", "exec", "raw", "prepare", "query_row",
    "query_map", "query_as", "query_scalar", "queryRawUnsafe", "$queryRawUnsafe", "$executeRawUnsafe", "Query",
    "QueryRow", "QueryContext", "QueryRowContext", "Exec", "ExecContext", "Raw", "executeQuery", "executeUpdate",
    "createQuery", "createNativeQuery", "createStatement", "prepareStatement", "queryForObject", "queryForList",
    "all", "get", "run", "each", "text", "read_sql", "read_sql_query", "fetch", "fetchrow", "fetchval", "unsafe",
];

fn is_string(kind: &str) -> bool {
    matches!(
        kind,
        "string" | "template_string" | "string_literal" | "raw_string_literal" | "interpreted_string_literal"
            | "concatenated_string" | "char_literal" | "raw_string"
    )
}

fn is_concat(kind: &str) -> bool {
    matches!(kind, "binary_expression" | "binary_operator" | "concatenated_string")
}

/// Look through `(x)`, `&x`, `await x` and `x as T`.
fn unwrap(mut node: Node) -> Node {
    while matches!(
        node.kind(),
        "parenthesized_expression" | "reference_expression" | "unary_expression" | "await_expression" | "as_expression"
            | "non_null_expression" | "expression_list"
    ) {
        let Some(inner) = node.child_by_field_name("value").or_else(|| node.named_child(0)) else { break };
        node = inner;
    }
    node
}

fn is_sql(text: &str) -> bool {
    re!(r"(?is)\bselect\b.+\bfrom\b|\binsert\s+(?:or\s+\w+\s+)?into\b|\bupdate\b.+\bset\b|\bdelete\s+from\b|\bdrop\s+(?:table|database)\b|\balter\s+table\b").is_match(text)
}

/// Queries outside a database call must look like one, not like a sentence.
fn upper_sql(text: &str) -> bool {
    re!(r"(?s)\bSELECT\b.+\bFROM\b|\bINSERT\s+(?:OR\s+\w+\s+)?INTO\b|\bUPDATE\b.+\bSET\b|\bDELETE\s+FROM\b").is_match(text)
}

/// Written-out values, and names in capitals, which are constants by convention.
fn constant(part: &str) -> bool {
    let part = part.trim().trim_start_matches(['&', '*']);
    re!(r#"^(?:[A-Za-z_]\w*(?:::|\.))*[A-Z][A-Z0-9_]*$|^-?\d[\d_.]*$|^"[^"$]*"$|^'[^'$]*'$|^$"#).is_match(part)
}

/// Placeholders put in by the program (`ids.map(() => "?").join(",")`) and numbers.
fn harmless(part: &str) -> bool {
    re!(r#"["'`]\s*[?,]+\s*["'`]|(?i)placeholder|\bparseInt\(|\bNumber\(|\bint\(|\.len\(\)|\.length$|\$\$?\{?i\b|\bescape_?(?:id|identifier|literal)?\("#).is_match(part)
}

/// Read straight from a request, so not even a table name is safe.
fn from_outside(part: &str) -> bool {
    re!(r"(?i)\b(?:req|request|params|query_params|argv|ctx|form|event)\b\s*(?:\.|\[)").is_match(part)
}

/// Whether a changing part of the query `text` stands where a value belongs, such as after `=`.
/// Those come from people. What stands after FROM or ORDER BY is usually chosen by the program.
fn changes_value(text: &str) -> bool {
    // "%%s" is a query parameter in a text that is itself filled in with "%".
    let text = text.replace("%%", "");
    let value = re!(concat!(
        r"(?i)(?:[=<>]|\b(?:like|ilike|in|values|limit|offset|between)\b\s*\(?|\bvalues\s*\([^)]*,)\s*",
        r#"(?:["'`\\%_(]|\bconcat\b)*\s*"#,
        r#"(?:\+\s*([\w.$&*()\[\]"'-]+)|\$\{([^}]*)\}|\{([^{}]*)\}|%(?:s|d|v|\(\w+\)s))(\.\w)?"#
    ));
    value.captures_iter(&text).any(|c| {
        // `= {alias}.id` is a column.
        let part = (1..=3).find_map(|i| c.get(i)).map_or("", |m| m.as_str());
        c.get(4).is_none() && !(structural(part) || constant_name(part) || harmless(part))
    })
}

fn constant_name(part: &str) -> bool {
    !part.trim().is_empty() && constant(part)
}

fn structural(part: &str) -> bool {
    let name = part.trim().trim_start_matches(['&', '*']).rsplit(['.', ':']).next().unwrap_or(part);
    re!(r"(?i)^\w*(?:tables?|columns?|cols?|schema|clauses?|where|conditions?|order_?by|sql|joins?|returning|placeholders?|values|vals|marks|qmarks|quer(?:y|ies)|subquer(?:y|ies)|select|exprs?|expressions?|alias(?:es)?)(?:_?names?|_?list)?$").is_match(name)
}

fn cleaned(text: &str) -> bool {
    re!(r"(?i)sanitiz|purify|escape|JSON\.stringify").is_match(text)
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect()
}

/// `text` with the ranges replaced by spaces, keeping every line where it is.
fn blanked(text: &str, ranges: &[&Vec<Range<usize>>]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for range in ranges.iter().flat_map(|r| r.iter()) {
        for b in &mut bytes[range.start.min(text.len())..range.end.min(text.len())] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}
