//! `wp upgrade`: brings an older plugin up to date.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use semver::{Version, VersionReq};
use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::check::notices::recognised;
use crate::guide;
use crate::lang::{t, tf};
use crate::plugin::{CODE_FIRST, CODE_WINC, SCHEMA_URL};
use crate::project::{Kind, Project};
use crate::steps::Steps;
use crate::{edit, style, version};

pub const SPEC: Spec = Spec {
    usage: "wp upgrade [FOLDER]",
    positionals: 1,
    flags: &[],
    help,
};

fn help() -> String {
    args::help(
        "wp upgrade",
        t!("bring an older plugin up to date", "让旧插件保持最新"),
        SPEC.usage,
        &[(
            t!("What it does", "功能"),
            t!(
                "Adds the members of plugin.json that Winc Registry needs when they are missing ($schema,\n\
                 manifestVersion, type and license, which is read from LICENSE), raises the winc range of a\n\
                 code plugin to the first Winc that loads code plugins, and refreshes the agent guides that\n\
                 have the <!-- wp:guide --> lines. Every change is printed first and written only after\n\
                 you agree.",
                "在 plugin.json 缺少 Winc Registry 所需的字段时添加它们（$schema、manifestVersion、type 和\n\
                 license，license 从 LICENSE 读取），把代码插件的 winc 范围提升到第一个能加载代码插件\n\
                 的 Winc，并更新带有 <!-- wp:guide --> 行的编程 agent 指南。每项改动都会先打印出来，\n\
                 在你同意后才写入。"
            ),
        )],
    )
}

/// Runs `wp upgrade`. `args` are the arguments after `upgrade`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match upgrade(args.positionals.first().map(Path::new), &mut steps) {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

/// The SPDX id of the license whose text `LICENSE` holds, when it is a common one.
fn license(project: &Project) -> Option<&'static str> {
    let text = fs::read_to_string(project.folder.join("LICENSE")).ok()?;
    recognised(&text).first().copied()
}

/// Whether `range` admits a Winc older than [`CODE_FIRST`], the first one that loads code plugins.
fn admits_older(range: &str) -> bool {
    let Ok(first) = version::parse(CODE_FIRST) else {
        return false;
    };
    let before = if first.patch > 0 {
        Version::new(first.major, first.minor, first.patch - 1)
    } else if first.minor > 0 {
        Version::new(first.major, first.minor - 1, u64::MAX)
    } else if first.major > 0 {
        Version::new(first.major - 1, u64::MAX, u64::MAX)
    } else {
        return false;
    };
    VersionReq::parse(range).is_ok_and(|req| req.matches(&before))
}

fn upgrade(folder: Option<&Path>, steps: &mut Steps) -> Result<Value, String> {
    let project = Project::open(folder)?;
    let manifest = project.manifest();
    let code = project.kind() == Kind::Code;
    let mut edits: Vec<(&str, Value, String)> = Vec::new();
    if manifest.get("$schema").is_none() {
        edits.push((
            "$schema",
            json!(SCHEMA_URL),
            tf!(
                "add \"$schema\": {SCHEMA_URL}",
                "添加 \"$schema\": {SCHEMA_URL}"
            ),
        ));
    }
    if manifest.get("manifestVersion").is_none() {
        edits.push((
            "manifestVersion",
            json!(1),
            t!("add \"manifestVersion\": 1", "添加 \"manifestVersion\": 1").to_owned(),
        ));
    }
    if manifest.get("type").is_none() {
        let kind = if code { "code" } else { "declarative" };
        edits.push((
            "type",
            json!(kind),
            tf!("add \"type\": \"{kind}\"", "添加 \"type\": \"{kind}\""),
        ));
    }
    if manifest.get("license").is_none() {
        match license(&project) {
            Some(spdx) => edits.push((
                "license",
                json!(spdx),
                tf!("add \"license\": \"{spdx}\"", "添加 \"license\": \"{spdx}\""),
            )),
            None => steps.say(&format!(
                "  {}",
                style::dim(t!(
                    "license is missing and wp does not recognise the text of LICENSE, add it yourself",
                    "缺少 license，wp 无法识别 LICENSE 的文本，请自己添加"
                ))
            )),
        }
    }
    if code
        && let Some(range) = manifest.get("winc").and_then(Value::as_str)
        && admits_older(range)
    {
        edits.push((
            "winc",
            json!(CODE_WINC),
            tf!(
                "raise \"winc\" from \"{range}\" to \"{CODE_WINC}\", the first Winc that loads code plugins",
                "把 \"winc\" 从 \"{range}\" 提升到 \"{CODE_WINC}\"，这是第一个能加载代码插件的 Winc"
            ),
        ));
    }
    let manifest_path = project.folder.join("plugin.json");
    let mut text = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    for (key, value, _) in &edits {
        text = edit::set(&text, &[key], value)?;
    }
    let mut guides: Vec<(PathBuf, String, String)> = Vec::new();
    for name in guide::FILES {
        let path = project.root.join(name);
        if let Ok(found) = fs::read_to_string(&path)
            && let Some(new) = guide::refreshed(&found)
            && new != found
        {
            let note = tf!(
                "refresh the generated guide in {}",
                "更新 {} 中生成的指南",
                path.display()
            );
            guides.push((path, new, note));
        }
    }
    let notes: Vec<&String> = (edits.iter().map(|(_, _, note)| note))
        .chain(guides.iter().map(|(_, _, note)| note))
        .collect();
    if notes.is_empty() {
        steps.say(&tf!(
            "\n  {} is up to date, nothing to change.\n",
            "\n  {} 已是最新，无需改动。\n",
            project.id()
        ));
        return Ok(json!({ "plugin": project.id(), "changes": [], "written": false }));
    }
    steps.section(t!("Changes", "改动"), "");
    for note in &notes {
        steps.say(&format!("  {} {note}", style::accent("~")));
    }
    let changes: Vec<String> = notes.iter().map(|note| (*note).clone()).collect();
    steps.say("");
    if !steps.ask(t!("Write these changes?", "写入这些改动吗？"))? {
        steps.say(&format!(
            "  {}\n",
            style::dim(t!("Nothing was written.", "没有写入任何内容。"))
        ));
        return Ok(json!({ "plugin": project.id(), "changes": changes, "written": false }));
    }
    if !edits.is_empty() {
        fs::write(&manifest_path, text)
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        for (_, _, note) in &edits {
            steps.done(note);
        }
    }
    for (path, new, note) in guides {
        fs::write(&path, new).map_err(|error| format!("{}: {error}", path.display()))?;
        steps.done(&note);
    }
    Ok(json!({ "plugin": project.id(), "changes": changes, "written": true }))
}
