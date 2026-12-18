//! `wp init`: asks about a new plugin one question at a time, then writes its folder.

pub mod ask;
pub mod choices;
mod help;
mod official;
mod questions;
mod repository;

pub use questions::{language, shortcut, words};

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inquire::InquireError;
use serde_json::json;

use crate::args::{self, Spec};
use crate::development::{DOCS, try_steps};
use crate::git;
use crate::guide;
use crate::lang::{t, tf};
use crate::plugin::{Kind, License, Plugin};
use crate::project::repository_root;
use crate::style;

pub use ask::{Asker, Question, failure};
pub use choices::AGENTS;

pub const SPEC: Spec = Spec {
    usage: "wp init [--flag VALUE ...]  (wp init --help lists the flags)",
    positionals: 0,
    flags: &[
        ("kind", true),
        ("id", true),
        ("name", true),
        ("description", true),
        ("license", true),
        ("holder", true),
        ("agent", true),
        ("add", true),
        ("program", true),
        ("args", true),
        ("title", true),
        ("in", true),
        ("button", true),
        ("key", true),
        ("snippets-language", true),
        ("formatter-language", true),
        ("formatter", true),
        ("server-language", true),
        ("server", true),
        ("filetype-language", true),
        ("extensions", true),
        ("language", true),
        ("command", true),
        ("page", true),
        ("preview-languages", true),
        ("patterns", true),
        ("capabilities", true),
        ("documents-languages", true),
        ("repository", true),
        ("folder", true),
        ("section", true),
    ],
    help: help::text,
};

/// Runs the wizard. `args` are the arguments after `init`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let json = args.flag("json");
    let mut asker = Asker::new(&args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
        if !json {
            banner();
        }
    }
    let plan = match questions::ask(&mut asker, args.winc().as_deref()) {
        Ok(Some(plan)) => plan,
        Ok(None) | Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => {
            if json {
                println!("{}", json!({ "error": "cancelled" }));
            } else {
                println!(
                    "\n{}",
                    style::dim(t!(
                        "Cancelled. Nothing was written.",
                        "已取消，没有写入任何内容。"
                    ))
                );
            }
            return ExitCode::from(130);
        }
        Err(InquireError::Custom(error)) => return args.fail(&error.to_string()),
        Err(error) => return args.fail(&error.to_string()),
    };
    let kept = match write(&plan) {
        Ok(kept) => kept,
        Err(error) => return args.fail(&error.to_string()),
    };
    if json {
        let folder = plan.folder.display().to_string();
        let files: Vec<String> = (plan.plugin.files(&directory(&plan.folder)).iter())
            .map(|(path, _)| format!("{folder}/{path}"))
            .collect();
        let root = repository_root(&plan.folder);
        let guides: Vec<String> = (plan.agent.files().iter())
            .map(|(name, _)| root.join(name))
            .filter(|path| !kept.contains(path))
            .map(|path| path.display().to_string())
            .collect();
        println!(
            "{}",
            json!({
                "plugin": plan.plugin.id,
                "folder": folder,
                "files": files,
                "guides": guides,
                "repository": plan.repository,
            })
        );
    } else {
        report(&plan, &kept);
    }
    ExitCode::SUCCESS
}

/// A plugin and the folder it goes into.
struct Plan {
    plugin: Plugin,
    folder: PathBuf,
    agent: Agent,
    /// Whether the repository gets its README, `.gitignore` and workflow too.
    repository: bool,
    /// The text of the root `README.md` with the row of the plugin, in the official repository.
    readme: Option<String>,
}

/// The coding agent the author uses, which decides the guide files wp writes.
#[derive(Clone, Copy)]
pub enum Agent {
    Claude,
    Others,
    Both,
    None,
}

impl Agent {
    /// The agent at `index` of [`AGENTS`].
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Claude,
            1 => Self::Others,
            2 => Self::Both,
            _ => Self::None,
        }
    }

    /// The guide files and their content.
    pub fn files(self) -> Vec<(&'static str, String)> {
        match self {
            Self::Claude => vec![("CLAUDE.md", guide::block())],
            Self::Others => vec![("AGENTS.md", guide::block())],
            Self::Both => vec![
                ("AGENTS.md", guide::block()),
                ("CLAUDE.md", guide::IMPORT.to_owned()),
            ],
            Self::None => Vec::new(),
        }
    }
}

fn banner() {
    println!();
    println!(
        "  {}  {}",
        style::accent("◆ wp"),
        style::bold(t!("New Winc plugin", "新建 Winc 插件"))
    );
    println!(
        "  {}",
        style::dim(t!(
            "Answer a few questions and wp writes a plugin folder that Winc loads as is.",
            "回答几个问题，wp 就会写出一个 Winc 可以直接加载的插件目录。"
        ))
    );
    println!(
        "  {}",
        style::dim(t!(
            "Use ↑ ↓ to move, space to tick, enter to confirm, esc to cancel.",
            "用 ↑ ↓ 移动，空格勾选，回车确认，esc 取消。"
        ))
    );
}

/// The folder of a new plugin: `plugins/<last part of the id>` in the current folder, or in its
/// parent when the current folder is itself named `plugins`.
pub fn plugin_folder(id: &str) -> PathBuf {
    let last = id.rsplit('.').next().unwrap_or(id);
    let inside = std::env::current_dir()
        .ok()
        .is_some_and(|dir| dir.file_name().is_some_and(|name| name == "plugins"));
    let root = if inside { "../" } else { "" };
    PathBuf::from(format!("{root}plugins/{last}"))
}

/// The repository root that a new plugin goes into: the current folder, or its parent when the
/// current folder is `plugins`.
fn root_dir() -> PathBuf {
    dir_of(&repository_root(&plugin_folder("x")))
}

/// Why `folder` cannot take a new plugin, or `None` when it can.
pub fn folder_problem(folder: &Path) -> Option<String> {
    match fs::read_dir(folder) {
        Ok(mut entries) => entries
            .next()
            .is_some()
            .then(|| tf!("{} is not empty.", "{} 不是空的。", folder.display())),
        Err(_) if folder.exists() => Some(tf!(
            "{} is not a folder.",
            "{} 不是目录。",
            folder.display()
        )),
        Err(_) => None,
    }
}

/// Prints what wp is about to write.
fn summary(
    plugin: &Plugin,
    folder: &Path,
    agent: Agent,
    repository: bool,
    detected: bool,
    readme: bool,
) {
    style::section(t!("Summary", "摘要"), "");
    let row =
        |label: &str, value: &str| println!("  {} {value}", style::dim(&style::pad(label, 8)));
    row("id", &style::bold(&plugin.id));
    row(t!("name", "名称"), &plugin.name);
    row(t!("license", "许可证"), plugin.license.spdx());
    row(
        t!("folder", "目录"),
        &style::code(&folder.display().to_string()),
    );
    let root = repository_root(folder);
    let guides: Vec<String> = (agent.files().iter())
        .map(|(name, _)| root.join(name).display().to_string())
        .collect();
    if !guides.is_empty() {
        row("agent", &style::code(&guides.join(", ")));
    }
    if repository {
        row(
            t!("repo", "仓库"),
            &style::code(&repository::NAMES.join(", ")),
        );
    }
    let source = if plugin.official {
        t!("as in the official plugins", "与官方插件一致")
    } else if detected {
        t!("from winc --version", "来自 winc --version")
    } else {
        t!("winc was not found", "没有找到 winc")
    };
    row(
        "winc",
        &format!(
            "{}  {}",
            plugin.winc,
            style::dim(&tf!("({source})", "（{source}）"))
        ),
    );
    if readme {
        row(
            "readme",
            t!(
                "a row is added to the README.md at the repository root",
                "在仓库根目录的 README.md 里添加一行"
            ),
        );
    }
    match &plugin.kind {
        Kind::Declarative(declarative) => {
            row(t!("kind", "类型"), t!("declarative", "声明式"));
            let programs = declarative.programs();
            if !programs.is_empty() {
                row(t!("starts", "启动"), &programs.join(", "));
            }
        }
        Kind::Code(code) => {
            row(t!("kind", "类型"), t!("code", "代码"));
            match code.runtime.entry() {
                Some(entry) => row(t!("entry", "入口"), entry),
                None if code.built() => row(
                    t!("program", "程序"),
                    t!("built into .winc-bin", "构建到 .winc-bin"),
                ),
                None => row(t!("command", "命令"), &code.words().join(" ")),
            }
        }
    }
    println!();
}

/// Writes every file of the plan, and starts the git repository when the plan sets one up and
/// there is none. Nothing is written when the folder is taken. Returns the agent guides that
/// were kept because they already exist.
fn write(plan: &Plan) -> std::io::Result<Vec<PathBuf>> {
    if let Some(problem) = folder_problem(&plan.folder) {
        return Err(std::io::Error::other(problem));
    }
    for (path, text) in plan.plugin.files(&directory(&plan.folder)) {
        let path = plan.folder.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text)?;
    }
    let mut kept = Vec::new();
    let root = repository_root(&plan.folder);
    for (name, text) in plan.agent.files() {
        let path = root.join(name);
        if path.exists() {
            kept.push(path);
        } else {
            fs::write(path, text)?;
        }
    }
    if let Some(text) = &plan.readme {
        fs::write(root.join("README.md"), text)?;
    }
    if plan.repository {
        let texts = repository::files(
            &plan.plugin,
            &directory(&plan.folder),
            &directory(&dir_of(&root)),
        );
        for (name, text) in repository::NAMES.into_iter().zip(texts) {
            let path = root.join(name);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, text)?;
        }
        if git::capture("git", &dir_of(&root), &["rev-parse", "--git-dir"], None).is_err() {
            git::capture("git", &dir_of(&root), &["init"], None).map_err(std::io::Error::other)?;
        }
    }
    Ok(kept)
}

/// `root` as a folder that commands can run in: the current folder when `root` is empty.
fn dir_of(root: &Path) -> PathBuf {
    if root.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        root.to_path_buf()
    }
}

/// Whether `root` holds nothing besides a `.git` entry.
fn is_empty_repository(root: &Path) -> bool {
    fs::read_dir(dir_of(root))
        .is_ok_and(|entries| entries.flatten().all(|entry| entry.file_name() == ".git"))
}

/// Prints the files written and the steps to try the plugin.
fn report(plan: &Plan, kept: &[PathBuf]) {
    let folder = plan.folder.display().to_string();
    style::section(t!("Created", "已创建"), "");
    for (path, _) in plan.plugin.files(&directory(&plan.folder)) {
        println!(
            "  {} {}",
            style::ok("+"),
            style::code(&format!("{folder}/{path}"))
        );
    }
    let root = repository_root(&plan.folder);
    for (name, _) in plan.agent.files() {
        let path = root.join(name);
        if kept.contains(&path) {
            println!(
                "  {} {} {}",
                style::dim("="),
                style::code(&path.display().to_string()),
                style::dim(t!("kept, it already exists", "已保留，它已经存在"))
            );
        } else {
            println!(
                "  {} {}",
                style::ok("+"),
                style::code(&path.display().to_string())
            );
        }
    }
    if plan.readme.is_some() {
        println!(
            "  {} {} {}",
            style::dim("~"),
            style::code(&root.join("README.md").display().to_string()),
            style::dim(t!("row added", "已添加一行"))
        );
    }
    if plan.repository {
        for name in repository::NAMES {
            println!(
                "  {} {}",
                style::ok("+"),
                style::code(&root.join(name).display().to_string())
            );
        }
    }
    style::section(
        t!("Next steps", "后续步骤"),
        if plan.plugin.official {
            ""
        } else {
            t!(
                "DEVELOPMENT.md in the folder has these steps, how to publish the plugin and links\n\
                 for everything it uses.",
                "目录里的 DEVELOPMENT.md 有这些步骤、发布插件的方法，以及它用到的所有内容的链接。"
            )
        },
    );
    for (index, step) in try_steps(&plan.plugin, &folder).iter().enumerate() {
        println!(
            "  {} {}",
            style::accent(&format!("{}.", index + 1)),
            highlight(t!(&step.0, &step.1))
        );
    }
    if let License::Other(spdx) = &plan.plugin.license {
        println!();
        println!(
            "  {}",
            highlight(&tf!(
                "Add the text of `{spdx}` to `{folder}/LICENSE` before publishing.",
                "发布前，请把 `{spdx}` 的文本加入 `{folder}/LICENSE`。"
            ))
        );
    }
    println!();
    println!("  {} {DOCS}/", style::dim(t!("Docs:", "文档:")));
    println!();
}

/// The name of the plugin folder.
fn directory(folder: &Path) -> String {
    folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Shows the parts of `text` between backticks as code.
fn highlight(text: &str) -> String {
    text.split('`')
        .enumerate()
        .map(|(index, part)| {
            if index % 2 == 1 {
                style::code(part)
            } else {
                part.to_owned()
            }
        })
        .collect()
}
