//! `DEVELOPMENT.md` of a new plugin folder, and the steps to try the plugin in Winc that
//! `wp init` also prints.

use crate::plugin::{Bar, Code, Declarative, Kind, License, Page, Plugin, Runtime};

/// The English plugin documentation.
pub const DOCS: &str = "https://niox1337.github.io/winc-plugin-docs/docs";

/// The guide for the author of a new plugin. `directory` is the name of the plugin folder.
pub fn render(plugin: &Plugin, directory: &str) -> String {
    let mut text = format!("# Developing {}\n\n", plugin.name);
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
    if matches!(&plugin.kind, Kind::Code(code) if code.runtime == Runtime::Other) {
        text.push_str(&protocol());
    }
    text.push_str("\n## Try it in Winc\n\n");
    for (index, (step, _)) in try_steps(plugin, ".").iter().enumerate() {
        text.push_str(&format!("{}. {step}\n", index + 1));
    }
    text.push_str(&format!(
        "\nWinc rereads `plugin.json` and the locale files within a moment of saving them.{}\n",
        restart_note(plugin)
    ));
    text.push_str("\n## Publish\n\n");
    text.push_str(&publish(plugin, directory));
    text.push_str("\n## Learn more\n\n");
    for (title, path) in links(plugin) {
        text.push_str(&format!("- [{title}]({DOCS}/{path}/)\n"));
    }
    text
}

/// The protocol essentials for a process in a language wp has no template for.
fn protocol() -> String {
    format!(
        "\n## The process\n\n\
wp has no template for this language, so the process follows the \
[protocol]({DOCS}/code-plugins/protocol/) itself. The essentials:\n\n\
- Winc runs the command in `main.command` without a shell and talks to the process over \
standard input and output with JSON-RPC 2.0. Standard error is the log, shown by \"Show Output\" \
in the command palette.\n\
- Every message is a `Content-Length: <bytes>` header, a blank line (`\\r\\n\\r\\n`) and a UTF-8 \
JSON body of that many bytes. Read the body by byte count and flush each message you write.\n\
- The first message is the notification `winc/initialize` with the interface `locale`, the \
settings and the capabilities of this Winc. It needs no reply.\n\
- A message with an `id` is a request and needs an answer with the same `id`, either a \
`result` or an `error`. Answer a request you do not know with the error code -32601.\n\
- For each page, Winc sends `winc/pageOpened` with the `tab` number. Answer with \
`winc/render` holding the nodes of the page, see [Pages]({DOCS}/code-plugins/pages/) and \
[Nodes]({DOCS}/code-plugins/nodes/). A click on a button arrives as `winc/click`.\n\
- `winc/exit`, or the end of standard input, means exit now.\n"
    )
}

/// The files of the plugin with what each one is for.
fn files(plugin: &Plugin) -> Vec<(String, String)> {
    let mut files =
        vec![
        (
            "plugin.json".to_owned(),
            "the manifest. It names the plugin, lists the permissions the user approves and \
             declares what the plugin adds.".to_owned(),
        ),
        (
            "locales/en-US.json".to_owned(),
            "the texts the manifest references as `%key%`. Add `locales/zh-CN.json` with the same \
             keys to translate them.".to_owned(),
        ),
    ];
    match &plugin.kind {
        Kind::Declarative(declarative) => {
            if let Some(language) = &declarative.snippets {
                let stem = if language == "*" { "all" } else { language };
                files.push((
                    format!("snippets/{stem}.json"),
                    "the snippets, in the same format as VS Code snippet files.".to_owned(),
                ));
            }
            if let Some(localization) = &declarative.localization {
                files.push((
                    format!("{}/common.ftl", localization.tag),
                    format!(
                        "a first file of the interface language, in the Fluent format. Copy the other \
                         files of [`crates/winc-i18n/locales/en-US`]\
                         (https://github.com/DEEIX-AI/Winc/tree/dev/crates/winc-i18n/locales/en-US) \
                         from the Winc source code into `{}/` and translate them. Messages that are missing are shown in English.",
                        localization.tag
                    ),
                ));
            }
        }
        Kind::Code(code) => {
            if let Some(entry) = code.runtime.entry() {
                files.push((
                    entry.to_owned(),
                    "the process. Winc starts it when the plugin is first needed.".to_owned(),
                ));
            }
            let build_file = match code.runtime {
                Runtime::Rust => Some((
                    "Cargo.toml",
                    "the Rust package of the process. Its only dependency is serde_json.",
                )),
                Runtime::Go => Some((
                    "go.mod",
                    "the Go module of the process. It has no dependencies.",
                )),
                Runtime::Zig => Some(("build.zig", "the Zig build of the process.")),
                Runtime::C => Some(("CMakeLists.txt", "the CMake build of the process.")),
                _ => None,
            };
            if let Some((path, purpose)) = build_file {
                files.push((path.to_owned(), purpose.to_owned()));
            }
            if code.runtime == Runtime::C {
                files.push((
                    "cjson/".to_owned(),
                    "the cJSON library, copied unchanged. Its license is `cjson/LICENSE`."
                        .to_owned(),
                ));
            }
        }
    }
    files.push((
        "README.md".to_owned(),
        "what the plugin does and what it needs, shown to users in Settings → Plugins and in \
         Winc Registry. Add `README.zh-CN.md` to translate it."
            .to_owned(),
    ));
    files.push((
        "CHANGELOG.md".to_owned(),
        "one heading per version, matching `version` in the manifest.".to_owned(),
    ));
    let license = match &plugin.license {
        License::Other(spdx) => format!(
            "the license text. Add the text of `{spdx}` here, Winc Registry needs the file."
        ),
        _ => format!("the text of the `{}` license.", plugin.license.spdx()),
    };
    files.push(("LICENSE".to_owned(), license));
    files
}

/// How to share the plugin: Winc Registry, then a ZIP.
pub fn publish(plugin: &Plugin, directory: &str) -> String {
    let mut text = String::from(
        "Winc Registry lists plugins for everyone to install from Winc. It installs this folder \
         as it is.\n\n",
    );
    let built = matches!(&plugin.kind, Kind::Code(code) if code.built());
    if built {
        text.push_str(&format!(
            "Users get the process as a prebuilt program, so publish it first:\n\n\
             1. Build `{program}` with GitHub Actions for arm64 and x64 of each system you support, \
             which the registry requires. `wp release` does this step and the next one. Put each build at the root of a \
             ZIP archive, keeping the executable bit on macOS and Linux, and upload the archives \
             to a GitHub release.\n\
             2. Add `binaries` to `main` in `plugin.json`, one entry per archive with its \
             address, SHA-256 and size in bytes. The keys are `macos-arm64`, `macos-x64`, \
             `linux-arm64`, `linux-x64`, `windows-arm64` and `windows-x64`, and `main.platforms` \
             lists their systems:\n\n\
             \x20  ```json\n\
             \x20  \"binaries\": {{\n\
             \x20    \"macos-arm64\": {{\n\
             \x20      \"url\": \"https://github.com/OWNER/REPO/releases/download/TAG/{directory}-macos-arm64.zip\",\n\
             \x20      \"sha256\": \"<64 lowercase hex digits>\",\n\
             \x20      \"size\": 1234567\n\
             \x20    }}\n\
             \x20  }}\n\
             \x20  ```\n\n\
             Then register the plugin:\n\n",
            program = plugin.crate_name()
        ));
    }
    text.push_str(&format!(
        "1. Keep this folder at `plugins/{directory}` in a public GitHub repository and commit \
         it to the default branch.\n\
         2. In a fork of [DEEIX-AI/winc-registry](https://github.com/DEEIX-AI/winc-registry), \
         add `plugins/{id}.toml` with the repository, its numeric ids, the folder, the version \
         and the full commit SHA:\n\n\
         \x20  ```toml\n\
         \x20  repository = \"OWNER/REPO\"\n\
         \x20  owner_id = 67890\n\
         \x20  repository_id = 12345\n\
         \x20  path = \"plugins/{directory}\"\n\
         \x20  version = \"0.1.0\"\n\
         \x20  commit = \"0123456789abcdef0123456789abcdef01234567\"\n\
         \x20  ```\n\n\
         \x20  `gh api repos/OWNER/REPO --jq '{{repository: .full_name, owner_id: .owner.id, \
         repository_id: .id}}'` prints the first three values.\n\
         3. Open a pull request with only that file. Describe the commands, permissions and \
         tools the plugin needs. Maintainers review it before it is listed.\n\n\
         For an update, raise `version` in `plugin.json`, add a heading to `CHANGELOG.md`, \
         {binaries}commit, and open a pull request that changes `version` and `commit` in the \
         registration.\n\n\
         Without the registry:\n\n\
         `winc plugin pack` checks the folder and writes `{id}-0.1.0.zip`, which anyone can install \
         with \"Choose ZIP Archive\" in the \"Add Plugin\" menu. \"Install from Git URL\" does not find \
         plugins in `plugins/<folder>`.\n",
        id = plugin.id,
        binaries = if built {
            "publish new archives and point `main.binaries` at them when the program changes, "
        } else {
            ""
        }
    ));
    text
}

/// A step in English and in Chinese.
pub type Step = (String, String);

/// The steps to load the plugin in Winc and see it work. `folder` is the plugin folder as the
/// user should type it.
pub fn try_steps(plugin: &Plugin, folder: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Kind::Code(code) = &plugin.kind
        && code.built()
    {
        steps.push(if code.runtime == Runtime::Other {
            let name = plugin.crate_name();
            (
                format!(
                    "Build your program into `{folder}/.winc-bin/{name}`, where the manifest points. \
                     `wp build {folder}` runs the build command that `wp.toml` names for the plugin."
                ),
                format!(
                    "把程序构建到 `{folder}/.winc-bin/{name}`，清单指向的就是这里。\
                     `wp build {folder}` 会运行 `wp.toml` 为此插件指定的构建命令。"
                ),
            )
        } else {
            (
                format!(
                    "Build the process with `wp build {folder}`. It runs the build of the project and \
                     puts the program in `{folder}/.winc-bin/`, where the manifest points."
                ),
                format!(
                    "用 `wp build {folder}` 构建进程。它会运行项目的构建，\
                     并把程序放进 `{folder}/.winc-bin/`，清单指向的就是这里。"
                ),
            )
        });
    }
    steps.push((
        format!(
            "Check the manifest: `winc plugin check {folder}`. It reports every problem with its line."
        ),
        format!("检查清单：`winc plugin check {folder}`。它会报告每个问题及其所在行。"),
    ));
    steps.push((
        "In Winc, open Settings → Plugins, choose \"Load Development Plugin\" in the \"Add \
         Plugin\" menu and pick this folder."
            .to_owned(),
        "在 Winc 中打开「设置 → 插件」，在「添加插件」菜单里选择「加载开发插件」，然后选中这个目录。"
            .to_owned(),
    ));
    steps.push((
        "Turn the plugin on. Winc lists the permissions from the manifest for you to approve."
            .to_owned(),
        "启用插件。Winc 会列出清单里的权限，供你批准。".to_owned(),
    ));
    steps.extend(use_steps(plugin));
    steps
}

/// How to see the plugin's contributions once it is on.
fn use_steps(plugin: &Plugin) -> Vec<Step> {
    match &plugin.kind {
        Kind::Declarative(declarative) => declarative_use(declarative),
        Kind::Code(code) => code_use(code, &plugin.name),
    }
}

fn declarative_use(declarative: &Declarative) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(command) = &declarative.command {
        let mut ways = vec![(
            format!("\"{}\" in the command palette", command.title),
            format!("命令面板里的「{}」", command.title),
        )];
        if let Some(bar) = command.bar {
            let (english, chinese) = match bar {
                Bar::Toolbar => (
                    "the play button on the plugin toolbar below the tab bar",
                    "标签栏下方插件工具栏上的播放按钮",
                ),
                Bar::Tabs => (
                    "the play button at the right end of the tab bar",
                    "标签栏右端的播放按钮",
                ),
                Bar::Status => ("the play button on the status bar", "状态栏上的播放按钮"),
            };
            ways.push((english.to_owned(), chinese.to_owned()));
        }
        if let Some(key) = &command.key {
            ways.push((format!("`{key}`"), format!("`{key}`")));
        }
        let (english, chinese): (Vec<String>, Vec<String>) = ways.into_iter().unzip();
        steps.push((
            format!("Run the command with {}.", english.join(" or ")),
            format!("运行命令的方式：{}。", chinese.join("、")),
        ));
    }
    if let Some(language) = &declarative.snippets {
        let (english, chinese) = if language == "*" {
            ("any file".to_owned(), "任意文件".to_owned())
        } else {
            (format!("a {language} file"), format!(" {language} 文件"))
        };
        steps.push((
            format!("Type `hello` in {english} and pick the snippet from the list."),
            format!("在{chinese}里输入 `hello`，然后从列表里选择代码片段。"),
        ));
    }
    if let Some(tool) = &declarative.formatter {
        steps.push((
            format!("Format a {} file with \"Format Document\".", tool.language),
            format!("用「格式化文档」格式化 {} 文件。", tool.language),
        ));
    }
    if let Some(tool) = &declarative.language_server {
        steps.push((
            format!(
                "Open a {} file. The language server starts and its status shows in the status bar.",
                tool.language
            ),
            format!(
                "打开 {} 文件。语言服务器会启动，它的状态显示在状态栏里。",
                tool.language
            ),
        ));
    }
    if let Some(localization) = &declarative.localization {
        steps.push((
            format!(
                "Open Settings and pick \"{}\" in \"Interface Language\". The texts you translated replace the English ones.",
                localization.name
            ),
            format!(
                "打开「设置」，在「界面语言」中选择「{}」。翻译过的文本会替换英文。",
                localization.name
            ),
        ));
    }
    if let Some(file_type) = &declarative.file_type {
        let extensions: Vec<String> = file_type
            .extensions
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect();
        steps.push((
            format!(
                "Open a {} file. Winc highlights it as {}.",
                extensions.join(" or "),
                file_type.language
            ),
            format!(
                "打开 {} 文件。Winc 会把它高亮为 {}。",
                extensions.join(" 或 "),
                file_type.language
            ),
        ));
    }
    steps
}

fn code_use(code: &Code, name: &str) -> Vec<Step> {
    let step = |english: &str, chinese: &str| (english.to_owned(), chinese.to_owned());
    let mut steps = Vec::new();
    match &code.page {
        Some(Page::Tab) => steps.push(step(
            "Click the layers button at the right end of the tab bar to open the page.",
            "点击标签栏右端的图层按钮，打开页面。",
        )),
        Some(Page::Sidebar) => steps.push(step(
            "Pick the plugin's list icon in the sidebar's view switcher to show the page.",
            "在侧边栏的视图切换器里选择插件的列表图标，显示页面。",
        )),
        Some(Page::Section) => steps.push(step(
            "Expand the plugin's section below the file tree in the file view of the sidebar.",
            "在侧边栏的文件视图中，展开文件树下方的插件折叠区。",
        )),
        Some(Page::Panel) => steps.push(step(
            "Click the plugin's button at the right end of the status bar to show the panel.",
            "点击状态栏右端的插件按钮，显示面板。",
        )),
        Some(Page::Dock) => steps.push(step(
            "Click the plugin's terminal button on the status bar to open the page in the terminal panel.",
            "点击状态栏上插件的终端按钮，在终端面板中打开页面。",
        )),
        Some(Page::Preview(languages)) => steps.push((
            format!(
                "Open a {} document and choose this plugin in the \"Preview With…\" menu of the \
                 preview control.",
                languages.join(" or ")
            ),
            format!(
                "打开 {} 文档，在预览控件的「选择预览方式…」菜单里选择此插件。",
                languages.join(" 或 ")
            ),
        )),
        Some(Page::Viewer(patterns)) => steps.push((
            format!(
                "Open a file that matches {} from the file tree. It opens in the plugin's page.",
                patterns.join(" or ")
            ),
            format!(
                "在文件树里打开匹配 {} 的文件，它会在插件的页面里打开。",
                patterns.join(" 或 ")
            ),
        )),
        None => {}
    }
    if let Some(key) = &code.key {
        steps.push((
            format!("Press `{key}`. The process answers with a notification."),
            format!("按下 `{key}`。进程会用一条通知作为回应。"),
        ));
    }
    if !code.documents.is_empty() {
        steps.push((
            format!(
                "Open a matching document, then run \"{name}: Show Output\" in the command \
                 palette to see the process follow it."
            ),
            format!(
                "打开一个匹配的文档，然后在命令面板里运行「{name}：查看输出」，看进程如何跟随它。"
            ),
        ));
    }
    if code.completion {
        steps.push(step(
            "Open the completion list in a matching document. It offers `hello` from the process.",
            "在匹配的文档里打开补全列表，进程会提供 `hello`。",
        ));
    }
    steps
}

/// The note on restarting the process after its code changes.
fn restart_note(plugin: &Plugin) -> String {
    match &plugin.kind {
        Kind::Declarative(_) => String::new(),
        Kind::Code(code) => {
            let rebuild = if code.built() {
                "run `wp build` again, then "
            } else {
                ""
            };
            format!(
                " After changing {}, {rebuild}run \"{}: Restart Process\" in the command \
                 palette.",
                code.runtime
                    .entry()
                    .map_or("the process".to_owned(), |entry| format!("`{entry}`")),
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
            if declarative.localization.is_some() {
                links.push(("Interface languages", "contributions/interface-languages"));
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
