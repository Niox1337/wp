//! The additions every plugin can take.

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::init::ask::{Answer, Options, Question, anything};
use crate::init::choices::{
    BUTTONS, PLACES, display_name, extension, language_id, no_control_characters, program_name,
    text_problem,
};
use crate::init::{language, shortcut, words};
use crate::plugin::{default_name, pretty, snippet_example, snippet_path};

use super::{Ctx, fail, field, key_name, slug, slug_or};

/// Where a button can go, as the manifest writes it.
const BAR_PLACES: [&str; 3] = ["toolbar", "tabBar", "statusBar"];

const MENU_PLACES: [&str; 12] = [
    "file",
    "folder",
    "tab",
    "editor",
    "selection",
    "project",
    "commit",
    "change",
    "branch",
    "tag",
    "stash",
    "repository",
];

const APPEARANCES: Options = &[("dark", "A dark theme"), ("light", "A light theme")];

const SETTING_TYPES: Options = &[
    ("string", "Text"),
    ("boolean", "A switch"),
    ("number", "A number"),
    ("choice", "One of some options"),
    ("flags", "Any of some options"),
    ("file", "A file path"),
    ("folder", "A folder path"),
    (
        "secret",
        "Text that is masked and never saved in the config",
    ),
];

const INPUT_TYPES: Options = &[
    ("text", "Text"),
    ("boolean", "A checkbox"),
    ("number", "A number"),
    ("choice", "One of some options"),
    ("flags", "Any of some options"),
    ("file", "A path of an existing file"),
    ("folder", "A path of an existing folder"),
    ("saveFile", "A path of a file to write"),
    ("secret", "Text that is masked and never remembered"),
];

/// The parts of a problem pattern that a capture group can hold.
const GROUPS: [&str; 8] = [
    "file",
    "line",
    "column",
    "endLine",
    "endColumn",
    "severity",
    "code",
    "message",
];

/// A syntax highlighting rule file for the language `id`.
fn rules(id: &str) -> String {
    format!(
        r#"language {id}

keywords keyword
  if else for while return

mode code
  /#.*/                       comment
  /"[^"\n]*"/                 string
  /[0-9]+(?:\.[0-9]+)?/       number
  /[A-Za-z_][A-Za-z0-9_]*/    word
"#
    )
}

/// A 16 by 16 icon: a green square with a check mark.
const ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\">\n  \
    <rect x=\"1.5\" y=\"1.5\" width=\"13\" height=\"13\" rx=\"3\" fill=\"#2f9e6b\"/>\n  \
    <path d=\"M4.5 8.4l2.4 2.4 4.6-5\" fill=\"none\" stroke=\"#ffffff\" stroke-width=\"1.8\" \
    stroke-linecap=\"round\" stroke-linejoin=\"round\"/>\n</svg>\n";

fn menu_place(text: &str) -> bool {
    MENU_PLACES.contains(&text)
}

fn setting_item(text: &str) -> bool {
    key_name(text).is_ok()
}

fn option_item(text: &str) -> bool {
    !text.is_empty() && !text.contains(|c: char| c.is_control() || c == '$')
}

fn group_item(text: &str) -> bool {
    GROUPS.contains(&text)
}

fn https_url(text: &str) -> Result<(), String> {
    if text.is_empty()
        || (text.starts_with("https://")
            && !text.contains(|c: char| c.is_whitespace() || c.is_control()))
    {
        Ok(())
    } else {
        Err("Use an address that starts with https:// or leave it empty.".to_owned())
    }
}

fn regular_expression(text: &str) -> Result<(), String> {
    if text.len() <= 1024 && Regex::new(text).is_ok() {
        Ok(())
    } else {
        Err("Use a valid regular expression of at most 1024 bytes.".to_owned())
    }
}

pub fn command(ctx: &mut Ctx) -> Answer<()> {
    let program = ctx.asker.text(
        &Question {
            placeholder: "git",
            help: "a program on the PATH. The manifest asks permission to start it.",
            ..Question::new("program", "Program")
        },
        program_name,
    )?;
    let args = ctx.asker.text(
        &Question {
            default: Some(""),
            placeholder: "status --short",
            help: "separated by spaces. Leave empty for none.",
            ..Question::new("args", "Arguments")
        },
        anything,
    )?;
    let fallback = format!("{}: Run {program}", ctx.name());
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown in the command palette",
            ..Question::new("title", "Command title")
        },
        text_problem,
    )?;
    let terminal = ctx
        .asker
        .choose("in", "Where does it run?", PLACES, Some(0))?
        == 0;
    let id = ctx.id_in(&slug(&program), "/contributes/commands", "command")?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("title".into(), ctx.text(&format!("command.{id}"), &title));
    entry.insert("shell".into(), json!(false));
    entry.insert("command".into(), json!(program));
    let args: Vec<&str> = args.split_whitespace().collect();
    if !args.is_empty() {
        entry.insert("args".into(), json!(args));
    }
    let place = if terminal { "terminal" } else { "background" };
    entry.insert("in".into(), json!(place));
    ctx.process(&program);
    ctx.push(&["contributes", "commands"], Value::Object(entry));
    Ok(())
}

pub fn button(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let place = ctx
        .asker
        .choose("where", "Where does the button go?", &BUTTONS[..3], Some(0))?;
    let place = BAR_PLACES[place];
    let twin = (ctx.items("/contributes/buttons").iter())
        .any(|item| field(item, "command") == Some(&target) && field(item, "where") == Some(place));
    if twin {
        return fail(format!("A {place} button for {target} exists already."));
    }
    let fallback = ctx.title_of(&target);
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "the hover hint, and the text on the button",
            ..Question::new("title", "Button title")
        },
        text_problem,
    )?;
    let key = format!("button.{}.{}", slug(&target), place.to_lowercase());
    let title = ctx.text(&key, &title);
    let entry = json!({ "command": target, "where": place, "title": title });
    ctx.push(&["contributes", "buttons"], entry);
    Ok(())
}

pub fn menu(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let places = ctx.asker.list(
        &Question {
            default: Some("editor"),
            help: "any of file, folder, tab, editor, selection, project, commit, change, branch, \
                   tag, stash, repository, separated by commas",
            ..Question::new("where", "Which menus?")
        },
        menu_place,
    )?;
    let twin = (ctx.items("/contributes/menus").iter()).any(|item| {
        field(item, "command") == Some(&target)
            && (item.get("where").and_then(Value::as_array)).is_some_and(|had| {
                had.iter()
                    .filter_map(Value::as_str)
                    .any(|p| places.iter().any(|q| q == p))
            })
    });
    if twin {
        return fail(format!(
            "A menu item for {target} exists already in one of these menus."
        ));
    }
    let title = ctx.asker.text(
        &Question {
            default: Some(""),
            help: "leave empty to show the title of what it runs",
            ..Question::new("title", "Menu text")
        },
        no_control_characters,
    )?;
    let mut entry = Map::new();
    entry.insert("command".into(), json!(target));
    entry.insert("where".into(), json!(places));
    if !title.is_empty() {
        let key = format!("menu.{}", slug(&target));
        entry.insert("title".into(), ctx.text(&key, &title));
    }
    ctx.push(&["contributes", "menus"], Value::Object(entry));
    Ok(())
}

pub fn keybinding(ctx: &mut Ctx) -> Answer<()> {
    let target = ctx.target()?;
    let Some(key) = shortcut(ctx.asker, "Keyboard shortcut", "")? else {
        return fail("--key is needed: a keybinding without a key does nothing.");
    };
    let twin = (ctx.items("/contributes/keybindings").iter())
        .any(|item| field(item, "command") == Some(&target) && field(item, "key") == Some(&key));
    if twin {
        return fail(format!("{key} is bound to {target} already."));
    }
    ctx.push(
        &["contributes", "keybindings"],
        json!({ "key": key, "command": target }),
    );
    Ok(())
}

pub fn snippets(ctx: &mut Ctx) -> Answer<()> {
    let language = language(ctx.asker, "language", "Snippet language", true)?;
    if ctx.has("/contributes/snippets", "language", &language) {
        return fail(format!("There is a snippet file for {language} already."));
    }
    let path = snippet_path(&language);
    let example = snippet_example(&ctx.name());
    ctx.file(&path, example)?;
    ctx.push(
        &["contributes", "snippets"],
        json!({ "language": language, "path": path }),
    );
    Ok(())
}

/// A formatter, a fixer or a language server, which differ in the member and the command shape.
fn tool(ctx: &mut Ctx, section: &'static str, placeholder: &str, server: bool) -> Answer<()> {
    let language = language(ctx.asker, "language", "Language", false)?;
    let words = words(ctx.asker, "command", "Command line", placeholder)?;
    if ctx.has(&format!("/contributes/{section}"), "language", &language) {
        return fail(format!("{section} has an entry for {language} already."));
    }
    let mut entry = Map::new();
    entry.insert("language".into(), json!(language));
    if server {
        entry.insert("command".into(), json!(words[0]));
        if words.len() > 1 {
            entry.insert("args".into(), json!(words[1..]));
        }
    } else {
        entry.insert("command".into(), json!(words.join(" ")));
    }
    ctx.process(&words[0]);
    ctx.push(&["contributes", section], Value::Object(entry));
    Ok(())
}

pub fn formatter(ctx: &mut Ctx) -> Answer<()> {
    tool(
        ctx,
        "formatters",
        "prettier --stdin-filepath ${file:path}",
        false,
    )
}

pub fn fixer(ctx: &mut Ctx) -> Answer<()> {
    tool(
        ctx,
        "fixers",
        "ruff check --fix --stdin-filename {file} -",
        false,
    )
}

pub fn server(ctx: &mut Ctx) -> Answer<()> {
    tool(ctx, "languageServers", "taplo lsp stdio", true)
}

pub fn filetype(ctx: &mut Ctx) -> Answer<()> {
    let language = language(ctx.asker, "language", "Existing language", false)?;
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "conf, cfg",
            ..Question::new("extensions", "Extensions")
        },
        extension,
    )?;
    let twin = (ctx.items("/contributes/languages").iter())
        .any(|item| field(item, "language") == Some(&language));
    if twin {
        return fail(format!("There are file types for {language} already."));
    }
    ctx.push(
        &["contributes", "languages"],
        json!({ "language": language, "extensions": extensions }),
    );
    Ok(())
}

/// A language definition, with a rule file for its syntax highlighting when `grammar` is set.
fn define(ctx: &mut Ctx, grammar: bool) -> Answer<()> {
    let id = ctx.asker.text(
        &Question {
            placeholder: "mylang",
            help: "lowercase letters, digits, . - and _",
            ..Question::new("id", "Language id")
        },
        language_id,
    )?;
    if ctx.has("/contributes/languages", "id", &id) {
        return fail(format!("The language \"{id}\" is defined already."));
    }
    let fallback = default_name(&id);
    let name = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown in the status bar and the language picker",
            ..Question::new("name", "Language name")
        },
        display_name,
    )?;
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "my",
            ..Question::new("extensions", "Extensions")
        },
        extension,
    )?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("name".into(), json!(name));
    entry.insert("extensions".into(), json!(extensions));
    if grammar {
        let path = format!("syntax/{id}.syntax");
        ctx.file(&path, rules(&id))?;
        entry.insert("grammar".into(), json!(path));
    }
    ctx.push(&["contributes", "languages"], Value::Object(entry));
    Ok(())
}

pub fn language_definition(ctx: &mut Ctx) -> Answer<()> {
    define(ctx, false)
}

pub fn grammar(ctx: &mut Ctx) -> Answer<()> {
    define(ctx, true)
}

pub fn theme(ctx: &mut Ctx) -> Answer<()> {
    let fallback = ctx.name();
    let name = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            ..Question::new("name", "Theme name")
        },
        display_name,
    )?;
    let dark = ctx
        .asker
        .choose("appearance", "Light or dark?", APPEARANCES, Some(0))?
        == 0;
    let path = format!("themes/{}.json", slug_or(&name, "theme"));
    if ctx
        .items("/contributes/themes")
        .iter()
        .any(|item| item.as_str() == Some(&path))
    {
        return fail(format!("{path} is a theme of this plugin already."));
    }
    let (base, accent) = if dark {
        ("winc-night", "#7AA2F7")
    } else {
        ("winc-day", "#2F6FEB")
    };
    let theme = json!({ "name": name, "base": base, "dark": dark, "colors": { "accent": accent } });
    ctx.file(&path, pretty(&theme))?;
    ctx.push(&["contributes", "themes"], json!(path));
    Ok(())
}

pub fn icons(ctx: &mut Ctx) -> Answer<()> {
    let extensions = ctx.asker.list(
        &Question {
            placeholder: "spec, test",
            help: "the extensions that get the icon, without the dot",
            ..Question::new("extensions", "Extensions")
        },
        extension,
    )?;
    let taken = (ctx.items("/contributes/fileIcons").iter())
        .filter_map(|item| item.get("extensions").and_then(Value::as_array))
        .flatten()
        .filter_map(Value::as_str)
        .find(|known| extensions.iter().any(|new| new.eq_ignore_ascii_case(known)));
    if let Some(known) = taken {
        return fail(format!("The extension {known} has an icon already."));
    }
    let path = format!("icons/{}.svg", slug_or(&extensions[0], "icon"));
    ctx.file(&path, ICON.to_owned())?;
    ctx.push(
        &["contributes", "fileIcons"],
        json!({ "icon": path, "extensions": extensions }),
    );
    Ok(())
}

/// A setting or, with `input`, a runtime input.
fn variable(ctx: &mut Ctx, input: bool) -> Answer<()> {
    let (section, what, types) = if input {
        ("inputs", "input", INPUT_TYPES)
    } else {
        ("settings", "setting", SETTING_TYPES)
    };
    let key = ctx.asker.text(
        &Question {
            placeholder: "optimize",
            help: "starts with a letter, then letters, digits, . - and _",
            ..Question::new("id", &format!("Key of the {what}"))
        },
        key_name,
    )?;
    let used = ["settings", "inputs"]
        .iter()
        .any(|section| ctx.has(&format!("/contributes/{section}"), "key", &key));
    if used {
        return fail(format!(
            "The key \"{key}\" is a setting or an input already."
        ));
    }
    let fallback = default_name(&key);
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown to the user",
            ..Question::new("title", "Title")
        },
        text_problem,
    )?;
    let kind = types[ctx.asker.choose("type", "Which type?", types, Some(0))?].0;
    let options = if matches!(kind, "choice" | "flags") {
        ctx.asker.list(
            &Question {
                placeholder: "fast, small",
                ..Question::new("options", "Options")
            },
            option_item,
        )?
    } else {
        Vec::new()
    };
    let default = if kind == "secret" {
        None
    } else {
        let given = ctx.asker.text(
            &Question {
                default: Some(""),
                help: if input {
                    "leave empty for none"
                } else {
                    "leave empty for the usual start value of the type"
                },
                ..Question::new("default", "Default value")
            },
            anything,
        )?;
        default_value(kind, &given, &options, input)?
    };
    let mut entry = Map::new();
    entry.insert("key".into(), json!(key));
    entry.insert("title".into(), ctx.text(&format!("{what}.{key}"), &title));
    entry.insert("type".into(), json!(kind));
    if !options.is_empty() {
        entry.insert("options".into(), json!(options));
    }
    if let Some(default) = default {
        entry.insert("default".into(), default);
    }
    ctx.push(&["contributes", section], Value::Object(entry));
    Ok(())
}

/// The `default` member for `text`, or for an empty `text` the usual start value of a setting.
/// An input has no default then.
fn default_value(kind: &str, text: &str, options: &[String], input: bool) -> Answer<Option<Value>> {
    let bad = |expected: &str| fail(format!("--default: \"{text}\" is not {expected}."));
    if text.is_empty() {
        let start = match kind {
            "boolean" => json!(false),
            "number" => json!(0),
            "choice" => json!(options[0]),
            "flags" => json!([]),
            _ => json!(""),
        };
        return Ok((!input).then_some(start));
    }
    Ok(Some(match kind {
        "boolean" => match text {
            "true" => json!(true),
            "false" => json!(false),
            _ => return bad("true or false"),
        },
        "number" => match text.parse::<f64>() {
            Ok(number) if number.fract() == 0.0 && number.abs() < 1e15 => json!(number as i64),
            Ok(number) if number.is_finite() => json!(number),
            _ => return bad("a number"),
        },
        "choice" if !options.iter().any(|option| option == text) => {
            return bad(&format!("one of {}", options.join(", ")));
        }
        "flags" => {
            let picked: Vec<&str> = text.split(',').map(str::trim).collect();
            if let Some(unknown) = picked
                .iter()
                .find(|pick| !options.iter().any(|o| o == *pick))
            {
                return bad(&format!(
                    "an option, \"{unknown}\" is not one of {}",
                    options.join(", ")
                ));
            }
            json!(picked)
        }
        _ => json!(text),
    }))
}

pub fn setting(ctx: &mut Ctx) -> Answer<()> {
    variable(ctx, false)
}

pub fn input(ctx: &mut Ctx) -> Answer<()> {
    variable(ctx, true)
}

pub fn dialog(ctx: &mut Ctx) -> Answer<()> {
    let keys: Vec<String> = ["settings", "inputs"]
        .iter()
        .flat_map(|section| ctx.items(&format!("/contributes/{section}")))
        .filter_map(|item| field(item, "key").map(str::to_owned))
        .collect();
    if keys.is_empty() {
        return fail(
            "A dialog shows settings and inputs. Add one first with wp add setting or wp add input.",
        );
    }
    let title = ctx
        .asker
        .text(&Question::new("title", "Dialog title"), text_problem)?;
    let id = ctx.id_in(&slug(&title), "/contributes/dialogs", "dialog")?;
    let all = keys.join(", ");
    let fields = ctx.asker.list(
        &Question {
            default: Some(&all),
            help: "keys of settings and inputs, separated by commas",
            ..Question::new("fields", "Rows")
        },
        setting_item,
    )?;
    if let Some(unknown) = fields.iter().find(|row| !keys.contains(row)) {
        return fail(format!(
            "\"{unknown}\" is not a setting or an input of this plugin."
        ));
    }
    let entry =
        json!({ "id": id, "title": ctx.text(&format!("dialog.{id}"), &title), "fields": fields });
    ctx.push(&["contributes", "dialogs"], entry);
    Ok(())
}

pub fn problem_pattern(ctx: &mut Ctx) -> Answer<()> {
    let name = ctx.asker.text(
        &Question {
            placeholder: "gcc",
            help: "the name commands write in problemPattern",
            ..Question::new("name", "Pattern name")
        },
        key_name,
    )?;
    if (ctx.manifest().get("problemPatterns")).is_some_and(|known| known.get(&name).is_some()) {
        return fail(format!("The pattern \"{name}\" exists already."));
    }
    let regexp = ctx.asker.text(
        &Question {
            default: Some(r"^(.+?):(\d+):(\d+): (.*)$"),
            help: "matched against each output line, with a capture group for each part",
            ..Question::new("regexp", "Regular expression")
        },
        regular_expression,
    )?;
    let groups = ctx.asker.list(
        &Question {
            default: Some("file, line, column, message"),
            help: "what each capture group holds, in order: file, line, column, endLine, \
                   endColumn, severity, code, message",
            ..Question::new("groups", "Capture groups")
        },
        group_item,
    )?;
    let count = Regex::new(&regexp).map_or(0, |regex| regex.captures_len() - 1);
    if count != groups.len() || count > 9 {
        return fail(format!(
            "The expression has {count} capture groups and --groups names {}. They must match, and 9 is the most.",
            groups.len()
        ));
    }
    for required in ["file", "line", "message"] {
        if !groups.iter().any(|group| group == required) {
            return fail(format!("--groups needs {required}."));
        }
    }
    if let Some(index) = (0..groups.len()).find(|i| groups[..*i].contains(&groups[*i])) {
        return fail(format!("--groups names {} twice.", groups[index]));
    }
    let mut entry = Map::new();
    entry.insert("regexp".into(), json!(regexp));
    for (index, group) in groups.iter().enumerate() {
        entry.insert(group.clone(), json!(index + 1));
    }
    ctx.set(&["problemPatterns", &name], Value::Object(entry));
    Ok(())
}

pub fn requires(ctx: &mut Ctx) -> Answer<()> {
    let program = ctx.asker.text(
        &Question {
            placeholder: "cargo",
            help: "a program name without a path",
            ..Question::new("program", "Program")
        },
        program_name,
    )?;
    let url = ctx.asker.text(
        &Question {
            default: Some(""),
            help: "a page that explains how to install it. Optional.",
            ..Question::new("url", "Install page")
        },
        https_url,
    )?;
    if ctx.has("/requires", "program", &program) {
        return fail(format!("{program} is required already."));
    }
    if ctx.items("/requires").len() >= 16 {
        return fail("A plugin can require at most 16 programs.");
    }
    let mut entry = Map::new();
    entry.insert("program".into(), json!(program));
    if !url.is_empty() {
        entry.insert("url".into(), json!(url));
    }
    ctx.push(&["requires"], Value::Object(entry));
    Ok(())
}
