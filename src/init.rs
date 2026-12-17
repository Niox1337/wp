//! `wp init`: asks about a new plugin one question at a time, then writes its folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inquire::validator::Validation;
use inquire::{Confirm, InquireError, MultiSelect, Select, Text};

use crate::development::{DOCS, try_steps};
use crate::plugin::{
    Bar, Code, Command, Declarative, FileType, Kind, License, Page, Plugin, Runtime, Tool,
    default_name, plain_program, registry_id, valid_id,
};
use crate::style;

/// The Winc versions a plugin supports when `winc --version` is unavailable. Code plugins need a
/// Winc with the code plugin protocol.
const DECLARATIVE_WINC: &str = ">=0.3.601";
const CODE_WINC: &str = ">=0.3.602";

type Answer<T> = Result<T, InquireError>;

/// Runs the wizard. `args` are the arguments after `init`: at most one folder.
pub fn run(args: &[String]) -> ExitCode {
    let folder = match args {
        [] => None,
        [folder] if !folder.starts_with('-') => Some(PathBuf::from(folder)),
        _ => {
            eprintln!("{} usage: wp init [FOLDER]", style::error("error:"));
            return ExitCode::from(2);
        }
    };
    inquire::set_global_render_config(style::theme());
    banner();
    let plan = match ask(folder) {
        Ok(Some(plan)) => plan,
        Ok(None) | Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => {
            println!("\n{}", style::dim("Cancelled. Nothing was written."));
            return ExitCode::from(130);
        }
        Err(error) => {
            eprintln!("{} {error}", style::error("error:"));
            return ExitCode::FAILURE;
        }
    };
    match write(&plan) {
        Ok(kept) => {
            report(&plan, &kept);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{} {error}", style::error("error:"));
            ExitCode::FAILURE
        }
    }
}

/// A plugin and the folder it goes into.
struct Plan {
    plugin: Plugin,
    folder: PathBuf,
    agent: Agent,
}

/// The coding agent the author uses, which decides the guide files wp writes.
#[derive(Clone, Copy)]
enum Agent {
    Claude,
    Others,
    Both,
    None,
}

/// The guide for coding agents: rules, wp, testing, publishing and the plugin reference.
const GUIDE: &str = concat!(
    include_str!("../templates/agents.md"),
    include_str!("../templates/docs.md")
);

impl Agent {
    /// The guide files and their content.
    fn files(self) -> Vec<(&'static str, &'static str)> {
        match self {
            Self::Claude => vec![("CLAUDE.md", GUIDE)],
            Self::Others => vec![("AGENTS.md", GUIDE)],
            Self::Both => vec![("AGENTS.md", GUIDE), ("CLAUDE.md", "@AGENTS.md\n")],
            Self::None => Vec::new(),
        }
    }
}

fn banner() {
    println!();
    println!(
        "  {}  {}",
        style::accent("◆ wp"),
        style::bold("New Winc plugin")
    );
    println!(
        "  {}",
        style::dim("Answer a few questions and wp writes a plugin folder that Winc loads as is.")
    );
    println!(
        "  {}",
        style::dim("Use ↑ ↓ to move, space to tick, enter to confirm, esc to cancel.")
    );
}

/// Asks every question. Returns `None` when the author declines the final confirmation.
fn ask(folder: Option<PathBuf>) -> Answer<Option<Plan>> {
    style::section(
        "Kind",
        "A declarative plugin is only a manifest: Winc reads it and runs the programs it names.\n\
         A code plugin also has a process you write, which can draw pages and react to edits.",
    );
    let code = select(
        "What kind of plugin is it?",
        vec![
            "Declarative: commands, snippets, formatters, language servers, file types",
            "Code: your own program that draws pages, follows documents, adds completions",
        ],
    )? == 1;

    style::section(
        "Identity",
        "The id is permanent: Winc uses it to find updates and to keep the user's settings.",
    );
    let suggested = folder
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().to_lowercase())
        .filter(|name| registry_id(name))
        .unwrap_or_default();
    let id = Text::new("Plugin id")
        .with_initial_value(&suggested)
        .with_placeholder("acme.word-count")
        .with_help_message(
            "two or more parts joined by dots, starting with a name you own. winc.* is for \
             official plugins.",
        )
        .with_validator(|id: &str| {
            Ok(if registry_id(id.trim()) {
                Validation::Valid
            } else {
                Validation::Invalid(
                    "Use lowercase letters, digits, - and _ in two or more parts joined by dots."
                        .into(),
                )
            })
        })
        .prompt()?
        .trim()
        .to_owned();
    let name = Text::new("Display name")
        .with_default(&default_name(&id))
        .with_help_message("shown in Settings → Plugins and in the command palette")
        .with_validator(|name: &str| {
            Ok(
                if name.trim().is_empty() || name.chars().any(char::is_control) {
                    Validation::Invalid("The name needs text and no control characters.".into())
                } else {
                    Validation::Valid
                },
            )
        })
        .prompt()?
        .trim()
        .to_owned();
    let description = Text::new("One-line description")
        .with_help_message("what the plugin does, shown to users before they turn it on. Optional.")
        .prompt()?
        .trim()
        .to_owned();

    let kind = if code {
        Kind::Code(ask_code()?)
    } else {
        Kind::Declarative(ask_declarative(&name)?)
    };

    let license = ask_license()?;

    style::section(
        "Coding agent",
        "wp writes a guide for your agent at the repository root: the rules its code must follow,\n\
         how to test and publish, and the plugin reference. A guide that exists is kept.",
    );
    let agent = match select(
        "Which coding agent will you use?",
        vec![
            "Claude Code: CLAUDE.md",
            "Codex, Cursor, Gemini CLI or another agent that reads AGENTS.md",
            "Both: AGENTS.md, and a CLAUDE.md that imports it",
            "None",
        ],
    )? {
        0 => Agent::Claude,
        1 => Agent::Others,
        2 => Agent::Both,
        _ => Agent::None,
    };

    style::section(
        "Folder",
        "wp writes the plugin here. The folder must be new or empty. Winc Registry expects\n\
         each plugin in plugins/<folder> of a public GitHub repository.",
    );
    let folder = match folder {
        Some(folder) => folder,
        None => PathBuf::from(
            Text::new("Folder")
                .with_default(&default_folder(&id))
                .with_validator(|path: &str| {
                    Ok(match folder_problem(Path::new(path.trim())) {
                        Some(problem) => Validation::Invalid(problem.into()),
                        None => Validation::Valid,
                    })
                })
                .prompt()?
                .trim(),
        ),
    };
    if let Some(problem) = folder_problem(&folder) {
        return Err(InquireError::Custom(problem.into()));
    }

    let (winc, detected) = winc_range(code);
    let plugin = Plugin {
        id,
        name,
        description,
        winc,
        license,
        kind,
    };
    summary(&plugin, &folder, agent, detected);
    let confirmed = Confirm::new("Create the plugin?")
        .with_default(true)
        .prompt()?;
    Ok(confirmed.then_some(Plan {
        plugin,
        folder,
        agent,
    }))
}

/// Asks for the license of the plugin.
fn ask_license() -> Answer<License> {
    style::section(
        "License",
        "Winc Registry needs a license for every plugin. wp writes its text to LICENSE.",
    );
    Ok(
        match select(
            "Which license?",
            vec![
                "MIT: short and permissive",
                "Apache-2.0: permissive, with a patent grant",
                "Another license: you add its text to LICENSE",
            ],
        )? {
            0 => {
                let author = std::process::Command::new("git")
                    .args(["config", "user.name"])
                    .output()
                    .ok()
                    .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                    .unwrap_or_default();
                License::Mit(
                    Text::new("Copyright holder")
                        .with_default(&author)
                        .with_help_message("your name or your team's, written into LICENSE")
                        .with_validator(required)
                        .prompt()?
                        .trim()
                        .to_owned(),
                )
            }
            1 => License::Apache,
            _ => License::Other(
                Text::new("License")
                    .with_placeholder("GPL-3.0-only")
                    .with_help_message("an SPDX expression such as GPL-3.0-only or MPL-2.0")
                    .with_validator(required)
                    .prompt()?
                    .trim()
                    .to_owned(),
            ),
        },
    )
}

/// Accepts text that is not blank and has no control characters.
fn required(text: &str) -> Result<Validation, inquire::CustomUserError> {
    Ok(
        if text.trim().is_empty() || text.chars().any(char::is_control) {
            Validation::Invalid("Enter some text, without control characters.".into())
        } else {
            Validation::Valid
        },
    )
}

/// The suggested plugin folder: `plugins/<last part of the id>`, or only the last part when the
/// current folder is already named `plugins`.
fn default_folder(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let inside = std::env::current_dir()
        .ok()
        .is_some_and(|dir| dir.file_name().is_some_and(|name| name == "plugins"));
    if inside {
        last.to_owned()
    } else {
        format!("plugins/{last}")
    }
}

/// Asks what a declarative plugin adds.
fn ask_declarative(name: &str) -> Answer<Declarative> {
    style::section(
        "Contributions",
        "Pick everything the plugin adds. Each one gets a working example you can edit.",
    );
    const COMMAND: &str = "A command that runs a program, with a button or a shortcut";
    const SNIPPETS: &str = "Snippets for a language";
    const FORMATTER: &str = "A formatter for a language";
    const SERVER: &str = "A language server for a language";
    const FILE_TYPE: &str = "File extensions for an existing language";
    let picked = MultiSelect::new(
        "What should it add?",
        vec![COMMAND, SNIPPETS, FORMATTER, SERVER, FILE_TYPE],
    )
    .with_help_message("space to tick, enter when done")
    .with_validator(|picked: &[inquire::list_option::ListOption<&&str>]| {
        Ok(if picked.is_empty() {
            Validation::Invalid("Tick at least one.".into())
        } else {
            Validation::Valid
        })
    })
    .prompt()?;
    let mut declarative = Declarative::default();
    if picked.contains(&COMMAND) {
        declarative.command = Some(ask_command(name)?);
    }
    if picked.contains(&SNIPPETS) {
        style::section(
            "Snippets",
            "Snippets live in a JSON file. Winc offers them in the completion list by prefix.",
        );
        declarative.snippets = Some(language("Snippet language", true)?);
    }
    if picked.contains(&FORMATTER) {
        style::section(
            "Formatter",
            "Winc pipes the document into the formatter and replaces it with the output.",
        );
        declarative.formatter = Some(Tool {
            language: language("Language to format", false)?,
            words: command_line(
                "Formatter command",
                "prettier --stdin-filepath ${file:path}",
            )?,
        });
    }
    if picked.contains(&SERVER) {
        style::section(
            "Language server",
            "Winc starts the server for documents of the language and talks LSP over stdio.",
        );
        declarative.language_server = Some(Tool {
            language: language("Language", false)?,
            words: command_line("Server command", "taplo lsp stdio")?,
        });
    }
    if picked.contains(&FILE_TYPE) {
        style::section(
            "File type",
            "Files with these extensions open with the language's highlighting and tools.",
        );
        let language = language("Existing language", false)?;
        let extensions = list("Extensions", "conf, cfg", |extension| {
            !extension.is_empty() && !extension.contains(['.', '/', '\\', ' '])
        })?;
        declarative.file_type = Some(FileType {
            language,
            extensions,
        });
    }
    Ok(declarative)
}

/// Asks about the command of a declarative plugin.
fn ask_command(name: &str) -> Answer<Command> {
    style::section(
        "Command",
        "A command starts one program, without a shell. Arguments may use variables such as\n\
         ${file:path}, ${file:dir} and ${project:root}.",
    );
    let program = Text::new("Program")
        .with_placeholder("git")
        .with_help_message("a program on the PATH. The manifest asks permission to start it.")
        .with_validator(|program: &str| {
            Ok(if plain_program(program.trim()) {
                Validation::Valid
            } else {
                Validation::Invalid("Use a program name: letters, digits and . _ - +".into())
            })
        })
        .prompt()?
        .trim()
        .to_owned();
    let args = Text::new("Arguments")
        .with_placeholder("status --short")
        .with_help_message("separated by spaces. Leave empty for none.")
        .prompt()?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let title = Text::new("Command title")
        .with_default(&format!("{name}: Run {program}"))
        .with_help_message("shown in the command palette and on the button")
        .prompt()?
        .trim()
        .to_owned();
    let terminal = select(
        "Where does it run?",
        vec![
            "In a terminal tab, so the user sees the output",
            "In the background, output goes to the log",
        ],
    )? == 0;
    let bar = match select(
        "Add a button?",
        vec![
            "On the plugin toolbar below the tab bar",
            "At the right end of the tab bar",
            "On the status bar",
            "No button",
        ],
    )? {
        0 => Some(Bar::Toolbar),
        1 => Some(Bar::Tabs),
        2 => Some(Bar::Status),
        _ => None,
    };
    let key = shortcut("Keyboard shortcut", "")?;
    Ok(Command {
        title,
        program,
        args,
        terminal,
        bar,
        key,
    })
}

/// Asks about the process and capabilities of a code plugin.
fn ask_code() -> Answer<Code> {
    style::section(
        "Process",
        "Winc starts your program the first time the plugin is needed and exchanges JSON-RPC\n\
         messages with it over standard input and output. Any language works.",
    );
    let runtime = match select(
        "Which language?",
        vec![
            "Python 3: a single main.py, no build step",
            "Node.js: a single main.js, no build step",
            "Rust: a cargo package, built with cargo build --release",
        ],
    )? {
        0 => Runtime::Python,
        1 => Runtime::Node,
        _ => Runtime::Rust,
    };

    style::section(
        "Page",
        "A page is drawn from nodes your process sends: headings, text, buttons, inputs and more.",
    );
    let page = match select(
        "Where does it show its interface?",
        vec![
            "A tab, opened from a button on the tab bar",
            "A view in the sidebar",
            "A panel at the bottom of the window",
            "A live preview next to documents of some languages",
            "A viewer that opens files by name, like *.csv",
            "No page: it works through shortcuts or documents",
        ],
    )? {
        0 => Some(Page::Tab),
        1 => Some(Page::Sidebar),
        2 => Some(Page::Panel),
        3 => Some(Page::Preview(languages(
            "Languages to preview",
            "markdown",
        )?)),
        4 => Some(Page::Viewer(list(
            "File name patterns",
            "*.csv",
            |pattern| !pattern.is_empty() && !pattern.contains(['/', '\\', ':']),
        )?)),
        _ => None,
    };

    style::section(
        "Capabilities",
        "Each one adds a field to the manifest and a working handler to the process.\n\
         Permissions are what the user approves when turning the plugin on. Following\n\
         documents and previews need \"file\" for files on disk, so wp adds it for them.",
    );
    const ACTION: &str = "A keyboard shortcut that sends an action to the process";
    const DOCUMENTS: &str = "Follow open documents of some languages";
    const COMPLETION: &str = "Add items to the completion list";
    const FILE: &str = "Read and write files in the workspace (permission \"file\")";
    const EDIT: &str = "Change documents through the editor (permission \"edit\")";
    let needs_trigger = page.is_none();
    let picked = MultiSelect::new(
        "What else does it need?",
        vec![ACTION, DOCUMENTS, COMPLETION, FILE, EDIT],
    )
    .with_help_message("space to tick, enter when done. Ticking none is fine.")
    .with_validator(move |picked: &[inquire::list_option::ListOption<&&str>]| {
        let starts = picked
            .iter()
            .any(|option| [ACTION, DOCUMENTS, COMPLETION].contains(option.value));
        Ok(if needs_trigger && !starts {
            Validation::Invalid(
                "Without a page, tick a shortcut, documents or completion so Winc has a reason \
                 to start the process."
                    .into(),
            )
        } else {
            Validation::Valid
        })
    })
    .prompt()?;
    let key = if picked.contains(&ACTION) {
        shortcut("Shortcut", "ctrl+alt+h")?
    } else {
        None
    };
    let completion = picked.contains(&COMPLETION);
    let documents = if picked.contains(&DOCUMENTS) || completion {
        languages("Languages to follow", "*")?
    } else {
        Vec::new()
    };
    Ok(Code {
        runtime,
        page,
        key,
        documents,
        completion,
        file: picked.contains(&FILE),
        edit: picked.contains(&EDIT),
    })
}

/// A single choice. Returns the index of the picked option.
fn select(message: &str, options: Vec<&str>) -> Answer<usize> {
    let picked = Select::new(message, options.clone())
        .with_vim_mode(true)
        .prompt()?;
    Ok(options
        .iter()
        .position(|option| *option == picked)
        .unwrap_or_default())
}

/// A language identifier such as `rust`, or `*` when `any` allows every language.
fn language(message: &str, any: bool) -> Answer<String> {
    let help = if any {
        "an id such as rust, python or markdown, or * for every language"
    } else {
        "an id such as rust, python or markdown"
    };
    Ok(Text::new(message)
        .with_help_message(help)
        .with_validator(move |text: &str| {
            let text = text.trim();
            Ok(if (any && text == "*") || valid_id(text) {
                Validation::Valid
            } else {
                Validation::Invalid("Use a language id: lowercase letters, digits, . - _".into())
            })
        })
        .prompt()?
        .trim()
        .to_owned())
}

/// Comma separated language identifiers, or `*` for every language.
fn languages(message: &str, default: &str) -> Answer<Vec<String>> {
    list(message, default, |item| item == "*" || valid_id(item))
}

/// A comma separated list whose every item passes `valid`.
fn list(message: &str, default: &str, valid: fn(&str) -> bool) -> Answer<Vec<String>> {
    let text = Text::new(message)
        .with_default(default)
        .with_help_message("separate several with commas")
        .with_validator(move |text: &str| {
            let items: Vec<&str> = text.split(',').map(str::trim).collect();
            Ok(if items.iter().all(|item| valid(item)) {
                Validation::Valid
            } else {
                Validation::Invalid("One of the items is not valid here.".into())
            })
        })
        .prompt()?;
    let mut items: Vec<String> = Vec::new();
    for item in text.split(',').map(str::trim) {
        if !items.iter().any(|known| known == item) {
            items.push(item.to_owned());
        }
    }
    Ok(items)
}

/// A command line split into words. The first word is the program.
fn command_line(message: &str, placeholder: &str) -> Answer<Vec<String>> {
    Ok(Text::new(message)
        .with_placeholder(placeholder)
        .with_help_message("the program and its arguments, separated by spaces")
        .with_validator(|text: &str| {
            Ok(if text.trim().is_empty() {
                Validation::Invalid("Enter the command line.".into())
            } else {
                Validation::Valid
            })
        })
        .prompt()?
        .split_whitespace()
        .map(str::to_owned)
        .collect())
}

/// An optional keyboard shortcut such as `ctrl+alt+h`.
fn shortcut(message: &str, default: &str) -> Answer<Option<String>> {
    let key = Text::new(message)
        .with_default(default)
        .with_help_message("such as ctrl+alt+h or cmd+shift+r. Leave empty for none.")
        .with_validator(|key: &str| {
            let key = key.trim();
            Ok(if key.is_empty() || !key.contains(char::is_whitespace) {
                Validation::Valid
            } else {
                Validation::Invalid("Write the keys joined with +, without spaces.".into())
            })
        })
        .prompt()?
        .trim()
        .to_lowercase();
    Ok((!key.is_empty()).then_some(key))
}

/// Why `folder` cannot take a new plugin, or `None` when it can.
fn folder_problem(folder: &Path) -> Option<String> {
    if folder.as_os_str().is_empty() {
        return Some("Enter a folder.".to_owned());
    }
    match fs::read_dir(folder) {
        Ok(mut entries) => entries
            .next()
            .is_some()
            .then(|| format!("{} is not empty.", folder.display())),
        Err(_) if folder.exists() => Some(format!("{} is not a folder.", folder.display())),
        Err(_) => None,
    }
}

/// The supported Winc versions: from the installed `winc` when there is one. The second value
/// tells whether it came from `winc --version`.
fn winc_range(code: bool) -> (String, bool) {
    let installed = std::process::Command::new("winc")
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| {
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            let version = text.split_whitespace().nth(1)?.to_owned();
            version
                .split('.')
                .all(|part| part.parse::<u32>().is_ok())
                .then_some(version)
        });
    match installed {
        Some(version) => (format!(">={version}"), true),
        None if code => (CODE_WINC.to_owned(), false),
        None => (DECLARATIVE_WINC.to_owned(), false),
    }
}

/// Prints what wp is about to write.
fn summary(plugin: &Plugin, folder: &Path, agent: Agent, detected: bool) {
    style::section("Summary", "");
    let row =
        |label: &str, value: &str| println!("  {} {value}", style::dim(&format!("{label:<8}")));
    row("id", &style::bold(&plugin.id));
    row("name", &plugin.name);
    row("license", plugin.license.spdx());
    row("folder", &style::code(&folder.display().to_string()));
    let root = repository_root(folder);
    let guides: Vec<String> = (agent.files().iter())
        .map(|(name, _)| root.join(name).display().to_string())
        .collect();
    if !guides.is_empty() {
        row("agent", &style::code(&guides.join(", ")));
    }
    let source = if detected {
        "from winc --version"
    } else {
        "winc was not found on the PATH"
    };
    row(
        "winc",
        &format!("{}  {}", plugin.winc, style::dim(&format!("({source})"))),
    );
    match &plugin.kind {
        Kind::Declarative(declarative) => {
            row("kind", "declarative");
            let programs = declarative.programs();
            if !programs.is_empty() {
                row("starts", &programs.join(", "));
            }
        }
        Kind::Code(code) => {
            row("kind", "code");
            row("entry", code.runtime.entry());
        }
    }
    println!();
}

/// Writes every file of the plan. Nothing is written when the folder is taken.
/// Writes every file of the plan and returns the agent guides that were kept because they
/// already exist.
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
    Ok(kept)
}

/// The repository root: the folder above `plugins/` when the plugin is in one, otherwise the
/// plugin folder.
fn repository_root(folder: &Path) -> PathBuf {
    match folder.parent() {
        Some(parent) if parent.file_name().is_some_and(|name| name == "plugins") => {
            match parent.parent() {
                Some(root) if !root.as_os_str().is_empty() => root.to_path_buf(),
                _ => PathBuf::new(),
            }
        }
        _ => folder.to_path_buf(),
    }
}

/// Prints the files written and the steps to try the plugin.
fn report(plan: &Plan, kept: &[PathBuf]) {
    let folder = plan.folder.display().to_string();
    style::section("Created", "");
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
                style::dim("kept, it already exists")
            );
        } else {
            println!(
                "  {} {}",
                style::ok("+"),
                style::code(&path.display().to_string())
            );
        }
    }
    style::section(
        "Next steps",
        "DEVELOPMENT.md in the folder has these steps, how to publish the plugin and links\n\
         for everything it uses.",
    );
    for (index, step) in try_steps(&plan.plugin, &folder).iter().enumerate() {
        println!(
            "  {} {}",
            style::accent(&format!("{}.", index + 1)),
            highlight(step)
        );
    }
    if let License::Other(spdx) = &plan.plugin.license {
        println!();
        println!(
            "  {}",
            highlight(&format!(
                "Add the text of `{spdx}` to `{folder}/LICENSE` before publishing."
            ))
        );
    }
    println!();
    println!("  {} {DOCS}/", style::dim("Docs:"));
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
