//! The permission audit: what each permission allows, what the approval dialog shows and a
//! narrower form when one would work.

use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::project::Project;

/// One permission of the manifest.
pub struct Permission {
    /// The permission as written in the manifest.
    pub value: Value,
    pub allows: String,
    pub dialog: String,
    pub narrower: Option<String>,
}

impl Permission {
    pub fn json(&self) -> Value {
        json!({
            "permission": self.value,
            "allows": self.allows,
            "dialog": self.dialog,
            "narrower": self.narrower,
        })
    }
}

/// A program the manifest starts.
struct Start {
    program: String,
    /// The arguments, when a permission with `args` can cover this start.
    args: Option<Vec<String>>,
    /// Whether the plugin works without the program: one that installs a language server, or one
    /// of several commands that a debugger tries.
    optional: bool,
}

/// Characters that make a command line more than one program.
const SHELL_SYNTAX: &str = "|&;<>$`*?[(%\n";

pub fn permissions(project: &Project) -> Vec<Permission> {
    let manifest = project.manifest();
    let starts = starts(manifest);
    let code = project.kind() == crate::project::Kind::Code;
    let debugs = entries(manifest, "debuggers").next().is_some();
    let listed: &[Value] = manifest
        .get("permissions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    listed
        .iter()
        .map(|value| describe(value, &starts, code, debugs))
        .collect()
}

fn describe(value: &Value, starts: &[Start], code: bool, debugs: bool) -> Permission {
    let kind = value.as_str().or_else(|| value.get("kind")?.as_str());
    let (allows, dialog, narrower) = match kind {
        Some("process") => process(value, starts, debugs),
        Some("file") if value.get("scope").and_then(Value::as_str) == Some("all") => (
            t!(
                "Reading and writing every file the user can reach, on this machine and on the workspace host",
                "读写用户能访问的所有文件，包括本机和工作区主机上的"
            )
            .to_owned(),
            t!(
                "Read and write all accessible files locally and on the workspace SSH host",
                "读写本机和工作区 SSH 主机上所有可访问的文件"
            )
            .to_owned(),
            Some(
                t!(
                    "Use \"file\" instead, which covers only the folders of the workspace, unless the plugin needs files outside them",
                    "改用只覆盖工作区内目录的 \"file\"，除非插件需要访问工作区以外的文件"
                )
                .to_owned(),
            ),
        ),
        Some("file") => (
            t!(
                "Reading and writing files inside the workspace folder and the folders the user adds to it",
                "读写工作区目录和用户添加的目录内的文件"
            )
            .to_owned(),
            t!(
                "Read and write files in the workspace folder and folders you add to it",
                "读写工作区目录及你添加的目录内的文件"
            )
            .to_owned(),
            None,
        ),
        Some("edit") => (
            t!(
                "Changing text files of the workspace through the editor",
                "通过编辑器修改工作区内的文本文件"
            )
            .to_owned(),
            t!(
                "Change files in this workspace",
                "修改工作区内的文件"
            )
            .to_owned(),
            None,
        ),
        Some("keys") => (
            t!(
                "Reading the keys typed in a text editor",
                "读取在文本编辑区中键入的按键"
            )
            .to_owned(),
            t!(
                "Read the keys you type in the editor",
                "读取在编辑区中键入的按键"
            )
            .to_owned(),
            None,
        ),
        Some("commands") => (
            t!(
                "Running editor commands, typing keys into the editor, setting its selections and restarting language servers",
                "执行编辑器命令，向编辑区输入按键，设置选区，重启语言服务器"
            )
            .to_owned(),
            t!(
                "Run editor commands, send keystrokes, set selections and restart language servers",
                "执行编辑器命令、输入按键、设置选区和重启语言服务器"
            )
            .to_owned(),
            None,
        ),
        Some("projects") => (
            t!(
                "Listing the recent projects and the projects open in other windows, and opening them",
                "列出最近的项目和其他窗口打开的项目，并打开它们"
            )
            .to_owned(),
            t!(
                "See your recent projects and the projects open in other windows, and open them",
                "查看最近的项目和其他窗口打开的项目，并打开它们"
            )
            .to_owned(),
            None,
        ),
        Some("terminals") => (
            t!(
                "Reading the titles and running programs of the terminal tabs, and pasting text into them",
                "读取终端标签的标题和正在运行的程序，并向其中粘贴文字"
            )
            .to_owned(),
            t!(
                "See the open terminals and paste text into them",
                "查看打开的终端，并向其中粘贴文字"
            )
            .to_owned(),
            None,
        ),
        _ => (
            t!(
                "Unknown, Winc rejects a manifest with a permission it does not recognize",
                "未知权限，Winc 会拒绝含有无法识别的权限的清单"
            )
            .to_owned(),
            t!("None", "无").to_owned(),
            None,
        ),
    };
    let unused = matches!(
        kind,
        Some("file" | "edit" | "keys" | "commands" | "projects" | "terminals")
    ) && !code;
    Permission {
        value: value.clone(),
        allows,
        dialog,
        narrower: if unused {
            Some(
                t!(
                    "Remove it, this permission only applies to code plugins",
                    "删除它，这项权限只适用于代码插件"
                )
                .to_owned(),
            )
        } else {
            narrower
        },
    }
}

/// Describes a `process` permission. A manifest that `debugs` keeps the form without a program,
/// which Winc requires for every debugger.
fn process(value: &Value, starts: &[Start], debugs: bool) -> (String, String, Option<String>) {
    let Some(program) = value.get("command").and_then(Value::as_str) else {
        let plain: Vec<&str> = starts.iter().map(|start| start.program.as_str()).collect();
        let named = !debugs && !plain.is_empty() && plain.iter().all(|program| is_name(program));
        let narrower = named.then(|| {
            let mut programs: Vec<&str> = plain;
            programs.sort_unstable();
            programs.dedup();
            let list: Vec<String> = programs
                .iter()
                .map(|program| format!("{{ \"kind\": \"process\", \"command\": \"{program}\" }}"))
                .collect();
            tf!(
                "Every program is named in the manifest, so declare only {}",
                "清单启动的程序都是明确的程序名，所以只需声明 {}",
                list.join(", ")
            )
        });
        return (
            t!(
                "Starting any program, with any arguments",
                "以任意参数启动任意程序"
            )
            .to_owned(),
            t!("Start programs", "启动程序").to_owned(),
            narrower,
        );
    };
    let args: Option<Vec<String>> = value.get("args").and_then(Value::as_array).map(|items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    });
    let place = |word: &str| word.replace("${plugin:dir}", t!("<plugin folder>", "<插件目录>"));
    let shown = |word: &str| {
        let word = place(word);
        if word
            .chars()
            .any(|c| c.is_whitespace() || "'\"<>".contains(c))
        {
            format!("\"{word}\"")
        } else {
            word
        }
    };
    let Some(args) = args else {
        let uses: Vec<&Start> = starts
            .iter()
            .filter(|start| same_program(&start.program, program))
            .collect();
        let fixed = uses
            .first()
            .and_then(|first| first.args.as_ref())
            .filter(|first| {
                !first.is_empty()
                    && uses.iter().all(|start| start.args.as_ref() == Some(*first))
                    && !first
                        .iter()
                        .any(|arg| arg.contains("${setting:") || arg.contains("${input:"))
            });
        let narrower = fixed.map(|fixed| {
            tf!(
                "The manifest always passes the same arguments, so declare {}",
                "清单总是传入相同的参数，所以可以声明 {}",
                json!({ "kind": "process", "command": program, "args": fixed })
            )
        });
        return (
            tf!(
                "Starting {} with any arguments",
                "以任意参数启动 {}",
                place(program)
            ),
            tf!("Start {}", "启动 {}", shown(program)),
            narrower,
        );
    };
    let words: Vec<String> = std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(shown)
        .collect();
    (
        tf!(
            "Starting {} without a shell, with arguments that begin with the listed ones",
            "不经过 shell 启动 {}，参数以列出的参数开头",
            place(program)
        ),
        tf!("Start {}", "启动 {}", words.join(" ")),
        None,
    )
}

/// The programs the manifest starts that are named plainly, sorted, with the plugin folder
/// written as `<plugin folder>`.
pub fn programs(project: &Project) -> Vec<String> {
    plain(starts(project.manifest()))
}

/// Like `programs`, without the ones the plugin works without.
pub fn needed_programs(project: &Project) -> Vec<String> {
    let mut starts = starts(project.manifest());
    starts.retain(|start| !start.optional);
    plain(starts)
}

fn plain(starts: Vec<Start>) -> Vec<String> {
    let mut programs: Vec<String> = starts
        .into_iter()
        .map(|start| start.program.replace("${plugin:dir}", "<plugin folder>"))
        .filter(|program| !program.is_empty())
        .collect();
    programs.sort();
    programs.dedup();
    programs
}

/// The entries of `contributes.<key>`.
fn entries<'a>(manifest: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    manifest["contributes"][key]
        .as_array()
        .into_iter()
        .flatten()
}

/// Every program the manifest starts, from commands, Quick Open sources, discovered options,
/// language servers and their installation, debuggers, formatters, fixers and the process of a
/// code plugin.
fn starts(manifest: &Value) -> Vec<Start> {
    let mut starts = Vec::new();
    let line = |line: &str, optional| Start {
        program: single(line),
        args: None,
        optional,
    };
    let pickers = entries(manifest, "pickerProviders");
    let discovered = entries(manifest, "settings").chain(entries(manifest, "inputs"));
    let commands = entries(manifest, "commands")
        .chain(pickers.flat_map(|picker| [&picker["command"], &picker["accept"]]))
        .chain(discovered.map(|option| &option["discover"]["command"]));
    for command in commands {
        let direct = command["shell"] == false;
        let args: Vec<String> = command["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        for text in variants(command.get("command")) {
            starts.push(if direct {
                Start {
                    program: text.to_owned(),
                    args: Some(args.clone()),
                    optional: false,
                }
            } else {
                line(text, false)
            });
        }
    }
    for key in ["languageServers", "debuggers", "formatters", "fixers"] {
        for entry in entries(manifest, key) {
            let lines = variants(entry.get("command"));
            starts.extend(lines.into_iter().map(|text| line(text, false)));
        }
    }
    for server in entries(manifest, "languageServers") {
        let installs = server["install"].as_array().into_iter().flatten();
        let lines = installs.filter_map(|install| install["command"].as_str());
        starts.extend(lines.map(|text| line(text, true)));
    }
    for debugger in entries(manifest, "debuggers") {
        let lists: Vec<&Value> = match &debugger["commands"] {
            Value::Object(systems) => systems.values().collect(),
            list => vec![list],
        };
        for list in lists {
            let lines = list.as_array().map_or(&[][..], Vec::as_slice);
            let texts = lines.iter().filter_map(Value::as_str);
            starts.extend(texts.map(|text| line(text, lines.len() > 1)));
        }
    }
    for text in variants(manifest.pointer("/main/command")) {
        let mut words = text.split_whitespace();
        let program = words.next().unwrap_or_default().to_owned();
        starts.push(Start {
            program,
            args: Some(words.map(str::to_owned).collect()),
            optional: false,
        });
    }
    starts
}

/// The command lines of a `command` value, one for each platform when it is an object.
fn variants(command: Option<&Value>) -> Vec<&str> {
    match command {
        Some(Value::String(line)) => vec![line.as_str()],
        Some(Value::Object(map)) => map.values().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// The program of a command line, or an empty text when the line is more than one program.
fn single(line: &str) -> String {
    if line.contains(|c| SHELL_SYNTAX.contains(c)) {
        return String::new();
    }
    line.split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Whether `program` is a plain program name that a permission can name.
fn is_name(program: &str) -> bool {
    !program.is_empty()
        && program
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
}

/// Whether two program names are the same, where `.exe` is optional.
fn same_program(a: &str, b: &str) -> bool {
    a.trim_end_matches(".exe") == b.trim_end_matches(".exe")
}
