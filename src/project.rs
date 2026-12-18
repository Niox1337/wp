//! The plugin folder a command works on and its manifest.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::lang::{t, tf};

/// The name of the manifest file.
const MANIFEST: &str = "plugin.json";

/// Whether a plugin has a process.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Declarative,
    Code,
}

/// A plugin folder with its parsed manifest.
pub struct Project {
    /// The plugin folder as an absolute path.
    pub folder: PathBuf,
    /// The repository root: the folder above `plugins/` when the plugin sits in one, otherwise
    /// the plugin folder.
    pub root: PathBuf,
    manifest: Value,
}

impl Project {
    /// Opens `folder`. Without one, opens the current folder when it holds a manifest, otherwise
    /// the only plugin in `plugins/`.
    pub fn open(folder: Option<&Path>) -> Result<Self, String> {
        let folder = match folder {
            Some(folder) => folder.to_path_buf(),
            None => find_plugin()?,
        };
        let manifest_path = folder.join(MANIFEST);
        let text = fs::read_to_string(&manifest_path)
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        let manifest: Value = serde_json::from_str(&strip_jsonc(&text))
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        if !manifest.is_object() {
            return Err(tf!(
                "{}: the manifest must be a JSON object",
                "{}: 清单必须是 JSON 对象",
                manifest_path.display()
            ));
        }
        let folder = folder
            .canonicalize()
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        Ok(Self {
            root: repository_root(&folder),
            folder,
            manifest,
        })
    }

    /// The parsed manifest.
    pub fn manifest(&self) -> &Value {
        &self.manifest
    }

    /// The plugin id.
    pub fn id(&self) -> &str {
        self.text("id")
    }

    /// The display name. A `%key%` is looked up in `locales/en-US.json`.
    pub fn name(&self) -> String {
        let name = self.text("name");
        (name.strip_prefix('%'))
            .and_then(|name| name.strip_suffix('%'))
            .and_then(|key| {
                let text = fs::read_to_string(self.folder.join("locales/en-US.json")).ok()?;
                let locale: Value = serde_json::from_str(&strip_jsonc(&text)).ok()?;
                locale.get(key)?.as_str().map(str::to_owned)
            })
            .unwrap_or_else(|| name.to_owned())
    }

    /// The version.
    pub fn version(&self) -> &str {
        self.text("version")
    }

    /// A code plugin has `main`, a declarative one does not.
    pub fn kind(&self) -> Kind {
        if self.manifest.get("main").is_some() {
            Kind::Code
        } else {
            Kind::Declarative
        }
    }

    /// The program and arguments of `main.command` for the current platform, split into words
    /// without a shell, with `${plugin:dir}` replaced by the plugin folder.
    pub fn main_command(&self) -> Result<Vec<String>, String> {
        let command = match self.manifest.pointer("/main/command") {
            Some(Value::String(line)) => line.as_str(),
            Some(Value::Object(map)) => map
                .get(platform())
                .or_else(|| map.get("default"))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    self.problem(&tf!(
                        "main.command has no command for {}",
                        "main.command 没有适用于 {} 的命令",
                        platform()
                    ))
                })?,
            _ => return Err(self.problem(t!("main.command is missing", "缺少 main.command"))),
        };
        let words = split_command(command)
            .map_err(|error| self.problem(&format!("main.command: {error}")))?;
        if words.is_empty() {
            return Err(self.problem(t!("main.command is empty", "main.command 是空的")));
        }
        let folder = self.folder.to_string_lossy();
        Ok(words
            .into_iter()
            .map(|word| word.replace("${plugin:dir}", &folder))
            .collect())
    }

    /// Whether the plugin is in the official plugins repository.
    pub fn official(&self) -> bool {
        crate::git::official(&self.folder)
    }

    /// The folder of the plugin's tests: `<root>/tests/<plugin folder name>`.
    pub fn tests_dir(&self) -> PathBuf {
        self.root
            .join("tests")
            .join(self.folder.file_name().unwrap_or_default())
    }

    fn text(&self, key: &str) -> &str {
        self.manifest.get(key).and_then(Value::as_str).unwrap_or("")
    }

    /// `message` prefixed with the manifest path.
    fn problem(&self, message: &str) -> String {
        format!("{}: {message}", self.folder.join(MANIFEST).display())
    }
}

/// The repository root: the folder above `plugins/` when the plugin is in one, otherwise the
/// plugin folder.
pub fn repository_root(folder: &Path) -> PathBuf {
    match folder.parent() {
        Some(parent) if parent.file_name().is_some_and(|name| name == "plugins") => {
            match parent.parent() {
                Some(root) if !root.as_os_str().is_empty() => root.to_path_buf(),
                _ => PathBuf::new(),
            }
        }
        _ => folder.to_path_buf(),
    }
}

/// The plugin of the current folder, or the only one in `plugins/`.
fn find_plugin() -> Result<PathBuf, String> {
    if Path::new(MANIFEST).is_file() {
        return Ok(PathBuf::from("."));
    }
    let mut found: Vec<PathBuf> = fs::read_dir("plugins")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join(MANIFEST).is_file())
        .collect();
    found.sort();
    match found.len() {
        0 => Err(tf!(
            "no {MANIFEST} in the current folder or in plugins/*/",
            "当前目录和 plugins/*/ 里都没有 {MANIFEST}"
        )),
        1 => Ok(found.remove(0)),
        _ => Err(tf!(
            "there are several plugins, name one: {}",
            "有多个插件，请指定一个：{}",
            found
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The key of the current platform in a per-platform value.
pub fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

/// Splits a command line into words without a shell. Single quotes keep their content as it
/// is, inside double quotes `\"` and `\\` are escapes, and a word that starts with `~/` outside
/// quotes keeps the `~`.
pub fn split_command(command: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut current: Option<String> = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => words.extend(current.take()),
            '\'' => {
                let word = current.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => {
                            return Err(t!("unclosed single quote", "单引号没有闭合").to_owned());
                        }
                    }
                }
            }
            '"' => {
                let word = current.get_or_insert_with(String::new);
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            word.extend(chars.next());
                        }
                        Some(c) => word.push(c),
                        None => {
                            return Err(t!("unclosed double quote", "双引号没有闭合").to_owned());
                        }
                    }
                }
            }
            c => current.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(current);
    Ok(words)
}

/// Replaces comments and trailing commas with spaces, so a manifest written as JSONC parses as
/// JSON and error positions stay where they were.
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut in_string = false;
    // Where the last comma went when only whitespace and comments came after it.
    let mut comma: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(next);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        } else if c == '/' && next == Some('*') {
            out.extend([' ', ' ']);
            i += 2;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                out.push(if chars[i] == '\n' { '\n' } else { ' ' });
                i += 1;
            }
            if i < chars.len() {
                out.extend([' ', ' ']);
                i += 2;
            }
            continue;
        } else {
            if matches!(c, '}' | ']')
                && let Some(at) = comma
            {
                out[at] = ' ';
            }
            if !c.is_whitespace() {
                comma = (c == ',').then_some(out.len());
            }
            in_string = c == '"';
            out.push(c);
        }
        i += 1;
    }
    out.into_iter().collect()
}
