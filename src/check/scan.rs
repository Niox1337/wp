//! The red-line scan: patterns in the manifest, the source files and the files git tracks.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use regex::RegexSet;

use super::{Ctx, Level, Report, is_source, read_text};
use crate::lang::t;

/// Which files a rule looks at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `plugin.json`, every matching line is reported.
    Manifest,
    /// The source files of the plugin, each rule is reported once per file.
    Source,
    /// Every file git tracks in the repository, each rule is reported once per file.
    Tracked,
}

struct Rule {
    code: &'static str,
    level: Level,
    scope: Scope,
    /// A regular expression matched against one line.
    pattern: &'static str,
    /// What was found and why it matters, in English and in Chinese.
    message: (&'static str, &'static str),
    docs: &'static str,
}

const SECURITY: &str = "usage/security/#requirements-for-plugin-authors";
const SHELL: &str = "contributions/commands/#direct-launch";
const VARIABLES: &str = "manifest/variables/";

const NETWORK: (&str, &str) = (
    "A network client or socket. A plugin that reaches the network can send what it reads from the workspace elsewhere, so keep it to what the plugin needs and say so in the README",
    "网络客户端或套接字。能访问网络的插件可以把从工作区读到的内容发送到别处，所以只在插件确实需要时使用，并在 README 里说明",
);
const TELEMETRY: (&str, &str) = (
    "A telemetry or analytics SDK. Collecting usage data without the user asking for it is not allowed in a plugin",
    "遥测或分析 SDK。插件不允许在用户没有要求的情况下收集使用数据",
);
const DYNAMIC: (&str, &str) = (
    "Code that is evaluated or loaded at run time. It hides what the plugin does from a reviewer and from the user who approved it",
    "在运行时求值或加载的代码。它让审核者和批准过此插件的用户看不出插件做了什么",
);
const SUBPROCESS: (&str, &str) = (
    "A subprocess started through a shell. Quoting mistakes turn file names and document text into commands, so pass the program and its arguments separately",
    "通过 shell 启动的子进程。引号写错会让文件名和文档文本变成命令，所以请把程序和参数分开传递",
);
const OUTSIDE: (&str, &str) = (
    "A write to an absolute path or the home folder. A plugin should keep its files in the workspace and in its own folder",
    "写入绝对路径或主目录。插件应该把文件放在工作区和自己的目录里",
);
const OBFUSCATED: (&str, &str) = (
    "Minified or encoded source. A reviewer cannot read it, so publish the readable source and build the minified file from it",
    "压缩或编码过的源码。审核者无法阅读，所以请发布可读的源码，再由它构建压缩后的文件",
);
/// The message of a secret rule in English and in Chinese: what was found and why it matters.
macro_rules! secret {
    ($what:literal, $chinese:literal) => {
        (
            concat!(
                $what,
                " is committed to the repository. Anyone who can read it can use it, so revoke it and remove it from the history"
            ),
            concat!(
                $chinese,
                "已提交到仓库。任何能读到它的人都能使用它，所以请撤销它，并把它从历史记录中删除"
            ),
        )
    };
}

/// The patterns to look for. Add a row to cover another pattern.
const RULES: &[Rule] = &[
    Rule {
        code: "manifest.shell",
        level: Level::Warning,
        scope: Scope::Manifest,
        pattern: r#""shell"\s*:\s*true"#,
        message: (
            "A command with shell true runs through the system shell, where quoting mistakes become command injection. Use shell false and args unless the command needs a pipe or a redirection",
            "shell 为 true 的命令会通过系统 shell 运行，引号写错就会变成命令注入。除非命令需要管道或重定向，否则请使用 shell false 加 args",
        ),
        docs: SHELL,
    },
    Rule {
        code: "manifest.document-text",
        level: Level::Warning,
        scope: Scope::Manifest,
        pattern: r"\$\{selection:text\}",
        message: (
            "Selected document text becomes part of a command line, so the content of a document can inject arguments or shell syntax. Send it on standard input with stdin selection instead",
            "选中的文档文本会成为命令行的一部分，文档内容因此可以注入参数或 shell 语法。请改用 stdin selection，通过标准输入传递",
        ),
        docs: VARIABLES,
    },
    Rule {
        code: "source.network",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r#"^\s*(?:import|from)\s+(?:requests|urllib\.request|urllib3|http\.client|httpx|aiohttp|websockets?|socket|ftplib|smtplib|telnetlib|xmlrpc\.client)\b"#,
        message: NETWORK,
        docs: SECURITY,
    },
    Rule {
        code: "source.network",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r#"(?:require\(\s*|from\s+)["'](?:node:)?(?:https?|http2|net|tls|dgram|node-fetch|axios|got|undici|ws)["']|\bfetch\s*\(|XMLHttpRequest|\bnew\s+WebSocket\b"#,
        message: NETWORK,
        docs: SECURITY,
    },
    Rule {
        code: "source.network",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r#"\b(?:reqwest|ureq|hyper|isahc|attohttpc|tungstenite)::|\bstd::net::|\b(?:TcpStream|TcpListener|UdpSocket)\b|"net/http"|\bnet\.Dial|\bstd\.(?:net|http)\b|#include\s*<(?:sys/socket|netinet/in|arpa/inet|netdb|curl/curl)\.h>"#,
        message: NETWORK,
        docs: SECURITY,
    },
    Rule {
        code: "source.telemetry",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r"(?i)\b(?:sentry|posthog|mixpanel|amplitude|bugsnag|rollbar|newrelic|datadog|google-analytics|gtag|applicationinsights|opentelemetry|analytics-node|analytics-python|plausible|matomo|hotjar|fullstory|logrocket)\b",
        message: TELEMETRY,
        docs: SECURITY,
    },
    Rule {
        code: "source.dynamic-code",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r"(?:^|[^.\w])(?:eval|exec)\s*\(|\bnew\s+Function\s*\(|\bvm\.run\w*\(|__import__\s*\(|importlib\.import_module|\b(?:require|import)\(\s*[A-Za-z_]|\b(?:dlopen|LoadLibrary\w*)\s*\(|libloading::Library|ctypes\.(?:CDLL|cdll)",
        message: DYNAMIC,
        docs: SECURITY,
    },
    Rule {
        code: "source.shell",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r#"\bshell\s*[=:]\s*[Tt]rue\b|\bos\.(?:system|popen)\s*\(|\bexecSync\s*\(|child_process\W+exec\s*\(|Command::new\(\s*"(?:sh|bash|zsh|fish|cmd|cmd\.exe|powershell|pwsh)"|exec\.Command\(\s*"(?:sh|bash|cmd)"|(?:^|[^.\w])(?:system|popen)\s*\("#,
        message: SUBPROCESS,
        docs: SECURITY,
    },
    Rule {
        code: "source.outside-write",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r#"\b(?:homedir|expanduser|home_dir|UserHomeDir)\s*\(|\bPath\.home\s*\(|\$HOME\b|%USERPROFILE%|\b(?:open|writeFile(?:Sync)?|appendFile(?:Sync)?|File::create|fs::write|os\.Create|write_text)\s*\(\s*r?["'](?:/|~|[A-Za-z]:[\\/])"#,
        message: OUTSIDE,
        docs: SECURITY,
    },
    Rule {
        code: "source.obfuscated",
        level: Level::Warning,
        scope: Scope::Source,
        pattern: r"[A-Za-z0-9+/]{300,}={0,2}|\b[0-9a-fA-F]{128,}\b",
        message: OBFUSCATED,
        docs: SECURITY,
    },
    Rule {
        code: "secret.private-key",
        level: Level::Error,
        scope: Scope::Tracked,
        pattern: r"-----BEGIN (?:[A-Z]+ )*PRIVATE KEY(?: BLOCK)?-----",
        message: secret!("A private key", "私钥"),
        docs: SECURITY,
    },
    Rule {
        code: "secret.github",
        level: Level::Error,
        scope: Scope::Tracked,
        pattern: r"\bgh[pousr]_[A-Za-z0-9]{36,255}\b|\bgithub_pat_[A-Za-z0-9_]{22,}\b",
        message: secret!("A GitHub token", "GitHub 令牌"),
        docs: SECURITY,
    },
    Rule {
        code: "secret.aws",
        level: Level::Error,
        scope: Scope::Tracked,
        pattern: r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        message: secret!("An AWS access key", "AWS 访问密钥"),
        docs: SECURITY,
    },
    Rule {
        code: "secret.slack",
        level: Level::Error,
        scope: Scope::Tracked,
        pattern: r"\bxox[abprs]-[A-Za-z0-9-]{10,}\b",
        message: secret!("A Slack token", "Slack 令牌"),
        docs: SECURITY,
    },
    Rule {
        code: "secret.api-key",
        level: Level::Error,
        scope: Scope::Tracked,
        pattern: r"\bsk-(?:proj-|live-|ant-)?[A-Za-z0-9_-]{20,}\b|\bAIza[0-9A-Za-z_-]{35}\b|\b[sr]k_live_[0-9A-Za-z]{20,}\b|\bnpm_[A-Za-z0-9]{36}\b|\bhf_[A-Za-z0-9]{34,}\b",
        message: secret!("An API key or token", "API 密钥或令牌"),
        docs: SECURITY,
    },
];

/// The longest line of a source file that is not minified.
const MAX_LINE: usize = 1000;

struct Ruleset {
    rules: Vec<&'static Rule>,
    set: RegexSet,
}

impl Ruleset {
    fn new(scope: Scope) -> Self {
        let rules: Vec<&Rule> = RULES.iter().filter(|rule| rule.scope == scope).collect();
        let set = RegexSet::new(rules.iter().map(|rule| rule.pattern)).expect("valid patterns");
        Self { rules, set }
    }

    /// The rules that match each line of `text`. A code in `seen` is skipped and every code
    /// found is added to it, so a code is reported once for the text unless `every` is set.
    fn scan(
        &self,
        text: &str,
        seen: &mut BTreeSet<&'static str>,
        every: bool,
    ) -> Vec<(&'static Rule, usize)> {
        let mut found = Vec::new();
        for (number, line) in text.lines().enumerate() {
            for index in self.set.matches(line) {
                let rule = self.rules[index];
                if every || seen.insert(rule.code) {
                    found.push((rule, number + 1));
                }
            }
        }
        found
    }
}

pub fn run(ctx: &Ctx, report: &mut Report) {
    let add = |report: &mut Report, rule: &Rule, file: &str, line: usize| {
        report
            .add(rule.level, rule.code, t!(rule.message.0, rule.message.1))
            .at(file, Some(line))
            .docs(rule.docs);
    };
    for (rule, line) in Ruleset::new(Scope::Manifest).scan(&ctx.text, &mut BTreeSet::new(), true) {
        add(report, rule, "plugin.json", line);
    }
    let source = Ruleset::new(Scope::Source);
    for entry in ctx
        .tree
        .iter()
        .filter(|entry| !entry.link && is_source(&entry.path))
    {
        let Some(text) = ctx.read(&entry.path) else {
            continue;
        };
        let mut seen = BTreeSet::new();
        if let Some(line) = text.lines().position(|line| line.len() > MAX_LINE) {
            seen.insert("source.obfuscated");
            report
                .add(
                    Level::Warning,
                    "source.obfuscated",
                    t!(OBFUSCATED.0, OBFUSCATED.1),
                )
                .at(&entry.path, Some(line + 1))
                .docs(SECURITY);
        }
        for (rule, line) in source.scan(&text, &mut seen, false) {
            add(report, rule, &entry.path, line);
        }
    }
    let secrets = Ruleset::new(Scope::Tracked);
    for (shown, path) in tracked(ctx) {
        let Some(text) = read_text(&path) else {
            continue;
        };
        for (rule, line) in secrets.scan(&text, &mut BTreeSet::new(), false) {
            add(report, rule, &shown, line);
        }
    }
}

/// The files git tracks under the repository root, as the path to show and the path to read.
/// Without git the files of the plugin folder stand in.
fn tracked(ctx: &Ctx) -> Vec<(String, PathBuf)> {
    let root = &ctx.project.root;
    let listed = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output()
        .ok()
        .filter(|output| output.status.success());
    match listed {
        Some(output) => String::from_utf8_lossy(&output.stdout)
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(|path| (path.to_owned(), root.join(path)))
            .collect(),
        None => ctx
            .tree
            .iter()
            .map(|entry| (entry.path.clone(), ctx.project.folder.join(&entry.path)))
            .collect(),
    }
}
