//! `wp link` and `wp unlink`: add the plugin folder to the development plugins in the config of
//! the author's own Winc, or remove it.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};

use crate::args::{self, Args, Spec};
use crate::build::shown;
use crate::lang::{t, tf};
use crate::project::{Project, strip_jsonc};
use crate::steps::Steps;
use crate::{edit, style, winc};

pub const LINK: Spec = Spec {
    usage: "wp link [FOLDER]",
    positionals: 1,
    flags: &[],
    help: link_help,
};

pub const UNLINK: Spec = Spec {
    usage: "wp unlink [FOLDER]",
    positionals: 1,
    flags: &[],
    help: unlink_help,
};

fn link_help() -> String {
    args::help(
        "wp link",
        t!(
            "load the plugin as a development plugin in your own Winc",
            "把插件作为开发插件加载到你自己的 Winc 中"
        ),
        LINK.usage,
        &[(
            t!("What it does", "功能"),
            t!(
                "Adds the plugin folder to plugins.dev in the config.json of your own Winc and asks first. It\n\
                 never approves permissions and never turns plugins on. When the Plugins module is off it says where\n\
                 to turn it on. Does nothing when the folder is already there.",
                "把插件目录添加到你自己的 Winc 的 config.json 中的 plugins.dev，添加前会先询问。它从不批准权限，\n\
                 也从不启用插件。插件模块关闭时，它会告诉你在哪里打开。目录已在其中时什么也不做。"
            ),
        )],
    )
}

fn unlink_help() -> String {
    args::help(
        "wp unlink",
        t!(
            "remove the plugin from the development plugins of your own Winc",
            "把插件从你自己的 Winc 的开发插件中移除"
        ),
        UNLINK.usage,
        &[(
            t!("What it does", "功能"),
            t!(
                "Removes the plugin folder from plugins.dev in the config.json of your own Winc and asks first.\n\
                 Does nothing when the folder is not there.",
                "从你自己的 Winc 的 config.json 中的 plugins.dev 移除插件目录，移除前会先询问。\n\
                 目录不在其中时什么也不做。"
            ),
        )],
    )
}

/// Runs `wp link` or, with `link` false, `wp unlink`. `args` are the arguments after the command.
pub fn run(args: &[String], link: bool) -> ExitCode {
    let args = match args::parse(if link { &LINK } else { &UNLINK }, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut steps = Steps::new(&args);
    match change(&args, &mut steps, link) {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

fn change(args: &Args, steps: &mut Steps, link: bool) -> Result<Value, String> {
    let project = Project::open(args.positionals.first().map(Path::new))?;
    let winc = winc::find(args.winc().as_deref()).ok();
    let file = winc::config_file(winc.as_deref()).ok_or(t!(
        "cannot find the config folder of Winc, HOME is not set",
        "找不到 Winc 的配置目录，HOME 未设置"
    ))?;
    steps.section(
        if link {
            t!("Link", "链接")
        } else {
            t!("Unlink", "取消链接")
        },
        &tf!(
            "{} {} in {}",
            "{} {} 位于 {}",
            project.name(),
            project.version(),
            shown(&project.folder)
        ),
    );
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => "{}\n".to_owned(),
        Err(error) => return Err(format!("{}: {error}", file.display())),
    };
    let config: Value = serde_json::from_str(&strip_jsonc(&text))
        .map_err(|error| format!("{}: {error}", file.display()))?;
    let enabled = config.pointer("/plugins/enabled") == Some(&Value::Bool(true));
    let listed = (config.pointer("/plugins/dev").and_then(Value::as_array))
        .into_iter()
        .flatten();
    let folder = project.folder.to_string_lossy().into_owned();
    let same = |entry: &&str| match dunce::canonicalize(entry) {
        Ok(entry) => entry == project.folder,
        Err(_) => *entry == folder,
    };
    let matching: Vec<&str> = listed.filter_map(Value::as_str).filter(same).collect();
    let path = ["plugins", "dev"];
    let failed = |error: String| format!("{}: {error}", file.display());
    let edited = if link && matching.is_empty() {
        Some(edit::push(&text, &path, &json!(folder)).map_err(failed)?)
    } else if !link && !matching.is_empty() {
        let mut edited = text.clone();
        for entry in matching {
            edited = edit::remove_item(&edited, &path, &json!(entry))
                .map_err(failed)?
                .unwrap_or(edited);
        }
        Some(edited)
    } else {
        None
    };
    let Some(edited) = edited else {
        let (folder, config) = (shown(&project.folder), file.display());
        let message = if link {
            tf!(
                "Nothing to change, {folder} is already in plugins.dev in {config}.",
                "无需更改，{folder} 已在 {config} 的 plugins.dev 中。"
            )
        } else {
            tf!(
                "Nothing to change, {folder} is not in plugins.dev in {config}.",
                "无需更改，{folder} 不在 {config} 的 plugins.dev 中。"
            )
        };
        steps.say(&format!("  {}", style::dim(&message)));
        return Ok(json!({ "plugin": project.id(), "config": file, "changed": false }));
    };
    steps.say(&format!("  {}", style::code(&file.display().to_string())));
    let mark = if link {
        style::ok("+")
    } else {
        style::error("-")
    };
    steps.say(&format!("  {mark} plugins.dev \"{folder}\""));
    if !steps.ask(t!("Write this change?", "写入这项更改？"))? {
        return Err(tf!(
            "you declined to change {}",
            "你拒绝了对 {} 的更改",
            file.display()
        ));
    }
    write(&file, &edited)?;
    let title = if link {
        tf!(
            "add {} to plugins.dev",
            "把 {} 添加到 plugins.dev",
            shown(&project.folder)
        )
    } else {
        tf!(
            "remove {} from plugins.dev",
            "把 {} 从 plugins.dev 中移除",
            shown(&project.folder)
        )
    };
    steps.done(&title);
    if link && !enabled {
        steps.say(&format!(
            "  {}",
            style::dim(t!(
                "The Plugins module is off. Turn it on in Settings, Modules, Plugins.",
                "插件模块已关闭。请在「设置」「模块」「插件」中打开它。"
            ))
        ));
    }
    if link {
        steps.say(&format!(
            "  {}",
            style::dim(t!(
                "Turn the plugin on in the plugin settings and approve its permissions there.",
                "请在插件设置中启用插件，并在那里批准它的权限。"
            ))
        ));
    }
    Ok(json!({
        "plugin": project.id(),
        "config": file,
        "changed": true,
        "pluginsEnabled": enabled,
    }))
}

/// Writes `text` to `file`, or to the file a link there leads to, through a temporary file next
/// to it. The file keeps its permissions.
fn write(file: &Path, text: &str) -> Result<(), String> {
    let file = &dunce::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let error = |error: std::io::Error| format!("{}: {error}", file.display());
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(error)?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(".tmp");
    fs::write(&temporary, text).map_err(error)?;
    if let Ok(meta) = fs::metadata(file) {
        fs::set_permissions(&temporary, meta.permissions()).map_err(error)?;
    }
    fs::rename(&temporary, file).map_err(error)
}
