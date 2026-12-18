//! `wp upgrade`: brings an older plugin up to date.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use semver::{Version, VersionReq};
use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::guide;
use crate::plugin::{CODE_WINC, SCHEMA_URL};
use crate::project::{Kind, Project};
use crate::steps::Steps;
use crate::{edit, style, version};

const SPEC: Spec = Spec {
    usage: "wp upgrade [FOLDER]",
    positionals: 1,
    flags: &[],
    help,
};

fn help() -> String {
    args::help(
        "wp upgrade",
        "bring an older plugin up to date",
        SPEC.usage,
        &[(
            "What it does",
            "Adds the members of plugin.json that Winc Registry needs when they are missing ($schema,\n\
             manifestVersion, type and license, which is read from LICENSE), raises the winc range of a\n\
             code plugin to the first Winc with the code plugin protocol, and refreshes the agent guides\n\
             that have the <!-- wp:guide --> lines. Every change is printed first and written only after\n\
             you agree.",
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

/// The license of `LICENSE` as an SPDX id, when it is the MIT or the Apache 2.0 text.
fn license(project: &Project) -> Option<&'static str> {
    let text = fs::read_to_string(project.folder.join("LICENSE")).ok()?;
    if text.contains("MIT License") {
        Some("MIT")
    } else if text.contains("Apache License") && text.contains("Version 2.0") {
        Some("Apache-2.0")
    } else {
        None
    }
}

/// Whether `range` admits a Winc older than the first one with the code plugin protocol.
fn admits_older(range: &str) -> bool {
    let first = version::parse(CODE_WINC.trim_start_matches(">="))
        .unwrap_or_else(|_| Version::new(0, 0, 0));
    let before = Version::new(first.major, first.minor, first.patch.saturating_sub(1));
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
            format!("add \"$schema\": {SCHEMA_URL}"),
        ));
    }
    if manifest.get("manifestVersion").is_none() {
        edits.push((
            "manifestVersion",
            json!(1),
            "add \"manifestVersion\": 1".to_owned(),
        ));
    }
    if manifest.get("type").is_none() {
        let kind = if code { "code" } else { "declarative" };
        edits.push(("type", json!(kind), format!("add \"type\": \"{kind}\"")));
    }
    if manifest.get("license").is_none() {
        match license(&project) {
            Some(spdx) => edits.push(("license", json!(spdx), format!("add \"license\": \"{spdx}\""))),
            None => steps.say(&format!(
                "  {}",
                style::dim("license is missing and LICENSE is not the MIT or Apache-2.0 text, add it yourself")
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
            format!("raise \"winc\" from \"{range}\" to \"{CODE_WINC}\", the first Winc with the code plugin protocol"),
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
            let note = format!("refresh the generated guide in {}", path.display());
            guides.push((path, new, note));
        }
    }
    let notes: Vec<&String> = (edits.iter().map(|(_, _, note)| note))
        .chain(guides.iter().map(|(_, _, note)| note))
        .collect();
    if notes.is_empty() {
        steps.say(&format!(
            "\n  {} is up to date, nothing to change.\n",
            project.id()
        ));
        return Ok(json!({ "plugin": project.id(), "changes": [], "written": false }));
    }
    steps.section("Changes", "");
    for note in &notes {
        steps.say(&format!("  {} {note}", style::accent("~")));
    }
    let changes: Vec<String> = notes.iter().map(|note| (*note).clone()).collect();
    steps.say("");
    if !steps.ask("Write these changes?")? {
        steps.say(&format!("  {}\n", style::dim("Nothing was written.")));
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
