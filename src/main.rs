//! wp: a guided command-line tool for writing Winc plugins.

mod add;
mod args;
mod build;
mod check;
mod ci;
mod completions;
mod dev;
mod development;
mod docs;
mod edit;
mod explain;
mod git;
mod guide;
mod icon;
mod import;
mod init;
mod lang;
mod link;
mod lint;
mod locale;
mod pack;
mod plugin;
mod project;
mod publish;
mod registry;
mod release;
mod screenshot;
mod steps;
mod style;
mod template;
mod test;
mod theme;
mod upgrade;
mod version;
mod winc;

use std::process::ExitCode;

use args::Spec;
use lang::{t, tf};

/// A command of wp.
struct Command {
    name: &'static str,
    /// The argument as the usage shows it.
    argument: &'static str,
    summary: &'static str,
    spec: &'static Spec,
    run: fn(&[String]) -> ExitCode,
}

/// Every command, in the order the usage lists them.
fn commands() -> Vec<Command> {
    let command = |name, argument, summary, spec, run| Command {
        name,
        argument,
        summary,
        spec,
        run,
    };
    vec![
        command(
            "init",
            "",
            t!(
                "Ask about a new plugin step by step and write it into plugins/",
                "一步步询问并在 plugins/ 里创建新插件"
            ),
            &init::SPEC,
            init::run,
        ),
        command(
            "add",
            "[WHAT]",
            t!(
                "Add a contribution or capability to an existing plugin",
                "给已有插件添加贡献点或能力"
            ),
            &add::SPEC,
            add::run,
        ),
        command(
            "build",
            "[FOLDER]",
            t!(
                "Build the process of a code plugin into .winc-bin",
                "把代码插件的进程构建到 .winc-bin"
            ),
            &build::SPEC,
            build::run,
        ),
        command(
            "check",
            "[FOLDER]",
            t!(
                "Report problems in a plugin folder before it is loaded or published",
                "在加载或发布前检查插件目录的问题"
            ),
            &check::SPEC,
            check::run,
        ),
        command(
            "test",
            "[FOLDER]",
            t!(
                "Run a code plugin against a pretend Winc and test what the manifest declares",
                "用模拟的 Winc 运行代码插件，并测试清单声明的内容"
            ),
            &test::SPEC,
            test::run,
        ),
        command(
            "dev",
            "[FOLDER]",
            t!(
                "Open a separate Winc with the plugin loaded for manual testing",
                "打开一个加载了此插件的独立 Winc 做手动测试"
            ),
            &dev::SPEC,
            dev::run,
        ),
        command(
            "screenshot",
            "[FOLDER]",
            t!(
                "Save a picture of the Winc that wp dev opened (macOS)",
                "保存 wp dev 所打开的 Winc 的截图（macOS）"
            ),
            &screenshot::SPEC,
            screenshot::run,
        ),
        command(
            "lint",
            "[FOLDER]",
            t!(
                "Run the linters and format checks of the process language",
                "运行进程所用语言的 lint 和格式检查"
            ),
            &lint::SPEC,
            lint::run,
        ),
        command(
            "docs",
            "QUERY",
            t!(
                "Search the plugin docs offline or print one page",
                "离线搜索插件文档，或输出一页"
            ),
            &docs::SPEC,
            docs::run,
        ),
        command(
            "locale",
            "[FOLDER]",
            t!(
                "List, add, fill, export and import the languages of a plugin",
                "列出、添加、补全、导出和导入插件的语言"
            ),
            &locale::SPEC,
            locale::run,
        ),
        command(
            "import",
            "EXTENSION",
            t!(
                "Turn a VS Code extension folder into a plugin the registry accepts",
                "把 VS Code 扩展目录转换成符合登记要求的插件"
            ),
            &import::SPEC,
            import::run,
        ),
        command(
            "icon",
            "[FOLDER]",
            t!(
                "Check the SVG icons of a plugin and tidy the files that need safe changes",
                "检查插件的 SVG 图标，并清理可以安全去掉的内容"
            ),
            &icon::SPEC,
            icon::run,
        ),
        command(
            "theme",
            "NAME",
            t!(
                "Start a color theme for a plugin from a built-in theme of Winc",
                "从 Winc 的内置主题开始为插件创建颜色主题"
            ),
            &theme::SPEC,
            theme::run,
        ),
        command(
            "explain",
            "TERM",
            t!(
                "Say what a field, permission, check code or error code means",
                "解释字段、权限、检查代码或错误代码的含义"
            ),
            &explain::SPEC,
            explain::run,
        ),
        command(
            "pack",
            "[FOLDER]",
            t!(
                "Pack the plugin into an archive and check it",
                "把插件打包成归档并检查"
            ),
            &pack::SPEC,
            pack::run,
        ),
        command(
            "link",
            "[FOLDER]",
            t!(
                "Load the plugin as a development plugin in your own Winc",
                "在你自己的 Winc 里把此插件作为开发插件加载"
            ),
            &link::LINK,
            |args| link::run(args, true),
        ),
        command(
            "unlink",
            "[FOLDER]",
            t!(
                "Remove the plugin from the development plugins of your own Winc",
                "把此插件从你自己的 Winc 的开发插件中移除"
            ),
            &link::UNLINK,
            |args| link::run(args, false),
        ),
        command(
            "release",
            "[FOLDER]",
            t!(
                "Raise the version, build archives, commit, tag, push and release",
                "提升版本、构建归档、提交、打标签、推送并发布 release"
            ),
            &release::SPEC,
            release::run,
        ),
        command(
            "publish",
            "[FOLDER]",
            t!(
                "Register the plugin in Winc Registry, change its registration or show its status",
                "在 Winc Registry 登记插件、修改登记或查看状态"
            ),
            &publish::SPEC,
            publish::run,
        ),
        command(
            "guide",
            "",
            t!(
                "Write or refresh the guide for coding agents at the repository root",
                "在仓库根目录写入或更新给编程 agent 的指南"
            ),
            &guide::SPEC,
            guide::run,
        ),
        command(
            "upgrade",
            "[FOLDER]",
            t!(
                "Bring an older plugin up to date with what Winc Registry expects",
                "让旧插件符合 Winc Registry 的要求"
            ),
            &upgrade::SPEC,
            upgrade::run,
        ),
        command(
            "language",
            "[LANGUAGE]",
            t!("Choose the interface language", "选择界面语言"),
            &lang::SPEC,
            lang::run,
        ),
        command(
            "completions",
            "SHELL",
            t!(
                "Print the completion script of a shell",
                "输出 shell 的补全脚本"
            ),
            &completions::SPEC,
            completions::run,
        ),
    ]
}

fn usage() -> String {
    let mut list = String::new();
    for command in commands() {
        let name = format!("{} {}", command.name, command.argument);
        list.push_str(&format!("  {name:<19} {}\n", command.summary));
    }
    let options = t!(
        "  --json              Print one JSON object instead of text\n  \
         --yes               Answer yes to every confirmation\n  \
         --winc PATH         The Winc program to use\n  \
         -h, --help          Show this help\n  -V, --version       Show the version\n\n\
         Without FOLDER a command uses the plugin in the current folder, or the only one in plugins/.\n\
         Run wp <command> --help for what a command does and its options.\n\n\
         wp collects nothing about you and makes no network calls of its own, except that release and\n\
         publish use GitHub. The tools of your language that wp runs may download dependencies.\n",
        "  --json              输出一个 JSON 对象而不是文本\n  \
         --yes               对所有确认都回答是\n  \
         --winc PATH         要使用的 Winc 程序\n  \
         -h, --help          显示此帮助\n  -V, --version       显示版本\n\n\
         不写 FOLDER 时，命令使用当前目录的插件，或 plugins/ 里唯一的插件。\n\
         运行 wp <command> --help 查看某个命令的作用和选项。\n\n\
         wp 不收集任何关于你的信息，自身也不访问网络，只有 release 和 publish 会使用 GitHub。\n\
         wp 运行的语言工具可能会下载依赖。\n"
    );
    format!(
        "{} {}\n\n{}\n  wp <command>\n\n{}\n{list}\n{}\n{options}",
        style::accent("wp"),
        t!(
            "a guided tool for writing Winc plugins",
            "编写 Winc 插件的引导式工具"
        ),
        style::bold(t!("Usage", "用法")),
        style::bold(t!("Commands", "命令")),
        style::bold(t!("Options", "选项")),
    )
}

/// Ends the run without a message when the reader of standard output is gone.
fn quiet_broken_pipe() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let closed = (info.payload().downcast_ref::<String>()).is_some_and(|text| {
            text.starts_with("failed printing to stdout") && text.contains("Broken pipe")
        });
        if closed {
            std::process::exit(1);
        }
        report(info);
    }));
}

fn main() -> ExitCode {
    quiet_broken_pipe();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("wp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some(name) => match commands().iter().find(|command| command.name == name) {
            Some(command) => (command.run)(&args[1..]),
            None => {
                eprintln!(
                    "{} {}",
                    style::error(t!("error:", "错误:")),
                    tf!(
                        "unknown command \"{name}\", run wp --help for the list",
                        "未知命令 \"{name}\"，运行 wp --help 查看列表"
                    )
                );
                ExitCode::from(2)
            }
        },
    }
}
