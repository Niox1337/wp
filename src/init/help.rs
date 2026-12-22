//! The text of `wp init --help`.

use crate::lang::{t, tf};
use crate::style;

/// The flags of a group: the flag as typed and what it answers in English and in Chinese.
type Flags = &'static [(&'static str, &'static str, &'static str)];

/// Each group of flags, titled in English and in Chinese.
const GROUPS: &[(&str, &str, Flags)] = &[
    (
        "Plugin",
        "插件",
        &[
            (
                "--kind declarative|code",
                "The kind of plugin",
                "插件的类型",
            ),
            (
                "--id ID",
                "The plugin id, such as acme.word-count (default: the git user name and the plugin name)",
                "插件 ID，如 acme.word-count（默认值：git 用户名加插件名）",
            ),
            (
                "--name TEXT",
                "The display name (default: made from --id when it is given)",
                "显示名称（默认值：给出 --id 时由它生成）",
            ),
            (
                "--description TEXT",
                "The one-line description (default: none)",
                "一句话描述（默认值：无）",
            ),
        ],
    ),
    (
        "License, agent and repository",
        "许可证、agent 和仓库",
        &[
            (
                "--license MIT|Apache-2.0|SPDX",
                "The license (default: MIT). Another SPDX id means you add its text",
                "许可证（默认值：MIT）。用其他 SPDX ID 时，需要你自己添加许可证文本",
            ),
            (
                "--holder TEXT",
                "The copyright holder for MIT (default: git user.name)",
                "MIT 的版权持有人（默认值：git user.name）",
            ),
            (
                "--agent claude|agents|both|none",
                "Agent guides (default: both, AGENTS.md and CLAUDE.md)",
                "编程指南（默认值：both，即 AGENTS.md 和 CLAUDE.md）",
            ),
            (
                "--repository yes|no",
                "Also set up the repository: README, .gitignore, workflow and git init. Only for an empty folder (default: yes)",
                "同时设置仓库：README、.gitignore、工作流和 git init。仅适用于空目录（默认值：yes）",
            ),
        ],
    ),
    (
        "Official plugins repository",
        "官方插件仓库",
        &[
            (
                "--folder NAME",
                "The folder in plugins/, which makes the id winc.NAME (default: the plugin name in lowercase with - between words)",
                "plugins/ 下的目录，ID 即 winc.NAME（默认值：小写的插件名，单词之间用 - 连接）",
            ),
            (
                "--section TEXT",
                "The heading of the README table that lists the plugin",
                "README 中列出该插件的表格的标题",
            ),
        ],
    ),
    (
        "Declarative plugins",
        "声明式插件",
        &[
            (
                "--add LIST",
                "Any of command, snippets, formatter, server, filetype, localization, separated by commas",
                "command、snippets、formatter、server、filetype、localization 中的任意几个，用逗号分隔",
            ),
            (
                "--program NAME",
                "The program a command runs",
                "命令运行的程序",
            ),
            (
                "--args TEXT",
                "Its arguments, separated by spaces (default: none)",
                "它的参数，用空格分隔（默认值：无）",
            ),
            (
                "--title TEXT",
                "The command title (default: NAME: Run PROGRAM)",
                "命令标题（默认值：NAME: Run PROGRAM）",
            ),
            (
                "--in terminal|background",
                "Where the command runs (default: terminal)",
                "命令的运行位置（默认值：terminal）",
            ),
            (
                "--button toolbar|tabbar|statusbar|none",
                "The command's button (default: toolbar)",
                "命令的按钮（默认值：toolbar）",
            ),
            (
                "--key KEYS",
                "A keyboard shortcut for the command, or for a code plugin's action (default: none, ctrl+alt+h for an action)",
                "命令的快捷键，或代码插件动作的快捷键（默认值：无，动作为 ctrl+alt+h）",
            ),
            (
                "--snippets-language ID",
                "The snippet language, or * for all",
                "代码片段的语言，* 表示所有语言",
            ),
            (
                "--formatter-language ID",
                "The language the formatter formats",
                "格式化器处理的语言",
            ),
            (
                "--formatter COMMAND",
                "The formatter command line",
                "格式化器的命令行",
            ),
            (
                "--server-language ID",
                "The language the server serves",
                "语言服务器服务的语言",
            ),
            (
                "--server COMMAND",
                "The language server command line",
                "语言服务器的命令行",
            ),
            (
                "--filetype-language ID",
                "The language the extensions map to",
                "扩展名对应的语言",
            ),
            (
                "--extensions LIST",
                "The file extensions, separated by commas",
                "文件扩展名，用逗号分隔",
            ),
            (
                "--localization-id TAG",
                "The BCP 47 tag of an interface language, such as ja or pt-BR",
                "界面语言的 BCP 47 标签，如 ja 或 pt-BR",
            ),
            (
                "--localization-name TEXT",
                "The name of the interface language written in that language",
                "用该语言书写的界面语言名称",
            ),
        ],
    ),
    (
        "Code plugins",
        "代码插件",
        &[
            (
                "--language NAME",
                "python, typescript, node, deno, go, rust, zig, c or other",
                "python、typescript、node、deno、go、rust、zig、c 或 other",
            ),
            (
                "--command COMMAND",
                "For other: the command line that starts the process (default: a program in .winc-bin)",
                "用于 other：启动进程的命令行（默认值：.winc-bin 中的程序）",
            ),
            (
                "--page tab|sidebar|section|panel|dock|preview|viewer|none",
                "Where the page shows (default: tab)",
                "页面的显示位置（默认值：tab）",
            ),
            (
                "--preview-languages LIST",
                "The languages a preview covers (default: markdown)",
                "预览涵盖的语言（默认值：markdown）",
            ),
            (
                "--patterns LIST",
                "The file name patterns a viewer opens (default: *.csv)",
                "查看器打开的文件名模式（默认值：*.csv）",
            ),
            (
                "--capabilities LIST",
                "Any of action, documents, completion, file, edit (default: none)",
                "action、documents、completion、file、edit 中的任意几个（默认值：无）",
            ),
            (
                "--documents-languages LIST",
                "The languages whose documents it follows (default: *)",
                "跟踪其文档的语言（默认值：*）",
            ),
        ],
    ),
    (
        "Options",
        "选项",
        &[
            (
                "--json",
                "Print one JSON object with the plugin, folder, files and guides",
                "输出一个 JSON 对象，包含插件、目录、文件和指南",
            ),
            (
                "--yes",
                "Ask nothing: use the flags and the defaults",
                "不询问：使用选项和默认值",
            ),
            (
                "--winc PATH",
                "The Winc program to read the version from",
                "用来读取版本的 Winc 程序",
            ),
            ("-h, --help", "Show this help", "显示此帮助"),
        ],
    ),
];

pub fn text() -> String {
    let mut text = tf!(
        "{} create a plugin in plugins/<last part of the id>\n\n{}\n  wp init [OPTIONS]\n\n\
         Choose what to make, name it and enter the details, such as a command or language.\n\
         Review the summary and select Create, Change something or Cancel. Esc cancels.\n\
         In the official plugins repository, choose a declarative plugin and its README table.\n\
         wp uses winc.<folder> and the repository license.\n\n\
         Flags answer prompts. --kind, --add, --page or --capabilities skips the first menu.\n\
         With --yes or without a terminal, omitted options use defaults. Missing required\n\
         flags and flags that do not apply are errors.\n",
        "{} 在 plugins/<ID 的最后一段> 中创建插件\n\n{}\n  wp init [OPTIONS]\n\n\
         选择要做的插件，输入名称，再填写命令或语言等信息。\n\
         查看摘要后选择“创建”“修改某一项”或“取消”。按 Esc 取消。\n\
         在官方插件仓库中，选择声明式插件和 README 表格。wp 使用 winc.<目录> 和仓库的许可证。\n\n\
         已用选项回答的问题不会再问。指定 --kind、--add、--page 或 --capabilities 会跳过首个菜单。\n\
         使用 --yes 或没有终端时，未指定的选项取默认值。缺少必需选项或传入不适用的选项会报错。\n",
        style::accent("wp init"),
        style::bold(t!("Usage", "用法")),
    );
    for (title, title_zh, flags) in GROUPS {
        text.push_str(&format!("\n{}\n", style::bold(t!(title, title_zh))));
        for (flag, english, chinese) in *flags {
            text.push_str(&format!(
                "  {flag}\n      {}\n",
                style::dim(t!(english, chinese))
            ));
        }
    }
    text
}
