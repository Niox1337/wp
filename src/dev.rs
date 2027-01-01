//! `wp dev`: opens a separate Winc with the plugin loaded for manual testing.

mod install;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value, json};

use crate::args::{self, Args, Spec};
use crate::build::{self, shown};
use crate::explain::built_in_language;
use crate::lang::{t, tf};
use crate::plugin::language_tag;
use crate::project::{Kind, Project};
use crate::screenshot::PID_FILE;
use crate::{style, winc};

pub const SPEC: Spec = Spec {
    usage: "wp dev [FOLDER] [--fresh] [--approve] [--watch] [--as-user [--from OLDER.zip]] \
            [--locale TAG] [--theme NAME]",
    positionals: 1,
    flags: &[
        ("fresh", false),
        ("approve", false),
        ("watch", false),
        ("as-user", false),
        ("from", true),
        ("locale", true),
        ("theme", true),
    ],
    help,
};

fn help() -> String {
    args::help(
        "wp dev",
        t!(
            "open a separate Winc with the plugin loaded for manual testing",
            "打开一个单独的 Winc，加载插件以便手动测试"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Builds the plugin and opens a Winc whose settings, state and cache live in .wp/profile at the\n\
                    repository root. It opens tests/<plugin folder>/project, or a sample project wp writes.\n\
                    \n\
                    Winc rereads the manifest and the locale files on save. After a change to the process, run\n\
                    \"<name>: Restart Process\" in the command palette. \"<name>: Show Output\" shows what the process\n\
                    writes to standard error.",
                    "构建插件，并打开一个 Winc，它的设置、状态和缓存都放在仓库根目录的 .wp/profile 中。它会打开\n\
                    tests/<插件目录>/project，没有时打开 wp 写出的示例项目。\n\
                    \n\
                    Winc 会在保存时重新读取清单和语言文件。修改进程后，请在命令面板中运行「<名称>：重新启动进程」。\n\
                    「<名称>：查看输出」会显示进程写到标准错误的内容。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--approve        Grant the permissions of the plugin in that profile\n\
                    --fresh          Start from an empty profile\n\
                    --watch          Rebuild when a file of the plugin changes\n\
                    --as-user        Pack the plugin and install the archive as an installed plugin that is not\n\
                    \x20                approved, so the approval dialog shows as it does to users. Not with\n\
                    \x20                --watch or --approve\n\
                    --from OLDER.zip With --as-user, install that older archive as approved first, then pick the\n\
                    \x20                new archive in the Add Plugin menu of that Winc to see the update\n\
                    --locale TAG     The interface language of that Winc: auto, en-US, zh-CN or the tag of a\n\
                    \x20                language from a plugin, such as ja\n\
                    --theme NAME     The theme of that Winc: light, dark or the id of a built-in theme such as\n\
                    \x20                winc-night or sky",
                    "--approve        在该配置中授予插件的权限\n\
                    --fresh          从空配置开始\n\
                    --watch          插件的文件变化时重新构建\n\
                    --as-user        打包插件，并把归档当作未批准的已安装插件安装，这样批准对话框会和用户看到的\n\
                    \x20                一样显示。不能与 --watch 或 --approve 一起使用\n\
                    --from OLDER.zip 配合 --as-user 使用，先把这个旧归档安装为已批准，再在该 Winc 的「添加插件」菜单\n\
                    \x20                中选择新归档，查看更新\n\
                    --locale TAG     该 Winc 的界面语言：auto、en-US、zh-CN 或插件提供的语言标签，如 ja\n\
                    --theme NAME     该 Winc 的主题：light、dark，或内置主题的 id，例如 winc-night 或 sky"
                ),
            ),
        ],
    )
}

/// How often `--watch` looks at the plugin folder.
const POLL: Duration = Duration::from_millis(500);

/// Folders `--watch` does not look into.
const SKIPPED: [&str; 6] = [
    ".winc-bin",
    "target",
    "node_modules",
    ".git",
    ".wp",
    "__pycache__",
];

/// The ids of the built-in themes with a dark appearance and with a light one.
const DARK_THEMES: [&str; 8] = [
    "winc-night",
    "winc-slate",
    "ink",
    "ember",
    "midnight",
    "dusk",
    "veil-night",
    "veil-umber",
];
const LIGHT_THEMES: [&str; 8] = [
    "winc-day",
    "winc-paper",
    "sky",
    "paper",
    "vermilion",
    "mist",
    "veil-snow",
    "veil-linen",
];

/// The extension of the sample file for common languages.
const EXTENSIONS: &[(&str, &str)] = &[
    ("c", "c"),
    ("cpp", "cpp"),
    ("csharp", "cs"),
    ("css", "css"),
    ("csv", "csv"),
    ("dart", "dart"),
    ("diff", "diff"),
    ("dockerfile", "dockerfile"),
    ("go", "go"),
    ("html", "html"),
    ("java", "java"),
    ("javascript", "js"),
    ("json", "json"),
    ("kotlin", "kt"),
    ("latex", "tex"),
    ("lua", "lua"),
    ("makefile", "mk"),
    ("markdown", "md"),
    ("php", "php"),
    ("python", "py"),
    ("ruby", "rb"),
    ("rust", "rs"),
    ("scss", "scss"),
    ("shell", "sh"),
    ("sql", "sql"),
    ("swift", "swift"),
    ("toml", "toml"),
    ("tsx", "tsx"),
    ("typescript", "ts"),
    ("vue", "vue"),
    ("xml", "xml"),
    ("yaml", "yml"),
    ("zig", "zig"),
];

/// The folders of the profile and the environment that makes Winc use them.
struct Profile {
    /// The folder Winc keeps `config.json` in.
    config: PathBuf,
    /// The folder Winc keeps `state.json` in.
    state: PathBuf,
    /// The variables to set.
    env: Vec<(&'static str, PathBuf)>,
    /// The folders that only the user may enter.
    private: Vec<PathBuf>,
}

impl Profile {
    /// The profile layout for the current platform under `root`.
    fn new(root: &Path) -> Self {
        let mut private = Vec::new();
        let (config, state, env) = if cfg!(target_os = "macos") {
            let home = root.join("home");
            let dir = home.join("Library/Application Support/winc");
            let mut env = vec![("HOME", home), ("TMPDIR", root.join("tmp"))];
            private.push(root.join("tmp"));
            // The toolchains find their files through HOME, so they keep the real ones.
            for (name, dir) in [("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup")] {
                if std::env::var_os(name).is_none()
                    && let Some(home) = std::env::var_os("HOME")
                {
                    env.push((name, PathBuf::from(home).join(dir)));
                }
            }
            (dir.clone(), dir, env)
        } else if cfg!(windows) {
            let env = vec![
                ("APPDATA", root.join("appdata")),
                ("LOCALAPPDATA", root.join("localappdata")),
            ];
            (
                root.join("appdata/winc"),
                root.join("localappdata/winc"),
                env,
            )
        } else {
            let env = vec![
                ("XDG_CONFIG_HOME", root.join("config")),
                ("XDG_STATE_HOME", root.join("state")),
                ("XDG_CACHE_HOME", root.join("cache")),
                ("XDG_RUNTIME_DIR", root.join("run")),
            ];
            private.push(root.join("run"));
            (root.join("config/winc"), root.join("state/winc"), env)
        };
        Self {
            config,
            state,
            env,
            private,
        }
    }

    /// Creates the folders. The private ones are readable by the user only.
    fn create(&self) -> Result<(), String> {
        for dir in [&self.config, &self.state] {
            create_dir(dir, false)?;
        }
        for dir in &self.private {
            create_dir(dir, true)?;
        }
        Ok(())
    }

    fn config_file(&self) -> PathBuf {
        self.config.join("config.json")
    }

    fn state_file(&self) -> PathBuf {
        self.state.join("state.json")
    }
}

/// Runs `wp dev`. `args` are the arguments after `dev`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    match start(&args) {
        Ok(code) => code,
        Err(error) => args.fail(&error),
    }
}

fn start(args: &Args) -> Result<ExitCode, String> {
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let winc = winc::find(args.winc().as_deref())?;
    let as_user = args.flag("as-user");
    if as_user && (args.flag("watch") || args.flag("approve")) {
        return Err(t!(
            "--as-user cannot be used with --watch or --approve",
            "--as-user 不能与 --watch 或 --approve 一起使用"
        )
        .to_owned());
    }
    if args.value("from").is_some() && !as_user {
        return Err(t!("--from needs --as-user", "--from 需要 --as-user").to_owned());
    }
    let appearance = appearance(args)?;
    let json = args.flag("json");
    if !json {
        style::section(
            t!("Dev", "开发"),
            &tf!(
                "{} {} in {}",
                "{} {} 位于 {}",
                project.name(),
                project.version(),
                shown(&project.folder)
            ),
        );
    }
    let built = build::build(&project, json)?;

    let ignored = ignore_profile(&project.root);
    let root = project.root.join(".wp/profile");
    if args.flag("fresh") {
        match fs::remove_dir_all(&root) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(format!("{}: {error}", root.display()));
            }
            _ => {}
        }
    }
    let profile = Profile::new(&root);
    profile.create()?;
    let installed = if as_user {
        let from = args.value("from").map(Path::new);
        Some(install::run(&project, &winc, &profile, &built, from)?)
    } else {
        None
    };
    update_json(&profile.config_file(), |config| {
        for (key, value) in &appearance {
            config.insert((*key).to_owned(), Value::String(value.clone()));
        }
        let plugins = entry(config, "plugins")?;
        plugins.insert("enabled".to_owned(), Value::Bool(true));
        let folder = Value::String(project.folder.to_string_lossy().into_owned());
        let dev = plugins
            .entry("dev")
            .or_insert_with(|| Value::Array(Vec::new()));
        let dev =
            (dev.as_array_mut()).ok_or(t!("plugins.dev is not a list", "plugins.dev 不是列表"))?;
        if let Some(installed) = &installed {
            dev.retain(|item| *item != folder);
            let active = entry(plugins, "active")?;
            if installed.updating {
                active.insert(project.id().to_owned(), Value::Bool(true));
            } else {
                active.remove(project.id());
            }
            return Ok(());
        }
        if !dev.contains(&folder) {
            dev.push(folder);
        }
        if args.flag("approve") {
            entry(plugins, "active")?.insert(project.id().to_owned(), Value::Bool(true));
        }
        Ok(())
    })?;
    if args.flag("approve") {
        update_json(&profile.state_file(), |state| {
            let permissions = permissions(project.manifest());
            entry(state, "developmentPlugins")?.insert(
                project.folder.to_string_lossy().into_owned(),
                json!({
                    "id": project.id(),
                    "version": project.version(),
                    "permissions": permissions,
                    "granted": permissions,
                }),
            );
            Ok(())
        })?;
    }
    let open = open_folder(&project)?;

    if json {
        println!(
            "{}",
            json!({
                "winc": winc,
                "profile": root,
                "project": open,
                "archive": installed.as_ref().map(|installed| &installed.archive),
            })
        );
    } else {
        report(
            args,
            &project,
            &winc,
            &root,
            &open,
            ignored,
            installed.as_ref(),
        );
    }
    let mut command = Command::new(&winc);
    command
        .arg("--new-instance")
        .arg(&open)
        .envs(profile.env.iter().map(|(name, dir)| (name, dir)));
    if json {
        command.stdout(Stdio::from(std::io::stderr()));
    }
    let mut child = command.spawn().map_err(|error| {
        tf!(
            "cannot run {}: {error}",
            "无法运行 {}：{error}",
            winc.display()
        )
    })?;
    let pid_file = project.root.join(".wp").join(PID_FILE);
    let _ = fs::write(&pid_file, child.id().to_string());
    let waiting = |error: std::io::Error| {
        tf!(
            "cannot wait for {}: {error}",
            "无法等待 {} 结束：{error}",
            winc.display()
        )
    };
    let code = if args.flag("watch") {
        watch(&project, &mut child, json).map_err(waiting)?
    } else {
        child.wait().map_err(waiting)?.code().unwrap_or(1)
    };
    let _ = fs::remove_file(&pid_file);
    if json {
        println!("{}", json!({ "exit": code }));
    }
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

/// Prints where everything is and how to stop.
fn report(
    args: &Args,
    project: &Project,
    winc: &Path,
    root: &Path,
    open: &Path,
    ignored: bool,
    installed: Option<&install::Installed>,
) {
    let line = |label: &str, path: &Path| {
        println!(
            "  {} {}",
            style::dim(&style::pad(label, 8)),
            style::code(&shown(path))
        );
    };
    println!();
    line("Winc", winc);
    line(t!("Profile", "配置"), root);
    line(t!("Project", "项目"), open);
    if let Some(installed) = installed {
        line(t!("Archive", "归档"), &installed.archive);
    }
    if ignored {
        println!(
            "\n  {} {}",
            style::ok("+"),
            tf!(
                "added {} to {}",
                "已把 {} 添加到 {}",
                style::code(".wp/"),
                style::code(&shown(&project.root.join(".gitignore")))
            )
        );
    }
    let name = project.name();
    println!(
        "\n  {}",
        style::dim(t!(
            "This Winc has its own settings, your own Winc is not touched.",
            "这个 Winc 有自己独立的设置，不会改动你自己的 Winc。"
        ))
    );
    match installed {
        Some(installed) if installed.updating => println!(
            "  {}",
            style::dim(t!(
                "The older version is installed and approved. In Settings, Plugins, choose \"Choose ZIP Archive\" in the \"Add Plugin\" menu and pick the archive to see the update.",
                "旧版本已安装并已批准。在「设置」的「插件」页，打开「添加插件」菜单，选择「选择 ZIP 压缩包」并选取归档，即可看到更新。"
            ))
        ),
        Some(_) => println!(
            "  {}",
            style::dim(t!(
                "The plugin is installed from its archive and not approved. Turn it on in the plugin settings to see the approval dialog.",
                "插件已从它的归档安装，尚未批准。在插件设置中启用它，即可看到批准对话框。"
            ))
        ),
        None if !args.flag("approve") => println!(
            "  {}",
            style::dim(t!(
                "Turn the plugin on in the plugin settings and approve its permissions.",
                "请在插件设置中启用插件，并批准它的权限。"
            ))
        ),
        None => {}
    }
    println!(
        "  {}",
        style::dim(&tf!(
            "The output of the plugin is in the command palette entry \"{name}: Show Output\".",
            "插件的输出在命令面板的「{name}：查看输出」中。"
        ))
    );
    println!(
        "  {}",
        style::dim(t!(
            "Close the Winc window or press Ctrl-C to stop.",
            "关闭 Winc 窗口或按 Ctrl-C 即可停止。"
        ))
    );
    println!();
}

/// The config keys that `--locale` and `--theme` set, with their values.
fn appearance(args: &Args) -> Result<Vec<(&'static str, String)>, String> {
    let mut keys = Vec::new();
    if let Some(locale) = args.value("locale") {
        let tag = if locale == "auto" {
            Some(locale.to_owned())
        } else {
            language_tag(locale)
        };
        let Some(tag) = tag else {
            return Err(tf!(
                "\"{locale}\" is not a language, use auto or a BCP 47 tag such as en-US or ja",
                "\"{locale}\" 不是语言，请使用 auto 或 BCP 47 标签，如 en-US 或 ja"
            ));
        };
        keys.push(("language", tag));
    }
    if let Some(theme) = args.value("theme") {
        if matches!(theme, "light" | "dark") {
            keys.push(("theme", theme.to_owned()));
        } else if let Some((appearance, key)) = [
            ("dark", "darkTheme", &DARK_THEMES),
            ("light", "lightTheme", &LIGHT_THEMES),
        ]
        .iter()
        .find_map(|(appearance, key, names)| names.contains(&theme).then_some((appearance, key)))
        {
            keys.push(("theme", (*appearance).to_owned()));
            keys.push((key, theme.to_owned()));
        } else {
            let names = [&LIGHT_THEMES, &DARK_THEMES].map(|names| names.join(", "));
            return Err(tf!(
                "\"{theme}\" is not a theme, use light, dark or one of {}, {}",
                "\"{theme}\" 不是主题，请使用 light、dark，或下列之一：{}, {}",
                names[0],
                names[1]
            ));
        }
    }
    Ok(keys)
}

/// Adds `.wp/` to the `.gitignore` of the repository root when git does not ignore the profile
/// yet. Returns whether it did.
fn ignore_profile(root: &Path) -> bool {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["check-ignore", "-q", ".wp/profile"])
        .stderr(Stdio::null())
        .status();
    if status.ok().and_then(|status| status.code()) != Some(1) {
        return false;
    }
    let path = root.join(".gitignore");
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(".wp/\n");
    fs::write(path, text).is_ok()
}

/// Reads the JSON object in `path` (an empty one when there is no file), lets `change` edit it
/// and writes it back.
fn update_json(
    path: &Path,
    change: impl FnOnce(&mut Map<String, Value>) -> Result<(), String>,
) -> Result<(), String> {
    let error = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let mut object = match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(Value::Object(object)) => object,
            Ok(_) => {
                return Err(error(&t!(
                    "not a JSON object, delete it or use --fresh",
                    "不是 JSON 对象，请删除它或使用 --fresh"
                )));
            }
            Err(parse) => {
                return Err(error(&tf!(
                    "{parse}, delete it or use --fresh",
                    "{parse}，请删除它或使用 --fresh"
                )));
            }
        },
        Err(read) if read.kind() == ErrorKind::NotFound => Map::new(),
        Err(read) => return Err(error(&read)),
    };
    change(&mut object).map_err(|message| error(&message))?;
    let mut text = serde_json::to_string_pretty(&object).map_err(|failed| error(&failed))?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, text).map_err(|failed| error(&failed))?;
    fs::rename(&temporary, path).map_err(|failed| error(&failed))
}

/// The object under `key`, created when missing.
fn entry<'a>(
    object: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    object
        .entry(key)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or_else(|| tf!("{key} is not an object", "{key} 不是对象"))
}

/// Creates `dir`. A private one is readable by the user only.
fn create_dir(dir: &Path, private: bool) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    }
    #[cfg(not(unix))]
    let _ = private;
    builder
        .create(dir)
        .map_err(|error| format!("{}: {error}", dir.display()))
}

/// The permissions of the manifest as Winc stores them: sorted and without duplicates, the
/// approval to start the main process last.
fn permissions(manifest: &Value) -> Vec<Value> {
    let items = manifest.get("permissions").and_then(Value::as_array);
    // The sort key follows the order of Winc's permission kinds.
    let mut found: Vec<(u8, String, Vec<String>, Value)> = Vec::new();
    for item in items.into_iter().flatten() {
        let kind = item.get("kind").or(Some(item)).and_then(Value::as_str);
        let command = item.get("command").and_then(Value::as_str);
        let args: Vec<String> = item
            .get("args")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|arg| arg.as_str().map(str::to_owned))
            .collect();
        let permission = match (kind, command) {
            (Some("file"), _) if item.get("scope").and_then(Value::as_str) == Some("all") => {
                (1, json!({ "kind": "file", "scope": "all" }))
            }
            (Some("file"), _) => (0, json!("file")),
            (Some("edit"), _) => (2, json!("edit")),
            (Some("keys"), _) => (3, json!("keys")),
            (Some("commands"), _) => (4, json!("commands")),
            (Some("projects"), _) => (5, json!("projects")),
            (Some("terminals"), _) => (6, json!("terminals")),
            (Some("process"), None) => (7, json!("process")),
            (Some("process"), Some(command)) if args.is_empty() && !command.contains('/') => {
                (8, json!({ "kind": "process", "command": command }))
            }
            (Some("process"), Some(command)) => (
                9,
                json!({ "kind": "process", "command": command, "args": args }),
            ),
            _ => continue,
        };
        found.push((
            permission.0,
            command.unwrap_or("").to_owned(),
            args,
            permission.1,
        ));
    }
    found.sort_by(|a, b| (a.0, &a.1, &a.2).cmp(&(b.0, &b.1, &b.2)));
    found.dedup_by(|a, b| (a.0, &a.1, &a.2) == (b.0, &b.1, &b.2));
    found
        .into_iter()
        .map(|(.., value)| value)
        .chain(manifest.get("main").map(|main| activation(manifest, main)))
        .collect()
}

/// The approval to start the process `main` of the manifest. Its signature lists the command of
/// each platform and what starts the process, as compact JSON with sorted keys and lists.
fn activation(manifest: &Value, main: &Value) -> Value {
    let sorted = |value: &Value| {
        let items = value.as_array().into_iter().flatten();
        let mut items: Vec<&str> = items.filter_map(Value::as_str).collect();
        items.sort_unstable();
        items.dedup();
        json!(items)
    };
    let platforms = [&main["platforms"], &manifest["platforms"]]
        .into_iter()
        .find_map(Value::as_array);
    let command = &main["command"];
    let commands: Map<String, Value> = ["linux", "macos", "windows"]
        .into_iter()
        .filter(|name| platforms.is_none_or(|list| list.iter().any(|each| each == name)))
        .filter_map(|name| {
            let line = match command {
                Value::Object(map) => map.get(name).or_else(|| map.get("default"))?,
                line => line,
            };
            Some((name.to_owned(), line.clone()))
        })
        .collect();
    let mut signature = json!({ "commands": commands, "documents": sorted(&main["documents"]) });
    if let Some(patterns) = main.get("documentPatterns") {
        signature["documentPatterns"] = sorted(patterns);
    }
    if let Some(completion) = main.get("completion") {
        signature["completion"] = json!({
            "languages": sorted(&completion["languages"]),
            "transform": completion["transform"] == true,
            "triggerCharacters": sorted(&completion["triggerCharacters"]),
        });
    }
    for key in ["formatting", "hover"] {
        if let Some(section) = main.get(key) {
            signature[key] = json!({ "languages": sorted(&section["languages"]) });
        }
    }
    for key in ["worktrees", "messages"] {
        if main[key] == true {
            signature[key] = json!(true);
        }
    }
    let pages = manifest["contributes"]["pages"].as_array();
    for page in pages.into_iter().flatten() {
        let Some(id) = page["id"].as_str() else {
            continue;
        };
        if let Some(opens) = page.get("opens") {
            signature["pages"][id]["opens"] = sorted(opens);
            if page["openWithOnly"] == true {
                signature["pages"][id]["openWithOnly"] = json!(true);
            }
        }
        if let Some(preview) = page.get("preview") {
            signature["pages"][id]["preview"] = json!({
                "languages": sorted(&preview["languages"]),
                "patterns": sorted(&preview["patterns"]),
            });
        }
    }
    signature.sort_all_objects();
    json!({ "kind": "codeActivation", "signature": signature.to_string() })
}

/// The project to open: the plugin's test project when it has one, otherwise a folder of sample
/// files made once under `.wp/project`.
fn open_folder(project: &Project) -> Result<PathBuf, String> {
    let tests = project.tests_dir().join("project");
    if tests.is_dir() {
        return Ok(tests);
    }
    let dir = project
        .root
        .join(".wp/project")
        .join(project.folder.file_name().unwrap_or_default());
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        for name in sample_names(project.manifest()) {
            let path = dir.join(&name);
            fs::write(&path, "sample\n").map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    Ok(dir)
}

/// The names of the sample files that match what the plugin works on.
fn sample_names(manifest: &Value) -> Vec<String> {
    let strings = |value: Option<&Value>| -> Vec<String> {
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect()
    };
    let list = |key: &str| -> Vec<Value> {
        manifest
            .pointer(&format!("/contributes/{key}"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let extensions = |item: &Value| {
        strings(item.get("extensions"))
            .into_iter()
            .map(|extension| format!("sample.{}", extension.trim_start_matches('.')))
    };
    let mut languages = strings(manifest.pointer("/main/documents"));
    languages.extend(strings(manifest.pointer("/main/completion/languages")));
    let mut names: Vec<String> = Vec::new();
    for page in list("pages") {
        languages.extend(strings(page.pointer("/preview/languages")));
        names.extend(strings(page.pointer("/preview/patterns")));
        names.extend(strings(page.get("opens")));
    }
    names.extend(strings(manifest.pointer("/main/documentPatterns")));
    for key in [
        "snippets",
        "formatters",
        "fixers",
        "languageServers",
        "debuggers",
    ] {
        for item in list(key) {
            let language = item.get("language").and_then(Value::as_str);
            languages.extend(language.map(str::to_owned));
            languages.extend(strings(item.get("languages")));
        }
    }
    let mut declared: Vec<String> = Vec::new();
    for item in list("languages") {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            let known = if built_in_language(id) {
                &mut languages
            } else {
                &mut declared
            };
            known.push(id.to_owned());
        }
        names.extend(extensions(&item));
        names.extend(strings(item.get("fileNames")));
    }
    for item in list("fileIcons") {
        names.extend(extensions(&item));
        names.extend(strings(item.get("fileNames")));
    }
    for language in &languages {
        if language == "*" || declared.contains(language) {
            continue;
        }
        let extension = EXTENSIONS
            .iter()
            .find(|(id, _)| id == language)
            .map_or(language.as_str(), |(_, extension)| extension);
        names.push(format!("sample.{extension}"));
    }
    let mut names: Vec<String> = names
        .into_iter()
        .map(|name| name.replace('*', "sample").replace('?', "x"))
        .filter(|name| !name.is_empty() && !name.contains(['/', '\\']))
        .collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        names.push("sample.txt".to_owned());
    }
    names
}

/// Waits for Winc to exit and meanwhile builds the plugin again when its folder changes.
/// Returns the exit code of Winc.
fn watch(project: &Project, child: &mut Child, json: bool) -> std::io::Result<i32> {
    let mut seen = snapshot(&project.folder);
    let mut changed = false;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.code().unwrap_or(1));
        }
        thread::sleep(POLL);
        let now = snapshot(&project.folder);
        if now != seen {
            seen = now;
            changed = true;
        } else if changed {
            changed = false;
            if !json {
                println!(
                    "  {} {}",
                    style::dim("·"),
                    t!("changed, building", "已变化，正在构建")
                );
            }
            match rebuild(project, json) {
                Ok(()) => {}
                Err(error) => eprintln!("{} {error}", style::error(t!("error:", "错误:"))),
            }
            seen = snapshot(&project.folder);
        }
    }
}

/// Builds the plugin again. Winc reloads the manifest itself, a running process keeps the old
/// program until it is restarted in Winc.
fn rebuild(project: &Project, json: bool) -> Result<(), String> {
    let project = Project::open(Some(&project.folder))?;
    build::build(&project, json)?;
    if !json && project.kind() == Kind::Code {
        println!(
            "  {} {}",
            style::ok("+"),
            tf!(
                "built, restart the process with \"{}: Restart Process\" in the command palette",
                "已构建，请在命令面板中运行「{}：重新启动进程」来重启进程",
                project.name()
            )
        );
    }
    Ok(())
}

/// The files of `folder` with their modification times, without the folders in [`SKIPPED`].
fn snapshot(folder: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut files = BTreeMap::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !SKIPPED.iter().any(|name| entry.file_name() == *name) {
                    pending.push(path);
                }
            } else if let Ok(time) = entry.metadata().and_then(|meta| meta.modified()) {
                files.insert(path, time);
            }
        }
    }
    files
}
