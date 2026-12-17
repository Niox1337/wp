//! The questions of `wp init`, in the order they are asked.

use std::path::{Path, PathBuf};

use crate::plugin::{
    Bar, Code, Command, Declarative, FileType, Kind, License, Page, Plugin, Runtime, Tool,
    default_name, registry_id,
};
use crate::winc;

use super::ask::{Answer, Asker, Options, Question, anything};
use super::choices::*;
use super::{Agent, Plan, folder_problem};

/// The Winc versions a plugin supports when `winc --version` is unavailable. Code plugins need a
/// Winc with the code plugin protocol.
const DECLARATIVE_WINC: &str = ">=0.3.601";
const CODE_WINC: &str = ">=0.3.602";

/// Asks every question. Returns `None` when the author declines the final confirmation.
pub fn ask(
    asker: &mut Asker,
    folder: Option<PathBuf>,
    winc_flag: Option<&Path>,
) -> Answer<Option<Plan>> {
    asker.section(
        "Kind",
        "A declarative plugin is only a manifest: Winc reads it and runs the programs it names.\n\
         A code plugin also has a process you write, which can draw pages and react to edits.",
    );
    let code = asker.choose("kind", "What kind of plugin is it?", KINDS, None)? == 1;

    asker.section(
        "Identity",
        "The id is permanent: Winc uses it to find updates and to keep the user's settings.",
    );
    let suggested = folder
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().to_lowercase())
        .filter(|name| registry_id(name))
        .unwrap_or_default();
    let id = asker.text(
        &Question {
            initial: &suggested,
            placeholder: "acme.word-count",
            help: "two or more parts joined by dots, starting with a name you own. winc.* is for \
                   official plugins.",
            ..Question::new("id", "Plugin id")
        },
        plugin_id,
    )?;
    let name = asker.text(
        &Question {
            default: Some(&default_name(&id)),
            help: "shown in Settings → Plugins and in the command palette",
            ..Question::new("name", "Display name")
        },
        display_name,
    )?;
    let description = asker.text(
        &Question {
            default: Some(""),
            help: "what the plugin does, shown to users before they turn it on. Optional.",
            ..Question::new("description", "One-line description")
        },
        anything,
    )?;

    let kind = if code {
        Kind::Code(ask_code(asker)?)
    } else {
        Kind::Declarative(ask_declarative(asker, &name)?)
    };

    let license = ask_license(asker)?;

    asker.section(
        "Coding agent",
        "wp writes a guide for your agent at the repository root: the rules its code must follow,\n\
         how to test and publish, and the plugin reference. A guide that exists is kept.",
    );
    let agent = match asker.choose("agent", "Which coding agent will you use?", AGENTS, Some(0))? {
        0 => Agent::Claude,
        1 => Agent::Others,
        2 => Agent::Both,
        _ => Agent::None,
    };

    asker.section(
        "Folder",
        "wp writes the plugin here. The folder must be new or empty. Winc Registry expects\n\
         each plugin in plugins/<folder> of a public GitHub repository.",
    );
    let folder = match folder {
        Some(folder) => folder,
        None => PathBuf::from(asker.text(
            &Question {
                default: Some(&default_folder(&id)),
                ..Question::new("folder", "Folder")
            },
            folder_check,
        )?),
    };
    if let Some(problem) = folder_problem(&folder) {
        return Err(inquire::InquireError::Custom(problem.into()));
    }
    let flags: Vec<&str> = FLAGS
        .iter()
        .copied()
        .filter(|flag| *flag != "folder")
        .collect();
    asker.finish(&flags)?;

    let (winc, detected) = winc_range(code, winc_flag);
    let plugin = Plugin {
        id,
        name,
        description,
        winc,
        license,
        kind,
    };
    if !asker.quiet() {
        super::summary(&plugin, &folder, agent, detected);
    }
    let confirmed = asker.confirm("Create the plugin?")?;
    Ok(confirmed.then_some(Plan {
        plugin,
        folder,
        agent,
    }))
}

/// Asks for the license of the plugin.
fn ask_license(asker: &mut Asker) -> Answer<License> {
    asker.section(
        "License",
        "Winc Registry needs a license for every plugin. wp writes its text to LICENSE.",
    );
    const OPTIONS: Options = &[
        ("MIT", "MIT: short and permissive"),
        ("Apache-2.0", "Apache-2.0: permissive, with a patent grant"),
        ("other", "Another license: you add its text to LICENSE"),
    ];
    let index = match asker.take("license") {
        Some(value) => OPTIONS[..2]
            .iter()
            .position(|(key, _)| key.eq_ignore_ascii_case(value))
            .unwrap_or(2),
        None => asker.select("license", "Which license?", OPTIONS, Some(0))?,
    };
    Ok(match index {
        0 => {
            let author = std::process::Command::new("git")
                .args(["config", "user.name"])
                .output()
                .ok()
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
                .unwrap_or_default();
            License::Mit(asker.text(
                &Question {
                    default: Some(author.as_str()).filter(|author| !author.is_empty()),
                    help: "your name or your team's, written into LICENSE",
                    ..Question::new("holder", "Copyright holder")
                },
                text_problem,
            )?)
        }
        1 => License::Apache,
        _ => License::Other(asker.text(
            &Question {
                placeholder: "GPL-3.0-only",
                help: "an SPDX expression such as GPL-3.0-only or MPL-2.0",
                ..Question::new("license", "License")
            },
            text_problem,
        )?),
    })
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
fn ask_declarative(asker: &mut Asker, name: &str) -> Answer<Declarative> {
    asker.section(
        "Contributions",
        "Pick everything the plugin adds. Each one gets a working example you can edit.",
    );
    let picked = asker.pick(
        "add",
        "What should it add?",
        ADDS,
        "space to tick, enter when done",
        None,
        |picked| {
            if picked.is_empty() {
                Err("Tick at least one.".to_owned())
            } else {
                Ok(())
            }
        },
    )?;
    let mut declarative = Declarative::default();
    if picked.contains(&0) {
        declarative.command = Some(ask_command(asker, name)?);
    }
    if picked.contains(&1) {
        asker.section(
            "Snippets",
            "Snippets live in a JSON file. Winc offers them in the completion list by prefix.",
        );
        declarative.snippets = Some(language(
            asker,
            "snippets-language",
            "Snippet language",
            true,
        )?);
    }
    if picked.contains(&2) {
        asker.section(
            "Formatter",
            "Winc pipes the document into the formatter and replaces it with the output.",
        );
        declarative.formatter = Some(Tool {
            language: language(asker, "formatter-language", "Language to format", false)?,
            words: words(
                asker,
                "formatter",
                "Formatter command",
                "prettier --stdin-filepath ${file:path}",
            )?,
        });
    }
    if picked.contains(&3) {
        asker.section(
            "Language server",
            "Winc starts the server for documents of the language and talks LSP over stdio.",
        );
        declarative.language_server = Some(Tool {
            language: language(asker, "server-language", "Language", false)?,
            words: words(asker, "server", "Server command", "taplo lsp stdio")?,
        });
    }
    if picked.contains(&4) {
        asker.section(
            "File type",
            "Files with these extensions open with the language's highlighting and tools.",
        );
        let language = language(asker, "filetype-language", "Existing language", false)?;
        let extensions = asker.list(
            &Question {
                placeholder: "conf, cfg",
                ..Question::new("extensions", "Extensions")
            },
            extension,
        )?;
        declarative.file_type = Some(FileType {
            language,
            extensions,
        });
    }
    Ok(declarative)
}

/// Asks about the command of a declarative plugin.
fn ask_command(asker: &mut Asker, name: &str) -> Answer<Command> {
    asker.section(
        "Command",
        "A command starts one program, without a shell. Arguments may use variables such as\n\
         ${file:path}, ${file:dir} and ${project:root}.",
    );
    let program = asker.text(
        &Question {
            placeholder: "git",
            help: "a program on the PATH. The manifest asks permission to start it.",
            ..Question::new("program", "Program")
        },
        program_name,
    )?;
    let args = asker
        .text(
            &Question {
                default: Some(""),
                placeholder: "status --short",
                help: "separated by spaces. Leave empty for none.",
                ..Question::new("args", "Arguments")
            },
            anything,
        )?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let title = asker.text(
        &Question {
            default: Some(&format!("{name}: Run {program}")),
            help: "shown in the command palette and on the button",
            ..Question::new("title", "Command title")
        },
        anything,
    )?;
    let terminal = asker.choose("in", "Where does it run?", PLACES, Some(0))? == 0;
    let bar = match asker.choose("button", "Add a button?", BUTTONS, Some(0))? {
        0 => Some(Bar::Toolbar),
        1 => Some(Bar::Tabs),
        2 => Some(Bar::Status),
        _ => None,
    };
    let key = shortcut(asker, "Keyboard shortcut", "")?;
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
fn ask_code(asker: &mut Asker) -> Answer<Code> {
    asker.section(
        "Process",
        "Winc starts your program the first time the plugin is needed and exchanges JSON-RPC\n\
         messages with it over standard input and output. Any language works.",
    );
    let options: Vec<(&str, &str)> = LANGUAGES
        .iter()
        .map(|(key, label, _)| (*key, *label))
        .collect();
    let runtime = LANGUAGES[asker.choose("language", "Which language?", &options, None)?].2;
    let command = if runtime == Runtime::Other {
        asker.section(
            "Command",
            "Winc runs this command line without a shell. ${plugin:dir} is the plugin folder. Leave it\n\
             empty when your own build puts the program in .winc-bin.",
        );
        asker
            .text(
                &Question {
                    default: Some(""),
                    help: "the program and its arguments, separated by spaces",
                    ..Question::new("command", "Command that starts the process")
                },
                no_control_characters,
            )?
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };

    asker.section(
        "Page",
        "A page is drawn from nodes your process sends: headings, text, buttons, inputs and more.",
    );
    let page = match asker.choose("page", "Where does it show its interface?", PAGES, Some(0))? {
        0 => Some(Page::Tab),
        1 => Some(Page::Sidebar),
        2 => Some(Page::Panel),
        3 => Some(Page::Preview(asker.list(
            &Question {
                default: Some("markdown"),
                ..Question::new("preview-languages", "Languages to preview")
            },
            language_or_any_item,
        )?)),
        4 => Some(Page::Viewer(asker.list(
            &Question {
                default: Some("*.csv"),
                ..Question::new("patterns", "File name patterns")
            },
            pattern,
        )?)),
        _ => None,
    };

    asker.section(
        "Capabilities",
        "Each one adds a field to the manifest and a working handler to the process.\n\
         Permissions are what the user approves when turning the plugin on. Following\n\
         documents and previews need \"file\" for files on disk, so wp adds it for them.",
    );
    let needs_trigger = page.is_none();
    let picked = asker.pick(
        "capabilities",
        "What else does it need?",
        CAPABILITIES,
        "space to tick, enter when done. Ticking none is fine.",
        Some(&[]),
        move |picked| {
            let starts = picked
                .iter()
                .any(|index| [ACTION, DOCUMENTS, COMPLETION].contains(index));
            if needs_trigger && !starts {
                Err(
                    "Without a page, pick a shortcut, documents or completion so Winc has a \
                     reason to start the process."
                        .to_owned(),
                )
            } else {
                Ok(())
            }
        },
    )?;
    let key = if picked.contains(&ACTION) {
        shortcut(asker, "Shortcut", "ctrl+alt+h")?
    } else {
        None
    };
    let completion = picked.contains(&COMPLETION);
    let documents = if picked.contains(&DOCUMENTS) || completion {
        asker.list(
            &Question {
                default: Some("*"),
                ..Question::new("documents-languages", "Languages to follow")
            },
            language_or_any_item,
        )?
    } else {
        Vec::new()
    };
    Ok(Code {
        runtime,
        command,
        page,
        key,
        documents,
        completion,
        file: picked.contains(&FILE),
        edit: picked.contains(&EDIT),
    })
}

/// A language identifier such as `rust`, or `*` when `any` allows every language.
fn language(asker: &mut Asker, flag: &'static str, message: &str, any: bool) -> Answer<String> {
    let help = if any {
        "an id such as rust, python or markdown, or * for every language"
    } else {
        "an id such as rust, python or markdown"
    };
    let question = Question {
        help,
        ..Question::new(flag, message)
    };
    if any {
        asker.text(&question, language_or_any)
    } else {
        asker.text(&question, language_id)
    }
}

/// A command line split into words. The first word is the program.
fn words(
    asker: &mut Asker,
    flag: &'static str,
    message: &str,
    placeholder: &str,
) -> Answer<Vec<String>> {
    Ok(asker
        .text(
            &Question {
                placeholder,
                help: "the program and its arguments, separated by spaces",
                ..Question::new(flag, message)
            },
            command_line,
        )?
        .split_whitespace()
        .map(str::to_owned)
        .collect())
}

/// An optional keyboard shortcut such as `ctrl+alt+h`.
fn shortcut(asker: &mut Asker, message: &str, default: &str) -> Answer<Option<String>> {
    let key = asker
        .text(
            &Question {
                default: Some(default),
                help: "such as ctrl+alt+h or cmd+shift+r. Leave empty for none.",
                ..Question::new("key", message)
            },
            shortcut_keys,
        )?
        .to_lowercase();
    Ok((!key.is_empty()).then_some(key))
}

/// The supported Winc versions: from the Winc program found by [`winc::find`] when there is
/// one. The second value tells whether it came from `winc --version`.
fn winc_range(code: bool, flag: Option<&Path>) -> (String, bool) {
    let installed = winc::find(flag)
        .ok()
        .and_then(|program| winc::version(&program));
    match installed {
        Some(version) => (format!(">={version}"), true),
        None if code => (CODE_WINC.to_owned(), false),
        None => (DECLARATIVE_WINC.to_owned(), false),
    }
}
