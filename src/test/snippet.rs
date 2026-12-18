//! Parses and expands snippet bodies: tab stops, placeholders, choices, variables and transforms.

use std::collections::HashMap;

use fancy_regex::Regex;

use crate::lang::t;

/// The most text an expansion may produce, in bytes.
const MAX_TEXT: usize = 1 << 20;
/// The deepest nesting of defaults.
const MAX_DEPTH: usize = 128;

pub enum Part {
    Text(String),
    /// A tab stop with its default text and its choices.
    Stop(u32, Option<Vec<Part>>, Vec<String>),
    /// A variable with its default text.
    Variable(String, Option<Vec<Part>>),
}

/// The parts of `body`, or what is wrong with it.
pub fn parse(body: &str) -> Result<Vec<Part>, String> {
    let mut parser = Parser {
        rest: body,
        invalid: false,
    };
    let parts = parser.parts(false, 0);
    if parser.invalid {
        return Err(t!(
            "has a marker that is incomplete or invalid",
            "存在不完整或无效的标记"
        )
        .to_owned());
    }
    Ok(parts)
}

/// The text `parts` expand to, with every variable replaced by its default text or its name.
pub fn expand(parts: &[Part]) -> Result<String, String> {
    let mut defaults = HashMap::new();
    collect(parts, &mut defaults);
    let mut expansion = Expansion {
        defaults,
        mirrors: HashMap::new(),
        expanding: Vec::new(),
        text: String::new(),
    };
    expansion.render(parts)?;
    Ok(expansion.text)
}

type Defaults<'a> = HashMap<u32, (Option<&'a [Part]>, &'a [String])>;

/// The first default text or choices written for each tab stop.
fn collect<'a>(parts: &'a [Part], defaults: &mut Defaults<'a>) {
    for part in parts {
        match part {
            Part::Stop(number, nested, choices) => {
                if nested.is_some() || !choices.is_empty() {
                    defaults
                        .entry(*number)
                        .or_insert((nested.as_deref(), choices));
                }
                if let Some(nested) = nested {
                    collect(nested, defaults);
                }
            }
            Part::Variable(_, Some(nested)) => collect(nested, defaults),
            _ => {}
        }
    }
}

struct Expansion<'a> {
    defaults: Defaults<'a>,
    /// The text of the first occurrence of each tab stop, which later ones repeat.
    mirrors: HashMap<u32, String>,
    expanding: Vec<u32>,
    text: String,
}

impl<'a> Expansion<'a> {
    fn render(&mut self, parts: &'a [Part]) -> Result<(), String> {
        for part in parts {
            if self.text.len() > MAX_TEXT {
                return Err(t!("expands to more than 1 MiB", "展开后超过 1 MiB").to_owned());
            }
            match part {
                Part::Text(text) => self.text.push_str(text),
                Part::Variable(name, default) => match default {
                    Some(default) => self.render(default)?,
                    None => self.text.push_str(name),
                },
                Part::Stop(number, _, _) => {
                    let (default, choices) = self.defaults.get(number).copied().unwrap_or_default();
                    let start = self.text.len();
                    if let Some(choice) = choices.first() {
                        self.text.push_str(choice);
                    } else if let Some(mirror) = self.mirrors.get(number) {
                        self.text.push_str(mirror);
                    } else if let Some(default) = default
                        && self.expanding.len() < MAX_DEPTH
                        && !self.expanding.contains(number)
                    {
                        self.expanding.push(*number);
                        self.render(default)?;
                        self.expanding.pop();
                    }
                    self.mirrors
                        .entry(*number)
                        .or_insert_with(|| self.text[start..].to_owned());
                }
            }
        }
        Ok(())
    }
}

struct Parser<'a> {
    rest: &'a str,
    invalid: bool,
}

impl<'a> Parser<'a> {
    fn take(&mut self) -> Option<char> {
        let ch = self.rest.chars().next()?;
        self.rest = &self.rest[ch.len_utf8()..];
        Some(ch)
    }

    fn eat(&mut self, ch: char) -> bool {
        match self.rest.strip_prefix(ch) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn prefix(&mut self, matches: impl Fn(char) -> bool) -> &'a str {
        let end = self.rest.find(|ch| !matches(ch)).unwrap_or(self.rest.len());
        let (prefix, rest) = self.rest.split_at(end);
        self.rest = rest;
        prefix
    }

    fn parts(&mut self, braced: bool, depth: usize) -> Vec<Part> {
        let mut parts = Vec::new();
        while !self.rest.is_empty() && !(braced && self.rest.starts_with('}')) {
            let Some(ch) = self.take() else { break };
            let text = match ch {
                '\\' if self.rest.starts_with(['$', '}', '\\']) => self.take().unwrap_or('\\'),
                '$' => {
                    let after = self.rest;
                    match self.marker(depth) {
                        Some(part) => {
                            parts.push(part);
                            continue;
                        }
                        None => {
                            self.invalid |= after.starts_with('{')
                                || after.starts_with(|ch: char| ch.is_ascii_digit());
                            self.rest = after;
                            '$'
                        }
                    }
                }
                ch => ch,
            };
            match parts.last_mut() {
                Some(Part::Text(last)) => last.push(text),
                _ => parts.push(Part::Text(text.to_string())),
            }
        }
        parts
    }

    fn marker(&mut self, depth: usize) -> Option<Part> {
        let braced = self.eat('{');
        let number = self.prefix(|ch| ch.is_ascii_digit());
        let name = if number.is_empty() {
            let first = self.rest.chars().next()?;
            if !(first.is_ascii_alphabetic() || first == '_') {
                return None;
            }
            self.prefix(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        } else {
            ""
        };
        let number = (!number.is_empty())
            .then(|| number.parse::<u32>().ok())
            .flatten();
        let mut default = None;
        let mut choices = Vec::new();
        if braced && !self.eat('}') {
            if self.eat(':') && depth < MAX_DEPTH {
                let nested = self.parts(true, depth + 1);
                if !self.eat('}') {
                    self.invalid = true;
                    return None;
                }
                default = Some(nested);
            } else if number.is_some() && self.eat('|') {
                choices = self.choices()?;
            } else if self.eat('/') {
                let regex = self.regex()?;
                self.format()?;
                let flags = self.prefix(|ch| matches!(ch, 'g' | 'i' | 'm' | 's'));
                if !self.eat('}') {
                    return None;
                }
                let modes: String = flags.chars().filter(|&ch| ch != 'g').collect();
                let pattern = if modes.is_empty() {
                    regex
                } else {
                    format!("(?{modes}){regex}")
                };
                Regex::new(&pattern).ok()?;
            } else {
                return None;
            }
        }
        Some(match number {
            Some(number) => Part::Stop(number, default, choices),
            None if name.is_empty() => return None,
            None => Part::Variable(name.to_owned(), default),
        })
    }

    fn choices(&mut self) -> Option<Vec<String>> {
        let mut choices = Vec::new();
        let mut text = String::new();
        while let Some(ch) = self.take() {
            match ch {
                '\\' if self.rest.starts_with([',', '|', '\\']) => text.push(self.take()?),
                ',' => choices.push(std::mem::take(&mut text)),
                '|' if self.eat('}') => {
                    choices.push(text);
                    return Some(choices);
                }
                '|' => return None,
                _ => text.push(ch),
            }
        }
        None
    }

    /// The regular expression of a transform, up to the next `/`.
    fn regex(&mut self) -> Option<String> {
        let mut regex = String::new();
        while let Some(ch) = self.take() {
            match ch {
                '/' => return Some(regex),
                '\\' => {
                    let next = self.take()?;
                    if next != '/' {
                        regex.push(ch);
                    }
                    regex.push(next);
                }
                _ => regex.push(ch),
            }
        }
        None
    }

    /// Skips the format of a transform, up to the `/` that ends it.
    fn format(&mut self) -> Option<()> {
        let mut braced = false;
        while let Some(ch) = self.take() {
            match ch {
                '/' if !braced => return Some(()),
                '\\' => {
                    self.take()?;
                }
                '$' if self.eat('{') => braced = true,
                '}' => braced = false,
                _ => {}
            }
        }
        None
    }
}
