//! The choices behind the questions of `wp init`: the options of each list, the flag names and
//! the checks of typed answers.

use crate::lang::{t, tf};
use crate::plugin::{
    BUILT_IN_LANGUAGES, Runtime, language_tag, plain_program, registry_id, valid_id,
};

use super::ask::Options;
use super::{folder_problem, plugin_folder};

pub const START: Options = &[
    (
        "command",
        "A command with a toolbar button",
        "带工具栏按钮的命令",
    ),
    ("snippets", "Code snippets", "代码片段"),
    ("formatter", "A formatter", "格式化器"),
    ("server", "A language server", "语言服务器"),
    ("filetype", "A file type", "文件类型"),
    (
        "localization",
        "An interface language for Winc",
        "Winc 界面语言",
    ),
    ("several", "Several of these", "以上多项"),
    (
        "tab",
        "A code plugin with a page in a tab",
        "代码插件，页面在标签页中",
    ),
    (
        "sidebar",
        "A code plugin with a page in a sidebar",
        "代码插件，页面在侧边栏中",
    ),
    (
        "panel",
        "A code plugin with a page in a side panel",
        "代码插件，页面在侧面板中",
    ),
    (
        "other",
        "Another code plugin: preview, file viewer, completion, documents",
        "其他代码插件：预览、文件查看器、补全、文档",
    ),
];

pub const KINDS: Options = &[
    (
        "declarative",
        "Declarative: commands, snippets, formatters, language servers, file types",
        "声明式插件：命令、代码片段、格式化器、语言服务器、文件类型",
    ),
    (
        "code",
        "Code: your own program that draws pages, follows documents, adds completions",
        "代码插件：你自己的程序，可绘制页面、跟踪文档、添加补全",
    ),
];

pub const LANGUAGES: &[(&str, &str, &str, Runtime)] = &[
    (
        "python",
        "Python 3: a single main.py, no build step",
        "Python 3：单个 main.py，无需构建",
        Runtime::Python,
    ),
    (
        "typescript",
        "TypeScript: a single main.ts that Node.js runs directly, no build step",
        "TypeScript：单个 main.ts，由 Node.js 直接运行，无需构建",
        Runtime::TypeScript,
    ),
    (
        "node",
        "Node.js (JavaScript): a single main.js, no build step",
        "Node.js (JavaScript)：单个 main.js，无需构建",
        Runtime::Node,
    ),
    (
        "deno",
        "Deno: a single main.ts, no build step",
        "Deno：单个 main.ts，无需构建",
        Runtime::Deno,
    ),
    (
        "go",
        "Go: a Go module, built with go build",
        "Go：Go 模块，用 go build 构建",
        Runtime::Go,
    ),
    (
        "rust",
        "Rust: a cargo package, built with cargo build --release",
        "Rust：cargo 包，用 cargo build --release 构建",
        Runtime::Rust,
    ),
    (
        "zig",
        "Zig: build.zig and src/main.zig, built with zig build",
        "Zig：build.zig 和 src/main.zig，用 zig build 构建",
        Runtime::Zig,
    ),
    (
        "c",
        "C: main.c with CMake and cJSON, built with cmake",
        "C：main.c 加 CMake 和 cJSON，用 cmake 构建",
        Runtime::C,
    ),
    (
        "other",
        "Other: any language, you give the command that starts the process",
        "其他：任意语言，由你给出启动进程的命令",
        Runtime::Other,
    ),
];

pub const PAGES: Options = &[
    (
        "tab",
        "A tab, opened from a button on the tab bar",
        "标签页：从标签栏的按钮打开",
    ),
    ("sidebar", "A view in the sidebar", "侧边栏中的视图"),
    (
        "section",
        "A collapsible section below the file tree",
        "文件树下方的折叠区",
    ),
    (
        "panel",
        "A panel at the right of the window",
        "窗口右侧的面板",
    ),
    (
        "dock",
        "A tab in the terminal panel, opened from a button on the status bar",
        "终端面板中的标签页：从状态栏的按钮打开",
    ),
    (
        "preview",
        "A live preview next to documents of some languages",
        "某些语言的文档旁的实时预览",
    ),
    (
        "viewer",
        "A viewer that opens files by name, like *.csv",
        "按文件名打开文件的查看器，如 *.csv",
    ),
    (
        "none",
        "No page: it works through shortcuts or documents",
        "无页面：通过快捷键或文档工作",
    ),
];

pub const AGENTS: Options = &[
    ("claude", "Claude Code: CLAUDE.md", "Claude Code：CLAUDE.md"),
    (
        "agents",
        "Codex, Cursor, Gemini CLI or another agent that reads AGENTS.md",
        "Codex、Cursor、Gemini CLI 或其他读取 AGENTS.md 的 agent",
    ),
    (
        "both",
        "Both: AGENTS.md, and a CLAUDE.md that imports it",
        "两者：AGENTS.md，以及导入它的 CLAUDE.md",
    ),
    ("none", "None", "无"),
];

pub const REPOSITORY: Options = &[
    (
        "yes",
        "Yes: README, .gitignore and a workflow that checks the plugins",
        "是：README、.gitignore，以及检查插件的工作流",
    ),
    ("no", "No: only the plugin", "否：只创建插件"),
];

pub const ADDS: Options = &[
    (
        "command",
        "A command that runs a program, with a button or a shortcut",
        "运行程序的命令，可带按钮或快捷键",
    ),
    ("snippets", "Snippets for a language", "某种语言的代码片段"),
    (
        "formatter",
        "A formatter for a language",
        "某种语言的格式化器",
    ),
    (
        "server",
        "A language server for a language",
        "某种语言的语言服务器",
    ),
    (
        "filetype",
        "File extensions for an existing language",
        "已有语言的文件扩展名",
    ),
    (
        "localization",
        "An interface language for Winc",
        "Winc 的界面语言",
    ),
];

pub const PLACES: Options = &[
    (
        "terminal",
        "In a terminal tab, so the user sees the output",
        "在终端标签页中运行，用户能看到输出",
    ),
    (
        "background",
        "In the background, output goes to the log",
        "在后台运行，输出写入日志",
    ),
];

pub const BUTTONS: Options = &[
    (
        "toolbar",
        "On the plugin toolbar below the tab bar",
        "标签栏下方的插件工具栏",
    ),
    ("tabbar", "At the right end of the tab bar", "标签栏右端"),
    ("statusbar", "On the status bar", "状态栏"),
    ("none", "No button", "不加按钮"),
];

pub const CAPABILITIES: Options = &[
    (
        "action",
        "A keyboard shortcut that sends an action to the process",
        "向进程发送动作的快捷键",
    ),
    (
        "documents",
        "Follow open documents of some languages",
        "跟踪某些语言的已打开文档",
    ),
    (
        "completion",
        "Add items to the completion list",
        "向补全列表添加条目",
    ),
    (
        "file",
        "Read and write files in the workspace (permission \"file\")",
        "读写工作区中的文件（权限 \"file\"）",
    ),
    (
        "edit",
        "Change documents through the editor (permission \"edit\")",
        "通过编辑器修改文档（权限 \"edit\"）",
    ),
];

pub const ACTION: usize = 0;
pub const DOCUMENTS: usize = 1;
pub const COMPLETION: usize = 2;
pub const FILE: usize = 3;
pub const EDIT: usize = 4;

/// Every flag that answers a question.
pub const FLAGS: &[&str] = &[
    "kind",
    "id",
    "name",
    "localization-id",
    "localization-name",
    "description",
    "license",
    "holder",
    "agent",
    "add",
    "program",
    "args",
    "title",
    "in",
    "button",
    "key",
    "snippets-language",
    "formatter-language",
    "formatter",
    "server-language",
    "server",
    "filetype-language",
    "extensions",
    "language",
    "command",
    "page",
    "preview-languages",
    "patterns",
    "capabilities",
    "documents-languages",
    "repository",
    "folder",
    "section",
];

pub fn text_problem(text: &str) -> Result<(), String> {
    if text.is_empty() || text.chars().any(char::is_control) {
        Err(t!(
            "Enter some text, without control characters.",
            "请输入文本，不要包含控制字符。"
        )
        .to_owned())
    } else {
        Ok(())
    }
}

pub fn no_control_characters(text: &str) -> Result<(), String> {
    if text.chars().any(char::is_control) {
        Err(t!("Use no control characters.", "不要使用控制字符。").to_owned())
    } else {
        Ok(())
    }
}

pub fn plugin_id(id: &str) -> Result<(), String> {
    if registry_id(id) {
        Ok(())
    } else {
        Err(t!(
            "Use lowercase letters, digits, - and _ in two or more parts joined by dots.",
            "用小写字母、数字、- 和 _，由点连接成两段或更多段。"
        )
        .to_owned())
    }
}

/// Checks an id and that its folder is free.
pub fn new_plugin_id(id: &str) -> Result<(), String> {
    plugin_id(id)?;
    folder_problem(&plugin_folder(id)).map_or(Ok(()), Err)
}

/// Checks the folder of an official plugin: no dots, and its id `winc.<folder>` is valid and free.
pub fn new_folder(folder: &str) -> Result<(), String> {
    if folder.contains('.') {
        return Err(t!("Use no dots in the folder name.", "目录名中不要使用点。").to_owned());
    }
    new_plugin_id(&format!("winc.{folder}"))
}

pub fn display_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().any(char::is_control) {
        Err(t!(
            "The name needs text and no control characters.",
            "名称需要有文字，且不含控制字符。"
        )
        .to_owned())
    } else {
        Ok(())
    }
}

pub fn program_name(program: &str) -> Result<(), String> {
    if plain_program(program) {
        Ok(())
    } else {
        Err(t!(
            "Use a program name: letters, digits and . _ - +",
            "请使用程序名：字母、数字和 . _ - +"
        )
        .to_owned())
    }
}

pub fn language_id(text: &str) -> Result<(), String> {
    if valid_id(text) {
        Ok(())
    } else {
        Err(t!(
            "Use a language id: lowercase letters, digits, . - _",
            "请使用语言 ID：小写字母、数字、. - _"
        )
        .to_owned())
    }
}

pub fn language_or_any(text: &str) -> Result<(), String> {
    if text == "*" {
        Ok(())
    } else {
        language_id(text)
    }
}

pub fn command_line(text: &str) -> Result<(), String> {
    if text.is_empty() {
        Err(t!("Enter the command line.", "请输入命令行。").to_owned())
    } else {
        Ok(())
    }
}

pub fn shortcut_keys(key: &str) -> Result<(), String> {
    if key.contains(char::is_whitespace) {
        Err(t!(
            "Write the keys joined with +, without spaces.",
            "按键用 + 连接，不要加空格。"
        )
        .to_owned())
    } else {
        Ok(())
    }
}

pub fn extension(text: &str) -> bool {
    !text.is_empty() && !text.contains(['.', '/', '\\', ' '])
}

pub fn pattern(text: &str) -> bool {
    !text.is_empty() && !text.contains(['/', '\\', ':'])
}

pub fn language_or_any_item(text: &str) -> bool {
    language_or_any(text).is_ok()
}

/// Accepts a BCP 47 language tag that is not one of the languages built into Winc.
pub fn interface_language(text: &str) -> Result<(), String> {
    match language_tag(text) {
        None => Err(t!(
            "Use a BCP 47 language tag such as ja or pt-BR.",
            "请使用 BCP 47 语言标签，如 ja 或 pt-BR。"
        )
        .to_owned()),
        Some(tag)
            if BUILT_IN_LANGUAGES
                .iter()
                .any(|built_in| built_in.eq_ignore_ascii_case(&tag)) =>
        {
            Err(tf!(
                "{tag} is built into Winc and cannot come from a plugin.",
                "{tag} 已内置于 Winc，不能由插件提供。"
            ))
        }
        Some(_) => Ok(()),
    }
}
