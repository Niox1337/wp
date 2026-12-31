//! `wp build`: builds the process of a code plugin into `.winc-bin/`.

mod targets;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::lang::{t, tf};
use crate::project::{Kind, Project};
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp build [FOLDER] [--all-targets]",
    positionals: 1,
    flags: &[("all-targets", false)],
    help,
};

fn help() -> String {
    args::help(
        "wp build",
        t!(
            "build the process of a code plugin into .winc-bin",
            "把代码插件的进程构建到 .winc-bin 中"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Runs the toolchain the plugin folder uses, found by Cargo.toml, go.mod, build.zig,\n\
                    CMakeLists.txt or a build script in package.json, and copies the program to where main.command\n\
                    points. A process that runs from source and a declarative plugin need no build.",
                    "运行插件目录所用的工具链（通过 Cargo.toml、go.mod、build.zig、CMakeLists.txt 或 package.json 中的\n\
                    build 脚本识别），并把程序复制到 main.command 指向的位置。从源码运行的进程和声明式插件无需构建。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--all-targets   Build the program for every platform key (macos-arm64, macos-x64, linux-arm64,\n\
                    \x20               linux-x64, windows-arm64, windows-x64) that the toolchains here can reach, into\n\
                    \x20               .winc-bin/targets/<key>. Go builds through GOOS and GOARCH, Zig through\n\
                    \x20               -Dtarget, CMake through zig cc, Rust through cargo build --target or cargo\n\
                    \x20               zigbuild. wp installs nothing. It lists the keys it could not build with the\n\
                    \x20               reason and the GitHub runner that can. wp release takes its programs from\n\
                    \x20               GitHub Actions instead.",
                    "--all-targets   为工具链能够触达的每个平台标识（macos-arm64、macos-x64、linux-arm64、linux-x64、\n\
                    \x20               windows-arm64、windows-x64）构建程序，输出到 .winc-bin/targets/<标识>。Go 通过\n\
                    \x20               GOOS 和 GOARCH 构建，Zig 通过 -Dtarget，CMake 通过 zig cc，Rust 通过\n\
                    \x20               cargo build --target 或 cargo zigbuild。wp 不会安装任何东西。无法构建的标识会连同\n\
                    \x20               原因，以及能构建它的 GitHub runner 一起列出。wp release 不使用这些程序，\n\
                    \x20               而是使用 GitHub Actions 构建的程序。"
                ),
            ),
            (
                t!("Another build", "其他构建方式"),
                t!(
                    "Name it in the wp.toml at the repository root:\n\
                    \n\
                    \x20 [plugins.<plugin folder>]\n\
                    \x20 build = \"make release\"\n\
                    \x20 output = \"out/my-plugin\"",
                    "在仓库根目录的 wp.toml 中指定：\n\
                    \n\
                    \x20 [plugins.<插件目录>]\n\
                    \x20 build = \"make release\"\n\
                    \x20 output = \"out/my-plugin\""
                ),
            ),
        ],
    )
}

/// The result of [`build`].
pub struct Built {
    /// Whether a program was built. False when the process runs from source or there is none.
    pub built: bool,
    /// The program, or the source file the process runs. `None` for a declarative plugin.
    pub program: Option<PathBuf>,
    /// `main.command` for this platform as program and arguments, empty for a declarative plugin.
    pub command: Vec<String>,
}

/// Runs `wp build`. `args` are the arguments after `build`.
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
            t!("Build", "构建"),
            &tf!(
                "{} {} in {}",
                "{} {} 位于 {}",
                project.name(),
                project.version(),
                shown(&project.folder)
            ),
        );
    }
    if args.flag("all-targets") && targets::compiled(&project) {
        return targets::run(&project, &args);
    }
    let built = match build(&project, json) {
        Ok(built) => built,
        Err(error) => return args.fail(&error),
    };
    if json {
        println!(
            "{}",
            json!({
                "plugin": project.id(),
                "built": built.built,
                "program": built.program.as_deref().map(|path| path.display().to_string()),
                "command": built.command,
            })
        );
        return ExitCode::SUCCESS;
    }
    println!();
    match (&built.program, built.built) {
        (Some(program), true) => println!(
            "  {} {} {}",
            style::ok("+"),
            t!("built", "已构建"),
            style::code(&shown(program))
        ),
        (Some(program), false) => println!(
            "  {}",
            style::dim(&tf!(
                "Nothing to build, the process runs {} from source.",
                "无需构建，进程直接从源码运行 {}。",
                shown(program)
            ))
        ),
        (None, _) if project.kind() == Kind::Declarative => println!(
            "  {}",
            style::dim(t!(
                "Nothing to build, a declarative plugin is only a manifest.",
                "无需构建，声明式插件只有一份清单。"
            ))
        ),
        (None, _) => println!(
            "  {}",
            style::dim(t!(
                "Nothing to build, main.command names no file in the plugin folder.",
                "无需构建，main.command 没有指向插件目录中的文件。"
            ))
        ),
    }
    println!();
    ExitCode::SUCCESS
}

/// Makes sure the program that `main.command` starts exists. A process that runs from source
/// needs no build, a program in `.winc-bin/` is built by the recipe in `wp.toml` or by the
/// toolchain the plugin folder's files point to. With `quiet` the output of the toolchain goes to
/// standard error.
pub fn build(project: &Project, quiet: bool) -> Result<Built, String> {
    if project.kind() == Kind::Declarative {
        return Ok(Built {
            built: false,
            program: None,
            command: Vec::new(),
        });
    }
    let command = project.main_command()?;
    let target = PathBuf::from(&command[0]);
    if !target.starts_with(project.folder.join(".winc-bin")) {
        let script = (command[1..].iter())
            .map(PathBuf::from)
            .find(|word| word.starts_with(&project.folder));
        if let Some(script) = script.as_ref().filter(|script| !script.is_file()) {
            return Err(tf!(
                "{} does not exist, main.command runs it",
                "{} 不存在，而 main.command 会运行它",
                script.display()
            ));
        }
        return Ok(Built {
            built: false,
            program: script,
            command,
        });
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    if let Some(source) = compile(project, &target, quiet)? {
        let same = (dunce::canonicalize(&source).ok())
            .zip(dunce::canonicalize(&target).ok())
            .is_some_and(|(source, target)| source == target);
        if !same {
            if !source.is_file() {
                return Err(tf!(
                    "the build did not produce {}",
                    "构建没有生成 {}",
                    source.display()
                ));
            }
            let _ = fs::remove_file(&target);
            fs::copy(&source, &target).map_err(|error| {
                tf!(
                    "cannot copy {} to {}: {error}",
                    "无法把 {} 复制到 {}：{error}",
                    source.display(),
                    target.display()
                )
            })?;
        }
    }
    if !target.is_file() {
        return Err(tf!(
            "the build did not produce {}",
            "构建没有生成 {}",
            target.display()
        ));
    }
    make_executable(&target)?;
    Ok(Built {
        built: true,
        program: Some(target),
        command,
    })
}

/// Runs the build of the plugin and returns the file to copy to `target`, or `None` when the
/// build writes `target` itself.
fn compile(project: &Project, target: &Path, quiet: bool) -> Result<Option<PathBuf>, String> {
    let folder = &project.folder;
    let name = target.file_name().unwrap_or_default();
    if let Some((line, output)) = configured(project)? {
        execute(shell(&line), &line, folder, quiet)?;
        return Ok(output.map(|output| folder.join(output)));
    }
    let tool = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        command.args(args);
        let label = format!("{} {}", program.trim_end_matches(".cmd"), args.join(" "));
        execute(command, &label, folder, quiet)
    };
    if folder.join("Cargo.toml").is_file() {
        tool("cargo", &["build", "--release"])?;
        Ok(Some(folder.join("target/release").join(name)))
    } else if folder.join("go.mod").is_file() {
        tool("go", &["build", "-o", &target.to_string_lossy()])?;
        Ok(None)
    } else if folder.join("build.zig").is_file() {
        tool("zig", &["build", "-Doptimize=ReleaseFast"])?;
        Ok(Some(folder.join("zig-out/bin").join(name)))
    } else if folder.join("CMakeLists.txt").is_file() {
        tool(
            "cmake",
            &["-S", ".", "-B", "build", "-DCMAKE_BUILD_TYPE=Release"],
        )?;
        tool("cmake", &["--build", "build", "--config", "Release"])?;
        Ok(["build", "build/Release"]
            .iter()
            .map(|dir| folder.join(dir).join(name))
            .find(|path| path.is_file()))
    } else if has_build_script(folder) {
        tool(
            if cfg!(windows) { "npm.cmd" } else { "npm" },
            &["run", "build"],
        )?;
        Ok(None)
    } else {
        Err(tf!(
            "no way to build {}: add a [plugins.{}] entry to wp.toml, or a Cargo.toml, go.mod, \
             build.zig, CMakeLists.txt or a package.json with a build script",
            "不知道如何构建 {}：请在 wp.toml 中添加 [plugins.{}] 条目，或者添加 Cargo.toml、go.mod、\
             build.zig、CMakeLists.txt，或带有 build 脚本的 package.json",
            shown(folder),
            folder.file_name().unwrap_or_default().to_string_lossy()
        ))
    }
}

/// The build command and the output file of this plugin in the `wp.toml` at the repository root.
fn configured(project: &Project) -> Result<Option<(String, Option<String>)>, String> {
    let path = project.root.join("wp.toml");
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let table: toml::Table = text
        .parse()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let name = project
        .folder
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let Some(entry) = table.get("plugins").and_then(|plugins| plugins.get(&*name)) else {
        return Ok(None);
    };
    let text = |key: &str| entry.get(key).and_then(toml::Value::as_str);
    let build = text("build").ok_or_else(|| {
        tf!(
            "{}: [plugins.{name}] needs build",
            "{}：[plugins.{name}] 需要 build",
            path.display()
        )
    })?;
    Ok(Some((build.to_owned(), text("output").map(str::to_owned))))
}

/// Whether the `package.json` in `folder` has a `build` script.
fn has_build_script(folder: &Path) -> bool {
    fs::read_to_string(folder.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|package| package.pointer("/scripts/build").is_some())
}

/// A command that runs `line` through the platform shell.
pub fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd");
        command.arg("/C").raw_arg(line);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.arg("-c").arg(line);
        command
    }
}

/// Runs `command` in `folder` and waits. With `quiet` its standard output goes to standard
/// error. `label` names the command in errors.
fn execute(mut command: Command, label: &str, folder: &Path, quiet: bool) -> Result<(), String> {
    command.current_dir(folder);
    if quiet {
        command.stdout(std::io::stderr());
    }
    let status = command.status().map_err(|error| {
        let program = command.get_program().to_string_lossy().into_owned();
        if error.kind() == ErrorKind::NotFound {
            let install = match program.trim_end_matches(".cmd") {
                "cargo" => t!("Rust from https://rustup.rs", "Rust（https://rustup.rs）"),
                "go" => t!("Go from https://go.dev/dl", "Go（https://go.dev/dl）"),
                "zig" => t!(
                    "Zig from https://ziglang.org/download",
                    "Zig（https://ziglang.org/download）"
                ),
                "cmake" => t!(
                    "CMake from https://cmake.org/download",
                    "CMake（https://cmake.org/download）"
                ),
                "npm" => t!(
                    "Node.js from https://nodejs.org",
                    "Node.js（https://nodejs.org）"
                ),
                other => other,
            };
            tf!(
                "{program} was not found, install {install} and run wp build again",
                "找不到 {program}，请安装 {install}，然后再次运行 wp build"
            )
        } else {
            tf!(
                "cannot run {program}: {error}",
                "无法运行 {program}：{error}"
            )
        }
    })?;
    if status.success() {
        Ok(())
    } else {
        Err(tf!(
            "{label} failed with {status}",
            "{label} 失败，{status}"
        ))
    }
}

/// Sets the executable bits of `path` on macOS and Linux.
fn make_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let error = |error: std::io::Error| format!("{}: {error}", path.display());
        let mut permissions = fs::metadata(path).map_err(error)?.permissions();
        permissions.set_mode(permissions.mode() | 0o111);
        fs::set_permissions(path, permissions).map_err(error)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// `path` relative to the current folder when it is inside it, `.` for the folder itself.
pub fn shown(path: &Path) -> String {
    let relative = std::env::current_dir()
        .ok()
        .and_then(|current| path.strip_prefix(current).ok().map(Path::to_path_buf));
    match relative {
        Some(relative) if relative.as_os_str().is_empty() => ".".to_owned(),
        Some(relative) => relative.display().to_string(),
        None => path.display().to_string(),
    }
}
