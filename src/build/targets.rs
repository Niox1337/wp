//! `wp build --all-targets`: builds the process for every platform key that the toolchains on
//! this machine can reach.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::{Value, json};

use super::{build, configured, shown};
use crate::args::Args;
use crate::lang::{t, tf};
use crate::project::Project;
use crate::release::{self, archive};
use crate::style;

/// Whether `main.command` runs a program in `.winc-bin/` on any platform.
pub fn compiled(project: &Project) -> bool {
    ["macos", "linux", "windows"]
        .iter()
        .any(|os| release::program(project, os).is_some())
}

/// Builds every key and prints what was built and what was not.
pub fn run(project: &Project, args: &Args) -> ExitCode {
    let json = args.flag("json");
    let folder = project.folder.join(".winc-bin/targets");
    if let Err(error) = fs::create_dir_all(&folder) {
        return args.fail(&format!("{}: {error}", folder.display()));
    }
    let (mut built, mut skipped) = (Vec::new(), Vec::new());
    if !json {
        println!();
    }
    for key in archive::KEYS {
        match target(project, key, &folder) {
            Ok(path) => {
                if !json {
                    println!(
                        "  {} {key:<14} {}",
                        style::ok("+"),
                        style::code(&shown(&path))
                    );
                }
                built.push((key, path));
            }
            Err(reason) => {
                if !json {
                    println!(
                        "  {} {key:<14} {}",
                        style::dim("-"),
                        style::dim(&tf!(
                            "{reason} (GitHub runner: {})",
                            "{reason}（GitHub runner：{}）",
                            runner(key)
                        ))
                    );
                }
                skipped.push((key, reason));
            }
        }
    }
    if built.is_empty() {
        return args.fail(t!("no program could be built", "没有任何程序能构建"));
    }
    if json {
        let built: Vec<Value> = (built.iter())
            .map(|(key, path)| json!({ "key": key, "program": path }))
            .collect();
        let skipped: Vec<Value> = (skipped.iter())
            .map(|(key, reason)| json!({ "key": key, "reason": reason, "runner": runner(key) }))
            .collect();
        println!(
            "{}",
            json!({ "plugin": project.id(), "built": built, "skipped": skipped })
        );
    } else {
        println!(
            "\n  {}\n",
            style::dim(t!(
                "wp release takes the programs from .winc-bin/targets when --artifacts is not given. Put programs\n  \
                 built on other machines or GitHub runners there, named after the key.",
                "没有给出 --artifacts 时，wp release 会从 .winc-bin/targets 中取用程序。在其他机器或\n  \
                 GitHub runner 上构建的程序也可以放进去，以平台标识命名。"
            ))
        );
    }
    ExitCode::SUCCESS
}

/// The GitHub runner that builds `key` natively.
fn runner(key: &str) -> &'static str {
    match key {
        "macos-arm64" => "macos-latest",
        "macos-x64" => "macos-15-intel",
        "linux-arm64" => "ubuntu-24.04-arm",
        "linux-x64" => "ubuntu-latest",
        "windows-arm64" => "windows-11-arm",
        _ => "windows-latest",
    }
}

/// Builds the program of `key` and copies it to `folder/<key>`, with `.exe` for Windows. The
/// error says why the toolchains here cannot build it.
fn target(project: &Project, key: &str, folder: &Path) -> Result<PathBuf, String> {
    let os = archive::platform(key);
    let name = release::program(project, os).ok_or_else(|| {
        tf!(
            "main.command has no program in .winc-bin/ for {os}",
            "main.command 中没有适用于 {os} 的 .winc-bin/ 程序"
        )
    })?;
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    let file = if os == "windows" {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    };
    let out = folder.join(if os == "windows" {
        format!("{key}.exe")
    } else {
        key.to_owned()
    });
    let made = compile(project, key, &file, &out)?;
    if made != out {
        let _ = fs::remove_file(&out);
        fs::copy(&made, &out).map_err(|error| {
            tf!(
                "cannot copy {}: {error}",
                "无法复制 {}：{error}",
                made.display()
            )
        })?;
    }
    Ok(out)
}

/// Runs the build that the plugin folder uses for `key` and returns the program it made, named
/// `file`. Go writes it to `out` itself.
fn compile(project: &Project, key: &str, file: &str, out: &Path) -> Result<PathBuf, String> {
    let folder = &project.folder;
    let single = t!(
        "the build of this plugin makes a program for this machine only",
        "这个插件的构建只会生成适用于本机的程序"
    );
    if configured(project)?.is_some() {
        return own_platform(project, key, single);
    }
    let (os, arch) = key.split_once('-').unwrap_or((key, ""));
    let zig = zig_triple(os, arch);
    if folder.join("Cargo.toml").is_file() {
        rust(folder, os, arch, file)
    } else if folder.join("go.mod").is_file() {
        let mut command = Command::new("go");
        command
            .args(["build", "-o"])
            .arg(out)
            .env("CGO_ENABLED", "0");
        command.env("GOOS", if os == "macos" { "darwin" } else { os });
        command.env("GOARCH", if arch == "x64" { "amd64" } else { arch });
        attempt(&mut command, folder, "go build")?;
        Ok(out.to_path_buf())
    } else if folder.join("build.zig").is_file() {
        let prefix = format!("zig-out/{key}");
        let mut command = Command::new("zig");
        command.args([
            "build",
            "-Doptimize=ReleaseFast",
            &format!("-Dtarget={zig}"),
        ]);
        command.args(["--prefix", &prefix]);
        attempt(&mut command, folder, "zig build")?;
        Ok(folder.join(prefix).join("bin").join(file))
    } else if folder.join("CMakeLists.txt").is_file() {
        if !runs("zig") {
            let reason = t!(
                "cmake cross-compiles through zig cc and zig was not found",
                "cmake 通过 zig cc 交叉编译，但找不到 zig"
            );
            return own_platform(project, key, reason);
        }
        let dir = format!("build/{key}");
        let system = match os {
            "macos" => "Darwin",
            "linux" => "Linux",
            _ => "Windows",
        };
        let compiler = |tool: &str| format!("zig {tool} -target {zig}");
        let mut configure = Command::new("cmake");
        configure
            .args(["-S", ".", "-B", &dir, "-DCMAKE_BUILD_TYPE=Release"])
            .arg(format!("-DCMAKE_SYSTEM_NAME={system}"))
            .env("CC", compiler("cc"))
            .env("CXX", compiler("c++"));
        attempt(&mut configure, folder, "cmake")?;
        let mut build = Command::new("cmake");
        build.args(["--build", &dir, "--config", "Release"]);
        attempt(&mut build, folder, "cmake --build")?;
        [dir.clone(), format!("{dir}/Release")]
            .iter()
            .map(|dir| folder.join(dir).join(file))
            .find(|path| path.is_file())
            .ok_or_else(|| {
                tf!(
                    "the cmake build did not produce {file}",
                    "cmake 构建没有生成 {file}"
                )
            })
    } else {
        own_platform(project, key, single)
    }
}

/// The program of `key` for a toolchain that builds only for the machine it runs on.
fn own_platform(project: &Project, key: &str, reason: &str) -> Result<PathBuf, String> {
    if archive::current_key() != Some(key) {
        return Err(reason.to_owned());
    }
    build(project, true)?
        .program
        .ok_or_else(|| t!("main.command names no program", "main.command 没有指向程序").to_owned())
}

/// The target of Zig for a platform and architecture of a key.
fn zig_triple(os: &str, arch: &str) -> String {
    let arch = if arch == "x64" { "x86_64" } else { "aarch64" };
    let os = if os == "linux" { "linux-musl" } else { os };
    format!("{arch}-{os}")
}

/// Builds a Cargo package for the Rust target of a platform and architecture: with `cargo
/// build` when its linker works here, otherwise with `cargo zigbuild`.
fn rust(folder: &Path, os: &str, arch: &str, file: &str) -> Result<PathBuf, String> {
    let installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map_err(|_| t!("rustup was not found", "找不到 rustup").to_owned())?;
    let installed = String::from_utf8_lossy(&installed.stdout).into_owned();
    let arch = if arch == "x64" { "x86_64" } else { "aarch64" };
    let native = match os {
        "macos" => format!("{arch}-apple-darwin"),
        "linux" => format!("{arch}-unknown-linux-gnu"),
        _ => format!("{arch}-pc-windows-msvc"),
    };
    let zig = native.replace("windows-msvc", "windows-gnullvm");
    // Only Linux needs another linker for its other architecture.
    let links = std::env::consts::OS == os && (os != "linux" || std::env::consts::ARCH == arch);
    let has_zig = runs("zig");
    let has_zigbuild = Command::new("cargo")
        .args(["zigbuild", "--version"])
        .output()
        .is_ok_and(|output| output.status.success());
    let zigbuild = has_zig && has_zigbuild;
    let mut missing = Vec::new();
    if !links && !has_zig {
        missing.push("zig".to_owned());
    }
    if !links && !has_zigbuild {
        missing.push("cargo-zigbuild".to_owned());
    }
    let wanted = if links { &native } else { &zig };
    if !installed.lines().any(|line| line == wanted) {
        missing.push(format!("rustup target add {wanted}"));
    }
    let mut failure = tf!("needs {}", "需要 {}", missing.join(" + "));
    for (triple, subcommand) in [(&native, "build"), (&zig, "zigbuild")] {
        if (subcommand == "zigbuild" && !zigbuild) || !installed.lines().any(|line| line == triple)
        {
            continue;
        }
        let mut command = Command::new("cargo");
        command.args([subcommand, "--release", "--target", triple]);
        match attempt(&mut command, folder, &format!("cargo {subcommand}")) {
            Ok(()) => {
                return Ok(folder
                    .join("target")
                    .join(triple)
                    .join("release")
                    .join(file));
            }
            Err(_) if subcommand == "build" && !links => {}
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// Whether `program version` runs.
fn runs(program: &str) -> bool {
    Command::new(program).arg("version").output().is_ok()
}

/// Runs `command` in `folder` with its output captured. The error names `label` and holds the
/// first line of standard error that mentions an error, otherwise the last line.
fn attempt(command: &mut Command, folder: &Path, label: &str) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.current_dir(folder).output().map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            tf!("{program} was not found", "找不到 {program}")
        } else {
            tf!(
                "cannot run {program}: {error}",
                "无法运行 {program}：{error}"
            )
        }
    })?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = (text.lines().map(str::trim))
        .filter(|line| !line.is_empty())
        .collect();
    let line = (lines.iter())
        .find(|line| line.to_lowercase().contains("error"))
        .or(lines.last())
        .copied()
        .unwrap_or_default();
    Err(tf!("{label} failed: {line}", "{label} 失败：{line}"))
}
