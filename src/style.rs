//! Terminal colors for printed text and the theme of the interactive prompts.

use std::io::IsTerminal;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use inquire::ui::{Attributes, Color, RenderConfig, StyleSheet, Styled};

static PLAIN: AtomicBool = AtomicBool::new(false);

/// Turns colors off for the rest of the run.
pub fn plain() {
    PLAIN.store(true, Ordering::Relaxed);
}

/// Whether standard output is a terminal, `NO_COLOR` is unset and [`plain`] was not called.
fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    !PLAIN.load(Ordering::Relaxed)
        && *ENABLED.get_or_init(|| {
            std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
        })
}

/// Wraps `text` in the ANSI escape `code` when colors are enabled.
fn paint(code: &str, text: &str) -> String {
    if enabled() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

/// Bold text.
pub fn bold(text: &str) -> String {
    paint("1", text)
}

/// Dimmed text for explanations.
pub fn dim(text: &str) -> String {
    paint("2", text)
}

/// The accent color, used for headings and the brand.
pub fn accent(text: &str) -> String {
    paint("1;38;5;75", text)
}

/// Green text for finished steps.
pub fn ok(text: &str) -> String {
    paint("32", text)
}

/// Cyan text for commands and paths the user can copy.
pub fn code(text: &str) -> String {
    paint("36", text)
}

/// Red text for errors.
pub fn error(text: &str) -> String {
    paint("31", text)
}

/// `text` followed by the spaces that fill `width` columns, where a Chinese character takes two.
pub fn pad(text: &str, width: usize) -> String {
    let columns: usize = (text.chars())
        .map(|ch| {
            if ch >= '\u{1100}' && !('\u{2000}'..='\u{2bff}').contains(&ch) {
                2
            } else {
                1
            }
        })
        .sum();
    format!("{text}{}", " ".repeat(width.saturating_sub(columns)))
}

/// Prints a section heading with a short explanation below it.
pub fn section(title: &str, explanation: &str) {
    println!();
    println!("{} {}", accent("▍"), bold(title));
    if !explanation.is_empty() {
        for line in explanation.lines() {
            println!("  {}", dim(line));
        }
    }
}

/// The prompt theme: an accent colored prefix, highlighted choices and dimmed help.
pub fn theme() -> RenderConfig<'static> {
    let accent = Color::rgb(95, 175, 255);
    if std::env::var_os("NO_COLOR").is_some() {
        return RenderConfig::empty();
    }
    let mut config = RenderConfig::default_colored()
        .with_prompt_prefix(Styled::new("?").with_fg(accent))
        .with_answered_prompt_prefix(Styled::new("✓").with_fg(Color::LightGreen))
        .with_highlighted_option_prefix(Styled::new("›").with_fg(accent))
        .with_help_message(StyleSheet::new().with_fg(Color::Grey))
        .with_answer(
            StyleSheet::new()
                .with_fg(accent)
                .with_attr(Attributes::BOLD),
        );
    config.selected_option = Some(StyleSheet::new().with_fg(accent));
    config.selected_checkbox = Styled::new("◉").with_fg(accent);
    config.unselected_checkbox = Styled::new("○");
    config
}
