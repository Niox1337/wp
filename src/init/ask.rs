//! Questions of `wp init`. Each one takes its answer from a flag, from a prompt or, when nobody
//! can be asked, from a default.

use std::io::IsTerminal;

use inquire::validator::Validation;
use inquire::{InquireError, MultiSelect, Select, Text};

use crate::args::Args;
use crate::lang::{t, tf};
use crate::style;

pub type Answer<T> = Result<T, InquireError>;

/// The choices of a list question: the value a flag takes and the text a prompt shows in English
/// and in Chinese.
pub type Options<'a> = &'a [(&'a str, &'a str, &'a str)];

/// Accepts any text.
pub fn anything(_: &str) -> Result<(), String> {
    Ok(())
}

/// A text question.
pub struct Question<'a> {
    /// The flag that answers the question.
    pub flag: &'static str,
    pub message: &'a str,
    /// The answer when nobody is asked, and what a prompt accepts when the reply is empty.
    pub default: Option<&'a str>,
    /// Text a prompt starts with. It is also the answer when nobody is asked and there is no
    /// default.
    pub initial: &'a str,
    pub placeholder: &'a str,
    pub help: &'a str,
}

impl<'a> Question<'a> {
    pub fn new(flag: &'static str, message: &'a str) -> Self {
        Self {
            flag,
            message,
            default: None,
            initial: "",
            placeholder: "",
            help: "",
        }
    }
}

/// How a question without a flag is answered when a person can be asked.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    /// By a prompt.
    Prompt,
    /// By its default, or by a prompt when it has none that is valid.
    Defaults,
    /// By a prompt, even when its flag is given.
    Edit,
}

/// Where the answers come from.
pub struct Asker<'a> {
    args: &'a Args,
    pub(super) mode: Mode,
    /// Whether questions may be put to a person: standard input is a terminal and `--yes` is
    /// not given.
    interactive: bool,
    /// Whether headings are left out because standard output carries only JSON.
    quiet: bool,
    heading: Option<(&'static str, &'static str)>,
    used: Vec<&'static str>,
}

/// The text of a failed question: the message of a custom error as it is.
pub fn failure(error: InquireError) -> String {
    match error {
        InquireError::Custom(error) => error.to_string(),
        error => error.to_string(),
    }
}

fn error(message: String) -> InquireError {
    InquireError::Custom(message.into())
}

fn missing(flag: &str) -> InquireError {
    error(tf!(
        "--{flag} is needed: there is no one to ask, so pass it as a flag",
        "需要 --{flag}：当前无法提问，请用选项传入"
    ))
}

/// Turns the result of a check into the verdict of a prompt validator.
fn verdict(result: Result<(), String>) -> Result<Validation, inquire::CustomUserError> {
    Ok(match result {
        Ok(()) => Validation::Valid,
        Err(problem) => Validation::Invalid(problem.into()),
    })
}

impl<'a> Asker<'a> {
    pub fn new(args: &'a Args) -> Self {
        Self {
            args,
            mode: Mode::Prompt,
            interactive: std::io::stdin().is_terminal() && !args.flag("yes"),
            quiet: args.flag("json"),
            heading: None,
            used: Vec::new(),
        }
    }

    pub fn interactive(&self) -> bool {
        self.interactive
    }

    /// Whether standard output carries only JSON.
    pub fn quiet(&self) -> bool {
        self.quiet
    }

    /// Announces the questions that follow. The heading shows only if one of them is asked.
    pub fn section(&mut self, title: &'static str, explanation: &'static str) {
        self.heading = Some((title, explanation));
    }

    fn flush(&mut self) {
        if let Some((title, explanation)) = self.heading.take()
            && !self.quiet
        {
            style::section(title, explanation);
        }
    }

    /// The value of `--flag`, without counting it as used.
    pub fn peek(&self, flag: &str) -> Option<&'a str> {
        if self.mode == Mode::Edit {
            return None;
        }
        self.args.value(flag).map(str::trim)
    }

    /// The value of `--flag`, counting it as used.
    pub fn take(&mut self, flag: &'static str) -> Option<&'a str> {
        let value = self.peek(flag)?;
        self.used.push(flag);
        Some(value)
    }

    /// Fails when a flag in `flags` was given but no question used it.
    pub fn finish(&self, flags: &[&str]) -> Answer<()> {
        let unused: Vec<String> = flags
            .iter()
            .filter(|flag| self.peek(flag).is_some() && !self.used.contains(flag))
            .map(|flag| format!("--{flag}"))
            .collect();
        if unused.is_empty() {
            Ok(())
        } else {
            Err(error(tf!(
                "{} does not apply to the plugin the other answers describe",
                "{} 不适用于其他答案所描述的插件",
                unused.join(", ")
            )))
        }
    }

    /// A line of text that passes `check`.
    pub fn text<C>(&mut self, question: &Question, check: C) -> Answer<String>
    where
        C: Fn(&str) -> Result<(), String> + Clone + 'static,
    {
        let flag = question.flag;
        let fallback = question
            .default
            .or(Some(question.initial).filter(|s| !s.is_empty()));
        let fixed = match self.take(flag) {
            Some(value) => Some(value),
            None if !self.interactive => Some(fallback.ok_or_else(|| missing(flag))?),
            None => None,
        };
        if let Some(value) = fixed {
            return check(value)
                .map(|()| value.to_owned())
                .map_err(|problem| error(format!("--{flag}: {problem}")));
        }
        if self.mode == Mode::Defaults
            && let Some(value) = fallback
            && check(value).is_ok()
        {
            return Ok(value.to_owned());
        }
        self.flush();
        let mut prompt = Text::new(question.message);
        if !question.help.is_empty() {
            prompt = prompt.with_help_message(question.help);
        }
        if !question.placeholder.is_empty() {
            prompt = prompt.with_placeholder(question.placeholder);
        }
        if !question.initial.is_empty() {
            prompt = prompt.with_initial_value(question.initial);
        }
        if let Some(default) = question.default.filter(|text| !text.is_empty()) {
            prompt = prompt.with_default(default);
        }
        Ok(prompt
            .with_validator(move |text: &str| verdict(check(text.trim())))
            .prompt()?
            .trim()
            .to_owned())
    }

    /// A comma separated list whose every item passes `valid`, without repeats.
    pub fn list(&mut self, question: &Question, valid: fn(&str) -> bool) -> Answer<Vec<String>> {
        let text = self.text(question, move |text| {
            if text.split(',').map(str::trim).all(valid) {
                Ok(())
            } else {
                Err(t!(
                    "One of the items is not valid here.",
                    "其中有不能在这里使用的项。"
                )
                .to_owned())
            }
        })?;
        let mut items: Vec<String> = Vec::new();
        for item in text.split(',').map(str::trim) {
            if !items.iter().any(|known| known == item) {
                items.push(item.to_owned());
            }
        }
        Ok(items)
    }

    /// One option of `options`. `default` is the answer when nobody is asked.
    pub fn choose(
        &mut self,
        flag: &'static str,
        message: &str,
        options: Options,
        default: Option<usize>,
    ) -> Answer<usize> {
        match self.take(flag) {
            Some(value) => options
                .iter()
                .position(|(key, ..)| key.eq_ignore_ascii_case(value))
                .ok_or_else(|| {
                    error(tf!(
                        "--{flag}: \"{value}\" is not one of {}",
                        "--{flag}: \"{value}\" 不是以下值之一：{}",
                        keys(options)
                    ))
                }),
            None => self.select(flag, message, options, default),
        }
    }

    /// Like [`Asker::choose`] without looking at the flag.
    pub fn select(
        &mut self,
        flag: &str,
        message: &str,
        options: Options,
        default: Option<usize>,
    ) -> Answer<usize> {
        if !self.interactive || (self.mode == Mode::Defaults && default.is_some()) {
            return default.ok_or_else(|| missing(flag));
        }
        self.flush();
        let labels: Vec<&str> = options.iter().map(|(_, en, zh)| t!(*en, *zh)).collect();
        Ok(Select::new(message, labels)
            .with_help_message(t!(
                "↑↓ to move, enter to select, type to filter",
                "↑↓ 移动，回车选择，输入可筛选"
            ))
            .with_page_size(12)
            .with_vim_mode(true)
            .with_starting_cursor(default.unwrap_or(0))
            .raw_prompt()?
            .index)
    }

    /// Any number of `options`, as indexes. `default` is the answer when nobody is asked.
    pub fn pick<C>(
        &mut self,
        flag: &'static str,
        message: &str,
        options: Options,
        help: &str,
        default: Option<&[usize]>,
        check: C,
    ) -> Answer<Vec<usize>>
    where
        C: Fn(&[usize]) -> Result<(), String> + Clone + 'static,
    {
        let fixed: Option<Vec<usize>> = match self.take(flag) {
            Some(value) => {
                let mut picked = Vec::new();
                for key in value
                    .split(',')
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
                {
                    let index = (options.iter())
                        .position(|(known, ..)| known.eq_ignore_ascii_case(key))
                        .ok_or_else(|| {
                            error(tf!(
                                "--{flag}: \"{key}\" is not one of {}",
                                "--{flag}: \"{key}\" 不是以下值之一：{}",
                                keys(options)
                            ))
                        })?;
                    if !picked.contains(&index) {
                        picked.push(index);
                    }
                }
                Some(picked)
            }
            None if !self.interactive => Some(default.ok_or_else(|| missing(flag))?.to_vec()),
            None => None,
        };
        if let Some(picked) = fixed {
            check(&picked).map_err(|problem| error(format!("--{flag}: {problem}")))?;
            return Ok(picked);
        }
        if self.mode == Mode::Defaults
            && let Some(picked) = default
            && check(picked).is_ok()
        {
            return Ok(picked.to_vec());
        }
        self.flush();
        let labels: Vec<&str> = options.iter().map(|(_, en, zh)| t!(*en, *zh)).collect();
        let picked = MultiSelect::new(message, labels)
            .with_page_size(12)
            .with_default(default.unwrap_or_default())
            .with_help_message(help)
            .with_validator(move |picked: &[inquire::list_option::ListOption<&&str>]| {
                let indexes: Vec<usize> = picked.iter().map(|option| option.index).collect();
                verdict(check(&indexes))
            })
            .raw_prompt()?;
        Ok(picked.iter().map(|option| option.index).collect())
    }
}

/// The values a flag accepts, for error messages.
fn keys(options: Options) -> String {
    options
        .iter()
        .map(|(key, ..)| *key)
        .collect::<Vec<_>>()
        .join(", ")
}
