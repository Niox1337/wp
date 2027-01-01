//! Winc Registry: reading it, and applying its review to the committed files of a plugin.

mod schema;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::process::Command;

use serde_json::Value;
use zip::ZipArchive;

use crate::check;
use crate::git::{OFFICIAL, Repo, gh};
use crate::lang::{t, tf};
use crate::release::archive;

/// The repository of the registry.
pub const REGISTRY: &str = "DEEIX-AI/winc-registry";

const MIB: u64 = 1024 * 1024;

/// The facts about the repository of a plugin that its registration needs.
pub struct Source {
    pub repository: String,
    pub owner_id: u64,
    pub repository_id: u64,
    pub default_branch: String,
    /// What the signed in account may do in the repository.
    pub access: Option<&'static str>,
}

impl Source {
    /// Whether this is the repository of the official plugins.
    pub fn official(&self) -> bool {
        self.repository == OFFICIAL
    }
}

/// Runs `gh api path` and parses the answer.
pub fn api(repo: &Repo, path: &str) -> Result<Value, String> {
    let answer = gh(&repo.top, &["api", path], None)?;
    serde_json::from_str(&answer).map_err(|error| format!("{path}: {error}"))
}

/// The text of the file `path` in the registry, or `None` when there is no such file.
pub fn contents(repo: &Repo, path: &str) -> Result<Option<String>, String> {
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

/// The JSON file `path` of the registry.
pub fn json(repo: &Repo, path: &str) -> Result<Value, String> {
    let text = contents(repo, path)?
        .ok_or_else(|| tf!("the registry has no {path}", "Winc Registry 没有 {path}"))?;
    serde_json::from_str(&text).map_err(|error| format!("{path}: {error}"))
}

/// What GitHub says about the repository that `origin` points to. Stops when the registry does
/// not accept plugins from it.
pub fn source(repo: &Repo) -> Result<Source, String> {
    let (owner, name) = repo.origin()?;
    let info = api(repo, &format!("repos/{owner}/{name}"))?;
    let number = |value: &Value| {
        value.as_u64().ok_or_else(|| {
            tf!(
                "repos/{owner}/{name} did not return the numeric ids",
                "repos/{owner}/{name} 没有返回数字 ID"
            )
        })
    };
    if info["visibility"] != "public" || info["archived"] == true || info["disabled"] == true {
        return Err(tf!(
            "Winc Registry accepts plugins only from a public repository that is not archived or disabled, and \
             {owner}/{name} is not one",
            "Winc Registry 只接受公开且未归档、未停用的仓库，而 {owner}/{name} 不符合"
        ));
    }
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

/// Stops unless the plugin is at `plugins/<folder>` of its repository.
pub fn placed(repo: &Repo) -> Result<(), String> {
    let folder = repo.path.strip_prefix("plugins/").unwrap_or_default();
    if folder.is_empty() || folder.contains('/') {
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
    Ok(())
}

/// Applies the review of the registry to the plugin as `commit` holds it, which is what the
/// registry and Winc read. `binaries` stands for `main.binaries` when the programs are not
/// written into the manifest yet.
pub fn review(
    repo: &Repo,
    commit: &str,
    source: &Source,
    binaries: Option<Value>,
) -> Result<(), String> {
    let mut problems = Vec::new();
    let files = files(repo, commit, &mut problems)?;
    let mut manifest = Value::Null;
    let locale = |name: &str| {
        (name.strip_prefix("locales/"))
            .is_some_and(|name| name.ends_with(".json") && !name.contains('/'))
    };
    for (name, bytes) in &files {
        let is_json = name == "plugin.json" || locale(name);
        if !is_json && !["CHANGELOG.md", "NOTICE"].contains(&name.as_str()) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            problems.push(tf!("{name} is not UTF-8 text", "{name} 不是 UTF-8 文本"));
            continue;
        };
        if !is_json {
            continue;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(value) if name == "plugin.json" => manifest = value,
            Ok(_) => {}
            Err(error) => problems.push(format!("{name}: {error}")),
        }
        if let Some(key) = repeated_key(text) {
            problems.push(tf!(
                "{name} has the key \"{key}\" twice in one object",
                "{name} 的同一个对象中重复出现键 \"{key}\""
            ));
        }
    }
    for name in ["plugin.json", "LICENSE", "README.md"] {
        if !files.contains_key(name) {
            problems.push(tf!(
                "{name} is not in the commit, it may be ignored by git",
                "提交中没有 {name}，它可能被 git 忽略了"
            ));
        }
    }
    if let Some(main) = manifest.get_mut("main").and_then(Value::as_object_mut) {
        main.extend(binaries.map(|binaries| ("binaries".to_owned(), binaries)));
    }
    if manifest.is_object() {
        let rules = json(repo, "schemas/plugin.schema.json")?;
        problems.extend(schema::violations(&rules, &rules, &manifest, ""));
        namespace(&manifest, source, &mut problems);
        references(&manifest, &files, &mut problems);
        agent_names(&manifest, &mut problems);
        programs(&manifest, source, &mut problems);
    }
    if problems.is_empty() {
        return Ok(());
    }
    Err(tf!(
        "Winc Registry would reject {}:\n  {}",
        "Winc Registry 会拒绝 {}：\n  {}",
        &commit[..7.min(commit.len())],
        problems.join("\n  ")
    ))
}

/// Stops unless the registration `text` follows the schema of the registry.
pub fn registration(repo: &Repo, text: &str) -> Result<(), String> {
    let table: toml::Table = text.parse().map_err(|error| {
        tf!(
            "the new registration is not valid TOML: {error}",
            "新的登记不是有效的 TOML：{error}"
        )
    })?;
    let value = serde_json::to_value(table).map_err(|error| error.to_string())?;
    let rules = json(repo, "schemas/registration.schema.json")?;
    let problems = schema::violations(&rules, &rules, &value, "");
    if problems.is_empty() {
        return Ok(());
    }
    Err(tf!(
        "Winc Registry would reject the registration:\n  {}",
        "Winc Registry 会拒绝这份登记：\n  {}",
        problems.join("\n  ")
    ))
}

/// The files of the plugin folder in the archive that git makes of `commit`, by their path in the
/// folder.
fn files(
    repo: &Repo,
    commit: &str,
    problems: &mut Vec<String>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let output = Command::new("git")
        .args(["-c", "core.autocrlf=false", "archive", "--format=zip"])
        .args([commit, "--", &format!(":(literal){}", repo.path)])
        .current_dir(&repo.top)
        .output()
        .map_err(|error| format!("git archive: {error}"))?;
    if !output.status.success() {
        return Err(tf!(
            "git archive failed: {}",
            "git archive 失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let failed = |error: &dyn std::fmt::Display| format!("git archive: {error}");
    let mut archive =
        ZipArchive::new(Cursor::new(output.stdout)).map_err(|error| failed(&error))?;
    let mut files = BTreeMap::new();
    let mut total = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| failed(&error))?;
        let name = entry.name().map_err(|error| failed(&error))?.into_owned();
        let inside = (name.strip_prefix(&repo.path)).and_then(|name| name.strip_prefix('/'));
        let Some(name) = inside.filter(|_| !entry.is_dir()) else {
            continue;
        };
        total += entry.size();
        if entry.is_symlink() {
            problems.push(tf!(
                "{name} is a symbolic link, which is not accepted",
                "{name} 是符号链接，不被接受"
            ));
        } else if name.contains(['\\', ':']) {
            problems.push(tf!(
                "{name} has a character that is not accepted in a path",
                "{name} 含有路径中不被接受的字符"
            ));
        } else if entry.size() > 64 * MIB {
            problems.push(tf!("{name} is over 64 MiB", "{name} 超过 64 MiB"));
        } else {
            let mut bytes = Vec::new();
            entry
                .read_to_end(&mut bytes)
                .map_err(|error| failed(&error))?;
            files.insert(name.to_owned(), bytes);
        }
    }
    if files.len() > 10_000 || total > 256 * MIB {
        problems.push(
            t!(
                "the plugin has over 10000 files or over 256 MiB in all",
                "插件超过 10000 个文件，或总大小超过 256 MiB"
            )
            .to_owned(),
        );
    }
    Ok(files)
}

/// A key that occurs twice in one object of the valid JSON `text`.
fn repeated_key(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut open: Vec<BTreeSet<String>> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'{' => open.push(BTreeSet::new()),
            b'}' => drop(open.pop()),
            b'"' => {
                let start = at;
                at += 1;
                while *bytes.get(at)? != b'"' {
                    at += if bytes[at] == b'\\' { 2 } else { 1 };
                }
                if text[at + 1..].trim_start().starts_with(':') {
                    let key: String = serde_json::from_str(&text[start..=at]).ok()?;
                    if !open.last_mut()?.insert(key.clone()) {
                        return Some(key);
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The ids `winc.*` belong to the official repository, and it has no others.
fn namespace(manifest: &Value, source: &Source, problems: &mut Vec<String>) {
    let id = manifest["id"].as_str().unwrap_or_default();
    if id.starts_with("winc.") != source.official() {
        problems.push(tf!(
            "the id {id} does not fit {}, only {OFFICIAL} has the winc.* ids",
            "id {id} 与 {} 不符，winc.* 只属于 {OFFICIAL}",
            source.repository
        ));
    }
}

/// The items of the list `key` in `contributes`.
fn contributed<'a>(manifest: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    (manifest["contributes"][key].as_array())
        .into_iter()
        .flatten()
}

/// Every file that the manifest names is in the commit under exactly that name.
fn references(manifest: &Value, files: &BTreeMap<String, Vec<u8>>, problems: &mut Vec<String>) {
    let mut paths = check::rules::referenced_paths(manifest);
    for key in ["pages", "agentIcons"] {
        paths.extend(
            contributed(manifest, key)
                .filter_map(|item| item["icon"].as_str())
                .filter(|icon| !icon.starts_with("winc:"))
                .map(str::to_owned),
        );
    }
    for key in ["fileIcons", "directoryIcons"] {
        paths.extend(
            contributed(manifest, key)
                .filter_map(|item| item["icon"].as_str())
                .map(str::to_owned),
        );
    }
    for path in paths {
        if !files.contains_key(&path) {
            problems.push(tf!(
                "plugin.json names {path}, which is not in the commit under that exact name",
                "plugin.json 引用了 {path}，但提交中没有名称完全一致的文件"
            ));
        }
    }
    for icon in contributed(manifest, "agentIcons").filter_map(|item| item["icon"].as_str()) {
        if files.get(icon).is_some_and(|bytes| bytes.len() > 16 * 1024) {
            problems.push(tf!("{icon} is over 16 KiB", "{icon} 超过 16 KiB"));
        }
    }
    for path in contributed(manifest, "localizations").filter_map(|item| item["path"].as_str()) {
        let holds = |name: &String| {
            (name.rsplit_once('/')).is_some_and(|(folder, file)| {
                folder == path && file.to_lowercase().ends_with(".ftl")
            })
        };
        if !files.contains_key(path) && !files.keys().any(holds) {
            problems.push(tf!(
                "{path} has no language files in the commit",
                "提交中的 {path} 没有语言文件"
            ));
        }
    }
}

/// Winc matches the names of `agentIcons` without their case and without a launcher suffix.
fn agent_names(manifest: &Value, problems: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for item in contributed(manifest, "agentIcons") {
        for name in item["names"].as_array().into_iter().flatten() {
            let name = name.as_str().unwrap_or_default().to_lowercase();
            let stem = [".exe", ".cmd", ".ps1"]
                .iter()
                .find_map(|suffix| name.strip_suffix(suffix))
                .unwrap_or(&name);
            if !seen.insert(stem.to_owned()) {
                problems.push(tf!(
                    "agentIcons has the name {name} twice",
                    "agentIcons 中重复出现名称 {name}"
                ));
            }
        }
    }
}

/// The programs of a code plugin come from a release of its repository, for both architectures of
/// every system it supports.
fn programs(manifest: &Value, source: &Source, problems: &mut Vec<String>) {
    let main = &manifest["main"];
    if main.is_null() {
        return;
    }
    let Some(binaries) = main["binaries"].as_object() else {
        problems.push(
            t!(
                "the registry accepts a code plugin only with prebuilt programs in main.binaries, a process that runs \
                 from source has none",
                "Winc Registry 只接受在 main.binaries 中提供预编译程序的代码插件，从源码运行的进程没有这些程序"
            )
            .to_owned(),
        );
        return;
    };
    let releases = format!(
        "https://github.com/{}/releases/download/",
        source.repository
    );
    for (key, item) in binaries {
        let url = item["url"].as_str().unwrap_or_default();
        if !url.to_lowercase().starts_with(&releases.to_lowercase()) {
            problems.push(tf!(
                "the program for {key} must come from a release of {}, and it is at {url}",
                "{key} 的程序必须来自 {} 的 release，而它位于 {url}",
                source.repository
            ));
        }
    }
    let keys: Vec<&str> = binaries.keys().map(String::as_str).collect();
    let missing = gaps(&systems(manifest), &keys);
    if !missing.is_empty() {
        problems.push(tf!(
            "main.binaries has no program for {}, every system in main.platforms needs arm64 and x64",
            "main.binaries 缺少 {} 的程序，main.platforms 中的每个系统都需要 arm64 和 x64",
            missing.join(", ")
        ));
    }
}

/// The systems the process supports: `main.platforms`, otherwise the `platforms` of the plugin,
/// otherwise all. An empty list counts as none.
pub fn systems(manifest: &Value) -> Vec<&str> {
    ["/main/platforms", "/platforms"]
        .iter()
        .filter_map(|path| manifest.pointer(path)?.as_array())
        .find(|list| !list.is_empty())
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_else(|| vec!["macos", "linux", "windows"])
}

/// The keys that the registry requires for `systems`, both architectures of each, and that are
/// not in `keys`.
pub fn gaps(systems: &[&str], keys: &[&str]) -> Vec<&'static str> {
    archive::KEYS
        .into_iter()
        .filter(|key| systems.contains(&archive::platform(key)) && !keys.contains(key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::repeated_key;

    #[test]
    fn finds_a_key_twice_only_in_the_same_object() {
        assert_eq!(
            repeated_key(r#"{"a": {"b": ":"}, "c": [{"b": 1}, {"b": "a"}]}"#),
            None
        );
        assert_eq!(
            repeated_key(r#"{"é\"": 1, "x": {"a" : 1, "\u0061": 2}}"#),
            Some("a".into())
        );
    }
}
