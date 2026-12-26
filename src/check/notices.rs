//! The checks of the license text, vendored code and what the README says about programs and
//! platforms.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value;

use super::rules::{PYTHON_VENDORS, ignored};
use super::{Ctx, Level, Report, needed_programs, walk};
use crate::lang::{t, tf};

const PUBLISH: &str = "usage/publish/#checks-before-publishing";
const README: &str = "usage/publish/#documentation-files";

/// The licenses recognised by their text: the SPDX id, phrases the text has and phrases it
/// lacks. Phrases are lowercase with single spaces.
const LICENSES: &[(&str, &[&str], &[&str])] = &[
    (
        "MIT",
        &["permission is hereby granted, free of charge"],
        &[],
    ),
    ("Apache-2.0", &["apache license version 2.0"], &[]),
    (
        "GPL-3.0",
        &["gnu general public license version 3, 29 june 2007"],
        &[],
    ),
    ("MPL-2.0", &["mozilla public license version 2.0"], &[]),
    (
        "BSD-2-Clause",
        &["redistribution and use in source and binary forms"],
        &["neither the name"],
    ),
    (
        "BSD-3-Clause",
        &[
            "redistribution and use in source and binary forms",
            "neither the name",
        ],
        &[],
    ),
    (
        "ISC",
        &[
            "permission to use, copy, modify, and/or distribute this software for any purpose with or without fee",
        ],
        &[],
    ),
];

/// Files that are copied into plugins as they are.
const KNOWN_FILES: &[&str] = &[
    "cJSON.c",
    "sqlite3.c",
    "miniz.c",
    "stb_image.h",
    "stb_truetype.h",
];

/// The platforms a manifest can name.
const PLATFORMS: usize = 3;

pub fn run(ctx: &Ctx, report: &mut Report) {
    license(ctx, report);
    vendored(ctx, report);
    readme(ctx, report);
}

/// The SPDX id of a license in an expression, lowercase and without `-only`, `-or-later`
/// and `+`.
fn canonical(word: &str) -> String {
    let word = word.to_ascii_lowercase();
    let word = word.trim_end_matches('+');
    let word = word.strip_suffix("-only").unwrap_or(word);
    word.strip_suffix("-or-later").unwrap_or(word).to_owned()
}

/// The SPDX ids of the licenses whose text `text` holds.
pub fn recognised(text: &str) -> Vec<&'static str> {
    let text = text
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    LICENSES
        .iter()
        .filter(|(_, has, lacks)| {
            has.iter().all(|phrase| text.contains(phrase))
                && !lacks.iter().any(|phrase| text.contains(phrase))
        })
        .map(|(name, ..)| *name)
        .collect()
}

/// Checks that `LICENSE` holds the text of a license the manifest names. Expressions with a
/// license that is not recognised are not checked.
fn license(ctx: &Ctx, report: &mut Report) {
    let Some(expression) = ctx
        .project
        .manifest()
        .get("license")
        .and_then(Value::as_str)
    else {
        return;
    };
    let Some(text) = ctx.read("LICENSE") else {
        return;
    };
    let ids: Vec<String> = expression
        .replace(['(', ')'], " ")
        .split_whitespace()
        .filter(|word| !matches!(word.to_ascii_lowercase().as_str(), "and" | "or"))
        .map(canonical)
        .collect();
    let known = |id: &String| LICENSES.iter().any(|(name, ..)| name.to_lowercase() == *id);
    if ids.is_empty() || !ids.iter().all(known) {
        return;
    }
    let found = recognised(&text);
    if found.iter().any(|name| ids.contains(&name.to_lowercase())) {
        return;
    }
    let message = if found.is_empty() {
        tf!(
            "LICENSE does not hold the text of {expression}, the license plugin.json names",
            "LICENSE 不是 {expression} 的许可证文本，而 plugin.json 声明的是这个许可证"
        )
    } else {
        tf!(
            "LICENSE holds the text of {} and plugin.json names {expression}",
            "LICENSE 是 {} 的许可证文本，而 plugin.json 声明的是 {expression}",
            found.join(t!(" and ", " 和 "))
        )
    };
    report
        .add(Level::Warning, "license.text", message)
        .at("LICENSE", None)
        .docs(PUBLISH);
}

/// Whether `name` is the name of a license file.
fn is_license(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["license", "licence", "copying"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// The folder and the file name of `path`.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// Checks that vendored folders and known single files that ship have a license file or are
/// named in the README.
fn vendored(ctx: &Ctx, report: &mut Report) {
    let readme = ctx.read("README.md").unwrap_or_default().to_lowercase();
    let folder = &ctx.project.folder;
    let mut bare: Vec<String> = Vec::new();
    for name in PYTHON_VENDORS.iter().chain(&["node_modules"]) {
        let path = folder.join(name);
        if !path.is_dir() || ignored(folder, name) || readme.contains(name) {
            continue;
        }
        let mut files = Vec::new();
        walk(&path, name, &mut files);
        if !files.iter().any(|file| is_license(split(&file.path).1)) {
            bare.push(name.to_string());
        }
    }
    for entry in &ctx.tree {
        let (dir, name) = split(&entry.path);
        if !KNOWN_FILES.contains(&name) {
            continue;
        }
        let stem = name.split('.').next().unwrap_or_default();
        let named = readme.contains(&name.to_lowercase()) || readme.contains(&stem.to_lowercase());
        let licensed = ctx.tree.iter().any(|other| {
            let (other_dir, other_name) = split(&other.path);
            other_dir == dir && is_license(other_name)
        });
        if !named && !licensed {
            bare.push(entry.path.clone());
        }
    }
    for path in bare {
        report
            .add(
                Level::Warning,
                "license.vendored",
                tf!(
                    "{path} is third-party code that ships with the plugin, with no license file in or beside it and no mention in README.md. Licenses of copied code ask for their notice to stay with it",
                    "{path} 是随插件分发的第三方代码，它里面或旁边没有许可证文件，README.md 里也没有提到它。被复制代码的许可证要求保留其声明"
                ),
            )
            .at(path, None)
            .docs(PUBLISH);
    }
}

/// Checks that the README names every program the plugin needs and the platforms the
/// manifest limits the plugin to.
fn readme(ctx: &Ctx, report: &mut Report) {
    let Some(text) = ctx.read("README.md") else {
        return;
    };
    for program in needed_programs(ctx.project)
        .iter()
        .filter(|program| !program.contains("<plugin folder>"))
    {
        let named = Regex::new(&format!(
            r"(?i)(?:^|[^A-Za-z0-9_]){}(?:$|[^A-Za-z0-9_])",
            regex::escape(program)
        ))
        .expect("valid pattern");
        if !named.is_match(&text) {
            report
                .add(
                    Level::Warning,
                    "readme.program",
                    tf!(
                        "README.md does not name {program}, which plugin.json starts, so users do not learn what to install",
                        "README.md 没有提到 plugin.json 启动的 {program}，用户就不知道要安装什么"
                    ),
                )
                .at("README.md", None)
                .docs(README);
        }
    }
    let manifest = ctx.project.manifest();
    let mut limited = BTreeSet::new();
    for list in [
        manifest.get("platforms"),
        manifest.pointer("/main/platforms"),
    ] {
        let names: Vec<&str> = list
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if names.len() < PLATFORMS {
            limited.extend(names);
        }
    }
    let text = text.to_lowercase();
    let missing: Vec<&str> = limited
        .into_iter()
        .filter(|name| !text.contains(name))
        .collect();
    if !missing.is_empty() {
        report
            .add(
                Level::Warning,
                "readme.platform",
                tf!(
                    "plugin.json limits the plugin to some platforms and README.md does not name {}",
                    "plugin.json 把插件限制在部分平台上，而 README.md 没有提到 {}",
                    missing.join(t!(" and ", " 和 "))
                ),
            )
            .at("README.md", None)
            .docs(README);
    }
}
