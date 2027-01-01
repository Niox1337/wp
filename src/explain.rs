//! `wp explain`: tells offline what a manifest field, permission, `wp check` code, protocol
//! error code or enumerated value means.

use std::collections::BTreeSet;
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;

use crate::args::{self, Spec};
use crate::check::{DOCS, codes::CODES};
use crate::lang::{t, tf};
use crate::style;

/// The documentation map and reference pages, written by `scripts/docs.py`.
const REFERENCE: &str = include_str!("../templates/docs.md");

/// The permissions and protocol error codes as kind, term, page and text, tab separated.
const EXPLAINED: &str = include_str!("../templates/explain.tsv");

pub const SPEC: Spec = Spec {
    usage: "wp explain TERM",
    positionals: 1,
    flags: &[],
    help,
};

fn help() -> String {
    args::help(
        "wp explain",
        t!(
            "say what a term of the plugin docs means, offline",
            "离线解释插件文档中的术语"
        ),
        SPEC.usage,
        &[(
            t!("What it does", "功能"),
            t!(
                "Prints what TERM means with the address of its docs page. TERM is a field of plugin.json such as\n\
                 languageServers, a permission such as process-args or file-all, a code that wp check reports such\n\
                 as registry.id, a protocol error code such as -32602, or a value such as replaceSelection.\n\
                 \n\
                 An unknown term exits with 1 and names the closest matches.",
                "输出 TERM 的含义和它的文档页面地址。TERM 可以是 plugin.json 的字段（如 languageServers），\n\
                 权限（如 process-args 或 file-all），wp check 报告的代码（如 registry.id），协议错误代码\n\
                 （如 -32602），或某个取值（如 replaceSelection）。\n\
                 \n\
                 未知的术语会以退出码 1 结束，并列出最接近的几个。"
            ),
        )],
    )
}

/// Whether `id` names a built-in language of Winc.
pub fn built_in_language(id: &str) -> bool {
    REFERENCE
        .split_once("### Built-in language identifiers")
        .and_then(|(_, rest)| rest.split("```").nth(1))
        .is_some_and(|list| list.split_whitespace().skip(1).any(|known| known == id))
}

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\]\((https?://[^)]+)\)").expect("valid pattern"));

static MARKDOWN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)|`").expect("valid pattern"));

/// A row of a table in the reference pages.
struct Row {
    cells: Vec<String>,
    header: Vec<String>,
    /// The page the table is from.
    page: String,
}

/// What a term means.
struct Found {
    kind: String,
    text: String,
    docs: String,
}

/// Every row of the tables in the reference pages.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    let mut page = String::new();
    let mut header = Vec::new();
    let mut last = Vec::new();
    for line in REFERENCE.lines() {
        if let Some(address) = line.strip_prefix("From ") {
            page = address.to_owned();
        }
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().to_owned())
            .collect();
        if cells
            .iter()
            .all(|cell| cell.chars().all(|c| "-: ".contains(c)))
        {
            header = last.clone();
            continue;
        }
        last.clone_from(&cells);
        rows.push(Row {
            cells,
            header: header.clone(),
            page: page.clone(),
        });
    }
    rows
}

/// The texts between backticks in `cell`.
fn tokens(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

/// `cell` without Markdown links and backticks.
fn plain(cell: &str) -> String {
    MARKDOWN.replace_all(cell, "$1").into_owned()
}

/// Whether `term` is one of `names`, ignoring case.
fn is_one(term: &str, names: &[&str]) -> bool {
    names.iter().any(|name| name.eq_ignore_ascii_case(term))
}

/// Everything that explains `term`.
fn find(term: &str) -> Vec<Found> {
    let mut found = Vec::new();
    let address = |page: &str| format!("{DOCS}{page}");
    for line in EXPLAINED.lines() {
        let [kind, name, page, text] = line.splitn(4, '\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        if name.eq_ignore_ascii_case(term) {
            found.push(Found {
                kind: kind.to_owned(),
                text: text.to_owned(),
                docs: address(page),
            });
        }
    }
    for (_, page, text) in CODES.iter().filter(|row| row.0.eq_ignore_ascii_case(term)) {
        found.push(Found {
            kind: "wp check code".to_owned(),
            text: (*text).to_owned(),
            docs: address(page),
        });
    }
    for row in rows() {
        let field = is_one(term, &tokens(&row.cells[0]));
        let value = row.header.get(1).is_some_and(|name| name == "Values")
            && row
                .cells
                .get(1)
                .is_some_and(|cell| is_one(term, &tokens(cell)));
        if !field && !value {
            continue;
        }
        let text: Vec<String> = row
            .header
            .iter()
            .zip(&row.cells)
            .map(|(name, cell)| format!("{name}: {}", plain(cell)))
            .collect();
        let link = row.cells.iter().find_map(|cell| LINK.captures(cell));
        found.push(Found {
            kind: if field {
                "manifest field"
            } else {
                "enumerated value"
            }
            .to_owned(),
            text: text.join("\n"),
            docs: link.map_or(row.page.clone(), |captures| captures[1].to_owned()),
        });
    }
    found
}

/// Every term `find` knows.
fn names() -> BTreeSet<String> {
    let explained = EXPLAINED.lines().filter_map(|line| line.split('\t').nth(1));
    let mut names: BTreeSet<String> = explained
        .chain(CODES.iter().map(|row| row.0))
        .map(str::to_owned)
        .collect();
    for row in rows() {
        let values = row.header.get(1).is_some_and(|name| name == "Values");
        let cells = row.cells.iter().take(if values { 2 } else { 1 });
        names.extend(cells.flat_map(|cell| tokens(cell)).map(str::to_owned));
    }
    names
}

/// The number of single character changes that turn `a` into `b`.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(x != *y));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// Up to five terms that contain `term` or are a few changes away from it, nearest first.
fn closest(term: &str) -> Vec<String> {
    let term = term.to_lowercase();
    let mut near: Vec<(usize, String)> = names()
        .into_iter()
        .map(|name| {
            let lower = name.to_lowercase();
            let apart = if lower.contains(&term) {
                0
            } else {
                distance(&term, &lower)
            };
            (apart, name)
        })
        .filter(|(apart, _)| *apart <= (term.len() / 3).max(2))
        .collect();
    near.sort_by_key(|(apart, _)| *apart);
    near.into_iter().take(5).map(|(_, name)| name).collect()
}

/// Runs `wp explain`. `args` are the arguments after `explain`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let Some(term) = args.positionals.first() else {
        return args.fail(t!(
            "name a term to explain, for example registry.id or languageServers",
            "请给出要解释的术语，例如 registry.id 或 languageServers"
        ));
    };
    let term = term.trim_matches(['`', '"']);
    let found = find(term);
    if found.is_empty() {
        let near = closest(term);
        let hint = if near.is_empty() {
            String::new()
        } else {
            tf!(", the closest are {}", "，最接近的有 {}", near.join(", "))
        };
        return args.fail(&tf!(
            "nothing explains {term}{hint}",
            "没有关于 {term} 的解释{hint}"
        ));
    }
    if args.flag("json") {
        let matches: Vec<_> = found
            .iter()
            .map(|item| json!({ "kind": item.kind, "text": item.text, "docs": item.docs }))
            .collect();
        println!("{}", json!({ "term": term, "matches": matches }));
        return ExitCode::SUCCESS;
    }
    for item in found {
        let kind = match item.kind.as_str() {
            "wp check code" => t!("wp check code", "wp check 的检查代码"),
            "manifest field" => t!("manifest field", "清单字段"),
            "enumerated value" => t!("enumerated value", "枚举值"),
            "permission" => t!("permission", "权限"),
            "protocol error code" => t!("protocol error code", "协议错误代码"),
            other => other,
        };
        style::section(term, kind);
        for line in item.text.lines() {
            println!("  {line}");
        }
        println!("  {}", style::dim(&item.docs));
    }
    println!();
    ExitCode::SUCCESS
}
