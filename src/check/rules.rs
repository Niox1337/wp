//! The checks of the registry rules, versions, locale files, referenced files, problem patterns
//! and code plugins.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::{Ctx, Level, Report, is_source, line_of};
use crate::project::{Kind, strip_jsonc};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;

const PUBLISH: &str = "usage/publish/#checks-before-publishing";
const LAYOUT: &str = "start/layout/#path-rules";
const LOCALIZATION: &str = "manifest/localization/";
const PACKAGING: &str = "code-plugins/packaging/";

/// The registry's pattern for plugin ids.
static ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9_-]+(\.[a-z0-9_-]+)+$").expect("valid pattern"));

/// The registry's pattern for semantic versions.
static SEMVER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)",
        r"(?:-(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)",
        r"(?:\.(?:0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*)?",
        r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
    ))
    .expect("valid pattern")
});

static README_LOCALE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^README\.([^./]+)\.md$").expect("valid pattern"));

pub static LOCALE_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-z]{2,3}(?:-[A-Z][a-z]{3})?(?:-(?:[A-Z]{2}|[0-9]{3}))?$")
        .expect("valid pattern")
});

/// The manifest fields whose text can be a `%key%` reference.
const TRANSLATED: &[&str] = &[
    "name",
    "description",
    "title",
    "placeholder",
    "patternMessage",
    "optionLabels",
    "confirm",
    "message",
    "label",
];

/// The folders that can hold Python packages shipped with a plugin.
pub const PYTHON_VENDORS: &[&str] = &["vendor", "third_party", "site-packages", ".venv", "venv"];

/// The rules of the registry that accepts a plugin into its catalog.
pub fn registry(ctx: &Ctx, report: &mut Report) {
    let manifest = ctx.project.manifest();
    let at = |finding: &mut super::Finding, key: &str| {
        finding.at("plugin.json", ctx.line(&format!("\"{key}\"")));
    };
    if manifest.get("manifestVersion").and_then(Value::as_u64) != Some(1) {
        let finding = report.add(
            Level::Error,
            "registry.manifest-version",
            "manifestVersion must be the integer 1, the registry rejects any other value",
        );
        at(finding, "manifestVersion");
        finding.docs(PUBLISH);
    }
    let kind = manifest.get("type").and_then(Value::as_str);
    let main = manifest.get("main");
    let problem = match (kind, main) {
        (Some("declarative"), None) => None,
        (Some("code"), Some(Value::Object(_))) => None,
        (Some("declarative"), Some(_)) => Some("a declarative plugin cannot declare main"),
        (Some("code"), _) => Some("a code plugin needs main as an object"),
        _ => Some("type must be \"declarative\" or \"code\""),
    };
    if let Some(problem) = problem {
        let finding = report.add(
            Level::Error,
            "registry.type",
            format!("type and main do not agree, {problem}"),
        );
        at(finding, "type");
        finding.docs(PUBLISH);
    }
    let license = manifest
        .get("license")
        .and_then(Value::as_str)
        .unwrap_or("");
    if license.trim().is_empty() || license.chars().count() > 512 {
        let finding = report.add(
            Level::Error,
            "registry.license",
            "license must be a non-empty license declaration of at most 512 characters, such as an SPDX expression",
        );
        at(finding, "license");
        finding.docs(PUBLISH);
    }
    let id = ctx.project.id();
    if !ID.is_match(id) {
        let finding = report.add(
            Level::Error,
            "registry.id",
            "id needs two or more dot-separated parts of lowercase letters, digits, - and _",
        );
        at(finding, "id");
        finding.docs(PUBLISH);
    }
    if id.starts_with("winc.") && !ctx.project.official() {
        let finding = report.add(
            Level::Note,
            "registry.official-namespace",
            "The winc.* ids belong to the official plugin repository, the registry rejects them from any other repository",
        );
        at(finding, "id");
        finding.docs(PUBLISH);
    }
    if !SEMVER.is_match(ctx.project.version()) {
        let finding = report.add(
            Level::Error,
            "registry.version",
            "version must be a semantic version such as 1.0.0",
        );
        at(finding, "version");
        finding.docs(PUBLISH);
    }
    if serde_json::from_str::<Value>(&ctx.text).is_err() {
        report
            .add(
                Level::Error,
                "registry.json",
                "The file has comments or trailing commas, the registry reads it as strict JSON",
            )
            .at("plugin.json", None)
            .docs(PUBLISH);
    }
    layout(ctx, report);
    required_text(ctx, report, "LICENSE", "registry.license-file");
    required_text(ctx, report, "README.md", "registry.readme");
    for entry in &ctx.tree {
        let Some(locale) = README_LOCALE
            .captures(&entry.path)
            .map(|captures| captures[1].to_owned())
        else {
            continue;
        };
        if !LOCALE_TAG.is_match(&locale) {
            report
                .add(
                    Level::Error,
                    "registry.readme-locale",
                    format!(
                        "{} is not a valid README name, the part between README. and .md must be a language tag such as zh-CN",
                        entry.path
                    ),
                )
                .at(&entry.path, None)
                .docs(PUBLISH);
        } else {
            required_text(ctx, report, &entry.path, "registry.readme");
        }
    }
    let total: u64 = ctx.tree.iter().map(|entry| entry.size).sum();
    if total > 256 * MIB || ctx.tree.iter().any(|entry| entry.size > 64 * MIB) {
        report
            .add(
                Level::Error,
                "registry.size",
                "The registry accepts files of at most 64 MiB and 256 MiB in all",
            )
            .docs(PUBLISH);
    }
}

/// Checks that the plugin folder is `plugins/<dir>` of a repository with a directory name the
/// registry accepts.
fn layout(ctx: &Ctx, report: &mut Report) {
    let folder = &ctx.project.folder;
    let in_plugins = folder
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|name| name == "plugins");
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    if !in_plugins {
        report
            .add(
                Level::Warning,
                "registry.layout",
                "The plugin folder is not plugins/<dir> of a repository, the registry registers plugins at that path only",
            )
            .docs(PUBLISH);
    } else if name.len() > 255
        || name.starts_with('.')
        || name.ends_with(['.', ' '])
        || name.eq_ignore_ascii_case("__macosx")
    {
        report
            .add(
                Level::Error,
                "registry.directory",
                format!("The folder name {name} is not accepted, it must not start with a dot or end with a dot or a space"),
            )
            .docs(PUBLISH);
    }
}

/// Checks that `name` is a non-empty UTF-8 file of at most 1 MiB.
fn required_text(ctx: &Ctx, report: &mut Report, name: &str, code: &'static str) {
    let problem = match ctx.tree.iter().find(|entry| entry.path == name) {
        None => Some("is missing"),
        Some(entry) if entry.link => return,
        Some(entry) if entry.size == 0 => Some("is empty"),
        Some(entry) if entry.size > MIB => Some("is over 1 MiB"),
        Some(_) if fs::read_to_string(ctx.project.folder.join(name)).is_err() => {
            Some("is not UTF-8 text")
        }
        Some(_) => None,
    };
    if let Some(problem) = problem {
        report
            .add(
                Level::Error,
                code,
                format!("{name} {problem}, the registry requires it as non-empty UTF-8 text of at most 1 MiB"),
            )
            .at(name, None)
            .docs(PUBLISH);
    }
}

/// The version of `plugin.json` against `Cargo.toml`, `package.json` and `CHANGELOG.md`.
pub fn versions(ctx: &Ctx, report: &mut Report) {
    let version = ctx.project.version();
    if version.is_empty() {
        return;
    }
    let other = |report: &mut Report, file: &'static str, code: &'static str, found: &str| {
        report
            .add(
                Level::Warning,
                code,
                format!(
                    "{file} says version {found} and plugin.json says {version}, keep them the same"
                ),
            )
            .at(
                file,
                ctx.read(file).and_then(|text| line_of(&text, "version")),
            )
            .docs("code-plugins/packaging/#versions");
    };
    let cargo = ctx
        .read("Cargo.toml")
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| {
            table
                .get("package")?
                .get("version")?
                .as_str()
                .map(str::to_owned)
        });
    if let Some(found) = cargo.filter(|found| found != version) {
        other(report, "Cargo.toml", "version.cargo", &found);
    }
    let package = ctx
        .read("package.json")
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|package| package.get("version")?.as_str().map(str::to_owned));
    if let Some(found) = package.filter(|found| found != version) {
        other(report, "package.json", "version.package-json", &found);
    }
    let Some(changelog) = ctx.read("CHANGELOG.md") else {
        report
            .add(
                Level::Note,
                "version.changelog",
                "There is no CHANGELOG.md, users read it to see what an update changes",
            )
            .docs("usage/publish/#documentation-files");
        return;
    };
    let mention = Regex::new(&format!(
        r"(?:^|[^0-9A-Za-z.])v?{}(?:$|[^0-9A-Za-z+-]|\.(?:\D|$))",
        regex::escape(version)
    ))
    .expect("valid pattern");
    if !changelog
        .lines()
        .any(|line| line.starts_with('#') && mention.is_match(line))
    {
        report
            .add(
                Level::Warning,
                "version.changelog",
                format!("No heading of CHANGELOG.md mentions version {version}"),
            )
            .at("CHANGELOG.md", None)
            .docs("code-plugins/packaging/#versions");
    }
}

/// Locale files that parse, have the same keys and are all in use.
pub fn locales(ctx: &Ctx, report: &mut Report) {
    let files: Vec<&str> = ctx
        .tree
        .iter()
        .filter(|entry| !entry.link)
        .map(|entry| entry.path.as_str())
        .filter(|path| {
            path.strip_prefix("locales/")
                .is_some_and(|name| name.ends_with(".json") && !name.contains('/'))
        })
        .collect();
    if files.len() > 32 {
        report
            .add(
                Level::Error,
                "locales.limit",
                "Winc reads at most 32 locale files",
            )
            .docs(LOCALIZATION);
    }
    // The file, its text and its entries.
    let mut tables: Vec<(&str, String, BTreeMap<String, String>)> = Vec::new();
    for file in files {
        if ctx
            .tree
            .iter()
            .any(|entry| entry.path == file && entry.size > 64 * KIB)
        {
            report
                .add(
                    Level::Error,
                    "locales.size",
                    format!("{file} is over 64 KiB, Winc ignores it"),
                )
                .at(file, None)
                .docs(LOCALIZATION);
            continue;
        }
        let text = match fs::read_to_string(ctx.project.folder.join(file)) {
            Ok(text) => text,
            Err(error) => {
                report
                    .add(
                        Level::Error,
                        "locales.parse",
                        format!("The file cannot be read as UTF-8 text: {error}"),
                    )
                    .at(file, None)
                    .docs(LOCALIZATION);
                continue;
            }
        };
        let value = match serde_json::from_str::<Value>(&strip_jsonc(&text)) {
            Ok(value) => value,
            Err(error) => {
                report
                    .add(Level::Error, "locales.parse", error.to_string())
                    .at(file, Some(error.line()))
                    .docs(LOCALIZATION);
                continue;
            }
        };
        if serde_json::from_str::<Value>(&text).is_err() {
            report
                .add(
                    Level::Error,
                    "registry.json",
                    "The file has comments or trailing commas, the registry reads it as strict JSON",
                )
                .at(file, None)
                .docs(PUBLISH);
        }
        let Some(entries) = value
            .as_object()
            .filter(|map| map.values().all(Value::is_string))
        else {
            report
                .add(
                    Level::Error,
                    "locales.shape",
                    "The file must be an object whose values are all text, Winc ignores it",
                )
                .at(file, None)
                .docs(LOCALIZATION);
            continue;
        };
        let mut table = BTreeMap::new();
        for (key, entry) in entries {
            if !valid_key(key) {
                report
                    .add(
                        Level::Error,
                        "locales.key",
                        format!("The key {key} is not valid, it starts with a letter and has only letters, digits, . - and _"),
                    )
                    .at(file, line_of(&text, &format!("\"{key}\"")))
                    .docs(LOCALIZATION);
                continue;
            }
            table.insert(key.clone(), entry.as_str().unwrap_or_default().to_owned());
        }
        tables.push((file, text, table));
    }
    let defined: BTreeSet<&str> = tables
        .iter()
        .flat_map(|(_, _, table)| table.keys().map(String::as_str))
        .collect();
    for (file, _, table) in &tables {
        for key in defined.iter().filter(|key| !table.contains_key(**key)) {
            report
                .add(
                    Level::Warning,
                    "locales.missing-key",
                    format!("The key {key} is missing, another locale file defines it and Winc falls back to that one"),
                )
                .at(*file, None)
                .docs(LOCALIZATION);
        }
    }
    let references = references(ctx);
    if !ctx.winc_ran {
        for key in references
            .iter()
            .filter(|key| !defined.contains(key.as_str()))
        {
            report
                .add(
                    Level::Warning,
                    "locales.undefined-key",
                    format!("The manifest uses %{key}% and no locale file defines it, Winc shows the reference as it is"),
                )
                .at("plugin.json", ctx.line(&format!("%{key}%")))
                .docs(LOCALIZATION);
        }
    }
    for key in unused(ctx, &references, &defined) {
        let (file, text, _) = tables
            .iter()
            .find(|(_, _, table)| table.contains_key(key))
            .expect("the key comes from a table");
        report
            .add(
                Level::Warning,
                "locales.unused-key",
                format!("The key {key} is used by neither the manifest nor a source file"),
            )
            .at(*file, line_of(text, &format!("\"{key}\"")))
            .docs(LOCALIZATION);
    }
}

/// The keys of the `%key%` references in the manifest.
pub fn references(ctx: &Ctx) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    references_in(ctx.project.manifest(), &mut found);
    found
}

/// The keys of `defined` that neither `references` nor a quoted string of a source file names.
pub fn unused<'a>(
    ctx: &Ctx,
    references: &BTreeSet<String>,
    defined: &BTreeSet<&'a str>,
) -> Vec<&'a str> {
    let sources: String = ctx
        .tree
        .iter()
        .filter(|entry| !entry.link && is_source(&entry.path))
        .filter_map(|entry| ctx.read(&entry.path))
        .collect::<Vec<_>>()
        .join("\n");
    defined
        .iter()
        .copied()
        .filter(|key| !references.contains(*key))
        .filter(|key| {
            !["\"", "'", "`"]
                .iter()
                .any(|quote| sources.contains(&format!("{quote}{key}{quote}")))
        })
        .collect()
}

fn valid_key(key: &str) -> bool {
    key.chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
}

/// Collects the keys of the `%key%` references in the translatable fields of `value`.
fn references_in(value: &Value, found: &mut BTreeSet<String>) {
    let mut add = |text: &Value| {
        let key = text
            .as_str()
            .and_then(|text| text.strip_prefix('%')?.strip_suffix('%'));
        found.extend(
            key.filter(|key| !key.is_empty() && !key.contains('%'))
                .map(str::to_owned),
        );
    };
    match value {
        Value::Object(map) => {
            for (name, item) in map {
                if TRANSLATED.contains(&name.as_str()) {
                    match item {
                        Value::Array(items) => items.iter().for_each(&mut add),
                        item => add(item),
                    }
                }
            }
            for item in map.values() {
                references_in(item, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| references_in(item, found)),
        _ => {}
    }
}

/// Symbolic links, path rules and case collisions in the plugin folder, and the files the
/// manifest references.
pub fn files(ctx: &Ctx, report: &mut Report) {
    let mut by_lowercase: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for entry in &ctx.tree {
        if entry.link {
            report
                .add(
                    Level::Error,
                    "files.symlink",
                    "Symbolic links are not allowed, the registry and winc plugin pack reject them",
                )
                .at(&entry.path, None)
                .docs(LAYOUT);
        }
        if let Some(why) = path_problem(&entry.path) {
            report
                .add(Level::Error, "files.path", format!("The path {why}"))
                .at(&entry.path, None)
                .docs(LAYOUT);
        }
        by_lowercase
            .entry(entry.path.to_lowercase())
            .or_default()
            .push(&entry.path);
    }
    for names in by_lowercase.values().filter(|names| names.len() > 1) {
        report
            .add(
                Level::Error,
                "files.case",
                format!("{} differ only in case, the plugin cannot be installed on a case-insensitive file system", names.join(" and ")),
            )
            .docs(LAYOUT);
    }
    for (kind, path) in referenced(ctx.project.manifest()) {
        let line = ctx.line(&format!("\"{path}\""));
        if let Some(why) = path_problem(&path) {
            report
                .add(Level::Error, "files.path", format!("The path {path} {why}"))
                .at("plugin.json", line)
                .docs(LAYOUT);
            continue;
        }
        if ctx.winc_ran {
            continue;
        }
        let full = ctx.project.folder.join(&path);
        if !fs::symlink_metadata(&full).is_ok_and(|meta| meta.is_file()) {
            report
                .add(
                    Level::Error,
                    "files.missing",
                    format!("{path} is referenced and is not a file"),
                )
                .at("plugin.json", line)
                .docs(LAYOUT);
        } else if kind == Referenced::Snippet {
            snippets(ctx, report, &path);
        } else if kind == Referenced::Icon {
            icon(ctx, report, &path);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Referenced {
    Theme,
    Snippet,
    Icon,
}

/// The files the manifest points to with a path: themes, grammar fragments, snippet files and
/// button icons.
fn referenced(manifest: &Value) -> Vec<(Referenced, String)> {
    let contributes = |key: &str| {
        manifest
            .pointer(&format!("/contributes/{key}"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    let mut found = Vec::new();
    for key in ["themes", "grammarFragments"] {
        found.extend(
            contributes(key)
                .filter_map(|path| text(Some(path)))
                .map(|path| (Referenced::Theme, path)),
        );
    }
    found.extend(
        contributes("snippets")
            .filter_map(|item| text(item.get("path")))
            .map(|path| (Referenced::Snippet, path)),
    );
    found.extend(
        contributes("buttons")
            .filter_map(|item| text(item.get("icon")))
            .filter(|icon| !icon.starts_with("winc:"))
            .map(|icon| (Referenced::Icon, icon)),
    );
    found
}

/// The paths the manifest points to with a path, see [`referenced`].
pub fn referenced_paths(manifest: &Value) -> Vec<String> {
    referenced(manifest)
        .into_iter()
        .map(|(_, path)| path)
        .collect()
}

/// The reason a path breaks the path rules, or `None`.
pub fn path_problem(path: &str) -> Option<&'static str> {
    if path.starts_with('/') {
        return Some("is absolute");
    }
    for segment in path.split('/') {
        let stem = segment
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let reserved = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
            || ["com", "lpt"].iter().any(|prefix| {
                stem.strip_prefix(prefix)
                    .is_some_and(|digit| matches!(digit.as_bytes(), [b'1'..=b'9']))
            });
        if segment == ".." {
            return Some("contains ..");
        } else if segment.is_empty() {
            return Some("has an empty segment");
        } else if segment.ends_with(['.', ' ']) {
            return Some("has a segment that ends with a dot or a space");
        } else if segment
            .chars()
            .any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
        {
            return Some("has a character that Windows does not allow in a file name");
        } else if reserved {
            return Some("uses a reserved Windows name");
        }
    }
    None
}

/// Checks a snippet file: at most 64 KiB, JSON with comments and an object of snippets.
fn snippets(ctx: &Ctx, report: &mut Report, path: &str) {
    let problem = |report: &mut Report, level, message: String| {
        report
            .add(level, "files.snippet", message)
            .at(path, None)
            .docs("contributions/snippets/");
    };
    let Some(text) = ctx.read(path) else {
        problem(
            report,
            Level::Error,
            format!("{path} is over 1 MiB or not UTF-8 text"),
        );
        return;
    };
    if text.len() as u64 > 64 * KIB {
        problem(
            report,
            Level::Error,
            format!("{path} is over 64 KiB, Winc ignores it"),
        );
        return;
    }
    match serde_json::from_str::<Value>(&strip_jsonc(&text)) {
        Ok(Value::Object(snippets)) => {
            for (name, snippet) in snippets {
                if snippet.get("prefix").is_none() || snippet.get("body").is_none() {
                    problem(
                        report,
                        Level::Warning,
                        format!("The snippet {name} needs a prefix and a body, Winc drops it"),
                    );
                }
            }
        }
        Ok(_) => problem(
            report,
            Level::Error,
            format!("{path} must be an object of snippets"),
        ),
        Err(error) => problem(
            report,
            Level::Error,
            format!("{path} is not valid JSON, {error}"),
        ),
    }
}

/// Checks a button icon: an SVG file of at most 16 KiB.
fn icon(ctx: &Ctx, report: &mut Report, path: &str) {
    let problem = if !path.to_ascii_lowercase().ends_with(".svg") {
        Some("must have the extension .svg")
    } else if fs::metadata(ctx.project.folder.join(path)).is_ok_and(|meta| meta.len() > 16 * KIB) {
        Some("is over 16 KiB")
    } else if !ctx.read(path).is_some_and(|text| text.contains("<svg")) {
        Some("is not an SVG in UTF-8 text")
    } else {
        None
    };
    if let Some(problem) = problem {
        report
            .add(
                Level::Error,
                "files.icon",
                format!("The icon {path} {problem}, the button shows its title instead"),
            )
            .at("plugin.json", ctx.line(&format!("\"{path}\"")))
            .docs("code-plugins/packaging/#icons");
    }
}

/// Problem pattern regular expressions that do not compile.
pub fn patterns(ctx: &Ctx, report: &mut Report) {
    if ctx.winc_ran {
        return;
    }
    let mut found = Vec::new();
    expressions(ctx.project.manifest(), &mut found);
    for expression in found {
        if let Err(error) = Regex::new(expression) {
            let reason = error.to_string();
            let reason = reason.lines().last().unwrap_or_default();
            let reason = reason.strip_prefix("error: ").unwrap_or(reason);
            report
                .add(
                    Level::Error,
                    "patterns.regex",
                    format!("A problem pattern does not compile, {reason}"),
                )
                .at(
                    "plugin.json",
                    serde_json::to_string(expression)
                        .ok()
                        .and_then(|quoted| ctx.line(&quoted)),
                )
                .docs("contributions/problem-patterns/");
        }
    }
}

/// Collects the `regexp` texts of every pattern object in `value`.
fn expressions<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::Object(map) => {
            found.extend(map.get("regexp").and_then(Value::as_str));
            map.values().for_each(|item| expressions(item, found));
        }
        Value::Array(items) => items.iter().for_each(|item| expressions(item, found)),
        _ => {}
    }
}

/// The process of a code plugin: the file `main.command` runs and the dependencies of a process
/// that runs from source.
pub fn code(ctx: &Ctx, report: &mut Report) {
    let project = ctx.project;
    if project.kind() != Kind::Code {
        return;
    }
    let folder = &project.folder;
    let words = match project.main_command() {
        Ok(words) => words,
        Err(error) => {
            let prefix = format!("{}: ", folder.join("plugin.json").display());
            report
                .add(
                    Level::Error,
                    "code.main-command",
                    error.strip_prefix(&prefix).unwrap_or(&error),
                )
                .at("plugin.json", ctx.line("\"main\""))
                .docs("code-plugins/manifest/");
            return;
        }
    };
    let target = words
        .iter()
        .map(Path::new)
        .find(|word| word.starts_with(folder));
    let built = target.is_some_and(|target| target.starts_with(folder.join(".winc-bin")));
    if let Some(target) = target.filter(|target| !target.is_file()) {
        let shown = target.strip_prefix(folder).unwrap_or(target).display();
        if built {
            report
                .add(
                    Level::Note,
                    "code.program-missing",
                    format!("{shown} is not built yet, run wp build to build it"),
                )
                .at("plugin.json", ctx.line("\"main\""))
                .docs("code-plugins/packaging/#prebuilt-programs");
        } else if !ctx.winc_ran {
            report
                .add(
                    Level::Error,
                    "code.main-missing",
                    format!("main.command runs {shown} and it does not exist"),
                )
                .at("plugin.json", ctx.line("\"main\""))
                .docs("code-plugins/manifest/");
        }
    }
    if built {
        return;
    }
    let node_dependencies = ctx
        .read("package.json")
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|package| {
            package
                .get("dependencies")?
                .as_object()
                .map(|map| !map.is_empty())
        })
        .unwrap_or(false);
    if node_dependencies {
        let modules = folder.join("node_modules");
        let problem = if !modules.is_dir() {
            Some("there is no node_modules folder")
        } else if ignored(folder, "node_modules") {
            Some("node_modules is ignored by git")
        } else {
            None
        };
        if let Some(problem) = problem {
            report
                .add(
                    Level::Warning,
                    "code.node-dependencies",
                    format!("package.json lists dependencies and {problem}, so a user who installs the plugin cannot run it. Bundle the dependencies into the plugin or commit node_modules"),
                )
                .at("package.json", None)
                .docs(PACKAGING);
        }
    }
    let python_dependencies = ctx.read("requirements.txt").is_some_and(|text| {
        text.lines()
            .map(str::trim)
            .any(|line| !line.is_empty() && !line.starts_with(['#', '-']))
    }) || ctx
        .read("pyproject.toml")
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| {
            table
                .get("project")?
                .get("dependencies")?
                .as_array()
                .map(|list| !list.is_empty())
        })
        .unwrap_or(false);
    if python_dependencies && !PYTHON_VENDORS.iter().any(|name| folder.join(name).is_dir()) {
        report
            .add(
                Level::Warning,
                "code.python-dependencies",
                "The plugin lists Python dependencies and ships none of them, so a user who installs the plugin cannot run it. Vendor the packages into the plugin folder",
            )
            .docs(PACKAGING);
    }
}

/// Whether git ignores `name` in `folder`.
pub fn ignored(folder: &Path, name: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["check-ignore", "-q", name])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
