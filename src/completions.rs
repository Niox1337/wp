//! `wp completions`: the completion script of a shell.

use std::process::ExitCode;

use crate::args::{self, GLOBAL, Spec};
use crate::lang::{t, tf};

pub const SPEC: Spec = Spec {
    usage: "wp completions bash|zsh|fish|powershell",
    positionals: 1,
    flags: &[],
    help,
};

fn help() -> String {
    args::help(
        "wp completions",
        t!(
            "print the completion script of a shell",
            "输出 shell 的补全脚本"
        ),
        SPEC.usage,
        &[(
            t!("Set it up", "启用方法"),
            t!(
                "bash        add to ~/.bashrc:  source <(wp completions bash)\n\
                 zsh         add to ~/.zshrc after compinit:  source <(wp completions zsh)\n\
                 fish        wp completions fish > ~/.config/fish/completions/wp.fish\n\
                 powershell  add to $PROFILE:  wp completions powershell | Out-String | Invoke-Expression",
                "bash        在 ~/.bashrc 里加上：source <(wp completions bash)\n\
                 zsh         在 ~/.zshrc 的 compinit 之后加上：source <(wp completions zsh)\n\
                 fish        wp completions fish > ~/.config/fish/completions/wp.fish\n\
                 powershell  在 $PROFILE 里加上：wp completions powershell | Out-String | Invoke-Expression"
            ),
        )],
    )
}

/// Runs `wp completions`. `args` are the arguments after `completions`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    let script = match args.positionals.first().map(String::as_str) {
        Some("bash") => bash(),
        Some("zsh") => zsh(),
        Some("fish") => fish(),
        Some("powershell") => powershell(),
        Some(other) => {
            return args.fail(&tf!(
                "there are no completions for {other}, use bash, zsh, fish or powershell",
                "没有 {other} 的补全，请使用 bash、zsh、fish 或 powershell"
            ));
        }
        None => {
            return args.fail(t!(
                "name the shell: bash, zsh, fish or powershell",
                "请写出 shell：bash、zsh、fish 或 powershell"
            ));
        }
    };
    print!("{script}");
    ExitCode::SUCCESS
}

/// The name, the summary and the flags of every command.
fn commands() -> Vec<(&'static str, &'static str, Vec<String>)> {
    crate::commands()
        .into_iter()
        .map(|command| {
            let flags = GLOBAL.iter().chain(command.spec.flags);
            let flags = flags.map(|(flag, _)| format!("--{flag}"));
            let flags = flags.chain(["--help".to_owned()]).collect();
            (command.name, command.summary, flags)
        })
        .collect()
}

/// One `name) set flags` arm of a shell `case` for each command.
fn arms(assign: &str) -> String {
    commands()
        .iter()
        .map(|(name, _, flags)| format!("    {name}) {assign}({}) ;;\n", flags.join(" ")))
        .collect()
}

fn bash() -> String {
    let names: Vec<_> = commands().iter().map(|(name, _, _)| *name).collect();
    format!(
        r#"_wp() {{
  local word="${{COMP_WORDS[COMP_CWORD]}}" flags=()
  COMPREPLY=()
  if [ "$COMP_CWORD" -eq 1 ]; then
    COMPREPLY=($(compgen -W "{}" -- "$word"))
    return
  fi
  case "${{COMP_WORDS[1]}}" in
{}  esac
  if [[ "$word" == -* ]]; then
    COMPREPLY=($(compgen -W "${{flags[*]}}" -- "$word"))
  fi
}}
complete -o default -F _wp wp
"#,
        names.join(" "),
        arms("flags=")
    )
}

fn zsh() -> String {
    let list: String = commands()
        .iter()
        .map(|(name, summary, _)| format!("    '{name}:{}'\n", summary.replace('\'', "'\\''")))
        .collect();
    format!(
        r#"#compdef wp
_wp() {{
  local -a list flags
  list=(
{list}  )
  if (( CURRENT == 2 )); then
    _describe command list
    return
  fi
  case "$words[2]" in
{}  esac
  if [[ "$PREFIX" == -* ]]; then
    compadd -- $flags
  else
    _files
  fi
}}
compdef _wp wp
"#,
        arms("flags=")
    )
}

fn fish() -> String {
    let mut text = String::new();
    for (name, summary, flags) in commands() {
        let summary = summary.replace('\'', "\\'");
        text.push_str(&format!(
            "complete -c wp -n __fish_use_subcommand -f -a {name} -d '{summary}'\n"
        ));
        for flag in flags {
            let flag = flag.trim_start_matches('-');
            text.push_str(&format!(
                "complete -c wp -n '__fish_seen_subcommand_from {name}' -l {flag}\n"
            ));
        }
    }
    text
}

fn powershell() -> String {
    let table: String = commands()
        .iter()
        .map(|(name, _, flags)| format!("    '{name}' = '{}'\n", flags.join(" ")))
        .collect();
    format!(
        r#"Register-ArgumentCompleter -Native -CommandName wp -ScriptBlock {{
  param($word, $line, $cursor)
  $flags = [ordered]@{{
{table}  }}
  $words = $line.CommandElements | ForEach-Object {{ "$_" }}
  $known = if ($words.Count -gt 1) {{ $flags[$words[1]] }}
  $choices = if ($known) {{ $known -split ' ' }} else {{ $flags.Keys }}
  if ($known -and $word -notlike '-*') {{ return }}
  $choices | Where-Object {{ $_ -like "$word*" }} | ForEach-Object {{
    [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
  }}
}}
"#
    )
}
