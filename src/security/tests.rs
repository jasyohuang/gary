use super::rules::Severity::{MustFix, ShouldFix};
use super::scan::{scan_file, scan_secrets};

/// Put together here, so that no text in this file looks like a key.
fn key() -> String {
    format!("glpat-{}", "Ab3dEf7hIj9kLm2nOp4q")
}

fn found(path: &str, text: &str) -> Vec<(&'static str, super::Severity)> {
    scan_file(path, text.as_bytes()).iter().map(|h| (h.rule.id, h.severity)).collect()
}

/// Every line is one file and must give exactly this rule.
#[track_caller]
fn finds(path: &str, rule: &super::rules::Rule, severity: super::Severity, codes: &[&str]) {
    for code in codes {
        assert_eq!(found(path, code), [(rule.id, severity)], "{path}: {code}");
    }
}

#[track_caller]
fn quiet(path: &str, codes: &[&str]) {
    for code in codes {
        assert_eq!(found(path, code), [], "{path}: {code}");
    }
}

#[test]
fn keys_are_found_and_never_shown() {
    let code = format!("token = \"{}\"\n", key());
    for path in ["app.py", "README.md", "tests/test_app.py", "notes"] {
        let hits = scan_file(path, code.as_bytes());
        assert_eq!(hits.len(), 1, "{path}");
        assert_eq!(hits[0].severity, MustFix);
        assert!(!hits[0].snippet.contains("Ab3dEf7h"), "{}", hits[0].snippet);
    }
    let long = format!("password = \"{}\"", "k9Qz".to_string() + "7mXw2pLr8vTn4sBd6yHf");
    let hits = scan_file("app.py", long.as_bytes());
    assert_eq!((hits[0].rule.id, hits[0].severity), (super::rules::SECRET_VALUE.id, MustFix));
    assert!(!hits[0].snippet.contains("7mXw2p"), "{}", hits[0].snippet);
}

#[test]
fn private_keys_need_a_key() {
    let head = format!("-----BEGIN {} KEY-----", "RSA PRIVATE");
    let body = "MIIEowIBAAKCAQEAx9Vb3kq7Ty2LmNp8RsWd4FgHjK6QzXc1Uv5Ae0Io3Pl7Bn9";
    assert_eq!(found("k.pem", &format!("{head}\n{body}\n")).len(), 1);
    quiet("a.py", &[&format!("if text.startswith(\"{head}\"):\n    pass\n")]);
}

#[test]
fn names_and_placeholders_are_not_secrets() {
    quiet("app.ts", &[
        "const token = process.env.API_TOKEN;",
        "const API_KEY = 'your-api-key-1234567';",
        "const tokenKey = 'cache_tokens_above_1hr';",
        "const passwordLabel = 'password_field_2';",
        "const tokenUrl = 'https://auth.test/v2/token1';",
        "const secret = '${SECRET_1234567}';",
        "const url = 'postgres://postgres:postgres@localhost:5432/app1';",
    ]);
    quiet(".env.example", &["API_KEY=\nDB_PASSWORD=changeme\n"]);
}

#[test]
fn env_files() {
    let hits = scan_secrets("web/.env.local", b"PORT=3000\nDB_PASSWORD=hunter22\n");
    assert_eq!((hits[0].rule.id, hits[0].line), (super::rules::ENV_FILE.id, 2));
    assert!(!hits[0].snippet.contains("hunter"));
    quiet(".env", &["PORT=3000\nNODE_ENV=production\n"]);
}

#[test]
fn text_built_into_queries() {
    use super::rules::{SQL_INJECTION, SQL_TEXT};
    finds("a.py", &SQL_INJECTION, MustFix, &[
        "cur.execute(f\"SELECT * FROM users WHERE name = '{name}'\")",
        "cur.execute(\"SELECT * FROM users WHERE id = %s\" % uid)",
        "q = \"SELECT * FROM users WHERE id = \" + uid\ncur.execute(q)",
        "cur.execute(f\"SELECT * FROM t ORDER BY {request.args['order_by']}\")",
        "cur.execute(\"SELECT * FROM users WHERE name LIKE '%\" + q + \"%'\")",
        "cur.execute(\"INSERT INTO users (a, b) VALUES ('%s', '%s')\" % (a, b))",
        "cur.execute(\"SELECT * FROM users WHERE id = {}\".format(uid))",
    ]);
    finds("a.ts", &SQL_INJECTION, MustFix, &["db.query(`SELECT * FROM users WHERE id = ${req.params.id}`);"]);
    finds("a.go", &SQL_INJECTION, MustFix, &["package a\nfunc f() { db.Query(\"SELECT * FROM users WHERE id = \" + id) }"]);
    finds("A.java", &SQL_INJECTION, MustFix, &["class A { void f() { st.executeQuery(\"SELECT * FROM users WHERE id = \" + id); } }"]);
    finds("a.rs", &SQL_INJECTION, MustFix, &["fn f() { conn.execute(&format!(\"DELETE FROM users WHERE id = {id}\"), []); }"]);
    finds("a.py", &SQL_TEXT, ShouldFix, &[
        "cur.execute(f\"SELECT * FROM {table}\")",
        "cur.execute(\"DELETE FROM %s WHERE %s < %%s\" % (t, c), [now])",
        "sql = f\"SELECT * FROM users WHERE {where} LIMIT 10\"",
    ]);
    finds("a.ts", &SQL_TEXT, ShouldFix, &["db.query(`SELECT * FROM a JOIN b ON a.id = ${alias}.id`, []);"]);
    quiet("a.py", &[
        "cur.execute(\"SELECT * FROM users WHERE id = %s\", (uid,))",
        "cur.execute(\"SELECT * \" + \"FROM users\")",
        "print(f\"Select {n} files from the list\")",
    ]);
    quiet("a.ts", &["sql`SELECT * FROM users WHERE id = ${id}`;", "log(`updated ${n} rows in set`);"]);
    quiet("tests/test_a.py", &["cur.execute(f\"SELECT * FROM users WHERE id = {uid}\")"]);
}

#[test]
fn text_built_into_commands() {
    use super::rules::{CODE_EVAL, COMMAND_INJECTION};
    finds("a.py", &COMMAND_INJECTION, MustFix, &[
        "os.system(\"ping \" + host)",
        "subprocess.run(f\"ping {host}\", shell=True)",
    ]);
    finds("a.js", &COMMAND_INJECTION, MustFix, &["exec(`ping ${host}`);", "child_process.execSync('ping ' + host);"]);
    finds("scripts/a.js", &COMMAND_INJECTION, ShouldFix, &["exec(`ping ${host}`);"]);
    finds("a.js", &CODE_EVAL, MustFix, &["eval(req.body.code);"]);
    quiet("a.py", &["subprocess.run([\"ping\", host])", "os.system(\"clear\")", "model.eval()"]);
    quiet("a.js", &["pattern.exec(`a ${b}`);", "execFile('ping', [host]);"]);
}

#[test]
fn risky_code_and_settings() {
    use super::rules::*;
    finds("a.tsx", &UNSAFE_HTML, ShouldFix, &["const a = <div dangerouslySetInnerHTML={{ __html: comment }} />;"]);
    quiet("a.tsx", &["const a = <div dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(comment) }} />;"]);
    finds("a.js", &UNSAFE_HTML, ShouldFix, &["el.innerHTML = comment;"]);
    quiet("a.js", &["el.innerHTML = '';", "el.textContent = comment;"]);
    finds("a.py", &UNSAFE_LOAD, ShouldFix, &["yaml.load(text)"]);
    quiet("a.py", &["yaml.load(text, Loader=yaml.SafeLoader)"]);
    finds("a.py", &WEAK_PASSWORD_HASH, WEAK_PASSWORD_HASH.severity, &["h = hashlib.sha256(password.encode())"]);
    finds("a.py", &TLS_OFF, TLS_OFF.severity, &["requests.get(url, verify=False)"]);
    finds("firestore.rules", &OPEN_DATABASE, OPEN_DATABASE.severity, &["allow read, write: if true;"]);
    quiet("firestore.rules", &["allow read, write: if request.auth != null;"]);
    quiet("a.py", &["# requests.get(url, verify=False)"]);
}

#[test]
fn moved_code_is_not_new() {
    let code = |pad: &str| format!("{pad}cur.execute(f\"DELETE FROM users WHERE id = {{uid}}\")\n");
    let files = |path: &str, text: &str| vec![(path.to_string(), scan_file(path, text.as_bytes()))];
    let old = files("a.py", &code(""));
    assert!(super::added(&old, &files("a.py", &code("import os\n\n"))).is_empty());
    assert!(super::added(&old, &files("b.py", &code(""))).is_empty());
    let twice = super::added(&old, &files("a.py", &(code("") + &code(""))));
    assert_eq!(twice.len(), 1);
    // A second equal line is another problem.
    let both = super::findings_of("a.py", &scan_file("a.py", (code("") + &code("")).as_bytes()));
    assert_ne!(both[0].finding_id, both[1].finding_id);
}
