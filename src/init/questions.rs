//! The questions of `wp init`, in the order they are asked.

use std::fs;
use std::path::Path;

use inquire::InquireError;

use crate::lang::t;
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
        t!("Identity", "身份"),
        t!(
            "The id is permanent: Winc uses it to find updates and to keep the user's settings.\n\
             Its last part names the plugin's folder in plugins/ here, the layout Winc Registry expects.",
            "ID 是永久的：Winc 用它查找更新，并保存用户的设置。\n\
             它的最后一段就是 plugins/ 下插件目录的名字，这是 Winc Registry 要求的布局。"
        ),
    );
    let from_id = asker.peek("id").map(default_name);
    let name = asker.text(
        &Question {
            default: from_id.as_deref(),
            placeholder: "Word Count",
            help: t!(
                "shown in Settings → Plugins and in the command palette",
                "显示在设置 → 插件和命令面板中"
            ),
            ..Question::new("name", t!("Plugin name", "插件名称"))
        },
        display_name,
    )?;
    let id = if official {
        let folder = asker.text(
            &Question {
                initial: &slug(&name),
                placeholder: "word-count",
                help: t!(
                    "the folder in plugins/. The id is winc. and the folder name.",
                    "plugins/ 下的目录。ID 是 winc. 加上目录名。"
                ),
                ..Question::new("folder", t!("Plugin folder", "插件目录"))
            },
            new_folder,
        )?;
        format!("winc.{folder}")
    } else {
        asker.text(
            &Question {
                initial: &default_id(&name),
                placeholder: "acme.word-count",
                help: t!(
                    "two or more parts joined by dots, starting with a name you own. winc.* is for \
                     official plugins.",
                    "由点连接的两段或更多段，以你拥有的名称开头。winc.* 留给官方插件。"
                ),
                ..Question::new("id", t!("Plugin id", "插件 ID"))
            },
            new_plugin_id,
        )?
    };
    let description = asker.text(
        &Question {
            default: Some(""),
            help: t!(
                "what the plugin does, shown to users before they turn it on. Optional.",
                "插件的功能，会在用户启用前展示。可不填。"
            ),
            ..Question::new("description", t!("One-line description", "一句话描述"))
        },
        anything,
    )?;

    let code = if official {
        false
    } else {
        asker.section(
            t!("Kind", "类型"),
            t!(
                "A declarative plugin is only a manifest: Winc reads it and runs the programs it names.\n\
                 A code plugin also has a process you write, which can draw pages and react to edits.",
                "声明式插件只有一份清单：Winc 读取它，并运行其中指定的程序。\n\
                 代码插件还有一个由你编写的进程，可以绘制页面并响应编辑。"
            ),
        );
        asker.choose(
            "kind",
            t!("What kind of plugin is it?", "这是哪种插件？"),
            KINDS,
            None,
        )? == 1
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
            t!("Coding agent", "编程 agent"),
            t!(
                "wp writes a guide for your agent at the repository root: the rules its code must follow,\n\
                 how to test and publish, and the plugin reference. A guide that exists is kept.",
                "wp 会在仓库根目录为你的 agent 写一份指南：代码必须遵守的规则、\n\
                 如何测试和发布，以及插件参考。已有的指南会保留。"
            ),
        );
        Agent::from_choice(asker.choose(
            "agent",
            t!(
                "Which coding agent will you use?",
                "你会使用哪个编程 agent？"
            ),
            AGENTS,
            Some(0),
        )?)
    };

    let folder = plugin_folder(&id);
    let repository = if is_empty_repository(&repository_root(&folder)) {
        asker.section(
            t!("Repository", "仓库"),
            t!(
                "This folder is empty, so wp can set up the repository too: a README that lists the plugins,\n\
                 a .gitignore, a GitHub Actions workflow that checks and tests them on every push, and a\n\
                 git repository when there is none.",
                "这个目录是空的，所以 wp 也可以一并设置仓库：列出插件的 README、\n\
                 .gitignore、每次推送时检查并测试插件的 GitHub Actions 工作流，\n\
                 以及在没有 git 仓库时创建一个。"
            ),
        );
        asker.choose(
            "repository",
            t!("Set up the repository too?", "也设置仓库吗？"),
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
    let confirmed = asker.confirm(t!("Create the plugin?", "创建插件吗？"))?;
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
        t!(
            "The README at the repository root lists every plugin in a table. Pick the one for this plugin.",
            "仓库根目录的 README 用表格列出所有插件。请选择这个插件所在的表格。"
        ),
    );
    let options: Vec<(&str, &str, &str)> = sections
        .iter()
        .map(|section| (section.as_str(), section.as_str(), section.as_str()))
        .collect();
    let index = asker.choose(
        "section",
        t!("Which table lists it?", "由哪个表格列出它？"),
        &options,
        None,
    )?;
    let text = fs::read_to_string(root.join("README.md"))
        .map_err(|error| InquireError::Custom(error.to_string().into()))?;
    official::add_row(&text, &sections[index], name, id, description)
        .map(Some)
        .map_err(|error| InquireError::Custom(error.into()))
}

/// Asks for the license of the plugin.
fn ask_license(asker: &mut Asker) -> Answer<License> {
    asker.section(
        t!("License", "许可证"),
        t!(
            "Winc Registry needs a license for every plugin. wp writes its text to LICENSE.",
            "Winc Registry 要求每个插件都有许可证。wp 会把许可证文本写入 LICENSE。"
        ),
    );
    const OPTIONS: Options = &[
        ("MIT", "MIT: short and permissive", "MIT：简短宽松"),
        (
            "Apache-2.0",
            "Apache-2.0: permissive, with a patent grant",
            "Apache-2.0：宽松，附带专利授权",
        ),
        (
            "other",
            "Another license: you add its text to LICENSE",
            "其他许可证：由你把许可证文本添加到 LICENSE",
        ),
    ];
    let index = match asker.take("license") {
        Some(value) => OPTIONS[..2]
            .iter()
            .position(|(key, ..)| key.eq_ignore_ascii_case(value))
            .unwrap_or(2),
        None => asker.select(
            "license",
            t!("Which license?", "选择哪种许可证？"),
            OPTIONS,
            Some(0),
        )?,
    };
    Ok(match index {
        0 => {
            let author = git_user();
            License::Mit(asker.text(
                &Question {
                    default: Some(author.as_str()).filter(|author| !author.is_empty()),
                    help: t!(
                        "your name or your team's, written into LICENSE",
                        "你的名字或团队的名字，会写入 LICENSE"
                    ),
                    ..Question::new("holder", t!("Copyright holder", "版权持有人"))
                },
                text_problem,
            )?)
        }
        1 => License::Apache,
        _ => License::Other(asker.text(
            &Question {
                placeholder: "GPL-3.0-only",
                help: t!(
                    "an SPDX expression such as GPL-3.0-only or MPL-2.0",
                    "SPDX 表达式，如 GPL-3.0-only 或 MPL-2.0"
                ),
                ..Question::new("license", t!("License", "许可证"))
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
        t!("Contributions", "贡献点"),
        t!(
            "Pick everything the plugin adds. Each one gets a working example you can edit.",
            "选择插件要添加的所有内容。每一项都会得到一个可编辑的可用示例。"
        ),
    );
    let picked = asker.pick(
        "add",
        t!("What should it add?", "要添加什么？"),
        ADDS,
        t!("space to tick, enter when done", "空格勾选，完成后按回车"),
        None,
        |picked| {
            if picked.is_empty() {
                Err(t!("Tick at least one.", "至少勾选一项。").to_owned())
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
            t!("Snippets", "代码片段"),
            t!(
                "Snippets live in a JSON file. Winc offers them in the completion list by prefix.",
                "代码片段存放在 JSON 文件中。Winc 会按前缀在补全列表中提供它们。"
            ),
        );
        declarative.snippets = Some(language(
            asker,
            "snippets-language",
            t!("Snippet language", "代码片段的语言"),
            true,
        )?);
    }
    if picked.contains(&2) {
        asker.section(
            t!("Formatter", "格式化器"),
            t!(
                "Winc pipes the document into the formatter and replaces it with the output.",
                "Winc 把文档通过管道交给格式化器，并用输出替换原文档。"
            ),
        );
        declarative.formatter = Some(Tool {
            language: language(
                asker,
                "formatter-language",
                t!("Language to format", "要格式化的语言"),
                false,
            )?,
            words: words(
                asker,
                "formatter",
                t!("Formatter command", "格式化器命令"),
                "prettier --stdin-filepath ${file:path}",
            )?,
        });
    }
    if picked.contains(&3) {
        asker.section(
            t!("Language server", "语言服务器"),
            t!(
                "Winc starts the server for documents of the language and talks LSP over stdio.",
                "Winc 会为该语言的文档启动服务器，并通过标准输入输出使用 LSP 通信。"
            ),
        );
        declarative.language_server = Some(Tool {
            language: language(asker, "server-language", t!("Language", "语言"), false)?,
            words: words(
                asker,
                "server",
                t!("Server command", "服务器命令"),
                "taplo lsp stdio",
            )?,
        });
    }
    if picked.contains(&4) {
        asker.section(
            t!("File type", "文件类型"),
            t!(
                "Files with these extensions open with the language's highlighting and tools.",
                "带这些扩展名的文件会用该语言的高亮和工具打开。"
            ),
        );
        let language = language(
            asker,
            "filetype-language",
            t!("Existing language", "已有语言"),
            false,
        )?;
        let extensions = asker.list(
            &Question {
                placeholder: "conf, cfg",
                ..Question::new("extensions", t!("Extensions", "扩展名"))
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
        t!("Command", "命令"),
        t!(
            "A command starts one program, without a shell. Arguments may use variables such as\n\
             ${file:path}, ${file:dir} and ${project:root}.",
            "命令会启动一个程序，不经过 shell。参数中可以使用变量，如\n\
             ${file:path}、${file:dir} 和 ${project:root}。"
        ),
    );
    let program = asker.text(
        &Question {
            placeholder: "git",
            help: t!(
                "a program on the PATH. The manifest asks permission to start it.",
                "PATH 中的程序。清单会申请启动它的权限。"
            ),
            ..Question::new("program", t!("Program", "程序"))
        },
        program_name,
    )?;
    let args = asker
        .text(
            &Question {
                default: Some(""),
                placeholder: "status --short",
                help: t!(
                    "separated by spaces. Leave empty for none.",
                    "用空格分隔。留空表示没有。"
                ),
                ..Question::new("args", t!("Arguments", "参数"))
            },
            anything,
        )?
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let title = asker.text(
        &Question {
            default: Some(&format!("{name}: Run {program}")),
            help: t!(
                "shown in the command palette and on the button",
                "显示在命令面板和按钮上"
            ),
            ..Question::new("title", t!("Command title", "命令标题"))
        },
        anything,
    )?;
    let terminal = asker.choose(
        "in",
        t!("Where does it run?", "在哪里运行？"),
        PLACES,
        Some(0),
    )? == 0;
    let bar = match asker.choose(
        "button",
        t!("Add a button?", "添加按钮吗？"),
        BUTTONS,
        Some(0),
    )? {
        0 => Some(Bar::Toolbar),
        1 => Some(Bar::Tabs),
        2 => Some(Bar::Status),
        _ => None,
    };
    let key = shortcut(asker, t!("Keyboard shortcut", "快捷键"), "")?;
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
        t!("Process", "进程"),
        t!(
            "Winc starts your program the first time the plugin is needed and exchanges JSON-RPC\n\
             messages with it over standard input and output. Any language works.",
            "Winc 在第一次需要插件时启动你的程序，并通过标准输入输出与它交换 JSON-RPC\n\
             消息。任何语言都可以。"
        ),
    );
    let options: Vec<(&str, &str, &str)> = LANGUAGES
        .iter()
        .map(|(key, english, chinese, _)| (*key, *english, *chinese))
        .collect();
    let runtime = LANGUAGES[asker.choose(
        "language",
        t!("Which language?", "使用哪种语言？"),
        &options,
        None,
    )?]
    .3;
    let command = if runtime == Runtime::Other {
        asker.section(
            t!("Command", "命令"),
            t!(
                "Winc runs this command line without a shell. ${plugin:dir} is the plugin folder. Leave it\n\
                 empty when your own build puts the program in .winc-bin.",
                "Winc 运行这条命令行，不经过 shell。${plugin:dir} 是插件目录。如果你自己的构建\n\
                 把程序放在 .winc-bin 中，请留空。"
            ),
        );
        asker
            .text(
                &Question {
                    default: Some(""),
                    help: t!(
                        "the program and its arguments, separated by spaces",
                        "程序及其参数，用空格分隔"
                    ),
                    ..Question::new(
                        "command",
                        t!("Command that starts the process", "启动进程的命令"),
                    )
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
        t!("Page", "页面"),
        t!(
            "A page is drawn from nodes your process sends: headings, text, buttons, inputs and more.",
            "页面由你的进程发送的节点绘制：标题、文本、按钮、输入框等。"
        ),
    );
    let page = match asker.choose(
        "page",
        t!("Where does it show its interface?", "界面显示在哪里？"),
        PAGES,
        Some(0),
    )? {
        0 => Some(Page::Tab),
        1 => Some(Page::Sidebar),
        2 => Some(Page::Panel),
        3 => Some(Page::Preview(asker.list(
            &Question {
                default: Some("markdown"),
                ..Question::new(
                    "preview-languages",
                    t!("Languages to preview", "要预览的语言"),
                )
            },
            language_or_any_item,
        )?)),
        4 => Some(Page::Viewer(asker.list(
            &Question {
                default: Some("*.csv"),
                ..Question::new("patterns", t!("File name patterns", "文件名模式"))
            },
            pattern,
        )?)),
        _ => None,
    };

    asker.section(
        t!("Capabilities", "能力"),
        t!(
            "Each one adds a field to the manifest and a working handler to the process.\n\
             Permissions are what the user approves when turning the plugin on. Following\n\
             documents and previews need \"file\" for files on disk, so wp adds it for them.",
            "每一项都会在清单中添加一个字段，并在进程中添加一个可用的处理程序。\n\
             权限是用户启用插件时需要批准的内容。跟踪文档和预览需要读取磁盘文件的\n\
             \"file\" 权限，所以 wp 会自动添加。"
        ),
    );
    let needs_trigger = page.is_none();
    let picked = asker.pick(
        "capabilities",
        t!("What else does it need?", "还需要什么？"),
        CAPABILITIES,
        t!(
            "space to tick, enter when done. Ticking none is fine.",
            "空格勾选，完成后按回车。一项都不勾选也可以。"
        ),
        Some(&[]),
        move |picked| {
            let starts = picked
                .iter()
                .any(|index| [ACTION, DOCUMENTS, COMPLETION].contains(index));
            if needs_trigger && !starts {
                Err(t!(
                    "Without a page, pick a shortcut, documents or completion so Winc has a \
                     reason to start the process.",
                    "没有页面时，请选择快捷键、文档或补全，这样 Winc 才有理由启动进程。"
                )
                .to_owned())
            } else {
                Ok(())
            }
        },
    )?;
    let key = if picked.contains(&ACTION) {
        shortcut(asker, t!("Shortcut", "快捷键"), "ctrl+alt+h")?
    } else {
        None
    };
    let completion = picked.contains(&COMPLETION);
    let documents = if picked.contains(&DOCUMENTS) || completion {
        asker.list(
            &Question {
                default: Some("*"),
                ..Question::new(
                    "documents-languages",
                    t!("Languages to follow", "要跟踪的语言"),
                )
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
        t!(
            "an id such as rust, python or markdown, or * for every language",
            "语言 ID，如 rust、python 或 markdown，* 表示所有语言"
        )
    } else {
        t!(
            "an id such as rust, python or markdown",
            "语言 ID，如 rust、python 或 markdown"
        )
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
                help: t!(
                    "the program and its arguments, separated by spaces",
                    "程序及其参数，用空格分隔"
                ),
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
                help: t!(
                    "such as ctrl+alt+h or cmd+shift+r. Leave empty for none.",
                    "如 ctrl+alt+h 或 cmd+shift+r。留空表示没有。"
                ),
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
