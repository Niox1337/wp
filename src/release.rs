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
use crate::project::Project;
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
        "raise the version, package the programs, tag and release",
        SPEC.usage,
        &[
            (
                "What it does",
                "Needs a clean working tree on the default branch. Writes the version into plugin.json,\n\
                 Cargo.toml and package.json, adds a CHANGELOG.md section, and runs wp check and wp test. For a\n\
                 compiled process it packs one archive per platform and fills in main.binaries. Then it commits,\n\
                 tags and asks before it pushes and creates the GitHub release. It stops in the official\n\
                 plugins repository, which has no tag or release per plugin.",
            ),
            (
                "Flags",
                "--version X.Y.Z            The version to release\n\
                 --bump patch|minor|major   Raise the current version (default: patch)\n\
                 --artifacts DIR            Programs built on other machines, one file per platform key, such\n\
                 \x20                          as macos-arm64 or windows-x64.exe (default: .winc-bin/targets when\n\
                 \x20                          it exists, which wp build --all-targets fills)\n\
                 --platforms KEYS           The platform keys to release, separated by commas (default: those\n\
                 \x20                          in main.binaries, otherwise all that the plugin supports)\n\
                 --dry-run                  Print the steps without carrying them out",
            ),
            (
                "With --yes",
                "Nothing is asked, so it also pushes and creates the release.",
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
        return Err("the official plugins repository has no tag or release per plugin, wp publish pins a commit instead".to_owned());
    }
    let repo = Repo::open(&project.folder)?;
    let id = project.id().to_owned();
    steps.section(
        "Release",
        &format!(
            "{} {} in {}",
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
        return Err(format!("the tag {tag} already exists"));
    }
    let compiled = (["macos", "linux", "windows"].iter()).any(|os| program(&project, os).is_some());
    let keys = if compiled {
        platforms(args, &project)?
    } else {
        Vec::new()
    };
    let targets = targets(args, &project, &keys, steps)?;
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
    let version_title = |file: &str| format!("write version {new} into {file}");
    steps.run(&version_title("plugin.json"), &[], false, || {
        let path = project.folder.join("plugin.json");
        let text = read(&path)?;
        let edited = edit::json_version(&text, &new)
            .ok_or("plugin.json has no \"version\" string at the top level")?;
        write(&path, &edited)
    })?;
    if let Some(cargo) = &cargo {
        steps.run(&version_title("Cargo.toml"), &[], false, || {
            write(&project.folder.join("Cargo.toml"), &cargo.edited)
        })?;
        if let Some(lock) = cargo.lock.as_ref().filter(|_| cargo.old != new) {
            let command = format!("cargo update -p {} --precise {new}", cargo.name);
            steps.run(
                &format!("refresh {}", shown(lock)),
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
        &format!("add the {new} section to CHANGELOG.md"),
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
    let project = Project::open(Some(&project.folder))?;

    steps.run("run wp check", &[], false, || {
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
            Err(format!("wp check found errors:\n  {}", errors.join("\n  ")))
        }
    })?;
    steps.run("run wp test", &[], false, || {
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
        Err(format!("wp test failed:\n  {}", failed.join("\n  ")))
    })?;

    let mut packed: Vec<Packed> = Vec::new();
    if compiled {
        let out = project
            .folder
            .join(".winc-bin")
            .join(format!("release-{new}"));
        let made = steps.run(
            &format!("pack {} archives into {}", keys.len(), shown(&out)),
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
        let mut members = vec![("binaries", Value::Object(binaries))];
        if args.value("platforms").is_some() {
            let platforms: Vec<&str> = ["macos", "linux", "windows"]
                .into_iter()
                .filter(|os| keys.iter().any(|key| archive::platform(key) == *os))
                .collect();
            members.push(("platforms", json!(platforms)));
        }
        steps.run("write main.binaries into plugin.json", &[], false, || {
            let path = project.folder.join("plugin.json");
            let text = members
                .iter()
                .try_fold(read(&path)?, |text, (key, value)| {
                    edit::set(&text, &["main", key], value)
                })?;
            write(&path, &text)
        })?;
    }

    let message = format!("release: {id} {new}");
    let commit = steps.run(
        &format!("commit \"{message}\""),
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
    steps.run(&format!("tag {tag}"), &[], false, || {
        repo.git(&["tag", &tag]).map(drop)
    })?;
    let default = repo.default_branch()?;
    let reference = format!("refs/tags/{tag}");
    steps.run(
        "push the commit and the tag to origin",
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
            &format!(
                "create the GitHub release {tag} with {} archives",
                keys.len()
            ),
            &[shown_command],
            true,
            || gh(&repo.top, &command, None),
        )?;
        steps.run(
            "download the archives again and compare them",
            &[],
            false,
            || verify(&packed, &repo.top),
        )?;
    }

    steps.section("Done", "");
    if steps.dry_run() {
        steps.say(&format!(
            "  {}",
            style::dim(&format!(
                "Dry run, nothing changed. {id} would go from {old} to {new}."
            ))
        ));
    } else {
        let commit = commit.clone().unwrap_or_default();
        steps.say(&format!(
            "  commit  {}\n  tag     {}",
            style::code(&commit),
            style::code(&tag)
        ));
        steps.say(&format!(
            "\n  Next: register {new} in the registry with {}",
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
            return Err(format!(
                "the working tree has changes outside the plugin folder, commit or stash them first:\n  {}",
                outside.join("\n  ")
            ));
        }
    }
    let (branch, default) = (repo.branch()?, repo.default_branch()?);
    if branch != default {
        return Err(format!(
            "a release is made on the default branch {default}, and {branch} is checked out"
        ));
    }
    Ok(())
}

/// The version to release: `--version`, or the current one raised by `--bump`.
fn next_version(args: &Args, project: &Project) -> Result<Version, String> {
    let current = version::parse(project.version())?;
    let next = match (args.value("version"), args.value("bump")) {
        (Some(_), Some(_)) => return Err("use --version or --bump, not both".to_owned()),
        (Some(given), None) => version::parse(given)?,
        (None, part) => version::bump(&current, part.unwrap_or("patch"))?,
    };
    if version::compare(&next, &current) != Ordering::Greater {
        return Err(format!("{next} is not higher than the current {current}"));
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
                let listed: Vec<&str> = manifest
                    .pointer("/main/platforms")
                    .and_then(Value::as_array)
                    .map(|list| list.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_else(|| vec!["macos", "linux", "windows"]);
                (archive::KEYS.iter())
                    .filter(|key| listed.contains(&archive::platform(key)))
                    .map(|key| (*key).to_owned())
                    .collect()
            }
        },
    };
    for key in &given {
        if !archive::KEYS.contains(&key.as_str()) {
            return Err(format!(
                "\"{key}\" is not a platform key, the keys are {}",
                archive::KEYS.join(", ")
            ));
        }
    }
    if given.is_empty() {
        return Err("--platforms names no platform".to_owned());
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
        let program = program(project, os)
            .ok_or_else(|| format!("main.command has no program in .winc-bin/ for {os}"))?;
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
            style::dim(
                "Using the programs in .winc-bin/targets, pass --artifacts DIR to use others."
            )
        ));
    }
    if !missing.is_empty() {
        return Err(format!(
            "there is no program for {}. Pass --artifacts DIR with one file per key, named after \
             the key (for example macos-arm64 or windows-x64.exe), or limit the release with \
             --platforms",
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
        .map_err(|error| format!("cannot run {editor}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{editor} failed with {status}"))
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
            None => built.clone().ok_or("the build made no program")?,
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
        let bytes = result.map_err(|error| format!("cannot download {}: {error}", archive.url))?;
        if bytes.len() as u64 != archive.size || archive::sha256(&bytes) != archive.sha256 {
            return Err(format!(
                "{} does not match the archive that was uploaded (size {}, SHA-256 {})",
                archive.url,
                bytes.len(),
                archive::sha256(&bytes)
            ));
        }
    }
    Ok(())
}
