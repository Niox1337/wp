//! Tests of what a manifest declares: snippets, commands, language servers, and with files in
//! `tests/<plugin folder>/` formatters, fixers and problem patterns. Commands are never run.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::session::{Session, describe};
use super::smoke::{EXIT_GRACE, WAIT};
use super::{Report, formatted, patterns, snippet};
use crate::lang::{t, tf};
use crate::project::{Project, platform, split_command, strip_jsonc};

/// How long a language server has to answer `initialize`.
const START: std::time::Duration = std::time::Duration::from_secs(20);

/// Runs the checks of the declared contributions of `project`.
pub fn run(report: &mut Report, project: &Project) {
    snippets(report, project);
    commands(report, project);
    formatted::run(report, project);
    patterns::run(report, project);
    servers(report, project);
}

/// The entries of `contributes.<key>`.
pub fn contributions<'a>(project: &'a Project, key: &str) -> impl Iterator<Item = &'a Value> {
    project.manifest()["contributes"][key]
        .as_array()
        .into_iter()
        .flatten()
}

/// Whether `entry` is in effect here: its platforms include this one and the settings of its
/// `when` have their default values.
pub fn applies(project: &Project, entry: &Value) -> bool {
    let manifest = project.manifest();
    let listed = |value: &Value| {
        value
            .as_array()
            .is_none_or(|list| list.iter().any(|name| name == platform()))
    };
    let settings = entry["when"]["settings"].as_object().is_none_or(|wanted| {
        wanted.iter().all(|(key, wanted)| {
            let current = contributions(project, "settings")
                .find(|setting| setting["key"] == key.as_str())
                .map(|setting| &setting["default"]);
            current.is_some_and(|current| match wanted {
                Value::Array(values) => values.contains(current),
                value => value == current,
            })
        })
    });
    listed(&entry["platforms"]) && listed(&manifest["platforms"]) && settings
}

/// The programs the manifest requires for `entry`, at the top level and in the entry.
pub fn required<'a>(project: &'a Project, entry: &'a Value) -> Vec<&'a str> {
    [&project.manifest()["requires"], &entry["requires"]]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|item| for_platform(&item["program"]))
        .collect()
}

/// A string, or the string of this platform in an object keyed by platform.
pub fn for_platform(value: &Value) -> Option<&str> {
    match value {
        Value::Object(map) => map.get(platform()).or_else(|| map.get("default"))?.as_str(),
        value => value.as_str(),
    }
}

/// The program `name`, looked up in the folders `bins` of `from` and each folder above it, then
/// in the `PATH`.
pub fn find_program(name: &str, from: &Path, bins: &[String]) -> Option<PathBuf> {
    let project = from
        .ancestors()
        .flat_map(|level| bins.iter().map(move |bin| level.join(bin)));
    let path = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default();
    let file = if cfg!(windows) && !name.contains('.') {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    project
        .chain(path)
        .map(|dir| dir.join(&file))
        .find(|candidate| is_program(candidate))
}

fn is_program(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Records that `program` was not found: skipped when the manifest requires it, otherwise failed.
pub fn missing(report: &mut Report, name: String, program: &str, required: &[&str]) {
    if required.contains(&program) {
        report.skip(
            name,
            tf!(
                "{program} is not installed and the manifest requires it",
                "{program} 未安装，而清单要求它"
            ),
        );
    } else {
        report.add(
            name,
            Some(tf!("{program} was not found", "找不到 {program}")),
        );
    }
}

/// The problems of one snippet file, or why it cannot be read.
fn snippet_problems(file: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let snippets: Value = serde_json::from_str(&strip_jsonc(&text))
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let snippets = snippets
        .as_object()
        .ok_or(t!("the file is not an object", "文件不是对象"))?;
    let mut problems = Vec::new();
    for (name, snippet) in snippets {
        let list = |key: &str| match &snippet[key] {
            Value::String(text) => Some(vec![text.as_str()]),
            Value::Array(items) => items.iter().map(Value::as_str).collect(),
            _ => None,
        };
        let prefixes =
            list("prefix").filter(|list| list.iter().all(|prefix| !prefix.trim().is_empty()));
        let body = list("body").map(|lines| lines.join("\n"));
        match (
            prefixes.filter(|list| !list.is_empty()),
            body.filter(|body| !body.is_empty()),
        ) {
            (Some(_), Some(body)) => {
                if let Err(error) = snippet::parse(&body).and_then(|parts| snippet::expand(&parts))
                {
                    problems.push(tf!("{name}: the body {error}", "{name}：body {error}"));
                }
            }
            _ => problems.push(tf!(
                "{name}: needs a prefix and a body",
                "{name}：需要 prefix 和 body"
            )),
        }
    }
    Ok(problems)
}

fn snippets(report: &mut Report, project: &Project) {
    for entry in contributions(project, "snippets") {
        let Some(path) = entry["path"].as_str() else {
            continue;
        };
        let file = project.folder.join(path);
        let failure = match snippet_problems(&file) {
            Ok(problems) => (!problems.is_empty()).then(|| problems.join("\n")),
            Err(error) => Some(error),
        };
        report.add_at(
            tf!(
                "snippets in {path} parse and expand",
                "{path} 中的代码片段能解析和展开"
            ),
            failure,
            file,
        );
    }
}

fn commands(report: &mut Report, project: &Project) {
    let tests = project.tests_dir();
    for entry in contributions(project, "commands").filter(|entry| applies(project, entry)) {
        let Some(line) = for_platform(&entry["command"]) else {
            continue;
        };
        let program = if entry["shell"] == false {
            Some(line.to_owned())
        } else {
            split_command(line)
                .ok()
                .and_then(|words| words.into_iter().next())
        };
        let Some(program) = program.filter(|program| !program.contains(['$', '/', '\\', '~']))
        else {
            continue;
        };
        let name = tf!(
            "command {} finds {program} on the PATH",
            "命令 {} 能在 PATH 中找到 {program}",
            entry["id"].as_str().unwrap_or_default()
        );
        match find_program(&program, &tests, &[]) {
            Some(_) => report.add(name, None),
            None => missing(report, name, &program, &required(project, entry)),
        }
    }
}

fn servers(report: &mut Report, project: &Project) {
    let tests = project.tests_dir();
    for entry in contributions(project, "languageServers").filter(|entry| applies(project, entry)) {
        let Some(command) = entry["command"].as_str() else {
            continue;
        };
        let args = entry["args"].as_array().map(|args| {
            (args.iter().filter_map(Value::as_str))
                .map(|arg| with_settings(project, arg))
                .collect::<Vec<_>>()
        });
        let words = match args {
            Some(args) => Ok([vec![command.to_owned()], args].concat()),
            None => split_command(command),
        };
        let Some(program) = words.as_ref().ok().and_then(|words| words.first()) else {
            continue;
        };
        let bins = strings(&entry["localBin"]);
        let name = tf!(
            "language server {program} for {} answers initialize and exits after shutdown",
            "{} 的语言服务器 {program} 能回答 initialize，并在 shutdown 后退出",
            languages(entry).join(", ")
        );
        let Some(path) = find_program(program, &tests, &bins) else {
            report.skip(name, tf!("{program} is not installed", "{program} 未安装"));
            continue;
        };
        let mut words = words.unwrap_or_default();
        words[0] = path.to_string_lossy().into_owned();
        let env: Vec<(String, String)> = (entry["env"].as_object().into_iter().flatten())
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .collect();
        let failure = Session::spawn_with(&words, &project.folder, &env)
            .and_then(|mut session| {
                handshake(&mut session).map_err(|error| {
                    let lines = session.stderr_tail(3);
                    [vec![error], lines].concat().join("\n")
                })
            })
            .err();
        report.add(name, failure);
    }
}

/// `text` with each `${setting:<key>}` replaced by the default of the setting.
fn with_settings(project: &Project, text: &str) -> String {
    contributions(project, "settings").fold(text.to_owned(), |text, setting| {
        let value = match &setting["default"] {
            Value::String(value) => value.clone(),
            Value::Null => return text,
            value => value.to_string(),
        };
        let key = setting["key"].as_str().unwrap_or_default();
        text.replace(&format!("${{setting:{key}}}"), &value)
    })
}

/// The languages of a language server, from `language` or `languages`.
fn languages(entry: &Value) -> Vec<String> {
    let one = entry["language"].as_str().map(str::to_owned);
    one.into_iter()
        .chain(strings(&entry["languages"]))
        .collect()
}

pub fn strings(value: &Value) -> Vec<String> {
    (value.as_array().into_iter().flatten())
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// Initializes the language server, shuts it down and waits for it to exit.
fn handshake(session: &mut Session) -> Result<(), String> {
    let params = json!({ "processId": std::process::id(), "rootUri": null, "capabilities": {} });
    let id = session.request("initialize", params, json!({}))?;
    answer(session, id, START).map_err(|error| format!("initialize: {error}"))?;
    session.notify("initialized", json!({}))?;
    let id = session.request("shutdown", Value::Null, json!({}))?;
    answer(session, id, WAIT).map_err(|error| format!("shutdown: {error}"))?;
    session.send(json!({ "method": "exit" }))?;
    match session.exit(EXIT_GRACE) {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(tf!(
            "the server exited with {}",
            "服务器已退出，{}",
            describe(status)
        )),
        None => Err(t!(
            "the server did not exit within 2 seconds after exit",
            "服务器在 exit 后 2 秒内没有退出"
        )
        .to_owned()),
    }
}

/// Waits for the answer to the request `id`, replying to the requests of the server meanwhile.
fn answer(session: &mut Session, id: u64, wait: std::time::Duration) -> Result<(), String> {
    let deadline = std::time::Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Some(message) = session.recv(left)? else {
            return Err(tf!(
                "no answer within {} s",
                "{} 秒内没有回答",
                wait.as_secs()
            ));
        };
        match (message.get("method"), message.get("id")) {
            (Some(_), Some(id)) => session.send(json!({ "id": id, "result": null }))?,
            (None, Some(answered)) if *answered == id => {
                return match message.get("error") {
                    Some(error) => {
                        Err(tf!("answered with the error {error}", "回答了错误 {error}"))
                    }
                    None => Ok(()),
                };
            }
            _ => {}
        }
    }
}
