//! `wp import`: turns a VS Code extension folder into a plugin that Winc Registry accepts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::check::notices::recognised;
use crate::check::{self, Level, finding_json, read_text};
use crate::development::{DOCS, publish, try_steps};
use crate::init::{Asker, Question, failure, folder_problem, plugin_folder};
use crate::lang::{t, tf};
use crate::plugin::{Declarative, Kind, License, Plugin, registry_id};
use crate::project::{Project, strip_jsonc};
use crate::steps::Steps;
use crate::{edit, style, winc};

pub const SPEC: Spec = Spec {
    usage: "wp import EXTENSION [--id ID]",
    positionals: 1,
    flags: &[("id", true)],
    help,
};

fn help() -> String {
    args::help(
        "wp import",
        t!(
            "turn a VS Code extension into a plugin that the registry accepts",
            "把 VS Code 扩展转换成 Winc Registry 接受的插件"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Runs winc plugin import-vscode on the extension folder into plugins/<last part of the id> of\n\
                     the current repository, then adds what Winc leaves: the members $schema, manifestVersion,\n\
                     type and license (read from the package.json of the extension), the LICENSE of the extension\n\
                     and a README.md, CHANGELOG.md and DEVELOPMENT.md. It ends with the checks of wp check and\n\
                     lists what the extension had that was not converted.\n\
                     \n\
                     An existing folder is never overwritten. An extension without a license cannot be\n\
                     published without the permission of its author, and no LICENSE is written for it.",
                    "对扩展目录运行 winc plugin import-vscode，输出到当前仓库的 plugins/<id 的最后一段>，然后补上\n\
                     Winc 没有生成的内容：$schema、manifestVersion、type 和 license 字段（license 从扩展的\n\
                     package.json 读取）、扩展的 LICENSE，以及 README.md、CHANGELOG.md 和 DEVELOPMENT.md。\n\
                     最后运行 wp check 的检查，并列出扩展里没有被转换的内容。\n\
                     \n\
                     已有的目录不会被覆盖。没有许可证的扩展未经作者许可不能发布，也不会为它写入 LICENSE。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--id ID  The plugin id, two or more parts such as acme.dusk. Without it the id is\n\
                     \x20        publisher.name of the extension, or it is asked when that does not fit",
                    "--id ID  插件 ID，由两段或更多部分组成，例如 acme.dusk。不指定时 id 为扩展的\n\
                     \x20        publisher.name，不合适时会询问"
                ),
            ),
        ],
    )
}

/// Runs `wp import`. `args` are the arguments after `import`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match import(&args, &mut steps) {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

/// The id Winc derives from the publisher and the name of the extension: lowercase, with every
/// other character than letters, digits, `.`, `-` and `_` turned into `-`.
fn suggested_id(package: &Value) -> String {
    let field = |key| package.get(key).and_then(Value::as_str);
    let id: String = [field("publisher"), field("name")]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(".")
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '.' | '-' | '_' => c,
            _ => '-',
        })
        .collect();
    id.trim_end_matches('.').to_owned()
}

/// The license file of the extension and its text.
fn license_file(extension: &Path) -> Option<String> {
    let mut names: Vec<PathBuf> = fs::read_dir(extension)
        .ok()?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let stem = name.split('.').next().unwrap_or_default();
            matches!(stem, "license" | "licence" | "copying")
                && fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.is_file())
        })
        .map(|entry| entry.path())
        .collect();
    names.sort();
    names
        .iter()
        .filter_map(|path| read_text(path))
        .find(|text| !text.trim().is_empty())
}

/// The SPDX expression the extension declares, or the id of the license its license file holds.
fn license_id(package: &Value, text: Option<&str>) -> Option<String> {
    let declared = package
        .get("license")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|license| {
            !license.is_empty()
                && !license.eq_ignore_ascii_case("unlicensed")
                && !license.to_ascii_lowercase().starts_with("see license")
        });
    declared
        .map(str::to_owned)
        .or_else(|| recognised(text?).first().map(|id| (*id).to_owned()))
}

/// The address of the repository of the extension when it is a web address.
fn repository(package: &Value) -> Option<String> {
    let repository = package.get("repository")?;
    let url = repository
        .as_str()
        .or_else(|| repository.get("url")?.as_str())?;
    let url = url
        .trim()
        .trim_start_matches("git+")
        .trim_end_matches(".git");
    url.starts_with("https://").then(|| url.to_owned())
}

/// The names of what the plugin contributes, found in the manifest and the theme files.
fn contributions(project: &Project) -> [Vec<String>; 3] {
    let list = |key: &str| {
        (project.manifest().pointer(&format!("/contributes/{key}")))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut snippets: Vec<String> = Vec::new();
    for language in list("snippets")
        .iter()
        .filter_map(|item| item.get("language")?.as_str())
    {
        if !snippets.iter().any(|known| known == language) {
            snippets.push(language.to_owned());
        }
    }
    let languages = (list("languages").iter())
        .filter_map(|item| item.get("name").or_else(|| item.get("id"))?.as_str())
        .map(str::to_owned)
        .collect();
    let themes = (list("themes").iter())
        .filter_map(Value::as_str)
        .map(|path| {
            let text = fs::read_to_string(project.folder.join(path)).unwrap_or_default();
            serde_json::from_str::<Value>(&strip_jsonc(&text))
                .ok()
                .and_then(|theme| theme.get("name")?.as_str().map(str::to_owned))
                .unwrap_or_else(|| path.to_owned())
        })
        .collect();
    [snippets, languages, themes]
}

/// `README.md`: what the plugin adds and where it comes from.
fn readme(project: &Project, package: &Value, license: Option<&str>) -> String {
    let mut text = format!("# {}\n\n", project.name());
    if let Some(description) = project
        .manifest()
        .get("description")
        .and_then(Value::as_str)
    {
        text.push_str(&format!("{description}\n\n"));
    }
    let [snippets, languages, themes] = contributions(project);
    let parts = [
        ("Snippets for ", snippets),
        ("Languages: ", languages),
        ("Color themes: ", themes),
    ];
    if parts.iter().any(|(_, names)| !names.is_empty()) {
        text.push_str("## What it adds\n\n");
        for (title, names) in parts.iter().filter(|(_, names)| !names.is_empty()) {
            text.push_str(&format!("- {title}{}\n", names.join(", ")));
        }
        text.push('\n');
    }
    text.push_str("## Credits\n\n");
    let origin = package
        .get("displayName")
        .and_then(Value::as_str)
        .unwrap_or_else(|| project.id());
    let origin = match repository(package) {
        Some(url) => format!("[{origin}]({url})"),
        None => origin.to_owned(),
    };
    let author = package.get("publisher").and_then(Value::as_str);
    text.push_str(&format!(
        "Converted from the VS Code extension {origin}{}.{}\n",
        author.map_or(String::new(), |author| format!(" by {author}")),
        license.map_or(String::new(), |license| format!(
            " It is licensed under {license}."
        )),
    ));
    text.push_str("\n## Platforms\n\nmacOS, Linux and Windows\n");
    text
}

/// `DEVELOPMENT.md`: the files, how to load the plugin and how to publish it.
fn development(project: &Project, extension: &str, license: bool, directory: &str) -> String {
    let plugin = Plugin {
        id: project.id().to_owned(),
        name: project.name(),
        description: String::new(),
        winc: String::new(),
        license: License::Other(String::new()),
        kind: Kind::Declarative(Declarative::default()),
        official: false,
    };
    let mut text = format!(
        "# Developing {}\n\nA Winc declarative plugin that `wp import` made from the VS Code extension \
         `{extension}`. It loads in Winc as it is.\n\n## Files\n\n",
        plugin.name
    );
    let mut files = vec![(
        "plugin.json",
        "the manifest, with the languages and the list of snippet and theme files.",
    )];
    let folders = [
        (
            "snippets/",
            "the snippets, in the same format as VS Code snippet files.",
        ),
        ("themes/", "the color themes."),
    ];
    files.extend(
        folders
            .into_iter()
            .filter(|(path, _)| project.folder.join(path).is_dir()),
    );
    files.push((
        "README.md",
        "what the plugin adds, shown to users in Winc and in Winc Registry.",
    ));
    files.push((
        "CHANGELOG.md",
        "one heading per version, matching `version` in the manifest.",
    ));
    if license {
        files.push(("LICENSE", "the license text of the extension."));
    }
    for (path, purpose) in files {
        text.push_str(&format!("- `{path}`: {purpose}\n"));
    }
    text.push_str("\n## Try it in Winc\n\n");
    for (index, (step, _)) in try_steps(&plugin, ".").iter().enumerate() {
        text.push_str(&format!("{}. {step}\n", index + 1));
    }
    text.push_str(
        "\nWinc rereads `plugin.json` and the files it lists within a moment of saving them.\n",
    );
    text.push_str("\n## Publish\n\n");
    // `publish` writes the first version, 0.1.0, and the plugin keeps the version of the extension.
    text.push_str(&publish(&plugin, directory).replace("0.1.0", project.version()));
    text.push_str("\n## Learn more\n\n");
    let links = [
        ("Your first plugin", "start/first-plugin"),
        ("Manifest fields", "manifest/fields"),
        ("Snippets", "contributions/snippets"),
        ("Language definitions", "contributions/language-definitions"),
        ("Themes", "contributions/themes"),
    ];
    for (title, path) in links {
        text.push_str(&format!("- [{title}]({DOCS}/{path}/)\n"));
    }
    text
}

fn import(args: &args::Args, steps: &mut Steps) -> Result<Value, String> {
    let extension = args.positionals.first().map(PathBuf::from).ok_or(t!(
        "give the folder of the VS Code extension",
        "请给出 VS Code 扩展的目录"
    ))?;
    let manifest_path = extension.join("package.json");
    let text = fs::read_to_string(&manifest_path)
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let package: Value = serde_json::from_str(&strip_jsonc(&text))
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    let winc = winc::find(args.winc().as_deref())?;

    let suggested = suggested_id(&package);
    let mut asker = Asker::new(args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
    }
    asker.section(
        t!("Plugin id", "插件 ID"),
        t!(
            "Winc Registry ids have two or more parts separated by dots, such as acme.dusk.",
            "Winc Registry 的 id 由两段或更多用点分隔的部分组成，例如 acme.dusk。"
        ),
    );
    let mut question = Question::new("id", t!("Plugin id", "插件 ID"));
    question.default = Some(suggested.as_str()).filter(|id| registry_id(id));
    question.initial = &suggested;
    let id = asker
        .text(&question, |id| {
            if registry_id(id) {
                Ok(())
            } else {
                Err(t!(
                    "an id needs two or more parts of lowercase letters, digits, - and _ separated by dots",
                    "id 需要由两段或更多用点分隔的部分组成，每部分只含小写字母、数字、- 和 _"
                )
                .to_owned())
            }
        })
        .map_err(failure)?;

    let folder = plugin_folder(&id);
    if let Some(problem) = folder_problem(&folder) {
        return Err(problem);
    }
    let (status, output) = winc::import_vscode(&winc, &extension, &folder)?;
    if !folder.join("plugin.json").is_file() {
        return Err(tf!(
            "winc could not convert the extension ({status})\n{}",
            "winc 无法转换这个扩展（{status}）\n{}",
            output.trim()
        ));
    }
    steps.done(&tf!(
        "convert the extension into {}",
        "把扩展转换到 {}",
        folder.display()
    ));

    let license_text = license_file(&extension);
    let license = license_id(&package, license_text.as_deref());
    let manifest = folder.join("plugin.json");
    let mut text = fs::read_to_string(&manifest)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;
    text = edit::set(&text, &["id"], &json!(id))?;
    text = edit::set(&text, &["manifestVersion"], &json!(1))?;
    text = edit::set(&text, &["type"], &json!("declarative"))?;
    if let Some(license) = &license {
        text = edit::set(&text, &["license"], &json!(license))?;
    }
    fs::write(&manifest, text).map_err(|error| format!("{}: {error}", manifest.display()))?;
    steps.done(t!(
        "add manifestVersion, type and license to plugin.json",
        "给 plugin.json 添加 manifestVersion、type 和 license"
    ));
    if let Some(license_text) = &license_text {
        let path = folder.join("LICENSE");
        fs::write(&path, license_text).map_err(|error| format!("{}: {error}", path.display()))?;
        steps.done(t!(
            "copy the license of the extension to LICENSE",
            "把扩展的许可证复制到 LICENSE"
        ));
    }

    let project = Project::open(Some(&folder))?;
    let directory = folder.file_name().unwrap_or_default().to_string_lossy();
    let origin = format!(
        "{}.{}",
        package
            .get("publisher")
            .and_then(Value::as_str)
            .unwrap_or("unknown"),
        package
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
    );
    let files = [
        ("README.md", readme(&project, &package, license.as_deref())),
        (
            "CHANGELOG.md",
            format!(
                "# Changelog\n\n## {}\n\n- Converted from the VS Code extension {origin}.\n",
                project.version()
            ),
        ),
        (
            "DEVELOPMENT.md",
            development(&project, &origin, license_text.is_some(), &directory),
        ),
    ];
    for (name, text) in &files {
        let path = folder.join(name);
        fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    steps.done(t!(
        "write README.md, CHANGELOG.md and DEVELOPMENT.md",
        "写入 README.md、CHANGELOG.md 和 DEVELOPMENT.md"
    ));

    let left_out: Vec<&str> = output
        .lines()
        .skip(1)
        .take_while(|line| {
            !(line.contains(": error: ") || line.contains(": warning: "))
                && !(line.ends_with(" warnings") || line.ends_with(" warning"))
        })
        .collect();
    steps.section(
        t!("Left out", "未转换"),
        t!(
            "What the extension has and Winc did not convert.",
            "扩展里有但 Winc 没有转换的内容。"
        ),
    );
    for line in &left_out {
        steps.say(&format!("  {line}"));
    }
    match (&license, &license_text) {
        (None, None) => steps.say(&format!(
            "  {}",
            style::dim(t!(
                "The extension has no license. The plugin cannot be published without the permission of its author, so no LICENSE was written.",
                "扩展没有许可证。插件未经作者许可不能发布，所以没有写入 LICENSE。"
            ))
        )),
        (_, None) => steps.say(&format!(
            "  {}",
            style::dim(t!(
                "The extension has no license file, add a LICENSE before publishing.",
                "扩展没有许可证文件，发布前请添加 LICENSE。"
            ))
        )),
        (None, Some(_)) => steps.say(&format!(
            "  {}",
            style::dim(t!(
                "The license of the extension is not a known one, set license in plugin.json.",
                "无法识别扩展的许可证，请在 plugin.json 里设置 license。"
            ))
        )),
        _ => {}
    }

    let (report, _) = check::inspect(&project, args.winc().as_deref());
    let errors = report.count(Level::Error);
    let warnings = report.count(Level::Warning);
    steps.section(
        t!("Checks", "检查"),
        &tf!(
            "wp check found {errors} errors and {warnings} warnings.",
            "wp check 发现 {errors} 个错误和 {warnings} 个警告。"
        ),
    );
    for finding in report
        .findings()
        .iter()
        .filter(|finding| finding.level != Level::Note)
    {
        steps.say(&format!(
            "  {}  {}",
            style::bold(finding.code),
            finding.message
        ));
    }
    Ok(json!({
        "plugin": id,
        "folder": folder.display().to_string(),
        "license": license,
        "licenseFile": license_text.is_some(),
        "leftOut": left_out,
        "errors": errors,
        "warnings": warnings,
        "findings": report.findings().iter().map(finding_json).collect::<Vec<_>>(),
    }))
}
