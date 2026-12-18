//! `wp icon`: checks the SVG icons a plugin references and tidies the files that only carry
//! data Winc ignores.

use std::fs;
use std::ops::Range;
use std::path::Path;
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use roxmltree::{Document, Node, ParsingOptions};
use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::check::rules::path_problem;
use crate::check::{Level, Report, finding_json, read_text};
use crate::project::Project;
use crate::steps::Steps;
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp icon [FOLDER] [--fix]",
    positionals: 1,
    flags: &[("fix", false)],
    help,
};

fn help() -> String {
    args::help(
        "wp icon",
        "check the SVG icons of a plugin against the rules Winc applies",
        SPEC.usage,
        &[
            (
                "What it does",
                "Checks every SVG file that plugin.json references with icon: the path, the size of at most\n\
                 16 KiB, UTF-8 text, well-formed XML with svg as the root element, and what Winc does not\n\
                 draw or load: text, external images and references, scripts and animation.\n\
                 \n\
                 The exit code is 1 when there are errors.",
            ),
            (
                "Flags",
                "--fix  Remove comments, metadata, the data of editors such as Inkscape and Illustrator, and\n\
                 \x20      ids and namespaces nothing uses. Winc draws the file as before. Everything else is\n\
                 \x20      named and left to you. A file with a DOCTYPE is left as it is. The changes are shown\n\
                 \x20      first and written after you agree",
            ),
        ],
    )
}

/// The largest icon file Winc loads, in bytes.
const LIMIT: usize = 16 * 1024;

/// The deepest element nesting Winc parses.
const MAX_NESTING: usize = 512;

const SVG: &str = "http://www.w3.org/2000/svg";
const XLINK: &str = "http://www.w3.org/1999/xlink";

/// The namespaces of drawing programs. Winc draws nothing from them.
const EDITORS: &[&str] = &[
    "http://www.inkscape.org/namespaces/inkscape",
    "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
    "http://www.bohemiancoding.com/sketch/ns",
    "http://www.serif.com/",
    "https://boxy-svg.com",
    "http://ns.adobe.com/",
];

/// The elements that animate a drawing.
const ANIMATION: &[&str] = &[
    "animate",
    "animateTransform",
    "animateMotion",
    "animateColor",
    "set",
];

static URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"url\(\s*['"]?([^'")]*)"#).expect("valid pattern"));

/// Runs `wp icon`. `args` are the arguments after `icon`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match icons(
        args.positionals.first().map(Path::new),
        args.flag("fix"),
        &mut steps,
    ) {
        Ok((result, failed)) => {
            let code = steps.finish(result);
            if failed { ExitCode::FAILURE } else { code }
        }
        Err(error) => steps.fail(&error),
    }
}

/// The paths in `value` that are the `icon` of something, except the built-in icons.
fn collect(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, item) in map {
                match item {
                    Value::String(path) if key == "icon" && !path.starts_with("winc:") => {
                        if !out.contains(path) {
                            out.push(path.clone());
                        }
                    }
                    _ => collect(item, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, out)),
        _ => {}
    }
}

/// The text of the icon file at `path`, or why Winc does not load it.
fn load(folder: &Path, path: &str) -> Result<String, String> {
    if let Some(why) = path_problem(path) {
        return Err(format!("path {why}"));
    }
    if !path.to_ascii_lowercase().ends_with(".svg") {
        return Err("does not have the extension .svg".to_owned());
    }
    let mut file = folder.to_path_buf();
    let parts: Vec<&str> = path.split('/').collect();
    for (index, part) in parts.iter().enumerate() {
        file.push(part);
        let meta = fs::symlink_metadata(&file).map_err(|_| "does not exist".to_owned())?;
        if meta.is_symlink() {
            return Err("goes through a symbolic link".to_owned());
        }
        if meta.is_dir() != (index + 1 < parts.len()) {
            return Err("is not a file".to_owned());
        }
    }
    read_text(&file).ok_or_else(|| "is not UTF-8 text of at most 1 MiB".to_owned())
}

fn parse(text: &str) -> Result<Document<'_>, roxmltree::Error> {
    Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: true,
            ..ParsingOptions::default()
        },
    )
}

/// Whether `namespace` belongs to a drawing program.
fn editor(namespace: Option<&str>) -> bool {
    namespace.is_some_and(|namespace| EDITORS.iter().any(|known| namespace.starts_with(known)))
}

/// The byte ranges `first` and then `second` remove from `text`, with what each one removes.
/// What is removed is only what Winc does not draw.
fn removals(doc: &Document, text: &str, second: bool) -> Vec<(Range<usize>, &'static str)> {
    let named = |node: &Node, name: &str| node.is_element() && node.tag_name().name() == name;
    let styled = doc.descendants().any(|node| named(&node, "style"));
    let switched = doc.descendants().any(|node| named(&node, "switch"));
    let mut found = Vec::new();
    if second {
        if !styled {
            for node in doc.descendants().filter(Node::is_element) {
                let id = node
                    .attributes()
                    .find(|attribute| attribute.name() == "id" && attribute.namespace().is_none());
                if let Some(id) =
                    id.filter(|id| !id.value().is_empty() && text.matches(id.value()).count() == 1)
                {
                    found.push((with_space(text, id.range()), "unused id"));
                }
            }
            let root = doc.root_element();
            for namespace in root
                .namespaces()
                .filter(|namespace| editor(Some(namespace.uri())))
            {
                let Some(prefix) = namespace.name() else {
                    continue;
                };
                let declaration = Regex::new(&format!(
                    r#"\s+xmlns:{}\s*=\s*("[^"]*"|'[^']*')"#,
                    regex::escape(prefix)
                ))
                .expect("valid pattern");
                let Some(found_at) = declaration.find(&text[root.range()]) else {
                    continue;
                };
                let range =
                    root.range().start + found_at.start()..root.range().start + found_at.end();
                let rest = format!("{}{}", &text[..range.start], &text[range.end..]);
                if !rest.contains(&format!("{prefix}:")) {
                    found.push((range, "unused namespace"));
                }
            }
        }
    } else {
        for node in doc.descendants() {
            if node.is_comment() {
                found.push((whole_line(text, node.range()), "comment"));
            } else if node.is_element() {
                let svg = matches!(node.tag_name().namespace(), None | Some(SVG));
                if !styled && !switched {
                    if svg && node.tag_name().name() == "metadata" {
                        found.push((whole_line(text, node.range()), "metadata element"));
                    } else if editor(node.tag_name().namespace()) {
                        found.push((whole_line(text, node.range()), "editor element"));
                    }
                }
                if !styled {
                    for attribute in node
                        .attributes()
                        .filter(|attribute| editor(attribute.namespace()))
                    {
                        found.push((with_space(text, attribute.range()), "editor attribute"));
                    }
                }
            }
        }
    }
    found.sort_by_key(|(range, _)| range.start);
    let mut end = 0;
    found.retain(|(range, _)| {
        let keep = range.start >= end;
        end = end.max(range.end);
        keep
    });
    found
}

/// `range` with the white space before it.
fn with_space(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].trim_end().len();
    start..range.end
}

/// `range`, or the whole lines of it when nothing else is on them.
fn whole_line(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |at| range.end + at + 1);
    let alone =
        text[start..range.start].trim().is_empty() && text[range.end..end].trim().is_empty();
    if alone {
        start..end
    } else {
        text[..range.start].trim_end_matches([' ', '\t']).len()..range.end
    }
}

/// The text with what `wp icon --fix` removes taken out, and what was removed in words. `None`
/// when there is nothing to remove or the file is not safe to change.
fn tidy(text: &str) -> Option<(String, Vec<String>)> {
    if text.contains("<!DOCTYPE") {
        return None;
    }
    let mut text = text.to_owned();
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for second in [false, true] {
        let found = removals(&parse(&text).ok()?, &text, second);
        for (range, kind) in found.iter().rev() {
            text.replace_range(range.clone(), "");
            match counts.iter_mut().find(|(known, _)| known == kind) {
                Some((_, count)) => *count += 1,
                None => counts.push((kind, 1)),
            }
        }
    }
    let valid = parse(&text).is_ok_and(|doc| doc.root_element().tag_name().name() == "svg");
    let words = counts
        .iter()
        .map(|(kind, count)| format!("{count} {kind}{}", if *count == 1 { "" } else { "s" }))
        .collect();
    (valid && !counts.is_empty()).then_some((text, words))
}

/// Adds the findings for the file `path` with the text `text`.
fn inspect(path: &str, text: &str, report: &mut Report) {
    let mut add = |level, code, message: String| {
        report
            .add(level, code, message)
            .at(path, None)
            .docs("contributions/buttons/#icons");
    };
    if text.len() > LIMIT {
        add(
            Level::Error,
            "icon.file",
            format!(
                "{path} is {} bytes and Winc loads at most {LIMIT}, it shows no icon",
                text.len()
            ),
        );
    }
    let doc = match parse(text) {
        Ok(doc) => doc,
        Err(error) => {
            add(
                Level::Error,
                "icon.xml",
                format!("{path} is not well-formed XML, {error}"),
            );
            return;
        }
    };
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        add(
            Level::Error,
            "icon.xml",
            format!(
                "{path} has {} as its root element, it must be svg",
                root.tag_name().name()
            ),
        );
        return;
    }
    let elements: Vec<Node> = doc.descendants().filter(Node::is_element).collect();
    if elements
        .iter()
        .any(|node| node.ancestors().filter(Node::is_element).count() > MAX_NESTING)
    {
        add(
            Level::Error,
            "icon.xml",
            format!("{path} nests elements deeper than {MAX_NESTING} levels"),
        );
    }
    let mut external: Vec<String> = Vec::new();
    let mut refer = |target: &str| {
        let target = target.trim();
        if !target.is_empty()
            && !target.starts_with('#')
            && !target.starts_with("data:")
            && !external.iter().any(|known| known == target)
        {
            external.push(target.to_owned());
        }
    };
    let (mut has_text, mut has_script, mut has_animation) = (false, false, false);
    for node in &elements {
        let name = node.tag_name().name();
        has_text |= matches!(name, "text" | "foreignObject");
        has_script |= name == "script";
        has_animation |= ANIMATION.contains(&name);
        if matches!(name, "image" | "use") {
            let href = node
                .attribute((XLINK, "href"))
                .or_else(|| node.attribute("href"));
            href.into_iter().for_each(&mut refer);
        }
        let styles = node
            .children()
            .filter(|_| name == "style")
            .filter_map(|child| child.text());
        for value in node
            .attributes()
            .map(|attribute| attribute.value())
            .chain(styles)
        {
            URL.captures_iter(value)
                .for_each(|captures| refer(&captures[1]));
            if name == "style" && value.contains("@import") {
                refer("@import");
            }
        }
    }
    if has_text {
        add(
            Level::Warning,
            "icon.text",
            format!("{path} has text, Winc does not draw text in an icon, convert it to paths"),
        );
    }
    if !external.is_empty() {
        add(
            Level::Warning,
            "icon.external",
            format!(
                "{path} refers to {}, Winc loads no external files and no images outside the file",
                external.join(", ")
            ),
        );
    }
    if has_script {
        add(
            Level::Warning,
            "icon.script",
            format!("{path} has a script, Winc does not run scripts"),
        );
    }
    if has_animation {
        add(
            Level::Warning,
            "icon.animation",
            format!("{path} has animation elements, Winc draws a still image"),
        );
    }
}

/// Checks the icons of the plugin and, with `fix`, tidies them. The second value tells whether
/// there are errors.
fn icons(folder: Option<&Path>, fix: bool, steps: &mut Steps) -> Result<(Value, bool), String> {
    let project = Project::open(folder)?;
    let mut paths = Vec::new();
    if let Some(contributes) = project.manifest().get("contributes") {
        collect(contributes, &mut paths);
    }
    let mut report = Report::default();
    let mut loaded: Vec<(String, String)> = Vec::new();
    for path in &paths {
        match load(&project.folder, path) {
            Ok(text) => loaded.push((path.clone(), text)),
            Err(why) => {
                report
                    .add(
                        Level::Error,
                        "icon.file",
                        format!("{path} {why}, Winc does not load it"),
                    )
                    .at(path, None)
                    .docs("contributions/buttons/#icons");
            }
        }
    }
    let mut changes: Vec<(String, String, Vec<String>, usize)> = Vec::new();
    for (path, text) in &mut loaded {
        if let Some((tidied, words)) = tidy(text) {
            let saved = text.len() - tidied.len();
            if fix {
                changes.push((path.clone(), tidied, words, saved));
            } else {
                report
                    .add(
                        Level::Note,
                        "icon.tidy",
                        format!("{path} has {} that Winc ignores, wp icon --fix removes them and saves {saved} bytes", words.join(", ")),
                    )
                    .at(path.as_str(), None);
            }
        }
    }
    let mut written = false;
    if !changes.is_empty() {
        steps.section("Changes", "");
        for (path, _, words, saved) in &changes {
            steps.say(&format!(
                "  {} {path}: remove {}, saves {saved} bytes",
                style::accent("~"),
                words.join(", ")
            ));
        }
        steps.say("");
        if steps.ask("Write these changes?")? {
            for (path, tidied, words, _) in &changes {
                let file = project.folder.join(path);
                fs::write(&file, tidied).map_err(|error| format!("{}: {error}", file.display()))?;
                steps.done(&format!("tidy {path}: removed {}", words.join(", ")));
                if let Some((_, text)) = loaded.iter_mut().find(|(known, _)| known == path) {
                    text.clone_from(tidied);
                }
            }
            written = true;
        } else {
            steps.say(&format!("  {}\n", style::dim("Nothing was written.")));
        }
    }
    for (path, text) in &loaded {
        inspect(path, text, &mut report);
    }
    let errors = report.count(Level::Error);
    let warnings = report.count(Level::Warning);
    if paths.is_empty() {
        steps.say(&format!(
            "\n  {}\n",
            style::dim("plugin.json references no icon files.")
        ));
    } else {
        steps.section(
            "Icons",
            "Winc loads icon files of at most 16 KiB and draws the shapes in them.",
        );
        for finding in report.findings() {
            let level = if finding.level == Level::Error {
                style::error(finding.level.name())
            } else {
                finding.level.name().to_owned()
            };
            steps.say(&format!(
                "  {level} {}  {}",
                style::bold(finding.code),
                finding.message
            ));
        }
        steps.say(&format!(
            "\n  {} icons, {errors} errors, {warnings} warnings\n",
            paths.len()
        ));
    }
    let fixed: Vec<Value> = (changes.iter().filter(|_| written))
        .map(|(path, _, words, saved)| json!({ "file": path, "removed": words, "saved": saved }))
        .collect();
    Ok((
        json!({
            "plugin": project.id(),
            "icons": paths,
            "findings": report.findings().iter().map(finding_json).collect::<Vec<_>>(),
            "errors": errors,
            "warnings": warnings,
            "fixed": fixed,
        }),
        errors > 0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_keeps_what_is_drawn_or_referenced() {
        let drawn = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" id="root">
  <!-- a -->
  <linearGradient id="g"/>
  <rect id="rect1" fill="url(#g)" inkscape:label="x"/> <!-- b -->
</svg>"##;
        let (text, _) = tidy(drawn).expect("has something to remove");
        assert_eq!(
            text,
            "<svg xmlns=\"http://www.w3.org/2000/svg\">\n  <linearGradient id=\"g\"/>\n  <rect fill=\"url(#g)\"/>\n</svg>"
        );
        let styled = drawn.replace(
            "<linearGradient",
            "<style>#rect1{fill:red}</style><linearGradient",
        );
        let (text, _) = tidy(&styled).expect("comments can go");
        assert!(text.contains("id=\"rect1\"") && text.contains("inkscape:label"));
        assert!(tidy("<!DOCTYPE svg [<!ENTITY a \"b\">]><svg><!-- a --></svg>").is_none());
    }
}
