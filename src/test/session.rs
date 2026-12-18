//! A plugin process and the framed JSON-RPC messages exchanged with it.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::lang::{t, tf};

/// What the reader thread found on standard output.
enum Event {
    /// A message and the length of its body in bytes.
    Message(Value, usize),
    /// The stream broke the frame format, so no further message can be found.
    Broken(String),
    Closed,
}

/// How long the process has to take a message from its standard input.
const WRITE: Duration = Duration::from_secs(10);

/// The thread that writes to standard input: it takes a frame and reports when it is written.
/// Dropping it closes standard input.
struct Writer {
    frames: Sender<String>,
    written: Receiver<io::Result<()>>,
}

/// A running plugin process.
pub struct Session {
    child: Child,
    stdin: Option<Writer>,
    events: Receiver<Event>,
    stderr: Arc<Mutex<Vec<String>>>,
    /// When the process was started.
    pub started: Instant,
    /// The length of the body of the message `recv` returned last.
    pub last_len: usize,
    next_id: u64,
}

impl Session {
    /// Starts `command` in `folder` with `NO_COLOR=1`, the way Winc does.
    pub fn spawn(command: &[String], folder: &Path) -> Result<Self, String> {
        Self::spawn_with(command, folder, &[])
    }

    /// Starts `command` like [`Session::spawn`] with the environment variables `env` added.
    pub fn spawn_with(
        command: &[String],
        folder: &Path,
        env: &[(String, String)],
    ) -> Result<Self, String> {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .current_dir(folder)
            .env("NO_COLOR", "1")
            .envs(env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                tf!(
                    "cannot start {}: {error}",
                    "无法启动 {}：{error}",
                    command[0]
                )
            })?;
        let started = Instant::now();
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let (frames, next) = mpsc::channel::<String>();
        let (done, written) = mpsc::channel();
        thread::spawn(move || {
            for frame in next {
                let result = (stdin.write_all(frame.as_bytes())).and_then(|()| stdin.flush());
                if done.send(result).is_err() {
                    return;
                }
            }
        });
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let event = match read_frame(&mut reader) {
                    Ok(Some((message, length))) => Event::Message(message, length),
                    Ok(None) => Event::Closed,
                    Err(error) => Event::Broken(error),
                };
                let last = !matches!(event, Event::Message(..));
                if sender.send(event).is_err() || last {
                    return;
                }
            }
        });
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&lines);
        thread::spawn(move || {
            for line in BufReader::new(stderr).split(b'\n').flatten() {
                let line = String::from_utf8_lossy(&line).trim_end().to_owned();
                if !line.is_empty() {
                    sink.lock().expect("stderr lock").push(line);
                }
            }
        });
        Ok(Self {
            child,
            stdin: Some(Writer { frames, written }),
            events,
            stderr: lines,
            started,
            last_len: 0,
            next_id: 0,
        })
    }

    /// The process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Writes `message` as one frame, adding `jsonrpc` when it is missing. Fails when the process
    /// does not take it within [`WRITE`].
    pub fn send(&mut self, mut message: Value) -> Result<(), String> {
        if let Some(map) = message.as_object_mut() {
            map.entry("jsonrpc").or_insert_with(|| json!("2.0"));
        }
        let body = message.to_string();
        let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
        let stdin =
            (self.stdin.as_ref()).ok_or(t!("standard input is closed", "标准输入已关闭"))?;
        // A frame the thread cannot take makes the receive below fail.
        let _ = stdin.frames.send(frame);
        match stdin.written.recv_timeout(WRITE) {
            Ok(result) => result.map_err(|error| {
                tf!(
                    "cannot write to the process: {error}",
                    "无法写入进程：{error}"
                )
            }),
            Err(RecvTimeoutError::Timeout) => Err(tf!(
                "the process did not read its standard input for {} s",
                "进程在 {} 秒内没有读取标准输入",
                WRITE.as_secs()
            )),
            Err(RecvTimeoutError::Disconnected) => {
                Err(t!("standard input is closed", "标准输入已关闭").to_owned())
            }
        }
    }

    /// Sends a notification.
    pub fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send(json!({ "method": method, "params": params }))
    }

    /// Sends a request with a new id and returns the id. The members of the object `extra`
    /// are added to the message itself.
    pub fn request(&mut self, method: &str, params: Value, extra: Value) -> Result<u64, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if let (Some(map), Value::Object(extra)) = (message.as_object_mut(), extra) {
            map.extend(extra);
        }
        self.send(message)?;
        Ok(id)
    }

    /// The next message of the process, or `None` when `wait` passes first. A broken frame
    /// stream or an exit is an error.
    pub fn recv(&mut self, wait: Duration) -> Result<Option<Value>, String> {
        match self.events.recv_timeout(wait) {
            Ok(Event::Message(message, length)) if message.is_object() => {
                self.last_len = length;
                Ok(Some(message))
            }
            Ok(Event::Message(message, _)) => Err(tf!(
                "a message is not a JSON object: {message}",
                "有一条消息不是 JSON 对象：{message}"
            )),
            Ok(Event::Broken(error)) => Err(error),
            Ok(Event::Closed) | Err(RecvTimeoutError::Disconnected) => Err(self.exit_reason()),
            Err(RecvTimeoutError::Timeout) => Ok(None),
        }
    }

    /// Closes standard input and waits `grace` for the process to exit, then kills it.
    /// Returns the exit status, or `None` when the process had to be killed.
    pub fn exit(&mut self, grace: Duration) -> Option<ExitStatus> {
        self.stdin = None;
        let deadline = Instant::now() + grace;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status);
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                return None;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The last `count` lines the process wrote to standard error.
    pub fn stderr_tail(&self, count: usize) -> Vec<String> {
        let lines = self.stderr.lock().expect("stderr lock");
        lines[lines.len().saturating_sub(count)..].to_vec()
    }

    fn exit_reason(&mut self) -> String {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    return tf!(
                        "the process exited with {}",
                        "进程已退出，{}",
                        describe(status)
                    );
                }
                _ if Instant::now() >= deadline => {
                    return t!("the process closed standard output", "进程关闭了标准输出")
                        .to_owned();
                }
                _ => thread::sleep(Duration::from_millis(5)),
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The exit code of `status`, or the signal that ended the process.
pub fn describe(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => tf!("code {code}", "退出码 {code}"),
        None => status.to_string(),
    }
}

/// Reads one frame and returns its body and the length of it. `None` means the stream ended
/// between frames.
fn read_frame(reader: &mut impl BufRead) -> Result<Option<(Value, usize)>, String> {
    let mut length: Option<usize> = None;
    let mut first = true;
    loop {
        let mut line = Vec::new();
        if reader
            .read_until(b'\n', &mut line)
            .map_err(|error| error.to_string())?
            == 0
        {
            return if first {
                Ok(None)
            } else {
                Err(t!(
                    "standard output ended inside a header",
                    "标准输出在消息头中途结束"
                )
                .to_owned())
            };
        }
        first = false;
        if line == b"\r\n" {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.strip_suffix("\r\n").unwrap_or(&text);
        let not_a_frame = || {
            tf!(
                "standard output holds text that is not a frame: {text:?}",
                "标准输出中有不属于帧的文本：{text:?}"
            )
        };
        if !line.ends_with(b"\r\n") {
            return Err(not_a_frame());
        }
        let (name, value) = text.split_once(':').ok_or_else(not_a_frame)?;
        if name.eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            if length.is_some() {
                return Err(t!(
                    "a frame has two Content-Length fields",
                    "一个帧有两个 Content-Length 字段"
                )
                .to_owned());
            }
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(tf!(
                    "Content-Length is not a number: {value:?}",
                    "Content-Length 不是数字：{value:?}"
                ));
            }
            length = Some(
                value
                    .parse()
                    .map_err(|_| t!("Content-Length is too large", "Content-Length 过大"))?,
            );
        }
    }
    let length = length.ok_or(t!("a frame has no Content-Length", "帧缺少 Content-Length"))?;
    let mut body = Vec::new();
    reader
        .by_ref()
        .take(length as u64)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() < length {
        return Err(tf!(
            "standard output ended inside a body of {length} bytes after {}",
            "标准输出在 {length} 字节的消息体中途结束，只读到 {} 字节",
            body.len()
        ));
    }
    let body = String::from_utf8(body)
        .map_err(|_| t!("a frame body is not UTF-8", "帧的消息体不是 UTF-8").to_owned())?;
    serde_json::from_str(&body)
        .map(|message| Some((message, length)))
        .map_err(|error| {
            tf!(
                "a frame body is not JSON: {error}",
                "帧的消息体不是 JSON：{error}"
            )
        })
}
