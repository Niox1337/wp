//! The smoke run: wp plays Winc and walks a process through the messages Winc sends.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::session::{Session, describe};
use super::watch::Watch;
use super::{Budget, Report, Workspace, capabilities, diff, measure, nodes};
use crate::project::Project;

/// How long a message of the process is waited for.
pub const WAIT: Duration = Duration::from_secs(5);
/// How long a process has to exit after `winc/exit`.
pub const EXIT_GRACE: Duration = Duration::from_secs(2);
/// How long the idle CPU time is measured.
const IDLE: Duration = Duration::from_secs(1);
/// The Winc version reported to the process.
const WINC_VERSION: &str = "0.3.601";
/// The lines of the large document sent to a process that follows documents, about 2.5 MB.
const LARGE_LINES: usize = 208_000;

/// The outcome of a step: an error stops the run, a message marks the step failed.
type Step = Result<Option<String>, String>;

/// A failure was recorded that makes the rest of the run pointless.
struct Halt;

/// What `absorb` found in a message of the process.
enum Seen {
    Render(String),
    Response(u64),
    Other,
}

/// The `winc/initialize` notification for a plugin in `workspace`.
pub fn initialize(project: &Project, workspace: &Workspace) -> Value {
    let settings: serde_json::Map<String, Value> = project.manifest()["settings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|setting| setting["type"] != "secret")
        .filter_map(|setting| {
            Some((
                setting["key"].as_str()?.to_owned(),
                setting.get("default")?.clone(),
            ))
        })
        .collect();
    json!({
        "method": "winc/initialize",
        "params": {
            "protocol": 1,
            "version": WINC_VERSION,
            "plugin": project.id(),
            "locale": "en-US",
            "settings": settings,
            "workspace": { "path": workspace.root.to_string_lossy(), "remote": null },
            "capabilities": capabilities(),
        },
    })
}

/// Runs the smoke run of `command` and adds its checks and measurements to `report`. With
/// `snapshots` the snapshots of the pages are written instead of compared.
pub fn run(
    report: &mut Report,
    project: &Project,
    command: &[String],
    workspace: &Workspace,
    budget: &Budget,
    snapshots: bool,
) {
    let session = match Session::spawn(command, &project.folder) {
        Ok(session) => session,
        Err(error) => return report.add("starts the process", Some(error)),
    };
    let mut smoke = Smoke {
        report,
        session,
        project,
        workspace,
        pending: HashSet::new(),
        responses: HashMap::new(),
        nodes: HashMap::new(),
        problems: Vec::new(),
        stray: Vec::new(),
        number: 0,
        snapshots,
        watch: Watch::new(project, workspace, command),
    };
    let _ = smoke.flow();
    smoke.report.stderr = smoke.session.stderr_tail(20);
    smoke.watch.finish(smoke.report);
    drop(smoke);
    budget.check(report);
}

fn millis(duration: Duration) -> u64 {
    duration.as_millis() as u64
}

struct Smoke<'a> {
    report: &'a mut Report,
    session: Session,
    project: &'a Project,
    workspace: &'a Workspace,
    /// Ids of requests that wait for an answer.
    pending: HashSet<u64>,
    responses: HashMap<u64, Value>,
    /// The nodes of the last render of each page.
    nodes: HashMap<String, Vec<Value>>,
    /// Problems found in renders since the last `take_problems`.
    problems: Vec<String>,
    /// Answers of the process that match no request.
    stray: Vec<String>,
    /// The last page or document number handed out.
    number: u64,
    /// Whether the snapshots of the pages are written instead of compared.
    snapshots: bool,
    watch: Watch,
}

impl Smoke<'_> {
    fn flow(&mut self) -> Result<(), Halt> {
        let hello = initialize(self.project, self.workspace);
        self.step("answers an unknown request with error -32601", |smoke| {
            smoke.session.send(hello)?;
            let (response, _) = smoke.call("winc/unknown", json!({}))?;
            smoke.report.measurements.startup_ms = Some(millis(smoke.session.started.elapsed()));
            Ok((response["error"]["code"] != -32601)
                .then(|| format!("the answer is {}", compact(&response))))
        })?;
        let pages = self.project.manifest()["contributes"]["pages"]
            .as_array()
            .cloned();
        for entry in pages.iter().flatten() {
            self.page(entry)?;
        }
        self.documents()?;
        for action in self.actions() {
            self.step(format!("action {action}"), |smoke| {
                let started = Instant::now();
                let context = json!({ "source": "button", "target": "editor" });
                smoke.session.notify(
                    "winc/action",
                    json!({ "action": action, "context": context }),
                )?;
                smoke.sync(started)?;
                Ok(smoke.take_problems())
            })?;
        }
        let pid = self.session.pid();
        if let Some(before) = measure::cpu_ms(pid) {
            self.step("stays running while idle", |smoke| {
                smoke.pump(IDLE, |_| false)?;
                smoke.report.measurements.idle_cpu_ms =
                    measure::cpu_ms(pid).map(|after| after.saturating_sub(before));
                Ok(smoke.take_problems())
            })?;
        }
        self.robustness()?;
        self.step("exits within 2 seconds after winc/exit", |smoke| {
            smoke.session.notify("winc/exit", json!({}))?;
            Ok(match smoke.session.exit(EXIT_GRACE) {
                Some(status) if status.success() => None,
                Some(status) => Some(format!("the process exited with {}", describe(status))),
                None => Some("the process did not exit and was killed".to_owned()),
            })
        })
    }

    /// Opens a page, waits for its render, clicks its buttons and closes it.
    fn page(&mut self, entry: &Value) -> Result<(), Halt> {
        let Some(id) = entry["id"].as_str() else {
            return Ok(());
        };
        let tab = self.next_number();
        let mut params = json!({ "page": id, "tab": tab });
        let mut source = None;
        let opens = strings(&entry["opens"]);
        let setup = if !opens.is_empty() {
            self.workspace.sample(&opens).map(|path| {
                params["path"] = path.to_string_lossy().into();
                params["remote"] = Value::Null;
            })
        } else if entry["where"] == "preview" {
            self.preview(&entry["preview"], &mut params)
                .map(|document| source = Some(document))
        } else {
            Ok(())
        };
        if let Err(error) = setup {
            self.report.add(format!("page {id} opens"), Some(error));
            return Ok(());
        }
        self.step(format!("page {id} renders"), |smoke| {
            let started = Instant::now();
            if let Some(document) = &source {
                smoke
                    .session
                    .notify("winc/documentOpened", document.clone())?;
            }
            smoke.session.notify("winc/pageOpened", params)?;
            if smoke.pump(
                WAIT,
                |seen| matches!(seen, Seen::Render(page) if page == id),
            )? {
                smoke.record(started.elapsed());
                Ok(None)
            } else {
                Ok(Some(format!("no winc/render within {} s", WAIT.as_secs())))
            }
        })?;
        self.snapshot(id);
        if let Some(buttons) = self.nodes.get(id).map(|nodes| nodes::buttons(nodes)) {
            self.step(format!("page {id} nodes are valid"), |smoke| {
                Ok(smoke.take_problems())
            })?;
            for button in buttons {
                self.step(format!("click button {button} on page {id}"), |smoke| {
                    let started = Instant::now();
                    let click = json!({ "page": id, "tab": tab, "id": button });
                    let message = json!({ "method": "winc/click", "params": click });
                    smoke.report.coverage.sent(&message);
                    smoke.session.send(message)?;
                    smoke.sync(started)?;
                    Ok(smoke.take_problems())
                })?;
            }
        }
        self.step(format!("page {id} closes"), |smoke| {
            let started = Instant::now();
            smoke
                .session
                .notify("winc/pageClosed", json!({ "page": id, "tab": tab }))?;
            if let Some(document) = &source {
                smoke.session.notify(
                    "winc/documentClosed",
                    json!({ "document": document["document"] }),
                )?;
            }
            smoke.sync(started)?;
            Ok(smoke.take_problems())
        })
    }

    /// Adds the `preview` fields to `params` and returns the `winc/documentOpened` parameters
    /// of the previewed document.
    fn preview(&mut self, preview: &Value, params: &mut Value) -> Result<Value, String> {
        let patterns = strings(&preview["patterns"]);
        let language = strings(&preview["languages"])
            .into_iter()
            .next()
            .unwrap_or_else(|| "plaintext".to_owned());
        let (path, text) = if patterns.is_empty() {
            (Value::Null, "sample text\n".to_owned())
        } else {
            let path = self.workspace.sample(&patterns)?;
            let text = fs::read_to_string(&path).unwrap_or_default();
            (path.to_string_lossy().into(), text)
        };
        let document = self.next_number();
        params["path"] = path.clone();
        params["remote"] = Value::Null;
        params["preview"] = json!({ "document": document, "revision": 1, "language": language });
        Ok(opened(document, path, &language, &text))
    }

    /// Opens, changes and closes a sample document and asks for completion in it.
    fn documents(&mut self) -> Result<(), Halt> {
        let manifest = self.project.manifest();
        let completion = manifest
            .pointer("/main/completion")
            .filter(|value| value.is_object());
        let languages = strings(
            &completion.map_or(manifest["main"]["documents"].clone(), |value| {
                value["languages"].clone()
            }),
        );
        if languages.is_empty() {
            return Ok(());
        }
        let transform = completion.is_some_and(|value| value["transform"] == true);
        let language = if languages[0] == "*" {
            "plaintext"
        } else {
            &languages[0]
        };
        let document = self.next_number();
        self.step("document is opened and changed", |smoke| {
            let started = Instant::now();
            smoke.session.notify(
                "winc/documentOpened",
                opened(document, Value::Null, language, "sample text\n"),
            )?;
            let change = json!({
                "start": { "line": 1, "column": 1 },
                "end": { "line": 1, "column": 1 },
                "text": "x",
            });
            let changed = json!({
                "document": document,
                "revision": 2,
                "modified": true,
                "baseRevision": 1,
                "changes": [change],
            });
            smoke.session.notify("winc/documentChanged", changed)?;
            smoke.sync(started)?;
            Ok(smoke.take_problems())
        })?;
        if completion.is_some() {
            self.step("completion answers with items", |smoke| {
                let mut params = json!({
                    "document": document,
                    "revision": 2,
                    "position": { "line": 1, "column": 7 },
                    "trigger": "invoked",
                });
                if transform {
                    params["items"] = json!([]);
                }
                let (response, took) = smoke.call("winc/completion", params)?;
                smoke.record(took);
                Ok(completion_failure(&response))
            })?;
        }
        self.step("document is closed", |smoke| {
            let started = Instant::now();
            smoke
                .session
                .notify("winc/documentClosed", json!({ "document": document }))?;
            smoke.sync(started)?;
            Ok(smoke.take_problems())
        })?;
        let large = self.next_number();
        self.step("handles a document of 2.5 MB", |smoke| {
            let text = "sample text\n".repeat(LARGE_LINES);
            let params = opened(large, Value::Null, language, &text);
            smoke.session.notify("winc/documentOpened", params)?;
            smoke.call("winc/unknown", json!({}))?;
            smoke
                .session
                .notify("winc/documentClosed", json!({ "document": large }))?;
            smoke.call("winc/unknown", json!({}))?;
            Ok(smoke.take_problems())
        })
    }

    /// Sends a notification no version of the protocol defines, a request with members no version
    /// defines and a cancellation of a finished request, and checks that the process keeps working.
    fn robustness(&mut self) -> Result<(), Halt> {
        self.step("ignores an unknown notification", |smoke| {
            smoke.notify_and_settle("winc/futureNotification", json!({ "future": true }))
        })?;
        self.step("answers a request with unknown members", |smoke| {
            let extra = json!({ "futureMember": true });
            let (response, _) = smoke.call_with("winc/unknown", json!({ "future": 1 }), extra)?;
            Ok((response["error"]["code"] != -32601)
                .then(|| format!("the answer is {}", compact(&response))))
        })?;
        self.step("ignores $/cancelRequest of a finished request", |smoke| {
            smoke.notify_and_settle("$/cancelRequest", json!({ "id": 1 }))
        })
    }

    /// Sends a notification and waits until the process has handled it. Fails when the process
    /// answered it, and reports the problems of the messages the process sent.
    fn notify_and_settle(&mut self, method: &str, params: Value) -> Step {
        self.stray.clear();
        self.session.notify(method, params)?;
        self.call("winc/unknown", json!({}))?;
        if self.stray.is_empty() {
            return Ok(self.take_problems());
        }
        let stray = std::mem::take(&mut self.stray);
        Ok(Some(format!(
            "the process answered with {}",
            stray.join(", ")
        )))
    }

    /// Writes the snapshot of the page `id`, or compares the page with it when it exists.
    fn snapshot(&mut self, id: &str) {
        let Some(nodes) = self.nodes.get(id) else {
            return;
        };
        let tree = Value::Array(nodes.clone());
        let path = (self.project.tests_dir().join("snapshots")).join(format!("{id}.json"));
        if self.snapshots {
            let text = serde_json::to_string_pretty(&tree).unwrap_or_default() + "\n";
            let written = path
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, text))
                .err()
                .map(|error| format!("{}: {error}", path.display()));
            let name = format!("page {id} snapshot is written");
            return self.report.add_at(name, written, path);
        }
        let failure = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(saved) => diff::values("nodes", &saved, &tree),
                Err(error) => Some(format!("{}: {error}", path.display())),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => Some(format!("{}: {error}", path.display())),
        };
        let name = format!("page {id} matches its snapshot");
        self.report.add_at(name, failure, path);
    }

    /// The actions the manifest targets as `main:<plugin id>.<action>`.
    fn actions(&self) -> Vec<String> {
        fn walk(value: &Value, prefix: &str, found: &mut Vec<String>) {
            match value {
                Value::String(text) => {
                    if let Some(action) = text.strip_prefix(prefix)
                        && !found.iter().any(|known| known == action)
                    {
                        found.push(action.to_owned());
                    }
                }
                Value::Array(items) => items.iter().for_each(|item| walk(item, prefix, found)),
                Value::Object(map) => map.values().for_each(|item| walk(item, prefix, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        walk(
            self.project.manifest(),
            &format!("main:{}.", self.project.id()),
            &mut found,
        );
        found
    }

    /// Runs `run` and records its result as the check `name`.
    fn step(
        &mut self,
        name: impl Into<String>,
        run: impl FnOnce(&mut Self) -> Step,
    ) -> Result<(), Halt> {
        let outcome = run(self);
        if let Some(mb) = measure::memory_mb(self.session.pid()) {
            let peak = &mut self.report.measurements.memory_mb;
            *peak = Some(peak.map_or(mb, |peak| peak.max(mb)));
        }
        self.watch.sample(self.session.pid());
        match outcome {
            Ok(failure) => {
                self.report.add(name, failure);
                Ok(())
            }
            Err(error) => {
                self.report.add(name, Some(error));
                Err(Halt)
            }
        }
    }

    /// Sends a request and waits for its answer. Returns the answer and the time it took.
    fn call(&mut self, method: &str, params: Value) -> Result<(Value, Duration), String> {
        self.call_with(method, params, json!({}))
    }

    /// Like `call`, with the members of the object `extra` added to the request.
    fn call_with(
        &mut self,
        method: &str,
        params: Value,
        extra: Value,
    ) -> Result<(Value, Duration), String> {
        let started = Instant::now();
        let id = self.session.request(method, params, extra)?;
        self.pending.insert(id);
        if !self.pump(
            WAIT,
            |seen| matches!(seen, Seen::Response(got) if *got == id),
        )? {
            return Err(format!("no answer to {method} within {} s", WAIT.as_secs()));
        }
        Ok((
            self.responses.remove(&id).unwrap_or_default(),
            started.elapsed(),
        ))
    }

    /// Waits until the process has handled everything sent since `started`, by sending a request
    /// it answers after the earlier messages, and records how long that took.
    fn sync(&mut self, started: Instant) -> Result<(), String> {
        self.call("winc/unknown", json!({}))?;
        self.record(started.elapsed());
        Ok(())
    }

    fn record(&mut self, took: Duration) {
        let slowest = &mut self.report.measurements.answer_ms;
        *slowest = Some(slowest.map_or(millis(took), |slowest| slowest.max(millis(took))));
    }

    fn next_number(&mut self) -> u64 {
        self.number += 1;
        self.number
    }

    fn take_problems(&mut self) -> Option<String> {
        let problems = std::mem::take(&mut self.problems);
        (!problems.is_empty()).then(|| problems.join("\n"))
    }

    /// Handles messages of the process until `want` accepts one or `wait` has passed.
    /// Returns whether `want` accepted one.
    fn pump(&mut self, wait: Duration, want: impl Fn(&Seen) -> bool) -> Result<bool, String> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(message) = self.session.recv(left)? else {
                return Ok(false);
            };
            self.check_size(&message);
            self.report.coverage.received(&message);
            if want(&self.absorb(&message)) {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Ok(false);
            }
        }
    }

    /// Records a problem when the last message of the process is longer than its limit.
    fn check_size(&mut self, message: &Value) {
        let method = message["method"].as_str();
        let large = method.is_some_and(|method| {
            capabilities()["largeMessages"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|known| known == method))
        });
        let key = if large { "message" } else { "messageOther" };
        let (length, limit) = (self.session.last_len, nodes::limit(key));
        if length > limit {
            let name = method.map_or("a response".to_owned(), str::to_owned);
            self.problems.push(format!(
                "{name} has {length} bytes, over the limit {key} of {limit}"
            ));
        }
    }

    /// Answers a request of the process or records a notification.
    fn absorb(&mut self, message: &Value) -> Seen {
        if message["jsonrpc"] != "2.0" {
            self.report.warn(
                "a message of the process has no jsonrpc field with the value 2.0".to_owned(),
            );
        }
        let params = &message["params"];
        let id = message.get("id").filter(|id| !id.is_null());
        match (message["method"].as_str(), id) {
            (Some(method), Some(id)) => self.answer(method, id, params),
            (Some("winc/render"), None) => {
                let page = params["page"].as_str().unwrap_or_default().to_owned();
                for problem in nodes::check_render(params) {
                    self.problems.push(format!("page {page}: {problem}"));
                }
                let list = params["nodes"].as_array().cloned().unwrap_or_default();
                self.nodes.insert(page.clone(), list);
                return Seen::Render(page);
            }
            (Some("winc/update"), None) => {
                for problem in nodes::check_update(params) {
                    self.problems
                        .push(format!("update of {}: {problem}", params["id"]));
                }
            }
            (Some("winc/notify"), None) => {
                self.report
                    .notices
                    .push(params["message"].as_str().unwrap_or_default().to_owned());
            }
            (Some(method), None) => {
                let known = capabilities()["notifications"]
                    .as_array()
                    .is_some_and(|known| known.iter().any(|name| name == method));
                if !known {
                    self.report.warn(format!(
                        "the process sent {method}, which Winc does not know"
                    ));
                }
            }
            (None, Some(id)) => {
                if let Some(id) = id.as_u64().filter(|id| self.pending.remove(id)) {
                    self.responses.insert(id, message.clone());
                    return Seen::Response(id);
                }
                self.report.warn(format!(
                    "the process answered with the id {id}, which matches no request"
                ));
                self.stray.push(compact(message));
            }
            (None, None) => {
                self.report
                    .warn("a message of the process has neither a method nor an id".to_owned());
                self.stray.push(compact(message));
            }
        }
        Seen::Other
    }

    fn answer(&mut self, method: &str, id: &Value, params: &Value) {
        if !(id.is_i64() || id.as_str().is_some_and(|text| text.len() <= 1024)) {
            return self
                .report
                .warn(format!("a request of the process has the invalid id {id}"));
        }
        let outcome = if method == "winc/readFile" {
            self.read_file(params)
        } else {
            self.report.warn(format!(
                "the process sent {method}, which wp test does not answer"
            ));
            Err((-32007, "wp test does not answer this request".to_owned()))
        };
        let reply = match outcome {
            Ok(result) => json!({ "id": id, "result": result }),
            Err((code, message)) => {
                json!({ "id": id, "error": { "code": code, "message": message } })
            }
        };
        // A closed pipe shows up as an error of the next read.
        let _ = self.session.send(reply);
    }

    /// Reads a whole file of the workspace as text.
    fn read_file(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        if ["offset", "length", "unsaved", "staged"]
            .iter()
            .any(|key| !params[*key].is_null())
        {
            self.report.warn("the process sent winc/readFile with chunks or other options, which wp test does not answer".to_owned());
            return Err((-32007, "wp test reads whole files only".to_owned()));
        }
        if !params["remote"].is_null() {
            return Err((-32006, "remote files are not available".to_owned()));
        }
        let path = params["path"]
            .as_str()
            .ok_or((-32602, "path is missing".to_owned()))?;
        let path = Path::new(path)
            .canonicalize()
            .map_err(|error| (-32007, error.to_string()))?;
        if !path.starts_with(&self.workspace.root) {
            return Err((
                -32010,
                "The plugin does not have permission for this request.".to_owned(),
            ));
        }
        let bytes = fs::read(&path).map_err(|error| (-32007, error.to_string()))?;
        match String::from_utf8(bytes) {
            Ok(text) => Ok(json!({ "text": text })),
            Err(_) => Err((-32007, "wp test reads UTF-8 text only".to_owned())),
        }
    }
}

/// The parameters of `winc/documentOpened` for a sample document.
fn opened(document: u64, path: Value, language: &str, text: &str) -> Value {
    let name = path
        .as_str()
        .and_then(|path| Path::new(path).file_name()?.to_str())
        .unwrap_or("sample");
    json!({
        "document": document,
        "revision": 1,
        "name": name,
        "path": path,
        "remote": null,
        "language": language,
        "readOnly": false,
        "modified": false,
        "text": text,
    })
}

/// What is wrong with the answer to `winc/completion`.
fn completion_failure(response: &Value) -> Option<String> {
    if let Some(error) = response.get("error") {
        return Some(format!("answered with the error {error}"));
    }
    let Some(items) = response["result"]["items"].as_array() else {
        return Some(format!(
            "the result has no items array: {}",
            compact(&response["result"])
        ));
    };
    let unnamed = items
        .iter()
        .position(|item| item["label"].as_str().is_none_or(str::is_empty))?;
    Some(format!("items[{unnamed}] has no label"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// `value` as JSON text of at most 500 characters.
pub fn compact(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(500) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}
