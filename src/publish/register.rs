//! Registering a plugin and updating the version and commit of a registration.

use std::cmp::Ordering;

use serde_json::{Value, json};

use crate::args::Args;
use crate::check::{self, Level, Permission};
use crate::git::Repo;
use crate::lang::{t, tf};
use crate::project::Project;
use crate::steps::Steps;
use crate::{registry, test, version};

use super::toml_text::{credit, quoted, set, settled};
use super::{
    Context, Pinned, Proposal, Source, body, built_by, contents, open_pull_request, pinned, table,
    user,
};

/// The outcome of the checks on a plugin.
pub struct Verified {
    pub warnings: usize,
    pub tests: usize,
    permissions: Vec<Permission>,
    /// The sentence about the GitHub Actions run that built the programs.
    pub built: Option<String>,
}

/// Runs `wp check`, `wp test` and the review of the registry on the commit `head`, and stops when
/// one fails.
pub fn verify(
    context: &Context,
    source: &Source,
    head: &str,
    args: &Args,
    steps: &mut Steps,
) -> Result<Verified, String> {
    let project = &context.project;
    let (check, permissions) = check::inspect(project, args.winc().as_deref());
    let (errors, warnings) = (check.count(Level::Error), check.count(Level::Warning));
    if errors > 0 {
        let lines: Vec<String> = (check.findings().iter())
            .filter(|finding| finding.level == Level::Error)
            .map(|finding| format!("{}  {}", finding.code, finding.message))
            .collect();
        return Err(tf!(
            "wp check found errors:\n  {}",
            "wp check 发现了错误：\n  {}",
            lines.join("\n  ")
        ));
    }
    steps.done(&tf!(
        "wp check: {errors} errors, {warnings} warnings",
        "wp check：{errors} 个错误，{warnings} 个警告"
    ));
    let tested = test::execute(project, false)?;
    if tested.failed() > 0 {
        let lines: Vec<String> = (tested.checks.iter().chain(&tested.scenarios))
            .filter_map(|check| Some(format!("{}: {}", check.name, check.failure.as_deref()?)))
            .collect();
        return Err(tf!(
            "wp test failed:\n  {}",
            "wp test 失败：\n  {}",
            lines.join("\n  ")
        ));
    }
    let tests = tested.checks.len() + tested.scenarios.len();
    steps.done(&tf!(
        "wp test: {tests} checks passed",
        "wp test：{tests} 项检查通过"
    ));
    registry::review(&context.repo, head, source, None)?;
    steps.done(t!(
        "the committed files follow the rules of Winc Registry",
        "已提交的文件符合 Winc Registry 的规则"
    ));
    Ok(Verified {
        warnings,
        tests,
        permissions,
        built: built_by(context, source, args, steps)?,
    })
}

/// Registers the plugin, or updates its registration to the version in the folder.
pub fn run(context: &Context, args: &Args, steps: &mut Steps) -> Result<Value, String> {
    let Context {
        project,
        repo,
        id,
        file,
    } = context;
    let new = project.version().to_owned();
    let Pinned { source, head } = pinned(context)?;
    let official = source.official();
    let registered = contents(repo, file)?;
    listed(context, &source, registered.as_deref())?;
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
                author(steps, repo)?,
            ),
            None,
        ),
    };
    let before_version = before.and_then(|text| field(text, "version"));

    let verified = verify(context, &source, &head, args, steps)?;
    let (title, body) = pull_request(&Request {
        project,
        source: &source,
        id,
        before: before_version.as_deref(),
        after: &new,
        head: &head,
        verified: &verified,
    });
    let url = open_pull_request(
        steps,
        repo,
        &Proposal {
            file,
            text: &text,
            title: &title,
            body: &body,
            branch: &format!("register-{id}-{new}"),
        },
    )?;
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

/// Stops when the registry hides the plugin, or lists its folder under another id.
fn listed(context: &Context, source: &Source, registered: Option<&str>) -> Result<(), String> {
    let Context { repo, id, .. } = context;
    let status = registered.and_then(|text| field(text, "status"));
    match status.as_deref() {
        Some("unlisted") => {
            return Err(tf!(
                "{id} is unlisted, and the registry accepts no new version of it until wp publish --activate \
                 --review URL has listed it again",
                "{id} 处于 unlisted 状态，在用 wp publish --activate --review URL 重新列出之前，Winc Registry 不接受新版本"
            ));
        }
        Some("blocked") => {
            return Err(tf!(
                "{id} is blocked, only the maintainers of the registry change a blocked plugin",
                "{id} 已被封禁，只有 Winc Registry 的维护者能修改被封禁的插件"
            ));
        }
        _ => {}
    }
    let index = registry::json(repo, "index.json")?;
    let entries = |key: &str| index[key].as_array().cloned().unwrap_or_default();
    if registered.is_none() && entries("withdrawn").iter().any(|item| item["id"] == *id) {
        return Err(tf!(
            "{id} was removed from the registry, and bringing it back needs a review by its maintainers",
            "{id} 已从 Winc Registry 移除，恢复它需要维护者审核"
        ));
    }
    let same = |value: &Value, text: &str| {
        (value.as_str()).is_some_and(|value| value.to_lowercase() == text.to_lowercase())
    };
    let address = format!("https://github.com/{}", source.repository);
    let other = entries("plugins").into_iter().find(|item| {
        item["id"] != *id
            && same(&item["source"]["url"], &address)
            && same(&item["source"]["path"], &repo.path)
    });
    match other {
        Some(other) => Err(tf!(
            "the registry lists {} of {} as {}, and it takes each folder once",
            "Winc Registry 已把 {1} 的 {0} 登记为 {2}，而每个目录只能登记一次",
            repo.path,
            source.repository,
            other["id"].as_str().unwrap_or_default()
        )),
        None => Ok(()),
    }
}

/// The `[[authors]]` block for the GitHub account of the user, when the user agrees to it.
fn author(steps: &Steps, repo: &Repo) -> Result<Option<String>, String> {
    let user = user(repo)?;
    let login = user["login"].as_str().ok_or(t!(
        "gh api user did not return a login",
        "gh api user 没有返回 login"
    ))?;
    let name = user["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .unwrap_or(login);
    let agreed = steps.ask(&tf!(
        "Credit {name} (github.com/{login}) as the author in the registration?",
        "要在登记中把 {name}（github.com/{login}）列为作者吗？"
    ))?;
    Ok(agreed.then(|| format!("\n{}", credit(name, Some(login)))))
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
    let table: toml::Table = text.parse().map_err(|error| {
        tf!(
            "the registered file is not valid TOML: {error}",
            "已登记的文件不是有效的 TOML：{error}"
        )
    })?;
    let same = table.get("repository").and_then(toml::Value::as_str) == Some(&source.repository)
        && table.get("path").and_then(toml::Value::as_str) == Some(path)
        && (official
            || (table.get("owner_id").and_then(toml::Value::as_integer)
                == i64::try_from(source.owner_id).ok()
                && table.get("repository_id").and_then(toml::Value::as_integer)
                    == i64::try_from(source.repository_id).ok()));
    if !same {
        return Err(tf!(
            "the registration points at another repository or folder than {} {path}. Run wp publish \
             --transfer when the repository was renamed or has another owner, and change a moved \
             folder by hand",
            "登记指向的仓库或目录不是 {} {path}。仓库改名或换了所有者时请运行 wp publish \
             --transfer，目录移动了则需要手动修改",
            source.repository
        ));
    }
    let registered = field(text, "version").ok_or(t!(
        "the registered file has no version",
        "已登记的文件没有 version"
    ))?;
    if version::compare(&version::parse(new)?, &version::parse(&registered)?) != Ordering::Greater {
        return Err(tf!(
            "version {new} is not higher than the registered {registered}",
            "版本 {new} 不高于已登记的 {registered}"
        ));
    }
    let edited = set(&settled(text), "version", &quoted(new));
    Ok(set(&edited, "commit", &quoted(commit)))
}

/// The value of the top-level string `key` of a registration file.
pub fn field(text: &str, key: &str) -> Option<String> {
    let table: toml::Table = text.parse().ok()?;
    table.get(key)?.as_str().map(str::to_owned)
}

/// What the text of the pull request is made from.
struct Request<'a> {
    project: &'a Project,
    source: &'a Source,
    id: &'a str,
    before: Option<&'a str>,
    after: &'a str,
    head: &'a str,
    verified: &'a Verified,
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
        verified,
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
    let permissions = verified
        .permissions
        .iter()
        .map(|permission| format!("  - `{}`: {}", permission.value, permission.allows))
        .collect();
    let tools = check::programs(project)
        .into_iter()
        .map(|program| format!("  - `{program}`"))
        .collect();
    let tests = if project.kind() == crate::project::Kind::Code {
        format!("`wp test`: {} checks passed", verified.tests)
    } else {
        "`wp test`: nothing to test, a declarative plugin has no process".to_owned()
    };
    let body = body(
        &summary,
        &table(
            id,
            before.unwrap_or("none"),
            after,
            &source.repository,
            head,
        ),
        &format!(
            "- Commands:\n{}\n- Permissions:\n{}\n- External tools:\n{}{}",
            list(commands),
            list(permissions),
            list(tools),
            (verified.built.iter())
                .map(|built| format!("\n- {built}"))
                .collect::<String>(),
        ),
        &format!(
            "- `wp check`: 0 errors, {} warnings\n- {tests}",
            verified.warnings
        ),
    );
    (title, body)
}
