//! `wp check`: reports problems in a plugin folder before it is loaded, tested or published.

mod audit;
pub mod codes;
pub mod notices;
mod official;
pub mod rules;
mod scan;

use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::project::Project;
use crate::{ci, style, winc};

pub use audit::{Permission, programs};

pub const SPEC: Spec = Spec {
    usage: "wp check [FOLDER] [--ci]",
    positionals: 1,
    flags: &[("ci", false)],
    help,
};

fn help() -> String {
    args::help(
        "wp check",
        "report problems in a plugin before it is loaded or published",
        SPEC.usage,
        &[
            (
                "What it does",
                "Runs winc plugin check when Winc is found, then checks the registry rules, the versions in\n\
                 plugin.json, the process manifest and CHANGELOG.md, locale keys, paths, the dependencies of a\n\
                 process that runs from source, the license text, vendored code, and what the README says about\n\
                 programs and platforms. Explains what each permission allows, and looks for network use,\n\
                 telemetry, code loaded at run time, shell subprocesses, minified source and secrets.\n\
                 \n\
                 In the official plugins repository it also runs scripts/validate.py and reports its lines\n\
                 for this plugin as official.validate, and leaves out the note about the reserved winc.\n\
                 namespace.\n\
                 \n\
                 wp explain CODE tells what a finding means.\n\
                 \n\
                 The exit code is 1 when there are errors. Warnings do not change it.",
            ),
            (
                "Continuous integration",
                "--ci turns colors off and, after the normal text, prints one GitHub annotation line for each\n\
             finding, with the file relative to the repository root. It does not change the exit code and\n\
             prints nothing extra with --json.",
            ),
        ],
    )
}

/// The address the docs pages named by findings are relative to.
pub const DOCS: &str = "https://niox1337.github.io/winc-plugin-docs/docs/";

/// Folders that hold code the author did not write or build output. They are not walked.
const VENDORED: &[&str] = &[
    "node_modules",
    "vendor",
    "third_party",
    "site-packages",
    ".venv",
    "venv",
    "target",
    ".winc-bin",
    ".git",
    "__pycache__",
];

/// The extensions of the files a plugin process is written in.
const SOURCE: &[&str] = &[
    "py", "js", "mjs", "cjs", "ts", "mts", "cts", "jsx", "tsx", "rs", "go", "c", "h", "cc", "cpp",
    "cxx", "hpp", "zig", "sh", "bash", "zsh", "ps1", "bat", "cmd", "rb", "pl", "php", "lua",
];

/// The largest file that is read as text.
const MAX_TEXT: u64 = 1024 * 1024;

static SUMMARY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+ errors?, \d+ warnings?$").expect("valid pattern"));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Note,
}

impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

/// One problem found in the plugin.
pub struct Finding {
    pub level: Level,
    /// A short stable name such as `registry.license-file`.
    pub code: &'static str,
    pub message: String,
    /// The file the problem is in, relative to the plugin folder.
    pub file: Option<String>,
    pub line: Option<usize>,
    /// The docs page that explains it, relative to [`DOCS`].
    pub docs: Option<&'static str>,
}

impl Finding {
    /// Names the file and the line of the problem.
    pub fn at(&mut self, file: impl Into<String>, line: Option<usize>) -> &mut Self {
        self.file = Some(file.into());
        self.line = line;
        self
    }

    /// Names the docs page that explains the problem.
    pub fn docs(&mut self, page: &'static str) -> &mut Self {
        self.docs = Some(page);
        self
    }
}

/// All findings of a run, in the order they were found.
#[derive(Default)]
pub struct Report(Vec<Finding>);

impl Report {
    pub fn add(
        &mut self,
        level: Level,
        code: &'static str,
        message: impl Into<String>,
    ) -> &mut Finding {
        self.0.push(Finding {
            level,
            code,
            message: message.into(),
            file: None,
            line: None,
            docs: None,
        });
        let last = self.0.len() - 1;
        &mut self.0[last]
    }

    pub fn findings(&self) -> &[Finding] {
        &self.0
    }

    pub fn count(&self, level: Level) -> usize {
        self.0
            .iter()
            .filter(|finding| finding.level == level)
            .count()
    }
}

/// A file of the plugin folder.
pub struct Entry {
    /// The path relative to the plugin folder, with `/` as the separator.
    pub path: String,
    pub size: u64,
    pub link: bool,
}

/// What the checks look at.
pub struct Ctx<'a> {
    pub project: &'a Project,
    /// The text of `plugin.json`.
    pub text: String,
    /// The files of the plugin folder outside the vendored folders, sorted by path.
    pub tree: Vec<Entry>,
    /// Whether the checks of Winc ran, which report some of the problems the checks here would.
    pub winc_ran: bool,
}

impl Ctx<'_> {
    /// The line of the first occurrence of `needle` in `plugin.json`.
    pub fn line(&self, needle: &str) -> Option<usize> {
        line_of(&self.text, needle)
    }

    /// The text of a file of the plugin, when it is valid UTF-8 and not over 1 MiB.
    pub fn read(&self, path: &str) -> Option<String> {
        read_text(&self.project.folder.join(path))
    }
}

/// The 1-based line of the first line that contains `needle`.
pub fn line_of(text: &str, needle: &str) -> Option<usize> {
    text.lines()
        .position(|line| line.contains(needle))
        .map(|at| at + 1)
}

/// The text of the file at `path`, when it is valid UTF-8 and not over 1 MiB.
pub fn read_text(path: &Path) -> Option<String> {
    fs::metadata(path)
        .ok()
        .filter(|meta| meta.len() <= MAX_TEXT)?;
    fs::read_to_string(path).ok()
}

/// Whether `path` names a source file of a plugin process.
pub fn is_source(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| SOURCE.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Runs `wp check`. `args` are the arguments after `check`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let project = match Project::open(args.positionals.first().map(Path::new)) {
        Ok(project) => project,
        Err(error) => return args.fail(&error),
    };
    let ci = args.flag("ci");
    if ci {
        style::plain();
    }
    let (report, permissions) = inspect(&project, args.winc().as_deref());
    let errors = report.count(Level::Error);
    let warnings = report.count(Level::Warning);
    let notes = report.count(Level::Note);
    if args.flag("json") {
        println!(
            "{}",
            json!({
                "plugin": project.id(),
                "findings": report.0.iter().map(finding_json).collect::<Vec<_>>(),
                "permissions": permissions.iter().map(Permission::json).collect::<Vec<_>>(),
                "errors": errors,
                "warnings": warnings,
            })
        );
    } else {
        print(&report, &permissions);
        println!(
            "\n  {}: {}, {}, {}\n",
            project.id(),
            counted(errors, "error"),
            counted(warnings, "warning"),
            counted(notes, "note")
        );
        if ci {
            annotate(&project, &report);
        }
    }
    if errors > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// Prints one annotation for each finding.
fn annotate(project: &Project, report: &Report) {
    for finding in report.findings() {
        let kind = match finding.level {
            Level::Error => ci::Kind::Error,
            Level::Warning => ci::Kind::Warning,
            Level::Note => ci::Kind::Notice,
        };
        let file = finding
            .file
            .as_ref()
            .map(|file| ci::relative(project, &project.folder.join(file)));
        ci::annotate(
            kind,
            file.as_deref(),
            finding.line,
            finding.code,
            &finding.message,
        );
    }
}

/// Runs every check on `project`. `winc` is the Winc program for its own checks, found in the
/// usual places when `None`.
pub fn inspect(project: &Project, winc: Option<&Path>) -> (Report, Vec<Permission>) {
    let mut report = Report::default();
    let winc_ran = winc_findings(winc, project, &mut report);
    let ctx = context(project, winc_ran);
    rules::registry(&ctx, &mut report);
    rules::versions(&ctx, &mut report);
    rules::locales(&ctx, &mut report);
    rules::files(&ctx, &mut report);
    rules::patterns(&ctx, &mut report);
    rules::code(&ctx, &mut report);
    notices::run(&ctx, &mut report);
    scan::run(&ctx, &mut report);
    official::validate(project, &mut report);
    let permissions = audit::permissions(project);
    (report, permissions)
}

/// What the checks look at in `project`.
pub fn context(project: &Project, winc_ran: bool) -> Ctx<'_> {
    let text = fs::read_to_string(project.folder.join("plugin.json")).unwrap_or_default();
    let mut tree = Vec::new();
    walk(&project.folder, "", &mut tree);
    tree.sort_by(|a, b| a.path.cmp(&b.path));
    Ctx {
        project,
        text,
        tree,
        winc_ran,
    }
}

/// Collects the files under `folder` into `out`, skipping the vendored folders. Links are
/// recorded and not followed.
fn walk(folder: &Path, prefix: &str, out: &mut Vec<Entry>) {
    let Ok(dir) = fs::read_dir(folder) else {
        return;
    };
    for entry in dir.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if !meta.is_dir() {
            out.push(Entry {
                path,
                size: meta.len(),
                link: meta.is_symlink(),
            });
        } else if !VENDORED.contains(&name.as_str()) {
            walk(&entry.path(), &path, out);
        }
    }
}

/// Whether `message` is the warning of an older Winc about a member that the registry requires.
fn required_by_registry(message: &str) -> bool {
    ["manifestVersion", "type", "license"]
        .iter()
        .any(|key| message.starts_with(&format!("unknown key \"{key}\" is ignored")))
}

/// Runs the checks of Winc and adds its findings. Returns whether they ran.
fn winc_findings(winc: Option<&Path>, project: &Project, report: &mut Report) -> bool {
    let run = winc::find(winc).and_then(|winc| winc::check(&winc, &project.folder));
    let (status, text) = match run {
        Ok(result) => result,
        Err(error) => {
            report
                .add(
                    Level::Note,
                    "winc.not-run",
                    format!("The checks of Winc did not run: {error}"),
                )
                .docs("usage/cli/#check");
            return false;
        }
    };
    let unreadable = status.code() == Some(2);
    let folder = format!("{}/", project.folder.display());
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if SUMMARY.is_match(line) {
            continue;
        }
        let found = [(": error: ", Level::Error), (": warning: ", Level::Warning)]
            .into_iter()
            .filter_map(|(separator, level)| {
                line.find(separator).map(|at| (at, separator.len(), level))
            })
            .min_by_key(|(at, ..)| *at);
        let Some((at, length, level)) = found else {
            let level = if unreadable {
                Level::Error
            } else {
                Level::Note
            };
            report.add(level, "winc.check", line);
            continue;
        };
        let message = &line[at + length..];
        if required_by_registry(message) {
            continue;
        }
        let (file, number) = location(&line[..at]);
        let file = file.strip_prefix(&folder).unwrap_or(&file).to_owned();
        report.add(level, "winc.check", message).at(file, number);
    }
    true
}

/// Splits `file`, `file:line` or `file:line:column` into the file and the line.
fn location(text: &str) -> (String, Option<usize>) {
    let mut parts: Vec<&str> = text.split(':').collect();
    let mut numbers = Vec::new();
    while parts.len() > 1
        && let Some(number) = parts.last().and_then(|part| part.parse::<usize>().ok())
    {
        numbers.push(number);
        parts.pop();
    }
    (parts.join(":"), numbers.last().copied())
}

/// `count` and the noun in the singular or the plural, with the number in the accent color.
fn counted(count: usize, noun: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{} {noun}{plural}", style::accent(&count.to_string()))
}

pub fn finding_json(finding: &Finding) -> Value {
    let mut value = json!({
        "level": finding.level.name(),
        "code": finding.code,
        "message": finding.message,
    });
    if let Some(file) = &finding.file {
        value["file"] = json!(file);
    }
    if let Some(line) = finding.line {
        value["line"] = json!(line);
    }
    if let Some(page) = finding.docs {
        value["docs"] = json!(format!("{DOCS}{page}"));
    }
    value
}

fn print(report: &Report, permissions: &[Permission]) {
    let sections = [
        (
            Level::Error,
            "Errors",
            "These stop Winc or the registry from accepting the plugin.",
        ),
        (
            Level::Warning,
            "Warnings",
            "Allowed, but a reviewer or a user is likely to object.",
        ),
        (Level::Note, "Notes", "For your information."),
    ];
    for (level, title, explanation) in sections {
        let found: Vec<&Finding> = report
            .0
            .iter()
            .filter(|finding| finding.level == level)
            .collect();
        if found.is_empty() {
            continue;
        }
        style::section(title, explanation);
        for finding in found {
            println!("  {}  {}", style::bold(finding.code), finding.message);
            let place = match (&finding.file, finding.line) {
                (Some(file), Some(line)) => Some(format!("{file}:{line}")),
                (Some(file), None) => Some(file.clone()),
                _ => None,
            };
            if let Some(place) = place {
                println!("    {}", style::code(&place));
            }
            if let Some(page) = finding.docs {
                println!("    {}", style::dim(&format!("{DOCS}{page}")));
            }
        }
    }
    style::section(
        "Permissions",
        "What the user is asked to approve, and a narrower form when one would work.",
    );
    if permissions.is_empty() {
        println!("  {}", style::dim("The plugin declares no permissions."));
    }
    for permission in permissions {
        println!("  {}", style::bold(&permission.value.to_string()));
        println!(
            "    {}",
            style::dim(&format!("Allows: {}", permission.allows))
        );
        println!(
            "    {}",
            style::dim(&format!("Approval dialog: {}", permission.dialog))
        );
        if let Some(narrower) = &permission.narrower {
            println!("    Narrower: {narrower}");
        }
    }
}
