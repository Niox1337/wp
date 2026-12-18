//! The choices behind the questions of `wp init`: the options of each list, the flag names and
//! the checks of typed answers.

use crate::plugin::{Runtime, plain_program, registry_id, valid_id};

use super::ask::Options;
use super::{folder_problem, plugin_folder};

pub const KINDS: Options = &[
    (
        "declarative",
        "Declarative: commands, snippets, formatters, language servers, file types",
    ),
    (
        "code",
        "Code: your own program that draws pages, follows documents, adds completions",
    ),
];

pub const LANGUAGES: &[(&str, &str, Runtime)] = &[
    (
        "python",
        "Python 3: a single main.py, no build step",
        Runtime::Python,
    ),
    (
        "typescript",
        "TypeScript: a single main.ts that Node.js runs directly, no build step",
        Runtime::TypeScript,
    ),
    (
        "node",
        "Node.js (JavaScript): a single main.js, no build step",
        Runtime::Node,
    ),
    (
        "deno",
        "Deno: a single main.ts, no build step",
        Runtime::Deno,
    ),
    ("go", "Go: a Go module, built with go build", Runtime::Go),
    (
        "rust",
        "Rust: a cargo package, built with cargo build --release",
        Runtime::Rust,
    ),
    (
        "zig",
        "Zig: build.zig and src/main.zig, built with zig build",
        Runtime::Zig,
    ),
    (
        "c",
        "C: main.c with CMake and cJSON, built with cmake",
        Runtime::C,
    ),
    (
        "other",
        "Other: any language, you give the command that starts the process",
        Runtime::Other,
    ),
];

pub const PAGES: Options = &[
    ("tab", "A tab, opened from a button on the tab bar"),
    ("sidebar", "A view in the sidebar"),
    ("panel", "A panel at the bottom of the window"),
    (
        "preview",
        "A live preview next to documents of some languages",
    ),
    ("viewer", "A viewer that opens files by name, like *.csv"),
    ("none", "No page: it works through shortcuts or documents"),
];

pub const AGENTS: Options = &[
    ("claude", "Claude Code: CLAUDE.md"),
    (
        "agents",
        "Codex, Cursor, Gemini CLI or another agent that reads AGENTS.md",
    ),
    ("both", "Both: AGENTS.md, and a CLAUDE.md that imports it"),
    ("none", "None"),
];

pub const REPOSITORY: Options = &[
    (
        "yes",
        "Yes: README, .gitignore and a workflow that checks the plugins",
    ),
    ("no", "No: only the plugin"),
];

pub const ADDS: Options = &[
    (
        "command",
        "A command that runs a program, with a button or a shortcut",
    ),
    ("snippets", "Snippets for a language"),
    ("formatter", "A formatter for a language"),
    ("server", "A language server for a language"),
    ("filetype", "File extensions for an existing language"),
];

pub const PLACES: Options = &[
    ("terminal", "In a terminal tab, so the user sees the output"),
    ("background", "In the background, output goes to the log"),
];

pub const BUTTONS: Options = &[
    ("toolbar", "On the plugin toolbar below the tab bar"),
    ("tabbar", "At the right end of the tab bar"),
    ("statusbar", "On the status bar"),
    ("none", "No button"),
];

pub const CAPABILITIES: Options = &[
    (
        "action",
        "A keyboard shortcut that sends an action to the process",
    ),
    ("documents", "Follow open documents of some languages"),
    ("completion", "Add items to the completion list"),
    (
        "file",
        "Read and write files in the workspace (permission \"file\")",
    ),
    (
        "edit",
        "Change documents through the editor (permission \"edit\")",
    ),
];

pub const ACTION: usize = 0;
pub const DOCUMENTS: usize = 1;
pub const COMPLETION: usize = 2;
pub const FILE: usize = 3;
pub const EDIT: usize = 4;

/// Every flag that answers a question.
pub const FLAGS: &[&str] = &[
    "kind",
    "id",
    "name",
    "description",
    "license",
    "holder",
    "agent",
    "add",
    "program",
    "args",
    "title",
    "in",
    "button",
    "key",
    "snippets-language",
    "formatter-language",
    "formatter",
    "server-language",
    "server",
    "filetype-language",
    "extensions",
    "language",
    "command",
    "page",
    "preview-languages",
    "patterns",
    "capabilities",
    "documents-languages",
    "repository",
    "folder",
    "section",
];

pub fn text_problem(text: &str) -> Result<(), String> {
    if text.is_empty() || text.chars().any(char::is_control) {
        Err("Enter some text, without control characters.".to_owned())
    } else {
        Ok(())
    }
}

pub fn no_control_characters(text: &str) -> Result<(), String> {
    if text.chars().any(char::is_control) {
        Err("Use no control characters.".to_owned())
    } else {
        Ok(())
    }
}

pub fn plugin_id(id: &str) -> Result<(), String> {
    if registry_id(id) {
        Ok(())
    } else {
        Err(
            "Use lowercase letters, digits, - and _ in two or more parts joined by dots."
                .to_owned(),
        )
    }
}

/// Checks an id and that its folder is free.
pub fn new_plugin_id(id: &str) -> Result<(), String> {
    plugin_id(id)?;
    folder_problem(&plugin_folder(id)).map_or(Ok(()), Err)
}

/// Checks the folder of an official plugin: no dots, and its id `winc.<folder>` is valid and free.
pub fn new_folder(folder: &str) -> Result<(), String> {
    if folder.contains('.') {
        return Err("Use no dots in the folder name.".to_owned());
    }
    new_plugin_id(&format!("winc.{folder}"))
}

pub fn display_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().any(char::is_control) {
        Err("The name needs text and no control characters.".to_owned())
    } else {
        Ok(())
    }
}

pub fn program_name(program: &str) -> Result<(), String> {
    if plain_program(program) {
        Ok(())
    } else {
        Err("Use a program name: letters, digits and . _ - +".to_owned())
    }
}

pub fn language_id(text: &str) -> Result<(), String> {
    if valid_id(text) {
        Ok(())
    } else {
        Err("Use a language id: lowercase letters, digits, . - _".to_owned())
    }
}

pub fn language_or_any(text: &str) -> Result<(), String> {
    if text == "*" {
        Ok(())
    } else {
        language_id(text)
    }
}

pub fn command_line(text: &str) -> Result<(), String> {
    if text.is_empty() {
        Err("Enter the command line.".to_owned())
    } else {
        Ok(())
    }
}

pub fn shortcut_keys(key: &str) -> Result<(), String> {
    if key.contains(char::is_whitespace) {
        Err("Write the keys joined with +, without spaces.".to_owned())
    } else {
        Ok(())
    }
}

pub fn extension(text: &str) -> bool {
    !text.is_empty() && !text.contains(['.', '/', '\\', ' '])
}

pub fn pattern(text: &str) -> bool {
    !text.is_empty() && !text.contains(['/', '\\', ':'])
}

pub fn language_or_any_item(text: &str) -> bool {
    language_or_any(text).is_ok()
}
