//! `wp publish`: registers a plugin in Winc Registry, changes its registration and shows where
//! its registration stands.

mod change;
mod register;
mod status;
mod toml_text;

use std::path::Path;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::Duration;

use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::git::{OFFICIAL, Repo, gh};
use crate::lang::{t, tf};
use crate::project::Project;
use crate::steps::Steps;
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp publish [FOLDER] [--dry-run]\n\
            wp publish [FOLDER] --status\n\
            wp publish [FOLDER] [--dry-run] --deprecate [--replacement ID] --review URL\n\
            wp publish [FOLDER] [--dry-run] --unlist --review URL\n\
            wp publish [FOLDER] [--dry-run] --activate [--review URL]\n\
            wp publish [FOLDER] [--dry-run] --transfer [--review URL]\n\
            wp publish [FOLDER] [--dry-run] --author NAME [--github LOGIN]",
    positionals: 1,
    flags: &[
        ("dry-run", false),
        ("status", false),
        ("deprecate", false),
        ("replacement", true),
        ("unlist", false),
        ("activate", false),
        ("transfer", false),
        ("author", true),
        ("github", true),
        ("review", true),
    ],
    help,
};

fn help() -> String {
    args::help(
        "wp publish",
        t!(
            "register the plugin in Winc Registry, change its registration or show its status",
            "在 Winc Registry 登记插件、修改登记或查看状态"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Needs the plugin in plugins/<folder> of a public GitHub repository, committed and pushed to the\n\
                     default branch. Runs wp check and wp test, prints the registration file and the pull request,\n\
                     and asks before it forks the registry and opens the pull request.",
                    "要求插件位于公开 GitHub 仓库的 plugins/<folder> 中，并且已提交、推送到默认分支。\n\
                     运行 wp check 和 wp test，打印登记文件和 PR，在 fork Winc Registry\n\
                     并创建 PR 之前先询问你。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--dry-run         Print the steps without carrying them out\n\
                     --status          Show the registration and the newest pull request that touches it, and change nothing\n\
                     --deprecate       Mark the plugin deprecated, so new installations ask for confirmation\n\
                     --replacement ID  The active plugin that Winc suggests instead of a deprecated one\n\
                     --unlist          Hide the plugin from the list, installed copies keep running\n\
                     --activate        List a deprecated or unlisted plugin again\n\
                     --transfer        Register the repository the plugin lives in now, after a rename or a new owner\n\
                     --author NAME     Add a public credit to the registration\n\
                     --github LOGIN    The GitHub account of the credit\n\
                     --review URL      The GitHub issue or pull request that approves the change",
                    "--dry-run         只打印步骤，不执行\n\
                     --status          显示登记和最新一个涉及它的 PR，不做任何改动\n\
                     --deprecate       把插件标记为已弃用，新安装时会要求确认\n\
                     --replacement ID  Winc 在插件被弃用时建议改用的 active 插件\n\
                     --unlist          把插件从列表中隐藏，已安装的副本继续运行\n\
                     --activate        让已弃用或已隐藏的插件重新出现在列表中\n\
                     --transfer        在仓库改名或换了所有者之后，登记插件现在所在的仓库\n\
                     --author NAME     在登记中添加公开署名\n\
                     --github LOGIN    署名对应的 GitHub 账号\n\
                     --review URL      批准这项改动的 GitHub issue 或 PR"
                ),
            ),
            (
                t!("Changing a registration", "修改登记"),
                t!(
                    "Each run makes one change and opens one pull request. A status change and a transfer to another\n\
                     owner need --review. A renamed repository with the same numeric ids only updates the repository.\n\
                     Blocking is for the maintainers of the registry.",
                    "每次运行只做一项改动，并创建一个 PR。修改状态和转移给另一个所有者需要 --review。\n\
                     仓库改名但数字 ID 不变时，只更新仓库地址。封禁只由 Winc Registry 的维护者执行。"
                ),
            ),
            (
                t!("With --yes", "使用 --yes 时"),
                t!(
                    "Nothing is asked, so it also opens the pull request.",
                    "不会询问任何问题，所以也会创建 PR。"
                ),
            ),
        ],
    )
}

/// The registry that registrations go to.
const REGISTRY: &str = "DEEIX-AI/winc-registry";

/// The plugin that a run works on.
struct Context {
    project: Project,
    repo: Repo,
    id: String,
    /// The registration file in the registry.
    file: String,
}

/// The facts about the repository of the plugin that the registration needs.
struct Source {
    repository: String,
    owner_id: u64,
    repository_id: u64,
    default_branch: String,
    /// What the signed in account may do in the repository.
    access: Option<&'static str>,
}

/// The plugin folder as it is pinned by the registration: committed, pushed and in a repository
/// with the layout the registry expects.
struct Pinned {
    source: Source,
    head: String,
    official: bool,
}

/// A registration file and the pull request that proposes it.
struct Proposal<'a> {
    file: &'a str,
    text: &'a str,
    title: &'a str,
    body: &'a str,
    branch: &'a str,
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
    let change = change::read(args)?;
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let repo = Repo::open(&project.folder)?;
    let id = project.id().to_owned();
    let file = format!("plugins/{id}.toml");
    steps.section(
        t!("Publish", "登记插件"),
        &tf!(
            "{} {} in {}",
            "{} {}，位于 {}",
            project.name(),
            project.version(),
            shown(&project.folder)
        ),
    );
    let context = Context {
        project,
        repo,
        id,
        file,
    };
    if args.flag("status") {
        return status::run(&context, steps);
    }
    match change {
        Some(change) => change::run(&context, &change, args, steps),
        None => register::run(&context, args, steps),
    }
}

/// Stops unless the plugin folder is committed and pushed, and returns what the registration
/// pins.
fn pinned(context: &Context) -> Result<Pinned, String> {
    let repo = &context.repo;
    let pathspec = if repo.path.is_empty() {
        "."
    } else {
        &repo.path
    };
    let changes = repo.changes(&[pathspec])?;
    if !changes.is_empty() {
        return Err(tf!(
            "the plugin folder has uncommitted changes, commit and push them first:\n  {}",
            "插件目录有未提交的改动，请先提交并推送：\n  {}",
            changes.join("\n  ")
        ));
    }
    let head = repo.git(&["rev-parse", "HEAD"])?;
    if head.len() != 40 {
        return Err(t!(
            "this repository uses SHA-256 commit ids, and Winc Registry and Winc accept only SHA-1. Create a \
             new repository with git init --object-format=sha1, commit the files there and push it to a new \
             GitHub repository",
            "这个仓库使用 SHA-256 提交 ID，而 Winc Registry 和 Winc 只接受 SHA-1。请用 \
             git init --object-format=sha1 新建仓库，在其中提交文件，再推送到新的 GitHub 仓库"
        )
        .to_owned());
    }
    let (owner, name) = repo.origin()?;
    let source = source(repo, &owner, &name)?;
    ensure_pushed(repo, &source.default_branch, &head)?;
    let dir = repo.path.strip_prefix("plugins/").unwrap_or_default();
    if dir.is_empty() || dir.contains('/') {
        return Err(tf!(
            "the registry needs the plugin at plugins/<folder> in its repository, and it is at {}",
            "Winc Registry 要求插件位于仓库的 plugins/<folder>，而它位于 {}",
            if repo.path.is_empty() {
                t!("the root", "根目录")
            } else {
                &repo.path
            }
        ));
    }
    let official = source.repository == OFFICIAL;
    Ok(Pinned {
        source,
        head,
        official,
    })
}

/// Shows the registration and the pull request, then forks the registry, writes the file to a
/// branch of the fork and opens the pull request, each after the confirmation. Returns the
/// address of the pull request, or `None` in a dry run.
fn open_pull_request(
    steps: &mut Steps,
    repo: &Repo,
    proposal: &Proposal,
) -> Result<Option<String>, String> {
    let Proposal {
        file,
        text,
        title,
        body,
        branch,
    } = proposal;
    steps.section(t!("Registration", "登记内容"), file);
    for line in text.lines() {
        steps.say(&format!("  {line}"));
    }
    steps.section(&tf!("Pull request: {title}", "PR：{title}"), "");
    for line in body.lines() {
        steps.say(&format!("  {line}"));
    }

    let login = user(repo)?["login"]
        .as_str()
        .ok_or(t!(
            "gh api user did not return a login",
            "gh api user 没有返回 login"
        ))?
        .to_owned();
    let fork = format!("{login}/winc-registry");
    let has_fork = fork_exists(repo, &fork)?;
    let base = api(repo, &format!("repos/{REGISTRY}"))?;
    let main = base["default_branch"].as_str().unwrap_or("main").to_owned();
    let tip = api(repo, &format!("repos/{REGISTRY}/git/ref/heads/{main}"))?["object"]["sha"]
        .as_str()
        .ok_or(t!(
            "the registry has no main branch",
            "Winc Registry 没有 main 分支"
        ))?
        .to_owned();
    let tree = api(repo, &format!("repos/{REGISTRY}/git/commits/{tip}"))?["tree"]["sha"]
        .as_str()
        .ok_or(t!(
            "cannot read the tree of the registry",
            "无法读取 Winc Registry 的目录树"
        ))?
        .to_owned();

    let mut commands = Vec::new();
    if !has_fork {
        commands.push(format!("gh repo fork {REGISTRY} --clone=false"));
    }
    commands.extend(
        ["blobs", "trees", "commits", "refs"]
            .map(|what| format!("gh api --method POST repos/{fork}/git/{what} --input -")),
    );
    commands.push(format!(
        "gh pr create --repo {REGISTRY} --head {login}:{branch} --base {main} --title {title:?} --body {}",
        t!("<the text above>", "<上面的内容>")
    ));
    let mut url = None;
    if steps.approve(
        &tf!("open a pull request in {REGISTRY}", "在 {REGISTRY} 创建 PR"),
        &commands,
    )? {
        if !has_fork {
            steps.run(&format!("fork {REGISTRY}"), &[], false, || {
                gh(
                    &repo.top,
                    &["repo", "fork", REGISTRY, "--clone=false"],
                    None,
                )?;
                wait_for(repo, &fork)
            })?;
        }
        steps.run(
            &tf!(
                "create the branch {branch} in {fork} with {file}",
                "在 {fork} 创建分支 {branch} 并写入 {file}"
            ),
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
                    answer["sha"].as_str().map(str::to_owned).ok_or_else(|| {
                        t!("GitHub did not return a sha", "GitHub 没有返回 sha").to_owned()
                    })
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
                .map_err(|error| {
                    // GitHub answers 404 when the token may not bring new workflow files into the fork.
                    if !error.contains("404") {
                        return error;
                    }
                    tf!(
                        "GitHub refused the new branch in {fork}. The fork is probably behind {REGISTRY} and gh may \
                         not add its workflow changes. Open https://github.com/{fork}, choose \"Sync fork\" and run \
                         wp publish again. gh auth refresh -s workflow also solves it\n  {error}",
                        "GitHub 拒绝在 {fork} 创建新分支。这个 fork 很可能落后于 {REGISTRY}，而 gh 无权加入其中的\
                         工作流改动。请打开 https://github.com/{fork}，点击 \"Sync fork\"，再重新运行 \
                         wp publish。运行 gh auth refresh -s workflow 也能解决\n  {error}"
                    )
                })
            },
        )?;
        url = steps.run(t!("open the pull request", "创建 PR"), &[], false, || {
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
                    title,
                    "--body",
                    body,
                ],
                None,
            )
        })?;
    }

    if let Some(url) = &url {
        steps.section(t!("Done", "完成"), "");
        steps.say(&format!("  {}", style::code(url)));
    } else {
        steps.say(&format!(
            "\n  {}",
            style::dim(t!(
                "Dry run, nothing was created.",
                "试运行，没有创建任何内容。"
            ))
        ));
    }
    Ok(url)
}

/// Runs `gh api path` and parses the answer.
fn api(repo: &Repo, path: &str) -> Result<Value, String> {
    let answer = gh(&repo.top, &["api", path], None)?;
    serde_json::from_str(&answer).map_err(|error| format!("{path}: {error}"))
}

fn user(repo: &Repo) -> Result<Value, String> {
    api(repo, "user")
}

/// The repository, its numeric ids, its default branch and the access of the signed in account
/// from GitHub.
fn source(repo: &Repo, owner: &str, name: &str) -> Result<Source, String> {
    let info = api(repo, &format!("repos/{owner}/{name}"))?;
    let number = |value: &Value| {
        value.as_u64().ok_or_else(|| {
            tf!(
                "repos/{owner}/{name} did not return the numeric ids",
                "repos/{owner}/{name} 没有返回数字 ID"
            )
        })
    };
    let may = |right: &str| info["permissions"][right] == true;
    Ok(Source {
        repository: info["full_name"]
            .as_str()
            .ok_or_else(|| {
                tf!(
                    "repos/{owner}/{name} did not return a name",
                    "repos/{owner}/{name} 没有返回名称"
                )
            })?
            .to_owned(),
        owner_id: number(&info["owner"]["id"])?,
        repository_id: number(&info["id"])?,
        default_branch: info["default_branch"].as_str().unwrap_or("main").to_owned(),
        access: if may("admin") {
            Some("admin")
        } else if may("push") {
            Some("write")
        } else {
            None
        },
    })
}

/// Stops unless `head` is the tip of the default branch and is on origin.
fn ensure_pushed(repo: &Repo, default: &str, head: &str) -> Result<(), String> {
    let branch = repo.branch()?;
    if branch != default {
        return Err(tf!(
            "the default branch {default} is registered, and {branch} is checked out",
            "登记的是默认分支 {default}，而当前检出的是 {branch}"
        ));
    }
    let listing = repo.git(&["ls-remote", "origin", &format!("refs/heads/{default}")])?;
    let tip = listing.split_whitespace().next().unwrap_or_default();
    if tip != head
        && repo
            .git(&["merge-base", "--is-ancestor", head, tip])
            .is_err()
    {
        return Err(tf!(
            "the commit {head} is not on origin/{default}, push it first",
            "提交 {head} 不在 origin/{default} 上，请先推送"
        ));
    }
    Ok(())
}

/// The text of the file `path` in the registry, or `None` when there is no such file.
fn contents(repo: &Repo, path: &str) -> Result<Option<String>, String> {
    let path = format!("repos/{REGISTRY}/contents/{path}");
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
        Ok(_) => Err(tf!(
            "{fork} exists and is not a fork of {REGISTRY}",
            "{fork} 已存在，但不是 {REGISTRY} 的 fork"
        )),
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
    Err(tf!(
        "the fork {fork} did not appear",
        "fork {fork} 没有出现"
    ))
}

/// The row of the pull request table for a plugin that goes from version `before` to `after`.
fn table(id: &str, before: &str, after: &str, repository: &str, commit: &str) -> String {
    format!(
        "| Plugin | Before | After | Upstream commit |\n| --- | --- | --- | --- |\n\
         | `{id}` | {before} | {after} | [`{}`](https://github.com/{repository}/commit/{commit}) |",
        &commit[..7.min(commit.len())],
    )
}

/// The body of a pull request, following the registry's template.
fn body(summary: &str, table: &str, review: &str, checks: &str) -> String {
    format!(
        "## Summary\n\n{summary}\n\n{table}\n\n**Review**\n\n{review}\n\n**Checks**\n\n{checks}\n"
    )
}
