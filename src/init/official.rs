//! `wp init` in the official plugins repository: the row a new plugin gets in the tables of the
//! root `README.md`.

use std::fs;
use std::path::Path;

use crate::lang::tf;

/// The license holder line of the official plugins.
pub const HOLDER: &str = "2026 DEEIX-AI";

/// The versions of Winc that the official plugins support.
pub const WINC: &str = ">=0.2.713";

/// The headings of the tables under `## Plugins`.
pub fn sections(readme: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut inside = false;
    for line in readme.lines() {
        if line.starts_with("## ") {
            inside = line.trim_end() == "## Plugins";
        } else if inside && let Some(heading) = line.strip_prefix("### ") {
            found.push(heading.trim());
        }
    }
    found
}

/// The headings of the tables in `<root>/README.md`, empty when it has none.
pub fn sections_in(root: &Path) -> Vec<String> {
    let text = fs::read_to_string(root.join("README.md")).unwrap_or_default();
    sections(&text).into_iter().map(str::to_owned).collect()
}

/// `readme` with a row for the plugin added to the table under the heading `section`. The row
/// goes before the first row whose name sorts after `name` and the cells are padded to the width
/// of the table.
pub fn add_row(
    readme: &str,
    section: &str,
    name: &str,
    id: &str,
    description: &str,
) -> Result<String, String> {
    let mut lines: Vec<String> = readme.lines().map(str::to_owned).collect();
    let heading = lines
        .iter()
        .position(|line| {
            line.strip_prefix("### ")
                .is_some_and(|text| text.trim() == section)
        })
        .ok_or_else(|| {
            tf!(
                "README.md has no heading \"{section}\"",
                "README.md 中没有标题 \"{section}\""
            )
        })?;
    let start = lines[heading + 1..]
        .iter()
        .take_while(|line| !line.starts_with('#'))
        .position(|line| line.starts_with('|'))
        .map(|at| heading + 1 + at)
        .filter(|start| {
            lines
                .get(start + 1)
                .is_some_and(|line| line.starts_with('|'))
        })
        .ok_or_else(|| {
            tf!(
                "README.md has no table under \"{section}\"",
                "README.md 的 \"{section}\" 下没有表格"
            )
        })?;
    let widths: Vec<usize> = lines[start + 1]
        .trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().len())
        .collect();
    let escape = |text: &str| text.replace('|', "\\|");
    let cells = [escape(name), format!("`{id}`"), escape(description)];
    let row = format!(
        "| {} |",
        cells
            .iter()
            .zip(&widths)
            .map(|(cell, width)| format!("{cell:<width$}"))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    let mut at = start + 2;
    while let Some(line) = lines.get(at).filter(|line| line.starts_with('|')) {
        let existing = line.split('|').nth(1).unwrap_or("").trim().to_lowercase();
        if existing > name.to_lowercase() {
            break;
        }
        at += 1;
    }
    lines.insert(at, row);
    let mut text = lines.join("\n");
    if readme.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}
