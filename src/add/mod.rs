//! `wp add`: adds one contribution or capability to an existing plugin.
//!
//! Each kind of addition is a function that asks its questions and records the changes it needs
//! in a [`Ctx`]. Nothing is written until every change has been built in memory.

mod code;
mod declarative;
mod handler;
mod help;

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use inquire::InquireError;
use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::development::DOCS;
use crate::edit;
use crate::init::ask::{Answer, Asker, Question};
use crate::lang::{t, tf};
use crate::project::{Kind, Project, strip_jsonc};
use crate::{style, version};

use handler::{Handler, Hint};

#[rustfmt::skip]
pub const SPEC: Spec = Spec {
    usage: "wp add [WHAT] [FOLDER] [--flag VALUE ...]  (wp add --help lists WHAT and the flags)",
    positionals: 2,
    flags: &[
        ("id", true), ("title", true), ("program", true), ("args", true), ("in", true),
        ("target", true), ("where", true), ("key", true), ("language", true), ("languages", true),
        ("extensions", true), ("patterns", true), ("command", true), ("name", true),
        ("appearance", true), ("type", true), ("default", true), ("options", true),
        ("fields", true), ("regexp", true), ("groups", true), ("url", true),
    ],
    help: help::text,
};

/// One kind of addition.
struct What {
    name: &'static str,
    about: &'static str,
    about_zh: &'static str,
    /// Whether it needs a code plugin.
    code: bool,
    run: fn(&mut Ctx) -> Answer<()>,
}

const fn any(
    name: &'static str,
    about: &'static str,
    about_zh: &'static str,
    run: fn(&mut Ctx) -> Answer<()>,
) -> What {
    What {
        name,
        about,
        about_zh,
        code: false,
        run,
    }
}

const fn only_code(
    name: &'static str,
    about: &'static str,
    about_zh: &'static str,
    run: fn(&mut Ctx) -> Answer<()>,
) -> What {
    What {
        name,
        about,
        about_zh,
        code: true,
        run,
    }
}

impl What {
    fn about(&self) -> &'static str {
        t!(self.about, self.about_zh)
    }
}

#[rustfmt::skip]
const WHATS: &[What] = &[
    any("command", "A command that runs a program", "运行程序的命令", declarative::command),
    any("button", "A button on a bar that runs a command, page or action", "栏上运行命令、页面或动作的按钮", declarative::button),
    any("menu", "A menu item that runs a command, page or action", "运行命令、页面或动作的菜单项", declarative::menu),
    any("keybinding", "A keyboard shortcut for a command, page or action", "命令、页面或动作的快捷键", declarative::keybinding),
    any("snippets", "A snippet file for a language", "某种语言的代码片段文件", declarative::snippets),
    any("formatter", "A formatter for a language", "某种语言的格式化器", declarative::formatter),
    any("fixer", "An automatic fix command for a language", "某种语言的自动修复命令", declarative::fixer),
    any("server", "A language server for a language", "某种语言的语言服务器", declarative::server),
    any("filetype", "File extensions for an existing language", "已有语言的文件扩展名", declarative::filetype),
    any("language", "A new language with its file extensions", "带文件扩展名的新语言", declarative::language_definition),
    any("grammar", "A syntax highlighting rule file for a new or a built-in language", "为新语言或内置语言添加语法高亮规则文件", declarative::grammar),
    any("theme", "A color theme", "配色主题", declarative::theme),
    any("icons", "A file icon for some extensions", "某些扩展名的文件图标", declarative::icons),
    any("setting", "A setting the user changes", "供用户修改的设置", declarative::setting),
    any("input", "A value asked before a command runs", "命令运行前询问的值", declarative::input),
    any("dialog", "A dialog that gathers settings and inputs", "汇集设置和输入的对话框", declarative::dialog),
    any("problem-pattern", "A named pattern that finds problems in command output", "在命令输出中查找问题的命名模式", declarative::problem_pattern),
    any("requires", "A program the plugin needs on the machine", "插件需要机器上具备的程序", declarative::requires),
    only_code("page", "A page in a tab, the sidebar, the file view, a side panel or the terminal panel", "标签页、侧边栏、文件视图、侧面板或终端面板中的页面", code::page),
    only_code("documents", "Follow open documents of some languages", "跟踪某些语言的已打开文档", code::documents),
    only_code("completion", "Add items to the completion list", "向补全列表添加条目", code::completion),
    only_code("action", "A shortcut that sends an action to the process", "向进程发送动作的快捷键", code::action),
    only_code("decorations", "Colors and change markers on documents", "文档上的颜色和更改标记", code::decorations),
    only_code("document-view", "A preview page next to documents of some languages", "某些语言的文档旁的预览页面", code::document_view),
    only_code("file-page", "A page that opens files by name, like *.csv", "按文件名打开文件的页面，如 *.csv", code::file_page),
    only_code("terminal", "Run a program in a terminal tab", "在终端标签页中运行程序", code::terminal),
    only_code("edit", "Change documents through the editor", "通过编辑器修改文档", code::edit),
    only_code("formatting", "Format documents of some languages in the process", "在进程中格式化某些语言的文档", code::formatting),
    only_code("keys", "Read the keys typed in the editor", "读取在编辑区中键入的按键", code::keys),
    only_code("commands", "Run editor commands, type Vim keys and restart language servers", "执行编辑器命令，输入 Vim 按键，重启语言服务器", code::commands),
    only_code("projects", "List the recent projects and open them", "列出最近的项目并打开它们", code::projects),
];

/// A change to `plugin.json`.
enum Edit {
    /// Adds a value at the end of the array at the path.
    Push(Vec<String>, Value),
    /// Sets the member at the path.
    Set(Vec<String>, Value),
}

/// What an addition collects while it runs.
struct Ctx<'a, 'b> {
    asker: &'b mut Asker<'a>,
    project: &'b Project,
    /// Whether the plugin has `locales/en-US.json`, which then holds the texts.
    localized: bool,
    edits: Vec<Edit>,
    /// Locale keys with their English text.
    texts: Vec<(String, String)>,
    /// New files: path in the plugin folder and content.
    files: Vec<(String, String)>,
    permissions: Vec<Value>,
    /// The raised `winc` range.
    winc: Option<String>,
    hint: Option<Hint>,
}

/// A failure of the command, shown as it is.
fn fail<T>(message: impl Into<String>) -> Answer<T> {
    Err(InquireError::Custom(message.into().into()))
}

/// The text of the string member `name` of `item`.
fn field<'v>(item: &'v Value, name: &str) -> Option<&'v str> {
    item.get(name).and_then(Value::as_str)
}

/// `text` in lowercase with `-` between words.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Like [`slug`], and `fallback` when nothing is left.
fn slug_or(text: &str, fallback: &str) -> String {
    Some(slug(text))
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Whether `id` is an identifier of a command, page or dialog.
fn identifier(id: &str) -> Result<(), String> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
    {
        Ok(())
    } else {
        Err(t!(
            "Use lowercase letters, digits, - and _ in an id.",
            "ID 中请使用小写字母、数字、- 和 _。"
        )
        .to_owned())
    }
}

/// Whether `text` is a key of a setting, an input or a named pattern.
fn key_name(text: &str) -> Result<(), String> {
    let mut chars = text.chars();
    let ok = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
    if ok {
        Ok(())
    } else {
        Err(t!(
            "Start with a letter, then use letters, digits, . - and _.",
            "以字母开头，后面用字母、数字、. - 和 _。"
        )
        .to_owned())
    }
}

/// The kind of a permission: the text itself, or the `kind` member of an object.
fn permission_kind(permission: &Value) -> Option<&str> {
    permission.as_str().or_else(|| field(permission, "kind"))
}

/// The short name of a permission, for the report.
fn permission_name(permission: &Value) -> String {
    match (permission_kind(permission), field(permission, "command")) {
        (Some(kind), Some(command)) => format!("{kind} {command}"),
        (Some(kind), None) => kind.to_owned(),
        _ => permission.to_string(),
    }
}

impl Ctx<'_, '_> {
    fn manifest(&self) -> &Value {
        self.project.manifest()
    }

    fn plugin_id(&self) -> &str {
        self.project.id()
    }

    fn name(&self) -> String {
        self.project.name()
    }

    /// The array at the JSON pointer, or nothing.
    fn items(&self, pointer: &str) -> &[Value] {
        (self.manifest().pointer(pointer))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Whether an item of the array at the pointer has `value` in its text member `field`.
    fn has(&self, pointer: &str, field_name: &str, value: &str) -> bool {
        (self.items(pointer).iter()).any(|item| field(item, field_name) == Some(value))
    }

    fn push(&mut self, path: &[&str], value: Value) {
        let path = path.iter().map(|part| (*part).to_owned()).collect();
        self.edits.push(Edit::Push(path, value));
    }

    fn set(&mut self, path: &[&str], value: Value) {
        let path = path.iter().map(|part| (*part).to_owned()).collect();
        self.edits.push(Edit::Set(path, value));
    }

    /// The manifest value for `text`: a `%key%` reference when the plugin has an English locale
    /// file that gets the text, the text itself otherwise. A text that is already a reference stays.
    fn text(&mut self, key: &str, text: &str) -> Value {
        if text.len() > 1 && text.starts_with('%') && text.ends_with('%') {
            return json!(text);
        }
        if !self.localized {
            return json!(text);
        }
        self.texts.push((key.to_owned(), text.to_owned()));
        json!(format!("%{key}%"))
    }

    /// Queues a new file. An existing file is never overwritten.
    fn file(&mut self, path: &str, text: String) -> Answer<()> {
        if self.project.folder.join(path).exists()
            || self.files.iter().any(|(file, _)| file == path)
        {
            return fail(tf!(
                "{path} exists already, wp never overwrites a file.",
                "{path} 已存在，wp 不会覆盖文件。"
            ));
        }
        self.files.push((path.to_owned(), text));
        Ok(())
    }

    /// Raises the `winc` range when it admits a Winc older than `first`.
    fn needs(&mut self, first: &str) {
        let range = field(self.manifest(), "winc").unwrap_or("*");
        if let Some(range) = version::raised(range, first) {
            self.set(&["winc"], json!(range));
            self.winc = Some(range);
        }
    }

    /// Queues a permission unless the manifest or an earlier change has it.
    fn permit(&mut self, permission: Value) {
        let have = self.items("/permissions");
        let covered = |have: &Value| match permission.as_str() {
            Some(kind) => permission_kind(have) == Some(kind),
            None => *have == permission || have.as_str() == Some("process"),
        };
        if have.iter().chain(&self.permissions).any(covered) {
            return;
        }
        self.permissions.push(permission.clone());
        self.push(&["permissions"], permission);
    }

    /// Queues the process permission that covers starting `program`.
    fn process(&mut self, program: &str) {
        if crate::plugin::plain_program(program) {
            self.permit(json!({ "kind": "process", "command": program }));
        } else {
            self.permit(json!("process"));
        }
    }

    /// The id from `--id`, or `derived`.
    fn id(&mut self, derived: &str) -> Answer<String> {
        let given = self.asker.take("id");
        let id = given.unwrap_or(derived);
        match (identifier(id), given) {
            (Ok(()), _) => Ok(id.to_owned()),
            (Err(problem), Some(_)) => fail(format!("--id: {problem}")),
            (Err(problem), None) => fail(tf!(
                "There is no id to start from. {problem} Pass --id.",
                "没有可用来生成 ID 的内容。{problem}请传入 --id。"
            )),
        }
    }

    /// Like [`Ctx::id`], and fails when an item of the array at the pointer has the id.
    fn id_in(&mut self, derived: &str, pointer: &str, what: &str) -> Answer<String> {
        let id = self.id(derived)?;
        if self.has(pointer, "id", &id) {
            return fail(tf!(
                "The {what} \"{id}\" exists already. Pass --id to name another one.",
                "{what} \"{id}\" 已存在。请用 --id 指定另一个。"
            ));
        }
        Ok(id)
    }

    /// The title of the command, page or dialog a target points to, or the plugin name.
    fn title_of(&self, target: &str) -> String {
        let prefix = format!("{}.", self.plugin_id());
        let find = |pointer: &str, id: &str| {
            (self.items(pointer).iter())
                .find(|item| field(item, "id") == Some(id))
                .and_then(|item| field(item, "title"))
        };
        let title = match target.split_once(':') {
            Some(("page", rest)) => rest
                .strip_prefix(&prefix)
                .and_then(|id| find("/contributes/pages", id)),
            Some(("dialog", rest)) => rest
                .strip_prefix(&prefix)
                .and_then(|id| find("/contributes/dialogs", id)),
            Some(_) => None,
            None => find("/contributes/commands", target),
        };
        title.map_or_else(|| self.name(), str::to_owned)
    }

    /// Asks what a button, menu item or keybinding runs.
    fn target(&mut self) -> Answer<String> {
        let plugin = self.plugin_id().to_owned();
        let mut known: Vec<String> = Vec::new();
        for (pointer, prefix) in [
            ("/contributes/commands", ""),
            ("/contributes/pages", "page:"),
            ("/contributes/dialogs", "dialog:"),
        ] {
            let own = if prefix.is_empty() {
                String::new()
            } else {
                format!("{plugin}.")
            };
            known.extend(
                (self.items(pointer).iter())
                    .filter_map(|item| field(item, "id"))
                    .map(|id| format!("{prefix}{own}{id}")),
            );
        }
        for item in self.items("/contributes/keybindings") {
            let command = field(item, "command").unwrap_or_default();
            if command.starts_with("main:") && !known.iter().any(|known| known == command) {
                known.push(command.to_owned());
            }
        }
        let mut help = t!(
            "a command id of this plugin, a built-in command such as format, \
             page:ID.PAGE, dialog:ID.DIALOG or main:ID.ACTION",
            "本插件的命令 ID，内置命令（如 format），page:ID.PAGE、dialog:ID.DIALOG 或 main:ID.ACTION"
        )
        .to_owned();
        if !known.is_empty() {
            help.push_str(&tf!(
                ". This plugin has {}",
                "。本插件已有 {}",
                known.join(", ")
            ));
        }
        let target = self.asker.text(
            &Question {
                default: known.first().map(String::as_str),
                help: &help,
                ..Question::new("target", t!("What does it run?", "运行什么？"))
            },
            move |text| target_problem(&plugin, text),
        )?;
        let declared = match target.split_once(':') {
            Some(("page", rest)) => Some(("/contributes/pages", rest)),
            Some(("dialog", rest)) => Some(("/contributes/dialogs", rest)),
            _ => None,
        };
        if let Some((pointer, rest)) = declared
            && let Some(id) = rest.strip_prefix(&format!("{}.", self.plugin_id()))
            && !self.has(pointer, "id", id)
        {
            return fail(tf!(
                "{target} is not declared in plugin.json.",
                "{target} 没有在 plugin.json 中声明。"
            ));
        }
        Ok(target)
    }

    /// Adds `languages` to `main.documents` and the `file` permission that tracking needs.
    /// Returns whether a language was added.
    fn track(&mut self, languages: &[String]) -> bool {
        let tracked: Vec<&str> = (self.items("/main/documents").iter())
            .filter_map(Value::as_str)
            .collect();
        let missing: Vec<String> = languages
            .iter()
            .filter(|language| !tracked.contains(&"*") && !tracked.contains(&language.as_str()))
            .cloned()
            .collect();
        let exists = self.manifest().pointer("/main/documents").is_some();
        if exists {
            for language in &missing {
                self.push(&["main", "documents"], json!(language));
            }
        } else {
            self.set(&["main", "documents"], json!(languages));
        }
        self.permit(json!("file"));
        !exists || !missing.is_empty()
    }
}

/// Why `target` cannot be a command target of the plugin.
fn target_problem(plugin: &str, target: &str) -> Result<(), String> {
    if target.is_empty() || target.contains(char::is_whitespace) {
        return Err(t!(
            "Write a command id or a target such as page:ID.PAGE, without spaces.",
            "请写命令 ID，或形如 page:ID.PAGE 的目标，不要有空格。"
        )
        .into());
    }
    match target.split_once(':') {
        Some((kind @ ("page" | "dialog" | "main"), rest))
            if !rest
                .strip_prefix(&format!("{plugin}."))
                .is_some_and(|name| !name.is_empty()) =>
        {
            Err(tf!(
                "Write {kind}:{plugin}.NAME, it names this plugin.",
                "请写 {kind}:{plugin}.NAME，它指向本插件。"
            ))
        }
        _ => Ok(()),
    }
}

/// A file the command wrote.
struct Output {
    path: String,
    text: String,
    created: bool,
}

/// What a finished command did.
struct Done {
    what: &'static str,
    outputs: Vec<Output>,
    permissions: Vec<Value>,
    winc: Option<String>,
    handler: Option<Handler>,
}

impl Ctx<'_, '_> {
    /// Builds the new text of every file the addition touches.
    fn outputs(&self) -> Result<Vec<Output>, String> {
        let folder = &self.project.folder;
        let read = |path: &str| {
            fs::read_to_string(folder.join(path)).map_err(|error| format!("{path}: {error}"))
        };
        let mut text = read("plugin.json")?;
        for change in &self.edits {
            let (path, value, add) = match change {
                Edit::Push(path, value) => (path, value, true),
                Edit::Set(path, value) => (path, value, false),
            };
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            let edited = if add {
                edit::push(&text, &path, value)
            } else {
                edit::set(&text, &path, value)
            };
            text = edited.map_err(|error| format!("plugin.json: {error}"))?;
        }
        serde_json::from_str::<Value>(&strip_jsonc(&text)).map_err(|error| {
            tf!(
                "plugin.json would not be valid: {error}",
                "plugin.json 将不再有效：{error}"
            )
        })?;
        let mut outputs = vec![Output {
            path: "plugin.json".to_owned(),
            text,
            created: false,
        }];
        if !self.texts.is_empty() {
            outputs.extend(self.locales()?);
        }
        outputs.extend(self.files.iter().map(|(path, text)| Output {
            path: path.clone(),
            text: text.clone(),
            created: true,
        }));
        Ok(outputs)
    }

    /// The locale files with the new keys: `en-US.json` first, then the others with the same
    /// English text.
    fn locales(&self) -> Result<Vec<Output>, String> {
        let folder = self.project.folder.join("locales");
        let mut names: Vec<String> = fs::read_dir(&folder)
            .map_err(|error| format!("locales: {error}"))?
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(".json"))
            .collect();
        names.sort_by_key(|name| (name != "en-US.json", name.clone()));
        let mut outputs = Vec::new();
        for name in names {
            let path = format!("locales/{name}");
            let mut text = fs::read_to_string(folder.join(&name))
                .map_err(|error| format!("{path}: {error}"))?;
            let known: Value = serde_json::from_str(&strip_jsonc(&text))
                .map_err(|error| format!("{path}: {error}"))?;
            let mut changed = false;
            for (key, english) in &self.texts {
                if known.get(key).is_some() {
                    if name == "en-US.json" {
                        return Err(tf!(
                            "{path} has the key \"{key}\" already.",
                            "{path} 中已有键 \"{key}\"。"
                        ));
                    }
                    continue;
                }
                text = edit::set(&text, &[key], &json!(english))
                    .map_err(|error| format!("{path}: {error}"))?;
                changed = true;
            }
            if changed {
                outputs.push(Output {
                    path,
                    text,
                    created: false,
                });
            }
        }
        Ok(outputs)
    }
}

/// Runs `wp add`. `args` are the arguments after `add`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let json = args.flag("json");
    let project = match Project::open(args.positionals.get(1).map(Path::new)) {
        Ok(project) => project,
        Err(error) => return args.fail(&error),
    };
    let mut asker = Asker::new(&args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
    }
    let done = match add(&args, &mut asker, &project) {
        Ok(done) => done,
        Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => {
            if json {
                println!("{}", json!({ "error": "cancelled" }));
            } else {
                println!(
                    "\n{}",
                    style::dim(t!(
                        "Cancelled. Nothing was written.",
                        "已取消。没有写入任何内容。"
                    ))
                );
            }
            return ExitCode::from(130);
        }
        Err(InquireError::Custom(error)) => return args.fail(&error.to_string()),
        Err(error) => return args.fail(&error.to_string()),
    };
    if let Err(error) = write(&project, &done) {
        return args.fail(&error);
    }
    if json {
        print_json(&project, &done);
    } else {
        report(&project, &done);
    }
    ExitCode::SUCCESS
}

/// Asks what to add, runs it and builds the changes.
fn add(args: &Args, asker: &mut Asker, project: &Project) -> Answer<Done> {
    let code = project.kind() == Kind::Code;
    let list = |all: bool| {
        (WHATS.iter())
            .filter(|what| all || !what.code || code)
            .map(|what| what.name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let what = match args.positionals.first() {
        Some(name) => match WHATS.iter().find(|what| what.name == name) {
            Some(what) => what,
            None => {
                return fail(tf!(
                    "\"{name}\" is not something wp add knows. Use {}.",
                    "\"{name}\" 不是 wp add 认识的内容。可用：{}。",
                    list(true)
                ));
            }
        },
        None if !asker.interactive() => {
            return fail(tf!(
                "Say what to add. Use {}.",
                "请说明要添加什么。可用：{}。",
                list(false)
            ));
        }
        None => {
            let available: Vec<&What> = WHATS.iter().filter(|what| !what.code || code).collect();
            let labels: Vec<(String, String)> = (available.iter())
                .map(|what| {
                    (
                        format!("{}: {}", what.name, what.about),
                        format!("{}: {}", what.name, what.about_zh),
                    )
                })
                .collect();
            let options: Vec<(&str, &str, &str)> = (available.iter().zip(&labels))
                .map(|(what, (english, chinese))| (what.name, english.as_str(), chinese.as_str()))
                .collect();
            available[asker.select(
                "what",
                t!("What do you want to add?", "要添加什么？"),
                &options,
                None,
            )?]
        }
    };
    if what.code && !code {
        return fail(tf!(
            "{} needs a code plugin, and this plugin has no \"main\" in plugin.json.",
            "{} 需要代码插件，而这个插件的 plugin.json 中没有 \"main\"。",
            what.name
        ));
    }
    asker.section(what.name, what.about());
    let localized = project.folder.join("locales/en-US.json").is_file();
    let mut ctx = Ctx {
        asker,
        project,
        localized,
        edits: Vec::new(),
        texts: Vec::new(),
        files: Vec::new(),
        permissions: Vec::new(),
        winc: None,
        hint: None,
    };
    (what.run)(&mut ctx)?;
    if let Some(category) = category(what.name)
        && !ctx.items("/categories").iter().any(|item| item == category)
    {
        ctx.push(&["categories"], json!(category));
    }
    let flags: Vec<&str> = SPEC.flags.iter().map(|(name, _)| *name).collect();
    ctx.asker.finish(&flags)?;
    let outputs = ctx.outputs().or_else(fail)?;
    let handler = (ctx.hint.as_ref()).map(|hint| handler::build(project, hint));
    Ok(Done {
        what: what.name,
        outputs,
        permissions: ctx.permissions,
        winc: ctx.winc,
        handler,
    })
}

/// The category of the Plugins page of Winc that the addition `name` belongs to.
fn category(name: &str) -> Option<&'static str> {
    match name {
        "server" | "filetype" | "language" | "grammar" => Some("languages"),
        "snippets" => Some("snippets"),
        "formatter" | "fixer" | "formatting" => Some("formatters"),
        "theme" | "icons" => Some("themes"),
        "document-view" | "file-page" => Some("viewers"),
        _ => None,
    }
}

/// Writes every file.
fn write(project: &Project, done: &Done) -> Result<(), String> {
    for output in &done.outputs {
        let path = project.folder.join(&output.path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::write(&path, &output.text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn print_json(project: &Project, done: &Done) {
    let paths = |created: bool| -> Vec<String> {
        (done.outputs.iter())
            .filter(|output| output.created == created)
            .map(|output| project.folder.join(&output.path).display().to_string())
            .collect()
    };
    let permissions: Vec<String> = done.permissions.iter().map(permission_name).collect();
    println!(
        "{}",
        json!({
            "plugin": project.id(),
            "added": done.what,
            "changed": paths(false),
            "created": paths(true),
            "permissions": permissions,
            "winc": done.winc,
            "handler": done.handler.as_ref().map(Handler::json),
        })
    );
}

fn report(project: &Project, done: &Done) {
    style::section(t!("Changed", "已更改"), "");
    for output in &done.outputs {
        let path = shown(&project.folder.join(&output.path));
        let mark = if output.created {
            style::ok("+")
        } else {
            style::accent("~")
        };
        println!("  {mark} {}", style::code(&path));
    }
    if !done.permissions.is_empty() {
        style::section(
            t!("Permissions", "权限"),
            t!(
                "Added to plugin.json. Winc asks the user to approve them.",
                "已添加到 plugin.json。Winc 会请用户批准它们。"
            ),
        );
        for permission in &done.permissions {
            println!("  {} {}", style::ok("+"), permission_name(permission));
        }
    }
    if let Some(range) = &done.winc {
        style::section(
            t!("Winc versions", "Winc 版本"),
            t!(
                "Raised in plugin.json to the first Winc that has this.",
                "已在 plugin.json 中提升到第一个支持此功能的 Winc。"
            ),
        );
        println!("  {} {range}", style::accent("~"));
    }
    if let Some(handler) = &done.handler {
        handler.print(&project.folder);
    }
    println!();
}

/// The address of the docs page `page`.
fn docs_url(page: &str) -> String {
    format!("{DOCS}/{page}/")
}
