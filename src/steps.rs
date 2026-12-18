//! The steps of a command that changes something: shown first, confirmed when they leave the
//! machine, skipped in a dry run and listed when the command ends.

use std::io::IsTerminal;
use std::process::ExitCode;

use inquire::Confirm;
use serde_json::{Value, json};

use crate::args::Args;
use crate::lang::{t, tf};
use crate::style;

/// One step of a command and whether it was carried out.
struct Step {
    title: String,
    done: bool,
}

pub struct Steps {
    json: bool,
    yes: bool,
    dry_run: bool,
    log: Vec<Step>,
}

impl Steps {
    pub fn new(args: &Args) -> Self {
        Self {
            json: args.flag("json"),
            yes: args.flag("yes"),
            dry_run: args.flag("dry-run"),
            log: Vec::new(),
        }
    }

    pub fn dry_run(&self) -> bool {
        self.dry_run
    }

    /// Prints a line, to standard error when standard output carries the JSON object.
    pub fn say(&self, line: &str) {
        if self.json {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    }

    /// Prints a section heading like [`style::section`] does.
    pub fn section(&self, title: &str, explanation: &str) {
        if !self.json {
            style::section(title, explanation);
        }
    }

    /// Lists a step that a dry run skips.
    fn plan(&mut self, title: &str, commands: &[String]) {
        if !self.json {
            println!(
                "{}",
                tf!("  {} would {title}", "  {} 将会{title}", style::dim("-"))
            );
            for command in commands {
                println!("      {}", style::code(command));
            }
        }
        self.log.push(Step {
            title: title.to_owned(),
            done: false,
        });
    }

    /// Shows what is about to leave the machine and asks. `Ok(false)` in a dry run, where the
    /// step is only listed. Stops with an error when the confirmation is declined.
    pub fn approve(&mut self, title: &str, commands: &[String]) -> Result<bool, String> {
        if self.dry_run {
            self.plan(title, commands);
            return Ok(false);
        }
        self.section(
            &capitalized(title),
            t!(
                "This leaves your machine.",
                "这一步会把内容发到你的电脑之外。"
            ),
        );
        for command in commands {
            self.say(&format!("  {}", style::code(command)));
        }
        if !self.confirmed()? {
            return Err(tf!("you declined to {title}", "你拒绝了这一步：{title}"));
        }
        Ok(true)
    }

    /// Records a step that was carried out.
    pub fn done(&mut self, title: &str) {
        self.log.push(Step {
            title: title.to_owned(),
            done: true,
        });
        if !self.json {
            println!("  {} {title}", style::ok("+"));
        }
    }

    /// Carries out one step. `commands` are shown as what the step runs. In a dry run the step
    /// is only listed and `None` comes back. With `ask` the step is shown and confirmed first.
    /// Stops with an error when the confirmation is declined or `act` fails.
    pub fn run<T>(
        &mut self,
        title: &str,
        commands: &[String],
        ask: bool,
        act: impl FnOnce() -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        if ask {
            if !self.approve(title, commands)? {
                return Ok(None);
            }
        } else if self.dry_run {
            self.plan(title, commands);
            return Ok(None);
        }
        let value = act()?;
        self.done(title);
        Ok(Some(value))
    }

    /// Asks a yes or no question. The answer is yes with `--yes` and in a dry run, and an
    /// error when there is no terminal to ask on.
    pub fn ask(&self, question: &str) -> Result<bool, String> {
        if self.yes || self.dry_run {
            return Ok(true);
        }
        confirm(question)
    }

    fn confirmed(&self) -> Result<bool, String> {
        if self.yes {
            return Ok(true);
        }
        confirm(t!("Go ahead?", "继续吗？"))
    }

    /// The steps as JSON: each title with whether it was carried out.
    fn listed(&self) -> Vec<Value> {
        (self.log.iter())
            .map(|step| json!({ "step": step.title, "done": step.done }))
            .collect()
    }

    /// Ends the command with `result`, which is printed as JSON with the steps added.
    pub fn finish(&self, mut result: Value) -> ExitCode {
        if self.json {
            result["dryRun"] = json!(self.dry_run);
            result["steps"] = json!(self.listed());
            println!("{result}");
        }
        ExitCode::SUCCESS
    }

    /// Ends the command with the failure `error` and what was done before it.
    pub fn fail(&self, error: &str) -> ExitCode {
        let done: Vec<&str> = (self.log.iter())
            .filter(|step| step.done)
            .map(|step| step.title.as_str())
            .collect();
        if self.json {
            println!(
                "{}",
                json!({ "error": error, "dryRun": self.dry_run, "steps": self.listed() })
            );
        } else {
            eprintln!("{} {error}", style::error(t!("error:", "错误:")));
            if !done.is_empty() {
                eprintln!("\n{}", t!("Already done:", "已完成："));
                for title in done {
                    eprintln!("  {} {title}", style::ok("+"));
                }
            }
        }
        ExitCode::FAILURE
    }
}

fn confirm(question: &str) -> Result<bool, String> {
    if !std::io::stdin().is_terminal() {
        return Err(tf!(
            "there is no terminal to ask \"{question}\" on, pass --yes to agree",
            "没有终端可以询问 \"{question}\"，加上 --yes 表示同意"
        ));
    }
    inquire::set_global_render_config(style::theme());
    Confirm::new(question)
        .with_default(false)
        .prompt()
        .map_err(|error| error.to_string())
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
