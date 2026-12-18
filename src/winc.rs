//! Finding the Winc program and running it.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use crate::lang::{t, tf};

/// The Winc program to use: `flag`, then the `WINC` environment variable, then `winc` on the
/// `PATH`, then the places the Winc installers put it.
pub fn find(flag: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(path) = flag {
        return existing(path, "--winc");
    }
    if let Some(path) = env::var_os("WINC").filter(|path| !path.is_empty()) {
        return existing(Path::new(&path), "WINC");
    }
    on_path().or_else(installed).ok_or_else(|| {
        t!(
            "winc was not found, install Winc or pass --winc PATH",
            "没有找到 winc，请安装 Winc 或用 --winc PATH 指定"
        )
        .to_owned()
    })
}

/// `path` when it is a file, otherwise an error that names where the path came from.
fn existing(path: &Path, origin: &str) -> Result<PathBuf, String> {
    if path.is_file() {
        Ok(path.to_path_buf())
    } else {
        Err(tf!(
            "{origin} points to {}, which is not a file",
            "{origin} 指向 {}，但它不是文件",
            path.display()
        ))
    }
}

/// The first `winc` in the directories of the `PATH`. On Windows the launcher scripts in the
/// installer's `bin` folder are `winc.cmd` and `winc`.
fn on_path() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["winc.exe", "winc.cmd"]
    } else {
        &["winc"]
    };
    env::split_paths(&env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file())
}

/// The first Winc program in an install location of the current platform: the app bundle and
/// the shell command link on macOS, the deb, rpm and Arch packages and the AppImage link on
/// Linux, and the launcher of the NSIS and MSI installers on Windows.
fn installed() -> Option<PathBuf> {
    let home = env::var_os("HOME").map(PathBuf::from);
    let mut places: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        const PROGRAM: &str = "winc.app/Contents/MacOS/winc";
        places.push(Path::new("/Applications").join(PROGRAM));
        places.extend(home.map(|home| home.join("Applications").join(PROGRAM)));
        places.push(PathBuf::from("/usr/local/bin/winc"));
    } else if cfg!(windows) {
        const LAUNCHER: &str = "winc\\bin\\winc.cmd";
        places.extend(
            env::var_os("LOCALAPPDATA").map(|dir| Path::new(&dir).join("Programs").join(LAUNCHER)),
        );
        places.extend(env::var_os("ProgramFiles").map(|dir| Path::new(&dir).join(LAUNCHER)));
    } else {
        places.push(PathBuf::from("/usr/bin/winc"));
        places.extend(home.map(|home| home.join(".local/bin/winc")));
    }
    places.into_iter().find(|path| path.is_file())
}

/// The version `winc --version` prints (`winc X.Y.Z`), or `None` when it cannot be run or the
/// output is not a plain version.
pub fn version(winc: &Path) -> Option<String> {
    let output = Command::new(winc)
        .arg("--version")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text.split_whitespace().nth(1)?;
    version
        .split('.')
        .all(|part| part.parse::<u32>().is_ok())
        .then(|| version.to_owned())
}

/// Runs `winc plugin check` on `folder` in English and returns its exit status and its output,
/// standard output followed by standard error.
pub fn check(winc: &Path, folder: &Path) -> Result<(ExitStatus, String), String> {
    let output = Command::new(winc)
        .args(["plugin", "check"])
        .arg(folder)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            tf!(
                "cannot run {}: {error}",
                "无法运行 {}：{error}",
                winc.display()
            )
        })?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok((output.status, text))
}

/// Runs `winc plugin pack` on `folder` in English, writing the archive to `output`. Returns the
/// output of Winc when it failed.
pub fn pack(winc: &Path, folder: &Path, output: &Path) -> Result<(), String> {
    let result = Command::new(winc)
        .args(["plugin", "pack"])
        .arg(folder)
        .arg("-o")
        .arg(output)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            tf!(
                "cannot run {}: {error}",
                "无法运行 {}：{error}",
                winc.display()
            )
        })?;
    if result.status.success() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&result.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&result.stderr));
    Err(tf!(
        "winc plugin pack failed:\n{}",
        "winc plugin pack 失败：\n{}",
        text.trim_end()
    ))
}

/// The `config.json` of the user's own Winc: the `data` folder beside a portable `winc.exe`,
/// otherwise `winc/config.json` in the folder `HOME`, `APPDATA` or `XDG_CONFIG_HOME` name on
/// the platform.
pub fn config_file(winc: Option<&Path>) -> Option<PathBuf> {
    let portable = winc.and_then(Path::parent).map(|dir| dir.join("data"));
    if let Some(dir) = portable.filter(|dir| cfg!(windows) && dir.is_dir()) {
        return Some(dir.join("config.json"));
    }
    let home = || env::var_os("HOME").map(PathBuf::from);
    let dir = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(windows) {
        env::var_os("APPDATA").map(PathBuf::from).or_else(home)?
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| home().map(|home| home.join(".config")))?
    };
    Some(dir.join("winc/config.json"))
}

/// Runs `winc plugin import-vscode` on the extension `extension` into the new plugin folder
/// `folder` in English and returns its exit status and its standard output.
pub fn import_vscode(
    winc: &Path,
    extension: &Path,
    folder: &Path,
) -> Result<(ExitStatus, String), String> {
    let output = Command::new(winc)
        .args(["plugin", "import-vscode"])
        .arg(extension)
        .arg("-o")
        .arg(folder)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| {
            tf!(
                "cannot run {}: {error}",
                "无法运行 {}：{error}",
                winc.display()
            )
        })?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    Ok((output.status, text))
}
