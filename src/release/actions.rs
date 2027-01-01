//! The programs that GitHub Actions builds from a pushed commit.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::Value;
use zip::ZipArchive;

use super::{archive, fetch};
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
    let plugin = project.folder.file_name().unwrap_or_default();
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
                && let Some(files) = download(project, repo, repository, &id)?
                && let Some(programs) = (keys.iter())
                    .map(|key| pick(&files, key, Path::new(plugin)))
                    .collect::<Result<Option<Vec<_>>, _>>()?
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

/// Compares the archives of `main.binaries` with the artifacts of a run. An archive matches when
/// it is one of the files in the artifacts, or when every file in it is. Returns false when the
/// run has no artifacts.
pub fn compare(
    project: &Project,
    repo: &Repo,
    repository: &str,
    run: &str,
) -> Result<bool, String> {
    let Some(files) = download(project, repo, repository, run)? else {
        return Ok(false);
    };
    let built = (files.iter())
        .map(|file| fs::read(file).map(|bytes| archive::sha256(&bytes)))
        .collect::<Result<BTreeSet<_>, _>>()
        .map_err(|error| error.to_string())?;
    clean(project, "run-");
    let mut others = Vec::new();
    let binaries = project.manifest()["main"]["binaries"].as_object();
    for (key, item) in binaries.into_iter().flatten() {
        let sha256 = item["sha256"].as_str().unwrap_or_default();
        let bytes = fetch(
            item["url"].as_str().unwrap_or_default(),
            item["size"].as_u64().unwrap_or_default(),
            sha256,
            &project
                .folder
                .join(".winc-bin")
                .join(format!("{key}.download")),
        )?;
        if !built.contains(sha256) {
            let strange = strangers(&bytes, &built).map_err(|error| format!("{key}: {error}"))?;
            others.extend(strange.iter().map(|name| format!("{key}: {name}")));
        }
    }
    if others.is_empty() {
        return Ok(true);
    }
    Err(tf!(
        "these files in the archives of main.binaries are not in the artifacts of \
         https://github.com/{repository}/actions/runs/{run}:\n  {}\n  Make a new version with wp release, which \
         takes the programs from GitHub Actions, or pass --run with the address of the run that built them",
        "main.binaries 的归档中，这些文件不在 https://github.com/{repository}/actions/runs/{run} 的 artifact 里：\
         \n  {}\n  请用 wp release 发布新版本，它会从 GitHub Actions 取用程序，或用 --run 传入构建这些程序的那次运行的地址",
        others.join("\n  ")
    ))
}

/// The files in the ZIP `bytes` whose SHA-256 is not in `built`.
fn strangers(bytes: &[u8], built: &BTreeSet<String>) -> Result<Vec<String>, String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let mut names = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if !built.contains(&archive::sha256(&bytes)) {
            let name = entry.name().map_err(|error| error.to_string())?;
            names.push(name.into_owned());
        }
    }
    Ok(names)
}

/// Downloads the artifacts of a run and returns their files. `None` when it has none, or none
/// that GitHub still keeps.
fn download(
    project: &Project,
    repo: &Repo,
    repository: &str,
    run: &str,
) -> Result<Option<Vec<PathBuf>>, String> {
    let listed = api(
        repo,
        &format!("repos/{repository}/actions/runs/{run}/artifacts?per_page=100"),
    )?;
    let kept = |artifact: &Value| artifact["expired"] == false;
    if !(listed["artifacts"].as_array()).is_some_and(|list| list.iter().any(kept)) {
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
    Ok(Some(files))
}

/// Removes the folders in `.winc-bin` that are named `prefix` and a number or a version.
pub fn clean(project: &Project, prefix: &str) {
    let entries = fs::read_dir(project.folder.join(".winc-bin"));
    for entry in entries.into_iter().flatten().flatten() {
        let name = entry.file_name();
        let numbered = (name.to_str())
            .and_then(|name| name.strip_prefix(prefix))
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        if numbered && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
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

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn names_the_files_that_the_run_did_not_build() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["tool", "extra"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        let bytes = zip.finish().unwrap().into_inner();
        let built = BTreeSet::from([archive::sha256(b"tool")]);
        assert_eq!(strangers(&bytes, &built).unwrap(), ["extra"]);
    }
}
