//! `wp theme`: starts a color theme for a plugin from a built-in theme of Winc.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Map, Value, json};

use crate::args::{self, Spec};
use crate::init::{Asker, failure};
use crate::lang::{t, tf};
use crate::plugin::pretty;
use crate::project::Project;
use crate::steps::Steps;
use crate::{edit, style};

/// The color values of the built-in themes of Winc. A row is the id, `dark` or `light`,
/// `tinted` or `plain`, and one color for each key of [`KEYS`] that has a value.
const BUILT_IN: &str = include_str!("../templates/themes.tsv");

/// The color keys in the order of a theme file: the group (empty for a key of `colors`
/// itself), the key and what it colors in English and in Chinese. The `diff` keys have no column in [`BUILT_IN`].
const KEYS: &[(&str, &str, &str, &str)] = &[
    (
        "",
        "frame",
        "The window frame: the margin around the two cards, the top bar and the status bar",
        "窗口边框：两张卡片周围的边距、顶栏和状态栏",
    ),
    (
        "",
        "card",
        "The background of the sidebar and the editor",
        "侧边栏和编辑器的背景",
    ),
    (
        "",
        "popup",
        "The background of floating layers such as quick open, menus and settings",
        "快速打开、菜单和设置等浮层的背景",
    ),
    (
        "",
        "text",
        "Interface text in the file tree, tabs and buttons",
        "文件树、标签页和按钮里的界面文字",
    ),
    (
        "",
        "textMuted",
        "Secondary text such as paths, descriptions and tabs that are not selected",
        "次要文字，例如路径、描述和未选中的标签页",
    ),
    (
        "",
        "textDim",
        "Fainter text such as placeholders and hints",
        "更淡的文字，例如占位符和提示",
    ),
    (
        "",
        "accent",
        "Thin lines, icons and links",
        "细线、图标和链接",
    ),
    (
        "",
        "accentFill",
        "Solid fills such as primary buttons and checkboxes, with white text on top",
        "实心填充，例如主按钮和复选框，上面是白色文字",
    ),
    (
        "",
        "selection",
        "The background of selected text in the editor",
        "编辑器中选中文本的背景",
    ),
    ("", "error", "Error marks and messages", "错误标记和消息"),
    (
        "",
        "warning",
        "Warning marks and messages",
        "警告标记和消息",
    ),
    ("gutter", "normal", "Line numbers", "行号"),
    (
        "gutter",
        "current",
        "The line number of the line with the cursor",
        "光标所在行的行号",
    ),
    (
        "git",
        "modified",
        "Modified files, the gutter mark of changed lines and changed lines in a diff",
        "已修改的文件、行号栏里已更改行的标记，以及差异中已更改的行",
    ),
    (
        "git",
        "added",
        "Added files, the gutter mark of new lines and new lines in a diff",
        "新增的文件、行号栏里新增行的标记，以及差异中新增的行",
    ),
    (
        "git",
        "deleted",
        "Deleted files and the gutter mark of removed lines",
        "已删除的文件和行号栏里已删除行的标记",
    ),
    (
        "git",
        "conflict",
        "Files with a merge conflict",
        "有合并冲突的文件",
    ),
    (
        "git",
        "untracked",
        "Files Git does not track",
        "Git 没有跟踪的文件",
    ),
    (
        "diff",
        "modified",
        "Base color of modified lines in a diff, the value of git.modified in the built-in themes",
        "差异中已修改行的基础颜色，在内置主题里等于 git.modified 的值",
    ),
    (
        "diff",
        "added",
        "Base color of added lines in a diff, the value of git.added in the built-in themes",
        "差异中新增行的基础颜色，在内置主题里等于 git.added 的值",
    ),
    (
        "diff",
        "deleted",
        "Base color of deleted lines in a diff, a neutral gray in the built-in themes, so it is left out",
        "差异中已删除行的基础颜色，在内置主题里是中性灰，所以省略",
    ),
    ("syntax", "text", "Plain text", "纯文本"),
    ("syntax", "keyword", "Keywords", "关键字"),
    (
        "syntax",
        "type",
        "Types and built-in names",
        "类型和内置名称",
    ),
    ("syntax", "string", "Strings", "字符串"),
    ("syntax", "number", "Numbers", "数字"),
    ("syntax", "comment", "Comments", "注释"),
    ("syntax", "function", "Functions", "函数"),
    ("syntax", "decorator", "Decorators", "装饰器"),
    ("syntax", "property", "Property names", "属性名"),
    (
        "syntax",
        "interpolation",
        "The start and end markers of variable interpolation",
        "变量插值的起止标记",
    ),
    ("ansi", "black", "Terminal color 0", "终端颜色 0"),
    ("ansi", "red", "Terminal color 1", "终端颜色 1"),
    ("ansi", "green", "Terminal color 2", "终端颜色 2"),
    ("ansi", "yellow", "Terminal color 3", "终端颜色 3"),
    ("ansi", "blue", "Terminal color 4", "终端颜色 4"),
    ("ansi", "magenta", "Terminal color 5", "终端颜色 5"),
    ("ansi", "cyan", "Terminal color 6", "终端颜色 6"),
    ("ansi", "white", "Terminal color 7", "终端颜色 7"),
    ("ansi", "brightBlack", "Terminal color 8", "终端颜色 8"),
    ("ansi", "brightRed", "Terminal color 9", "终端颜色 9"),
    ("ansi", "brightGreen", "Terminal color 10", "终端颜色 10"),
    ("ansi", "brightYellow", "Terminal color 11", "终端颜色 11"),
    ("ansi", "brightBlue", "Terminal color 12", "终端颜色 12"),
    ("ansi", "brightMagenta", "Terminal color 13", "终端颜色 13"),
    ("ansi", "brightCyan", "Terminal color 14", "终端颜色 14"),
    ("ansi", "brightWhite", "Terminal color 15", "终端颜色 15"),
];

pub const SPEC: Spec = Spec {
    usage: "wp theme NAME [FOLDER] [--from dark|light|BUILT-IN]  or  wp theme --keys",
    positionals: 2,
    flags: &[("from", true), ("keys", false)],
    help,
};

fn help() -> String {
    let names: Vec<&str> = built_ins().iter().map(|theme| theme.id).collect();
    args::help(
        "wp theme",
        t!("start a color theme for a plugin", "为插件创建一个颜色主题"),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                &tf!(
                    "Writes themes/NAME.json with every color key and the values of a built-in theme of Winc, and\n\
                     adds it to contributes.themes. NAME is the display name. --from takes dark, light or one of\n\
                     {}.\n\
                     The theme keeps the built-in theme as its base. Change the lines you want to differ.\n\
                     \n\
                     --keys lists the color keys and what each one colors.",
                    "写入 themes/NAME.json，包含每个颜色键以及 Winc 某个内置主题的值，并把它加入\n\
                     contributes.themes。NAME 是显示名称。--from 可以是 dark、light 或下列之一：\n\
                     {}。\n\
                     主题以这个内置主题为 base。修改你想要不同的行即可。\n\
                     \n\
                     --keys 列出颜色键以及每个键给什么着色。",
                    names.join(", ")
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--from NAME  The built-in theme whose colors the file starts with (default: dark)\n\
                     --keys       List the color keys and exit",
                    "--from NAME  文件初始颜色所用的内置主题（默认值：dark）\n\
                     --keys       列出颜色键并退出"
                ),
            ),
        ],
    )
}

/// A built-in theme of Winc.
struct Theme<'a> {
    id: &'a str,
    dark: bool,
    tinted: bool,
    colors: Vec<&'a str>,
}

impl Theme<'_> {
    /// The color of `group.key`, or of `git.key` for a key of `diff`.
    fn color(&self, group: &str, key: &str) -> Option<&str> {
        let group = if group == "diff" { "git" } else { group };
        KEYS.iter()
            .filter(|(group, ..)| *group != "diff")
            .position(|row| (row.0, row.1) == (group, key))
            .map(|at| self.colors[at])
    }

    /// The text of the theme file `name`.
    fn file(&self, name: &str) -> String {
        let mut colors = Map::new();
        for &(group, key, ..) in KEYS {
            if (group, key) == ("diff", "deleted") {
                continue;
            }
            let color = json!(self.color(group, key));
            if group.is_empty() {
                colors.insert(key.to_owned(), color);
            } else if let Value::Object(members) = colors
                .entry(group)
                .or_insert_with(|| Value::Object(Map::new()))
            {
                members.insert(key.to_owned(), color);
            }
        }
        pretty(&json!({
            "name": name,
            "base": self.id,
            "dark": self.dark,
            "tintedTab": self.tinted,
            "colors": colors,
        }))
    }
}

fn built_ins() -> Vec<Theme<'static>> {
    BUILT_IN
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            let id = words.next().unwrap_or_default();
            let dark = words.next() == Some("dark");
            let tinted = words.next() == Some("tinted");
            Theme {
                id,
                dark,
                tinted,
                colors: words.collect(),
            }
        })
        .collect()
}

/// Runs `wp theme`. `args` are the arguments after `theme`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    if args.flag("keys") {
        return keys(args.flag("json"));
    }
    let mut steps = Steps::new(&args);
    let result = match args.positionals.first() {
        Some(name) => create(&args, name, &mut steps),
        None => Err(t!(
            "give the name of the theme, or --keys to list the color keys",
            "请给出主题名称，或用 --keys 列出颜色键"
        )
        .to_owned()),
    };
    match result {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

/// Prints the color keys with what each one colors.
fn keys(json: bool) -> ExitCode {
    let name = |group: &str, key: &str| match group {
        "" => key.to_owned(),
        _ => format!("{group}.{key}"),
    };
    if json {
        let keys: Vec<Value> = (KEYS.iter())
            .map(|&(group, key, what, _)| json!({ "key": name(group, key), "colors": what }))
            .collect();
        println!("{}", json!({ "keys": keys }));
        return ExitCode::SUCCESS;
    }
    style::section(
        t!("Color keys", "颜色键"),
        t!(
            "Every key goes under colors in the theme file.",
            "每个键都放在主题文件的 colors 下。"
        ),
    );
    let width = KEYS
        .iter()
        .map(|(group, key, ..)| name(group, key).len())
        .max();
    for &(group, key, english, chinese) in KEYS {
        let key = name(group, key);
        let pad = " ".repeat(width.unwrap_or(0) - key.len());
        println!(
            "  {}{pad}  {}",
            style::code(&key),
            style::dim(t!(english, chinese))
        );
    }
    println!();
    ExitCode::SUCCESS
}

/// The file name for the theme `name`: lowercase letters and digits with `-` between words.
fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join("-")
}

fn create(args: &args::Args, name: &str, steps: &mut Steps) -> Result<Value, String> {
    let project = Project::open(args.positionals.get(1).map(Path::new))?;
    let file = slug(name);
    if file.is_empty() {
        return Err(t!(
            "the name needs a letter or a digit for the file name",
            "名称里需要有字母或数字，用来生成文件名"
        )
        .to_owned());
    }
    let path = format!("themes/{file}.json");
    let target = project.folder.join(&path);
    if target.exists() {
        return Err(tf!("{} already exists", "{} 已经存在", target.display()));
    }
    let themes = built_ins();
    let mut options: Vec<(&str, String)> = vec![
        (
            "dark",
            t!(
                "dark, the default dark theme of Winc",
                "dark，Winc 默认的深色主题"
            )
            .to_owned(),
        ),
        (
            "light",
            t!(
                "light, the default light theme of Winc",
                "light，Winc 默认的浅色主题"
            )
            .to_owned(),
        ),
    ];
    options.extend(themes.iter().map(|theme| {
        let look = if theme.dark {
            t!("dark", "深色")
        } else {
            t!("light", "浅色")
        };
        (theme.id, tf!("{}, {look}", "{}，{look}", theme.id))
    }));
    let options: Vec<(&str, &str, &str)> = (options.iter())
        .map(|(key, label)| (*key, label.as_str(), label.as_str()))
        .collect();
    let mut asker = Asker::new(args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
    }
    let chosen = asker
        .choose(
            "from",
            t!("Start from which built-in theme?", "从哪个内置主题开始？"),
            &options,
            Some(0),
        )
        .map_err(failure)?;
    // The first two options are the defaults of the two appearances: the first built-in theme of each.
    let base = match chosen {
        0 => themes.iter().find(|theme| theme.dark),
        1 => themes.iter().find(|theme| !theme.dark),
        _ => themes.get(chosen - 2),
    }
    .ok_or(t!("no built-in theme found", "没有找到内置主题"))?;
    let manifest = project.folder.join("plugin.json");
    let text = fs::read_to_string(&manifest)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;
    let listed = (project
        .manifest()
        .pointer("/contributes/themes")
        .and_then(Value::as_array))
    .is_some_and(|themes| themes.iter().any(|theme| theme == &json!(path)));
    let text = if listed {
        text
    } else {
        edit::push(&text, &["contributes", "themes"], &json!(path))?
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(&target, base.file(name))
        .map_err(|error| format!("{}: {error}", target.display()))?;
    steps.done(&tf!(
        "write {path} with the colors of {}",
        "写入 {path}，使用 {} 的颜色",
        base.id
    ));
    if !listed {
        fs::write(&manifest, text).map_err(|error| format!("{}: {error}", manifest.display()))?;
        steps.done(t!(
            "add the theme to contributes.themes in plugin.json",
            "把主题加入 plugin.json 的 contributes.themes"
        ));
    }
    Ok(json!({ "plugin": project.id(), "file": path, "from": base.id }))
}
