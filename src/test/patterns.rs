//! Problem patterns: `tests/<plugin folder>/patterns/<pattern id>.txt` is run through the named
//! pattern and the problems found must equal `<pattern id>.json`.

use std::fs;
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use serde_json::{Map, Value, json};

use super::{Report, diff};
use crate::lang::{t, tf};
use crate::project::{Project, strip_jsonc};

/// The most patterns one `problemPattern` holds.
const MAX_PATTERNS: usize = 4;

static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]").expect("valid pattern"));

/// A pattern object: a regular expression and the capture groups of the fields.
struct Pattern {
    regex: Regex,
    file: usize,
    line: usize,
    message: usize,
    column: Option<usize>,
    severity: Option<usize>,
}

/// The built-in patterns, named with the prefix `winc:`.
fn builtin() -> &'static Map<String, Value> {
    static BUILTIN: OnceLock<Map<String, Value>> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        serde_json::from_str(include_str!("builtin_patterns.json"))
            .expect("builtin_patterns.json is JSON")
    })
}

/// Runs every `patterns/<pattern id>.txt` of the plugin.
pub fn run(report: &mut Report, project: &Project) {
    let dir = project.tests_dir().join("patterns");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();
    for output in files {
        let id = output.file_stem().unwrap_or_default().to_string_lossy();
        let expected = output.with_extension("json");
        let failure = check(project, &id, &output, &expected).err();
        report.add_at(
            tf!(
                "pattern {id} finds its problems",
                "问题模式 {id} 能找到预期的问题"
            ),
            failure,
            expected,
        );
    }
}

fn check(project: &Project, id: &str, output: &Path, expected: &Path) -> Result<(), String> {
    let value = project.manifest()["problemPatterns"]
        .get(id)
        .ok_or_else(|| {
            tf!(
                "problemPatterns has no pattern named {id}",
                "problemPatterns 中没有名为 {id} 的模式"
            )
        })?;
    let patterns = resolve(value)?;
    let read = |path: &Path| {
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
    };
    let expected: Value = serde_json::from_str(&strip_jsonc(&read(expected)?))
        .map_err(|error| format!("{}: {error}", expected.display()))?;
    match diff::values("problems", &expected, &find(&patterns, &read(output)?)) {
        Some(difference) => Err(difference),
        None => Ok(()),
    }
}

/// The patterns of a `problemPattern` value: an object, a built-in name or a list of them.
fn resolve(value: &Value) -> Result<Vec<Pattern>, String> {
    let items = match value {
        Value::Array(items) if items.len() > MAX_PATTERNS => {
            return Err(tf!(
                "a problemPattern has more than {MAX_PATTERNS} items",
                "一个 problemPattern 的条目超过了 {MAX_PATTERNS} 个"
            ));
        }
        Value::Array(items) => items.as_slice(),
        item => std::slice::from_ref(item),
    };
    let mut patterns = Vec::new();
    for item in items {
        match item {
            Value::String(name) => {
                let known = builtin().get(name).ok_or_else(|| {
                    tf!("{name} is not a built-in pattern", "{name} 不是内置模式")
                })?;
                patterns.extend(resolve(known)?);
            }
            object => patterns.push(pattern(object)?),
        }
    }
    Ok(patterns)
}

fn pattern(value: &Value) -> Result<Pattern, String> {
    let source = value["regexp"].as_str().ok_or(t!(
        "a pattern has no regexp string",
        "有一个模式没有 regexp 字符串"
    ))?;
    if source.len() > 1024 {
        return Err(t!(
            "a regexp is longer than 1 KiB",
            "有一个 regexp 超过了 1 KiB"
        )
        .to_owned());
    }
    let regex = Regex::new(source).map_err(|error| format!("regexp: {error}"))?;
    let group = |key: &str| -> Result<Option<usize>, String> {
        let Some(number) = value.get(key) else {
            return Ok(None);
        };
        number
            .as_u64()
            .map(|number| number as usize)
            .filter(|number| (1..=9).contains(number) && *number < regex.captures_len())
            .map(Some)
            .ok_or_else(|| {
                tf!(
                    "{key} is not a capture group of the regexp",
                    "{key} 不是该 regexp 的捕获组"
                )
            })
    };
    let need = |key: &str| {
        group(key)?.ok_or_else(|| tf!("a pattern has no {key}", "有一个模式没有 {key}"))
    };
    let (file, line, message) = (need("file")?, need("line")?, need("message")?);
    let (column, severity) = (group("column")?, group("severity")?);
    Ok(Pattern {
        regex,
        file,
        line,
        message,
        column,
        severity,
    })
}

/// The problems the patterns find in `output`, with the severity as one of error, warning,
/// information and hint.
fn find(patterns: &[Pattern], output: &str) -> Value {
    let mut found = Vec::new();
    for line in output.lines() {
        let line = ANSI.replace_all(line, "");
        for pattern in patterns {
            let Some(captures) = pattern.regex.captures(&line) else {
                continue;
            };
            let get = |index: usize| captures.get(index).map(|group| group.as_str());
            let number = |index: usize| get(index)?.parse::<usize>().ok().filter(|n| *n > 0);
            let (Some(file), Some(row), Some(message)) = (
                get(pattern.file),
                number(pattern.line),
                get(pattern.message),
            ) else {
                continue;
            };
            if file.is_empty() {
                continue;
            }
            let severity = match pattern.severity.and_then(get).map(str::to_ascii_lowercase) {
                Some(name) if name == "warning" || name == "warn" => "warning",
                Some(name) if ["info", "information", "note"].contains(&name.as_str()) => {
                    "information"
                }
                Some(name) if name == "hint" => "hint",
                _ => "error",
            };
            found.push(json!({
                "file": file,
                "line": row,
                "column": pattern.column.and_then(number).unwrap_or(1),
                "severity": severity,
                "message": message,
            }));
        }
    }
    Value::Array(found)
}
