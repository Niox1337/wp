//! The language of the interface: English or Simplified Chinese.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{env, fs, io};

use inquire::InquireError;
use serde_json::json;

use crate::args::{self, Spec};
use crate::init::{Asker, ask::Options};
use crate::style;

fn config_dir() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
    };
    let dir = if cfg!(windows) {
        absolute("APPDATA")?
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")))?
    };
    Some(dir.join("wp"))
}

static SAVED: LazyLock<&str> = LazyLock::new(|| {
    let value = config_dir().and_then(|dir| fs::read_to_string(dir.join("language")).ok());
    match value.as_deref().map(str::trim) {
        Some("en") => "en",
        Some("zh") => "zh",
        _ => "auto",
    }
});

fn uses_chinese(setting: &str) -> bool {
    match setting {
        "en" => false,
        "zh" => true,
        _ => ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|name| env::var(name).ok())
            .find(|value| !value.is_empty())
            .or_else(sys_locale::get_locale)
            .is_some_and(|locale| locale.to_lowercase().starts_with("zh")),
    }
}

static CHINESE: LazyLock<AtomicBool> = LazyLock::new(|| AtomicBool::new(uses_chinese(&SAVED)));

/// Makes the rest of the run speak English.
pub fn english() {
    CHINESE.store(false, Ordering::Relaxed);
}

/// Whether the interface is in Chinese.
pub fn chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

/// The first text, or the second when the interface is in Chinese.
macro_rules! t {
    ($english:expr, $chinese:expr $(,)?) => {
        if $crate::lang::chinese() {
            $chinese
        } else {
            $english
        }
    };
}

/// Like `format!` with the English and the Chinese format string. Arguments after the two
/// strings go to both.
macro_rules! tf {
    ($english:literal, $chinese:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::chinese() {
            format!($chinese $(, $($arg)*)?)
        } else {
            format!($english $(, $($arg)*)?)
        }
    };
}

pub(crate) use {t, tf};

pub const SPEC: Spec = Spec {
    usage: "wp language [en|zh|auto]",
    positionals: 1,
    flags: &[],
    help,
};

fn help() -> String {
    args::help(
        "wp language",
        t!("choose the interface language", "选择界面语言"),
        SPEC.usage,
        &[(
            t!("Language", "语言"),
            t!(
                "en    English\nzh    Simplified Chinese\nauto  Use the environment or system language\n\n\
                 Omit the language to choose it in a terminal. With --yes or without a terminal,\n\
                 wp prints the current setting.",
                "en    英语\nzh    简体中文\nauto  跟随环境变量或系统语言\n\n\
                 不指定语言时，可在终端中选择。使用 --yes 或没有终端时，只显示当前设置。"
            ),
        )],
    )
}

fn save(setting: &str) -> io::Result<()> {
    let dir = config_dir().ok_or_else(|| {
        io::Error::other(t!("cannot find the configuration folder", "找不到配置目录"))
    })?;
    let path = dir.join("language");
    if setting == "auto" {
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    } else {
        fs::create_dir_all(dir)?;
        fs::write(path, setting)
    }
}

const LANGUAGES: Options = &[
    ("en", "English", "English"),
    ("zh", "简体中文", "简体中文"),
    ("auto", "Automatic", "自动"),
];

pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let mut asker = Asker::new(&args);
    let choice = match args.positionals.first().map(String::as_str) {
        Some(value @ ("en" | "zh" | "auto")) => Some(value),
        Some(value) => {
            return args.fail(&tf!(
                "unknown language \"{value}\", use en, zh or auto",
                "未知语言 \"{value}\"，请使用 en、zh 或 auto"
            ));
        }
        None if asker.interactive() => {
            inquire::set_global_render_config(style::theme());
            let cursor = LANGUAGES.iter().position(|(code, ..)| *code == *SAVED);
            match asker.select(
                "language",
                t!("Interface language", "界面语言"),
                LANGUAGES,
                cursor,
            ) {
                Ok(index) => Some(LANGUAGES[index].0),
                Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => {
                    return ExitCode::from(130);
                }
                Err(error) => return args.fail(&error.to_string()),
            }
        }
        None => None,
    };
    if let Some(setting) = choice
        && let Err(error) = save(setting)
    {
        return args.fail(&tf!(
            "cannot save the interface language: {error}",
            "无法保存界面语言：{error}"
        ));
    }
    if args.flag("json") {
        println!("{}", json!({ "language": choice.unwrap_or(*SAVED) }));
    } else if let Some(setting) = choice {
        CHINESE.store(uses_chinese(setting), Ordering::Relaxed);
        let message = if setting == "auto" {
            t!(
                "Interface language set to automatic.",
                "界面语言已设为自动。"
            )
        } else {
            t!(
                "Interface language set to English.",
                "界面语言已设为简体中文。"
            )
        };
        println!("{message}");
    } else {
        println!("{}", *SAVED);
    }
    ExitCode::SUCCESS
}
