//! The questions of `wp init`, in the order they are asked.

use std::fs;
use std::path::Path;

use inquire::InquireError;

use crate::git;
use crate::lang::t;
use crate::plugin::{
    Bar, CODE_WINC, Code, Command, Declarative, FileType, Kind, License, Localization, Page,
    Plugin, Runtime, Tool, default_name, language_tag, localization_winc, registry_id,
};
use crate::{version, winc};

use super::ask::{Answer, Asker, Mode, Options, Question, anything};
use super::choices::*;
use super::official::{self, HOLDER};
use super::{Agent, Plan, is_empty_repository, plugin_folder, root_dir};

/// The Winc versions a declarative plugin supports when `winc --version` is unavailable.
const DECLARATIVE_WINC: &str = ">=0.3.601";

/// Asks for the plugin and reviews the plan before writing any files.
pub fn ask(asker: &mut Asker, winc_flag: Option<&Path>) -> Answer<Option<Plan>> {
    let root = root_dir();
    let official = git::official(&root);
    let start = if asker.interactive()
        && ["kind", "add", "page", "capabilities"]
            .iter()
            .all(|flag| asker.peek(flag).is_none())
    {
        let options: Vec<_> = START
            .iter()
            .take(if official {
                ADDS.len() + 1
            } else {
                START.len()
            })
            .filter(|entry| !(official && entry.0 == "localization"))
            .copied()
            .collect();
        let choice = asker.select(
            "kind",
            t!("What do you want to make?", "你想做什么？"),
            &options,
            None,
        )?;
        Some(options[choice].0)
    } else {
        None
    };

    let name = ask_name(asker, "")?;
    asker.mode = Mode::Defaults;
    let id = ask_id(asker, official, &name, None)?;
    let description = ask_description(asker, "")?;
    let page = PAGES.iter().position(|p| Some(p.0) == start);
    let code = match start {
        Some(choice) => page.is_some() || choice == "other",
        None if official => false,
        None => {
            asker.choose(
                "kind",
                t!("What kind of plugin is it?", "这是哪种插件？"),
                KINDS,
                None,
            )? == 1
        }
    };
    let mut custom_title = asker.peek("title").is_some();
    let kind = if code {
        let (runtime, command) = process(asker, None)?;
        if start == Some("other") {
            asker.mode = Mode::Prompt;
        }
        let code = interface(asker, runtime, command, page, None)?;
        asker.mode = Mode::Defaults;
        Kind::Code(code)
    } else {
        let single = ADDS.iter().position(|a| Some(a.0) == start);
        Kind::Declarative(ask_declarative(
            asker,
            &name,
            official,
            single,
            None,
            &mut custom_title,
        )?)
    };
    let (license, agent) = if official {
        (License::Mit(HOLDER.to_owned()), Agent::None)
    } else {
        (ask_license(asker, None)?, ask_agent(asker, Agent::Both)?)
    };
    let folder = plugin_folder(&id);
    let empty = is_empty_repository(&root);
    let repository = empty && ask_repository(asker, true)?;
    let sections = if official {
        official::sections_in(&root)
    } else {
        Vec::new()
    };
    let mut section = if sections.is_empty() {
        None
    } else {
        Some(ask_section(asker, &sections, None)?)
    };
    let readme = table_row(&sections, section, &name, &id, &description)?;
    asker.finish(FLAGS)?;
    let (winc, detected) = if official {
        (official::WINC.to_owned(), false)
    } else {
        let localization = match &kind {
            Kind::Declarative(d) => d.localization.as_ref().map(|l| localization_winc(&l.tag)),
            Kind::Code(_) => None,
        };
        winc_range(code, localization, winc_flag)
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
    let mut plan = Plan {
        plugin,
        folder,
        agent,
        repository,
        readme,
    };
    asker.mode = Mode::Edit;
    loop {
        if asker.interactive() || !asker.quiet() {
            super::summary(
                asker,
                &plan,
                empty,
                detected,
                section.map(|i| sections[i].as_str()),
            );
        }
        match asker.select(
            "create",
            t!("Create the plugin?", "创建插件吗？"),
            &[
                ("create", "Create", "创建"),
                ("change", "Change something", "修改某一项"),
                ("cancel", "Cancel", "取消"),
            ],
            Some(0),
        )? {
            0 => return Ok(Some(plan)),
            1 => (),
            _ => return Ok(None),
        }
        let item = change_item(asker, &plan, empty)?;
        let plugin = &mut plan.plugin;
        match (item, &mut plugin.kind) {
            ("name", kind) => {
                let derived = !official && plugin.id == default_id(&plugin.name);
                plugin.name = ask_name(asker, &plugin.name)?;
                let current = (!derived).then_some(plugin.id.as_str());
                plugin.id = ask_id(asker, official, &plugin.name, current)?;
                plan.folder = plugin_folder(&plugin.id);
                if !custom_title
                    && let Kind::Declarative(d) = kind
                    && let Some(cmd) = &mut d.command
                {
                    cmd.title = command_title(&plugin.name, &cmd.program);
                }
            }
            ("description", _) => plugin.description = ask_description(asker, &plugin.description)?,
            ("command" | "add", Kind::Declarative(d)) => {
                let single = (item == "command").then_some(0);
                *d = ask_declarative(
                    asker,
                    &plugin.name,
                    official,
                    single,
                    Some(d),
                    &mut custom_title,
                )?;
            }
            ("language", Kind::Code(c)) => (c.runtime, c.command) = process(asker, Some(c))?,
            ("page", Kind::Code(c)) => {
                *c = interface(
                    asker,
                    c.runtime,
                    std::mem::take(&mut c.command),
                    None,
                    Some(c),
                )?;
            }
            ("license", _) => plugin.license = ask_license(asker, Some(&plugin.license))?,
            ("agent", _) => plan.agent = ask_agent(asker, plan.agent)?,
            ("repository", _) => plan.repository = ask_repository(asker, plan.repository)?,
            ("section", _) => section = Some(ask_section(asker, &sections, section)?),
            _ => unreachable!(),
        }
        plan.readme = table_row(
            &sections,
            section,
            &plugin.name,
            &plugin.id,
            &plugin.description,
        )?;
    }
}

/// Asks which part of the plan to change.
fn change_item(asker: &mut Asker, plan: &Plan, empty: bool) -> Answer<&'static str> {
    let plugin = &plan.plugin;
    let mut items = vec![
        ("name", "Name and id", "名称和 ID"),
        ("description", "Description", "描述"),
    ];
    match &plugin.kind {
        Kind::Declarative(d) if d.command.is_some() && contributions(d).len() == 1 => {
            items.push(("command", "Command", "命令"))
        }
        Kind::Declarative(_) => items.push(("add", "Contributions", "贡献点")),
        Kind::Code(_) => items.extend([
            ("language", "Process", "进程"),
            ("page", "Page and capabilities", "页面和能力"),
        ]),
    }
    if !plugin.official {
        items.extend([
            ("license", "License", "许可证"),
            ("agent", "Coding agent", "编程 agent"),
        ]);
    }
    if empty {
        items.push(("repository", "Repository", "仓库"));
    }
    if plan.readme.is_some() {
        items.push(("section", "README table", "README 表格"));
    }
    let item = asker.select(
        "change",
        t!("What do you want to change?", "要修改什么？"),
        &items,
        None,
    )?;
    Ok(items[item].0)
}

fn ask_name(asker: &mut Asker, current: &str) -> Answer<String> {
    let from_id = asker.peek("id").map(default_name);
    asker.text(
        &Question {
            initial: current,
            default: from_id.as_deref(),
            placeholder: "Word Count",
            help: t!(
                "shown in Settings → Plugins and in the command palette",
                "显示在设置 → 插件和命令面板中"
            ),
            ..Question::new("name", t!("Plugin name", "插件名称"))
        },
        display_name,
    )
}

fn ask_id(asker: &mut Asker, official: bool, name: &str, current: Option<&str>) -> Answer<String> {
    if official {
        let folder = asker.text(
            &Question {
                initial: current
                    .and_then(|id| id.strip_prefix("winc."))
                    .unwrap_or(&slug(name)),
                placeholder: "word-count",
                help: t!(
                    "the folder in plugins/. The id is winc. and the folder name.",
                    "plugins/ 下的目录。ID 是 winc. 加上目录名。"
                ),
                ..Question::new("folder", t!("Plugin folder", "插件目录"))
            },
            new_folder,
        )?;
        Ok(format!("winc.{folder}"))
    } else {
        asker.text(
            &Question {
                initial: current.unwrap_or(&default_id(name)),
                placeholder: "acme.word-count",
                help: t!(
                    "two or more parts joined by dots, starting with a name you own. winc.* is for \
                     official plugins.",
                    "由点连接的两段或更多段，以你拥有的名称开头。winc.* 留给官方插件。"
                ),
                ..Question::new("id", t!("Plugin id", "插件 ID"))
            },
            new_plugin_id,
        )
    }
}

fn ask_description(asker: &mut Asker, current: &str) -> Answer<String> {
    asker.text(
        &Question {
            initial: current,
            default: Some(""),
            ..Question::new("description", t!("One-line description", "一句话描述"))
        },
        anything,
    )
}

fn ask_agent(asker: &mut Asker, current: Agent) -> Answer<Agent> {
    asker
        .choose(
            "agent",
            t!(
                "Which coding agent will you use?",
                "你会使用哪个编程 agent？"
            ),
            AGENTS,
            Some(current as usize),
        )
        .map(Agent::from_choice)
}

fn ask_repository(asker: &mut Asker, current: bool) -> Answer<bool> {
    Ok(asker.choose(
        "repository",
        t!("Set up the repository too?", "也设置仓库吗？"),
        REPOSITORY,
        Some(usize::from(!current)),
    )? == 0)
}

fn ask_section(asker: &mut Asker, sections: &[String], current: Option<usize>) -> Answer<usize> {
    let options: Vec<_> = sections
        .iter()
        .map(|s| (s.as_str(), s.as_str(), s.as_str()))
        .collect();
    asker.choose(
        "section",
        t!("Which README table?", "选择哪个 README 表格？"),
        &options,
        current,
    )
}

/// The text of the root `README.md` with the row of the plugin in the chosen table.
fn table_row(
    sections: &[String],
    section: Option<usize>,
    name: &str,
    id: &str,
    description: &str,
) -> Answer<Option<String>> {
    let Some(index) = section else {
        return Ok(None);
    };
    let text = fs::read_to_string(root_dir().join("README.md"))
        .map_err(|error| InquireError::Custom(error.to_string().into()))?;
    official::add_row(&text, &sections[index], name, id, description)
        .map(Some)
        .map_err(|error| InquireError::Custom(error.into()))
}

/// Asks for the license of the plugin.
fn ask_license(asker: &mut Asker, current: Option<&License>) -> Answer<License> {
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
            Some(match current {
                Some(License::Apache) => 1,
                Some(License::Other(_)) => 2,
                _ => 0,
            }),
        )?,
    };
    Ok(match index {
        0 => {
            let author = git_user();
            License::Mit(asker.text(
                &Question {
                    initial: match current {
                        Some(License::Mit(holder)) => holder,
                        _ => "",
                    },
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
                initial: match current {
                    Some(License::Other(text)) => text,
                    _ => "",
                },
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

/// The contributions of `d`, as indexes of [`ADDS`].
fn contributions(d: &Declarative) -> Vec<usize> {
    [
        d.command.is_some(),
        d.snippets.is_some(),
        d.formatter.is_some(),
        d.language_server.is_some(),
        d.file_type.is_some(),
        d.localization.is_some(),
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, on)| on.then_some(i))
    .collect()
}

/// Asks what a declarative plugin adds. `single` is the contribution that is already chosen.
fn ask_declarative(
    asker: &mut Asker,
    name: &str,
    official: bool,
    single: Option<usize>,
    current: Option<&Declarative>,
    custom_title: &mut bool,
) -> Answer<Declarative> {
    let picked = if let Some(index) = single {
        vec![index]
    } else {
        asker.pick(
            "add",
            t!("What should it add?", "要添加什么？"),
            if official {
                &ADDS[..ADDS.len() - 1]
            } else {
                ADDS
            },
            t!("space to tick, enter when done", "空格勾选，完成后按回车"),
            current.map(contributions).as_deref(),
            |picked| {
                if picked.is_empty() {
                    Err(t!("Tick at least one.", "至少勾选一项。").to_owned())
                } else {
                    Ok(())
                }
            },
        )?
    };
    let mut declarative = Declarative::default();
    if picked.contains(&0) {
        declarative.command = Some(ask_command(
            asker,
            name,
            current.and_then(|d| d.command.as_ref()),
            custom_title,
        )?);
    }
    if picked.contains(&1) {
        declarative.snippets = Some(ask_language(
            asker,
            "snippets-language",
            t!("Snippet language", "代码片段的语言"),
            true,
            current
                .and_then(|d| d.snippets.as_deref())
                .unwrap_or_default(),
        )?);
    }
    if picked.contains(&2) {
        let old = current.and_then(|d| d.formatter.as_ref());
        declarative.formatter = Some(Tool {
            language: ask_language(
                asker,
                "formatter-language",
                t!("Language to format", "要格式化的语言"),
                false,
                old.map_or("", |t| &t.language),
            )?,
            words: ask_words(
                asker,
                "formatter",
                t!("Formatter command", "格式化器命令"),
                "prettier --stdin-filepath ${file:path}",
                &old.map(|t| t.words.join(" ")).unwrap_or_default(),
            )?,
        });
    }
    if picked.contains(&3) {
        let old = current.and_then(|d| d.language_server.as_ref());
        declarative.language_server = Some(Tool {
            language: ask_language(
                asker,
                "server-language",
                t!("Server language", "服务器的语言"),
                false,
                old.map_or("", |t| &t.language),
            )?,
            words: ask_words(
                asker,
                "server",
                t!("Server command", "服务器命令"),
                "taplo lsp stdio",
                &old.map(|t| t.words.join(" ")).unwrap_or_default(),
            )?,
        });
    }
    if picked.contains(&4) {
        let old = current.and_then(|d| d.file_type.as_ref());
        let language = ask_language(
            asker,
            "filetype-language",
            t!("Existing language", "已有语言"),
            false,
            old.map_or("", |t| &t.language),
        )?;
        let extensions = asker.list(
            &Question {
                initial: &old.map(|t| t.extensions.join(", ")).unwrap_or_default(),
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
    if picked.contains(&5) {
        let old = current.and_then(|d| d.localization.as_ref());
        let tag = asker.text(
            &Question {
                initial: old.map_or("", |l| &l.tag),
                placeholder: "ja",
                help: t!(
                    "a BCP 47 tag such as ja, fr or pt-BR",
                    "BCP 47 语言标签，如 ja、fr 或 pt-BR"
                ),
                ..Question::new("localization-id", t!("Language tag", "语言标签"))
            },
            interface_language,
        )?;
        let name = asker.text(
            &Question {
                initial: old.map_or("", |l| &l.name),
                placeholder: "日本語",
                help: t!(
                    "the name written in that language, shown in the language menu of Winc",
                    "用该语言书写的名称，显示在 Winc 的语言菜单中"
                ),
                ..Question::new("localization-name", t!("Language name", "语言名称"))
            },
            text_problem,
        )?;
        declarative.localization = Some(Box::new(Localization {
            tag: language_tag(&tag).unwrap_or(tag),
            name,
        }));
    }
    Ok(declarative)
}

fn command_title(name: &str, program: &str) -> String {
    format!("{name}: Run {program}")
}

/// Asks about the command of a declarative plugin.
fn ask_command(
    asker: &mut Asker,
    name: &str,
    current: Option<&Command>,
    custom_title: &mut bool,
) -> Answer<Command> {
    let (program, args) = if asker.interactive()
        && asker.mode == Mode::Defaults
        && asker.peek("program").is_none()
        && asker.peek("args").is_none()
    {
        let line = asker.text(
            &Question {
                placeholder: "git status --short",
                help: t!(
                    "program and arguments, separated by spaces, without a shell",
                    "程序和参数用空格分隔，不经过 shell"
                ),
                ..Question::new("program", t!("Command to run", "要运行的命令"))
            },
            |line| program_name(line.split_whitespace().next().unwrap_or_default()),
        )?;
        let mut words = line.split_whitespace().map(str::to_owned);
        (words.next().unwrap_or_default(), words.collect())
    } else {
        let program = asker.text(
            &Question {
                initial: current.map_or("", |c| &c.program),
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
                    initial: &current.map(|c| c.args.join(" ")).unwrap_or_default(),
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
        (program, args)
    };
    let suggested = command_title(name, &program);
    let title = asker.text(
        &Question {
            initial: current.filter(|_| *custom_title).map_or("", |c| &c.title),
            placeholder: &suggested,
            default: Some(""),
            help: t!(
                "shown in the command palette and on the button",
                "显示在命令面板和按钮上"
            ),
            ..Question::new("title", t!("Command title", "命令标题"))
        },
        anything,
    )?;
    if asker.mode == Mode::Edit {
        *custom_title = !title.is_empty();
    }
    let title = if *custom_title { title } else { suggested };
    let terminal = asker.choose(
        "in",
        t!("Where does it run?", "在哪里运行？"),
        PLACES,
        Some(usize::from(current.is_some_and(|c| !c.terminal))),
    )? == 0;
    let bar = match asker.choose(
        "button",
        t!("Add a button?", "添加按钮吗？"),
        BUTTONS,
        Some(match current.map(|c| c.bar) {
            Some(Some(Bar::Tabs)) => 1,
            Some(Some(Bar::Status)) => 2,
            Some(None) => 3,
            _ => 0,
        }),
    )? {
        0 => Some(Bar::Toolbar),
        1 => Some(Bar::Tabs),
        2 => Some(Bar::Status),
        _ => None,
    };
    let key = ask_shortcut(
        asker,
        t!("Keyboard shortcut", "快捷键"),
        "",
        current.and_then(|c| c.key.as_deref()).unwrap_or_default(),
    )?;
    Ok(Command {
        title,
        program,
        args,
        terminal,
        bar,
        key,
    })
}

/// Asks for the language of the process and the command that starts it.
fn process(asker: &mut Asker, current: Option<&Code>) -> Answer<(Runtime, Vec<String>)> {
    let options: Vec<(&str, &str, &str)> = LANGUAGES
        .iter()
        .map(|(key, english, chinese, _)| (*key, *english, *chinese))
        .collect();
    let runtime = LANGUAGES[asker.choose(
        "language",
        t!("Which language?", "使用哪种语言？"),
        &options,
        current.and_then(|c| LANGUAGES.iter().position(|l| l.3 == c.runtime)),
    )?]
    .3;
    let command = if runtime == Runtime::Other {
        asker
            .text(
                &Question {
                    initial: &current.map(|c| c.command.join(" ")).unwrap_or_default(),
                    default: (!asker.interactive()).then_some(""),
                    help: t!(
                        "leave empty for a program in .winc-bin",
                        "若程序在 .winc-bin 中，请留空"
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

    Ok((runtime, command))
}

/// Asks for the page and the capabilities of a code plugin.
fn interface(
    asker: &mut Asker,
    runtime: Runtime,
    command: Vec<String>,
    position: Option<usize>,
    current: Option<&Code>,
) -> Answer<Code> {
    let old_page = current.and_then(|c| c.page.as_ref());
    let position = if let Some(index) = position {
        index
    } else {
        asker.choose(
            "page",
            t!("Where does it show its interface?", "界面显示在哪里？"),
            PAGES,
            Some(match old_page {
                Some(Page::Sidebar) => 1,
                Some(Page::Section) => 2,
                Some(Page::Panel) => 3,
                Some(Page::Dock) => 4,
                Some(Page::Preview(_)) => 5,
                Some(Page::Viewer(_)) => 6,
                None if current.is_some() => 7,
                _ => 0,
            }),
        )?
    };
    let page = match position {
        0 => Some(Page::Tab),
        1 => Some(Page::Sidebar),
        2 => Some(Page::Section),
        3 => Some(Page::Panel),
        4 => Some(Page::Dock),
        5 => Some(Page::Preview(asker.list(
            &Question {
                initial: &match old_page {
                    Some(Page::Preview(list)) => list.join(", "),
                    _ => String::new(),
                },
                default: Some("markdown"),
                ..Question::new(
                    "preview-languages",
                    t!("Languages to preview", "要预览的语言"),
                )
            },
            language_or_any_item,
        )?)),
        6 => Some(Page::Viewer(asker.list(
            &Question {
                initial: &match old_page {
                    Some(Page::Viewer(list)) => list.join(", "),
                    _ => String::new(),
                },
                default: Some("*.csv"),
                ..Question::new("patterns", t!("File name patterns", "文件名模式"))
            },
            pattern,
        )?)),
        _ => None,
    };

    let mut selected = Vec::new();
    if let Some(c) = current {
        for (index, on) in [
            (ACTION, c.key.is_some()),
            (DOCUMENTS, !c.documents.is_empty()),
            (COMPLETION, c.completion),
            (FILE, c.file),
            (EDIT, c.edit),
        ] {
            if on {
                selected.push(index)
            }
        }
    }
    let needs_trigger = page.is_none();
    let picked = asker.pick(
        "capabilities",
        t!("What else does it need?", "还需要什么？"),
        CAPABILITIES,
        t!("space to tick, enter when done", "空格勾选，完成后按回车"),
        Some(&selected),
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
        ask_shortcut(
            asker,
            t!("Shortcut", "快捷键"),
            "ctrl+alt+h",
            current.and_then(|c| c.key.as_deref()).unwrap_or_default(),
        )?
    } else {
        None
    };
    let completion = picked.contains(&COMPLETION);
    let documents = if picked.contains(&DOCUMENTS) || completion {
        asker.list(
            &Question {
                initial: &current.map(|c| c.documents.join(", ")).unwrap_or_default(),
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
    ask_language(asker, flag, message, any, "")
}

fn ask_language(
    asker: &mut Asker,
    flag: &'static str,
    message: &str,
    any: bool,
    initial: &str,
) -> Answer<String> {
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
        initial,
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
    ask_words(asker, flag, message, placeholder, "")
}

fn ask_words(
    asker: &mut Asker,
    flag: &'static str,
    message: &str,
    placeholder: &str,
    initial: &str,
) -> Answer<Vec<String>> {
    Ok(asker
        .text(
            &Question {
                initial,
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
    ask_shortcut(asker, message, default, "")
}

fn ask_shortcut(
    asker: &mut Asker,
    message: &str,
    default: &str,
    initial: &str,
) -> Answer<Option<String>> {
    let key = asker
        .text(
            &Question {
                initial,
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
/// one, and from `localization`, the first release for an interface language, when that Winc is
/// older. The second value tells whether it came from `winc --version`.
fn winc_range(code: bool, localization: Option<&str>, flag: Option<&Path>) -> (String, bool) {
    let installed = winc::find(flag)
        .ok()
        .and_then(|program| winc::version(&program))
        .filter(|version| localization.is_none_or(|minimum| at_least(version, minimum)));
    match installed {
        Some(version) => (format!(">={version}"), true),
        None if let Some(minimum) = localization => (format!(">={minimum}"), false),
        None if code => (CODE_WINC.to_owned(), false),
        None => (DECLARATIVE_WINC.to_owned(), false),
    }
}

/// Whether the SemVer `version` is `minimum` or later. A version that does not parse is not.
fn at_least(version: &str, minimum: &str) -> bool {
    match (version::parse(version), version::parse(minimum)) {
        (Ok(version), Ok(minimum)) => version::compare(&version, &minimum).is_ge(),
        _ => false,
    }
}
