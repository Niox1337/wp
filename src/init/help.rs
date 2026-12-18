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
                "The agent guide to write (default: claude)",
                "要写入的 agent 指南（默认值：claude）",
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
                "Any of command, snippets, formatter, server, filetype, separated by commas",
                "command、snippets、formatter、server、filetype 中的任意几个，用逗号分隔",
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
                "--page tab|sidebar|panel|preview|viewer|none",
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
        "{} ask about a new plugin step by step and write it\n\n{}\n  wp init [OPTIONS]\n\n\
         The plugin goes into plugins/<last part of the id> in the current folder.\n\n\
         In the official plugins repository (a remote is DEEIX-AI/winc-plugins) the plugin is declarative with\n\
         the id winc.<folder> and the license of the repository, wp asks about neither, and writes the\n\
         files of the other plugins there. It adds a row to the table of the README that lists the plugin.\n\n\
         Every question has a flag, and a question whose flag is given is not asked. Without a\n\
         terminal, or with --yes, a question without a flag takes its default, or fails naming the\n\
         flag when it has none. A flag that the other answers make useless is an error.\n",
        "{} 逐步询问新插件的信息并写出它\n\n{}\n  wp init [OPTIONS]\n\n\
         插件会写入当前目录的 plugins/<ID 的最后一段>。\n\n\
         在官方插件仓库（有一个远程仓库是 DEEIX-AI/winc-plugins）中，插件是声明式的，\n\
         ID 为 winc.<目录>，许可证沿用仓库的许可证。wp 不会询问这两项，并写入与其他插件\n\
         相同的文件，还会在 README 中列出插件的表格里添加一行。\n\n\
         每个问题都有对应的选项，已给出选项的问题不会再问。没有终端或使用 --yes 时，没有\n\
         选项的问题取默认值，没有默认值则报错并指出需要的选项。如果其他答案使某个选项\n\
         失去作用，也会报错。\n",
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
