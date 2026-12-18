//! The handler a capability needs in the plugin's process: the lines of the process template
//! for the plugin's language when the template has them, otherwise the messages to handle.

use std::path::Path;

use serde_json::{Value, json};

use crate::build::shown;
use crate::init::choices::LANGUAGES;
use crate::lang::{t, tf};
use crate::plugin::{Runtime, crate_name};
use crate::project::Project;
use crate::style;
use crate::template;

use super::docs_url;

/// What a capability needs in the process.
pub struct Hint {
    /// The template features that hold its handler.
    pub features: &'static [&'static str],
    /// The messages to handle, one per line.
    pub methods: &'static str,
    /// The same messages explained in Chinese.
    pub methods_zh: &'static str,
    /// The docs page that describes them, below the docs address.
    pub page: &'static str,
}

/// Lines to add to the entry file between the lines `after` and the line `before`.
pub struct Hunk {
    /// The lines from the last one with a letter or digit up to the place.
    after: Vec<String>,
    lines: Vec<String>,
    before: Option<String>,
}

pub enum Handler {
    Template {
        file: &'static str,
        hunks: Vec<Hunk>,
        page: &'static str,
    },
    Docs {
        methods: &'static str,
        methods_zh: &'static str,
        page: &'static str,
    },
}

/// The handler `hint` needs in the process of `project`.
pub fn build(project: &Project, hint: &Hint) -> Handler {
    let docs = Handler::Docs {
        methods: hint.methods,
        methods_zh: hint.methods_zh,
        page: hint.page,
    };
    let Some((file, text)) = entry(project) else {
        return docs;
    };
    let before = features(project.manifest());
    let mut after = before.clone();
    after.extend(
        hint.features
            .iter()
            .filter(|feature| !before.contains(feature)),
    );
    let name = serde_json::to_string(&project.name()).unwrap_or_default();
    let vars = [
        ("name", name.as_str()),
        ("crate", &crate_name(project.id())),
    ];
    let old = template::expand(text, &before, &vars);
    let new = template::expand(text, &after, &vars);
    let old: Vec<&str> = old.lines().collect();
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut last: Vec<&str> = Vec::new();
    let mut seen = 0;
    let mut open = false;
    for line in new.lines() {
        if old.get(seen) == Some(&line) {
            seen += 1;
            open = false;
            if !line.trim().is_empty() {
                if line.contains(char::is_alphanumeric) {
                    last.clear();
                }
                last.push(line);
            }
        } else {
            if !open {
                hunks.push(Hunk {
                    after: last.iter().map(|line| (*line).to_owned()).collect(),
                    lines: Vec::new(),
                    before: (old[seen..].iter())
                        .find(|line| !line.trim().is_empty())
                        .map(|line| (*line).to_owned()),
                });
                open = true;
            }
            if let Some(hunk) = hunks.last_mut() {
                hunk.lines.push(line.to_owned());
            }
        }
    }
    if hunks.is_empty() {
        return docs;
    }
    Handler::Template {
        file,
        hunks,
        page: hint.page,
    }
}

/// The entry file name and the template of the process language of `project`.
fn entry(project: &Project) -> Option<(&'static str, &'static str)> {
    let deno = (project.main_command().ok())
        .and_then(|words| words.into_iter().next())
        .is_some_and(|program| program == "deno");
    let runtime = LANGUAGES
        .iter()
        .map(|(.., runtime)| *runtime)
        .find(|runtime| {
            let present =
                (runtime.entry()).is_some_and(|entry| project.folder.join(entry).is_file());
            let own = match runtime {
                Runtime::Deno => deno,
                Runtime::TypeScript => !deno,
                _ => true,
            };
            present && own
        })?;
    let path = runtime.entry()?;
    let file = runtime.files().into_iter().find(|file| file.path == path)?;
    file.template.then_some((path, file.text))
}

/// The template features the manifest already uses.
fn features(manifest: &Value) -> Vec<&'static str> {
    let list = |pointer: &str| -> Vec<&Value> {
        (manifest.pointer(pointer).and_then(Value::as_array))
            .map(|items| items.iter().collect())
            .unwrap_or_default()
    };
    let pages = list("/contributes/pages");
    let documents = !list("/main/documents").is_empty();
    let preview = pages
        .iter()
        .any(|page| page.get("where") == Some(&json!("preview")));
    let action = ["keybindings", "menus", "buttons"].iter().any(|section| {
        (list(&format!("/contributes/{section}")).iter()).any(|item| {
            (item.get("command").and_then(Value::as_str)).is_some_and(|c| c.starts_with("main:"))
        })
    });
    let mut features = Vec::new();
    for (name, on) in [
        ("page", !pages.is_empty()),
        (
            "viewer",
            pages.iter().any(|page| page.get("opens").is_some()),
        ),
        ("preview", preview),
        ("action", action),
        ("documents", documents || preview),
        ("completion", manifest.pointer("/main/completion").is_some()),
    ] {
        if on {
            features.push(name);
        }
    }
    features
}

impl Handler {
    pub fn json(&self) -> Value {
        match self {
            Self::Template { file, hunks, page } => json!({
                "file": file,
                "add": hunks.iter().map(|hunk| json!({ "after": hunk.after, "lines": hunk.lines, "before": hunk.before })).collect::<Vec<_>>(),
                "docs": docs_url(page),
            }),
            Self::Docs { methods, page, .. } => json!({
                "messages": methods.lines().collect::<Vec<_>>(),
                "docs": docs_url(page),
            }),
        }
    }

    pub fn print(&self, folder: &Path) {
        match self {
            Self::Template { file, hunks, page } => {
                style::section(
                    t!("Handler to add", "要添加的处理程序"),
                    &tf!(
                        "wp never edits your source. Add these lines to {}.",
                        "wp 不会修改你的源码。请把这些行添加到 {}。",
                        style::code(&shown(&folder.join(file)))
                    ),
                );
                for hunk in hunks {
                    println!();
                    for line in &hunk.after {
                        println!("  {}", style::dim(&format!("  {line}")));
                    }
                    for line in &hunk.lines {
                        let line = if line.is_empty() {
                            "+".to_owned()
                        } else {
                            format!("+ {line}")
                        };
                        println!("  {}", style::ok(&line));
                    }
                    if let Some(line) = &hunk.before {
                        println!("  {}", style::dim(&format!("  {line}")));
                    }
                }
                println!();
                println!("  {} {}", style::dim(t!("Docs:", "文档:")), docs_url(page));
            }
            Self::Docs {
                methods,
                methods_zh,
                page,
            } => {
                style::section(
                    t!("Handler to add", "要添加的处理程序"),
                    t!(
                        "wp never edits your source. The process has to handle these messages.",
                        "wp 不会修改你的源码。进程需要处理这些消息。"
                    ),
                );
                for line in t!(methods, methods_zh).lines() {
                    println!("  {line}");
                }
                println!();
                println!("  {} {}", style::dim(t!("Docs:", "文档:")), docs_url(page));
            }
        }
    }
}
