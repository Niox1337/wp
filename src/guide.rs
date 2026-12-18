//! `wp guide`: writes or refreshes the agent guide at the repository root.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inquire::Confirm;
use serde_json::json;

use crate::args::{self, Spec};
use crate::init::{AGENTS, Agent, Asker};
use crate::lang::{t, tf};
use crate::project::repository_root;
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp guide [--agent claude|agents|both]",
    positionals: 0,
    flags: &[("agent", true)],
    help,
};

fn help() -> String {
    args::help(
        "wp guide",
        t!(
            "write or refresh the guide for coding agents at the repository root",
            "在仓库根目录写入或更新给编程 agent 的指南"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Writes AGENTS.md or CLAUDE.md in the current folder, or in the folder above plugins/ when\n\
                     run in a plugin or in plugins/. The generated text sits between the lines\n\
                     <!-- wp:guide --> and <!-- /wp:guide -->, and a refresh replaces only that text, so what you\n\
                     wrote outside stays. A guide without the lines is replaced as a whole only after you\n\
                     agree, and with --yes or without a terminal that fails and names the file. It stops in the\n\
                     official plugins repository, which keeps no guide.",
                    "在当前目录写入 AGENTS.md 或 CLAUDE.md，在插件目录或 plugins/ 中运行时则写到 plugins/\n\
                     的上一级目录。生成的内容位于 <!-- wp:guide --> 和 <!-- /wp:guide --> 这两行之间，\n\
                     更新时只替换这部分，所以你写在外面的内容会保留。没有这两行的指南只有在你同意后才会\n\
                     被整体替换，使用 --yes 或没有终端时会失败并指出该文件。在官方插件仓库中会直接停止，\n\
                     因为那里不保留指南。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--agent claude|agents|both  The guide to write. Without it the guides that exist are\n\
                     \x20                           refreshed, and when none exists the question is asked",
                    "--agent claude|agents|both  要写入的指南。不指定时会更新已有的指南，\n\
                     \x20                          一个都没有时会询问"
                ),
            ),
        ],
    )
}

const OPEN: &str = "<!-- wp:guide -->";
const CLOSE: &str = "<!-- /wp:guide -->";

/// The files that can hold a guide.
pub const FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// The text of a CLAUDE.md that only imports AGENTS.md.
pub const IMPORT: &str = "@AGENTS.md\n";

/// The rules for the agent's code and commits, how to use wp, test and publish, and the plugin
/// reference.
const BODY: &str = concat!(
    include_str!("../templates/agents.md"),
    include_str!("../templates/docs.md")
);

/// The guide between its marker lines.
pub fn block() -> String {
    format!("{OPEN}\n{BODY}{CLOSE}\n")
}

/// `text` with the guide between its marker lines replaced by the current one, or `None` when
/// the text has no marker lines.
pub fn refreshed(text: &str) -> Option<String> {
    let start = text.find(OPEN)? + OPEN.len();
    let end = start + text[start..].find(CLOSE)?;
    Some(format!("{}\n{BODY}{}", &text[..start], &text[end..]))
}

/// Whether `text` is the guide and nothing else.
fn generated(text: &str) -> bool {
    text.starts_with(OPEN) && text.trim_end().ends_with(CLOSE)
}

/// What happened to one guide file.
enum Action {
    Created,
    Refreshed,
    Replaced,
    Unchanged,
    Kept,
}

impl Action {
    fn name(&self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Refreshed => "refreshed",
            Self::Replaced => "replaced",
            Self::Unchanged => "unchanged",
            Self::Kept => "kept",
        }
    }
}

/// The folder the guide goes into: the repository root of the current folder, which is the
/// parent when the current folder is `plugins`.
fn root() -> Result<PathBuf, String> {
    let current = std::env::current_dir().map_err(|error| error.to_string())?;
    if current.file_name().is_some_and(|name| name == "plugins") {
        return Ok(current.parent().unwrap_or(&current).to_path_buf());
    }
    Ok(repository_root(&current))
}

/// Runs `wp guide`. `args` are the arguments after `guide`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut asker = Asker::new(&args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
    }
    let root = match root() {
        Ok(root) => root,
        Err(error) => return args.fail(&error),
    };
    if crate::git::official(&root) {
        return args.fail(t!(
            "the official plugins repository keeps no guide for coding agents",
            "官方插件仓库不保留给编程 agent 的指南"
        ));
    }
    let existing: Vec<&str> = FILES
        .into_iter()
        .filter(|name| fs::read_to_string(root.join(name)).is_ok_and(|text| text != IMPORT))
        .collect();
    let files: Vec<(&str, String)> = if args.value("agent").is_none() && !existing.is_empty() {
        existing.into_iter().map(|name| (name, block())).collect()
    } else {
        let choice = asker.choose(
            "agent",
            t!(
                "Which coding agent will you use?",
                "你会使用哪个编程 agent？"
            ),
            &AGENTS[..3],
            Some(0),
        );
        match choice {
            Ok(index) => Agent::from_choice(index).files(),
            Err(error) => return args.fail(&error.to_string()),
        }
    };
    let mut done = Vec::new();
    for (name, text) in files {
        let path = root.join(name);
        match plan(&path, text, asker.interactive()) {
            Ok((text, action)) => done.push((path, text, action)),
            Err(error) => return args.fail(&error),
        }
    }
    for (path, text, _) in &done {
        if let Some(text) = text
            && let Err(error) = fs::write(path, text)
        {
            return args.fail(&format!("{}: {error}", path.display()));
        }
    }
    if args.flag("json") {
        let files: Vec<_> = (done.iter())
            .map(|(path, _, action)| json!({ "path": path.display().to_string(), "action": action.name() }))
            .collect();
        println!("{}", json!({ "files": files }));
    } else {
        println!();
        for (path, _, action) in &done {
            let (mark, note) = match action {
                Action::Created => (style::ok("+"), t!("created", "已创建")),
                Action::Refreshed => (style::ok("~"), t!("refreshed", "已更新")),
                Action::Replaced => (style::ok("~"), t!("replaced", "已替换")),
                Action::Unchanged => (style::dim("="), t!("already up to date", "已是最新")),
                Action::Kept => (
                    style::dim("="),
                    t!("kept, it was not replaced", "已保留，没有被替换"),
                ),
            };
            println!(
                "  {mark} {} {}",
                style::code(&path.display().to_string()),
                style::dim(note)
            );
        }
        println!();
    }
    ExitCode::SUCCESS
}

/// The text to write to the guide file at `path` so that it holds `text`, or `None` when it
/// stays as it is: a new file, the text between the marker lines refreshed, or the whole file
/// replaced after the author agrees.
fn plan(path: &Path, text: String, interactive: bool) -> Result<(Option<String>, Action), String> {
    let found = match fs::read_to_string(path) {
        Ok(found) => found,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok((Some(text), Action::Created));
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let new = refreshed(&found).filter(|_| text.contains(OPEN));
    if found == text || new.as_ref() == Some(&found) {
        return Ok((None, Action::Unchanged));
    }
    Ok(match new {
        Some(new) => (Some(new), Action::Refreshed),
        None if generated(&found) || replace_allowed(path, interactive)? => {
            (Some(text), Action::Replaced)
        }
        None => (None, Action::Kept),
    })
}

/// Asks whether the file at `path`, whose text wp did not write, may be replaced as a whole.
fn replace_allowed(path: &Path, interactive: bool) -> Result<bool, String> {
    let problem = tf!(
        "{} has text that this would remove",
        "{} 里有会被这次操作删除的文字",
        path.display()
    );
    if !interactive {
        return Err(tf!(
            "{problem}. Run wp guide in a terminal to replace it",
            "{problem}。请在终端中运行 wp guide 来替换它"
        ));
    }
    Confirm::new(&tf!(
        "{problem}. Replace the whole file?",
        "{problem}。要替换整个文件吗？"
    ))
    .with_default(false)
    .prompt()
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_keeps_the_text_outside_the_markers() {
        let text = format!("# Mine\n\n{OPEN}\nold\n{CLOSE}\n\nNotes\n");
        let new = refreshed(&text).expect("has markers");
        assert!(new.starts_with(&format!("# Mine\n\n{OPEN}\n# Winc plugins")));
        assert!(new.ends_with(&format!("{CLOSE}\n\nNotes\n")));
        assert_eq!(refreshed(&new).as_deref(), Some(new.as_str()));
        assert_eq!(refreshed("no markers"), None);
    }
}
