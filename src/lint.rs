//! `wp lint`: runs the linters and format checks of the language the process is written in.

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, ExitCode};

use serde_json::json;

use crate::args::{self, Spec};
use crate::build::shown;
use crate::check;
use crate::lang::{t, tf};
use crate::project::{Kind, Project};
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp lint [FOLDER] [--fix]",
    positionals: 1,
    flags: &[("fix", false)],
    help,
};

fn help() -> String {
    args::help(
        "wp lint",
        t!(
            "run the linters and format checks of the language the process is written in",
            "运行进程所用语言的 linter 和格式检查"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Finds the language by the files of the plugin folder and runs its tools, showing their output\n\
                    as it is:\n\
                    \n\
                    \x20 Rust        cargo fmt --check, cargo clippy -- -D warnings\n\
                    \x20 Go          gofmt -l ., go vet ./...\n\
                    \x20 Zig         zig fmt --check .\n\
                    \x20 Deno        deno lint, deno fmt --check, deno check\n\
                    \x20 Python      ruff check and ruff format --check, else python3 -m py_compile\n\
                    \x20 TypeScript  eslint when the project has a configuration, else node --check on\n\
                    \x20 and Node.js JavaScript files, as node cannot check TypeScript\n\
                    \x20 C           clang-format --dry-run --Werror, only when a .clang-format exists\n\
                    \n\
                    Vendored and build folders are left out. wp installs nothing: a tool that is not installed is\n\
                    skipped with a line that names it. A declarative plugin has nothing to lint.",
                    "根据插件目录中的文件判断语言，并运行该语言的工具，输出原样显示：\n\
                    \n\
                    \x20 Rust        cargo fmt --check, cargo clippy -- -D warnings\n\
                    \x20 Go          gofmt -l ., go vet ./...\n\
                    \x20 Zig         zig fmt --check .\n\
                    \x20 Deno        deno lint, deno fmt --check, deno check\n\
                    \x20 Python      ruff check 和 ruff format --check，否则 python3 -m py_compile\n\
                    \x20 TypeScript  项目有 eslint 配置时用 eslint，否则对\n\
                    \x20 和 Node.js  JavaScript 文件运行 node --check，因为 node 无法检查 TypeScript\n\
                    \x20 C           clang-format --dry-run --Werror，仅当存在 .clang-format 时\n\
                    \n\
                    第三方依赖目录和构建目录会被排除。wp 不会安装任何东西，未安装的工具会被跳过，\n\
                    并显示一行提示，指出是哪个工具。\n\
                    声明式插件没有可检查的内容。"
                ),
            ),
            (
                t!("Fix and exit code", "修复与退出码"),
                t!(
                    "--fix runs the formatters and the safe fixes of the same tools, and the checks of the tools that\n\
                    have none. The exit code is 1 when a tool found something.",
                    "--fix 会运行这些工具的格式化器和安全修复，对没有这类功能的工具则运行其检查。\n\
                    有工具发现问题时，退出码为 1。"
                ),
            ),
        ],
    )
}

/// The extensions of the files of Python, of JavaScript and TypeScript, of the JavaScript that
/// `node --check` reads, and of C.
const PYTHON: &[&str] = &["py"];
const SCRIPT: &[&str] = &["js", "mjs", "cjs", "ts", "mts", "cts"];
const PLAIN_SCRIPT: &[&str] = &["js", "mjs", "cjs"];
const C: &[&str] = &["c", "h"];

/// What happened to one command.
enum Outcome {
    Passed,
    Failed,
    Skipped(String),
}

/// Runs `wp lint`. `args` are the arguments after `lint`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let project = match Project::open(args.positionals.first().map(Path::new)) {
        Ok(project) => project,
        Err(error) => return args.fail(&error),
    };
    let json = args.flag("json");
    if !json {
        style::section(
            t!("Lint", "代码检查"),
            &tf!(
                "{} {} in {}",
                "{} {} 位于 {}",
                project.name(),
                project.version(),
                shown(&project.folder)
            ),
        );
    }
    let commands = match plan(&project, args.flag("fix")) {
        Ok(commands) => commands,
        Err(reason) => {
            if json {
                println!(
                    "{}",
                    json!({ "plugin": project.id(), "ok": true, "steps": [], "message": reason })
                );
            } else {
                println!("\n  {}\n", style::dim(&reason));
            }
            return ExitCode::SUCCESS;
        }
    };
    if !json {
        println!();
    }
    let mut steps = Vec::new();
    let mut found = false;
    for command in &commands {
        let label = command.join(" ");
        let outcome = execute(command, &project.folder, json);
        found |= matches!(outcome, Outcome::Failed);
        if !json {
            match &outcome {
                Outcome::Passed => println!("  {} {}", style::ok("+"), style::code(&label)),
                Outcome::Failed => println!("  {} {}", style::error("x"), style::code(&label)),
                Outcome::Skipped(reason) => {
                    println!(
                        "  {}",
                        style::dim(&tf!(
                            "- {label}, skipped: {reason}",
                            "- {label}，已跳过：{reason}"
                        ))
                    );
                }
            }
        }
        steps.push(match outcome {
            Outcome::Passed => json!({ "command": label, "result": "passed" }),
            Outcome::Failed => json!({ "command": label, "result": "failed" }),
            Outcome::Skipped(reason) => {
                json!({ "command": label, "result": "skipped", "reason": reason })
            }
        });
    }
    if json {
        println!(
            "{}",
            json!({ "plugin": project.id(), "ok": !found, "steps": steps })
        );
    } else {
        println!();
    }
    if found {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The commands that lint the plugin, or why there is nothing to lint. With `fix` the
/// formatters and the safe fixes replace the checks of the tools that have them.
fn plan(project: &Project, fix: bool) -> Result<Vec<Vec<String>>, String> {
    if project.kind() == Kind::Declarative {
        return Err(t!(
            "Nothing to lint, a declarative plugin is only a manifest.",
            "没有可检查的内容，声明式插件只有一份清单。"
        )
        .to_owned());
    }
    let folder = &project.folder;
    let has = |name: &str| folder.join(name).is_file();
    let pick = |check: &[&str], fixed: &[&str]| words(if fix { fixed } else { check });
    let tree = check::context(project, false).tree;
    let files = |extensions: &[&str]| -> Vec<String> {
        tree.iter()
            .filter(|entry| !entry.link && !entry.path.starts_with("cjson/"))
            .filter(|entry| {
                (entry.path.rsplit_once('.')).is_some_and(|(_, found)| extensions.contains(&found))
            })
            .map(|entry| entry.path.clone())
            .collect()
    };
    let deno = has("deno.json")
        || has("deno.jsonc")
        || project
            .main_command()
            .is_ok_and(|command| command[0].rsplit(['/', '\\']).next() == Some("deno"));
    if has("Cargo.toml") {
        Ok(vec![
            pick(&["cargo", "fmt", "--check"], &["cargo", "fmt"]),
            pick(
                &["cargo", "clippy", "--", "-D", "warnings"],
                &[
                    "cargo",
                    "clippy",
                    "--fix",
                    "--allow-dirty",
                    "--allow-staged",
                    "--",
                    "-D",
                    "warnings",
                ],
            ),
        ])
    } else if has("go.mod") {
        Ok(vec![
            pick(&["gofmt", "-l", "."], &["gofmt", "-w", "."]),
            words(&["go", "vet", "./..."]),
        ])
    } else if has("build.zig") {
        Ok(vec![pick(
            &["zig", "fmt", "--check", "."],
            &["zig", "fmt", "."],
        )])
    } else if deno {
        let mut commands = vec![
            pick(&["deno", "lint"], &["deno", "lint", "--fix"]),
            pick(&["deno", "fmt", "--check"], &["deno", "fmt"]),
            words(&["deno", "check"]),
        ];
        for command in &mut commands {
            command.extend(files(SCRIPT));
        }
        Ok(commands)
    } else if !files(PYTHON).is_empty() {
        if installed("ruff") {
            Ok(vec![
                pick(&["ruff", "check"], &["ruff", "check", "--fix"]),
                pick(&["ruff", "format", "--check"], &["ruff", "format"]),
            ])
        } else {
            let mut command = words(&["python3", "-m", "py_compile"]);
            command.extend(files(PYTHON));
            Ok(vec![command])
        }
    } else if !files(SCRIPT).is_empty() {
        if eslint_configured(folder) {
            Ok(vec![pick(&["eslint", "."], &["eslint", "--fix", "."])])
        } else if files(PLAIN_SCRIPT).is_empty() {
            Err(t!(
                "Nothing to lint, node cannot check TypeScript and there is no eslint configuration.",
                "没有可检查的内容，node 无法检查 TypeScript，而且没有 eslint 配置。"
            )
            .to_owned())
        } else {
            Ok(files(PLAIN_SCRIPT)
                .into_iter()
                .map(|file| words(&["node", "--check", &file]))
                .collect())
        }
    } else if !files(C).is_empty() {
        if !has(".clang-format") {
            return Err(t!(
                "Nothing to lint, there is no .clang-format.",
                "没有可检查的内容，因为没有 .clang-format。"
            )
            .to_owned());
        }
        let mut command = pick(
            &["clang-format", "--dry-run", "--Werror"],
            &["clang-format", "-i"],
        );
        command.extend(files(C));
        Ok(vec![command])
    } else {
        Err(t!(
            "Nothing to lint, wp does not know the language of this process.",
            "没有可检查的内容，wp 不认识这个进程所用的语言。"
        )
        .to_owned())
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Whether `program` starts.
fn installed(program: &str) -> bool {
    Command::new(program).arg("--version").output().is_ok()
}

/// Whether the folder has a configuration of eslint.
fn eslint_configured(folder: &Path) -> bool {
    let configs = [
        "eslint.config.js",
        "eslint.config.mjs",
        "eslint.config.cjs",
        "eslint.config.ts",
        "eslint.config.mts",
        "eslint.config.cts",
        ".eslintrc",
        ".eslintrc.js",
        ".eslintrc.cjs",
        ".eslintrc.json",
        ".eslintrc.yml",
        ".eslintrc.yaml",
    ];
    configs.iter().any(|name| folder.join(name).is_file())
        || std::fs::read_to_string(folder.join("package.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .is_some_and(|package| package.get("eslintConfig").is_some())
}

/// Runs `command` in `folder`, with the eslint of the project's `node_modules` when there is
/// one. With `quiet` its output goes to standard error. `gofmt -l` exits with 0 and lists the
/// files it would change, so any output of it counts as a finding.
fn execute(command: &[String], folder: &Path, quiet: bool) -> Outcome {
    let local = folder.join(if cfg!(windows) {
        "node_modules/.bin/eslint.cmd"
    } else {
        "node_modules/.bin/eslint"
    });
    let mut process = if command[0] == "eslint" && local.is_file() {
        Command::new(local)
    } else {
        Command::new(&command[0])
    };
    process.args(&command[1..]).current_dir(folder);
    let lists = command[0] == "gofmt" && command[1] == "-l";
    let result = if lists {
        process.output().map(|output| {
            let listed = String::from_utf8_lossy(&output.stdout);
            if quiet {
                eprint!("{listed}");
            } else {
                print!("{listed}");
            }
            output.status.success() && listed.trim().is_empty()
        })
    } else {
        if quiet {
            process.stdout(std::io::stderr());
        }
        process.status().map(|status| status.success())
    };
    match result {
        Ok(true) => Outcome::Passed,
        Ok(false) => Outcome::Failed,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            Outcome::Skipped(tf!("{} was not found", "找不到 {}", command[0]))
        }
        Err(error) => Outcome::Skipped(tf!(
            "cannot run {}: {error}",
            "无法运行 {}：{error}",
            command[0]
        )),
    }
}
