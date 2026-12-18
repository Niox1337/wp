//! `wp screenshot`: saves a picture of the Winc window that `wp dev` opened.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs};

use serde_json::json;

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::lang::{t, tf};
use crate::project::Project;
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp screenshot [FOLDER] [-o FILE]",
    positionals: 1,
    flags: &[("output", true)],
    help,
};

/// The file in the `.wp` folder that holds the process id of the Winc `wp dev` runs.
pub const PID_FILE: &str = "winc.pid";

/// Prints the number of the largest normal window of the process given as the argument.
const FIND_WINDOW: &str = r#"
function run([pid]) {
  ObjC.import("CoreGraphics")
  const list = ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(0, 0)))
  const area = (window) => window.kCGWindowBounds.Width * window.kCGWindowBounds.Height
  const own = list.filter((window) => window.kCGWindowOwnerPID == pid && window.kCGWindowLayer == 0)
  own.sort((a, b) => area(b) - area(a))
  return own.length ? own[0].kCGWindowNumber : ""
}
"#;

fn help() -> String {
    args::help(
        "wp screenshot",
        t!(
            "save a picture of the Winc that wp dev opened",
            "保存 wp dev 所打开的 Winc 的截图"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Saves the window of the running wp dev as a PNG file, with its title bar and without a shadow,\n\
                     for a README or a pull request. It works on macOS only and needs the Screen Recording permission\n\
                     for the terminal.",
                    "把正在运行的 wp dev 的窗口保存为 PNG 文件，包含标题栏，不含阴影，可用于 README 或 PR。\n\
                     仅支持 macOS，终端需要有「录屏」权限。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "-o, --output FILE   Where to write the picture (default: <id>.png in the current folder).\n\
                     \x20                   An existing file is kept, and the command fails",
                    "-o, --output FILE   截图的写入位置（默认值：当前目录中的 <id>.png）。\n\
                     \x20                   文件已存在时会保留它，命令失败"
                ),
            ),
        ],
    )
}

/// Runs `wp screenshot`. `args` are the arguments after `screenshot`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    match capture(&args) {
        Ok(path) => {
            if args.flag("json") {
                println!("{}", json!({ "screenshot": path }));
            } else {
                println!(
                    "\n  {} {} {}\n",
                    style::ok("+"),
                    t!("saved", "已保存"),
                    style::code(&shown(&path))
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => args.fail(&error),
    }
}

fn capture(args: &Args) -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err(t!(
            "wp screenshot works on macOS only, use the screenshot tool of your system",
            "wp screenshot 仅支持 macOS，请使用系统自带的截图工具"
        )
        .to_owned());
    }
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let output = args.value("output").map_or_else(
        || PathBuf::from(format!("{}.png", project.id())),
        PathBuf::from,
    );
    if output.exists() {
        return Err(tf!("{} already exists", "{} 已经存在", output.display()));
    }
    let pid = fs::read_to_string(project.root.join(".wp").join(PID_FILE)).unwrap_or_default();
    let window = if is_winc(&pid) {
        print(Command::new("osascript").args(["-l", "JavaScript", "-e", FIND_WINDOW, &pid]))?
    } else {
        String::new()
    };
    if window.is_empty() {
        return Err(t!(
            "no window of wp dev is open, run wp dev in another terminal first",
            "没有打开的 wp dev 窗口，请先在另一个终端中运行 wp dev"
        )
        .to_owned());
    }
    let target = env::current_dir()
        .map_err(|error| error.to_string())?
        .join(&output);
    let captured = print(
        Command::new("screencapture")
            .args(["-x", "-o", "-t", "png", "-l", &window])
            .arg(&target),
    );
    if captured.is_err() || !target.is_file() {
        return Err(t!(
            "macOS did not capture the window. Allow the terminal in System Settings, Privacy & Security, \
             Screen Recording, then try again",
            "macOS 没有截取窗口。请在「系统设置」「隐私与安全性」「录屏与系统录音」中允许终端，然后重试"
        )
        .to_owned());
    }
    Ok(output)
}

/// Whether the process `pid` is a Winc. The id may belong to another program once Winc has ended.
fn is_winc(pid: &str) -> bool {
    !pid.is_empty()
        && print(Command::new("ps").args(["-o", "comm=", "-p", pid])).is_ok_and(|path| {
            (Path::new(&path).file_name())
                .is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("winc"))
        })
}

/// Runs `command` and returns what it prints, without the final line break.
fn print(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|error| {
        let program = command.get_program().to_string_lossy().into_owned();
        tf!(
            "cannot run {program}: {error}",
            "无法运行 {program}：{error}"
        )
    })?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
