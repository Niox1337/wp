//! Changes to an existing registration: its status, its repository and its credits.

use std::cmp::Ordering;

use regex::Regex;
use serde_json::{Value, json};
use toml::Table;

use crate::args::Args;
use crate::git::{OFFICIAL, Repo};
use crate::lang::{t, tf};
use crate::steps::Steps;
use crate::{registry, version};

use super::register::{Verified, verify};
use super::toml_text::{append, credit, quoted, remove, set, settled, transfer};
use super::{
    Context, Pinned, Proposal, REGISTRY, body, contents, open_pull_request, pinned, table, user,
};

/// The one change a run makes.
pub enum Change {
    Deprecate {
        replacement: Option<String>,
    },
    Unlist,
    Activate,
    Transfer,
    Credit {
        name: String,
        github: Option<String>,
    },
}

/// What a change proposes and how the pull request describes it.
struct Edit {
    text: String,
    title: String,
    branch: String,
    summary: String,
    notes: Vec<String>,
    checks: Vec<String>,
}

/// The change that the flags ask for, or `None` for a plain registration or `--status`. Stops
/// when flags that do not belong together are given.
pub fn read(args: &Args) -> Result<Option<Change>, String> {
    let chosen: Vec<&str> = ["status", "deprecate", "unlist", "activate", "transfer"]
        .into_iter()
        .filter(|flag| args.flag(flag))
        .chain(args.value("author").map(|_| "author"))
        .collect();
    if chosen.len() > 1 {
        return Err(tf!(
            "--{} cannot be combined, a run makes one change",
            "--{} 不能同时使用，一次运行只做一项改动",
            chosen.join(t!(" and --", "、--"))
        ));
    }
    let only = chosen.first().copied();
    for (flag, with) in [
        ("replacement", &["deprecate"][..]),
        ("github", &["author"]),
        ("review", &["deprecate", "unlist", "activate", "transfer"]),
        ("run", &["transfer"]),
    ] {
        let registers = flag == "run" && only.is_none();
        if args.value(flag).is_some()
            && !registers
            && !only.is_some_and(|only| with.contains(&only))
        {
            return Err(tf!(
                "--{flag} goes with --{}",
                "--{flag} 要和 --{} 一起使用",
                with.join(t!(", --", " 或 --"))
            ));
        }
    }
    let valid = |flag: &str, pattern: &str, what: &str| match args.value(flag) {
        Some(value) if !Regex::new(pattern).expect("valid pattern").is_match(value) => {
            Err(format!("--{flag} {value:?} {what}"))
        }
        _ => Ok(()),
    };
    valid(
        "review",
        r"^https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/(issues|pull)/[1-9][0-9]*(#issuecomment-[0-9]+)?$",
        t!(
            "is not the address of a GitHub issue or pull request",
            "不是 GitHub issue 或 PR 的地址"
        ),
    )?;
    valid(
        "replacement",
        r"^[a-z0-9_-]+(\.[a-z0-9_-]+)+$",
        t!("is not a plugin id", "不是插件 ID"),
    )?;
    valid(
        "github",
        r"^[A-Za-z0-9](-?[A-Za-z0-9])*$",
        t!("is not a GitHub login", "不是 GitHub 账号名"),
    )?;
    if args.value("github").is_some_and(|login| login.len() > 39)
        || args.value("review").is_some_and(|url| url.len() > 300)
    {
        return Err(t!(
            "--github or --review is too long",
            "--github 或 --review 太长"
        )
        .to_owned());
    }
    Ok(match only {
        Some("deprecate") => Some(Change::Deprecate {
            replacement: args.value("replacement").map(str::to_owned),
        }),
        Some("unlist") => Some(Change::Unlist),
        Some("activate") => Some(Change::Activate),
        Some("transfer") => Some(Change::Transfer),
        Some("author") => {
            let name = args.value("author").unwrap_or_default();
            if name.trim().is_empty() || name.chars().any(char::is_control) {
                return Err(t!(
                    "--author needs a name without control characters",
                    "--author 需要不含控制字符的名称"
                )
                .to_owned());
            }
            Some(Change::Credit {
                name: name.to_owned(),
                github: args.value("github").map(str::to_owned),
            })
        }
        _ => None,
    })
}

/// Opens the pull request that makes `change` to the registration of the plugin.
pub fn run(
    context: &Context,
    change: &Change,
    args: &Args,
    steps: &mut Steps,
) -> Result<Value, String> {
    let Context { repo, id, file, .. } = context;
    let text = contents(repo, file)?.ok_or_else(|| {
        tf!(
            "{id} is not registered, run wp publish to register it",
            "{id} 尚未登记，请运行 wp publish 登记"
        )
    })?;
    let before: Table = text.parse().map_err(|error| {
        tf!(
            "the registered file is not valid TOML: {error}",
            "已登记的文件不是有效的 TOML：{error}"
        )
    })?;
    let text = settled(&text);
    let status = before
        .get("status")
        .and_then(toml::Value::as_str)
        .unwrap_or("active");
    if status == "blocked" {
        return Err(tf!(
            "{id} is blocked, only the maintainers of the registry change a blocked plugin",
            "{id} 已被封禁，只有 Winc Registry 的维护者能修改被封禁的插件"
        ));
    }
    let review = args.value("review");
    let mut edit = match change {
        Change::Deprecate { replacement } => {
            deprecate(repo, id, &text, status, replacement.as_deref(), review)?
        }
        Change::Unlist => unlist(repo, id, &text, status, review)?,
        Change::Activate => activate(id, &text, status, review)?,
        Change::Transfer => transferred(context, args, steps, &text, &before, review)?,
        Change::Credit { name, github } => {
            credited(context, &text, &before, name, github.as_deref())?
        }
    };
    if let Some(url) = review {
        edit.text = set(&edit.text, "review", &quoted(url));
        edit.notes.push(format!("Review: {url}"));
    }
    if edit.text == text {
        return Err(tf!(
            "the registration of {id} already has this change",
            "{id} 的登记已经包含这项改动"
        ));
    }
    let after: Table = edit.text.parse().map_err(|error| {
        tf!(
            "the new registration is not valid TOML: {error}",
            "新的登记不是有效的 TOML：{error}"
        )
    })?;
    rules(id, &after)?;
    edit.checks.push(format!(
        "`{file}` is valid TOML and meets the status, replacement, review and transfer rules of the registry"
    ));

    let text_of = |table: &Table, key: &str| {
        table
            .get(key)
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let list = |items: &[String]| {
        items
            .iter()
            .map(|item| format!("- {item}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let body = body(
        &edit.summary,
        &table(
            id,
            &text_of(&before, "version"),
            &text_of(&after, "version"),
            &text_of(&after, "repository"),
            &text_of(&after, "commit"),
        ),
        &list(&edit.notes),
        &list(&edit.checks),
    );
    let url = open_pull_request(
        steps,
        repo,
        &Proposal {
            file,
            text: &edit.text,
            title: &edit.title,
            body: &body,
            branch: &edit.branch,
        },
    )?;
    Ok(json!({
        "plugin": id,
        "registration": edit.text,
        "title": edit.title,
        "body": body,
        "pullRequest": url,
    }))
}

fn deprecate(
    repo: &Repo,
    id: &str,
    text: &str,
    status: &str,
    replacement: Option<&str>,
    review: Option<&str>,
) -> Result<Edit, String> {
    require(review, "--deprecate")?;
    let mut text = set(text, "status", &quoted("deprecated"));
    let mut notes = vec!["Effect in Winc: new installations require confirmation.".to_owned()];
    let mut checks = unused(repo, id, status)?;
    if let Some(replacement) = replacement {
        active(repo, id, replacement)?;
        text = set(&text, "replacement", &quoted(replacement));
        notes[0] = format!(
            "Effect in Winc: new installations require confirmation, and Winc suggests `{replacement}` as an alternative."
        );
        checks.push(format!("`{replacement}` is registered and active"));
    }
    Ok(Edit {
        text,
        title: format!("Deprecate {id}"),
        branch: format!("deprecate-{id}"),
        summary: format!("Deprecate `{id}`."),
        notes,
        checks,
    })
}

fn unlist(
    repo: &Repo,
    id: &str,
    text: &str,
    status: &str,
    review: Option<&str>,
) -> Result<Edit, String> {
    require(review, "--unlist")?;
    let text = remove(&set(text, "status", &quoted("unlisted")), "replacement");
    Ok(Edit {
        text,
        title: format!("Unlist {id}"),
        branch: format!("unlist-{id}"),
        summary: format!("Unlist `{id}`."),
        notes: vec![
            "Effect in Winc: the plugin is hidden from the list and installed copies keep running."
                .to_owned(),
        ],
        checks: unused(repo, id, status)?,
    })
}

fn activate(id: &str, text: &str, status: &str, review: Option<&str>) -> Result<Edit, String> {
    match status {
        "active" => {
            return Err(tf!("{id} is active already", "{id} 已经处于 active 状态"));
        }
        "unlisted" => require(
            review,
            t!(
                "--activate on an unlisted plugin",
                "对 unlisted 插件使用 --activate"
            ),
        )?,
        _ => {}
    }
    Ok(Edit {
        text: remove(&remove(text, "status"), "replacement"),
        title: format!("Activate {id}"),
        branch: format!("activate-{id}"),
        summary: format!("Restore `{id}` to the list."),
        notes: vec![
            "Effect in Winc: the plugin is listed and available for installation and updates."
                .to_owned(),
        ],
        checks: Vec::new(),
    })
}

fn credited(
    context: &Context,
    text: &str,
    table: &Table,
    name: &str,
    github: Option<&str>,
) -> Result<Edit, String> {
    let Context { repo, id, .. } = context;
    let listed = table
        .get("authors")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .any(|author| {
            author.get("name").and_then(toml::Value::as_str) == Some(name)
                && author.get("github").and_then(toml::Value::as_str) == github
        });
    if listed {
        return Err(tf!("{id} credits {name} already", "{id} 已经署名了 {name}"));
    }
    let Pinned { source, .. } = pinned(context)?;
    let who = match github {
        Some(github) => format!("{name} (github.com/{github})"),
        None => name.to_owned(),
    };
    let mut notes = vec![
        "Effect in Winc: the credit is shown with the plugin and grants no ownership.".to_owned(),
        "The version and the commit stay unchanged.".to_owned(),
    ];
    if let Some(access) = source.access {
        let login = user(repo)?["login"].as_str().unwrap_or_default().to_owned();
        notes.push(format!(
            "Evidence: `{login}` opens this pull request and has {access} access to {}.",
            source.repository
        ));
    }
    Ok(Edit {
        text: append(text, &credit(name, github)),
        title: format!("Credit {name} for {id}"),
        branch: format!("credit-{id}"),
        summary: format!("Credit {who} for `{id}`."),
        notes,
        checks: Vec::new(),
    })
}

/// Points the registration at the repository the plugin lives in now.
fn transferred(
    context: &Context,
    args: &Args,
    steps: &mut Steps,
    text: &str,
    table: &Table,
    review: Option<&str>,
) -> Result<Edit, String> {
    let Context {
        project, repo, id, ..
    } = context;
    let Pinned { source, head } = pinned(context)?;
    let field = |key: &str| table.get(key).and_then(toml::Value::as_str);
    let number = |key: &str| table.get(key).and_then(toml::Value::as_integer);
    let (Some(owner_id), Some(repository_id)) = (number("owner_id"), number("repository_id"))
    else {
        return Err(tf!(
            "{id} is an official plugin and cannot transfer",
            "{id} 是官方插件，不能转移"
        ));
    };
    if source.official() || field("repository") == Some(OFFICIAL) {
        return Err(t!(
            "a plugin cannot transfer to or from the official repository",
            "插件不能转移到官方仓库，也不能从官方仓库转出"
        )
        .to_owned());
    }
    let old = field("repository").unwrap_or_default();
    let same = i64::try_from(source.owner_id).ok() == Some(owner_id)
        && i64::try_from(source.repository_id).ok() == Some(repository_id);
    if same {
        if old == source.repository {
            return Err(tf!(
                "{id} is registered at {old} already",
                "{id} 已经登记在 {old}"
            ));
        }
        return Ok(Edit {
            text: set(text, "repository", &quoted(&source.repository)),
            title: format!("Rename the repository of {id}"),
            branch: format!("rename-{id}"),
            summary: format!(
                "The repository of `{id}` is now `{}`, renamed from `{old}`. Both numeric ids match, so only `repository` changes and the plugin id stays.",
                source.repository
            ),
            notes: Vec::new(),
            checks: vec!["the owner id and the repository id match the registration".to_owned()],
        });
    }
    require(
        review,
        t!(
            "--transfer to another owner or repository",
            "转移到另一个所有者或仓库时使用 --transfer"
        ),
    )?;
    let new = project.version();
    let registered = field("version").ok_or(t!(
        "the registered file has no version",
        "已登记的文件没有 version"
    ))?;
    if version::compare(&version::parse(new)?, &version::parse(registered)?) != Ordering::Greater {
        return Err(tf!(
            "a transfer needs a higher version, {new} is not higher than the registered {registered}",
            "转移需要更高的版本，{new} 不高于已登记的 {registered}"
        ));
    }
    let Verified {
        warnings,
        tests,
        run,
        ..
    } = verify(context, &source, &head, args, steps)?;
    let mut text = text.to_owned();
    for (key, value) in [
        ("repository", quoted(&source.repository)),
        ("owner_id", source.owner_id.to_string()),
        ("repository_id", source.repository_id.to_string()),
        ("path", quoted(&repo.path)),
        ("version", quoted(new)),
        ("commit", quoted(&head)),
    ] {
        text = set(&text, key, &value);
    }
    let mut notes = vec![format!(
        "Previous repository: `{old}`, owner id {owner_id}, repository id {repository_id}."
    )];
    if let Some(access) = source.access {
        let login = user(repo)?["login"].as_str().unwrap_or_default().to_owned();
        notes.push(format!(
            "Evidence: `{login}` opens this pull request and has {access} access to {}.",
            source.repository
        ));
    }
    notes.extend(run.map(|run| format!("Programs built by [GitHub Actions]({run}).")));
    Ok(Edit {
        text: transfer(&text, owner_id, repository_id),
        title: format!("Transfer {id} to {}", source.repository),
        branch: format!("transfer-{id}-{new}"),
        summary: format!(
            "Transfer `{id}` from `{old}` to `{}` at version {new}. The new owner id is {} and the new repository id is {}.",
            source.repository, source.owner_id, source.repository_id
        ),
        notes,
        checks: vec![
            format!("`wp check`: 0 errors, {warnings} warnings"),
            format!("`wp test`: {tests} checks passed"),
        ],
    })
}

/// Stops unless a review link was given.
fn require(review: Option<&str>, what: &str) -> Result<(), String> {
    match review {
        Some(_) => Ok(()),
        None => Err(tf!(
            "{what} needs --review URL, the GitHub issue or pull request that approves the change",
            "{what} 需要 --review URL，即批准这项改动的 GitHub issue 或 PR"
        )),
    }
}

/// Stops unless `replacement` is registered, active and not blocked.
fn active(repo: &Repo, id: &str, replacement: &str) -> Result<(), String> {
    if replacement == id {
        return Err(t!(
            "a plugin cannot be its own replacement",
            "插件不能作为它自己的替代"
        )
        .to_owned());
    }
    let text = contents(repo, &format!("plugins/{replacement}.toml"))?.ok_or_else(|| {
        tf!(
            "the replacement {replacement} is not registered in {REGISTRY}",
            "替代插件 {replacement} 没有在 {REGISTRY} 登记"
        )
    })?;
    let table: Table = text.parse().map_err(|error| {
        tf!(
            "the registration of {replacement} is not valid TOML: {error}",
            "{replacement} 的登记不是有效的 TOML：{error}"
        )
    })?;
    let index = registry::json(repo, "index.json")?;
    let community_code = (index["plugins"].as_array().into_iter().flatten()).any(|plugin| {
        plugin["id"] == replacement
            && plugin["kind"] == "code"
            && plugin["source"]["official"] != true
    });
    if community_code {
        return Err(tf!(
            "the registry does not accept {replacement} as a replacement, it is a community code plugin",
            "Winc Registry 不接受 {replacement} 作为替代，因为它是社区代码插件"
        ));
    }
    let blocked = table
        .get("commit")
        .zip(table.get("blocked_commits").and_then(toml::Value::as_array))
        .is_some_and(|(commit, blocked)| blocked.contains(commit));
    match table.get("status").and_then(toml::Value::as_str) {
        None | Some("active") if !blocked => Ok(()),
        _ => Err(tf!(
            "the replacement {replacement} is not active",
            "替代插件 {replacement} 不是 active 状态"
        )),
    }
}

/// Stops when an active plugin is the replacement of another registration. The result lists
/// what was checked.
fn unused(repo: &Repo, id: &str, status: &str) -> Result<Vec<String>, String> {
    if status != "active" {
        return Ok(Vec::new());
    }
    let index = registry::json(repo, "index.json")?;
    let users: Vec<&str> = index["plugins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|plugin| plugin["replacement"] == id)
        .filter_map(|plugin| plugin["id"].as_str())
        .collect();
    if !users.is_empty() {
        return Err(tf!(
            "{id} is the replacement of {}, change that first",
            "{id} 是 {} 的替代插件，请先修改它们",
            users.join(", ")
        ));
    }
    Ok(vec![format!(
        "no registration names `{id}` as its replacement"
    )])
}

/// The rules of the registry for a registration that can be checked without the registry.
fn rules(id: &str, table: &Table) -> Result<(), String> {
    let status = table
        .get("status")
        .and_then(toml::Value::as_str)
        .unwrap_or("active");
    let replacement = table.get("replacement").and_then(toml::Value::as_str);
    if replacement.is_some() && (status != "deprecated" || replacement == Some(id)) {
        return Err(tf!(
            "{id} needs the status deprecated and another plugin as its replacement",
            "{id} 需要状态为 deprecated，并以另一个插件作为替代"
        ));
    }
    if (status != "active"
        || table.contains_key("blocked_commits")
        || table.contains_key("transfer"))
        && !table.contains_key("review")
    {
        return Err(tf!(
            "{id} needs a review link, pass --review URL",
            "{id} 需要审查链接，请传入 --review URL"
        ));
    }
    Ok(())
}
