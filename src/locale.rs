//! `wp locale`: lists the languages of a plugin and adds, fills, prunes, exports and imports
//! them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::check::rules::{LOCALE_TAG, references, unused};
use crate::check::{Ctx, context};
use crate::lang::{t, tf};
use crate::project::{Project, strip_jsonc};
use crate::steps::Steps;
use crate::{edit, style};

/// The language every other one is compared with.
const BASE: &str = "en-US";

pub const SPEC: Spec = Spec {
    usage: "wp locale [FOLDER] [--add TAG | --sync [--prune] | --export FILE.csv | --import FILE.csv]",
    positionals: 1,
    flags: &[
        ("add", true),
        ("sync", false),
        ("prune", false),
        ("export", true),
        ("import", true),
    ],
    help,
};

fn help() -> String {
    args::help(
        "wp locale",
        t!(
            "list, add, fill, prune, export and import the languages of a plugin",
            "列出、添加、补全、清理、导出和导入插件的语言"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Without a flag, lists the languages in locales/ with the keys each one lacks compared with\n\
                     en-US.json and the keys that neither the manifest nor a source file uses.",
                    "不带选项时，列出 locales/ 中的语言，以及每种语言相比 en-US.json 缺少的键，\n\
                     和清单与源文件都没有用到的键。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--add TAG        Create locales/TAG.json with every key of en-US.json and its English text.\n\
                     \x20                 Fails when the file exists\n\
                     --sync           Add the missing keys to every language with their English text and report\n\
                     \x20                 the unused keys\n\
                     --prune          Remove the unused keys from every language after asking\n\
                     --export FILE    Write a CSV file with a row for each key of en-US.json and a column for\n\
                     \x20                 en-US and every other language\n\
                     --import FILE    Write the cells of such a file back. Only languages and keys that exist\n\
                     \x20                 are written and the rest is reported. An empty cell changes nothing",
                    "--add TAG        创建 locales/TAG.json，包含 en-US.json 的每个键和对应的英文文本。\n\
                     \x20                文件已存在时会失败\n\
                     --sync           把缺少的键连同英文文本加到每种语言里，并报告未使用的键\n\
                     --prune          在询问后从每种语言里删除未使用的键\n\
                     --export FILE    写出一个 CSV 文件，en-US.json 的每个键占一行，en-US 和其他每种\n\
                     \x20                语言各占一列\n\
                     --import FILE    把这种文件里的单元格写回去。只写入已有的语言和键，其余的会报告出来。\n\
                     \x20                空单元格不会改动任何内容"
                ),
            ),
        ],
    )
}

/// A locale file.
struct Language {
    tag: String,
    path: String,
    text: String,
    entries: BTreeMap<String, String>,
}

/// What a mode prints: a section and its lines, or the JSON object.
struct Output {
    title: &'static str,
    note: &'static str,
    lines: Vec<String>,
    json: Value,
}

/// Runs `wp locale`. `args` are the arguments after `locale`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let project = match Project::open(args.positionals.first().map(Path::new)) {
        Ok(project) => project,
        Err(error) => return args.fail(&error),
    };
    match work(&args, &project) {
        Ok(output) if args.flag("json") => {
            println!("{}", output.json);
            ExitCode::SUCCESS
        }
        Ok(output) => {
            style::section(output.title, output.note);
            for line in output.lines {
                println!("  {line}");
            }
            println!();
            ExitCode::SUCCESS
        }
        Err(error) => args.fail(&error),
    }
}

fn work(args: &Args, project: &Project) -> Result<Output, String> {
    let modes = [
        args.value("add").is_some(),
        args.flag("sync") || args.flag("prune"),
        args.value("export").is_some(),
        args.value("import").is_some(),
    ];
    if modes.iter().filter(|mode| **mode).count() > 1 {
        return Err(t!(
            "give only one of --add, --sync or --prune, --export and --import",
            "--add、--sync（或 --prune）、--export 和 --import 只能用其中一个"
        )
        .to_owned());
    }
    if let Some(tag) = args.value("add") {
        return add(project, tag);
    }
    let ctx = context(project, false);
    let languages = load(&ctx)?;
    let unused = unused_keys(&ctx, &languages);
    if args.flag("sync") || args.flag("prune") {
        sync(args, project, languages, &unused)
    } else if let Some(file) = args.value("export") {
        export(&languages, file)
    } else if let Some(file) = args.value("import") {
        import(project, languages, file)
    } else {
        Ok(list(project, &languages, &unused))
    }
}

/// The locale files of the plugin, sorted by language. Fails when `en-US.json` is missing.
fn load(ctx: &Ctx) -> Result<Vec<Language>, String> {
    let mut languages = Vec::new();
    for entry in ctx.tree.iter().filter(|entry| !entry.link) {
        let Some(tag) = entry
            .path
            .strip_prefix("locales/")
            .and_then(|name| name.strip_suffix(".json"))
            .filter(|tag| !tag.contains('/'))
        else {
            continue;
        };
        let text = fs::read_to_string(ctx.project.folder.join(&entry.path))
            .map_err(|error| format!("{}: {error}", entry.path))?;
        let value: Value = serde_json::from_str(&strip_jsonc(&text))
            .map_err(|error| format!("{}: {error}", entry.path))?;
        let entries = value
            .as_object()
            .and_then(|map| {
                map.iter()
                    .map(|(key, text)| Some((key.clone(), text.as_str()?.to_owned())))
                    .collect()
            })
            .ok_or_else(|| {
                tf!(
                    "{}: the file must be an object of text",
                    "{}：文件必须是由文本组成的对象",
                    entry.path
                )
            })?;
        languages.push(Language {
            tag: tag.to_owned(),
            path: entry.path.clone(),
            text,
            entries,
        });
    }
    if !languages.iter().any(|language| language.tag == BASE) {
        return Err(tf!(
            "locales/{BASE}.json does not exist",
            "locales/{BASE}.json 不存在"
        ));
    }
    Ok(languages)
}

/// The keys of every language that neither the manifest nor a source file uses.
fn unused_keys(ctx: &Ctx, languages: &[Language]) -> BTreeSet<String> {
    let defined: BTreeSet<&str> = languages
        .iter()
        .flat_map(|language| language.entries.keys().map(String::as_str))
        .collect();
    unused(ctx, &references(ctx), &defined)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn base(languages: &[Language]) -> &Language {
    languages
        .iter()
        .find(|language| language.tag == BASE)
        .expect("load checks for the base language")
}

/// The keys of the base language that `language` lacks.
fn missing<'a>(language: &Language, languages: &'a [Language]) -> Vec<&'a str> {
    base(languages)
        .entries
        .keys()
        .filter(|key| !language.entries.contains_key(*key))
        .map(String::as_str)
        .collect()
}

/// The keys of `language` in `unused`.
fn unused_in<'a>(language: &'a Language, unused: &BTreeSet<String>) -> Vec<&'a str> {
    language
        .entries
        .keys()
        .filter(|key| unused.contains(*key))
        .map(String::as_str)
        .collect()
}

/// `count` with its noun: the English noun with a plural ending, or the Chinese unit.
fn counted(count: usize, noun: &str, unit: &str) -> String {
    let number = style::accent(&count.to_string());
    let plural = if count == 1 { "" } else { "s" };
    t!(
        format!("{number} {noun}{plural}"),
        format!("{number} {unit}")
    )
}

fn list(project: &Project, languages: &[Language], unused: &BTreeSet<String>) -> Output {
    let mut lines = Vec::new();
    let mut found = Vec::new();
    for language in languages {
        let missing = missing(language, languages);
        let unused = unused_in(language, unused);
        let mut line = format!(
            "{}  {}",
            style::bold(&language.tag),
            counted(language.entries.len(), "key", "个键")
        );
        if !missing.is_empty() {
            line.push_str(&tf!(
                "  {} missing",
                "  缺少 {}",
                style::accent(&missing.len().to_string())
            ));
        }
        if !unused.is_empty() {
            line.push_str(&tf!(
                "  {} unused",
                "  未使用 {}",
                style::accent(&unused.len().to_string())
            ));
        }
        lines.push(line);
        for (what, keys) in [
            (t!("missing", "缺少"), &missing),
            (t!("unused", "未使用"), &unused),
        ] {
            if !keys.is_empty() {
                lines.push(style::dim(&format!(
                    "  {what}{}{}",
                    t!(": ", "："),
                    keys.join(", ")
                )));
            }
        }
        found.push(json!({
            "tag": language.tag,
            "keys": language.entries.len(),
            "missing": missing,
            "unused": unused,
        }));
    }
    Output {
        title: t!("Languages", "语言"),
        note: t!(
            "Compared with en-US.json. Unused keys are used by neither the manifest nor a source file.",
            "与 en-US.json 比较。未使用的键既没有被清单用到，也没有被源文件用到。"
        ),
        lines,
        json: json!({ "plugin": project.id(), "languages": found }),
    }
}

fn add(project: &Project, tag: &str) -> Result<Output, String> {
    if !LOCALE_TAG.is_match(tag) {
        return Err(tf!(
            "{tag} is not a language tag such as zh-CN",
            "{tag} 不是语言标签，例如 zh-CN"
        ));
    }
    let folder = project.folder.join("locales");
    let path = folder.join(format!("{tag}.json"));
    if path.exists() {
        return Err(tf!(
            "locales/{tag}.json already exists",
            "locales/{tag}.json 已存在"
        ));
    }
    let source = folder.join(format!("{BASE}.json"));
    let text =
        fs::read_to_string(&source).map_err(|error| format!("{}: {error}", source.display()))?;
    fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Output {
        title: t!("Added", "已添加"),
        note: "",
        lines: vec![tf!(
            "locales/{tag}.json with the keys and the English text of {BASE}.json",
            "locales/{tag}.json，包含 {BASE}.json 的键和英文文本"
        )],
        json: json!({ "added": format!("locales/{tag}.json") }),
    })
}

fn sync(
    args: &Args,
    project: &Project,
    languages: Vec<Language>,
    unused: &BTreeSet<String>,
) -> Result<Output, String> {
    let prune = args.flag("prune");
    let removals: Vec<(&Language, Vec<&str>)> = languages
        .iter()
        .map(|language| (language, unused_in(language, unused)))
        .filter(|(_, keys)| prune && !keys.is_empty())
        .collect();
    if !removals.is_empty() {
        let steps = Steps::new(args);
        steps.section(
            t!("Unused keys", "未使用的键"),
            t!(
                "Used by neither the manifest nor a source file, they would be removed.",
                "清单和源文件都没有用到它们，它们会被删除。"
            ),
        );
        for (language, keys) in &removals {
            steps.say(&format!(
                "  {}  {}",
                style::bold(&language.tag),
                keys.join(", ")
            ));
        }
        if !steps.ask(t!("Remove them?", "删除它们吗？"))? {
            return Err(t!(
                "you declined to remove the unused keys",
                "你拒绝了删除未使用的键"
            )
            .to_owned());
        }
    }
    let base = base(&languages);
    let mut lines = Vec::new();
    let mut done = Vec::new();
    for language in &languages {
        let stale = if prune {
            unused_in(language, unused)
        } else {
            Vec::new()
        };
        let added: Vec<&str> = if args.flag("sync") {
            missing(language, &languages)
                .into_iter()
                .filter(|key| !stale.contains(key) && !(prune && unused.contains(*key)))
                .collect()
        } else {
            Vec::new()
        };
        let left = if prune {
            Vec::new()
        } else {
            unused_in(language, unused)
        };
        let mut text = language.text.clone();
        for key in &stale {
            text = edit::remove(&text, &[key])
                .map_err(|error| format!("{}: {error}", language.path))?;
        }
        for key in &added {
            let english = Value::from(base.entries[*key].as_str());
            text = edit::set(&text, &[key], &english)
                .map_err(|error| format!("{}: {error}", language.path))?;
        }
        if text != language.text {
            let path = project.folder.join(&language.path);
            fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
        }
        let mut parts = Vec::new();
        if args.flag("sync") {
            parts.push(tf!(
                "added {}",
                "添加了 {}",
                counted(added.len(), "key", "个键")
            ));
        }
        if prune {
            parts.push(tf!(
                "removed {}",
                "删除了 {}",
                counted(stale.len(), "key", "个键")
            ));
        } else if !left.is_empty() {
            parts.push(tf!(
                "{} unused and kept: {}",
                "{} 个未使用的键已保留：{}",
                left.len(),
                left.join(", ")
            ));
        }
        let line = format!(
            "{}  {}",
            style::bold(&language.tag),
            parts.join(t!(", ", "，"))
        );
        lines.push(line);
        done.push(json!({ "tag": language.tag, "added": added, "removed": stale, "unused": left }));
    }
    Ok(Output {
        title: t!("Synced", "已同步"),
        note: "",
        lines,
        json: json!({ "plugin": project.id(), "languages": done }),
    })
}

/// The cells of a row as CSV text.
fn csv_row(cells: &[&str]) -> String {
    let quoted: Vec<String> = cells
        .iter()
        .map(|cell| {
            if cell.contains([',', '"', '\n', '\r']) {
                format!("\"{}\"", cell.replace('"', "\"\""))
            } else {
                (*cell).to_owned()
            }
        })
        .collect();
    format!("{}\n", quoted.join(","))
}

/// The rows of CSV text. Fields in quotes can hold commas, quotes and line breaks.
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            ('"', true) => quoted = false,
            ('"', false) if cell.is_empty() => quoted = true,
            (',', false) => row.push(std::mem::take(&mut cell)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|row| row.iter().any(|cell| !cell.is_empty()));
    rows
}

fn export(languages: &[Language], file: &str) -> Result<Output, String> {
    let others: Vec<&Language> = languages
        .iter()
        .filter(|language| language.tag != BASE)
        .collect();
    let mut header = vec!["key", BASE];
    header.extend(others.iter().map(|language| language.tag.as_str()));
    let mut text = csv_row(&header);
    let base = base(languages);
    for (key, english) in &base.entries {
        let mut row = vec![key.as_str(), english.as_str()];
        row.extend(
            others
                .iter()
                .map(|language| language.entries.get(key).map_or("", String::as_str)),
        );
        text.push_str(&csv_row(&row));
    }
    fs::write(file, text).map_err(|error| format!("{file}: {error}"))?;
    Ok(Output {
        title: t!("Exported", "已导出"),
        note: "",
        lines: vec![tf!(
            "{} in {} to {file}",
            "{1}共 {0}，写入 {file}",
            counted(base.entries.len(), "key", "个键"),
            counted(languages.len(), "language", "种语言")
        )],
        json: json!({ "file": file, "keys": base.entries.len(), "languages": languages.len() }),
    })
}

fn import(project: &Project, languages: Vec<Language>, file: &str) -> Result<Output, String> {
    let text = fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))?;
    let rows = csv_rows(&text);
    let header = rows.first().filter(|row| row[0] == "key");
    let header = header.ok_or_else(|| {
        tf!(
            "{file}: the first column must be named key",
            "{file}：第一列必须命名为 key"
        )
    })?;
    let mut lines = Vec::new();
    let mut changed = Vec::new();
    let mut skipped_languages = Vec::new();
    let mut skipped_keys = Vec::new();
    for (column, tag) in header.iter().enumerate().skip(1) {
        let Some(language) = languages.iter().find(|language| &language.tag == tag) else {
            skipped_languages.push(tag.as_str());
            continue;
        };
        let mut text = language.text.clone();
        let mut written = Vec::new();
        for row in &rows[1..] {
            let Some(cell) = row.get(column).filter(|cell| !cell.is_empty()) else {
                continue;
            };
            match language.entries.get(&row[0]) {
                None => skipped_keys.push(json!({ "language": tag, "key": row[0] })),
                Some(current) if current != cell => {
                    text = edit::set(&text, &[&row[0]], &Value::from(cell.as_str()))
                        .map_err(|error| format!("{}: {error}", language.path))?;
                    written.push(row[0].as_str());
                }
                Some(_) => {}
            }
        }
        if !written.is_empty() {
            let path = project.folder.join(&language.path);
            fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
        }
        lines.push(tf!(
            "{}  changed {}",
            "{}  修改了 {}",
            style::bold(tag),
            counted(written.len(), "key", "个键")
        ));
        changed.push(json!({ "tag": tag, "changed": written }));
    }
    for tag in &skipped_languages {
        lines.push(style::dim(&tf!(
            "ignored the column {tag}, there is no locales/{tag}.json",
            "忽略列 {tag}，不存在 locales/{tag}.json"
        )));
    }
    for skipped in &skipped_keys {
        lines.push(style::dim(&tf!(
            "ignored {} in {}, the file does not have the key",
            "忽略 {1} 中的 {0}，该文件没有这个键",
            skipped["key"].as_str().unwrap_or_default(),
            skipped["language"].as_str().unwrap_or_default()
        )));
    }
    Ok(Output {
        title: t!("Imported", "已导入"),
        note: "",
        lines,
        json: json!({
            "languages": changed,
            "ignoredLanguages": skipped_languages,
            "ignoredKeys": skipped_keys,
        }),
    })
}
