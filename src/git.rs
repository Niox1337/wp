//! Running git and gh, and where a plugin sits in its repository.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::lang::{t, tf};

/// Runs `program` in `dir` and returns its standard output without the trailing line break.
/// `input` is written to standard input. A failure carries the standard error of the program.
pub fn capture(
    program: &str,
    dir: &Path,
    args: &[&str],
    input: Option<&str>,
) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            match program {
                "gh" => t!(
                    "gh was not found, install GitHub CLI from https://cli.github.com",
                    "找不到 gh，请从 https://cli.github.com 安装 GitHub CLI"
                )
                .to_owned(),
                other => tf!("{other} was not found", "找不到 {other}"),
            }
        } else {
            tf!(
                "cannot run {program}: {error}",
                "无法运行 {program}：{error}"
            )
        }
    })?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input.as_bytes()).map_err(|error| {
            tf!(
                "cannot write to {program}: {error}",
                "无法写入 {program}：{error}"
            )
        })?;
    }
    let output = child.wait_with_output().map_err(|error| {
        tf!(
            "cannot run {program}: {error}",
            "无法运行 {program}：{error}"
        )
    })?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail.trim();
        let detail = if detail.is_empty() {
            output.status.to_string()
        } else {
            detail.to_owned()
        };
        return Err(tf!(
            "{program} {} failed: {detail}",
            "{program} {} 失败：{detail}",
            args.join(" ")
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}

/// Runs gh in `dir`.
pub fn gh(dir: &Path, args: &[&str], input: Option<&str>) -> Result<String, String> {
    capture("gh", dir, args, input)
}

/// The repository of the official plugins, which registers without numeric ids.
pub const OFFICIAL: &str = "DEEIX-AI/winc-plugins";

/// Whether the repository that holds `dir` has the official plugins repository as a remote, as a
/// clone of it and a fork with an upstream do.
pub fn official(dir: &Path) -> bool {
    let urls = capture(
        "git",
        dir,
        &["config", "--get-regexp", r"^remote\..*\.url$"],
        None,
    );
    urls.is_ok_and(|urls| {
        (urls.lines().filter_map(|line| line.split_once(' ')))
            .filter_map(|(_, url)| github(url))
            .any(|(owner, name)| format!("{owner}/{name}") == OFFICIAL)
    })
}

/// The git repository that holds a plugin folder.
pub struct Repo {
    /// The root of the working tree.
    pub top: PathBuf,
    /// The plugin folder relative to the root, with `/` as the separator.
    pub path: String,
}

impl Repo {
    /// The repository of `folder`, a canonical path.
    pub fn open(folder: &Path) -> Result<Self, String> {
        let top =
            capture("git", folder, &["rev-parse", "--show-toplevel"], None).map_err(|_| {
                tf!(
                    "{} is not in a git repository",
                    "{} 不在 git 仓库中",
                    folder.display()
                )
            })?;
        let top = Path::new(&top)
            .canonicalize()
            .map_err(|error| format!("{top}: {error}"))?;
        let path = folder
            .strip_prefix(&top)
            .map_err(|_| {
                tf!(
                    "{} is outside {}",
                    "{} 在 {} 之外",
                    folder.display(),
                    top.display()
                )
            })?
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        Ok(Self { top, path })
    }

    /// Runs git at the root of the working tree.
    pub fn git(&self, args: &[&str]) -> Result<String, String> {
        capture("git", &self.top, args, None)
    }

    /// The owner and name of the GitHub repository that `origin` points to.
    pub fn origin(&self) -> Result<(String, String), String> {
        let url = self
            .git(&["config", "--get", "remote.origin.url"])
            .map_err(|_| {
                t!(
                    "the repository has no remote named origin",
                    "仓库没有名为 origin 的远程仓库"
                )
                .to_owned()
            })?;
        github(&url).ok_or_else(|| {
            tf!(
                "origin is {url}, which is not a GitHub repository",
                "origin 是 {url}，它不是 GitHub 仓库"
            )
        })
    }

    /// The branch that is checked out.
    pub fn branch(&self) -> Result<String, String> {
        self.git(&["symbolic-ref", "--short", "HEAD"])
            .map_err(|_| t!("HEAD is not on a branch", "HEAD 不在任何分支上").to_owned())
    }

    /// The default branch of origin.
    pub fn default_branch(&self) -> Result<String, String> {
        if let Ok(head) = self.git(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]) {
            return Ok(head.strip_prefix("origin/").unwrap_or(&head).to_owned());
        }
        let listing = self.git(&["ls-remote", "--symref", "origin", "HEAD"])?;
        listing
            .lines()
            .find_map(|line| line.strip_prefix("ref: refs/heads/"))
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_owned)
            .ok_or_else(|| {
                t!(
                    "cannot tell the default branch of origin",
                    "无法确定 origin 的默认分支"
                )
                .to_owned()
            })
    }

    /// The lines of `git status` for the paths that match `pathspecs`.
    pub fn changes(&self, pathspecs: &[&str]) -> Result<Vec<String>, String> {
        let mut args = vec!["status", "--porcelain", "--"];
        args.extend(pathspecs);
        Ok(self.git(&args)?.lines().map(str::to_owned).collect())
    }
}

/// The owner and name in a GitHub remote address of the forms `https://github.com/o/r.git`,
/// `git@github.com:o/r.git` and `ssh://git@github.com/o/r`.
fn github(url: &str) -> Option<(String, String)> {
    let (before, after) = url.split_once("github.com")?;
    if !(before.ends_with("://") || before.ends_with('@')) {
        return None;
    }
    let path = after
        .strip_prefix(['/', ':'])?
        .trim_end_matches('/')
        .trim_end_matches(".git");
    let (owner, name) = path.split_once('/')?;
    (!owner.is_empty() && !name.is_empty() && !name.contains('/'))
        .then(|| (owner.to_owned(), name.to_owned()))
}
