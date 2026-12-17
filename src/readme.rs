//! The README written into a new plugin folder, and the steps to try the plugin in Winc that
//! `wp init` also prints.

use crate::plugin::{Bar, Code, Declarative, Kind, Page, Plugin, Runtime};

/// The English plugin documentation.
pub const DOCS: &str = "https://niox1337.github.io/winc-plugin-docs/docs";

/// The README of a new plugin folder, written for its author.
pub fn render(plugin: &Plugin) -> String {
    let mut text = format!("# {}\n\n", plugin.name);
    if !plugin.description.is_empty() {
        text.push_str(&format!("{}\n\n", plugin.description));
    }
    let kind = match plugin.kind {
        Kind::Declarative(_) => "declarative plugin: Winc reads the manifest and needs no code",
        Kind::Code(_) => "code plugin: Winc starts its process and talks to it over JSON-RPC",
    };
    text.push_str(&format!(
        "A Winc {kind}. It was made with `wp init` and loads in Winc as it is.\n\n## Files\n\n"
    ));
    for (path, purpose) in files(plugin) {
        text.push_str(&format!("- `{path}`: {purpose}\n"));
    }
    text.push_str("\n## Try it in Winc\n\n");
    for (index, step) in try_steps(plugin, ".").iter().enumerate() {
        text.push_str(&format!("{}. {step}\n", index + 1));
    }
    text.push_str(&format!(
        "\nWinc rereads `plugin.json` and the locale files within a moment of saving them.{}\n",
        restart_note(plugin)
    ));
    text.push_str(&format!(
        "\n## Publish\n\n\
         - `winc plugin pack` checks the folder and writes `{id}-0.1.0.zip`, which anyone can \
         install with \"Choose ZIP Archive\" in the \"Add Plugin\" menu.\n\
         - A Git repository works too: users install it with \"Install from Git URL\".\n\
         - To offer it as an official plugin, open a pull request to \
         [DEEIX-AI/winc-plugins](https://github.com/DEEIX-AI/winc-plugins) that adds this folder.\n\
         - Raise `version` in `plugin.json` and add a heading to `CHANGELOG.md` for every release.\n",
        id = plugin.id
    ));
    text.push_str("\n## Learn more\n\n");
    for (title, path) in links(plugin) {
        text.push_str(&format!("- [{title}]({DOCS}/{path}/)\n"));
    }
    text
}

/// The files of the plugin with what each one is for.
fn files(plugin: &Plugin) -> Vec<(String, &'static str)> {
    let mut files = vec![
        (
            "plugin.json".to_owned(),
            "the manifest. It names the plugin, lists the permissions the user approves and \
             declares what the plugin adds.",
        ),
        (
            "locales/en-US.json".to_owned(),
            "the texts the manifest references as `%key%`. Add `locales/zh-CN.json` with the same \
             keys to translate them.",
        ),
    ];
    match &plugin.kind {
        Kind::Declarative(declarative) => {
            if let Some(language) = &declarative.snippets {
                let stem = if language == "*" { "all" } else { language };
                files.push((
                    format!("snippets/{stem}.json"),
                    "the snippets, in the same format as VS Code snippet files.",
                ));
            }
        }
        Kind::Code(code) => {
            files.push((
                code.runtime.entry().to_owned(),
                "the process. Winc starts it when the plugin is first needed.",
            ));
            if code.runtime == Runtime::Rust {
                files.push((
                    "Cargo.toml".to_owned(),
                    "the Rust package of the process. Its only dependency is serde_json.",
                ));
            }
        }
    }
    files.push((
        "OVERVIEW.md".to_owned(),
        "shown on the plugin's page in Settings → Plugins.",
    ));
    files.push((
        "CHANGELOG.md".to_owned(),
        "one heading per version, matching `version` in the manifest.",
    ));
    files
}

/// The steps to load the plugin in Winc and see it work. `folder` is the plugin folder as the
/// user should type it.
pub fn try_steps(plugin: &Plugin, folder: &str) -> Vec<String> {
    let mut steps = Vec::new();
    if let Kind::Code(code) = &plugin.kind
        && code.runtime == Runtime::Rust
    {
        steps.push(format!(
            "Build the process: `cargo build --release --manifest-path {folder}/Cargo.toml`."
        ));
    }
    steps.push(format!(
        "Check the manifest: `winc plugin check {folder}`. It reports every problem with its line."
    ));
    steps.push(
        "In Winc, open Settings → Plugins, choose \"Load Development Plugin\" in the \"Add \
         Plugin\" menu and pick this folder."
            .to_owned(),
    );
    steps.push(
        "Turn the plugin on. Winc lists the permissions from the manifest for you to approve."
            .to_owned(),
    );
    steps.extend(use_steps(plugin));
    steps
}

/// How to see the plugin's contributions once it is on.
fn use_steps(plugin: &Plugin) -> Vec<String> {
    match &plugin.kind {
        Kind::Declarative(declarative) => declarative_use(declarative),
        Kind::Code(code) => code_use(code, &plugin.name),
    }
}

fn declarative_use(declarative: &Declarative) -> Vec<String> {
    let mut steps = Vec::new();
    if let Some(command) = &declarative.command {
        let mut ways = vec![format!("\"{}\" in the command palette", command.title)];
        if let Some(bar) = command.bar {
            let bar = match bar {
                Bar::Toolbar => "the play button on the plugin toolbar below the tab bar",
                Bar::Tabs => "the play button at the right end of the tab bar",
                Bar::Status => "the play button on the status bar",
            };
            ways.push(bar.to_owned());
        }
        if let Some(key) = &command.key {
            ways.push(format!("`{key}`"));
        }
        steps.push(format!("Run the command with {}.", ways.join(" or ")));
    }
    if let Some(language) = &declarative.snippets {
        let target = if language == "*" {
            "any file".to_owned()
        } else {
            format!("a {language} file")
        };
        steps.push(format!(
            "Type `hello` in {target} and pick the snippet from the list."
        ));
    }
    if let Some(tool) = &declarative.formatter {
        steps.push(format!(
            "Format a {} file with \"Format Document\".",
            tool.language
        ));
    }
    if let Some(tool) = &declarative.language_server {
        steps.push(format!(
            "Open a {} file. The language server starts and its status shows in the status bar.",
            tool.language
        ));
    }
    if let Some(file_type) = &declarative.file_type {
        let extensions: Vec<String> = file_type
            .extensions
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect();
        steps.push(format!(
            "Open a {} file. Winc highlights it as {}.",
            extensions.join(" or "),
            file_type.language
        ));
    }
    steps
}

fn code_use(code: &Code, name: &str) -> Vec<String> {
    let mut steps = Vec::new();
    match &code.page {
        Some(Page::Tab) => steps.push(
            "Click the layers button at the right end of the tab bar to open the page.".to_owned(),
        ),
        Some(Page::Sidebar) => steps.push(
            "Pick the plugin's list icon in the sidebar's view switcher to show the page."
                .to_owned(),
        ),
        Some(Page::Panel) => steps.push(
            "Click the plugin's button at the right end of the status bar to show the panel."
                .to_owned(),
        ),
        Some(Page::Preview(languages)) => steps.push(format!(
            "Open a {} document and choose this plugin in the \"Preview With…\" menu of the \
             preview control.",
            languages.join(" or ")
        )),
        Some(Page::Viewer(patterns)) => steps.push(format!(
            "Open a file that matches {} from the file tree. It opens in the plugin's page.",
            patterns.join(" or ")
        )),
        None => {}
    }
    if let Some(key) = &code.key {
        steps.push(format!(
            "Press `{key}`. The process answers with a notification."
        ));
    }
    if !code.documents.is_empty() {
        steps.push(format!(
            "Open a matching document, then run \"{name}: Show Output\" in the command \
                 palette to see the process follow it."
        ));
    }
    if code.completion {
        steps.push(
            "Open the completion list in a matching document. It offers `hello` from the process."
                .to_owned(),
        );
    }
    steps
}

/// The note on restarting the process after its code changes.
fn restart_note(plugin: &Plugin) -> String {
    match &plugin.kind {
        Kind::Declarative(_) => String::new(),
        Kind::Code(code) => {
            let rebuild = if code.runtime == Runtime::Rust {
                "rebuild it, then "
            } else {
                ""
            };
            format!(
                " After changing `{}`, {rebuild}run \"{}: Restart Process\" in the command \
                 palette.",
                code.runtime.entry(),
                plugin.name
            )
        }
    }
}

/// Documentation pages for this kind of plugin: title and path below [`DOCS`].
fn links(plugin: &Plugin) -> Vec<(&'static str, &'static str)> {
    let mut links = vec![
        ("Your first plugin", "start/first-plugin"),
        ("Manifest fields", "manifest/fields"),
        ("Permissions", "manifest/permissions"),
    ];
    match &plugin.kind {
        Kind::Declarative(declarative) => {
            if declarative.command.is_some() {
                links.push(("Commands", "contributions/commands"));
                links.push(("Buttons", "contributions/buttons"));
            }
            if declarative.snippets.is_some() {
                links.push(("Snippets", "contributions/snippets"));
            }
            if declarative.formatter.is_some() {
                links.push(("Formatters", "contributions/formatters"));
            }
            if declarative.language_server.is_some() {
                links.push(("Language servers", "contributions/language-servers"));
            }
            if declarative.file_type.is_some() {
                links.push(("File types", "contributions/file-types"));
            }
        }
        Kind::Code(code) => {
            links.push(("Code plugin tutorial", "code-plugins/tutorial"));
            links.push(("Protocol", "code-plugins/protocol"));
            if code.page.is_some() {
                links.push(("Pages", "code-plugins/pages"));
                links.push(("Nodes", "code-plugins/nodes"));
            }
            if !code.documents.is_empty() {
                links.push(("Text documents", "code-plugins/documents"));
            }
            if code.completion {
                links.push(("Completion", "code-plugins/completion"));
            }
            links.push(("Packaging", "code-plugins/packaging"));
        }
    }
    links
}
