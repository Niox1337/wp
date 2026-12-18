//! The additions only a code plugin can take.

use serde_json::{Map, Value, json};

use crate::init::ask::{Answer, Question};
use crate::init::choices::{PAGES, language_or_any_item, pattern, program_name, text_problem};
use crate::init::shortcut;

use super::handler::Hint;
use super::{Ctx, fail, field};

const PAGE: Hint = Hint {
    features: &["page"],
    methods: "winc/pageOpened {page, tab}: a tab of the page opened, remember it\n\
              winc/render {page, tab, nodes}: send the nodes the tab shows, to Winc\n\
              winc/click {id}: a button of the page was clicked\n\
              winc/pageClosed {tab}: the tab closed",
    page: "code-plugins/pages",
};

const DOCUMENTS: Hint = Hint {
    features: &["documents"],
    methods: "winc/documentOpened {document, revision, name, path, language, text}: a document is followed\n\
              winc/documentChanged {document, revision, changes or text}: it changed\n\
              winc/documentClosed {document}: it is not followed any more",
    page: "code-plugins/documents",
};

const COMPLETION: Hint = Hint {
    features: &["documents", "completion"],
    methods: "winc/completion {document, revision, position, trigger}: a request, answer it with {items: [{label, detail, documentation}]}",
    page: "code-plugins/completion",
};

const ACTION: Hint = Hint {
    features: &["action"],
    methods: "winc/action {action, context}: the shortcut was used, action is the id of the target",
    page: "code-plugins/actions",
};

const DECORATIONS: Hint = Hint {
    features: &[],
    methods: "winc/setColors {document, revision, kinds, data}: color ranges of a followed document\n\
              winc/setLineMarks {document, revision, marks}: mark added, modified or deleted lines\n\
              winc/setFileMarks {marks, replace}: color files like Git status",
    page: "code-plugins/decorations",
};

const DOCUMENT_VIEW: Hint = Hint {
    features: &["page", "preview", "documents"],
    methods: "winc/pageOpened {page, tab, preview}: a preview opened, preview.document names its source\n\
              winc/documentOpened and winc/documentChanged: the source document, with its revision\n\
              winc/render {page, tab, nodes}: send the nodes of the preview, to Winc",
    page: "code-plugins/document-views",
};

const FILE_PAGE: Hint = Hint {
    features: &["page", "viewer"],
    methods: "winc/pageOpened {page, tab, path}: a file opened in a tab of the page\n\
              winc/readFile {path}: read the file, a request to Winc\n\
              winc/render {page, tab, nodes}: send the nodes the tab shows, to Winc",
    page: "code-plugins/file-pages",
};

const TERMINAL: Hint = Hint {
    features: &[],
    methods: "winc/openTerminal {argv, cwd: {path}, env, title, show}: a request to Winc, answered with {id}\n\
              winc/terminalOutput {id, limit}: the text of the terminal\n\
              winc/waitTerminal {id}: answered when the program ends, with {code, signal}\n\
              winc/killTerminal {id} and winc/releaseTerminal {id}\n\
              winc/terminalExited {id, code, signal}: sent to the process when the program ends",
    page: "code-plugins/capabilities",
};

const EDIT: Hint = Hint {
    features: &[],
    methods: "winc/getEditor {text}: a request, the current document and its revision\n\
              winc/applyEdit {document, revision, edits}: a request, within 30 seconds of a user action\n\
              winc/writeFile {path, text}: a request, written through the editor\n\
              winc/listChanges, winc/keepChanges and winc/rejectChanges: review what the plugin wrote",
    page: "code-plugins/edit-permission",
};

/// Asks which languages to follow and tracks them. Returns whether one was added.
fn follow(ctx: &mut Ctx, message: &str) -> Answer<bool> {
    let languages = ctx.asker.list(
        &Question {
            default: Some("*"),
            help: "language ids such as rust or python, or * for every language",
            ..Question::new("languages", message)
        },
        language_or_any_item,
    )?;
    Ok(ctx.track(&languages))
}

pub fn page(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id_in("main", "/contributes/pages", "page")?;
    let fallback = ctx.name();
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown on the tab and in the command palette",
            ..Question::new("title", "Page title")
        },
        text_problem,
    )?;
    let place = ctx
        .asker
        .choose("where", "Where does the page go?", &PAGES[..3], Some(0))?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    entry.insert("title".into(), ctx.text(&format!("page.{id}"), &title));
    if place > 0 {
        entry.insert("where".into(), json!(PAGES[place].0));
    }
    ctx.push(&["contributes", "pages"], Value::Object(entry));
    ctx.hint = Some(PAGE);
    Ok(())
}

pub fn documents(ctx: &mut Ctx) -> Answer<()> {
    if !follow(ctx, "Languages to follow")? {
        return fail("main.documents follows these languages already.");
    }
    ctx.hint = Some(DOCUMENTS);
    Ok(())
}

pub fn completion(ctx: &mut Ctx) -> Answer<()> {
    if ctx.manifest().pointer("/main/completion").is_some() {
        return fail("main.completion exists already, edit its languages in plugin.json.");
    }
    let languages = ctx.asker.list(
        &Question {
            default: Some("*"),
            help: "language ids such as rust or python, or * for every language",
            ..Question::new("languages", "Languages to complete")
        },
        language_or_any_item,
    )?;
    ctx.set(&["main", "completion"], json!({ "languages": languages }));
    ctx.track(&languages);
    ctx.hint = Some(COMPLETION);
    Ok(())
}

pub fn action(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id("hello")?;
    let target = format!("main:{}.{id}", ctx.plugin_id());
    let twin = ["keybindings", "menus", "buttons"].iter().any(|section| {
        (ctx.items(&format!("/contributes/{section}")).iter())
            .any(|item| field(item, "command") == Some(&target))
    });
    if twin {
        return fail(format!(
            "The action \"{id}\" exists already. Pass --id to name another one."
        ));
    }
    let Some(key) = shortcut(ctx.asker, "Shortcut", "ctrl+alt+h")? else {
        return fail("--key is needed: an action needs something that triggers it.");
    };
    ctx.push(
        &["contributes", "keybindings"],
        json!({ "key": key, "command": target }),
    );
    ctx.hint = Some(ACTION);
    Ok(())
}

pub fn decorations(ctx: &mut Ctx) -> Answer<()> {
    follow(ctx, "Languages to decorate")?;
    ctx.hint = Some(DECORATIONS);
    Ok(())
}

pub fn document_view(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id_in("preview", "/contributes/pages", "page")?;
    let fallback = format!("{} preview", ctx.name());
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown in the preview menu of a document",
            ..Question::new("title", "Preview title")
        },
        text_problem,
    )?;
    let languages = ctx.asker.list(
        &Question {
            default: Some("markdown"),
            help: "the languages of the documents the preview shows",
            ..Question::new("languages", "Languages to preview")
        },
        language_or_any_item,
    )?;
    let entry = json!({
        "id": id,
        "title": ctx.text(&format!("page.{id}"), &title),
        "where": "preview",
        "preview": { "languages": languages },
    });
    ctx.push(&["contributes", "pages"], entry);
    ctx.permit(json!("file"));
    ctx.hint = Some(DOCUMENT_VIEW);
    Ok(())
}

pub fn file_page(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id_in("viewer", "/contributes/pages", "page")?;
    let fallback = ctx.name();
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: "shown in the command palette",
            ..Question::new("title", "Page title")
        },
        text_problem,
    )?;
    let patterns = ctx.asker.list(
        &Question {
            default: Some("*.csv"),
            help: "file names the page opens, where * matches any text",
            ..Question::new("patterns", "File name patterns")
        },
        pattern,
    )?;
    let entry = json!({
        "id": id,
        "title": ctx.text(&format!("page.{id}"), &title),
        "opens": patterns,
    });
    ctx.push(&["contributes", "pages"], entry);
    ctx.hint = Some(FILE_PAGE);
    Ok(())
}

pub fn terminal(ctx: &mut Ctx) -> Answer<()> {
    let program = ctx.asker.text(
        &Question {
            placeholder: "cargo",
            help: "the program the plugin runs in a terminal tab. The manifest asks permission to start it.",
            ..Question::new("program", "Program")
        },
        program_name,
    )?;
    ctx.process(&program);
    ctx.hint = Some(TERMINAL);
    Ok(())
}

pub fn edit(ctx: &mut Ctx) -> Answer<()> {
    ctx.permit(json!("file"));
    ctx.permit(json!("edit"));
    ctx.hint = Some(EDIT);
    Ok(())
}
