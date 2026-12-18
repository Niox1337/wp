//! Edits of a registration file as text, so its comments and the order of its fields stay as
//! they were written.

use std::ops::Range;

use regex::{Captures, Regex};

/// `text` as a TOML basic string.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// An `[[authors]]` block.
pub fn credit(name: &str, github: Option<&str>) -> String {
    let mut block = format!("[[authors]]\nname = {}\n", quoted(name));
    if let Some(github) = github {
        block.push_str(&format!("github = {}\n", quoted(github)));
    }
    block
}

fn rows(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn joined(rows: &[String]) -> String {
    rows.join("\n") + "\n"
}

fn is_header(row: &str) -> bool {
    row.trim_start().starts_with('[')
}

/// The pattern of the line that sets `key`, with the value in the second group.
fn assignment(key: &str) -> Regex {
    Regex::new(&format!(r#"^(\s*{key}\s*=\s*)("(?:[^"\\]|\\.)*"|[^\s#]+)"#)).expect("valid pattern")
}

/// The rows below the header `header`, or the rows above the first table for `None`.
fn section(rows: &[String], header: Option<&str>) -> Option<Range<usize>> {
    let start = match header {
        None => 0,
        Some(name) => rows.iter().position(|row| row.trim() == name)? + 1,
    };
    let end = rows[start..]
        .iter()
        .position(|row| is_header(row))
        .map_or(rows.len(), |at| start + at);
    Some(start..end)
}

/// The text with the top-level `key` set to the TOML value `value`. A new key goes after the last
/// top-level line that is not a comment or blank.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let mut lines = rows(text);
    let range = section(&lines, None).unwrap_or(0..0);
    let pattern = assignment(key);
    if let Some(at) = range.clone().find(|&at| pattern.is_match(&lines[at])) {
        lines[at] = pattern
            .replace(&lines[at], |found: &Captures| {
                format!("{}{value}", &found[1])
            })
            .into_owned();
    } else {
        let mut at = range.end;
        while at > range.start
            && (lines[at - 1].trim().is_empty() || lines[at - 1].trim_start().starts_with('#'))
        {
            at -= 1;
        }
        lines.insert(at, format!("{key} = {value}"));
    }
    joined(&lines)
}

/// The text without the top-level line that sets `key`.
pub fn remove(text: &str, key: &str) -> String {
    let mut lines = rows(text);
    let pattern = assignment(key);
    let top = section(&lines, None).unwrap_or(0..0);
    if let Some(at) = top.into_iter().find(|&at| pattern.is_match(&lines[at])) {
        lines.remove(at);
    }
    joined(&lines)
}

/// The text with `block` after a blank line at its end.
pub fn append(text: &str, block: &str) -> String {
    let mut lines = rows(text);
    while lines.last().is_some_and(|row| row.trim().is_empty()) {
        lines.pop();
    }
    lines.push(String::new());
    lines.push(block.trim_end().to_owned());
    joined(&lines)
}

/// The text without its `[transfer]` table, which the registry accepts only in the change that
/// moves the plugin to another owner or repository.
pub fn settled(text: &str) -> String {
    let mut lines = rows(text);
    if let Some(range) = section(&lines, Some("[transfer]")) {
        lines.drain(range.start - 1..range.end);
        while lines.last().is_some_and(|row| row.trim().is_empty()) {
            lines.pop();
        }
    }
    joined(&lines)
}

/// The text with the previous ids in a `[transfer]` table.
pub fn transfer(text: &str, owner_id: i64, repository_id: i64) -> String {
    append(
        text,
        &format!("[transfer]\nfrom_owner_id = {owner_id}\nfrom_repository_id = {repository_id}\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str =
        "# note\nrepository = \"a/b\" # name\nversion = \"1.0.0\"\n\n[[authors]]\nname = \"A\"\n";

    #[test]
    fn edits_keep_comments_and_put_fields_before_tables() {
        let text = set(FILE, "repository", "\"a/c\"");
        let text = set(&text, "status", "\"unlisted\"");
        let text = remove(&text, "version");
        assert_eq!(
            text,
            "# note\nrepository = \"a/c\" # name\nstatus = \"unlisted\"\n\n[[authors]]\nname = \"A\"\n"
        );
        let moved = transfer(&text, 3, 4);
        assert!(moved.ends_with("\n\n[transfer]\nfrom_owner_id = 3\nfrom_repository_id = 4\n"));
        assert_eq!(settled(&moved), text);
    }
}
