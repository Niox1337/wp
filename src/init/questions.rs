//! The questions of `wp init`, in the order they are asked.

use std::fs;
use std::path::Path;

use inquire::InquireError;

use crate::plugin::{
    Bar, CODE_WINC, Code, Command, Declarative, FileType, Kind, License, Page, Plugin, Runtime,
    Tool, default_name, registry_id,
};
use crate::winc;

use super::ask::{Answer, Asker, Options, Question, anything};
use super::choices::*;
use super::official::{self, HOLDER};
use super::{Agent, Plan, is_empty_repository, plugin_folder, root_dir};
use crate::git;
use crate::project::repository_root;

/// The Winc versions a declarative plugin supports when `winc --version` is unavailable.
const DECLARATIVE_WINC: &str = ">=0.3.601";

/// Asks every question. Returns `None` when the author declines the final confirmation.
pub fn ask(asker: &mut Asker, winc_flag: Option<&Path>) -> Answer<Option<Plan>> {
    let official = git::official(&root_dir());
    asker.section(
        "Identity",
        "The id is permanent: Winc uses it to find updates and to keep the user's settings.\n\
         Its last part names the plugin's folder in plugins/ here, the layout Winc Registry expects.",
    );
    let from_id = asker.peek("id").map(default_name);
    let name = asker.text(
        &Question {
            default: from_id.as_deref(),
            placeholder: "Word Count",
            help: "shown in Settings → Plugins and in the command palette",
            ..Question::new("name", "Plugin name")
        },
        display_name,
    )?;
    let id = if official {
        let folder = asker.text(
            &Question {
                initial: &slug(&name),
                placeholder: "word-count",
                help: "the folder in plugins/. The id is winc. and the folder name.",
                ..Question::new("folder", "Plugin folder")
            },
            new_folder,
        )?;
        format!("winc.{folder}")
    } else {
        asker.text(
            &Question {
                initial: &default_id(&name),
                placeholder: "acme.word-count",
                help: "two or more parts joined by dots, starting with a name you own. winc.* is for \
                       official plugins.",
                ..Question::new("id", "Plugin id")
            },
            new_plugin_id,
        )?
    };
    let description = asker.text(
        &Question {
            default: Some(""),
            help: "what the plugin does, shown to users before they turn it on. Optional.",
            ..Question::new("description", "One-line description")
        },
        anything,
    )?;

    let code = if official {
        false
    } else {
        asker.section(
            "Kind",
            "A declarative plugin is only a manifest: Winc reads it and runs the programs it names.\n\
             A code plugin also has a process you write, which can draw pages and react to edits.",
        );
        asker.choose("kind", "What kind of plugin is it?", KINDS, None)? == 1
    };
    let kind = if code {
        Kind::Code(ask_code(asker)?)
    } else {
        Kind::Declarative(ask_declarative(asker, &name)?)
    };

    let license = if official {
        License::Mit(HOLDER.to_owned())
    } else {
        ask_license(asker)?
    };

    let agent = if official {
        Agent::None
    } else {
        asker.section(
            "Coding agent",
            "wp writes a guide for your agent at the repository root: the rules its code must follow,\n\
             how to test and publish, and the plugin reference. A guide that exists is kept.",
        );
        Agent::from_choice(asker.choose(
            "agent",
            "Which coding agent will you use?",
            AGENTS,
            Some(0),
        )?)
    };

    let folder = plugin_folder(&id);
    let repository = if is_empty_repository(&repository_root(&folder)) {
        asker.section(
            "Repository",
            "This folder is empty, so wp can set up the repository too: a README that lists the plugins,\n\
             a .gitignore, a GitHub Actions workflow that checks and tests them on every push, and a\n\
             git repository when there is none.",
        );
        asker.choose(
            "repository",
            "Set up the repository too?",
            REPOSITORY,
            Some(0),
        )? == 0
    } else {
        false
    };
    let readme = if official {
        ask_readme(asker, &name, &id, &description)?
    } else {
        None
    };

    asker.finish(FLAGS)?;

    let (winc, detected) = if official {
        (official::WINC.to_owned(), false)
    } else {
        winc_range(code, winc_flag)
    };
    let plugin = Plugin {
        id,
        name,
        description,
        winc,
        license,
        kind,
        official,
    };
    if !asker.quiet() {
        super::summary(
            &plugin,
            &folder,
            agent,
            repository,
            detected,
            readme.is_some(),
        );
    }
    let confirmed = asker.confirm("Create the plugin?")?;
    Ok(confirmed.then_some(Plan {
        plugin,
        folder,
        agent,
        repository,
        readme,
    }))
}

/// Asks which table of the root `README.md` lists the plugin and returns the README with its row.
/// Returns `None` when the README has no tables of plugins.
fn ask_readme(
    asker: &mut Asker,
    name: &str,
    id: &str,
    description: &str,
) -> Answer<Option<String>> {
    let root = root_dir();
    let sections = official::sections_in(&root);
    if sections.is_empty() {
        return Ok(None);
    }
    asker.section(
        "README",
        "The README at the repository root lists every plugin in a table. Pick the one for this plugin.",
    );
    let options: Vec<(&str, &str)> = sections
        .iter()
        .map(|section| (section.as_str(), section.as_str()))
        .collect();
    let index = asker.choose("section", "Which table lists it?", &options, None)?;
    let text = fs::read_to_string(root.join("README.md"))
        .map_err(|error| InquireError::Custom(error.to_string().into()))?;
    official::add_row(&text, &sections[index], name, id, description)
        .map(Some)
        .map_err(|error| InquireError::Custom(error.into()))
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
            let author = git_user();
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

/// The `user.name` of git, or an empty text.
fn git_user() -> String {
    std::process::Command::new("git")
        .args(["config", "user.name"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// `text` in lowercase with `-` between its words.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .split(|char: char| !char.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// The id suggested for `name`: the git user name and the plugin name in lowercase with `-`
/// between words, or an empty text when they do not make a valid id.
fn default_id(name: &str) -> String {
    let id = format!("{}.{}", slug(&git_user()), slug(name));
    if registry_id(&id) { id } else { String::new() }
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
pub fn language(asker: &mut Asker, flag: &'static str, message: &str, any: bool) -> Answer<String> {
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
pub fn words(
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
pub fn shortcut(asker: &mut Asker, message: &str, default: &str) -> Answer<Option<String>> {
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
