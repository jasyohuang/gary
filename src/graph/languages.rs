use std::collections::HashMap;
use std::path::Path;

use tree_sitter::{Language, Query};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LangId {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
    Java,
    C,
    Cpp,
    Bash,
}

impl LangId {
    pub fn as_str(&self) -> &'static str {
        match self {
            LangId::Rust => "rust",
            LangId::TypeScript => "typescript",
            LangId::Tsx => "tsx",
            LangId::JavaScript => "javascript",
            LangId::Python => "python",
            LangId::Go => "go",
            LangId::Java => "java",
            LangId::C => "c",
            LangId::Cpp => "cpp",
            LangId::Bash => "bash",
        }
    }

    pub fn ts_language(&self) -> Language {
        match self {
            LangId::Rust => tree_sitter_rust::LANGUAGE.into(),
            LangId::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            LangId::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            LangId::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            LangId::Python => tree_sitter_python::LANGUAGE.into(),
            LangId::Go => tree_sitter_go::LANGUAGE.into(),
            LangId::Java => tree_sitter_java::LANGUAGE.into(),
            LangId::C => tree_sitter_c::LANGUAGE.into(),
            LangId::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            LangId::Bash => tree_sitter_bash::LANGUAGE.into(),
        }
    }

    pub fn tags_query_src(&self) -> Option<String> {
        match self {
            LangId::Rust => Some(tree_sitter_rust::TAGS_QUERY.to_string()),
            LangId::TypeScript | LangId::Tsx => Some(format!(
                "{}\n{}",
                tree_sitter_javascript::TAGS_QUERY,
                tree_sitter_typescript::TAGS_QUERY
            )),
            LangId::JavaScript => Some(tree_sitter_javascript::TAGS_QUERY.to_string()),
            LangId::Python => Some(tree_sitter_python::TAGS_QUERY.to_string()),
            LangId::Go => Some(tree_sitter_go::TAGS_QUERY.to_string()),
            LangId::Java => Some(tree_sitter_java::TAGS_QUERY.to_string()),
            LangId::C => Some(tree_sitter_c::TAGS_QUERY.to_string()),
            LangId::Cpp => Some(tree_sitter_cpp::TAGS_QUERY.to_string()),
            LangId::Bash => None,
        }
    }

    pub fn extra_query_src(&self) -> Option<&'static str> {
        match self {
            LangId::Rust => Some(RUST_EXTRA_QUERY),
            LangId::C => Some(C_EXTRA_QUERY),
            LangId::Cpp => Some(CPP_EXTRA_QUERY),
            LangId::Bash => Some(BASH_EXTRA_QUERY),
            _ => None,
        }
    }

    pub fn import_query_src(&self) -> &'static str {
        match self {
            LangId::Rust => RUST_IMPORT_QUERY,
            LangId::TypeScript | LangId::Tsx | LangId::JavaScript => JS_TS_IMPORT_QUERY,
            LangId::Python => PYTHON_IMPORT_QUERY,
            LangId::Go => GO_IMPORT_QUERY,
            LangId::Java => JAVA_IMPORT_QUERY,
            LangId::C | LangId::Cpp => C_IMPORT_QUERY,
            LangId::Bash => BASH_IMPORT_QUERY,
        }
    }
}

pub struct CompiledLanguage {
    pub id: LangId,
    pub language: Language,
    pub tags_query: Option<Query>,
    pub extra_query: Option<Query>,
    pub import_query: Query,
}

impl CompiledLanguage {
    pub fn compile(id: LangId) -> anyhow::Result<Self> {
        let language = id.ts_language();
        let tags_query = if let Some(src) = id.tags_query_src() {
            match Query::new(&language, &src) {
                Ok(q) => Some(q),
                Err(e) => {
                    if matches!(id, LangId::TypeScript | LangId::Tsx) {
                        let fallback = format!(
                            "{TS_FALLBACK_JS_TAGS_QUERY}\n{}",
                            tree_sitter_typescript::TAGS_QUERY
                        );
                        Some(Query::new(&language, &fallback)?)
                    } else {
                        return Err(e.into());
                    }
                }
            }
        } else {
            None
        };
        let extra_query = match id.extra_query_src() {
            Some(src) => Some(Query::new(&language, src)?),
            None => None,
        };
        let import_query = Query::new(&language, id.import_query_src())?;
        Ok(Self {
            id,
            language,
            tags_query,
            extra_query,
            import_query,
        })
    }
}

pub fn compile_all() -> anyhow::Result<HashMap<LangId, CompiledLanguage>> {
    let mut map = HashMap::new();
    for &id in ALL_LANGUAGES {
        map.insert(id, CompiledLanguage::compile(id)?);
    }
    Ok(map)
}

/// Map a file path's extension to a supported `LangId`.
pub fn detect_language(path: &Path) -> Option<LangId> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "rs" => Some(LangId::Rust),
        "ts" => Some(LangId::TypeScript),
        "tsx" => Some(LangId::Tsx),
        "js" | "jsx" | "mjs" | "cjs" => Some(LangId::JavaScript),
        "py" => Some(LangId::Python),
        "go" => Some(LangId::Go),
        "java" => Some(LangId::Java),
        "c" | "h" => Some(LangId::C),
        "cc" | "cpp" | "hpp" | "cxx" => Some(LangId::Cpp),
        "sh" | "bash" => Some(LangId::Bash),
        _ => None,
    }
}

pub const ALL_LANGUAGES: &[LangId] = &[
    LangId::Rust,
    LangId::TypeScript,
    LangId::Tsx,
    LangId::JavaScript,
    LangId::Python,
    LangId::Go,
    LangId::Java,
    LangId::C,
    LangId::Cpp,
    LangId::Bash,
];

const TS_FALLBACK_JS_TAGS_QUERY: &str = r#"
(function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (type_identifier) @name) @definition.class
(method_definition name: (property_identifier) @name) @definition.method
(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)]) @definition.function)
(call_expression
  function: [
    (identifier) @name
    (member_expression property: (property_identifier) @name)
  ]) @reference.call
"#;

const RUST_EXTRA_QUERY: &str = r#"
(call_expression
  function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
    (scoped_identifier name: (identifier) @name)
  ]) @reference.call
(macro_invocation
  macro: (identifier) @name) @reference.call
"#;

const C_EXTRA_QUERY: &str = r#"
(call_expression
  function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
  ]) @reference.call
"#;

const CPP_EXTRA_QUERY: &str = r#"
(call_expression
  function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
    (qualified_identifier name: (identifier) @name)
  ]) @reference.call
"#;

const BASH_EXTRA_QUERY: &str = r#"
(function_definition name: (word) @name) @definition.function
(command name: (command_name (word) @name)) @reference.call
"#;

const RUST_IMPORT_QUERY: &str = r#"
(use_declaration argument: (_) @import)
(mod_item name: (identifier) @import !body)
"#;

const JS_TS_IMPORT_QUERY: &str = r#"
(import_statement source: (string (string_fragment) @import))
(call_expression
  function: (identifier) @_req
  arguments: (arguments (string (string_fragment) @import))
  (#eq? @_req "require"))
"#;

const PYTHON_IMPORT_QUERY: &str = r#"
(import_statement name: (dotted_name) @import)
(import_statement name: (aliased_import name: (dotted_name) @import))
(import_from_statement module_name: [(dotted_name) (relative_import)] @import)
"#;

const GO_IMPORT_QUERY: &str = r#"
(import_spec path: (interpreted_string_literal) @import)
"#;

const JAVA_IMPORT_QUERY: &str = r#"
(import_declaration (scoped_identifier) @import)
"#;

const C_IMPORT_QUERY: &str = r#"
(preproc_include path: [(string_literal) (system_lib_string)] @import)
"#;

const BASH_IMPORT_QUERY: &str = r#"
(command
  name: (command_name (word) @_cmd)
  argument: (word) @import
  (#any-of? @_cmd "source" "."))
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_language_queries_compile() {
        let compiled = compile_all().expect("all language queries must compile");
        assert_eq!(compiled.len(), ALL_LANGUAGES.len());
    }
}
