//! Command line parsing: positionals, `--flag`, `--flag value` and `--flag=value`.

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::json;

use crate::lang::{self, t, tf};
use crate::style;

/// The flags every command accepts. The second field tells whether the flag takes a value.
pub const GLOBAL: &[(&str, bool)] = &[("json", false), ("yes", false), ("winc", true)];

/// What a command accepts.
pub struct Spec {
    /// The usage line shown after a mistake.
    pub usage: &'static str,
    /// The most positional arguments the command takes.
    pub positionals: usize,
    /// The flags of the command besides the global ones, with whether each takes a value.
    pub flags: &'static [(&'static str, bool)],
    /// The text of `--help`.
    pub help: fn() -> String,
}

/// The text of `--help` of one command: what it does, its usage line, `sections` as headings
/// with their text, and the options every command takes.
pub fn help(command: &str, summary: &str, usage: &str, sections: &[(&str, &str)]) -> String {
    let options = t!(
        "--json       Print one JSON object on standard output\n\
         --yes        Answer every question with its default\n\
         --winc PATH  The Winc program to use\n\
         -h, --help   Show this help",
        "--json       在标准输出上输出一个 JSON 对象\n\
         --yes        所有问题都用默认答案\n\
         --winc PATH  要使用的 Winc 程序\n\
         -h, --help   显示此帮助"
    );
    let mut text = format!("{} {summary}\n", style::accent(command));
    let sections = [(t!("Usage", "用法"), usage)]
        .into_iter()
        .chain(sections.iter().copied());
    for (title, body) in sections.chain([(t!("Options", "选项"), options)]) {
        text.push_str(&format!("\n{}\n", style::bold(title)));
        for line in body.lines() {
            text.push_str(format!("  {line}").trim_end());
            text.push('\n');
        }
    }
    text
}

/// The arguments of one command.
pub struct Args {
    pub positionals: Vec<String>,
    flags: Vec<(String, Option<String>)>,
}

impl Args {
    /// Whether `--name` was given.
    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, _)| flag == name)
    }

    /// The value of the last `--name`.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(flag, _)| flag == name)
            .and_then(|(_, value)| value.as_deref())
    }

    /// The Winc program given with `--winc`.
    pub fn winc(&self) -> Option<PathBuf> {
        self.value("winc").map(PathBuf::from)
    }

    /// Reports `message` as the failure of the command: a JSON object on standard output with
    /// `--json`, otherwise a line on standard error.
    pub fn fail(&self, message: &str) -> ExitCode {
        if self.flag("json") {
            println!("{}", json!({ "error": message }));
        } else {
            eprintln!("{} {message}", style::error(t!("error:", "错误：")));
        }
        ExitCode::FAILURE
    }
}

/// Parses the arguments after the command name. `--help` prints the help and ends in the exit
/// code 0. A mistake is printed with the usage line and ends in the exit code 2.
///
/// With `--json` the run speaks English, so that the output does not depend on the language.
pub fn parse(spec: &Spec, args: &[String]) -> Result<Args, ExitCode> {
    if args.iter().any(|arg| arg == "--json") {
        lang::english();
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print!("{}", (spec.help)());
        return Err(ExitCode::SUCCESS);
    }
    read(spec, args).map_err(|message| {
        eprintln!(
            "{} {message}\n\n{} {}",
            style::error(t!("error:", "错误：")),
            style::bold(t!("usage:", "用法：")),
            spec.usage
        );
        ExitCode::from(2)
    })
}

fn read(spec: &Spec, args: &[String]) -> Result<Args, String> {
    let mut parsed = Args {
        positionals: Vec::new(),
        flags: Vec::new(),
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let arg = if arg == "-o" && spec.flags.iter().any(|(name, _)| *name == "output") {
            "--output"
        } else {
            arg
        };
        let Some(flag) = arg.strip_prefix("--").filter(|flag| !flag.is_empty()) else {
            if arg.len() > 1
                && arg.starts_with('-')
                && !arg[1..].starts_with(|c: char| c.is_ascii_digit())
            {
                return Err(tf!("unknown flag \"{arg}\"", "未知选项 \"{arg}\""));
            }
            parsed.positionals.push(arg.to_owned());
            continue;
        };
        let (name, inline) = match flag.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (flag, None),
        };
        let Some(&(_, takes_value)) = GLOBAL
            .iter()
            .chain(spec.flags)
            .find(|(known, _)| *known == name)
        else {
            return Err(tf!("unknown flag \"--{name}\"", "未知选项 \"--{name}\""));
        };
        let value = match (takes_value, inline) {
            (true, Some(value)) => Some(value),
            (true, None) => Some(
                rest.next()
                    .ok_or_else(|| tf!("--{name} needs a value", "--{name} 需要一个值"))?
                    .clone(),
            ),
            (false, None) => None,
            (false, Some(_)) => return Err(tf!("--{name} takes no value", "--{name} 不带值")),
        };
        parsed.flags.push((name.to_owned(), value));
    }
    match parsed.positionals.get(spec.positionals) {
        Some(extra) => Err(tf!(
            "unexpected argument \"{extra}\"",
            "多余的参数 \"{extra}\""
        )),
        None => Ok(parsed),
    }
}
