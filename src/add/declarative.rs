//! The additions every plugin can take.

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::explain::built_in_language;
use crate::init::ask::{Answer, Options, Question, anything};
use crate::init::choices::{
    BUTTONS, PLACES, display_name, extension, language_id, no_control_characters, program_name,
    text_problem,
};
use crate::init::{language, shortcut, words};
use crate::lang::{t, tf};
use crate::plugin::{default_name, pretty, snippet_example, snippet_path};

use super::{Ctx, fail, field, key_name, slug, slug_or};

/// Where a button can go, as the manifest writes it.
const BAR_PLACES: [&str; 5] = ["toolbar", "tabBar", "statusBar", "sidebar", "gitCommit"];

const BAR_BUTTONS: Options = &[
    BUTTONS[0],
    BUTTONS[1],
    BUTTONS[2],
    (
        "sidebar",
        "Above the file tree in the sidebar",
        "侧栏的文件树上方",
    ),
    (
        "gitCommit",
        "Below the commit message in the commit view",
        "提交视图的提交信息下方",
    ),
];

const MENU_PLACES: [&str; 13] = [
    "file",
    "folder",
    "tab",
    "editor",
    "selection",
    "project",
    "commit",
    "change",
    "branch",
    "tag",
    "stash",
    "repository",
    "terminal",
];

const APPEARANCES: Options = &[
    ("dark", "A dark theme", "深色主题"),
    ("light", "A light theme", "浅色主题"),
];

const SETTING_TYPES: Options = &[
    ("string", "Text", "文本"),
    ("boolean", "A switch", "开关"),
    ("number", "A number", "数字"),
    ("choice", "One of some options", "选项中的一个"),
    ("flags", "Any of some options", "选项中的任意几个"),
    ("file", "A file path", "文件路径"),
    ("folder", "A folder path", "目录路径"),
    (
        "secret",
        "Text that is masked and never saved in the config",
        "被遮蔽且不会保存到配置中的文本",
    ),
];

const INPUT_TYPES: Options = &[
    ("text", "Text", "文本"),
    ("boolean", "A checkbox", "复选框"),
    ("number", "A number", "数字"),
    ("choice", "One of some options", "选项中的一个"),
    ("flags", "Any of some options", "选项中的任意几个"),
    ("file", "A path of an existing file", "已有文件的路径"),
    ("folder", "A path of an existing folder", "已有目录的路径"),
    (
        "saveFile",
        "A path of a file to write",
        "要写入的文件的路径",
    ),
    (
        "secret",
        "Text that is masked and never remembered",
        "被遮蔽且不会被记住的文本",
    ),
];

/// The parts of a problem pattern that a capture group can hold.
const GROUPS: [&str; 8] = [
    "file",
    "line",
    "column",
    "endLine",
    "endColumn",
    "severity",
    "code",
    "message",
];

/// A syntax highlighting rule file for the language `id`.
fn rules(id: &str) -> String {
    format!(
        r#"language {id}

keywords keyword
  if else for while return

mode code
  /#.*/                       comment
  /"[^"\n]*"/                 string
  /[0-9]+(?:\.[0-9]+)?/       number
  /[A-Za-z_][A-Za-z0-9_]*/    word
"#
    )
}

/// A 16 by 16 icon: a green square with a check mark.
const ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\">\n  \
    <rect x=\"1.5\" y=\"1.5\" width=\"13\" height=\"13\" rx=\"3\" fill=\"#2f9e6b\"/>\n  \
    <path d=\"M4.5 8.4l2.4 2.4 4.6-5\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.8\" \
    stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n</svg>\n";

fn menu_place(text: &str) -> bool {
    MENU_PLACES.contains(&text)
}

fn setting_item(text: &str) -> bool {
    key_name(text).is_ok()
}

fn option_item(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_control() || c == '$')
}

fn group_item(text: &str) -> bool {
    GROUPS.contains(&text)
}

fn https_url(text: &str) -> Result<(), String> {
    if text.is_empty()
        || (text.starts_with("https://")
            && !text.contains(|c: char| c.is_whitespace() || c.is_control()))
    {
        Ok(())
    } else {
        Err(t!(
            "Use an address that starts with https:// or leave it empty.",
            "请使用以 https:// 开头的地址，或留空。"
        )
        .to_owned())
    }
}

fn regular_expression(text: &str) -> Result<(), String> {
    if text.len() <= 1024 && Regex::new(text).is_ok() {
        Ok(())
    } else {
        Err(t!(
            "Use a valid regular expression of at most 1024 bytes.",
            "请使用有效的正则表达式，最多 1024 字节。"
        )
        .to_owned())
    }
}

pub fn command(ctx: &mut Ctx) -> Answer<()> {
    let program = ctx.asker.text(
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
    let args = ctx.asker.text(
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
    )?;
    let fallback = format!("{}: Run {program}", ctx.name());
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!("shown in the command palette", "显示在命令面板中"),
            ..Question::new("title", t!("Command title", "命令标题"))
        },
        text_problem,
    )?;
    let terminal = ctx.asker.choose(
        "in",
        t!("Where does it run?", "在哪里运行？"),
        PLACES,
        Some(0),
    )? == 0;
    let id = ctx.id_in(
        &slug(&program),
        "/contributes/commands",
        t!("command", "命令"),
    )?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("title".into(), ctx.text(&format!("command.{id}"), &title));
    entry.insert("shell".into(), json!(false));
    entry.insert("command".into(), json!(program));
    let args: Vec<&str> = args.split_whitespace().collect();
    if !args.is_empty() {
        entry.insert("args".into(), json!(args));
    }
    let place = if terminal { "terminal" } else { "background" };
    entry.insert("in".into(), json!(place));
    ctx.process(&program);
    ctx.push(&["contributes", "commands"], Value::Object(entry));
    Ok(())
}

pub fn button(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let place = ctx.asker.choose(
        "where",
        t!("Where does the button go?", "按钮放在哪里？"),
        BAR_BUTTONS,
        Some(0),
    )?;
    let place = BAR_PLACES[place];
    let twin = (ctx.items("/contributes/buttons").iter())
        .any(|item| field(item, "command") == Some(&target) && field(item, "where") == Some(place));
    if twin {
        return fail(tf!(
            "A {place} button for {target} exists already.",
            "{target} 已有 {place} 按钮。"
        ));
    }
    let fallback = ctx.title_of(&target);
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!(
                "the hover hint, and the text on the button",
                "悬停提示，也是按钮上的文字"
            ),
            ..Question::new("title", t!("Button title", "按钮标题"))
        },
        text_problem,
    )?;
    let key = format!("button.{}.{}", slug(&target), place.to_lowercase());
    let title = ctx.text(&key, &title);
    match place {
        "sidebar" => ctx.needs("0.3.1030"),
        "gitCommit" => ctx.needs("0.4.408"),
        _ => {}
    }
    let entry = json!({ "command": target, "where": place, "title": title });
    ctx.push(&["contributes", "buttons"], entry);
    Ok(())
}

pub fn menu(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let places = ctx.asker.list(
        &Question {
            default: Some("editor"),
            help: t!(
                "any of file, folder, tab, editor, selection, project, commit, change, branch, \
                 tag, stash, repository, terminal, separated by commas",
                "file、folder、tab、editor、selection、project、commit、change、branch、\
                 tag、stash、repository、terminal 中的任意几个，用逗号分隔"
            ),
            ..Question::new("where", t!("Which menus?", "哪些菜单？"))
        },
        menu_place,
    )?;
    let twin = (ctx.items("/contributes/menus").iter()).any(|item| {
        field(item, "command") == Some(&target)
            && (item.get("where").and_then(Value::as_array)).is_some_and(|had| {
                had.iter()
                    .filter_map(Value::as_str)
                    .any(|p| places.iter().any(|q| q == p))
            })
    });
    if twin {
        return fail(tf!(
            "A menu item for {target} exists already in one of these menus.",
            "{target} 在这些菜单之一中已有菜单项。"
        ));
    }
    let title = ctx.asker.text(
        &Question {
            default: Some(""),
            help: t!(
                "leave empty to show the title of what it runs",
                "留空则显示所运行目标的标题"
            ),
            ..Question::new("title", t!("Menu text", "菜单文字"))
        },
        no_control_characters,
    )?;
    let uses = |names: &[&str]| places.iter().any(|place| names.contains(&place.as_str()));
    if uses(&["terminal"]) {
        ctx.needs("0.4.408");
    } else if uses(&["commit", "change", "branch", "tag", "stash", "repository"]) {
        ctx.needs("0.4.0");
    }
    let mut entry = Map::new();
    entry.insert("command".into(), json!(target));
    entry.insert("where".into(), json!(places));
    if !title.is_empty() {
        let key = format!("menu.{}", slug(&target));
        entry.insert("title".into(), ctx.text(&key, &title));
    }
    ctx.push(&["contributes", "menus"], Value::Object(entry));
    Ok(())
}

pub fn keybinding(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let Some(key) = shortcut(ctx.asker, t!("Keyboard shortcut", "快捷键"), "")? else {
        return fail(t!(
            "--key is needed: a keybinding without a key does nothing.",
            "需要 --key：没有按键的快捷键什么也不做。"
        ));
    };
    let twin = (ctx.items("/contributes/keybindings").iter())
        .any(|item| field(item, "command") == Some(&target) && field(item, "key") == Some(&key));
    if twin {
        return fail(tf!(
            "{key} is bound to {target} already.",
            "{key} 已绑定到 {target}。"
        ));
    }
    ctx.push(
        &["contributes", "keybindings"],
        json!({ "key": key, "command": target }),
    );
    Ok(())
}

pub fn snippets(ctx: &mut Ctx) -> Answer<()> {
    let language = language(
        ctx.asker,
        "language",
        t!("Snippet language", "代码片段的语言"),
        true,
    )?;
    if ctx.has("/contributes/snippets", "language", &language) {
        return fail(tf!(
            "There is a snippet file for {language} already.",
            "{language} 已有代码片段文件。"
        ));
    }
    let path = snippet_path(&language);
    let example = snippet_example(&ctx.name());
    ctx.file(&path, example)?;
    ctx.push(
        &["contributes", "snippets"],
        json!({ "language": language, "path": path }),
    );
    Ok(())
}

/// A formatter, a fixer or a language server, which differ in the member and the command shape.
fn tool(ctx: &mut Ctx, section: &'static str, placeholder: &str, server: bool) -> Answer<()> {
    let language = language(ctx.asker, "language", t!("Language", "语言"), false)?;
    let words = words(
        ctx.asker,
        "command",
        t!("Command line", "命令行"),
        placeholder,
    )?;
    if ctx.has(&format!("/contributes/{section}"), "language", &language) {
        return fail(tf!(
            "{section} has an entry for {language} already.",
            "{section} 中已有 {language} 的条目。"
        ));
    }
    let mut entry = Map::new();
    entry.insert("language".into(), json!(language));
    if server {
        entry.insert("command".into(), json!(words[0]));
        if words.len() > 1 {
            entry.insert("args".into(), json!(words[1..]));
        }
    } else {
        entry.insert("command".into(), json!(words.join(" ")));
    }
    ctx.process(&words[0]);
    ctx.push(&["contributes", section], Value::Object(entry));
    Ok(())
}

pub fn formatter(ctx: &mut Ctx) -> Answer<()> {
    tool(
        ctx,
        "formatters",
        "prettier --stdin-filepath ${file:path}",
        false,
    )
}

pub fn fixer(ctx: &mut Ctx) -> Answer<()> {
    tool(
        ctx,
        "fixers",
        "ruff check --fix --stdin-filename {file} -",
        false,
    )
}

pub fn server(ctx: &mut Ctx) -> Answer<()> {
    tool(ctx, "languageServers", "taplo lsp stdio", true)
}

pub fn filetype(ctx: &mut Ctx) -> Answer<()> {
    let language = language(
        ctx.asker,
        "language",
        t!("Existing language", "已有语言"),
        false,
    )?;
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "conf, cfg",
            ..Question::new("extensions", t!("Extensions", "扩展名"))
        },
        extension,
    )?;
    let twin = (ctx.items("/contributes/languages").iter())
        .any(|item| field(item, "language") == Some(&language));
    if twin {
        return fail(tf!(
            "There are file types for {language} already.",
            "{language} 已有文件类型。"
        ));
    }
    ctx.push(
        &["contributes", "languages"],
        json!({ "language": language, "extensions": extensions }),
    );
    Ok(())
}

/// A language definition, with a rule file for its syntax highlighting when `grammar` is set.
fn define(ctx: &mut Ctx, grammar: bool) -> Answer<()> {
    let id = ctx.asker.text(
        &Question {
            placeholder: "mylang",
            help: t!(
                "lowercase letters, digits, . - and _",
                "小写字母、数字、. - 和 _"
            ),
            ..Question::new("id", t!("Language id", "语言 ID"))
        },
        language_id,
    )?;
    if ctx.has("/contributes/languages", "id", &id) {
        return fail(tf!(
            "The language \"{id}\" is defined already.",
            "语言 \"{id}\" 已定义。"
        ));
    }
    let path = format!("syntax/{id}.syntax");
    if built_in_language(&id) {
        if !grammar {
            return fail(tf!(
                "\"{id}\" is a language of Winc. Use wp add grammar to highlight it with a grammar of the plugin, or wp add filetype to give it more files.",
                "\"{id}\" 是 Winc 的内置语言。用 wp add grammar 让它使用插件的语法，或用 wp add filetype 为它添加更多文件。"
            ));
        }
        ctx.needs("0.4.408");
        ctx.file(&path, rules(&id))?;
        ctx.push(
            &["contributes", "languages"],
            json!({ "id": id, "grammar": path }),
        );
        return Ok(());
    }
    let fallback = default_name(&id);
    let name = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!(
                "shown in the status bar and the language picker",
                "显示在状态栏和语言选择器中"
            ),
            ..Question::new("name", t!("Language name", "语言名称"))
        },
        display_name,
    )?;
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "my",
            ..Question::new("extensions", t!("Extensions", "扩展名"))
        },
        extension,
    )?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("name".into(), json!(name));
    entry.insert("extensions".into(), json!(extensions));
    if grammar {
        ctx.file(&path, rules(&id))?;
        entry.insert("grammar".into(), json!(path));
    }
    ctx.push(&["contributes", "languages"], Value::Object(entry));
    Ok(())
}

pub fn language_definition(ctx: &mut Ctx) -> Answer<()> {
    define(ctx, false)
}

pub fn grammar(ctx: &mut Ctx) -> Answer<()> {
    define(ctx, true)
}

pub fn theme(ctx: &mut Ctx) -> Answer<()> {
    let fallback = ctx.name();
    let name = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            ..Question::new("name", t!("Theme name", "主题名称"))
        },
        display_name,
    )?;
    let dark = ctx.asker.choose(
        "appearance",
        t!("Light or dark?", "浅色还是深色？"),
        APPEARANCES,
        Some(0),
    )? == 0;
    let path = format!("themes/{}.json", slug_or(&name, "theme"));
    if ctx
        .items("/contributes/themes")
        .iter()
        .any(|item| item.as_str() == Some(&path))
    {
        return fail(tf!(
            "{path} is a theme of this plugin already.",
            "{path} 已是这个插件的主题。"
        ));
    }
    let (base, accent) = if dark {
        ("winc-night", "#7AA2F7")
    } else {
        ("winc-day", "#2F6FEB")
    };
    let theme = json!({ "name": name, "base": base, "dark": dark, "colors": { "accent": accent } });
    ctx.file(&path, pretty(&theme))?;
    ctx.push(&["contributes", "themes"], json!(path));
    Ok(())
}

pub fn icons(ctx: &mut Ctx) -> Answer<()> {
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "spec, test",
            help: t!(
                "the extensions that get the icon, without the dot",
                "使用该图标的扩展名，不带点"
            ),
            ..Question::new("extensions", t!("Extensions", "扩展名"))
        },
        extension,
    )?;
    let taken = (ctx.items("/contributes/fileIcons").iter())
        .filter_map(|item| item.get("extensions").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .find(|known| extensions.iter().any(|new| new.eq_ignore_ascii_case(known)));
    if let Some(known) = taken {
        return fail(tf!(
            "The extension {known} has an icon already.",
            "扩展名 {known} 已有图标。"
        ));
    }
    let path = format!("icons/{}.svg", slug_or(&extensions[0], "icon"));
    ctx.file(&path, ICON.to_owned())?;
    ctx.push(
        &["contributes", "fileIcons"],
        json!({ "icon": path, "extensions": extensions }),
    );
    Ok(())
}

/// A setting or, with `input`, a runtime input.
fn variable(ctx: &mut Ctx, input: bool) -> Answer<()> {
    let (section, what, types) = if input {
        ("inputs", "input", INPUT_TYPES)
    } else {
        ("settings", "setting", SETTING_TYPES)
    };
    let message = if input {
        t!("Key of the input", "输入的键")
    } else {
        t!("Key of the setting", "设置的键")
    };
    let key = ctx.asker.text(
        &Question {
            placeholder: "optimize",
            help: t!(
                "starts with a letter, then letters, digits, . - and _",
                "以字母开头，后面是字母、数字、. - 和 _"
            ),
            ..Question::new("id", message)
        },
        key_name,
    )?;
    let used = ["settings", "inputs"]
        .iter()
        .any(|section| ctx.has(&format!("/contributes/{section}"), "key", &key));
    if used {
        return fail(tf!(
            "The key \"{key}\" is a setting or an input already.",
            "键 \"{key}\" 已是一个设置或输入。"
        ));
    }
    let fallback = default_name(&key);
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!("shown to the user", "显示给用户"),
            ..Question::new("title", t!("Title", "标题"))
        },
        text_problem,
    )?;
    let kind = types[ctx
        .asker
        .choose("type", t!("Which type?", "哪种类型？"), types, Some(0))?]
    .0;
    let options = if matches!(kind, "choice" | "flags") {
        ctx.asker.list(
            &Question {
                placeholder: "fast, small",
                ..Question::new("options", t!("Options", "选项"))
            },
            option_item,
        )?
    } else {
        Vec::new()
    };
    let default = if kind == "secret" {
        None
    } else {
        let given = ctx.asker.text(
            &Question {
                default: Some(""),
                help: if input {
                    t!("leave empty for none", "留空表示没有")
                } else {
                    t!(
                        "leave empty for the usual start value of the type",
                        "留空则使用该类型的常规初始值"
                    )
                },
                ..Question::new("default", t!("Default value", "默认值"))
            },
            anything,
        )?;
        default_value(kind, &given, &options, input)?
    };
    let mut entry = Map::new();
    entry.insert("key".into(), json!(key));
    entry.insert("title".into(), ctx.text(&format!("{what}.{key}"), &title));
    entry.insert("type".into(), json!(kind));
    if !options.is_empty() {
        entry.insert("options".into(), json!(options));
    }
    if let Some(default) = default {
        entry.insert("default".into(), default);
    }
    ctx.push(&["contributes", section], Value::Object(entry));
    Ok(())
}

/// The `default` member for `text`, or for an empty `text` the usual start value of a setting.
/// An input has no default then.
fn default_value(kind: &str, text: &str, options: &[String], input: bool) -> Answer<Option<Value>> {
    if text.is_empty() {
        let start = match kind {
            "boolean" => json!(false),
            "number" => json!(0),
            "choice" => json!(options[0]),
            "flags" => json!([]),
            _ => json!(""),
        };
        return Ok((!input).then_some(start));
    }
    Ok(Some(match kind {
        "boolean" => match text {
            "true" => json!(true),
            "false" => json!(false),
            _ => {
                return fail(tf!(
                    "--default: \"{text}\" is not true or false.",
                    "--default: \"{text}\" 不是 true 或 false。"
                ));
            }
        },
        "number" => match text.parse::<f64>() {
            Ok(number) if number.fract() == 0.0 && number.abs() < 1e15 => json!(number as i64),
            Ok(number) if number.is_finite() => json!(number),
            _ => {
                return fail(tf!(
                    "--default: \"{text}\" is not a number.",
                    "--default: \"{text}\" 不是数字。"
                ));
            }
        },
        "choice" if !options.iter().any(|option| option == text) => {
            return fail(tf!(
                "--default: \"{text}\" is not one of {}.",
                "--default: \"{text}\" 不是以下选项之一：{}。",
                options.join(", ")
            ));
        }
        "flags" => {
            let picked: Vec<&str> = text.split(',').map(str::trim).collect();
            if let Some(unknown) = picked
                .iter()
                .find(|pick| !options.iter().any(|o| o == *pick))
            {
                return fail(tf!(
                    "--default: \"{text}\" is not an option, \"{unknown}\" is not one of {}.",
                    "--default: \"{text}\" 不是有效的选项，\"{unknown}\" 不在以下选项中：{}。",
                    options.join(", ")
                ));
            }
            json!(picked)
        }
        _ => json!(text),
    }))
}

pub fn setting(ctx: &mut Ctx) -> Answer<()> {
    variable(ctx, false)
}

pub fn input(ctx: &mut Ctx) -> Answer<()> {
    variable(ctx, true)
}

pub fn dialog(ctx: &mut Ctx) -> Answer<()> {
    let keys: Vec<String> = ["settings", "inputs"]
        .iter()
        .flat_map(|section| ctx.items(&format!("/contributes/{section}")))
        .filter_map(|item| field(item, "key").map(str::to_owned))
        .collect();
    if keys.is_empty() {
        return fail(t!(
            "A dialog shows settings and inputs. Add one first with wp add setting or wp add input.",
            "对话框显示设置和输入。请先用 wp add setting 或 wp add input 添加一个。"
        ));
    }
    let title = ctx.asker.text(
        &Question::new("title", t!("Dialog title", "对话框标题")),
        text_problem,
    )?;
    let id = ctx.id_in(
        &slug(&title),
        "/contributes/dialogs",
        t!("dialog", "对话框"),
    )?;
    let all = keys.join(", ");
    let fields = ctx.asker.list(
        &Question {
            default: Some(&all),
            help: t!(
                "keys of settings and inputs, separated by commas",
                "设置和输入的键，用逗号分隔"
            ),
            ..Question::new("fields", t!("Rows", "行"))
        },
        setting_item,
    )?;
    if let Some(unknown) = fields.iter().find(|row| !keys.contains(row)) {
        return fail(tf!(
            "\"{unknown}\" is not a setting or an input of this plugin.",
            "\"{unknown}\" 不是这个插件的设置或输入。"
        ));
    }
    let entry =
        json!({ "id": id, "title": ctx.text(&format!("dialog.{id}"), &title), "fields": fields });
    ctx.push(&["contributes", "dialogs"], entry);
    Ok(())
}

pub fn problem_pattern(ctx: &mut Ctx) -> Answer<()> {
    let name = ctx.asker.text(
        &Question {
            placeholder: "gcc",
            help: t!(
                "the name commands write in problemPattern",
                "命令在 problemPattern 中写的名称"
            ),
            ..Question::new("name", t!("Pattern name", "模式名称"))
        },
        key_name,
    )?;
    if (ctx.manifest().get("problemPatterns")).is_some_and(|known| known.get(&name).is_some()) {
        return fail(tf!(
            "The pattern \"{name}\" exists already.",
            "模式 \"{name}\" 已存在。"
        ));
    }
    let regexp = ctx.asker.text(
        &Question {
            default: Some(r"^(.+?):(\d+):(\d+): (.*)$"),
            help: t!(
                "matched against each output line, with a capture group for each part",
                "对每行输出进行匹配，每个部分对应一个捕获组"
            ),
            ..Question::new("regexp", t!("Regular expression", "正则表达式"))
        },
        regular_expression,
    )?;
    let groups = ctx.asker.list(
        &Question {
            default: Some("file, line, column, message"),
            help: t!(
                "what each capture group holds, in order: file, line, column, endLine, \
                 endColumn, severity, code, message",
                "每个捕获组所含的内容，按顺序：file、line、column、endLine、\
                 endColumn、severity、code、message"
            ),
            ..Question::new("groups", t!("Capture groups", "捕获组"))
        },
        group_item,
    )?;
    let count = Regex::new(&regexp).map_or(0, |regex| regex.captures_len() - 1);
    if count != groups.len() || count > 9 {
        return fail(tf!(
            "The expression has {count} capture groups and --groups names {}. They must match, and 9 is the most.",
            "表达式有 {count} 个捕获组，而 --groups 指定了 {} 个。两者必须一致，且最多 9 个。",
            groups.len()
        ));
    }
    for required in ["file", "line", "message"] {
        if !groups.iter().any(|group| group == required) {
            return fail(tf!(
                "--groups needs {required}.",
                "--groups 需要 {required}。"
            ));
        }
    }
    if let Some(index) = (0..groups.len()).find(|i| groups[..*i].contains(&groups[*i])) {
        return fail(tf!(
            "--groups names {} twice.",
            "--groups 中 {} 出现了两次。",
            groups[index]
        ));
    }
    let mut entry = Map::new();
    entry.insert("regexp".into(), json!(regexp));
    for (index, group) in groups.iter().enumerate() {
        entry.insert(group.clone(), json!(index + 1));
    }
    ctx.set(&["problemPatterns", &name], Value::Object(entry));
    Ok(())
}

pub fn requires(ctx: &mut Ctx) -> Answer<()> {
    let program = ctx.asker.text(
        &Question {
            placeholder: "cargo",
            help: t!("a program name without a path", "不带路径的程序名"),
            ..Question::new("program", t!("Program", "程序"))
        },
        program_name,
    )?;
    let url = ctx.asker.text(
        &Question {
            default: Some(""),
            help: t!(
                "a page that explains how to install it. Optional.",
                "说明如何安装它的页面。可不填。"
            ),
            ..Question::new("url", t!("Install page", "安装页面"))
        },
        https_url,
    )?;
    if ctx.has("/requires", "program", &program) {
        return fail(tf!(
            "{program} is required already.",
            "已声明需要 {program}。"
        ));
    }
    if ctx.items("/requires").len() >= 16 {
        return fail(t!(
            "A plugin can require at most 16 programs.",
            "一个插件最多可以要求 16 个程序。"
        ));
    }
    let mut entry = Map::new();
    entry.insert("program".into(), json!(program));
    if !url.is_empty() {
        entry.insert("url".into(), json!(url));
    }
    ctx.push(&["requires"], Value::Object(entry));
    Ok(())
}
