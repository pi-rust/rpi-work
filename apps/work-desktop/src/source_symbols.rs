//! Tree-sitter discovers definitions from the current buffer without running project code.

use gpui_component::input::Position;
use tree_sitter_tags::{TagsConfiguration, TagsContext};

pub(super) fn language(path: &str) -> &'static str {
    work_viewmodel::source_language::from_path(path).unwrap_or("text")
}

macro_rules! grammars {
    ($($name:literal => ($grammar:path, $query:expr)),* $(,)?) => {
        pub(super) fn navigable(language: &str) -> bool {
            matches!(language, $($name)|*)
        }

        fn configs(language: &str) -> [Option<&'static TagsConfiguration>; 2] {
            match language {
                $($name => {
                    static FUNCTIONS: std::sync::OnceLock<Option<TagsConfiguration>> = std::sync::OnceLock::new();
                    static VARIABLES: std::sync::OnceLock<Option<TagsConfiguration>> = std::sync::OnceLock::new();
                    [
                        FUNCTIONS.get_or_init(|| TagsConfiguration::new($grammar.into(), $query, "").ok()).as_ref(),
                        VARIABLES.get_or_init(|| TagsConfiguration::new($grammar.into(), variables(language), "").ok()).as_ref(),
                    ]
                }),*
                _ => [None, None],
            }
        }
    };
}

// The upstream C# query includes an @module capture that Tree-sitter Tags rejects.
const CSHARP_TAGS: &str = "
    (method_declaration name: (identifier) @name) @definition.method
    (local_function_statement name: (identifier) @name) @definition.function
    (constructor_declaration name: (identifier) @name) @definition.constructor
";

// TypeScript's upstream query covers signatures. The JavaScript query covers bodies.
fn typescript_tags() -> String {
    [
        tree_sitter_javascript::TAGS_QUERY,
        tree_sitter_typescript::TAGS_QUERY,
    ]
    .join("\n")
}

grammars! {
    "rust" => (tree_sitter_rust::LANGUAGE, tree_sitter_rust::TAGS_QUERY),
    "javascript" => (tree_sitter_javascript::LANGUAGE, tree_sitter_javascript::TAGS_QUERY),
    "typescript" => (tree_sitter_typescript::LANGUAGE_TYPESCRIPT, &typescript_tags()),
    "tsx" => (tree_sitter_typescript::LANGUAGE_TSX, &typescript_tags()),
    "python" => (tree_sitter_python::LANGUAGE, tree_sitter_python::TAGS_QUERY),
    "go" => (tree_sitter_go::LANGUAGE, tree_sitter_go::TAGS_QUERY),
    "java" => (tree_sitter_java::LANGUAGE, tree_sitter_java::TAGS_QUERY),
    "c" => (tree_sitter_c::LANGUAGE, tree_sitter_c::TAGS_QUERY),
    "cpp" => (tree_sitter_cpp::LANGUAGE, tree_sitter_cpp::TAGS_QUERY),
    "csharp" => (tree_sitter_c_sharp::LANGUAGE, CSHARP_TAGS),
    "swift" => (tree_sitter_swift::LANGUAGE, tree_sitter_swift::TAGS_QUERY),
    "ruby" => (tree_sitter_ruby::LANGUAGE, tree_sitter_ruby::TAGS_QUERY),
    "elixir" => (tree_sitter_elixir::LANGUAGE, tree_sitter_elixir::TAGS_QUERY),
}

fn variables(language: &str) -> &'static str {
    match language {
        "rust" => {
            "
            (let_declaration pattern: (identifier) @name) @definition.variable
            (let_declaration pattern: (tuple_pattern (identifier) @name)) @definition.variable
            (const_item name: (identifier) @name) @definition.variable
            (static_item name: (identifier) @name) @definition.variable"
        }
        "javascript" | "typescript" | "tsx" | "java" | "csharp" => {
            "(variable_declarator name: (identifier) @name) @definition.variable"
        }
        "python" => {
            "
            (assignment left: (identifier) @name) @definition.variable
            (named_expression name: (identifier) @name) @definition.variable"
        }
        "go" => {
            "
            (var_spec name: (identifier) @name) @definition.variable
            (const_spec name: (identifier) @name) @definition.variable
            (short_var_declaration left: (expression_list (identifier) @name)) @definition.variable"
        }
        "c" | "cpp" => {
            "
            (declaration declarator: (identifier) @name) @definition.variable
            (init_declarator declarator: (identifier) @name) @definition.variable
            (pointer_declarator declarator: (identifier) @name) @definition.variable
            (array_declarator declarator: (identifier) @name) @definition.variable"
        }
        "swift" => {
            "(property_declaration name: (pattern (simple_identifier) @name)) @definition.variable"
        }
        "ruby" => {
            "(assignment left: [(identifier) (instance_variable) (class_variable) (constant)] @name) @definition.variable"
        }
        "elixir" => {
            r#"(binary_operator left: (identifier) @name operator: "=") @definition.variable"#
        }
        _ => "",
    }
}

#[derive(Debug)]
pub(super) struct Symbol {
    pub name: String,
    pub position: Position,
    pub variable: bool,
}

pub(super) fn definitions(language: &str, text: &str) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let mut context = TagsContext::new();
    // Tags keeps one capture per name range. Independent queries keep upstream
    // reference captures from masking declarations in the variable query.
    for config in configs(language).into_iter().flatten() {
        let Ok((tags, _)) = context.generate_tags(config, text.as_bytes(), None) else {
            continue;
        };
        symbols.extend(tags.flatten().filter_map(|tag| {
            if !tag.is_definition {
                return None;
            }
            let variable = match config.syntax_type_name(tag.syntax_type_id) {
                "function" | "method" | "constructor" => false,
                "variable" | "constant" | "property" => true,
                _ => return None,
            };
            let name_start = tag.name_range.start;
            let line_start = name_start.checked_sub(tag.span.start.column)?;
            let character = text.get(line_start..name_start)?.chars().count();
            Some(Symbol {
                variable,
                name: text.get(tag.name_range)?.to_owned(),
                position: Position::new(tag.span.start.row as u32, character as u32),
            })
        }));
    }
    symbols.sort_by_key(|symbol| {
        (
            symbol.position.line,
            symbol.position.character,
            symbol.variable,
        )
    });
    symbols.dedup_by(|a, b| a.position == b.position);
    symbols
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_navigation_grammar_finds_definitions_and_ignores_references() {
        for (path, text) in [
            ("x.rs", "// fn decoy() {}\nfn actual() { actual(); }"),
            (
                "x.jsx",
                "// function decoy() {}\nfunction actual() { actual(); }",
            ),
            (
                "x.ts",
                "// function decoy() {}\nfunction actual() { actual(); }",
            ),
            (
                "x.tsx",
                "// function decoy() {}\nfunction actual() { actual(); }",
            ),
            ("x.py", "# def decoy():\ndef actual(): actual()"),
            ("x.go", "// func decoy() {}\nfunc actual() { actual() }"),
            (
                "X.java",
                "class X { // void decoy() {}\n  void actual() { actual(); } }",
            ),
            ("x.c", "// void decoy() {}\nvoid actual(void) { actual(); }"),
            ("x.cpp", "// void decoy() {}\nvoid actual() { actual(); }"),
            (
                "X.cs",
                "class X { // void decoy() {}\n  void actual() { actual(); } }",
            ),
            ("x.swift", "// func decoy() {}\nfunc actual() { actual() }"),
            ("x.rb", "# def decoy\ndef actual; actual(); end"),
            ("x.ex", "defmodule X do\n  def actual(), do: actual()\nend"),
        ] {
            let symbols = definitions(language(path), text);
            assert_eq!(symbols.len(), 1, "{path}: {symbols:?}");
            assert_eq!(symbols[0].name, "actual");
            assert_eq!(symbols[0].position.line, 1);
        }
    }

    #[test]
    fn typescript_outlines_include_declarations_and_implementations() {
        let text = concat!(
            "declare function initialize(): void;\n",
            "interface Worker {\n",
            "  start(): void;\n",
            "}\n",
            "abstract class Job {\n",
            "  abstract stop(): void;\n",
            "  run() {}\n",
            "}",
        );
        for path in ["api.d.ts", "widget.tsx"] {
            let symbols = definitions(language(path), text);
            let locations = symbols
                .iter()
                .map(|symbol| {
                    (
                        symbol.name.as_str(),
                        symbol.position.line,
                        symbol.position.character,
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                locations,
                [
                    ("initialize", 0, 17),
                    ("start", 2, 2),
                    ("stop", 5, 11),
                    ("run", 6, 2)
                ],
                "{path}"
            );
        }
    }

    #[test]
    fn declarations_include_variables_by_language() {
        for (language, source) in [
            ("rust", "fn main() { let actual = 1; }"),
            ("javascript", "const actual = 1;"),
            ("typescript", "let actual: number = 1;"),
            ("python", "actual = 1"),
            ("go", "package x\nvar actual = 1"),
            ("java", "class X { int actual = 1; }"),
            ("c", "int actual = 1;"),
            ("cpp", "int actual = 1;"),
            ("csharp", "class X { int actual = 1; }"),
            ("swift", "let actual = 1"),
            ("ruby", "actual = 1"),
            ("elixir", "actual = 1"),
        ] {
            let entries = definitions(language, source);
            assert!(
                entries
                    .iter()
                    .any(|item| item.variable && item.name == "actual"),
                "{language}: {entries:?}"
            );
        }
    }

    #[test]
    fn jump_columns_count_characters() {
        let prefix = "/* 🌿 */ fn ";
        let symbols = definitions("rust", &format!("{prefix}actual() {{}}"));
        assert_eq!(
            symbols[0].position.character as usize,
            prefix.chars().count()
        );
    }
}
