//! Text edits that keep the formatting of a file: JSON manifests with comments, `Cargo.toml`
//! and `CHANGELOG.md`.

use regex::Regex;
use serde_json::Value;

use crate::lang::{t, tf};
use crate::plugin::layout;

/// An item of a JSON object or array: the key, empty in an array, and the range of the value
/// in characters.
struct Item {
    key: String,
    /// Where the member starts, at its key in an object.
    from: usize,
    start: usize,
    end: usize,
}

/// The index of the first character after whitespace and comments.
fn skip_space(text: &[char], mut i: usize) -> usize {
    while i < text.len() {
        if text[i].is_whitespace() {
            i += 1;
        } else if text[i] == '/' && text.get(i + 1) == Some(&'/') {
            while i < text.len() && text[i] != '\n' {
                i += 1;
            }
        } else if text[i] == '/' && text.get(i + 1) == Some(&'*') {
            i += 2;
            while i < text.len() && !(text[i] == '*' && text.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            i += 2;
        } else {
            break;
        }
    }
    i.min(text.len())
}

/// The index after the string that starts at `i`.
fn skip_string(text: &[char], mut i: usize) -> usize {
    i += 1;
    while i < text.len() && text[i] != '"' {
        i += if text[i] == '\\' { 2 } else { 1 };
    }
    (i + 1).min(text.len())
}

/// The index after the value that starts at `i`.
fn skip_value(text: &[char], mut i: usize) -> usize {
    match text.get(i) {
        Some('"') => skip_string(text, i),
        Some('{' | '[') => {
            let mut depth = 0;
            while i < text.len() {
                match text[i] {
                    '"' => {
                        i = skip_string(text, i);
                        continue;
                    }
                    '/' if matches!(text.get(i + 1), Some('/' | '*')) => {
                        i = skip_space(text, i);
                        continue;
                    }
                    '{' | '[' => depth += 1,
                    '}' | ']' => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            i
        }
        _ => {
            while i < text.len() && !text[i].is_whitespace() && !",}]".contains(text[i]) {
                i += 1;
            }
            i
        }
    }
}

/// The items of the object or array that opens at `open`, and the index of its closing bracket.
fn items(text: &[char], open: usize) -> Option<(Vec<Item>, usize)> {
    let object = match text.get(open)? {
        '{' => true,
        '[' => false,
        _ => return None,
    };
    let mut found = Vec::new();
    let mut i = open + 1;
    loop {
        i = skip_space(text, i);
        if matches!(text.get(i)?, '}' | ']') {
            return Some((found, i));
        }
        let from = i;
        let mut key = String::new();
        if object {
            if text[i] != '"' {
                return None;
            }
            let after = skip_string(text, i);
            key = text[i + 1..after - 1].iter().collect();
            i = skip_space(text, after);
            if text.get(i) != Some(&':') {
                return None;
            }
            i = skip_space(text, i + 1);
        }
        let end = skip_value(text, i);
        if end == i {
            return None;
        }
        found.push(Item {
            key,
            from,
            start: i,
            end,
        });
        i = skip_space(text, end);
        if text.get(i) == Some(&',') {
            i += 1;
        }
    }
}

/// The index of the opening brace of the document.
fn root(text: &[char]) -> usize {
    skip_space(text, usize::from(text.first() == Some(&'\u{feff}')))
}

/// The spaces and tabs that start the line of the character at `at`.
fn indent(text: &[char], at: usize) -> String {
    let line = text[..at].iter().rposition(|c| *c == '\n');
    text[line.map_or(0, |line| line + 1)..]
        .iter()
        .take_while(|c| **c == ' ' || **c == '\t')
        .collect()
}

/// `value` as JSON text whose lines after the first start with `indent`.
fn render(value: &Value, indent: &str) -> String {
    let mut text = String::new();
    layout(value, 1, &mut text);
    text.replace("\n  ", &format!("\n{indent}"))
}

/// The index of the line break after `at` when only spaces, a comma and comments come before
/// it.
fn line_end(text: &[char], mut at: usize) -> Option<usize> {
    while text.get(at)? != &'\n' {
        match (text[at], text.get(at + 1)) {
            ('/', Some('/')) => at += text[at..].iter().position(|c| *c == '\n')?,
            ('/', Some('*')) => {
                let end = skip_block(text, at);
                if text[at..end].contains(&'\n') {
                    return None;
                }
                at = end;
            }
            (c, _) if c == ',' || c.is_whitespace() => at += 1,
            _ => return None,
        }
    }
    Some(at)
}

/// The index after the block comment that starts at `i`.
fn skip_block(text: &[char], i: usize) -> usize {
    text[i + 2..]
        .windows(2)
        .position(|pair| pair == ['*', '/'])
        .map_or(text.len(), |at| i + 2 + at + 2)
}

/// Adds `value` as the last item of the object or array that opens at `open`. `key` is its key
/// in an object. Returns the index of the first character of the value.
fn append(text: &mut Vec<char>, open: usize, key: Option<&str>, value: &Value) -> Option<usize> {
    let (found, close) = items(text, open)?;
    let label = key.map_or(String::new(), |key| format!("{}: ", Value::from(key)));
    let (at, before, inner, after) = match (found.first(), found.last()) {
        (Some(first), Some(last)) => {
            let comma = text.get(skip_space(text, last.end)) == Some(&',');
            let own_line = text[open..first.start].contains(&'\n');
            match line_end(text, last.end).filter(|_| own_line) {
                Some(end) => {
                    let inner = indent(text, first.start);
                    if !comma {
                        text.insert(last.end, ',');
                    }
                    let after = if comma { "," } else { "" };
                    (
                        end + usize::from(!comma),
                        format!("\n{inner}"),
                        inner,
                        after.to_owned(),
                    )
                }
                None => (
                    last.end,
                    ", ".to_owned(),
                    indent(text, last.end),
                    String::new(),
                ),
            }
        }
        _ => {
            let outer = indent(text, open);
            let inner = format!("{outer}  ");
            let gap = text[open + 1..close].iter().collect::<String>();
            let after = if gap.contains('\n') {
                String::new()
            } else {
                format!("\n{outer}")
            };
            (open + 1, format!("\n{inner}"), inner, after)
        }
    };
    let head = format!("{before}{label}");
    let start = at + head.chars().count();
    let insert = format!("{head}{}{after}", render(value, &inner));
    text.splice(at..at, insert.chars());
    Some(start)
}

/// The index where the value at `path` starts. Objects that are missing on the way are added,
/// and `missing` is added when the last member is missing.
fn locate(text: &mut Vec<char>, path: &[&str], missing: &Value) -> Result<usize, String> {
    let mut open = root(text);
    for (depth, key) in path.iter().enumerate() {
        let problem = || match path[..depth].join(".") {
            place if place.is_empty() => {
                t!("the file is not a JSON object", "文件不是 JSON 对象").to_owned()
            }
            place => tf!("\"{place}\" is not an object", "\"{place}\" 不是对象"),
        };
        if text.get(open) != Some(&'{') {
            return Err(problem());
        }
        let (found, _) = items(text, open).ok_or_else(problem)?;
        open = match found.iter().find(|item| item.key == *key) {
            Some(item) => item.start,
            None => {
                let empty = Value::Object(serde_json::Map::new());
                let last = depth + 1 == path.len();
                append(text, open, Some(key), if last { missing } else { &empty })
                    .ok_or_else(problem)?
            }
        };
    }
    Ok(open)
}

/// The text of a JSON file with the member at `path` set to `value`. An existing member keeps
/// its place, a new one goes last. Comments and the other members stay as they are.
pub fn set(text: &str, path: &[&str], value: &Value) -> Result<String, String> {
    let mut chars: Vec<char> = text.chars().collect();
    let start = locate(&mut chars, path, value)?;
    let end = skip_value(&chars, start);
    let rendered = render(value, &indent(&chars, start));
    chars.splice(start..end, rendered.chars());
    Ok(chars.into_iter().collect())
}

/// The text of a JSON file without the member at `path`. A member on its own line is removed
/// with the line, a comment after it on that line and the comma that separated it from the
/// member before it when it was the last one. Comments and the other members stay as they are.
pub fn remove(text: &str, path: &[&str]) -> Result<String, String> {
    let missing = || tf!("\"{}\" does not exist", "\"{}\" 不存在", path.join("."));
    let (last, parents) = path.split_last().ok_or_else(missing)?;
    let mut chars: Vec<char> = text.chars().collect();
    let mut open = root(&chars);
    for key in parents {
        let (found, _) = items(&chars, open).ok_or_else(missing)?;
        open = found
            .iter()
            .find(|item| item.key == *key)
            .ok_or_else(missing)?
            .start;
    }
    let (found, _) = items(&chars, open).ok_or_else(missing)?;
    let at = found
        .iter()
        .position(|item| item.key == *last)
        .ok_or_else(missing)?;
    let item = &found[at];
    let after = skip_space(&chars, item.end);
    let comma = chars.get(after) == Some(&',');
    let tail = if comma { after + 1 } else { item.end };
    let line = chars[..item.from].iter().rposition(|c| *c == '\n');
    let line = line.map_or(0, |line| line + 1);
    let own_line = chars[line..item.from].iter().all(|c| c.is_whitespace());
    let range = match (line_end(&chars, tail), found.get(at + 1)) {
        (Some(end), _) if own_line => line..end + 1,
        (_, Some(next)) => item.from..next.from,
        _ => item.from..tail,
    };
    chars.drain(range);
    if at > 0 && at + 1 == found.len() && !comma {
        let separator = skip_space(&chars, found[at - 1].end);
        if chars.get(separator) == Some(&',') {
            chars.remove(separator);
        }
    }
    Ok(chars.into_iter().collect())
}

/// The text of a JSON file with `value` added at the end of the array at `path`, which is
/// created when it is missing.
pub fn push(text: &str, path: &[&str], value: &Value) -> Result<String, String> {
    let mut chars: Vec<char> = text.chars().collect();
    let open = locate(&mut chars, path, &Value::Array(Vec::new()))?;
    if chars.get(open) != Some(&'[') {
        return Err(tf!(
            "\"{}\" is not an array",
            "\"{}\" 不是数组",
            path.join(".")
        ));
    }
    append(&mut chars, open, None, value)
        .ok_or_else(|| tf!("\"{}\" cannot be read", "无法读取 \"{}\"", path.join(".")))?;
    Ok(chars.into_iter().collect())
}

/// The text of a JSON file without the first item equal to `value` in the array at `path`.
/// `None` when there is no such item. An item that has its own line takes the line with it.
pub fn remove_item(text: &str, path: &[&str], value: &Value) -> Result<Option<String>, String> {
    let mut chars: Vec<char> = text.chars().collect();
    let open = locate(&mut chars, path, &Value::Array(Vec::new()))?;
    if chars.get(open) != Some(&'[') {
        return Err(tf!(
            "\"{}\" is not an array",
            "\"{}\" 不是数组",
            path.join(".")
        ));
    }
    let (found, close) = items(&chars, open)
        .ok_or_else(|| tf!("\"{}\" cannot be read", "无法读取 \"{}\"", path.join(".")))?;
    let Some(at) = found.iter().position(|item| {
        let item: String = chars[item.start..item.end].iter().collect();
        serde_json::from_str::<Value>(&item).is_ok_and(|item| item == *value)
    }) else {
        return Ok(None);
    };
    let item = &found[at];
    let after = skip_space(&chars, item.end);
    let comma_end = (chars.get(after) == Some(&',')).then_some(after + 1);
    let blank = |from: usize, to: usize| chars[from..to].iter().all(|c| c.is_whitespace());
    let own_line = (chars[..item.start].iter().rposition(|c| *c == '\n'))
        .map(|line| line + 1)
        .filter(|from| blank(*from, item.start));
    let mut cuts = Vec::new();
    if found.len() == 1
        && blank(open + 1, item.start)
        && blank(comma_end.unwrap_or(item.end), close)
    {
        cuts.push((open + 1, close));
    } else if let (Some(from), Some(to)) = (own_line, line_end(&chars, item.end)) {
        cuts.push((from, to + 1));
        if at > 0 && at + 1 == found.len() && comma_end.is_none() {
            let comma = skip_space(&chars, found[at - 1].end);
            cuts.push((comma, comma + 1));
        }
    } else if at + 1 < found.len() {
        cuts.push((item.start, found[at + 1].start));
    } else if at > 0 {
        cuts.push((found[at - 1].end, item.end));
    } else {
        cuts.push((item.start, comma_end.unwrap_or(item.end)));
    }
    cuts.sort_unstable();
    for (from, to) in cuts.into_iter().rev() {
        chars.drain(from..to);
    }
    Ok(Some(chars.into_iter().collect()))
}

/// The text of a JSON file with the top-level string `version` set to `version`. `None` when
/// the file has no such member.
pub fn json_version(text: &str, version: &str) -> Option<String> {
    let mut chars: Vec<char> = text.chars().collect();
    let (found, _) = items(&chars, root(&chars))?;
    let member = found
        .iter()
        .find(|member| member.key == "version" && chars.get(member.start) == Some(&'"'))?;
    chars.splice(member.start..member.end, format!("\"{version}\"").chars());
    Some(chars.into_iter().collect())
}

/// The package name, the old version and the text of a `Cargo.toml` with the `[package]`
/// version set to `version`. `None` when the package has no version of its own.
pub fn cargo_version(text: &str, version: &str) -> Option<(String, String, String)> {
    let table: toml::Table = text.parse().ok()?;
    let package = table.get("package")?;
    let name = package.get("name")?.as_str()?.to_owned();
    let old = package.get("version")?.as_str()?.to_owned();
    let line = Regex::new(r#"^(\s*version\s*=\s*")[^"]*(")"#).expect("valid pattern");
    let mut in_package = false;
    let mut done = false;
    let edited: String = text
        .split_inclusive('\n')
        .map(|row| {
            let head = row.trim();
            if head.starts_with('[') {
                in_package = head.trim_end() == "[package]";
            } else if in_package && !done && line.is_match(row) {
                done = true;
                return line
                    .replace(row, format!("${{1}}{version}${{2}}"))
                    .into_owned();
            }
            row.to_owned()
        })
        .collect();
    done.then_some((name, old, edited))
}

/// The changelog with a `## <version>` section for `subjects` above the first section, or at
/// the end when there is none.
pub fn add_section(changelog: Option<&str>, version: &str, subjects: &[String]) -> String {
    let mut section = format!("## {version}\n\n");
    for subject in subjects {
        section.push_str(&format!("- {subject}\n"));
    }
    if !subjects.is_empty() {
        section.push('\n');
    }
    let Some(text) = changelog else {
        return format!("# Changelog\n\n{section}");
    };
    let mut offset = 0;
    for row in text.split_inclusive('\n') {
        if row.starts_with("## ") {
            return format!("{}{section}{}", &text[..offset], &text[offset..]);
        }
        offset += row.len();
    }
    let separator = if text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{text}{separator}{section}")
}

/// The text of the `## <version>` section of a changelog without its heading.
pub fn section(changelog: &str, version: &str) -> String {
    let heading = format!("## {version}");
    let rows: Vec<&str> = changelog
        .lines()
        .skip_while(|row| {
            !row.strip_prefix(&heading).is_some_and(|rest| {
                !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.')
            })
        })
        .skip(1)
        .take_while(|row| !row.starts_with("## "))
        .collect();
    rows.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn manifest_edits_keep_comments_and_other_members() {
        let text = "{\n  // the version\n  \"version\": \"0.1.0\", /* \"version\": \"9\" */\n  \"main\": {\n    \"command\": \"x\", // run\n    \"platforms\": [\"macos\", \"linux\"],\n  },\n  \"contributes\": { \"version\": \"1\" }\n}\n";
        let bumped = json_version(text, "0.2.0").expect("has a version");
        assert_eq!(bumped, text.replacen("\"0.1.0\"", "\"0.2.0\"", 1));
        let edited = set(&bumped, &["main", "platforms"], &json!(["macos"])).expect("has main");
        let binaries = json!({ "macos-arm64": { "size": 1 } });
        let edited = set(&edited, &["main", "binaries"], &binaries).expect("has main");
        assert!(edited.contains("// run\n    \"platforms\": [\"macos\"],"));
        assert!(edited.contains(",\n    \"binaries\": { \"macos-arm64\": { \"size\": 1 } }"));
        assert!(edited.ends_with("\"contributes\": { \"version\": \"1\" }\n}\n"));
        let edited = push(&edited, &["contributes", "commands"], &json!({ "id": "a" }));
        let edited = push(
            &edited.expect("adds"),
            &["contributes", "commands"],
            &json!({ "id": "b" }),
        );
        let edited = edited.expect("adds");
        let plain: Value =
            serde_json::from_str(&crate::project::strip_jsonc(&edited)).expect("valid");
        assert_eq!(plain["main"]["binaries"]["macos-arm64"]["size"], 1);
        assert_eq!(
            plain["contributes"],
            json!({ "version": "1", "commands": [{ "id": "a" }, { "id": "b" }] })
        );
    }

    #[test]
    fn removing_a_member_keeps_comments_and_other_members() {
        let text = "{\n  // texts\n  \"a\": \"1\", // first\n  \"b\": \"2\", // second\n  \"c\": \"3\" // third\n}\n";
        let edited = remove(text, &["b"]).expect("has b");
        assert_eq!(
            edited,
            "{\n  // texts\n  \"a\": \"1\", // first\n  \"c\": \"3\" // third\n}\n"
        );
        let edited = remove(&edited, &["c"]).expect("has c");
        assert_eq!(edited, "{\n  // texts\n  \"a\": \"1\" // first\n}\n");
        let inline = remove("{ \"a\": 1, \"b\": 2 }", &["b"]).expect("has b");
        assert!(
            serde_json::from_str::<Value>(&inline).is_ok_and(|value| value == json!({ "a": 1 }))
        );
        assert!(remove(text, &["d"]).is_err());
    }

    #[test]
    fn removing_an_item_keeps_the_rest_of_the_file() {
        let remove = |text: &str, name: &str| remove_item(text, &["plugins", "dev"], &json!(name));
        let text = "{\n  \"plugins\": {\n    \"dev\": [\n      \"/a\", // first\n      // second\n      \"/b\",\n      \"/c\"\n    ]\n  }\n}\n";
        let edited = remove(text, "/c").expect("valid").expect("has /c");
        assert_eq!(edited, text.replace(",\n      \"/c\"", ""));
        let edited = remove(text, "/a").expect("valid").expect("has /a");
        assert_eq!(edited, text.replace("      \"/a\", // first\n", ""));
        assert!(remove(text, "/d").expect("valid").is_none());
        let inline = "{ \"plugins\": { \"dev\": [\"/a\", \"/b\"] } }";
        let edited = remove(inline, "/b").expect("valid").expect("has /b");
        assert_eq!(edited, "{ \"plugins\": { \"dev\": [\"/a\"] } }");
        let edited = remove(&edited, "/a").expect("valid").expect("has /a");
        assert_eq!(edited, "{ \"plugins\": { \"dev\": [] } }");
        assert!(remove("{}", "/a").expect("valid").is_none());
    }
}
