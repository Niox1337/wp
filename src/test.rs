//! `wp test`: plays Winc for the process of a code plugin and reports how it behaves.

mod coverage;
mod declared;
mod diff;
mod formatted;
mod measure;
mod nodes;
mod patterns;
mod scenario;
mod session;
mod smoke;
mod snippet;
mod watch;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::OnceLock;

use serde_json::{Value, json};

use crate::args::{self, Spec};
use crate::build;
use crate::ci;
use crate::project::{Kind, Project};
use crate::style;

pub const SPEC: Spec = Spec {
    usage: "wp test [FOLDER] [--snapshots] [--ci]",
    positionals: 1,
    flags: &[("snapshots", false), ("ci", false)],
    help,
};

/// What the process of a code plugin is held to when `wp.toml` says nothing.
const DEFAULT_BUDGET: Budget = Budget {
    startup_ms: 1000,
    answer_ms: 250,
    memory_mb: 200,
    idle_cpu_ms: 50,
};

fn help() -> String {
    args::help(
        "wp test",
        "play Winc for the process of a code plugin and test what the manifest declares",
        SPEC.usage,
        &[
            (
                "Smoke run",
                "The plugin is built like wp build, started, and sent winc/initialize. Then wp opens each\n\
                 page, waits for its render, checks the nodes, clicks every button and closes the page. It\n\
                 opens, changes and closes a document and asks for completion when the manifest follows\n\
                 documents or completes, sends every main: action, answers an unknown request, and asks the\n\
                 process to exit. Requests of the process for winc/readFile are answered from\n\
                 tests/<plugin folder>/project when it exists, otherwise from a temporary folder.",
            ),
            (
                "Scenarios",
                "Every *.json in <repository root>/tests/<plugin folder>/ is a scenario run against a\n\
                 fresh process after winc/initialize:\n\
                 \n\
                 \x20 { \"name\": \"hello\", \"steps\": [\n\
                 \x20   { \"send\": { \"method\": \"winc/pageOpened\", \"params\": { \"page\": \"main\", \"tab\": 1 } } },\n\
                 \x20   { \"expect\": { \"method\": \"winc/render\", \"params\": { \"tab\": 1, \"nodes\": \"$any\" } } }\n\
                 \x20 ] }\n\
                 \n\
                 send writes a message (jsonrpc is added when missing). expect takes the next message of the\n\
                 process and passes when it has every given field, where \"$any\" matches any value and arrays\n\
                 must match in length. The process gets 5 seconds to send it.",
            ),
            (
                "Robustness",
                "The smoke run also sends a document of about 2.5 MB when the plugin follows documents, a\n\
                 notification no Winc version defines, a request with members no version defines and a\n\
                 $/cancelRequest for a request that is finished. The process must keep working and must not\n\
                 answer a notification. A message or render tree of the process over a limit of\n\
                 capabilities.limits fails the check and names the limit.",
            ),
            (
                "Runtime red lines",
                "While the process runs, wp samples its open network connections and the files it holds open\n\
                 for writing, including those of its child processes, and fails naming each connection to\n\
                 another machine and each file outside the test project and the temporary folder. A plugin\n\
                 with the file permission of scope all is not failed for files. Sampling uses lsof on macOS\n\
                 and /proc on Linux, and is skipped on Windows.",
            ),
            (
                "Snapshots",
                "--snapshots writes the node tree of each page, as it was right after the page opened, to\n\
                 tests/<plugin folder>/snapshots/<page>.json. Every later run compares the page with its\n\
                 snapshot when the file exists and fails with the differences. Run it again with --snapshots\n\
                 to accept new trees.",
            ),
            (
                "Declared contributions",
                "These run for every plugin, code or declarative. Every snippet body parses and expands, every\n\
                 command has its program on the PATH, and every language server whose program is installed\n\
                 answers initialize and exits after shutdown. A check is skipped, not failed, when the program\n\
                 is not installed and the manifest requires it. Commands are never run. More files in\n\
                 tests/<plugin folder>/ add checks:\n\
                 \n\
                 \x20 formatters/<language>/<name>.in.<ext> and <name>.out.<ext>\n\
                 \x20   The fixer and then the formatter of the language run on the .in file as Winc runs them.\n\
                 \x20   Their output must equal the .out file.\n\
                 \x20 patterns/<pattern id>.txt and <pattern id>.json\n\
                 \x20   The named pattern of problemPatterns runs over the .txt output. The .json file is the\n\
                 \x20   array of problems that must be found, each\n\
                 \x20   { \"file\": \"a.c\", \"line\": 3, \"column\": 1, \"severity\": \"error\", \"message\": \"...\" }\n\
                 \x20   with the column 1 when the pattern has none and the severity error, warning,\n\
                 \x20   information or hint.",
            ),
            (
                "Not exercised",
                "The report ends with what no test reached: buttons that appeared but were never clicked,\n\
                 commands, and formatters and problem patterns without files. This is not a failure.",
            ),
            (
                "Continuous integration",
                "--ci turns colors off and, after the normal text, prints one GitHub annotation line for each\n\
                 failure, warning and skipped check. Files are relative to the repository root. The exit code\n\
                 does not change, and nothing extra is printed with --json.",
            ),
            (
                "Budget",
                "Startup 1000 ms, slowest answer 250 ms, memory 200 MB and idle CPU 50 ms in one second.\n\
                 Change them in the wp.toml at the repository root:\n\
                 \n\
                 \x20 [plugins.<plugin folder>.budget]\n\
                 \x20 startup_ms = 1000\n\
                 \x20 answer_ms = 250\n\
                 \x20 memory_mb = 200\n\
                 \x20 idle_cpu_ms = 50",
            ),
        ],
    )
}

/// One line of the report. A check passed when it has no failure.
pub struct Check {
    pub name: String,
    pub failure: Option<String>,
    /// The file the check is about.
    pub file: Option<PathBuf>,
}

/// What was measured during the smoke run. A value is `None` when it was not measured.
#[derive(Default)]
pub struct Measurements {
    pub startup_ms: Option<u64>,
    pub answer_ms: Option<u64>,
    pub memory_mb: Option<f64>,
    pub idle_cpu_ms: Option<u64>,
}

/// Everything `wp test` found out.
#[derive(Default)]
pub struct Report {
    pub checks: Vec<Check>,
    pub scenarios: Vec<Check>,
    /// Checks that could not run, with the reason.
    pub skipped: Vec<(String, String)>,
    pub measurements: Measurements,
    pub warnings: Vec<String>,
    /// The texts of the `winc/notify` notifications of the process.
    pub notices: Vec<String>,
    /// The last lines the process wrote to standard error.
    pub stderr: Vec<String>,
    coverage: coverage::Coverage,
    /// What no test exercised.
    pub missing: Vec<String>,
}

impl Report {
    pub fn add(&mut self, name: impl Into<String>, failure: Option<String>) {
        self.checks.push(Check {
            name: name.into(),
            failure,
            file: None,
        });
    }

    /// Adds a check about `file`.
    pub fn add_at(&mut self, name: impl Into<String>, failure: Option<String>, file: PathBuf) {
        self.checks.push(Check {
            name: name.into(),
            failure,
            file: Some(file),
        });
    }

    /// Notes a check that could not run.
    pub fn skip(&mut self, name: impl Into<String>, reason: impl Into<String>) {
        self.skipped.push((name.into(), reason.into()));
    }

    pub fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) {
            self.warnings.push(message);
        }
    }

    pub fn failed(&self) -> usize {
        let failed = |checks: &[Check]| {
            checks
                .iter()
                .filter(|check| check.failure.is_some())
                .count()
        };
        failed(&self.checks) + failed(&self.scenarios)
    }
}

/// The limits the measurements are held to.
pub struct Budget {
    startup_ms: u64,
    answer_ms: u64,
    memory_mb: u64,
    idle_cpu_ms: u64,
}

impl Budget {
    /// The defaults with the values of `[plugins.<plugin folder>.budget]` in the `wp.toml` at
    /// the repository root.
    fn load(project: &Project) -> Result<Self, String> {
        let mut budget = DEFAULT_BUDGET;
        let path = project.root.join("wp.toml");
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(budget),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        let table: toml::Table = text
            .parse()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let name = project
            .folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let Some(entry) = table
            .get("plugins")
            .and_then(|plugins| plugins.get(&*name))
            .and_then(|plugin| plugin.get("budget"))
        else {
            return Ok(budget);
        };
        let problem =
            |message: String| format!("{}: [plugins.{name}.budget] {message}", path.display());
        for (key, value) in entry
            .as_table()
            .ok_or_else(|| problem("must be a table".to_owned()))?
        {
            let slot = match key.as_str() {
                "startup_ms" => &mut budget.startup_ms,
                "answer_ms" => &mut budget.answer_ms,
                "memory_mb" => &mut budget.memory_mb,
                "idle_cpu_ms" => &mut budget.idle_cpu_ms,
                other => return Err(problem(format!("has the unknown key {other}"))),
            };
            *slot = value
                .as_integer()
                .and_then(|number| u64::try_from(number).ok())
                .ok_or_else(|| problem(format!("{key} must be a whole number")))?;
        }
        Ok(budget)
    }

    /// Adds a check for every measurement.
    fn check(&self, report: &mut Report) {
        let measured = &report.measurements;
        let rows = [
            (
                "startup",
                measured.startup_ms.map(|ms| ms as f64),
                self.startup_ms,
                "ms",
            ),
            (
                "slowest answer",
                measured.answer_ms.map(|ms| ms as f64),
                self.answer_ms,
                "ms",
            ),
            ("peak memory", measured.memory_mb, self.memory_mb, "MB"),
            (
                "idle CPU",
                measured.idle_cpu_ms.map(|ms| ms as f64),
                self.idle_cpu_ms,
                "ms",
            ),
        ];
        let checks: Vec<(String, Option<String>)> = rows
            .into_iter()
            .filter_map(|(name, value, limit, unit)| {
                let value = value?;
                let over = value > limit as f64;
                Some((
                    format!("{name} within {limit} {unit}"),
                    over.then(|| format!("{name} is {} {unit}", number(value))),
                ))
            })
            .collect();
        for (name, failure) in checks {
            report.add(name, failure);
        }
    }
}

/// The folder the process sees as the workspace and reads files from.
pub struct Workspace {
    /// The canonical path of the folder.
    pub root: PathBuf,
    /// Whether wp made the folder and removes it again.
    owned: bool,
}

impl Workspace {
    /// `tests/<plugin folder>/project` when it exists, otherwise a new temporary folder.
    fn open(project: &Project) -> Result<Self, String> {
        let provided = project.tests_dir().join("project");
        let (root, owned) = if provided.is_dir() {
            (provided, false)
        } else {
            (
                std::env::temp_dir().join(format!("wp-test-{}", std::process::id())),
                true,
            )
        };
        fs::create_dir_all(&root).map_err(|error| format!("{}: {error}", root.display()))?;
        let root = root
            .canonicalize()
            .map_err(|error| format!("{}: {error}", root.display()))?;
        Ok(Self { root, owned })
    }

    /// A file in the workspace whose name matches one of the `patterns`. A temporary workspace
    /// gets a sample file, a provided one must already have a match.
    fn sample(&self, patterns: &[String]) -> Result<PathBuf, String> {
        if !self.owned {
            return find(&self.root, patterns, 4).ok_or_else(|| {
                format!(
                    "{} has no file that matches {}",
                    self.root.display(),
                    patterns.join(", ")
                )
            });
        }
        let name = patterns[0].replace('*', "sample").replace('?', "x");
        let path = self.root.join(name);
        fs::write(&path, "sample text\n")
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.owned {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

/// The first file under `dir`, at most `depth` folders deep, whose name matches a pattern.
fn find(dir: &std::path::Path, patterns: &[String], depth: usize) -> Option<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    let name = |path: &PathBuf| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    entries
        .iter()
        .find(|path| {
            path.is_file()
                && patterns
                    .iter()
                    .any(|pattern| glob(pattern.as_bytes(), name(path).as_bytes()))
        })
        .cloned()
        .or_else(|| {
            if depth == 0 {
                return None;
            }
            let mut folders = entries
                .iter()
                .filter(|path| path.is_dir() && !name(path).starts_with('.'));
            folders.find_map(|folder| find(folder, patterns, depth - 1))
        })
}

/// Whether `name` matches `pattern`, where `*` is any run of characters and `?` is one.
fn glob(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|skip| glob(rest, &name[skip..])),
        Some((b'?', rest)) => !name.is_empty() && glob(rest, &name[1..]),
        Some((byte, rest)) => name.first() == Some(byte) && glob(rest, &name[1..]),
    }
}

/// What Winc reports in `capabilities` of `winc/initialize`.
pub fn capabilities() -> &'static Value {
    static CAPABILITIES: OnceLock<Value> = OnceLock::new();
    CAPABILITIES.get_or_init(|| {
        serde_json::from_str(include_str!("test/capabilities.json"))
            .expect("capabilities.json is JSON")
    })
}

/// Runs the tests of `project`: the smoke run and the scenarios for a code plugin, and the checks of
/// the declared contributions. With `text` the heading is printed and the output of the build goes
/// to standard output.
pub fn execute(project: &Project, text: bool) -> Result<Report, String> {
    execute_with(project, text, false)
}

/// Like [`execute`]. With `snapshots` the snapshots of the pages are written instead of compared.
fn execute_with(project: &Project, text: bool, snapshots: bool) -> Result<Report, String> {
    let mut report = Report::default();
    if text {
        style::section(
            "Test",
            &format!(
                "{} {} in {}",
                project.name(),
                project.version(),
                build::shown(&project.folder)
            ),
        );
    }
    if project.kind() == Kind::Code {
        let budget = Budget::load(project)?;
        let workspace = Workspace::open(project)?;
        match build::build(project, !text) {
            Ok(built) => {
                report.add("builds", None);
                let command = &built.command;
                smoke::run(
                    &mut report,
                    project,
                    command,
                    &workspace,
                    &budget,
                    snapshots,
                );
                scenario::run_all(&mut report, project, command, &workspace);
            }
            Err(error) => report.add("builds", Some(error)),
        }
    }
    declared::run(&mut report, project);
    report.missing = report.coverage.missing(project);
    Ok(report)
}

/// Runs `wp test`. `args` are the arguments after `test`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let project = match Project::open(args.positionals.first().map(std::path::Path::new)) {
        Ok(project) => project,
        Err(error) => return args.fail(&error),
    };
    let json = args.flag("json");
    let ci = args.flag("ci");
    if ci {
        style::plain();
    }
    let report = match execute_with(&project, !json, args.flag("snapshots")) {
        Ok(report) => report,
        Err(error) => return args.fail(&error),
    };
    if json {
        print_json(&project, &report);
    } else {
        print_text(&report);
        if ci {
            annotate(&project, &report);
        }
    }
    if report.failed() == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Prints one annotation for each failure, warning and skipped check.
fn annotate(project: &Project, report: &Report) {
    for check in report.checks.iter().chain(&report.scenarios) {
        if let Some(detail) = &check.failure {
            let file = check.file.as_ref().map(|file| ci::relative(project, file));
            ci::annotate(ci::Kind::Error, file.as_deref(), None, &check.name, detail);
        }
    }
    for warning in &report.warnings {
        ci::annotate(ci::Kind::Warning, None, None, "warning", warning);
    }
    for (name, reason) in &report.skipped {
        ci::annotate(ci::Kind::Notice, None, None, name, reason);
    }
}

fn print_json(project: &Project, report: &Report) {
    let check = |check: &Check| json!({ "name": check.name, "passed": check.failure.is_none(), "detail": check.failure });
    let measured = &report.measurements;
    println!(
        "{}",
        json!({
            "plugin": project.id(),
            "checks": report.checks.iter().map(check).collect::<Vec<_>>(),
            "scenarios": report.scenarios.iter().map(check).collect::<Vec<_>>(),
            "skipped": report.skipped.iter().map(|(name, reason)| json!({ "name": name, "reason": reason })).collect::<Vec<_>>(),
            "measurements": {
                "startupMs": measured.startup_ms,
                "slowestAnswerMs": measured.answer_ms,
                "peakMemoryMb": measured.memory_mb,
                "idleCpuMs": measured.idle_cpu_ms,
            },
            "warnings": report.warnings,
            "notices": report.notices,
            "notExercised": report.missing,
            "passed": report.failed() == 0,
        })
    );
}

fn print_text(report: &Report) {
    let print = |checks: &[Check]| {
        for check in checks {
            match &check.failure {
                None => println!("  {} {}", style::ok("✓"), check.name),
                Some(detail) => {
                    println!("  {} {}", style::error("✗"), check.name);
                    for line in detail.lines() {
                        println!("      {}", style::dim(line));
                    }
                }
            }
        }
    };
    println!();
    print(&report.checks);
    if !report.scenarios.is_empty() {
        style::section("Scenarios", "");
        print(&report.scenarios);
    }
    let measured = &report.measurements;
    let rows = [
        ("startup", measured.startup_ms.map(|ms| ms as f64), "ms"),
        (
            "slowest answer",
            measured.answer_ms.map(|ms| ms as f64),
            "ms",
        ),
        ("peak memory", measured.memory_mb, "MB"),
        ("idle CPU", measured.idle_cpu_ms.map(|ms| ms as f64), "ms"),
    ];
    if rows.iter().any(|(_, value, _)| value.is_some()) {
        style::section("Measurements", "");
        for (name, value, unit) in rows {
            if let Some(value) = value {
                println!(
                    "  {}{} {unit}",
                    style::pad(name, 15),
                    style::accent(&number(value))
                );
            }
        }
    }
    if !report.skipped.is_empty() {
        style::section("Skipped", "");
        for (name, reason) in &report.skipped {
            println!("  {} {}", style::dim("-"), name);
            println!("      {}", style::dim(reason));
        }
    }
    for (title, lines) in [
        ("Warnings", &report.warnings),
        ("Notices of the process", &report.notices),
        ("Not exercised", &report.missing),
    ] {
        if !lines.is_empty() {
            style::section(title, "");
            lines.iter().for_each(|line| println!("  {line}"));
        }
    }
    let failed = report.failed();
    if report.checks.iter().any(|check| check.failure.is_some()) && !report.stderr.is_empty() {
        style::section("Standard error of the process", "The last lines it wrote.");
        report
            .stderr
            .iter()
            .for_each(|line| println!("  {}", style::dim(line)));
    }
    let total = report.checks.len() + report.scenarios.len();
    println!();
    if total == 0 {
        println!("  {}", style::dim("Nothing to test."));
    } else if failed == 0 {
        println!("  {}", style::ok(&format!("All {total} checks passed.")));
    } else {
        println!(
            "  {}",
            style::error(&format!("{failed} of {total} checks failed."))
        );
    }
    println!();
}

/// `value` without decimals when it is whole, otherwise with one.
fn number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}
