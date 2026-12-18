//! `wp publish`: registers a plugin in Winc Registry or updates its registration.

use std::cmp::Ordering;
use std::path::Path;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use regex::Regex;
use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::check::{self, Level, Permission};
use crate::git::{Repo, gh};
use crate::project::Project;
use crate::steps::Steps;
use crate::{style, test, version};

const SPEC: Spec = Spec {
    usage: "wp publish [FOLDER] [--dry-run]",
    positionals: 1,
    flags: &[("dry-run", false)],
    help,
};

fn help() -> String {
    args::help(
        "wp publish",
        "register the plugin in Winc Registry or update its registration",
        SPEC.usage,
        &[
            (
                "What it does",
                "Needs the plugin in plugins/<folder> of a public GitHub repository, committed and pushed to the\n\
                 default branch. Runs wp check and wp test, prints the registration file and the pull request,\n\
                 and asks before it forks the registry and opens the pull request.",
            ),
            (
                "Flags",
                "--dry-run    Print the steps without carrying them out",
            ),
            (
                "With --yes",
                "Nothing is asked, so it also opens the pull request.",
            ),
        ],
    )
}

/// The registry that registrations go to.
const REGISTRY: &str = "DEEIX-AI/winc-registry";
/// The repository of the official plugins, which registers without numeric ids.
const OFFICIAL: &str = "DEEIX-AI/winc-plugins";

/// The facts about the repository of the plugin that the registration needs.
struct Source {
    repository: String,
    owner_id: u64,
    repository_id: u64,
    default_branch: String,
}

/// Runs `wp publish`. `args` are the arguments after `publish`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match publish(&args, &mut steps) {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

fn publish(args: &Args, steps: &mut Steps) -> Result<Value, String> {
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let repo = Repo::open(&project.folder)?;
    let id = project.id().to_owned();
    let new = project.version().to_owned();
    steps.section(
        "Publish",
        &format!("{} {new} in {}", project.name(), shown(&project.folder)),
    );

    let pathspec = if repo.path.is_empty() {
        "."
    } else {
        &repo.path
    };
    let changes = repo.changes(&[pathspec])?;
    if !changes.is_empty() {
        return Err(format!(
            "the plugin folder has uncommitted changes, commit and push them first:\n  {}",
            changes.join("\n  ")
        ));
    }
    let (owner, name) = repo.origin()?;
    let source = source(&repo, &owner, &name)?;
    let head = repo.git(&["rev-parse", "HEAD"])?;
    ensure_pushed(&repo, &source.default_branch, &head)?;
    let dir = repo.path.strip_prefix("plugins/").unwrap_or_default();
    if dir.is_empty() || dir.contains('/') {
        return Err(format!(
            "the registry needs the plugin at plugins/<folder> in its repository, and it is at {}",
            if repo.path.is_empty() {
                "the root"
            } else {
                &repo.path
            }
        ));
    }
    let official = source.repository == OFFICIAL;
    let file = format!("plugins/{id}.toml");

    let registered = registered(&repo, &file)?;
    let (text, before) = match &registered {
        Some(text) => (
            update(text, &source, &repo.path, official, &new, &head)?,
            Some(text),
        ),
        None => (
            registration(
                &source,
                &repo.path,
                official,
                &new,
                &head,
                author(steps, &repo)?,
            ),
            None,
        ),
    };
    let before_version = before.and_then(|text| field(text, "version"));

    let (check, permissions) = check::inspect(&project, args.winc().as_deref());
    let (errors, warnings) = (check.count(Level::Error), check.count(Level::Warning));
    if errors > 0 {
        let lines: Vec<String> = (check.findings().iter())
            .filter(|finding| finding.level == Level::Error)
            .map(|finding| format!("{}  {}", finding.code, finding.message))
            .collect();
        return Err(format!("wp check found errors:\n  {}", lines.join("\n  ")));
    }
    steps.done(&format!("wp check: {errors} errors, {warnings} warnings"));
    let tested = test::execute(&project, false)?;
    if tested.failed() > 0 {
        let lines: Vec<String> = (tested.checks.iter().chain(&tested.scenarios))
            .filter_map(|check| Some(format!("{}: {}", check.name, check.failure.as_deref()?)))
            .collect();
        return Err(format!("wp test failed:\n  {}", lines.join("\n  ")));
    }
    let tests = tested.checks.len() + tested.scenarios.len();
    steps.done(&format!("wp test: {tests} checks passed"));

    let (title, body) = pull_request(&Request {
        project: &project,
        source: &source,
        id: &id,
        before: before_version.as_deref(),
        after: &new,
        head: &head,
        permissions: &permissions,
        warnings,
        tests,
    });
    steps.section("Registration", &file);
    for line in text.lines() {
        steps.say(&format!("  {line}"));
    }
    steps.section(&format!("Pull request: {title}"), "");
    for line in body.lines() {
        steps.say(&format!("  {line}"));
    }

    let login = user(&repo)?["login"]
        .as_str()
        .ok_or("gh api user did not return a login")?
        .to_owned();
    let fork = format!("{login}/winc-registry");
    let has_fork = fork_exists(&repo, &fork)?;
    let base = api(&repo, &format!("repos/{REGISTRY}"))?;
    let main = base["default_branch"].as_str().unwrap_or("main").to_owned();
    let tip = api(&repo, &format!("repos/{REGISTRY}/git/ref/heads/{main}"))?["object"]["sha"]
        .as_str()
        .ok_or("the registry has no main branch")?
        .to_owned();
    let tree = api(&repo, &format!("repos/{REGISTRY}/git/commits/{tip}"))?["tree"]["sha"]
        .as_str()
        .ok_or("cannot read the tree of the registry")?
        .to_owned();

    let branch = format!("register-{id}-{new}");
    let mut commands = Vec::new();
    if !has_fork {
        commands.push(format!("gh repo fork {REGISTRY} --clone=false"));
    }
    commands.extend(
        ["blobs", "trees", "commits", "refs"]
            .map(|what| format!("gh api --method POST repos/{fork}/git/{what} --input -")),
    );
    commands.push(format!(
        "gh pr create --repo {REGISTRY} --head {login}:{branch} --base {main} --title {title:?} --body <the text above>"
    ));
    let mut url = None;
    if steps.approve(&format!("open a pull request in {REGISTRY}"), &commands)? {
        if !has_fork {
            steps.run(&format!("fork {REGISTRY}"), &[], false, || {
                gh(
                    &repo.top,
                    &["repo", "fork", REGISTRY, "--clone=false"],
                    None,
                )?;
                wait_for(&repo, &fork)
            })?;
        }
        steps.run(
            &format!("create the branch {branch} in {fork} with {file}"),
            &[],
            false,
            || {
                let post = |what: &str, body: Value| {
                    let path = format!("repos/{fork}/git/{what}");
                    let answer = gh(
                        &repo.top,
                        &["api", "--method", "POST", &path, "--input", "-"],
                        Some(&body.to_string()),
                    )?;
                    serde_json::from_str::<Value>(&answer)
                        .map_err(|error| format!("{path}: {error}"))
                };
                let sha = |answer: Value| {
                    answer["sha"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| "GitHub did not return a sha".to_owned())
                };
                let blob = sha(post(
                    "blobs",
                    json!({ "content": text, "encoding": "utf-8" }),
                )?)?;
                let tree = sha(post(
                    "trees",
                    json!({
                        "base_tree": tree,
                        "tree": [{ "path": file, "mode": "100644", "type": "blob", "sha": blob }],
                    }),
                )?)?;
                let commit = sha(post(
                    "commits",
                    json!({ "message": title, "tree": tree, "parents": [tip] }),
                )?)?;
                post(
                    "refs",
                    json!({ "ref": format!("refs/heads/{branch}"), "sha": commit }),
                )
                .map(drop)
            },
        )?;
        url = steps.run("open the pull request", &[], false, || {
            gh(
                &repo.top,
                &[
                    "pr",
                    "create",
                    "--repo",
                    REGISTRY,
                    "--head",
                    &format!("{login}:{branch}"),
                    "--base",
                    &main,
                    "--title",
                    &title,
                    "--body",
                    &body,
                ],
                None,
            )
        })?;
    }

    if let Some(url) = &url {
        steps.section("Done", "");
        steps.say(&format!("  {}", style::code(url)));
    } else {
        steps.say(&format!(
            "\n  {}",
            style::dim("Dry run, nothing was created.")
        ));
    }
    Ok(json!({
        "plugin": id,
        "version": new,
        "update": registered.is_some(),
        "commit": head,
        "registration": text,
        "title": title,
        "body": body,
        "pullRequest": url,
    }))
}

/// Runs `gh api path` and parses the answer.
fn api(repo: &Repo, path: &str) -> Result<Value, String> {
    let answer = gh(&repo.top, &["api", path], None)?;
    serde_json::from_str(&answer).map_err(|error| format!("{path}: {error}"))
}

fn user(repo: &Repo) -> Result<Value, String> {
    api(repo, "user")
}

/// The repository, its numeric ids and its default branch from GitHub.
fn source(repo: &Repo, owner: &str, name: &str) -> Result<Source, String> {
    let info = api(repo, &format!("repos/{owner}/{name}"))?;
    let number = |value: &Value| {
        value
            .as_u64()
            .ok_or_else(|| format!("repos/{owner}/{name} did not return the numeric ids"))
    };
    Ok(Source {
        repository: info["full_name"]
            .as_str()
            .ok_or_else(|| format!("repos/{owner}/{name} did not return a name"))?
            .to_owned(),
        owner_id: number(&info["owner"]["id"])?,
        repository_id: number(&info["id"])?,
        default_branch: info["default_branch"].as_str().unwrap_or("main").to_owned(),
    })
}

/// Stops unless `head` is the tip of the default branch and is on origin.
fn ensure_pushed(repo: &Repo, default: &str, head: &str) -> Result<(), String> {
    let branch = repo.branch()?;
    if branch != default {
        return Err(format!(
            "the default branch {default} is registered, and {branch} is checked out"
        ));
    }
    let listing = repo.git(&["ls-remote", "origin", &format!("refs/heads/{default}")])?;
    let tip = listing.split_whitespace().next().unwrap_or_default();
    if tip != head
        && repo
            .git(&["merge-base", "--is-ancestor", head, tip])
            .is_err()
    {
        return Err(format!(
            "the commit {head} is not on origin/{default}, push it first"
        ));
    }
    Ok(())
}

/// The text of the registration file in the registry, or `None` when the plugin is new.
fn registered(repo: &Repo, file: &str) -> Result<Option<String>, String> {
    let path = format!("repos/{REGISTRY}/contents/{file}");
    match gh(
        &repo.top,
        &[
            "api",
            "-H",
            "Accept: application/vnd.github.raw+json",
            &path,
        ],
        None,
    ) {
        Ok(text) => Ok(Some(text + "\n")),
        Err(error) if error.contains("404") => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether the user has a fork of the registry named `fork`.
fn fork_exists(repo: &Repo, fork: &str) -> Result<bool, String> {
    match api(repo, &format!("repos/{fork}")) {
        Ok(info) if info["fork"] == true && info["parent"]["full_name"] == REGISTRY => Ok(true),
        Ok(_) => Err(format!("{fork} exists and is not a fork of {REGISTRY}")),
        Err(error) if error.contains("404") => Ok(false),
        Err(error) => Err(error),
    }
}

/// Waits until a new fork can be read.
fn wait_for(repo: &Repo, fork: &str) -> Result<(), String> {
    for _ in 0..15 {
        if fork_exists(repo, fork)? {
            return Ok(());
        }
        sleep(Duration::from_secs(2));
    }
    Err(format!("the fork {fork} did not appear"))
}

/// The `[[authors]]` block for the GitHub account of the user, when the user agrees to it.
fn author(steps: &Steps, repo: &Repo) -> Result<Option<String>, String> {
    let user = user(repo)?;
    let login = user["login"]
        .as_str()
        .ok_or("gh api user did not return a login")?;
    let name = user["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .unwrap_or(login);
    let credit = steps.ask(&format!(
        "Credit {name} (github.com/{login}) as the author in the registration?"
    ))?;
    Ok(credit.then(|| {
        format!(
            "\n[[authors]]\nname = {}\ngithub = {}\n",
            quoted(name),
            quoted(login)
        )
    }))
}

/// `text` as a TOML basic string.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A registration file for a plugin that is not registered yet.
fn registration(
    source: &Source,
    path: &str,
    official: bool,
    version: &str,
    commit: &str,
    author: Option<String>,
) -> String {
    let mut text = format!("repository = \"{}\"\n", source.repository);
    if !official {
        text.push_str(&format!(
            "owner_id = {}\nrepository_id = {}\n",
            source.owner_id, source.repository_id
        ));
    }
    text.push_str(&format!(
        "path = \"{path}\"\nversion = \"{version}\"\ncommit = \"{commit}\"\n"
    ));
    text.push_str(&author.unwrap_or_default());
    text
}

/// The registered file with the new version and commit and everything else as it was. Stops
/// when the version is not higher or the file points somewhere else.
fn update(
    text: &str,
    source: &Source,
    path: &str,
    official: bool,
    new: &str,
    commit: &str,
) -> Result<String, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|error| format!("the registered file is not valid TOML: {error}"))?;
    let same = table.get("repository").and_then(toml::Value::as_str) == Some(&source.repository)
        && table.get("path").and_then(toml::Value::as_str) == Some(path)
        && (official
            || (table.get("owner_id").and_then(toml::Value::as_integer)
                == i64::try_from(source.owner_id).ok()
                && table.get("repository_id").and_then(toml::Value::as_integer)
                    == i64::try_from(source.repository_id).ok()));
    if !same {
        return Err(format!(
            "the registration points at another repository or folder than {} {path}. A move or a \
             transfer needs a review by the maintainers, so change it by hand",
            source.repository
        ));
    }
    let registered = field(text, "version").ok_or("the registered file has no version")?;
    if version::compare(&version::parse(new)?, &version::parse(&registered)?) != Ordering::Greater {
        return Err(format!(
            "version {new} is not higher than the registered {registered}"
        ));
    }
    let edited = replace(text, "version", new)
        .and_then(|text| replace(&text, "commit", commit))
        .ok_or("the registered file has no version or commit")?;
    Ok(edited)
}

/// The value of the top-level string `key` of a registration file.
fn field(text: &str, key: &str) -> Option<String> {
    let table: toml::Table = text.parse().ok()?;
    table.get(key)?.as_str().map(str::to_owned)
}

/// The text with the top-level string `key` set to `value`.
fn replace(text: &str, key: &str, value: &str) -> Option<String> {
    let line = Regex::new(&format!(r#"^(\s*{key}\s*=\s*)"[^"]*""#)).expect("valid pattern");
    let mut in_table = false;
    let mut done = false;
    let edited: String = text
        .split_inclusive('\n')
        .map(|row| {
            in_table |= row.trim_start().starts_with('[');
            if !in_table && !done && line.is_match(row) {
                done = true;
                line.replace(row, format!("${{1}}\"{value}\"")).into_owned()
            } else {
                row.to_owned()
            }
        })
        .collect();
    done.then_some(edited)
}

/// What the text of the pull request is made from.
struct Request<'a> {
    project: &'a Project,
    source: &'a Source,
    id: &'a str,
    before: Option<&'a str>,
    after: &'a str,
    head: &'a str,
    permissions: &'a [Permission],
    warnings: usize,
    tests: usize,
}

/// The title and the body of the pull request, following the registry's template.
fn pull_request(request: &Request) -> (String, String) {
    let Request {
        project,
        source,
        id,
        before,
        after,
        head,
        ..
    } = request;
    let title = match before {
        Some(_) => format!("Update {id} to {after}"),
        None => format!("Register {id} {after}"),
    };
    let summary = match before {
        Some(before) => format!("Update `{id}` from {before} to {after}."),
        None => format!("Register `{id}` {after}."),
    };
    let manifest = project.manifest();
    let mut commands = Vec::new();
    for command in (manifest
        .pointer("/contributes/commands")
        .and_then(Value::as_array))
    .into_iter()
    .flatten()
    {
        let line = |value: Option<&Value>| match value {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Object(map)) => map
                .values()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" or "),
            _ => String::new(),
        };
        let mut text = line(command.get("command"));
        if let Some(args) = command.get("args").and_then(Value::as_array) {
            for arg in args.iter().filter_map(Value::as_str) {
                text.push(' ');
                text.push_str(arg);
            }
        }
        let name = command["id"].as_str().unwrap_or("command");
        commands.push(format!("  - `{name}`: `{text}`"));
    }
    let list = |items: Vec<String>| {
        if items.is_empty() {
            "  - none".to_owned()
        } else {
            items.join("\n")
        }
    };
    let permissions = request
        .permissions
        .iter()
        .map(|permission| format!("  - `{}`: {}", permission.value, permission.allows))
        .collect();
    let tools = check::programs(project)
        .into_iter()
        .map(|program| format!("  - `{program}`"))
        .collect();
    let tests = if project.kind() == crate::project::Kind::Code {
        format!("`wp test`: {} checks passed", request.tests)
    } else {
        "`wp test`: nothing to test, a declarative plugin has no process".to_owned()
    };
    let body = format!(
        "## Summary\n\n{summary}\n\n\
         | Plugin | Before | After | Upstream commit |\n| --- | --- | --- | --- |\n\
         | `{id}` | {} | {after} | [`{}`](https://github.com/{}/commit/{head}) |\n\n\
         **Review**\n\n\
         - Commands:\n{}\n- Permissions:\n{}\n- External tools:\n{}\n\n\
         **Checks**\n\n\
         - `wp check`: 0 errors, {} warnings\n- {tests}\n",
        before.unwrap_or("none"),
        &head[..7.min(head.len())],
        source.repository,
        list(commands),
        list(permissions),
        list(tools),
        request.warnings,
    );
    (title, body)
}
