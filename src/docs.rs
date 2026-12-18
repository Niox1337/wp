//! `wp docs`: searches the plugin docs offline and prints one page as text.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::process::ExitCode;

use serde_json::json;
use zip::ZipArchive;

use crate::args::{self, Spec};
use crate::check::DOCS;
use crate::lang::{t, tf};
use crate::style;

/// Every English docs page as Markdown, written by `scripts/docs.py`.
const ARCHIVE: &[u8] = include_bytes!("../templates/docs.zip");

/// The most pages a search prints.
const MOST_PAGES: usize = 8;

/// The most matching lines printed for a page.
const MOST_LINES: usize = 3;

/// The most characters of a matching line.
const LINE_WIDTH: usize = 120;

pub const SPEC: Spec = Spec {
    usage: "wp docs QUERY | wp docs --page PAGE",
    positionals: usize::MAX,
    flags: &[("page", true)],
    help,
};

fn help() -> String {
    args::help(
        "wp docs",
        t!(
            "search the plugin docs offline or print one page",
            "离线搜索插件文档，或输出一页"
        ),
        SPEC.usage,
        &[
            (
                t!("Search", "搜索"),
                t!(
                    "Prints the pages that match the words of QUERY, best first, at most 8, each with its address\n\
                     and its best matching lines. A word in a title or a heading counts more than one in the text.\n\
                     The exit code is 1 when no page matches.",
                    "输出与 QUERY 中的词匹配的页面，最匹配的在前，最多 8 个，每个页面附带它的地址和\n\
                     最匹配的几行。出现在标题或小标题中的词比出现在正文中的词权重更高。\n\
                     没有页面匹配时退出码为 1。"
                ),
            ),
            (
                t!("Page", "页面"),
                t!(
                    "--page PAGE  Print one page as text, for example manifest/permissions",
                    "--page PAGE  以文本输出一个页面，例如 manifest/permissions"
                ),
            ),
        ],
    )
}

/// A docs page.
struct Page {
    /// The path below the docs address without a trailing slash, for example `manifest/permissions`.
    name: String,
    title: String,
    body: String,
}

impl Page {
    fn address(&self) -> String {
        if self.name.is_empty() {
            DOCS.to_owned()
        } else {
            format!("{DOCS}{}/", self.name)
        }
    }
}

/// Every page of the archive.
fn pages() -> Result<Vec<Page>, String> {
    let broken = |error: &dyn std::fmt::Display| tf!("docs archive: {error}", "文档归档：{error}");
    let mut archive = ZipArchive::new(Cursor::new(ARCHIVE)).map_err(|error| broken(&error))?;
    let mut pages = Vec::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|error| broken(&error))?;
        let entry = file.name().map_err(|error| broken(&error))?.into_owned();
        let mut text = String::new();
        file.read_to_string(&mut text)
            .map_err(|error| format!("{entry}: {error}"))?;
        let (head, body) = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .unwrap_or(("", &text));
        let name = entry.trim_end_matches(".md");
        let name = name.strip_suffix("_index").unwrap_or(name);
        pages.push(Page {
            name: name.trim_end_matches('/').to_owned(),
            title: head
                .lines()
                .find_map(|line| line.strip_prefix("title:"))
                .map_or("", |title| title.trim().trim_matches('"'))
                .to_owned(),
            body: body.trim().to_owned(),
        });
    }
    Ok(pages)
}

/// How well `page` matches the lowercase `terms`: how many of them it has, then 10 for each term in
/// the title, 4 for each heading with a term and up to 5 for the occurrences of a term in the text.
fn score(page: &Page, terms: &[String]) -> (usize, usize) {
    let title = page.title.to_lowercase();
    let mut fenced = false;
    let mut headings = Vec::new();
    for line in page.body.lines() {
        fenced ^= line.starts_with("```");
        if !fenced && line.starts_with('#') {
            headings.push(line.to_lowercase());
        }
    }
    let body = page.body.to_lowercase();
    let scores = terms.iter().map(|term| {
        10 * usize::from(title.contains(term.as_str()))
            + 4 * headings
                .iter()
                .filter(|heading| heading.contains(term.as_str()))
                .count()
            + body.matches(term.as_str()).count().min(5)
    });
    (
        scores.clone().filter(|score| *score > 0).count(),
        scores.sum(),
    )
}

/// The lines of `page` that hold the most different `terms`, best first.
fn best_lines(page: &Page, terms: &[String]) -> Vec<String> {
    let mut lines: Vec<(usize, &str)> = page
        .body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("```"))
        .map(|line| {
            let lower = line.to_lowercase();
            let held = terms.iter().filter(|term| lower.contains(term.as_str()));
            (held.count(), line)
        })
        .filter(|(held, _)| *held > 0)
        .collect();
    let mut seen = BTreeSet::new();
    lines.retain(|(_, line)| seen.insert(*line));
    lines.sort_by_key(|(held, _)| std::cmp::Reverse(*held));
    lines
        .into_iter()
        .take(MOST_LINES)
        .map(|(_, line)| match line.char_indices().nth(LINE_WIDTH) {
            Some((end, _)) => format!("{}...", &line[..end]),
            None => line.to_owned(),
        })
        .collect()
}

/// Runs `wp docs`. `args` are the arguments after `docs`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let pages = match pages() {
        Ok(pages) => pages,
        Err(error) => return args.fail(&error),
    };
    if let Some(name) = args.value("page") {
        let name = name.trim().trim_end_matches(".md").trim_matches('/');
        let Some(page) = pages.iter().find(|page| page.name == name) else {
            return args.fail(&tf!(
                "no docs page {name}, wp docs QUERY finds the pages about a term",
                "没有文档页面 {name}，用 wp docs QUERY 可以找到与某个术语相关的页面"
            ));
        };
        if args.flag("json") {
            println!(
                "{}",
                json!({
                    "page": page.name,
                    "title": page.title,
                    "address": page.address(),
                    "text": page.body,
                })
            );
        } else {
            println!("# {}\n\n{}", page.title, page.body);
        }
        return ExitCode::SUCCESS;
    }
    let query = args.positionals.join(" ");
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return args.fail(t!(
            "name what to search for, or a page with --page",
            "请给出要搜索的内容，或用 --page 指定页面"
        ));
    }
    let mut ranked: Vec<((usize, usize), &Page)> = pages
        .iter()
        .map(|page| (score(page, &terms), page))
        .filter(|((found, _), _)| *found > 0)
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    ranked.truncate(MOST_PAGES);
    if ranked.is_empty() {
        return args.fail(&tf!(
            "no docs page matches {query}",
            "没有文档页面匹配 {query}"
        ));
    }
    if args.flag("json") {
        let found: Vec<_> = ranked
            .iter()
            .map(|(_, page)| {
                json!({
                    "page": page.name,
                    "title": page.title,
                    "address": page.address(),
                    "lines": best_lines(page, &terms),
                })
            })
            .collect();
        println!("{}", json!({ "query": query, "pages": found }));
        return ExitCode::SUCCESS;
    }
    for (_, page) in ranked {
        style::section(&page.title, &page.address());
        for line in best_lines(page, &terms) {
            println!("  {line}");
        }
    }
    println!();
    ExitCode::SUCCESS
}
