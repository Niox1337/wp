//! `wp release`: prepares a new version of a plugin in its own repository.

pub mod actions;
pub mod archive;

use std::cmp::Ordering;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use semver::Version;
use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::build::{self, shown};
use crate::check::{self, Level};
use crate::git::{Repo, capture, gh};
use crate::lang::{t, tf};
use crate::project::{Kind, Project, strip_jsonc};
use crate::steps::Steps;
use crate::{edit, registry, style, test, version};

pub const SPEC: Spec = Spec {
    usage: "wp release [FOLDER] [--version X.Y.Z | --bump patch|minor|major] [--artifacts DIR] \
            [--platforms KEYS] [--dry-run]",
    positionals: 1,
    flags: &[
        ("version", true),
        ("bump", true),
        ("artifacts", true),
        ("platforms", true),
        ("dry-run", false),
    ],
    help,
};

fn help() -> String {
    args::help(
        "wp release",
        t!(
            "raise the version, package the programs, tag and release",
            "提升版本、打包程序、打标签并发布"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Needs a clean working tree on the default branch. Writes the version into plugin.json,\n\
                     Cargo.toml and package.json, adds a CHANGELOG.md section, and runs wp check and wp test. For a\n\
                     compiled process it then commits, pushes and waits for GitHub Actions to build the programs, which\n\
                     is where Winc Registry wants them from. Without a workflow that uploads artifacts it writes\n\
                     one. It packs one archive per platform and fills in main.binaries. Then it commits, tags,\n\
                     pushes and creates the GitHub release, and asks before each push and before the release. It\n\
                     stops when Winc Registry would reject the version, and in the official plugins repository,\n\
                     which has no tag or release per plugin.",
                    "要求工作区干净，并且位于默认分支。把版本写入 plugin.json、Cargo.toml 和 package.json，\n\
                     在 CHANGELOG.md 里添加新的一节，并运行 wp check 和 wp test。对于编译型进程，接着会\n\
                     提交、推送，并等待 GitHub Actions 构建程序，因为 Winc Registry 要求程序来自那里。\n\
                     仓库没有上传 artifact 的工作流时会写入一个。之后为每个平台打包一个归档，填写\n\
                     main.binaries，再提交、打标签、推送并创建 GitHub release。每次推送和创建 release\n\
                     之前都会询问你。如果 Winc Registry 会拒绝这个版本，或者位于官方插件仓库（那里的插件\n\
                     没有各自的标签和 release），会直接停止。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--version X.Y.Z            The version to release. The current one continues a release that stopped\n\
                     \x20                          before its tag\n\
                     --bump patch|minor|major   Raise the current version (default: patch)\n\
                     --artifacts DIR            Programs to pack instead of those of GitHub Actions, one file per\n\
                     \x20                          platform key, such as macos-arm64 or windows-x64.exe. Winc Registry\n\
                     \x20                          accepts them only when a workflow built them\n\
                     --platforms KEYS           The platform keys to release, separated by commas (default: all\n\
                     \x20                          that the plugin supports)\n\
                     --dry-run                  Print the steps without carrying them out",
                    "--version X.Y.Z            要发布的版本。给出当前版本时，继续一次在打标签之前中断的发布\n\
                     --bump patch|minor|major   在当前版本上提升（默认值：patch）\n\
                     --artifacts DIR            不用 GitHub Actions 的程序，改用此目录中的程序打包，每个平台\n\
                     \x20                          标识一个文件，例如 macos-arm64 或 windows-x64.exe。只有由\n\
                     \x20                          工作流构建的程序才会被 Winc Registry 接受\n\
                     --platforms KEYS           要发布的平台标识，用逗号分隔（默认值：插件支持的\n\
                     \x20                          全部平台标识）\n\
                     --dry-run                  只打印步骤，不执行"
                ),
            ),
            (
                t!("With --yes", "使用 --yes 时"),
                t!(
                    "Nothing is asked, so it also pushes and creates the release.",
                    "不会询问任何问题，所以也会推送并创建 release。"
                ),
            ),
        ],
    )
}

/// The program of one `main.binaries` key.
struct Target {
    key: String,
    /// The file name inside the archive.
    program: String,
    /// The program to pack.
    from: PathBuf,
}

/// An archive that was written.
struct Packed {
    key: String,
    file: PathBuf,
    sha256: String,
    size: u64,
    url: String,
}

/// Runs `wp release`. `args` are the arguments after `release`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match release(&args, &mut steps) {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

fn release(args: &Args, steps: &mut Steps) -> Result<Value, String> {
    let project = Project::open(args.positionals.first().map(Path::new))?;
    if project.official() {
        return Err(t!(
            "the official plugins repository has no tag or release per plugin, wp publish pins a commit instead",
            "官方插件仓库不为单个插件打标签或创建 release，wp publish 会改为固定一个提交"
        )
        .to_owned());
    }
    let repo = Repo::open(&project.folder)?;
    let id = project.id().to_owned();
    steps.section(
        t!("Release", "发布"),
        &tf!(
            "{} {} in {}",
            "{} {}，位于 {}",
            project.name(),
            project.version(),
            shown(&project.folder)
        ),
    );
    registry::placed(&repo)?;
    ensure_ready(&repo)?;
    let source = registry::source(&repo)?;
    let old = project.version().to_owned();
    let new = next_version(args, &project)?.to_string();
    let tag = format!("{id}-v{new}");
    if repo
        .git(&["rev-parse", "-q", "--verify", &format!("refs/tags/{tag}")])
        .is_ok()
    {
        return Err(tf!("the tag {tag} already exists", "标签 {tag} 已存在"));
    }
    let compiled = (["macos", "linux", "windows"].iter()).any(|os| program(&project, os).is_some());
    let keys = if compiled {
        platforms(args, &project)?
    } else {
        Vec::new()
    };
    if project.kind() == Kind::Code {
        let given: Vec<&str> = keys.iter().map(String::as_str).collect();
        let systems = match args.value("platforms") {
            Some(_) => systems_of(&keys),
            None => registry::systems(project.manifest()),
        };
        let gaps = registry::gaps(&systems, &given);
        if !gaps.is_empty() {
            return Err(tf!(
                "Winc Registry needs prebuilt programs for arm64 and x64 of every system the plugin supports, and \
                 this release has none for {}",
                "对插件支持的每个系统，Winc Registry 都要求提供 arm64 和 x64 的预编译程序，而这次发布缺少 {}",
                gaps.join(", ")
            ));
        }
    }
    let given = match args.value("artifacts") {
        Some(folder) if compiled => Some(artifacts(Path::new(folder), &keys)?),
        _ => None,
    };
    let archives: Vec<String> = keys
        .iter()
        .map(|key| format!("{id}-{new}-{key}.zip"))
        .collect();
    let cargo = process_manifest(&project, &new, &repo);
    let package = fs::read_to_string(project.folder.join("package.json"))
        .ok()
        .and_then(|text| edit::json_version(&text, &new));

    let subjects = subjects(&repo, &id, &old)?;
    let bullets: Vec<String> = subjects.iter().map(|line| format!("- {line}")).collect();
    let version_title = |file: &str| {
        tf!(
            "write version {new} into {file}",
            "把版本 {new} 写入 {file}"
        )
    };
    steps.run(&version_title("plugin.json"), &[], false, || {
        let path = project.folder.join("plugin.json");
        let text = read(&path)?;
        let edited = edit::json_version(&text, &new).ok_or(t!(
            "plugin.json has no \"version\" string at the top level",
            "plugin.json 顶层没有 \"version\" 字符串"
        ))?;
        write(&path, &edited)
    })?;
    if let Some(cargo) = &cargo {
        steps.run(&version_title("Cargo.toml"), &[], false, || {
            write(&project.folder.join("Cargo.toml"), &cargo.edited)
        })?;
        if let Some(lock) = cargo.lock.as_ref().filter(|_| cargo.old != new) {
            let command = format!("cargo update -p {} --precise {new}", cargo.name);
            steps.run(
                &tf!("refresh {}", "刷新 {}", shown(lock)),
                &[command],
                false,
                || {
                    let args = ["update", "-p", &cargo.name, "--precise", &new];
                    capture("cargo", &project.folder, &args, None).map(drop)
                },
            )?;
        }
    }
    if let Some(edited) = &package {
        steps.run(&version_title("package.json"), &[], false, || {
            write(&project.folder.join("package.json"), edited)
        })?;
    }
    let changelog = project.folder.join("CHANGELOG.md");
    steps.run(
        &tf!(
            "add the {new} section to CHANGELOG.md",
            "在 CHANGELOG.md 中添加 {new} 一节"
        ),
        &bullets,
        false,
        || {
            let existing = fs::read_to_string(&changelog).ok();
            let heading = format!("## {new}");
            if old == new
                && (existing.iter().flat_map(|text| text.lines()))
                    .any(|line| line.trim() == heading)
            {
                return Ok(());
            }
            write(
                &changelog,
                &edit::add_section(existing.as_deref(), &new, &subjects),
            )?;
            if !args.flag("yes") {
                open_editor(&changelog)?;
            }
            Ok(())
        },
    )?;
    if compiled && args.value("platforms").is_some() {
        let limited = systems_of(&keys);
        steps.run(
            &tf!(
                "write {} into main.platforms of plugin.json",
                "把 {} 写入 plugin.json 的 main.platforms",
                limited.join(", ")
            ),
            &[],
            false,
            || limit(&project.folder.join("plugin.json"), &limited),
        )?;
    }
    let project = Project::open(Some(&project.folder))?;

    steps.run(t!("run wp check", "运行 wp check"), &[], false, || {
        let (report, _) = check::inspect(&project, args.winc().as_deref());
        let errors: Vec<String> = (report.findings().iter())
            .filter(|finding| finding.level == Level::Error)
            .map(|finding| match &finding.file {
                Some(file) => format!("{}  {} ({file})", finding.code, finding.message),
                None => format!("{}  {}", finding.code, finding.message),
            })
            .collect();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(tf!(
                "wp check found errors:\n  {}",
                "wp check 发现了错误：\n  {}",
                errors.join("\n  ")
            ))
        }
    })?;
    steps.run(t!("run wp test", "运行 wp test"), &[], false, || {
        let report = test::execute(&project, false)?;
        if report.failed() == 0 {
            return Ok(());
        }
        let failed: Vec<String> = (report.checks.iter().chain(&report.scenarios))
            .filter_map(|check| {
                let detail = check.failure.as_deref()?;
                Some(format!("{}: {detail}", check.name))
            })
            .collect();
        Err(tf!(
            "wp test failed:\n  {}",
            "wp test 失败：\n  {}",
            failed.join("\n  ")
        ))
    })?;

    let message = format!("release: {id} {new}");
    let default = repo.default_branch()?;
    let lock = (cargo.as_ref())
        .and_then(|cargo| cargo.lock.as_ref())
        .filter(|lock| !lock.starts_with(&project.folder));
    let mut packed: Vec<Packed> = Vec::new();
    let mut notes = message.clone();
    if compiled {
        let programs = match given {
            Some(programs) => programs,
            None => {
                let workflow = actions::workflow(&project, &repo, &keys);
                if let Some((file, text)) = &workflow {
                    steps.run(
                        &tf!(
                            "write {file}, which builds the programs",
                            "写入用于构建程序的 {file}"
                        ),
                        &[],
                        false,
                        || {
                            let path = repo.top.join(file);
                            fs::create_dir_all(repo.top.join(".github/workflows"))
                                .map_err(|error| format!("{file}: {error}"))?;
                            write(&path, text)
                        },
                    )?;
                }
                let extra: Vec<String> = (lock.map(|lock| lock.to_string_lossy().into_owned()))
                    .into_iter()
                    .chain(workflow.map(|(file, _)| file))
                    .collect();
                let planned: serde_json::Map<String, Value> = (keys.iter().zip(&archives))
                    .map(|(key, archive)| {
                        let url = address(&source.repository, &tag, archive);
                        let entry = json!({ "url": url, "sha256": "0".repeat(64), "size": 1 });
                        (key.clone(), entry)
                    })
                    .collect();
                let commit = commit(steps, &repo, &message, &extra)?;
                if let Some(commit) = &commit {
                    registry::review(&repo, commit, &source, Some(Value::Object(planned)))
                        .map_err(|error| resumable(&error, &new))?;
                }
                steps.run(
                    t!("push the commit to origin", "把提交推送到 origin"),
                    &[format!("git push origin {default}")],
                    true,
                    || repo.git(&["push", "origin", &default]).map(drop),
                )?;
                steps.say(&format!(
                    "  {}",
                    style::dim(t!(
                        "GitHub Actions builds the programs, which takes a few minutes.",
                        "正在由 GitHub Actions 构建程序，需要几分钟。"
                    ))
                ));
                let made = steps.run(
                    t!(
                        "download the programs that GitHub Actions built from this commit",
                        "下载 GitHub Actions 从这个提交构建的程序"
                    ),
                    &[],
                    false,
                    || {
                        let commit = commit.as_deref().unwrap_or_default();
                        actions::programs(&project, &repo, &source.repository, commit, &keys)
                            .map_err(|error| resumable(&error, &new))
                    },
                )?;
                let (run, programs) = made.unwrap_or_default();
                notes = format!("release: programs of {id} {new}\n\nBuilt by {run}");
                programs
            }
        };
        let mut targets = Vec::new();
        for (key, from) in keys.iter().zip(programs) {
            let os = archive::platform(key);
            let program = program(&project, os).ok_or_else(|| {
                tf!(
                    "main.command has no program in .winc-bin/ for {os}",
                    "main.command 里没有 {os} 在 .winc-bin/ 中的程序"
                )
            })?;
            targets.push(Target {
                key: key.clone(),
                program,
                from,
            });
        }
        let out = project
            .folder
            .join(".winc-bin")
            .join(format!("release-{new}"));
        let made = steps.run(
            &tf!(
                "pack {} archives into {}",
                "把 {} 个归档打包到 {}",
                keys.len(),
                shown(&out)
            ),
            &archives,
            false,
            || pack(&project, &targets, &out, &source.repository, &tag, &new),
        )?;
        packed = made.unwrap_or_default();
        let binaries: serde_json::Map<String, Value> = (packed.iter())
            .map(|archive| {
                let entry = json!({
                    "url": archive.url,
                    "sha256": archive.sha256,
                    "size": archive.size,
                });
                (archive.key.clone(), entry)
            })
            .collect();
        steps.run(
            t!(
                "write main.binaries into plugin.json",
                "把 main.binaries 写入 plugin.json"
            ),
            &[],
            false,
            || {
                let path = project.folder.join("plugin.json");
                let binaries = Value::Object(binaries);
                write(
                    &path,
                    &edit::set(&read(&path)?, &["main", "binaries"], &binaries)?,
                )
            },
        )?;
    }

    let extra: Vec<String> = (lock.map(|lock| lock.to_string_lossy().into_owned()))
        .into_iter()
        .collect();
    let commit = commit(steps, &repo, &notes, &extra)?;
    if let Some(commit) = &commit {
        registry::review(&repo, commit, &source, None).map_err(|error| resumable(&error, &new))?;
    }
    steps.run(&tf!("tag {tag}", "创建标签 {tag}"), &[], false, || {
        repo.git(&["tag", &tag]).map(drop)
    })?;
    let reference = format!("refs/tags/{tag}");
    steps.run(
        t!(
            "push the commit and the tag to origin",
            "把提交和标签推送到 origin"
        ),
        &[format!("git push origin {default} {reference}")],
        true,
        || {
            repo.git(&["push", "origin", &default, &reference])
                .map(drop)
        },
    )?;
    let mut release_url = None;
    if compiled {
        let title = format!("{} {new}", project.name());
        let notes = {
            let text = read(&project.folder.join("CHANGELOG.md")).unwrap_or_default();
            let section = edit::section(&text, &new);
            if section.is_empty() {
                title.clone()
            } else {
                section
            }
        };
        let repository = source.repository.clone();
        let mut command = vec!["release", "create", &tag];
        let files: Vec<String> = packed
            .iter()
            .map(|archive| archive.file.to_string_lossy().into_owned())
            .collect();
        command.extend(files.iter().map(String::as_str));
        command.extend([
            "--repo",
            &repository,
            "--verify-tag",
            "--title",
            &title,
            "--notes",
            &notes,
        ]);
        let shown_command = format!(
            "gh release create {tag} {} --repo {repository} --verify-tag --title {title:?} --notes {notes:?}",
            (packed.iter())
                .map(|archive| shown(&archive.file))
                .collect::<Vec<_>>()
                .join(" ")
        );
        release_url = steps.run(
            &tf!(
                "create the GitHub release {tag} with {} archives",
                "创建 GitHub release {tag}，附带 {} 个归档",
                keys.len()
            ),
            &[shown_command],
            true,
            || gh(&repo.top, &command, None),
        )?;
        steps.run(
            t!(
                "download the archives again and compare them",
                "重新下载归档并比对"
            ),
            &[],
            false,
            || {
                verify(&packed)?;
                actions::clean(&project, "run-");
                actions::clean(&project, "release-");
                Ok(())
            },
        )?;
    }

    steps.section(t!("Done", "完成"), "");
    if steps.dry_run() {
        steps.say(&format!(
            "  {}",
            style::dim(&tf!(
                "Dry run, nothing changed. {id} would go from {old} to {new}.",
                "试运行，没有任何改动。{id} 会从 {old} 升到 {new}。"
            ))
        ));
    } else {
        let commit = commit.clone().unwrap_or_default();
        steps.say(&tf!(
            "  commit  {}\n  tag     {}",
            "  提交  {}\n  标签  {}",
            style::code(&commit),
            style::code(&tag)
        ));
        steps.say(&tf!(
            "\n  Next: register {new} in the registry with {}",
            "\n  下一步：用 {} 在 Winc Registry 登记 {new}",
            style::code("wp publish")
        ));
    }
    Ok(json!({
        "plugin": id,
        "version": new,
        "tag": tag,
        "commit": commit,
        "release": release_url,
        "archives": packed.iter().map(|archive| json!({
            "key": archive.key,
            "sha256": archive.sha256,
            "size": archive.size,
            "url": archive.url,
        })).collect::<Vec<_>>(),
    }))
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

/// The pathspec of the plugin folder in the repository.
fn pathspec(repo: &Repo) -> String {
    if repo.path.is_empty() {
        ".".to_owned()
    } else {
        repo.path.clone()
    }
}

/// Stops unless the working tree has changes only in the plugin folder and the default branch
/// is checked out.
fn ensure_ready(repo: &Repo) -> Result<(), String> {
    if !repo.path.is_empty() {
        let outside = repo.changes(&[".", &format!(":(exclude){}", repo.path)])?;
        if !outside.is_empty() {
            return Err(tf!(
                "the working tree has changes outside the plugin folder, commit or stash them first:\n  {}",
                "工作区在插件目录之外有改动，请先提交或暂存：\n  {}",
                outside.join("\n  ")
            ));
        }
    }
    let (branch, default) = (repo.branch()?, repo.default_branch()?);
    if branch != default {
        return Err(tf!(
            "a release is made on the default branch {default}, and {branch} is checked out",
            "发布要在默认分支 {default} 上进行，而当前检出的是 {branch}"
        ));
    }
    Ok(())
}

/// The version to release: `--version`, or the current one raised by `--bump`.
fn next_version(args: &Args, project: &Project) -> Result<Version, String> {
    let current = version::parse(project.version())?;
    let next = match (args.value("version"), args.value("bump")) {
        (Some(_), Some(_)) => {
            return Err(t!(
                "use --version or --bump, not both",
                "--version 和 --bump 只能用一个"
            )
            .to_owned());
        }
        (Some(given), None) => version::parse(given)?,
        (None, part) => version::bump(&current, part.unwrap_or("patch"))?,
    };
    if version::compare(&next, &current) != Ordering::Greater && next != current {
        return Err(tf!(
            "{next} is not higher than the current {current}",
            "{next} 不高于当前版本 {current}"
        ));
    }
    Ok(next)
}

/// The program that `main.command` starts on `os` when it lives in `.winc-bin/`.
pub fn program(project: &Project, os: &str) -> Option<String> {
    let command = match project.manifest().pointer("/main/command")? {
        Value::String(line) => line.as_str(),
        Value::Object(map) => map.get(os).or_else(|| map.get("default"))?.as_str()?,
        _ => return None,
    };
    let (_, rest) = command.split_once(".winc-bin/")?;
    let name = rest
        .split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// The systems of `keys`.
fn systems_of(keys: &[String]) -> Vec<&'static str> {
    ["macos", "linux", "windows"]
        .into_iter()
        .filter(|os| keys.iter().any(|key| archive::platform(key) == *os))
        .collect()
}

/// Writes `systems` as `main.platforms` of the manifest `path` and removes the commands of other
/// systems and the programs of the version before, which Winc refuses beside it.
fn limit(path: &Path, systems: &[&str]) -> Result<(), String> {
    let text = read(path)?;
    let manifest: Value = serde_json::from_str(&strip_jsonc(&text))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let main = &manifest["main"];
    let mut text = edit::set(&text, &["main", "platforms"], &json!(systems))?;
    for os in ["macos", "linux", "windows"] {
        if !systems.contains(&os) && main["command"].get(os).is_some() {
            text = edit::remove(&text, &["main", "command", os])?;
        }
    }
    if main.get("binaries").is_some() {
        text = edit::remove(&text, &["main", "binaries"])?;
    }
    write(path, &text)
}

/// The keys to release: `--platforms`, otherwise every key of the systems the process supports.
fn platforms(args: &Args, project: &Project) -> Result<Vec<String>, String> {
    let given: Vec<String> = match args.value("platforms") {
        Some(list) => list.split(',').map(|key| key.trim().to_owned()).collect(),
        None => {
            let listed = registry::systems(project.manifest());
            (archive::KEYS.iter())
                .filter(|key| listed.contains(&archive::platform(key)))
                .map(|key| (*key).to_owned())
                .collect()
        }
    };
    for key in &given {
        if !archive::KEYS.contains(&key.as_str()) {
            return Err(tf!(
                "\"{key}\" is not a platform key, the keys are {}",
                "\"{key}\" 不是平台标识，可用的有 {}",
                archive::KEYS.join(", ")
            ));
        }
    }
    if given.is_empty() {
        return Err(t!(
            "--platforms names no platform",
            "--platforms 没有指定任何平台"
        )
        .to_owned());
    }
    Ok(archive::KEYS
        .iter()
        .filter(|key| given.iter().any(|given| given == **key))
        .map(|key| (*key).to_owned())
        .collect())
}

/// The programs in `folder`, one file per key named after the key, with `.exe` for Windows.
fn artifacts(folder: &Path, keys: &[String]) -> Result<Vec<PathBuf>, String> {
    let find = |key: &String| {
        [key.clone(), format!("{key}.exe")]
            .iter()
            .map(|name| folder.join(name))
            .find(|path| path.is_file())
            .ok_or_else(|| key.clone())
    };
    let (found, missing): (Vec<_>, Vec<_>) = keys.iter().map(find).partition(Result::is_ok);
    if missing.is_empty() {
        return Ok(found.into_iter().flatten().collect());
    }
    Err(tf!(
        "{} has no program for {}, it needs one file per key, named after the key (for example macos-arm64 or \
         windows-x64.exe)",
        "{} 中没有 {} 的程序，每个平台标识需要一个以标识命名的文件（例如 macos-arm64 或 windows-x64.exe）",
        folder.display(),
        (missing.into_iter())
            .filter_map(Result::err)
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Commits the plugin folder and `extra`, when they have changes, and returns the commit that is
/// checked out then.
fn commit(
    steps: &mut Steps,
    repo: &Repo,
    message: &str,
    extra: &[String],
) -> Result<Option<String>, String> {
    let subject = message.lines().next().unwrap_or_default();
    let folder = pathspec(repo);
    steps.run(
        &tf!("commit \"{subject}\"", "提交 \"{subject}\""),
        &[format!("git add -A -- {folder}")],
        false,
        || {
            let mut paths = vec!["add", "-A", "--", &folder];
            paths.extend(extra.iter().map(String::as_str));
            repo.git(&paths)?;
            if repo.git(&["diff", "--cached", "--quiet"]).is_err() {
                repo.git(&["commit", "-m", message])?;
            }
            repo.git(&["rev-parse", "HEAD"])
        },
    )
}

/// The address of the archive `name` in the release `tag`.
fn address(repository: &str, tag: &str, name: &str) -> String {
    format!("https://github.com/{repository}/releases/download/{tag}/{name}")
}

/// `error` with how to go on after the version was committed.
fn resumable(error: &str, version: &str) -> String {
    tf!(
        "{error}\n  Fix this, commit it and run wp release with --version {version} to continue",
        "{error}\n  修复并提交后，用 --version {version} 重新运行 wp release 即可继续"
    )
}

/// The Cargo package that is the process of a plugin.
struct Cargo {
    name: String,
    /// The version in `Cargo.toml` before the release.
    old: String,
    /// The text of `Cargo.toml` with the new version.
    edited: String,
    /// The `Cargo.lock` that records the package, when there is one in the repository.
    lock: Option<PathBuf>,
}

fn process_manifest(project: &Project, new: &str, repo: &Repo) -> Option<Cargo> {
    let text = fs::read_to_string(project.folder.join("Cargo.toml")).ok()?;
    let (name, old, edited) = edit::cargo_version(&text, new)?;
    let lock = project
        .folder
        .ancestors()
        .take_while(|folder| folder.starts_with(&repo.top))
        .map(|folder| folder.join("Cargo.lock"))
        .find(|path| path.is_file());
    Some(Cargo {
        name,
        old,
        edited,
        lock,
    })
}

/// The subjects of the commits that touched the plugin folder since the release of `old`, or
/// since the folder was created when that release has no tag.
fn subjects(repo: &Repo, id: &str, old: &str) -> Result<Vec<String>, String> {
    let tag = format!("{id}-v{old}");
    let range = format!("{tag}..HEAD");
    let mut args = vec!["log", "--format=%s"];
    if repo
        .git(&[
            "rev-parse",
            "-q",
            "--verify",
            &format!("refs/tags/{tag}^{{commit}}"),
        ])
        .is_ok()
    {
        args.push(&range);
    }
    let folder = pathspec(repo);
    args.extend(["--", &folder]);
    Ok(repo
        .git(&args)?
        .lines()
        .filter(|line| !line.starts_with("release: "))
        .map(str::to_owned)
        .collect())
}

/// Opens `path` in the editor named by `VISUAL` or `EDITOR`, when there is one and someone can
/// use it.
fn open_editor(path: &Path) -> Result<(), String> {
    let editor = ["VISUAL", "EDITOR"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|editor| !editor.is_empty()));
    let Some(editor) = editor.filter(|_| std::io::stdin().is_terminal()) else {
        return Ok(());
    };
    let status = build::shell(&format!("{editor} \"{}\"", path.display()))
        .status()
        .map_err(|error| tf!("cannot run {editor}: {error}", "无法运行 {editor}：{error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(tf!(
            "{editor} failed with {status}",
            "{editor} 失败，状态为 {status}"
        ))
    }
}

/// Writes the archive of every target into `out`.
fn pack(
    project: &Project,
    targets: &[Target],
    out: &Path,
    repository: &str,
    tag: &str,
    version: &str,
) -> Result<Vec<Packed>, String> {
    fs::create_dir_all(out).map_err(|error| format!("{}: {error}", out.display()))?;
    let mut packed = Vec::new();
    for target in targets {
        let file_name = format!("{}-{version}-{}.zip", project.id(), target.key);
        let file = out.join(&file_name);
        let (sha256, size) = archive::write(&target.from, &target.program, &target.key, &file)?;
        packed.push(Packed {
            key: target.key.clone(),
            file,
            sha256,
            size,
            url: address(repository, tag, &file_name),
        });
    }
    Ok(packed)
}

/// Downloads every archive from its address and compares the SHA-256 and the size.
fn verify(packed: &[Packed]) -> Result<(), String> {
    for archive in packed {
        let download = archive.file.with_extension("download");
        fetch(&archive.url, archive.size, &archive.sha256, &download)?;
    }
    Ok(())
}

/// Downloads an archive of `main.binaries` by way of the file `download`, which is removed again,
/// and stops when its size or SHA-256 differs.
fn fetch(url: &str, size: u64, sha256: &str, download: &Path) -> Result<Vec<u8>, String> {
    let result = capture(
        "curl",
        Path::new("."),
        &[
            "-fsSL",
            "--max-time",
            "600",
            "-o",
            &download.to_string_lossy(),
            url,
        ],
        None,
    )
    .and_then(|_| fs::read(download).map_err(|error| error.to_string()));
    let _ = fs::remove_file(download);
    let bytes =
        result.map_err(|error| tf!("cannot download {url}: {error}", "无法下载 {url}：{error}"))?;
    let found = archive::sha256(&bytes);
    if bytes.len() as u64 != size || found != sha256 {
        return Err(tf!(
            "{url} does not match main.binaries (size {}, SHA-256 {found})",
            "{url} 与 main.binaries 不一致（大小 {}，SHA-256 {found}）",
            bytes.len()
        ));
    }
    Ok(bytes)
}
