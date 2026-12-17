//! The permission audit: what each permission allows, what the approval dialog shows and a
//! narrower form when one would work.

use serde_json::{Value, json};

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
}

/// Characters that make a command line more than one program.
const SHELL_SYNTAX: &str = "|&;<>$`*?[(%\n";

pub fn permissions(project: &Project) -> Vec<Permission> {
    let manifest = project.manifest();
    let starts = starts(manifest);
    let code = project.kind() == crate::project::Kind::Code;
    let listed: &[Value] = manifest
        .get("permissions")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    listed
        .iter()
        .map(|value| describe(value, &starts, code))
        .collect()
}

fn describe(value: &Value, starts: &[Start], code: bool) -> Permission {
    let kind = value.as_str().or_else(|| value.get("kind")?.as_str());
    let (allows, dialog, narrower) = match kind {
        Some("process") => process(value, starts),
        Some("file") if value.get("scope").and_then(Value::as_str) == Some("all") => (
            "Reading and writing every file the user can reach, on this machine and on the workspace host".to_owned(),
            "Read and write all accessible files locally and on the workspace SSH host".to_owned(),
            Some("Use \"file\" instead, which covers only the workspace folder, unless the plugin needs files outside it".to_owned()),
        ),
        Some("file") => (
            "Reading and writing files inside the workspace folder".to_owned(),
            "Read and write files in the workspace folder".to_owned(),
            None,
        ),
        Some("edit") => (
            "Changing text files of the workspace through the editor".to_owned(),
            "Change files in this workspace".to_owned(),
            None,
        ),
        _ => (
            "Unknown, Winc rejects a manifest with a permission it does not recognize".to_owned(),
            "None".to_owned(),
            None,
        ),
    };
    let unused = matches!(kind, Some("file" | "edit")) && !code;
    Permission {
        value: value.clone(),
        allows,
        dialog,
        narrower: if unused {
            Some("Remove it, file and edit only apply to code plugins".to_owned())
        } else {
            narrower
        },
    }
}

fn process(value: &Value, starts: &[Start]) -> (String, String, Option<String>) {
    let Some(program) = value.get("command").and_then(Value::as_str) else {
        let plain: Vec<&str> = starts.iter().map(|start| start.program.as_str()).collect();
        let named = !plain.is_empty() && plain.iter().all(|program| is_name(program));
        let narrower = named.then(|| {
            let mut programs: Vec<&str> = plain;
            programs.sort_unstable();
            programs.dedup();
            let list: Vec<String> = programs
                .iter()
                .map(|program| format!("{{ \"kind\": \"process\", \"command\": \"{program}\" }}"))
                .collect();
            format!(
                "Every program is named in the manifest, so declare only {}",
                list.join(", ")
            )
        });
        return (
            "Starting any program, with any arguments".to_owned(),
            "Start programs".to_owned(),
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
    let place = |word: &str| word.replace("${plugin:dir}", "<plugin folder>");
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
            format!(
                "The manifest always passes the same arguments, so declare {}",
                json!({ "kind": "process", "command": program, "args": fixed })
            )
        });
        return (
            format!("Starting {} with any arguments", place(program)),
            format!("Start {}", shown(program)),
            narrower,
        );
    };
    let words: Vec<String> = std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(shown)
        .collect();
    (
        format!(
            "Starting {} without a shell, with arguments that begin with the listed ones",
            place(program)
        ),
        format!("Start {}", words.join(" ")),
        None,
    )
}

/// The programs the manifest starts that are named plainly, sorted, with the plugin folder
/// written as `<plugin folder>`.
pub fn programs(project: &Project) -> Vec<String> {
    let mut programs: Vec<String> = starts(project.manifest())
        .into_iter()
        .map(|start| start.program.replace("${plugin:dir}", "<plugin folder>"))
        .filter(|program| !program.is_empty())
        .collect();
    programs.sort();
    programs.dedup();
    programs
}

/// Every program the manifest starts, from commands, language servers, formatters, fixers and
/// the process of a code plugin.
fn starts(manifest: &Value) -> Vec<Start> {
    let mut starts = Vec::new();
    let contributes = |key: &str| {
        manifest
            .pointer(&format!("/contributes/{key}"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    for command in contributes("commands") {
        let direct = command.get("shell") == Some(&Value::Bool(false));
        let args: Vec<String> = command
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        for line in variants(command.get("command")) {
            starts.push(if direct {
                Start {
                    program: line.to_owned(),
                    args: Some(args.clone()),
                }
            } else {
                Start {
                    program: single(line),
                    args: None,
                }
            });
        }
    }
    for key in ["languageServers", "formatters", "fixers"] {
        for entry in contributes(key) {
            for line in variants(entry.get("command")) {
                starts.push(Start {
                    program: single(line),
                    args: None,
                });
            }
        }
    }
    for line in variants(manifest.pointer("/main/command")) {
        let mut words = line.split_whitespace();
        let program = words.next().unwrap_or_default().to_owned();
        starts.push(Start {
            program,
            args: Some(words.map(str::to_owned).collect()),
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
