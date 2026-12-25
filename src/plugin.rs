//! The plugin an author describes in `wp init`, and the files that make it up.

mod runtime;

use serde_json::{Map, Value, json};

pub use runtime::Runtime;

/// The address of the manifest schema, which editors use for completion and checks.
pub const SCHEMA_URL: &str = "https://winc.si/schema/plugin.schema.json";

/// The first Winc release that loads code plugins.
pub const CODE_FIRST: &str = "0.4.0";

/// The Winc versions a code plugin supports when `winc --version` is unavailable or older than
/// [`CODE_FIRST`].
pub const CODE_WINC: &str = ">=0.4.0";

/// Everything `wp init` asked about one plugin.
pub struct Plugin {
    /// The plugin identifier, such as `acme.word-count`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The one-line description, empty when the author gave none.
    pub description: String,
    /// The supported Winc versions, such as `>=0.3.601`.
    pub winc: String,
    pub license: License,
    /// What the plugin contains.
    pub kind: Kind,
    /// Whether the plugin goes into the official plugins repository, which has no
    /// `DEVELOPMENT.md` and translates the locale file and the README.
    pub official: bool,
}

/// The license of a plugin.
pub enum License {
    /// The MIT license with this copyright holder.
    Mit(String),
    Apache,
    /// Another license as an SPDX expression. The author adds its text to `LICENSE`.
    Other(String),
}

/// The two kinds of plugins.
pub enum Kind {
    /// A plugin made only of a manifest and the files it references.
    Declarative(Declarative),
    /// A plugin with its own process that talks to Winc over JSON-RPC.
    Code(Code),
}

/// The contributions of a declarative plugin. At least one is present.
#[derive(Default)]
pub struct Declarative {
    pub command: Option<Command>,
    /// The language of the snippet file, or `*` for every language.
    pub snippets: Option<String>,
    pub formatter: Option<Tool>,
    pub language_server: Option<Tool>,
    pub file_type: Option<FileType>,
    pub localization: Option<Box<Localization>>,
}

/// An interface language that the plugin adds to Winc.
pub struct Localization {
    /// The BCP 47 tag, such as `pt-BR`. It also names the folder of the `.ftl` files.
    pub tag: String,
    /// The name of the language written in that language.
    pub name: String,
}

/// The first Winc release that loads interface languages from plugins.
pub const LOCALIZATION_WINC: &str = "0.3.978";

/// The interface languages built into Winc, which a plugin cannot provide.
pub const BUILT_IN_LANGUAGES: [&str; 2] = ["en-US", "zh-CN"];

/// The first Winc release that loads the interface language `tag` from a plugin. Winc built in
/// zh-Hant until 0.3.1030.
pub fn localization_winc(tag: &str) -> &'static str {
    if tag.eq_ignore_ascii_case("zh-Hant") {
        "0.3.1030"
    } else {
        LOCALIZATION_WINC
    }
}

/// `tag` as a normalized BCP 47 language tag, such as `pt_br` as `pt-BR`, or `None` when it is
/// not one.
pub fn language_tag(tag: &str) -> Option<String> {
    let tag = tag
        .trim()
        .split('@')
        .next()
        .unwrap_or_default()
        .replace('_', "-");
    let mut parts = tag.split('-');
    let language = parts.next()?;
    let letters = |part: &str| part.chars().all(|char| char.is_ascii_alphabetic());
    if !letters(language) || !matches!(language.len(), 2 | 3 | 5..=8) {
        return None;
    }
    let mut normalized = vec![language.to_ascii_lowercase()];
    let mut stage = 0;
    for part in parts {
        let digits = part.chars().all(|char| char.is_ascii_digit());
        let alphanumeric = part.chars().all(|char| char.is_ascii_alphanumeric());
        let variant = alphanumeric
            && (matches!(part.len(), 5..=8)
                || (part.len() == 4 && part.starts_with(|char: char| char.is_ascii_digit())));
        if stage < 1 && part.len() == 4 && letters(part) {
            let (first, rest) = part.split_at(1);
            normalized.push(first.to_ascii_uppercase() + &rest.to_ascii_lowercase());
            stage = 1;
        } else if stage < 2 && ((part.len() == 2 && letters(part)) || (part.len() == 3 && digits)) {
            normalized.push(part.to_ascii_uppercase());
            stage = 2;
        } else if variant {
            normalized.push(part.to_ascii_lowercase());
            stage = 3;
        } else {
            return None;
        }
    }
    Some(normalized.join("-"))
}

/// A command that starts one program without a shell.
pub struct Command {
    pub title: String,
    pub program: String,
    pub args: Vec<String>,
    /// Runs in a terminal tab when true, in the background otherwise.
    pub terminal: bool,
    pub bar: Option<Bar>,
    /// A keyboard shortcut such as `ctrl+alt+r`.
    pub key: Option<String>,
}

/// The bars a button can sit on.
#[derive(Clone, Copy)]
pub enum Bar {
    Toolbar,
    Tabs,
    Status,
}

/// A formatter or language server: a language and the words of its command line.
pub struct Tool {
    pub language: String,
    pub words: Vec<String>,
}

/// File extensions mapped to an existing language.
pub struct FileType {
    pub language: String,
    pub extensions: Vec<String>,
}

/// The process and the capabilities of a code plugin.
pub struct Code {
    pub runtime: Runtime,
    /// The words of the command line that starts a process in another language. Empty for the
    /// other languages and for a program built into `.winc-bin`.
    pub command: Vec<String>,
    pub page: Option<Page>,
    /// A keyboard shortcut that sends the action `hello` to the process.
    pub key: Option<String>,
    /// Languages whose open documents Winc shares with the process, `*` for all.
    pub documents: Vec<String>,
    /// Whether the process adds completions for the languages in `documents`.
    pub completion: bool,
    /// Whether the process may read and write files in the workspace.
    pub file: bool,
    /// Whether the process may change documents through the editor.
    pub edit: bool,
}

/// Where the process shows its page.
pub enum Page {
    Tab,
    Sidebar,
    /// A collapsible section below the file tree.
    Section,
    Panel,
    /// A tab in the terminal panel.
    Dock,
    /// A live preview for documents of these languages.
    Preview(Vec<String>),
    /// A viewer for files whose names match these patterns.
    Viewer(Vec<String>),
}

/// The identifier of the single page a generated code plugin declares.
const PAGE_ID: &str = "main";

/// The action the generated keyboard shortcut sends.
const ACTION_ID: &str = "hello";

impl Bar {
    fn key(self) -> &'static str {
        match self {
            Self::Toolbar => "toolbar",
            Self::Tabs => "tabBar",
            Self::Status => "statusBar",
        }
    }
}

/// Whether `id` is a valid plugin identifier: lowercase letters, digits, `.`, `-` and `_`,
/// with dots only between other characters.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.ends_with('.')
        && !id.contains("..")
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
}

/// Whether `id` is a plugin identifier Winc Registry accepts: a valid identifier with at least
/// two parts separated by dots.
pub fn registry_id(id: &str) -> bool {
    valid_id(id) && id.contains('.')
}

impl License {
    /// The license declaration in the manifest.
    pub fn spdx(&self) -> &str {
        match self {
            Self::Mit(_) => "MIT",
            Self::Apache => "Apache-2.0",
            Self::Other(spdx) => spdx,
        }
    }

    /// The text of `LICENSE`, or `None` when the author adds it.
    fn text(&self) -> Option<String> {
        match self {
            Self::Mit(holder) => Some(format!("MIT License\n\nCopyright (c) {holder}\n\n{MIT}")),
            Self::Apache => Some(include_str!("../templates/LICENSE-Apache-2.0").to_owned()),
            Self::Other(_) => None,
        }
    }
}

/// The MIT license after its copyright line.
const MIT: &str = "\
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";

/// Whether `name` is a program name that a permission can cover by itself: letters, digits
/// and `. _ - +`.
pub fn plain_program(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

/// The display name suggested for `id`: the part after the last dot, split on `-` and `_`,
/// with each word capitalized.
pub fn default_name(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let words: Vec<String> = last
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect();
    if words.is_empty() {
        id.to_owned()
    } else {
        words.join(" ")
    }
}

impl Plugin {
    /// Every file of the plugin: its path relative to the plugin folder and its content.
    /// `directory` is the name of the plugin folder.
    pub fn files(&self, directory: &str) -> Vec<(String, String)> {
        let mut files = vec![
            ("plugin.json".to_owned(), pretty(&self.manifest())),
            ("locales/en-US.json".to_owned(), pretty(&self.locale())),
        ];
        if self.official {
            files.push(("locales/zh-CN.json".to_owned(), pretty(&self.locale())));
        }
        match &self.kind {
            Kind::Declarative(declarative) => {
                if let Some(language) = &declarative.snippets {
                    files.push((snippet_path(language), self.snippet_file()));
                }
                if let Some(localization) = &declarative.localization {
                    files.push((
                        format!("{}/common.ftl", localization.tag),
                        localization_file(localization),
                    ));
                }
            }
            Kind::Code(code) => files.extend(self.code_files(code)),
        }
        if self.official {
            let readme = self.readme();
            for (path, links) in [
                ("README.md", "English · [简体中文](README.zh-CN.md)"),
                ("README.zh-CN.md", "[English](README.md) · 简体中文"),
            ] {
                files.push((
                    path.to_owned(),
                    readme.replacen("\n\n", &format!("\n\n{links}\n\n"), 1),
                ));
            }
        } else {
            files.push(("README.md".to_owned(), self.readme()));
        }
        files.push((
            "CHANGELOG.md".to_owned(),
            "# Changelog\n\n## 0.1.0\n\n- First version.\n".to_owned(),
        ));
        if let Some(text) = self.license.text() {
            files.push(("LICENSE".to_owned(), text));
        }
        if !self.official {
            files.push((
                "DEVELOPMENT.md".to_owned(),
                crate::development::render(self, directory),
            ));
        }
        files
    }

    /// The manifest, `plugin.json`.
    fn manifest(&self) -> Value {
        let mut root = Map::new();
        root.insert("$schema".into(), json!(SCHEMA_URL));
        root.insert("manifestVersion".into(), json!(1));
        let kind = match self.kind {
            Kind::Declarative(_) => "declarative",
            Kind::Code(_) => "code",
        };
        root.insert("type".into(), json!(kind));
        root.insert("license".into(), json!(self.license.spdx()));
        root.insert("id".into(), json!(self.id));
        root.insert("name".into(), json!("%plugin.name%"));
        if !self.description.is_empty() {
            root.insert("description".into(), json!("%plugin.description%"));
        }
        root.insert("version".into(), json!("0.1.0"));
        root.insert("winc".into(), json!(self.winc));
        root.insert("categories".into(), json!(self.categories()));
        let (permissions, main, contributes) = match &self.kind {
            Kind::Declarative(declarative) => {
                (declarative.permissions(), None, declarative.contributes())
            }
            Kind::Code(code) => (
                code.permissions(&self.crate_name()),
                Some(code.main(&self.crate_name())),
                code.contributes(&self.id),
            ),
        };
        if !permissions.is_empty() {
            root.insert("permissions".into(), Value::Array(permissions));
        }
        if let Some(main) = main {
            root.insert("main".into(), main);
        }
        if !contributes.is_empty() {
            root.insert("contributes".into(), Value::Object(contributes));
        }
        Value::Object(root)
    }

    /// The categories the Plugins page of Winc lists the plugin under, `tools` when no other one
    /// fits.
    fn categories(&self) -> Vec<&'static str> {
        let mut found = Vec::new();
        match &self.kind {
            Kind::Declarative(declarative) => {
                if declarative.language_server.is_some() || declarative.file_type.is_some() {
                    found.push("languages");
                }
                if declarative.localization.is_some() {
                    found.push("localizations");
                }
                if declarative.snippets.is_some() {
                    found.push("snippets");
                }
                if declarative.formatter.is_some() {
                    found.push("formatters");
                }
            }
            Kind::Code(code) => {
                if matches!(code.page, Some(Page::Preview(_) | Page::Viewer(_))) {
                    found.push("viewers");
                }
            }
        }
        if found.is_empty() {
            found.push("tools");
        }
        found
    }

    /// The English locale file. The manifest references its keys as `%key%`.
    fn locale(&self) -> Value {
        let mut keys = Map::new();
        keys.insert("plugin.name".into(), json!(self.name));
        if !self.description.is_empty() {
            keys.insert("plugin.description".into(), json!(self.description));
        }
        match &self.kind {
            Kind::Declarative(declarative) => {
                if let Some(command) = &declarative.command {
                    keys.insert("command.run".into(), json!(command.title));
                }
            }
            Kind::Code(code) => {
                if code.page.is_some() {
                    keys.insert("page.main".into(), json!(self.name));
                }
                if matches!(code.page, Some(Page::Tab | Page::Dock)) {
                    keys.insert("button.page".into(), json!(format!("Open {}", self.name)));
                }
            }
        }
        Value::Object(keys)
    }

    /// The package and program name of a Rust process: `winc-` and the last part of the id.
    pub fn crate_name(&self) -> String {
        crate_name(&self.id)
    }

    /// An example snippet file.
    fn snippet_file(&self) -> String {
        snippet_example(&self.name)
    }

    /// The entry file and the other files the process needs.
    fn code_files(&self, code: &Code) -> Vec<(String, String)> {
        let name = serde_json::to_string(&self.name).unwrap_or_default();
        let vars = [("name", name.as_str()), ("crate", &self.crate_name())];
        let features = code.features();
        code.runtime
            .files()
            .into_iter()
            .map(|file| {
                let text = if file.template {
                    // rustfmt writes a struct without fields on one line.
                    crate::template::expand(file.text, &features, &vars)
                        .replace("struct Plugin {\n}\n", "struct Plugin {}\n")
                } else {
                    file.text.to_owned()
                };
                (file.path.to_owned(), text)
            })
            .collect()
    }

    /// `README.md`, which Winc and Winc Registry show to users of the plugin.
    fn readme(&self) -> String {
        let mut text = format!("# {}\n\n", self.name);
        if !self.description.is_empty() {
            text.push_str(&format!("{}\n\n", self.description));
        }
        text.push_str(&format!(
            "## Install\n\n\
             - From Winc Registry, once the plugin is listed: find \"{}\" in \"Settings → Plugins\" and install it.\n\
             - From a ZIP archive: choose \"Add Plugin → Choose ZIP Archive\" in \"Settings → Plugins\" and pick the file.\n\n",
            self.name
        ));
        let requirements: Vec<String> = match &self.kind {
            Kind::Declarative(declarative) => declarative
                .programs()
                .iter()
                .map(|program| format!("`{program}` on the `PATH`"))
                .collect(),
            Kind::Code(code) => code.requirements(),
        };
        if !requirements.is_empty() {
            text.push_str("## Requirements\n\n");
            for requirement in requirements {
                text.push_str(&format!("- {requirement}\n"));
            }
            text.push('\n');
        }
        if matches!(&self.kind, Kind::Code(code) if code.runtime == Runtime::C) {
            text.push_str(
                "## Third-party code\n\n[cJSON](https://github.com/DaveGamble/cJSON) is included \
                 in `cjson/` under its MIT license.\n\n",
            );
        }
        text.push_str("## Platforms\n\nmacOS, Linux and Windows\n");
        text
    }
}

impl Declarative {
    /// The programs the contributions start, without duplicates.
    pub fn programs(&self) -> Vec<String> {
        let mut programs = Vec::new();
        let first =
            |tool: &Option<Tool>| tool.as_ref().and_then(|tool| tool.words.first().cloned());
        let all = [
            self.command.as_ref().map(|command| command.program.clone()),
            first(&self.formatter),
            first(&self.language_server),
        ];
        for program in all.into_iter().flatten() {
            if !programs.contains(&program) {
                programs.push(program);
            }
        }
        programs
    }

    /// One process permission per program, or `"process"` when a program is a path.
    fn permissions(&self) -> Vec<Value> {
        let programs = self.programs();
        if programs.iter().any(|program| !plain_program(program)) {
            return vec![json!("process")];
        }
        programs
            .iter()
            .map(|program| json!({ "kind": "process", "command": program }))
            .collect()
    }

    fn contributes(&self) -> Map<String, Value> {
        let mut contributes = Map::new();
        if let Some(localization) = &self.localization {
            contributes.insert(
                "localizations".into(),
                json!([{ "id": localization.tag, "name": localization.name, "path": localization.tag }]),
            );
        }
        if let Some(file_type) = &self.file_type {
            contributes.insert(
                "languages".into(),
                json!([{ "language": file_type.language, "extensions": file_type.extensions }]),
            );
        }
        if let Some(tool) = &self.language_server {
            let mut server = Map::new();
            server.insert("language".into(), json!(tool.language));
            server.insert("command".into(), json!(tool.words[0]));
            if tool.words.len() > 1 {
                server.insert("args".into(), json!(tool.words[1..]));
            }
            contributes.insert("languageServers".into(), json!([server]));
        }
        if let Some(tool) = &self.formatter {
            contributes.insert(
                "formatters".into(),
                json!([{ "language": tool.language, "command": tool.words.join(" ") }]),
            );
        }
        if let Some(language) = &self.snippets {
            contributes.insert(
                "snippets".into(),
                json!([{ "language": language, "path": snippet_path(language) }]),
            );
        }
        if let Some(command) = &self.command {
            let mut entry = Map::new();
            entry.insert("id".into(), json!("run"));
            entry.insert("title".into(), json!("%command.run%"));
            entry.insert("shell".into(), json!(false));
            entry.insert("command".into(), json!(command.program));
            if !command.args.is_empty() {
                entry.insert("args".into(), json!(command.args));
            }
            let place = if command.terminal {
                "terminal"
            } else {
                "background"
            };
            entry.insert("in".into(), json!(place));
            contributes.insert("commands".into(), json!([entry]));
            if let Some(bar) = command.bar {
                contributes.insert(
                    "buttons".into(),
                    json!([{
                        "command": "run",
                        "where": bar.key(),
                        "title": "%command.run%",
                        "icon": "winc:run"
                    }]),
                );
            }
            if let Some(key) = &command.key {
                contributes.insert(
                    "keybindings".into(),
                    json!([{ "key": key, "command": "run" }]),
                );
            }
        }
        contributes
    }
}

impl Code {
    /// The template features this plugin turns on.
    fn features(&self) -> Vec<&'static str> {
        let mut features = Vec::new();
        if self.page.is_some() {
            features.push("page");
        }
        match self.page {
            Some(Page::Viewer(_)) => features.push("viewer"),
            Some(Page::Preview(_)) => features.push("preview"),
            _ => {}
        }
        if self.key.is_some() {
            features.push("action");
        }
        if !self.documents.is_empty() || matches!(self.page, Some(Page::Preview(_))) {
            features.push("documents");
        }
        if self.completion {
            features.push("completion");
        }
        features
    }

    /// Whether the plugin needs the `file` permission: it asked for it, or it follows documents
    /// or previews them, which Winc shares only for files the plugin may read.
    pub fn needs_file(&self) -> bool {
        self.file || !self.documents.is_empty() || matches!(self.page, Some(Page::Preview(_)))
    }

    /// The words of the command line that starts a process that runs from source. Empty when the
    /// process is a program built into `.winc-bin`.
    pub fn words(&self) -> Vec<String> {
        if !self.command.is_empty() {
            return self.command.clone();
        }
        (self.runtime.source_command().into_iter())
            .flat_map(str::split_whitespace)
            .map(str::to_owned)
            .collect()
    }

    /// Whether the process is a program built into `.winc-bin`.
    pub fn built(&self) -> bool {
        self.words().is_empty()
    }

    /// What the user needs on the machine, for the README.
    fn requirements(&self) -> Vec<String> {
        if self.runtime != Runtime::Other {
            return self
                .runtime
                .requirement()
                .map(str::to_owned)
                .into_iter()
                .collect();
        }
        (self.command.first())
            .filter(|program| plain_program(program))
            .map(|program| format!("`{program}` on the `PATH`"))
            .into_iter()
            .collect()
    }

    /// The process permissions that cover `main`, then `file` and `edit`.
    fn permissions(&self, program: &str) -> Vec<Value> {
        let words = self.words();
        let mut permissions = match words.split_first() {
            Some((command, [])) => vec![json!({ "kind": "process", "command": command })],
            Some((command, args)) => {
                vec![json!({ "kind": "process", "command": command, "args": args })]
            }
            None => vec![
                json!({ "kind": "process", "command": format!("${{plugin:dir}}/.winc-bin/{program}") }),
                json!({ "kind": "process", "command": format!("${{plugin:dir}}/.winc-bin/{program}.exe") }),
            ],
        };
        if self.needs_file() {
            permissions.push(json!("file"));
        }
        if self.edit {
            permissions.push(json!("edit"));
        }
        permissions
    }

    /// The `main` object that tells Winc how to start the process.
    fn main(&self, program: &str) -> Value {
        let mut main = Map::new();
        let command = if self.built() {
            let unix = format!("${{plugin:dir}}/.winc-bin/{program}");
            json!({ "macos": unix, "linux": unix, "windows": format!("{unix}.exe") })
        } else {
            json!(self.words().join(" "))
        };
        main.insert("command".into(), command);
        if self.built() {
            main.insert("platforms".into(), json!(["macos", "linux", "windows"]));
        }
        if !self.documents.is_empty() {
            main.insert("documents".into(), json!(self.documents));
        }
        if self.completion {
            main.insert("completion".into(), json!({ "languages": self.documents }));
        }
        Value::Object(main)
    }

    fn contributes(&self, id: &str) -> Map<String, Value> {
        let mut contributes = Map::new();
        if let Some(page) = &self.page {
            let mut entry = Map::new();
            entry.insert("id".into(), json!(PAGE_ID));
            entry.insert("title".into(), json!("%page.main%"));
            match page {
                Page::Tab => {}
                Page::Sidebar => {
                    entry.insert("where".into(), json!("sidebar"));
                    entry.insert("icon".into(), json!("winc:list"));
                }
                Page::Section => {
                    entry.insert("where".into(), json!("section"));
                }
                Page::Panel => {
                    entry.insert("where".into(), json!("panel"));
                }
                Page::Dock => {
                    entry.insert("where".into(), json!("dock"));
                }
                Page::Preview(languages) => {
                    entry.insert("where".into(), json!("preview"));
                    entry.insert("preview".into(), json!({ "languages": languages }));
                }
                Page::Viewer(patterns) => {
                    entry.insert("opens".into(), json!(patterns));
                }
            }
            contributes.insert("pages".into(), json!([entry]));
        }
        let button = match self.page {
            Some(Page::Tab) => Some(("tabBar", "winc:layers")),
            Some(Page::Dock) => Some(("statusBar", "winc:terminal")),
            _ => None,
        };
        if let Some((place, icon)) = button {
            contributes.insert(
                "buttons".into(),
                json!([{
                    "command": format!("page:{id}.{PAGE_ID}"),
                    "where": place,
                    "title": "%button.page%",
                    "icon": icon
                }]),
            );
        }
        if let Some(key) = &self.key {
            contributes.insert(
                "keybindings".into(),
                json!([{ "key": key, "command": format!("main:{id}.{ACTION_ID}") }]),
            );
        }
        contributes
    }
}

/// The package and program name of a Rust process: `winc-` and the last part of `id`.
pub fn crate_name(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    format!("winc-{last}")
}

/// An example snippet file for the plugin `name`.
pub fn snippet_example(name: &str) -> String {
    let snippets = json!({
        "Hello": {
            "prefix": ["hello"],
            "body": [format!("Hello from {name}: $0")],
            "description": "An example snippet. Type hello and pick it from the completion list."
        }
    });
    pretty(&snippets)
}

/// The snippet file for `language`, relative to the plugin folder.
pub fn snippet_path(language: &str) -> String {
    let stem = if language == "*" { "all" } else { language };
    format!("snippets/{stem}.json")
}

/// `value` as indented JSON with a final line break. Arrays and objects below the top level
/// stay on one line while that line fits in [`WIDTH`] columns, as in the official plugins.
pub fn pretty(value: &Value) -> String {
    let mut text = String::new();
    layout(value, 0, &mut text);
    text.push('\n');
    text
}

/// The widest line [`pretty`] joins onto one line.
const WIDTH: usize = 100;

/// Appends `value` to `out` as [`pretty`] writes it at the nesting depth `indent`.
pub fn layout(value: &Value, indent: usize, out: &mut String) {
    let inline = inline(value);
    let column = out.len() - out.rfind('\n').map_or(0, |at| at + 1);
    let nested = matches!(value, Value::Array(_) | Value::Object(_));
    if !nested || (indent > 0 && column + inline.len() <= WIDTH) {
        out.push_str(&inline);
        return;
    }
    let pad = "  ".repeat(indent + 1);
    let (open, close) = if value.is_array() {
        ('[', ']')
    } else {
        ('{', '}')
    };
    out.push(open);
    let items: Vec<(Option<&String>, &Value)> = match value {
        Value::Array(items) => items.iter().map(|item| (None, item)).collect(),
        Value::Object(map) => map.iter().map(|(key, item)| (Some(key), item)).collect(),
        _ => Vec::new(),
    };
    for (index, (key, item)) in items.iter().enumerate() {
        out.push('\n');
        out.push_str(&pad);
        if let Some(key) = key {
            out.push_str(&Value::String((*key).clone()).to_string());
            out.push_str(": ");
        }
        layout(item, indent + 1, out);
        if index + 1 < items.len() {
            out.push(',');
        }
    }
    out.push('\n');
    out.push_str(&"  ".repeat(indent));
    out.push(close);
}

/// `value` on one line, with a space after colons and commas and inside braces.
fn inline(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(inline).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(map) if map.is_empty() => "{}".to_owned(),
        Value::Object(map) => {
            let items: Vec<String> = map
                .iter()
                .map(|(key, item)| format!("{}: {}", Value::String(key.clone()), inline(item)))
                .collect();
            format!("{{ {} }}", items.join(", "))
        }
        _ => value.to_string(),
    }
}

/// The first language file of an interface language: a few messages of Winc in English, ready
/// to be translated.
fn localization_file(localization: &Localization) -> String {
    format!(
        "### Interface texts of Winc in {}. Replace the English text after each = with the translation.\n\
         ### Messages that are missing from the files in this folder are shown in English.\n\n\
         common-cancel = Cancel\n\
         common-close = Close\n\
         common-open = Open\n\
         common-save = Save\n",
        localization.name
    )
}
