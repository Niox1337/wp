//! The programs that GitHub Actions builds from a pushed commit.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::git::{Repo, gh};
use crate::lang::{t, tf};
use crate::project::Project;
use crate::registry::api;
use crate::template;

/// How long GitHub may take to list the runs of a pushed commit, and how long they may run.
const LISTED: Duration = Duration::from_secs(60);
const FINISHED: Duration = Duration::from_secs(60 * 60);

/// The name and the text of a workflow that builds the programs of `keys`, or `None` when a
/// workflow of the repository uploads artifacts already.
pub fn workflow(project: &Project, repo: &Repo, keys: &[String]) -> Option<(String, String)> {
    let folder = project.folder.file_name()?.to_string_lossy().into_owned();
    let uploads = fs::read_dir(repo.top.join(".github/workflows"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .any(|text| text.contains("actions/upload-artifact"));
    if uploads {
        return None;
    }
    let mut features: Vec<&str> = keys.iter().map(String::as_str).collect();
    for (file, feature) in [
        ("Cargo.toml", "rust"),
        ("go.mod", "go"),
        ("build.zig", "zig"),
        ("deno.json", "deno"),
    ] {
        if project.folder.join(file).is_file() {
            features.push(feature);
        }
    }
    let text = template::expand(
        include_str!("../../templates/programs.yml"),
        &features,
        &[("folder", &folder)],
    );
    Some((format!(".github/workflows/programs-{folder}.yml"), text))
}

/// Waits for the workflow runs of `commit` and downloads the artifacts of the first successful
/// one that has a program for every key. Returns the address of the run and the programs in the
/// order of `keys`.
pub fn programs(
    project: &Project,
    repo: &Repo,
    repository: &str,
    commit: &str,
    keys: &[String],
) -> Result<(String, Vec<PathBuf>), String> {
    let path = format!("repos/{repository}/actions/runs?head_sha={commit}&per_page=100");
    let started = Instant::now();
    let mut tried = BTreeSet::new();
    loop {
        let answer = api(repo, &path)?;
        let runs = answer["workflow_runs"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for run in runs.iter().filter(|run| run["conclusion"] == "success") {
            let id = run["id"].to_string();
            if tried.insert(id.clone())
                && let Some(programs) = download(project, repo, repository, &id, keys)?
            {
                let url = format!("https://github.com/{repository}/actions/runs/{id}");
                return Ok((url, programs));
            }
        }
        let ended = runs.iter().all(|run| run["status"] == "completed");
        if ended && started.elapsed() > LISTED || started.elapsed() > FINISHED {
            let list: Vec<String> = (runs.iter())
                .map(|run| {
                    let state = [&run["conclusion"], &run["status"]];
                    let state = state.iter().find_map(|state| state.as_str());
                    format!(
                        "{}: {} {}",
                        run["name"].as_str().unwrap_or_default(),
                        state.unwrap_or_default(),
                        run["html_url"].as_str().unwrap_or_default()
                    )
                })
                .collect();
            return Err(tf!(
                "no GitHub Actions run of {} has a program for each of {}. A workflow that starts on push has to \
                 upload them as artifacts, one file per key and named after it, such as macos-arm64 or \
                 windows-x64.exe\n  {}",
                "{} 的 GitHub Actions 运行中，没有一个包含 {} 的全部程序。需要由 push 触发的工作流把程序上传为 \
                 artifact，每个平台标识一个文件并以标识命名，例如 macos-arm64 或 windows-x64.exe\n  {}",
                &commit[..7.min(commit.len())],
                keys.join(", "),
                if list.is_empty() {
                    t!("No workflow ran.", "没有工作流运行。").to_owned()
                } else {
                    list.join("\n  ")
                }
            ));
        }
        sleep(Duration::from_secs(10));
    }
}

/// Downloads the artifacts of a run. `None` when they lack a program.
fn download(
    project: &Project,
    repo: &Repo,
    repository: &str,
    run: &str,
    keys: &[String],
) -> Result<Option<Vec<PathBuf>>, String> {
    let listed = api(
        repo,
        &format!("repos/{repository}/actions/runs/{run}/artifacts"),
    )?;
    if listed["total_count"] == 0 {
        return Ok(None);
    }
    let folder = project.folder.join(".winc-bin").join(format!("run-{run}"));
    let _ = fs::remove_dir_all(&folder);
    gh(
        &repo.top,
        &[
            "run",
            "download",
            run,
            "--repo",
            repository,
            "--dir",
            &folder.to_string_lossy(),
        ],
        None,
    )?;
    let mut files = Vec::new();
    walk(&folder, &mut files);
    let plugin = project.folder.file_name().unwrap_or_default();
    keys.iter()
        .map(|key| pick(&files, key, Path::new(plugin)))
        .collect()
}

/// The file for `key`. Of several, the one below a folder with the name of the plugin folder,
/// otherwise all of them have to be the same.
fn pick(files: &[PathBuf], key: &str, plugin: &Path) -> Result<Option<PathBuf>, String> {
    let named: Vec<&PathBuf> = (files.iter())
        .filter(|file| {
            (file.file_name().and_then(|name| name.to_str()))
                .is_some_and(|name| name.strip_suffix(".exe").unwrap_or(name) == key)
        })
        .collect();
    let below = |file: &&&PathBuf| file.parent().is_some_and(|folder| folder.ends_with(plugin));
    if let Some(file) = named.iter().find(below) {
        return Ok(Some((*file).clone()));
    }
    let Some((first, others)) = named.split_first() else {
        return Ok(None);
    };
    let bytes = fs::read(first).map_err(|error| format!("{}: {error}", first.display()))?;
    if others
        .iter()
        .any(|file| fs::read(file).ok().as_ref() != Some(&bytes))
    {
        return Err(tf!(
            "the artifacts hold different programs named {key}, put those of this plugin into a folder named {}",
            "artifact 中有多个内容不同的 {key}，请把这个插件的程序放进名为 {} 的目录",
            plugin.display()
        ));
    }
    Ok(Some((*first).clone()))
}

/// Collects the files below `folder` into `files`.
fn walk(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, files);
        } else {
            files.push(path);
        }
    }
}
