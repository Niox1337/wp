//! Formatters and fixers: `tests/<plugin folder>/formatters/<language>/<name>.in.<ext>` is run
//! through the fixer and the formatter of the language and the result must equal
//! `<name>.out.<ext>`.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::declared::{applies, contributions, find_program, missing, required, strings};
use super::{Report, diff};
use crate::lang::{t, tf};
use crate::project::{Project, split_command};

/// How long a tool has to finish.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The folders searched for the program of an entry without `localBin`.
const LOCAL_BIN: [&str; 3] = ["node_modules/.bin", ".venv/bin", "venv/bin"];

/// Why a tool did not produce text.
enum Stop {
    Fail(String),
    /// The program was not found.
    Missing(String),
}

/// Runs every `formatters/<language>/<name>.in.<ext>` of the plugin.
pub fn run(report: &mut Report, project: &Project) {
    for folder in sorted(&project.tests_dir().join("formatters")) {
        let language = folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for input in sorted(&folder) {
            let file = input
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let Some((name, extension)) = file.rsplit_once(".in.") else {
                continue;
            };
            let expected = folder.join(format!("{name}.out.{extension}"));
            let label = tf!(
                "{language}/{name} formats as expected",
                "{language}/{name} 的格式化结果符合预期"
            );
            match case(project, &language, &input, &expected) {
                Ok(failure) => report.add_at(label, failure, expected),
                Err(Stop::Fail(failure)) => report.add_at(label, Some(failure), expected),
                Err(Stop::Missing(program)) => {
                    let entries = tools(project, &language);
                    let needed: Vec<&str> = (entries.iter())
                        .flat_map(|entry| required(project, entry))
                        .collect();
                    missing(report, label, &program, &needed);
                }
            }
        }
    }
}

/// The files and folders in `dir`, sorted.
fn sorted(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = (fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// The first fixer and then the first formatter of `language` that are in effect.
fn tools<'a>(project: &'a Project, language: &str) -> Vec<&'a Value> {
    ["fixers", "formatters"]
        .iter()
        .filter_map(|key| {
            contributions(project, key)
                .find(|entry| entry["language"] == language && applies(project, entry))
        })
        .collect()
}

/// Runs the tools of `language` on `input`. The failure is `None` when the result equals the
/// text of `expected`.
fn case(
    project: &Project,
    language: &str,
    input: &Path,
    expected: &Path,
) -> Result<Option<String>, Stop> {
    let read = |path: &Path| {
        fs::read_to_string(path)
            .map(|text| text.replace("\r\n", "\n"))
            .map_err(|error| Stop::Fail(format!("{}: {error}", path.display())))
    };
    let entries = tools(project, language);
    if entries.is_empty() {
        return Err(Stop::Fail(tf!(
            "the plugin has no formatter or fixer for {language}",
            "插件没有 {language} 的格式化器或修复器"
        )));
    }
    let mut text = read(input)?;
    for entry in entries {
        text = run_tool(entry, input, &text)?;
    }
    Ok(diff::lines(&read(expected)?, &text))
}

/// Runs the command of `entry` with the text on standard input and returns its output as the new
/// text.
fn run_tool(entry: &Value, file: &Path, text: &str) -> Result<String, Stop> {
    let fail = |message: String| Stop::Fail(message);
    let command = entry["command"].as_str().unwrap_or_default();
    let mut words = split_command(command).map_err(fail)?;
    if words.is_empty() {
        return Err(Stop::Fail(
            t!("the command is empty", "命令为空").to_owned(),
        ));
    }
    let home = std::env::var("HOME").unwrap_or_default();
    for word in &mut words {
        if let Some(rest) = word.strip_prefix("~/") {
            *word = format!("{home}/{rest}");
        }
    }
    let program = words.remove(0);
    let dir = file.parent().unwrap_or(Path::new("."));
    let mut bins = strings(&entry["localBin"]);
    if bins.is_empty() {
        bins = LOCAL_BIN.map(str::to_owned).to_vec();
    }
    let path = if program.contains(['/', '\\']) {
        dir.join(&program)
    } else {
        find_program(&program, dir, &bins).ok_or_else(|| Stop::Missing(program.clone()))?
    };
    let edition = if words.iter().any(|word| word.contains("{rust-edition}")) {
        rust_edition(dir)
    } else {
        String::new()
    };
    let shown = file.to_string_lossy();
    let args: Vec<String> = words
        .iter()
        .map(|word| {
            (word.replace("${file:path}", &shown))
                .replace("{file}", &shown)
                .replace("{rust-edition}", &edition)
        })
        .collect();
    let mut command = Command::new(&path);
    command.args(&args).current_dir(dir).env("WINC_FILE", file);
    let (status, stdout, stderr) = run_to_end(&mut command, text).map_err(fail)?;
    if !status.success() {
        let last: Vec<&str> = stderr.lines().rev().take(5).collect();
        let last: Vec<&str> = last.into_iter().rev().collect();
        return Err(Stop::Fail(tf!(
            "{program} exited with {status}\n{}",
            "{program} 已退出，{status}\n{}",
            last.join("\n")
        )));
    }
    let output = String::from_utf8(stdout).map_err(|_| {
        Stop::Fail(tf!(
            "{program} wrote output that is not UTF-8",
            "{program} 输出的内容不是 UTF-8"
        ))
    })?;
    if output.is_empty() && !text.is_empty() {
        return Err(Stop::Fail(tf!(
            "{program} wrote nothing",
            "{program} 没有输出任何内容"
        )));
    }
    let output = output.strip_prefix('\u{feff}').unwrap_or(&output);
    Ok(output.replace("\r\n", "\n"))
}

/// Writes `input` to the standard input of `command` and returns its status, its standard output
/// and its standard error. A command that runs longer than [`TIMEOUT`] is killed.
fn run_to_end(
    command: &mut Command,
    input: &str,
) -> Result<(std::process::ExitStatus, Vec<u8>, String), String> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            tf!(
                "cannot start {}: {error}",
                "无法启动 {}：{error}",
                command.get_program().to_string_lossy()
            )
        })?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let input = input.to_owned();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let out = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let err = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait().map_err(|error| error.to_string())? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tf!(
                    "the command did not finish within {} seconds",
                    "命令没有在 {} 秒内完成",
                    TIMEOUT.as_secs()
                ));
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    let _ = writer.join();
    Ok((
        status,
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ))
}

/// The edition of the crate that holds `dir`, 2021 when there is none.
fn rust_edition(dir: &Path) -> String {
    let manifests: Vec<toml::Table> = dir
        .ancestors()
        .filter_map(|level| {
            fs::read_to_string(level.join("Cargo.toml"))
                .ok()?
                .parse()
                .ok()
        })
        .collect();
    let Some(package) = manifests
        .iter()
        .find_map(|table| table.get("package")?.as_table())
    else {
        return "2021".to_owned();
    };
    match package.get("edition") {
        Some(toml::Value::String(edition)) => edition.clone(),
        Some(_) => manifests
            .iter()
            .find_map(|table| {
                table
                    .get("workspace")?
                    .get("package")?
                    .get("edition")?
                    .as_str()
            })
            .unwrap_or("2015")
            .to_owned(),
        None => "2015".to_owned(),
    }
}
