//! `wp release`: prepares a new version of a plugin in its own repository.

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
use crate::project::{Project, strip_jsonc};
use crate::steps::Steps;
use crate::{edit, style, test, version};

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
                     compiled process it packs one archive per platform and fills in main.binaries. Then it commits,\n\
                     tags and asks before it pushes and creates the GitHub release. It stops in the official\n\
                     plugins repository, which has no tag or release per plugin.",
                    "要求工作区干净，并且位于默认分支。把版本写入 plugin.json、Cargo.toml 和 package.json，\n\
                     在 CHANGELOG.md 里添加新的一节，并运行 wp check 和 wp test。编译型进程会为每个平台\n\
                     打包一个归档，并填写 main.binaries。然后提交并打标签，在推送和创建 GitHub release\n\
                     之前先询问你。在官方插件仓库中会直接停止，因为那里的插件没有各自的标签和 release。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--version X.Y.Z            The version to release\n\
                     --bump patch|minor|major   Raise the current version (default: patch)\n\
                     --artifacts DIR            Programs built on other machines, one file per platform key, such\n\
                     \x20                          as macos-arm64 or windows-x64.exe (default: .winc-bin/targets when\n\
                     \x20                          it exists, which wp build --all-targets fills)\n\
                     --platforms KEYS           The platform keys to release, separated by commas (default: those\n\
                     \x20                          in main.binaries, otherwise all that the plugin supports)\n\
                     --dry-run                  Print the steps without carrying them out",
                    "--version X.Y.Z            要发布的版本\n\
                     --bump patch|minor|major   在当前版本上提升（默认值：patch）\n\
                     --artifacts DIR            在其他机器上构建的程序，每个平台标识一个文件，例如\n\
                     \x20                          macos-arm64 或 windows-x64.exe（默认值：.winc-bin/targets\n\
                     \x20                          存在时用它，wp build --all-targets 会填充该目录）\n\
                     --platforms KEYS           要发布的平台标识，用逗号分隔（默认值：main.binaries 里的\n\
                     \x20                          平台标识，没有时用插件支持的全部平台标识）\n\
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
    /// The program to pack. `None` for the program that `wp build` makes on this machine.
    from: Option<PathBuf>,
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
    ensure_ready(&repo)?;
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
    let targets = targets(args, &project, &keys, steps)?;
    if compiled {
        let systems = match args.value("platforms") {
            Some(_) => systems_of(&keys),
            None => systems(&project),
        };
        let gaps = gaps(&systems, &keys);
        if !gaps.is_empty() {
            steps.say(&format!(
                "  {}",
                style::accent(&tf!(
                    "Winc Registry will not accept this version, it also needs {}.",
                    "Winc Registry 不会接受这个版本，它还需要 {}。",
                    gaps.join(", ")
                ))
            ));
        }
    }
    let (owner, name) = if compiled {
        repo.origin()?
    } else {
        Default::default()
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

    let mut packed: Vec<Packed> = Vec::new();
    if compiled {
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
            || pack(&project, &targets, &out, &(&owner, &name), &tag, &new),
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

    let message = format!("release: {id} {new}");
    let commit = steps.run(
        &tf!("commit \"{message}\"", "提交 \"{message}\""),
        &[format!("git add -A -- {}", pathspec(&repo))],
        false,
        || {
            repo.git(&["add", "-A", "--", &pathspec(&repo)])?;
            if let Some(lock) = cargo.as_ref().and_then(|cargo| cargo.lock.as_ref())
                && !lock.starts_with(&project.folder)
            {
                repo.git(&["add", "--", &lock.to_string_lossy()])?;
            }
            repo.git(&["commit", "-m", &message])?;
            repo.git(&["rev-parse", "HEAD"])
        },
    )?;
    steps.run(&tf!("tag {tag}", "创建标签 {tag}"), &[], false, || {
        repo.git(&["tag", &tag]).map(drop)
    })?;
    let default = repo.default_branch()?;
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
        let repository = format!("{owner}/{name}");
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
            || verify(&packed, &repo.top),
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
            "file": archive.file,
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
    if version::compare(&next, &current) != Ordering::Greater {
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

/// The systems the process supports: `main.platforms`, otherwise the `platforms` of the plugin,
/// otherwise all.
pub fn systems(project: &Project) -> Vec<&str> {
    let manifest = project.manifest();
    ["/main/platforms", "/platforms"]
        .iter()
        .find_map(|path| manifest.pointer(path)?.as_array())
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_else(|| vec!["macos", "linux", "windows"])
}

/// The systems of `keys`.
fn systems_of(keys: &[String]) -> Vec<&'static str> {
    ["macos", "linux", "windows"]
        .into_iter()
        .filter(|os| keys.iter().any(|key| archive::platform(key) == *os))
        .collect()
}

/// The keys that Winc Registry requires for `systems`, both architectures of each, and that are
/// not in `keys`.
pub fn gaps(systems: &[&str], keys: &[String]) -> Vec<&'static str> {
    archive::KEYS
        .into_iter()
        .filter(|key| systems.contains(&archive::platform(key)))
        .filter(|key| !keys.iter().any(|given| given == key))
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

/// The keys to release: `--platforms`, otherwise the keys of `main.binaries`, otherwise every
/// key of the platforms in `main.platforms`.
fn platforms(args: &Args, project: &Project) -> Result<Vec<String>, String> {
    let manifest = project.manifest();
    let given: Vec<String> = match args.value("platforms") {
        Some(list) => list.split(',').map(|key| key.trim().to_owned()).collect(),
        None => match manifest
            .pointer("/main/binaries")
            .and_then(Value::as_object)
        {
            Some(binaries) => binaries.keys().cloned().collect(),
            None => {
                let listed = systems(project);
                (archive::KEYS.iter())
                    .filter(|key| listed.contains(&archive::platform(key)))
                    .map(|key| (*key).to_owned())
                    .collect()
            }
        },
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

/// Where the program of every key comes from. The program of this machine is built, the others
/// are files in the `--artifacts` folder named after the key, with `.exe` for Windows. Without
/// `--artifacts` the folder is `.winc-bin/targets` of the plugin, which `wp build --all-targets`
/// fills, when it exists.
fn targets(
    args: &Args,
    project: &Project,
    keys: &[String],
    steps: &Steps,
) -> Result<Vec<Target>, String> {
    let given = args.value("artifacts").map(PathBuf::from);
    let built = project.folder.join(".winc-bin/targets");
    let folder = given.clone().or_else(|| built.is_dir().then_some(built));
    let mut targets = Vec::new();
    let mut missing = Vec::new();
    for key in keys {
        let os = archive::platform(key);
        let program = program(project, os).ok_or_else(|| {
            tf!(
                "main.command has no program in .winc-bin/ for {os}",
                "main.command 里没有 {os} 在 .winc-bin/ 中的程序"
            )
        })?;
        let from = if archive::current_key() == Some(key) {
            None
        } else {
            let found = folder.iter().find_map(|folder| {
                [key.clone(), format!("{key}.exe")]
                    .iter()
                    .map(|name| folder.join(name))
                    .find(|path| path.is_file())
            });
            if found.is_none() {
                missing.push(key.as_str());
            }
            found
        };
        targets.push(Target {
            key: key.clone(),
            program,
            from,
        });
    }
    if given.is_none() && targets.iter().any(|target| target.from.is_some()) {
        steps.say(&format!(
            "  {}",
            style::dim(t!(
                "Using the programs in .winc-bin/targets, pass --artifacts DIR to use others.",
                "使用 .winc-bin/targets 中的程序，要用其他程序请传入 --artifacts DIR。"
            ))
        ));
    }
    if !missing.is_empty() {
        return Err(tf!(
            "there is no program for {}. wp build --all-targets builds what this machine can and says \
             what the others need. Programs from other machines go into --artifacts DIR, one file per \
             key, named after the key (for example macos-arm64 or windows-x64.exe). --platforms limits \
             the release",
            "没有 {} 的程序。wp build --all-targets 会构建本机能构建的平台，并说明其余平台需要什么。\
             在其他机器上构建的程序放进 --artifacts DIR，每个平台标识一个文件并以标识命名\
             （例如 macos-arm64 或 windows-x64.exe）。也可以用 --platforms 缩小发布范围",
            missing.join(", ")
        ));
    }
    Ok(targets)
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
    origin: &(&str, &str),
    tag: &str,
    version: &str,
) -> Result<Vec<Packed>, String> {
    fs::create_dir_all(out).map_err(|error| format!("{}: {error}", out.display()))?;
    let built = build::build(project, true)?.program;
    let mut packed = Vec::new();
    for target in targets {
        let from = match &target.from {
            Some(path) => path.clone(),
            None => built
                .clone()
                .ok_or(t!("the build made no program", "构建没有生成程序"))?,
        };
        let file_name = format!("{}-{version}-{}.zip", project.id(), target.key);
        let file = out.join(&file_name);
        let (sha256, size) = archive::write(&from, &target.program, &target.key, &file)?;
        packed.push(Packed {
            key: target.key.clone(),
            file,
            sha256,
            size,
            url: format!(
                "https://github.com/{}/{}/releases/download/{tag}/{file_name}",
                origin.0, origin.1
            ),
        });
    }
    Ok(packed)
}

/// Downloads every archive from its address and compares the SHA-256 and the size.
fn verify(packed: &[Packed], dir: &Path) -> Result<(), String> {
    for archive in packed {
        let download = archive.file.with_extension("download");
        let result = capture(
            "curl",
            dir,
            &[
                "-fsSL",
                "--max-time",
                "600",
                "-o",
                &download.to_string_lossy(),
                &archive.url,
            ],
            None,
        )
        .and_then(|_| fs::read(&download).map_err(|error| error.to_string()));
        let _ = fs::remove_file(&download);
        let bytes = result.map_err(|error| {
            tf!(
                "cannot download {}: {error}",
                "无法下载 {}：{error}",
                archive.url
            )
        })?;
        if bytes.len() as u64 != archive.size || archive::sha256(&bytes) != archive.sha256 {
            return Err(tf!(
                "{} does not match the archive that was uploaded (size {}, SHA-256 {})",
                "{} 与上传的归档不一致（大小 {}，SHA-256 {}）",
                archive.url,
                bytes.len(),
                archive::sha256(&bytes)
            ));
        }
    }
    Ok(())
}
