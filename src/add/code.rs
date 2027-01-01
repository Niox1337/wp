//! The additions only a code plugin can take.

use serde_json::{Map, Value, json};

use crate::init::ask::{Answer, Question};
use crate::init::choices::{PAGES, language_or_any_item, pattern, program_name, text_problem};
use crate::init::shortcut;
use crate::lang::{t, tf};

use super::handler::Hint;
use super::{Ctx, fail, field};

const PAGE: Hint = Hint {
    features: &["page"],
    methods: "winc/pageOpened {page, tab}: a tab of the page opened, remember it\n\
              winc/render {page, tab, nodes}: send the nodes the tab shows, to Winc\n\
              winc/click {id}: a button of the page was clicked\n\
              winc/pageClosed {tab}: the tab closed",
    methods_zh: "winc/pageOpened {page, tab}: 页面的一个标签页已打开，请记住它\n\
                 winc/render {page, tab, nodes}: 把标签页要显示的节点发给 Winc\n\
                 winc/click {id}: 页面上的一个按钮被点击\n\
                 winc/pageClosed {tab}: 标签页已关闭",
    page: "code-plugins/pages",
};

const DOCUMENTS: Hint = Hint {
    features: &["documents"],
    methods: "winc/documentOpened {document, revision, name, path, language, text}: a document is followed\n\
              winc/documentChanged {document, revision, changes or text}: it changed\n\
              winc/documentClosed {document}: it is not followed any more",
    methods_zh: "winc/documentOpened {document, revision, name, path, language, text}: 开始跟踪一个文档\n\
                 winc/documentChanged {document, revision, changes or text}: 文档已更改\n\
                 winc/documentClosed {document}: 不再跟踪该文档",
    page: "code-plugins/documents",
};

const COMPLETION: Hint = Hint {
    features: &["documents", "completion"],
    methods: "winc/completion {document, revision, position, trigger}: a request, answer it with {items: [{label, detail, documentation}]}",
    methods_zh: "winc/completion {document, revision, position, trigger}: 一个请求，用 {items: [{label, detail, documentation}]} 回答",
    page: "code-plugins/completion",
};

const ACTION: Hint = Hint {
    features: &["action"],
    methods: "winc/action {action, context}: the shortcut was used, action is the id of the target",
    methods_zh: "winc/action {action, context}: 快捷键被触发，action 是目标的 ID",
    page: "code-plugins/actions",
};

const DECORATIONS: Hint = Hint {
    features: &[],
    methods: "winc/setColors {document, revision, kinds, data}: color ranges of a followed document\n\
              winc/setLineMarks {document, revision, marks}: mark added, modified or deleted lines\n\
              winc/setFileMarks {marks, replace}: color files like Git status",
    methods_zh: "winc/setColors {document, revision, kinds, data}: 被跟踪文档的颜色范围\n\
                 winc/setLineMarks {document, revision, marks}: 标记新增、修改或删除的行\n\
                 winc/setFileMarks {marks, replace}: 像 Git 状态那样给文件着色",
    page: "code-plugins/decorations",
};

const DOCUMENT_VIEW: Hint = Hint {
    features: &["page", "preview", "documents"],
    methods: "winc/pageOpened {page, tab, preview}: a preview opened, preview.document names its source\n\
              winc/documentOpened and winc/documentChanged: the source document, with its revision\n\
              winc/render {page, tab, nodes}: send the nodes of the preview, to Winc",
    methods_zh: "winc/pageOpened {page, tab, preview}: 预览已打开，preview.document 指明其源文档\n\
                 winc/documentOpened 和 winc/documentChanged: 源文档及其修订号\n\
                 winc/render {page, tab, nodes}: 把预览的节点发给 Winc",
    page: "code-plugins/document-views",
};

const FILE_PAGE: Hint = Hint {
    features: &["page", "viewer"],
    methods: "winc/pageOpened {page, tab, path}: a file opened in a tab of the page\n\
              winc/readFile {path}: read the file, a request to Winc\n\
              winc/render {page, tab, nodes}: send the nodes the tab shows, to Winc",
    methods_zh: "winc/pageOpened {page, tab, path}: 一个文件在页面的标签页中打开\n\
                 winc/readFile {path}: 读取文件，向 Winc 发出的请求\n\
                 winc/render {page, tab, nodes}: 把标签页要显示的节点发给 Winc",
    page: "code-plugins/file-pages",
};

const TERMINAL: Hint = Hint {
    features: &[],
    methods: "winc/openTerminal {argv, cwd: {path}, env, title, show}: a request to Winc, answered with {id}\n\
              winc/terminalOutput {id, limit}: the text of the terminal\n\
              winc/waitTerminal {id}: answered when the program ends, with {code, signal}\n\
              winc/killTerminal {id} and winc/releaseTerminal {id}\n\
              winc/terminalExited {id, code, signal}: sent to the process when the program ends",
    methods_zh: "winc/openTerminal {argv, cwd: {path}, env, title, show}: 向 Winc 发出的请求，返回 {id}\n\
                 winc/terminalOutput {id, limit}: 终端的文本\n\
                 winc/waitTerminal {id}: 程序结束时返回 {code, signal}\n\
                 winc/killTerminal {id} 和 winc/releaseTerminal {id}\n\
                 winc/terminalExited {id, code, signal}: 程序结束时发给进程",
    page: "code-plugins/capabilities",
};

const EDIT: Hint = Hint {
    features: &[],
    methods: "winc/getEditor {text}: a request, the current document and its revision\n\
              winc/applyEdit {document, revision, edits}: a request, within 30 seconds of a user action\n\
              winc/writeFile {path, text}: a request, written through the editor\n\
              winc/listChanges, winc/keepChanges and winc/rejectChanges: review what the plugin wrote",
    methods_zh: "winc/getEditor {text}: 一个请求，返回当前文档及其修订号\n\
                 winc/applyEdit {document, revision, edits}: 一个请求，须在用户操作后 30 秒内发出\n\
                 winc/writeFile {path, text}: 一个请求，通过编辑器写入文件\n\
                 winc/listChanges、winc/keepChanges 和 winc/rejectChanges: 审阅插件写入的内容",
    page: "code-plugins/edit-permission",
};

const FORMATTING: Hint = Hint {
    features: &[],
    methods: "winc/format {document, revision, language, options, range}: a request, answer it with {edits: [{start, end, text}]} or null",
    methods_zh: "winc/format {document, revision, language, options, range}: 一个请求，用 {edits: [{start, end, text}]} 或 null 回答",
    page: "code-plugins/formatting",
};

const KEYS: Hint = Hint {
    features: &[],
    methods: "winc/editorKey {document, key, code, modifiers}: a key was pressed in a text editor\n\
              winc/getKeymap: a request, the keybindings and the Vim mappings",
    methods_zh: "winc/editorKey {document, key, code, modifiers}: 在文本编辑区中按下了一个键\n\
                 winc/getKeymap: 一个请求，返回快捷键和 Vim 映射",
    page: "code-plugins/capabilities",
};

const COMMANDS: Hint = Hint {
    features: &[],
    methods: "winc/runCommand {command}: a request, runs an editor command such as toggleWordWrap, answered with {ran}\n\
              winc/sendKeys {keys}: a request, types Vim keys such as dd into the current text editor\n\
              winc/restartLanguageServer {document}: a request, restarts the language server of a followed document, answered with {restarted}",
    methods_zh: "winc/runCommand {command}: 一个请求，执行 toggleWordWrap 等编辑器命令，返回 {ran}\n\
                 winc/sendKeys {keys}: 一个请求，向当前文本编辑区输入 dd 等 Vim 按键\n\
                 winc/restartLanguageServer {document}: 一个请求，重启被跟踪文档的语言服务器，返回 {restarted}",
    page: "code-plugins/capabilities",
};

const PROJECTS: Hint = Hint {
    features: &[],
    methods: "winc/getProjects {watch}: a request, the recent projects and the projects open in other windows\n\
              winc/projectsChanged {projects}: the list changed, sent while watch is on\n\
              winc/openFolder {path or remote, newWindow}: a request, opens a listed project after a user action",
    methods_zh: "winc/getProjects {watch}: 一个请求，返回最近的项目和其他窗口打开的项目\n\
                 winc/projectsChanged {projects}: 列表已变化，watch 打开时发送\n\
                 winc/openFolder {path or remote, newWindow}: 一个请求，在用户操作后打开列出的项目",
    page: "code-plugins/capabilities",
};

/// Asks which languages to follow and tracks them. Returns whether one was added.
fn follow(ctx: &mut Ctx, message: &str) -> Answer<bool> {
    let languages = ctx.asker.list(
        &Question {
            default: Some("*"),
            help: t!(
                "language ids such as rust or python, or * for every language",
                "语言 ID，如 rust 或 python，* 表示所有语言"
            ),
            ..Question::new("languages", message)
        },
        language_or_any_item,
    )?;
    Ok(ctx.track(&languages))
}

pub fn page(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id_in("main", "/contributes/pages", t!("page", "页面"))?;
    let fallback = ctx.name();
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!(
                "shown on the tab and in the command palette",
                "显示在标签页和命令面板中"
            ),
            ..Question::new("title", t!("Page title", "页面标题"))
        },
        text_problem,
    )?;
    let place = ctx.asker.choose(
        "where",
        t!("Where does the page go?", "页面放在哪里？"),
        &PAGES[..5],
        Some(0),
    )?;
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
    if !follow(ctx, t!("Languages to follow", "要跟踪的语言"))? {
        return fail(t!(
            "main.documents follows these languages already.",
            "main.documents 已经在跟踪这些语言。"
        ));
    }
    ctx.hint = Some(DOCUMENTS);
    Ok(())
}

pub fn completion(ctx: &mut Ctx) -> Answer<()> {
    if ctx.manifest().pointer("/main/completion").is_some() {
        return fail(t!(
            "main.completion exists already, edit its languages in plugin.json.",
            "main.completion 已存在，请在 plugin.json 中编辑它的语言。"
        ));
    }
    let languages = ctx.asker.list(
        &Question {
            default: Some("*"),
            help: t!(
                "language ids such as rust or python, or * for every language",
                "语言 ID，如 rust 或 python，* 表示所有语言"
            ),
            ..Question::new("languages", t!("Languages to complete", "要补全的语言"))
        },
        language_or_any_item,
    )?;
    ctx.set(&["main", "completion"], json!({ "languages": languages }));
    ctx.track(&languages);
    ctx.hint = Some(COMPLETION);
    Ok(())
}

pub fn formatting(ctx: &mut Ctx) -> Answer<()> {
    if ctx.manifest().pointer("/main/formatting").is_some() {
        return fail(t!(
            "main.formatting exists already, edit its languages in plugin.json.",
            "main.formatting 已存在，请在 plugin.json 中编辑它的语言。"
        ));
    }
    let languages = ctx.asker.list(
        &Question {
            default: Some("*"),
            help: t!(
                "language ids such as toml or python, or * for every language",
                "语言 ID，如 toml 或 python，* 表示所有语言"
            ),
            ..Question::new("languages", t!("Languages to format", "要格式化的语言"))
        },
        language_or_any_item,
    )?;
    ctx.set(&["main", "formatting"], json!({ "languages": languages }));
    ctx.hint = Some(FORMATTING);
    Ok(())
}

pub fn keys(ctx: &mut Ctx) -> Answer<()> {
    ctx.permit(json!("keys"));
    ctx.hint = Some(KEYS);
    Ok(())
}

pub fn commands(ctx: &mut Ctx) -> Answer<()> {
    ctx.permit(json!("commands"));
    ctx.hint = Some(COMMANDS);
    Ok(())
}

pub fn projects(ctx: &mut Ctx) -> Answer<()> {
    ctx.permit(json!("projects"));
    ctx.hint = Some(PROJECTS);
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
        return fail(tf!(
            "The action \"{id}\" exists already. Pass --id to name another one.",
            "动作 \"{id}\" 已存在。请用 --id 指定另一个。"
        ));
    }
    let Some(key) = shortcut(ctx.asker, t!("Shortcut", "快捷键"), "ctrl+alt+h")? else {
        return fail(t!(
            "--key is needed: an action needs something that triggers it.",
            "需要 --key：动作必须有触发方式。"
        ));
    };
    ctx.push(
        &["contributes", "keybindings"],
        json!({ "key": key, "command": target }),
    );
    ctx.hint = Some(ACTION);
    Ok(())
}

pub fn decorations(ctx: &mut Ctx) -> Answer<()> {
    follow(ctx, t!("Languages to decorate", "要装饰的语言"))?;
    ctx.hint = Some(DECORATIONS);
    Ok(())
}

pub fn document_view(ctx: &mut Ctx) -> Answer<()> {
    let id = ctx.id_in("preview", "/contributes/pages", t!("page", "页面"))?;
    let fallback = format!("{} preview", ctx.name());
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!(
                "shown in the preview menu of a document",
                "显示在文档的预览菜单中"
            ),
            ..Question::new("title", t!("Preview title", "预览标题"))
        },
        text_problem,
    )?;
    let languages = ctx.asker.list(
        &Question {
            default: Some("markdown"),
            help: t!(
                "the languages of the documents the preview shows",
                "预览所显示文档的语言"
            ),
            ..Question::new("languages", t!("Languages to preview", "要预览的语言"))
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
    let id = ctx.id_in("viewer", "/contributes/pages", t!("page", "页面"))?;
    let fallback = ctx.name();
    let title = ctx.asker.text(
        &Question {
            default: Some(&fallback),
            help: t!("shown in the command palette", "显示在命令面板中"),
            ..Question::new("title", t!("Page title", "页面标题"))
        },
        text_problem,
    )?;
    let patterns = ctx.asker.list(
        &Question {
            default: Some("*.csv"),
            help: t!(
                "file names the page opens, where * matches any text",
                "页面打开的文件名，* 匹配任意文本"
            ),
            ..Question::new("patterns", t!("File name patterns", "文件名模式"))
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
            help: t!(
                "the program the plugin runs in a terminal tab. The manifest asks permission to start it.",
                "插件在终端标签页中运行的程序。清单会申请启动它的权限。"
            ),
            ..Question::new("program", t!("Program", "程序"))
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
