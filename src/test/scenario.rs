//! Scenarios: scripted exchanges with a process, read from `tests/<plugin folder>/*.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::session::Session;
use super::smoke::{self, EXIT_GRACE, WAIT, compact};
use super::{Report, Workspace};
use crate::lang::{t, tf};
use crate::project::Project;

/// Plays every scenario file of the plugin, each against a fresh process, which has
/// `first_wait` for its first message.
pub fn run_all(
    report: &mut Report,
    project: &Project,
    command: &[String],
    workspace: &Workspace,
    first_wait: Duration,
) {
    let mut files: Vec<PathBuf> = fs::read_dir(project.tests_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    for file in files {
        let stem = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (name, failure) = match read(&file) {
            Ok(scenario) => {
                let name = scenario["name"].as_str().unwrap_or(&stem).to_owned();
                {
                    let played = play(report, &scenario, project, command, workspace, first_wait);
                    (name, played.err())
                }
            }
            Err(error) => (stem, Some(error)),
        };
        report.scenarios.push(super::Check {
            name,
            failure,
            file: Some(file),
        });
    }
}

fn read(file: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", file.display()))
}

/// Starts the process, sends `winc/initialize` and performs the steps in order.
fn play(
    report: &mut Report,
    scenario: &Value,
    project: &Project,
    command: &[String],
    workspace: &Workspace,
    mut wait: Duration,
) -> Result<(), String> {
    let steps = scenario["steps"]
        .as_array()
        .ok_or(t!("steps is not an array", "steps 不是数组"))?;
    let mut session = Session::spawn(command, &project.folder)?;
    session.send(smoke::initialize(project, workspace))?;
    for (index, step) in steps.iter().enumerate() {
        let number = index + 1;
        if let Some(message) = step.get("send") {
            if !message.is_object() {
                return Err(tf!(
                    "step {number}: send is not an object",
                    "第 {number} 步：send 不是对象"
                ));
            }
            report.coverage.sent(message);
            session
                .send(message.clone())
                .map_err(|error| format!("step {number}: {error}"))?;
        } else if let Some(want) = step.get("expect") {
            let wanted = tf!(
                "step {number}: expected {}",
                "第 {number} 步：期望 {}",
                compact(want)
            );
            let got = session
                .recv(wait)
                .map_err(|error| tf!("{wanted}\n  but {error}", "{wanted}\n  实际：{error}"))?
                .ok_or_else(|| {
                    tf!(
                        "{wanted}\n  but nothing arrived within {} s",
                        "{wanted}\n  实际：{} 秒内没有收到任何消息",
                        wait.as_secs()
                    )
                })?;
            wait = WAIT;
            report.coverage.received(&got);
            if !contains(want, &got) {
                return Err(tf!(
                    "{wanted}\n  received {}",
                    "{wanted}\n  实际收到 {}",
                    compact(&got)
                ));
            }
        } else {
            return Err(tf!(
                "step {number} has neither send nor expect",
                "第 {number} 步既没有 send 也没有 expect"
            ));
        }
    }
    session.exit(EXIT_GRACE);
    Ok(())
}

/// Whether `got` has every field of `want`. The text `$any` in `want` matches any value.
fn contains(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::String(text), _) if text == "$any" => true,
        (Value::Object(want), Value::Object(got)) => want
            .iter()
            .all(|(key, value)| got.get(key).is_some_and(|found| contains(value, found))),
        (Value::Array(want), Value::Array(got)) => {
            want.len() == got.len() && want.iter().zip(got).all(|(want, got)| contains(want, got))
        }
        _ => want == got,
    }
}
