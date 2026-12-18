//! `--ci`: GitHub Actions workflow commands that annotate the files of a run.

use std::path::Path;

use crate::project::Project;

/// How a workflow command presents its message.
#[derive(Clone, Copy)]
pub enum Kind {
    Error,
    Warning,
    Notice,
}

/// Prints one annotation. `file` is relative to the repository root.
pub fn annotate(kind: Kind, file: Option<&str>, line: Option<usize>, title: &str, message: &str) {
    let name = match kind {
        Kind::Error => "error",
        Kind::Warning => "warning",
        Kind::Notice => "notice",
    };
    let mut properties = Vec::new();
    if let Some(file) = file {
        properties.push(format!("file={}", escape(file, true)));
    }
    if let Some(line) = line {
        properties.push(format!("line={line}"));
    }
    properties.push(format!("title={}", escape(title, true)));
    println!(
        "::{name} {}::{}",
        properties.join(","),
        escape(message, false)
    );
}

/// `path` relative to the repository root of `project`, written with `/`.
pub fn relative(project: &Project, path: &Path) -> String {
    path.strip_prefix(&project.root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Escapes `text` for a workflow command. A property also escapes `:` and `,`.
fn escape(text: &str, property: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            ':' if property => out.push_str("%3A"),
            ',' if property => out.push_str("%2C"),
            _ => out.push(ch),
        }
    }
    out
}
