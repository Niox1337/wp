//! `wp pack`: packs a plugin with `winc plugin pack` and checks the archive the way Winc reads it
//! when it installs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};
use zip::ZipArchive;

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::check::rules::{path_problem, referenced_paths};
use crate::lang::{t, tf};
use crate::project::{Project, strip_jsonc};
use crate::release::archive;
use crate::{style, winc};

pub const SPEC: Spec = Spec {
    usage: "wp pack [FOLDER] [-o FILE]",
    positionals: 1,
    flags: &[("output", true)],
    help,
};

fn help() -> String {
    args::help(
        "wp pack",
        t!(
            "pack the plugin into an archive that Winc installs",
            "把插件打包成 Winc 可以安装的归档"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Runs winc plugin pack, then opens the archive and checks what Winc's install checks: plugin.json\n\
                    at the root, every file the manifest references, no links, no paths that leave the folder, no two\n\
                    names that differ only in case, the size limits and the executable bits. Prints the path, the\n\
                    size, the SHA-256 and the files.",
                    "运行 winc plugin pack，然后打开归档，并按 Winc 安装时的检查来核对：plugin.json 在根目录、清单引用的\n\
                    每个文件都在、没有链接、没有跳出目录的路径、没有仅大小写不同的两个名称、符合大小限制，以及保留\n\
                    可执行位。最后输出路径、大小、SHA-256 和文件列表。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "-o, --output FILE   Where to write the archive (default: <id>-<version>.zip in the current folder)",
                    "-o, --output FILE   归档的写入位置（默认值：当前目录中的 <id>-<版本>.zip）"
                ),
            ),
        ],
    )
}

const MIB: u64 = 1 << 20;

/// An archive that was written and checked.
pub struct Packed {
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
    /// The files in the archive with their sizes.
    pub files: Vec<(String, u64)>,
}

/// Runs `wp pack`. `args` are the arguments after `pack`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    match pack(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => args.fail(&error),
    }
}

fn pack(args: &Args) -> Result<(), String> {
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let winc = winc::find(args.winc().as_deref())?;
    let json = args.flag("json");
    if !json {
        style::section(
            t!("Pack", "打包"),
            &tf!(
                "{} {} in {}",
                "{} {} 位于 {}",
                project.name(),
                project.version(),
                shown(&project.folder)
            ),
        );
    }
    let output = args.value("output").map_or_else(
        || PathBuf::from(format!("{}-{}.zip", project.id(), project.version())),
        PathBuf::from,
    );
    let packed = make(&project, &winc, &output)?;
    if json {
        let files: Vec<Value> = (packed.files.iter())
            .map(|(path, size)| json!({ "path": path, "size": size }))
            .collect();
        println!(
            "{}",
            json!({
                "plugin": project.id(),
                "archive": packed.path,
                "size": packed.size,
                "sha256": packed.sha256,
                "files": files,
            })
        );
        return Ok(());
    }
    println!();
    println!(
        "  {} {} {}",
        style::ok("+"),
        t!("packed", "已打包"),
        style::code(&shown(&packed.path))
    );
    println!(
        "  {}",
        style::dim(&tf!(
            "{} bytes, sha256 {}",
            "{} 字节，sha256 {}",
            packed.size,
            packed.sha256
        ))
    );
    println!();
    println!(
        "  {} {}",
        style::accent(&packed.files.len().to_string()),
        style::dim(t!("files", "个文件"))
    );
    for (path, size) in &packed.files {
        println!(
            "    {path} {}",
            style::dim(&tf!("{size} bytes", "{size} 字节"))
        );
    }
    println!();
    Ok(())
}

/// Packs the plugin of `project` into `output` and checks the archive.
pub fn make(project: &Project, winc: &Path, output: &Path) -> Result<Packed, String> {
    winc::pack(winc, &project.folder, output)?;
    let bytes = fs::read(output).map_err(|error| format!("{}: {error}", output.display()))?;
    let (files, _) = verify(&bytes, Some(&project.folder)).map_err(|error| {
        let _ = fs::remove_file(output);
        tf!(
            "{} is not a valid plugin archive: {error}",
            "{} 不是有效的插件归档：{error}",
            output.display()
        )
    })?;
    Ok(Packed {
        path: output.to_path_buf(),
        size: bytes.len() as u64,
        sha256: archive::sha256(&bytes),
        files,
    })
}

/// Checks the archive `bytes` and returns its files with their sizes and its manifest. With the plugin `folder`
/// the archive is also compared to it: executable bits, and the scripts that process
/// permissions run from the plugin folder.
pub fn verify(bytes: &[u8], folder: Option<&Path>) -> Result<(Vec<(String, u64)>, Value), String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| tf!("not a ZIP archive, {error}", "不是 ZIP 归档，{error}"))?;
    if zip.len() >= 0xffff {
        return Err(t!("it has too many entries", "条目太多").to_owned());
    }
    let mut files = Vec::new();
    let mut lowercase: BTreeMap<String, String> = BTreeMap::new();
    let mut total = 0;
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|error| error.to_string())?;
        let name = entry
            .name()
            .map_err(|error| error.to_string())?
            .into_owned();
        let path = name.trim_end_matches('/');
        if entry.is_symlink() {
            return Err(tf!("{path} is a symbolic link", "{path} 是符号链接"));
        }
        if let Some(why) = path_problem(path) {
            return Err(tf!("the path {path} {why}", "路径 {path} {why}"));
        }
        if let Some(other) = lowercase.insert(path.to_lowercase(), path.to_owned()) {
            return Err(tf!(
                "{other} and {path} differ only in case",
                "{other} 和 {path} 仅大小写不同"
            ));
        }
        if entry.is_dir() {
            continue;
        }
        if entry.size() > 64 * MIB || (path == "plugin.json" && entry.size() > MIB) {
            return Err(tf!("{path} is too large", "{path} 太大"));
        }
        total += entry.size();
        if cfg!(unix)
            && let Some(folder) = folder
            && executable(&folder.join(path))
                != entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0)
        {
            return Err(tf!(
                "{path} does not keep its executable bit",
                "{path} 没有保留可执行位"
            ));
        }
        files.push((path.to_owned(), entry.size()));
    }
    if total > 256 * MIB {
        return Err(t!(
            "the files are over 256 MiB in all",
            "文件总大小超过 256 MiB"
        )
        .to_owned());
    }
    let mut text = String::new();
    zip.by_name("plugin.json")
        .map_err(|_| t!("plugin.json is not at the root", "plugin.json 不在根目录").to_owned())?
        .read_to_string(&mut text)
        .map_err(|error| format!("plugin.json: {error}"))?;
    let manifest: Value = serde_json::from_str(&strip_jsonc(&text))
        .map_err(|error| format!("plugin.json: {error}"))?;
    let names: BTreeSet<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
    if let Some(path) =
        (referenced_paths(&manifest).iter()).find(|path| !names.contains(path.as_str()))
    {
        return Err(tf!(
            "{path} is referenced by plugin.json and is not in the archive",
            "plugin.json 引用了 {path}，但它不在归档中"
        ));
    }
    if let Some(path) =
        (scripts(&manifest, folder).iter()).find(|path| !names.contains(path.as_str()))
    {
        return Err(tf!(
            "{path} is started by a permission and is not in the archive. This Winc does not pack \
             such files, use a newer Winc",
            "权限会启动 {path}，但它不在归档中。这个 Winc 不会打包这类文件，请使用更新的 Winc"
        ));
    }
    Ok((files, manifest))
}

/// Whether the file at `path` has an executable bit.
fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

/// The files of the plugin folder that process permissions start with `${plugin:dir}/`. Needs
/// the folder, because a reference to a folder or to a file made by a build is not packed.
fn scripts(manifest: &Value, folder: Option<&Path>) -> Vec<String> {
    let Some(folder) = folder else {
        return Vec::new();
    };
    let permissions = manifest.get("permissions").and_then(Value::as_array);
    let mut found = Vec::new();
    for item in permissions.into_iter().flatten() {
        let command = item.get("command").and_then(Value::as_str);
        let args = item.get("args").and_then(Value::as_array);
        for text in command
            .into_iter()
            .chain(args.into_iter().flatten().filter_map(Value::as_str))
        {
            let Some(path) = text.strip_prefix("${plugin:dir}/") else {
                continue;
            };
            let plain = !path.contains("${") && path.split('/').all(|part| !part.starts_with('.'));
            if plain && folder.join(path).is_file() {
                found.push(path.to_owned());
            }
        }
    }
    found
}
