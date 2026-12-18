//! `wp theme`: starts a color theme for a plugin from a built-in theme of Winc.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use serde_json::{Map, Value, json};

use crate::args::{self, Spec};
use crate::init::{Asker, failure};
use crate::plugin::pretty;
use crate::project::Project;
use crate::steps::Steps;
use crate::{edit, style};

/// The color values of the built-in themes of Winc. A row is the id, `dark` or `light`,
/// `tinted` or `plain`, and one color for each key of [`KEYS`] that has a value.
const BUILT_IN: &str = include_str!("../templates/themes.tsv");

/// The color keys in the order of a theme file: the group (empty for a key of `colors`
/// itself), the key and what it colors. The `diff` keys have no column in [`BUILT_IN`].
const KEYS: &[(&str, &str, &str)] = &[
    (
        "",
        "frame",
        "The window frame: the margin around the two cards, the top bar and the status bar",
    ),
    ("", "card", "The background of the sidebar and the editor"),
    (
        "",
        "popup",
        "The background of floating layers such as quick open, menus and settings",
    ),
    (
        "",
        "text",
        "Interface text in the file tree, tabs and buttons",
    ),
    (
        "",
        "textMuted",
        "Secondary text such as paths, descriptions and tabs that are not selected",
    ),
    ("", "textDim", "Fainter text such as placeholders and hints"),
    ("", "accent", "Thin lines, icons and links"),
    (
        "",
        "accentFill",
        "Solid fills such as primary buttons and checkboxes, with white text on top",
    ),
    (
        "",
        "selection",
        "The background of selected text in the editor",
    ),
    ("", "error", "Error marks and messages"),
    ("", "warning", "Warning marks and messages"),
    ("gutter", "normal", "Line numbers"),
    (
        "gutter",
        "current",
        "The line number of the line with the cursor",
    ),
    (
        "git",
        "modified",
        "Modified files, the gutter mark of changed lines and changed lines in a diff",
    ),
    (
        "git",
        "added",
        "Added files, the gutter mark of new lines and new lines in a diff",
    ),
    (
        "git",
        "deleted",
        "Deleted files and the gutter mark of removed lines",
    ),
    ("git", "conflict", "Files with a merge conflict"),
    ("git", "untracked", "Files Git does not track"),
    (
        "diff",
        "modified",
        "Base color of modified lines in a diff, the value of git.modified in the built-in themes",
    ),
    (
        "diff",
        "added",
        "Base color of added lines in a diff, the value of git.added in the built-in themes",
    ),
    (
        "diff",
        "deleted",
        "Base color of deleted lines in a diff, a neutral gray in the built-in themes, so it is left out",
    ),
    ("syntax", "text", "Plain text"),
    ("syntax", "keyword", "Keywords"),
    ("syntax", "type", "Types and built-in names"),
    ("syntax", "string", "Strings"),
    ("syntax", "number", "Numbers"),
    ("syntax", "comment", "Comments"),
    ("syntax", "function", "Functions"),
    ("syntax", "decorator", "Decorators"),
    ("syntax", "property", "Property names"),
    (
        "syntax",
        "interpolation",
        "The start and end markers of variable interpolation",
    ),
    ("ansi", "black", "Terminal color 0"),
    ("ansi", "red", "Terminal color 1"),
    ("ansi", "green", "Terminal color 2"),
    ("ansi", "yellow", "Terminal color 3"),
    ("ansi", "blue", "Terminal color 4"),
    ("ansi", "magenta", "Terminal color 5"),
    ("ansi", "cyan", "Terminal color 6"),
    ("ansi", "white", "Terminal color 7"),
    ("ansi", "brightBlack", "Terminal color 8"),
    ("ansi", "brightRed", "Terminal color 9"),
    ("ansi", "brightGreen", "Terminal color 10"),
    ("ansi", "brightYellow", "Terminal color 11"),
    ("ansi", "brightBlue", "Terminal color 12"),
    ("ansi", "brightMagenta", "Terminal color 13"),
    ("ansi", "brightCyan", "Terminal color 14"),
    ("ansi", "brightWhite", "Terminal color 15"),
];

pub const SPEC: Spec = Spec {
    usage: "wp theme NAME [FOLDER] [--from dark|light|BUILT-IN]  or  wp theme --keys",
    positionals: 2,
    flags: &[("from", true), ("keys", false)],
    help,
};

fn help() -> String {
    let names: Vec<&str> = built_ins().iter().map(|theme| theme.id).collect();
    args::help(
        "wp theme",
        "start a color theme for a plugin",
        SPEC.usage,
        &[
            (
                "What it does",
                &format!(
                    "Writes themes/NAME.json with every color key and the values of a built-in theme of Winc, and\n\
                     adds it to contributes.themes. NAME is the display name. --from takes dark, light or one of\n\
                     {}.\n\
                     The theme keeps the built-in theme as its base. Change the lines you want to differ.\n\
                     \n\
                     --keys lists the color keys and what each one colors.",
                    names.join(", ")
                ),
            ),
            (
                "Flags",
                "--from NAME  The built-in theme whose colors the file starts with (default: dark)\n\
                 --keys       List the color keys and exit",
            ),
        ],
    )
}

/// A built-in theme of Winc.
struct Theme<'a> {
    id: &'a str,
    dark: bool,
    tinted: bool,
    colors: Vec<&'a str>,
}

impl Theme<'_> {
    /// The color of `group.key`, or of `git.key` for a key of `diff`.
    fn color(&self, group: &str, key: &str) -> Option<&str> {
        let group = if group == "diff" { "git" } else { group };
        KEYS.iter()
            .filter(|(group, ..)| *group != "diff")
            .position(|row| (row.0, row.1) == (group, key))
            .map(|at| self.colors[at])
    }

    /// The text of the theme file `name`.
    fn file(&self, name: &str) -> String {
        let mut colors = Map::new();
        for &(group, key, _) in KEYS {
            if (group, key) == ("diff", "deleted") {
                continue;
            }
            let color = json!(self.color(group, key));
            if group.is_empty() {
                colors.insert(key.to_owned(), color);
            } else if let Value::Object(members) = colors
                .entry(group)
                .or_insert_with(|| Value::Object(Map::new()))
            {
                members.insert(key.to_owned(), color);
            }
        }
        pretty(&json!({
            "name": name,
            "base": self.id,
            "dark": self.dark,
            "tintedTab": self.tinted,
            "colors": colors,
        }))
    }
}

fn built_ins() -> Vec<Theme<'static>> {
    BUILT_IN
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            let id = words.next().unwrap_or_default();
            let dark = words.next() == Some("dark");
            let tinted = words.next() == Some("tinted");
            Theme {
                id,
                dark,
                tinted,
                colors: words.collect(),
            }
        })
        .collect()
}

/// Runs `wp theme`. `args` are the arguments after `theme`.
pub fn run(args: &[String]) -> ExitCode {
    let args = match args::parse(&SPEC, args) {
        Ok(args) => args,
        Err(code) => return code,
    };
    if args.flag("keys") {
        return keys(args.flag("json"));
    }
    let mut steps = Steps::new(&args);
    let result = match args.positionals.first() {
        Some(name) => create(&args, name, &mut steps),
        None => Err("give the name of the theme, or --keys to list the color keys".to_owned()),
    };
    match result {
        Ok(result) => steps.finish(result),
        Err(error) => steps.fail(&error),
    }
}

/// Prints the color keys with what each one colors.
fn keys(json: bool) -> ExitCode {
    let name = |group: &str, key: &str| match group {
        "" => key.to_owned(),
        _ => format!("{group}.{key}"),
    };
    if json {
        let keys: Vec<Value> = (KEYS.iter())
            .map(|&(group, key, what)| json!({ "key": name(group, key), "colors": what }))
            .collect();
        println!("{}", json!({ "keys": keys }));
        return ExitCode::SUCCESS;
    }
    style::section(
        "Color keys",
        "Every key goes under colors in the theme file.",
    );
    let width = KEYS
        .iter()
        .map(|(group, key, _)| name(group, key).len())
        .max();
    for &(group, key, what) in KEYS {
        let key = name(group, key);
        let pad = " ".repeat(width.unwrap_or(0) - key.len());
        println!("  {}{pad}  {}", style::code(&key), style::dim(what));
    }
    println!();
    ExitCode::SUCCESS
}

/// The file name for the theme `name`: lowercase letters and digits with `-` between words.
fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    words.join("-")
}

fn create(args: &args::Args, name: &str, steps: &mut Steps) -> Result<Value, String> {
    let project = Project::open(args.positionals.get(1).map(Path::new))?;
    let file = slug(name);
    if file.is_empty() {
        return Err("the name needs a letter or a digit for the file name".to_owned());
    }
    let path = format!("themes/{file}.json");
    let target = project.folder.join(&path);
    if target.exists() {
        return Err(format!("{} already exists", target.display()));
    }
    let themes = built_ins();
    let mut options: Vec<(&str, String)> = vec![
        ("dark", "dark, the default dark theme of Winc".to_owned()),
        ("light", "light, the default light theme of Winc".to_owned()),
    ];
    options.extend(themes.iter().map(|theme| {
        let look = if theme.dark { "dark" } else { "light" };
        (theme.id, format!("{}, {look}", theme.id))
    }));
    let options: Vec<(&str, &str)> = (options.iter())
        .map(|(key, label)| (*key, label.as_str()))
        .collect();
    let mut asker = Asker::new(args);
    if asker.interactive() {
        inquire::set_global_render_config(style::theme());
    }
    let chosen = asker
        .choose(
            "from",
            "Start from which built-in theme?",
            &options,
            Some(0),
        )
        .map_err(failure)?;
    // The first two options are the defaults of the two appearances: the first built-in theme of each.
    let base = match chosen {
        0 => themes.iter().find(|theme| theme.dark),
        1 => themes.iter().find(|theme| !theme.dark),
        _ => themes.get(chosen - 2),
    }
    .ok_or("no built-in theme found")?;
    let manifest = project.folder.join("plugin.json");
    let text = fs::read_to_string(&manifest)
        .map_err(|error| format!("{}: {error}", manifest.display()))?;
    let listed = (project
        .manifest()
        .pointer("/contributes/themes")
        .and_then(Value::as_array))
    .is_some_and(|themes| themes.iter().any(|theme| theme == &json!(path)));
    let text = if listed {
        text
    } else {
        edit::push(&text, &["contributes", "themes"], &json!(path))?
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(&target, base.file(name))
        .map_err(|error| format!("{}: {error}", target.display()))?;
    steps.done(&format!("write {path} with the colors of {}", base.id));
    if !listed {
        fs::write(&manifest, text).map_err(|error| format!("{}: {error}", manifest.display()))?;
        steps.done("add the theme to contributes.themes in plugin.json");
    }
    Ok(json!({ "plugin": project.id(), "file": path, "from": base.id }))
}
