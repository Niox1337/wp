//! The process of a Winc code plugin.
//!
//! Winc starts this program the first time the plugin is needed and talks to it with JSON-RPC
//! 2.0 over standard input and output. Every message is a Content-Length header, a blank line
//! and a JSON body, the same framing as the Language Server Protocol. Text written to standard
//! error appears in the plugin's output log ("Show Output" in the command palette).

@@if page|documents
use std::collections::HashMap;
@@end
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

const NAME: &str = {{name}};

/// Reads one message, or returns `None` when Winc closes standard input.
fn read_message(input: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let mut body = vec![0; length?];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn write(mut message: Value) {
    message["jsonrpc"] = json!("2.0");
    let body = message.to_string();
    let mut out = io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}
@@if page|action

fn notify(method: &str, params: Value) {
    write(json!({ "method": method, "params": params }));
}
@@end

#[derive(Default)]
@@if page|documents
struct Plugin {
@@if page
    /// Open page instances by tab number, with the parameters of `winc/pageOpened`.
    pages: HashMap<u64, Value>,
    clicks: u64,
@@end
@@if documents
    /// Text documents Winc shares with the plugin: document id to name and revision.
    documents: HashMap<u64, (String, u64)>,
@@end
@@if viewer
    /// Requests sent to Winc that wait for an answer: request id to tab number.
    pending: HashMap<u64, u64>,
    /// The text of the file each viewer tab shows, once read.
    texts: HashMap<u64, String>,
    next_id: u64,
@@end
}
@@end
@@if !page
@@if !documents
struct Plugin {}
@@end
@@end

impl Plugin {
@@if viewer
    /// Sends a request to Winc and returns its id. The answer arrives later as a message.
    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        write(json!({ "id": self.next_id, "method": method, "params": params }));
        self.next_id
    }

@@end
@@if page
    /// Sends the whole content of one page. Winc draws the nodes with its own controls.
    fn render(&self, tab: u64) {
        let Some(page) = self.pages.get(&tab) else {
            return;
        };
        let mut nodes = vec![json!({ "type": "heading", "text": NAME })];
@@if viewer
        let path = page["path"].as_str().unwrap_or("A file on a remote host");
        let text = self
            .texts
            .get(&tab)
            .map_or("Reading the file...", String::as_str);
        nodes.push(json!({ "type": "text", "muted": true, "text": path }));
        let text: String = text.chars().take(2000).collect();
        nodes.push(json!({ "type": "code", "text": text }));
@@end
@@if preview
        let source = page["preview"]["document"].as_u64();
        if let Some((name, revision)) = source.and_then(|id| self.documents.get(&id)) {
            let text = format!("Previewing revision {revision} of {name}.");
            nodes.push(json!({ "type": "text", "text": text }));
        }
@@end
@@if documents
        let text = format!("Open documents followed: {}.", self.documents.len());
        nodes.push(json!({ "type": "text", "text": text }));
@@end
        let text = format!(
            "Clicks: {}. Edit src/main.rs to change this page.",
            self.clicks
        );
        nodes.push(json!({ "type": "text", "text": text }));
        nodes.push(json!({ "type": "button", "id": "click", "text": "Click me", "primary": true }));
        notify(
            "winc/render",
            json!({ "page": page["page"], "tab": tab, "nodes": nodes }),
        );
    }

    fn render_all(&self) {
        for tab in self.pages.keys() {
            self.render(*tab);
        }
    }

@@end
    /// Handles one message from Winc. Returns `false` when the process should exit.
    fn handle(&mut self, message: &Value) -> bool {
        let params = &message["params"];
        let Some(method) = message["method"].as_str() else {
            // An answer to a request this process sent.
@@if viewer
            let tab = message["id"]
                .as_u64()
                .and_then(|id| self.pending.remove(&id));
            if let Some(tab) = tab.filter(|tab| self.pages.contains_key(tab)) {
                let text = match message["error"]["message"].as_str() {
                    Some(error) => error,
                    None => message["result"]["text"]
                        .as_str()
                        .unwrap_or("The file is not UTF-8 text."),
                };
                self.texts.insert(tab, text.to_owned());
                self.render(tab);
            }
@@end
            return true;
        };
        match method {
            "winc/exit" => return false,
            "winc/initialize" => {
                let locale = params["locale"].as_str().unwrap_or_default();
                eprintln!("{NAME} started, locale {locale}");
            }
@@if page
            "winc/pageOpened" => {
                let Some(tab) = params["tab"].as_u64() else {
                    return true;
                };
                self.pages.insert(tab, params.clone());
@@if viewer
                let mut read = json!({ "tab": tab });
                for key in ["path", "remote"] {
                    if !params[key].is_null() {
                        read[key] = params[key].clone();
                    }
                }
                let id = self.request("winc/readFile", read);
                self.pending.insert(id, tab);
@@end
                self.render(tab);
            }
            "winc/pageClosed" => {
                if let Some(tab) = params["tab"].as_u64() {
                    self.pages.remove(&tab);
@@if viewer
                    self.texts.remove(&tab);
@@end
                }
            }
            "winc/click" if params["id"] == "click" => {
                self.clicks += 1;
                self.render_all();
            }
@@end
@@if action
            "winc/action" => {
                let action = params["action"].as_str().unwrap_or_default();
                let message = format!("Received the action {action}.");
                notify("winc/notify", json!({ "message": message }));
            }
@@end
@@if documents
            "winc/documentOpened" => {
                if let Some(id) = params["document"].as_u64() {
                    let name = params["name"].as_str().unwrap_or_default().to_owned();
                    let language = params["language"].as_str().unwrap_or_default();
                    eprintln!("Following {name} ({language})");
                    let revision = params["revision"].as_u64().unwrap_or_default();
                    self.documents.insert(id, (name, revision));
@@if page
                    self.render_all();
@@end
                }
            }
            "winc/documentChanged" => {
                let id = params["document"].as_u64().unwrap_or_default();
                if let Some(document) = self.documents.get_mut(&id) {
                    document.1 = params["revision"].as_u64().unwrap_or_default();
@@if page
                    self.render_all();
@@end
                }
            }
            "winc/documentClosed" => {
                if let Some(id) = params["document"].as_u64() {
                    self.documents.remove(&id);
@@if page
                    self.render_all();
@@end
                }
            }
@@end
@@if completion
            "winc/completion" => {
                let item = json!({
                    "label": "hello",
                    "detail": NAME,
                    "documentation": "A completion from src/main.rs."
                });
                write(json!({ "id": message["id"], "result": { "items": [item] } }));
            }
@@end
            _ => {
                if let Some(id) = message.get("id") {
                    let error =
                        json!({ "code": -32601, "message": format!("{method} is not handled") });
                    write(json!({ "id": id, "error": error }));
                }
            }
        }
        true
    }
}

fn main() {
    let mut input = io::stdin().lock();
    let mut plugin = Plugin::default();
    while let Some(message) = read_message(&mut input) {
        if !plugin.handle(&message) {
            break;
        }
    }
}
