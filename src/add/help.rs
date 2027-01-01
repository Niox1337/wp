//! The text of `wp add --help`.

use crate::args;
use crate::lang::t;

use super::{SPEC, WHATS};

/// The WHAT names with their descriptions, for the plugins that can take them.
fn list(code: bool) -> String {
    (WHATS.iter())
        .filter(|what| what.code == code)
        .map(|what| format!("{:<17}{}", what.name, what.about()))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn text() -> String {
    let every = list(false);
    let code = list(true);
    args::help(
        "wp add",
        t!(
            "add one contribution or capability to an existing plugin",
            "给已有插件添加一个贡献点或能力"
        ),
        SPEC.usage,
        &[
            (
                t!("What it does", "功能"),
                t!(
                    "Asks the fewest questions that give a working entry and edits plugin.json as text, so\n\
                     comments and formatting stay. A file the entry needs (a theme, a snippet file, a grammar,\n\
                     an icon) is created with a small working example and never overwritten. Texts go to\n\
                     locales/en-US.json as %key% when the plugin has it, and to the other locale files with the\n\
                     same English text. A permission the entry needs is added and named.\n\
                     Adding something that exists fails and changes nothing. Without WHAT it asks with a list.",
                    "只问最少的问题，就能得到一个可用的条目。plugin.json 按文本编辑，\n\
                     注释和格式都会保留。条目需要的文件（主题、代码片段文件、语法、图标）\n\
                     会连同一个可用的小示例一起创建，不会覆盖已有文件。插件有\n\
                     locales/en-US.json 时，文本会以 %key% 形式写入其中，其他语言文件则\n\
                     写入相同的英文文本。条目需要的权限会被添加并列出。\n\
                     添加已存在的内容会失败，且不做任何更改。不给出 WHAT 时，会用列表询问。"
                ),
            ),
            (t!("WHAT for every plugin", "适用于所有插件的 WHAT"), &every),
            (t!("WHAT for code plugins", "适用于代码插件的 WHAT"), &code),
            (
                t!("The process", "进程"),
                t!(
                    "A capability of a code plugin also needs code in the process. wp never edits your source.\n\
                     It prints the handler to add: the lines of the template for the plugin's language when the\n\
                     template has them, otherwise the messages to handle and the address of the docs page.",
                    "代码插件的能力还需要进程中的代码。wp 不会修改你的源码。\n\
                     它会打印要添加的处理程序：模板中有对应行时，打印该插件语言的模板行，\n\
                     否则打印需要处理的消息和文档页面的地址。"
                ),
            ),
            (
                t!("Flags", "本命令的选项"),
                t!(
                    "--id ID               The id of a command, page or action, or the key of a setting or input,\n\
                     \x20                     or the id of a language (default: made from the other answers)\n\
                     --title TEXT          The title of a command, button, menu item, page, input or dialog\n\
                     --name TEXT           The name of a language, theme or problem pattern\n\
                     --program NAME        The program of a command, requirement or terminal\n\
                     --args TEXT           The arguments of a command, separated by spaces\n\
                     --in PLACE            terminal or background, where a command runs (default: terminal)\n\
                     --target TARGET       What a button, menu item or keybinding runs: a command id,\n\
                     \x20                     page:ID.PAGE, dialog:ID.DIALOG, main:ID.ACTION or a built-in command\n\
                     --where PLACE         toolbar, tabbar, statusbar, sidebar or gitCommit for a button, a\n\
                     \x20                     list of menus for a menu item, tab, sidebar, section, panel or\n\
                     \x20                     dock for a page\n\
                     --key KEYS            The keyboard shortcut of a keybinding or an action\n\
                     --language ID         The language of snippets, a formatter, a fixer, a server or file types\n\
                     --languages LIST      The languages to follow, complete, decorate or preview, or * for all\n\
                     --extensions LIST     File extensions without the dot\n\
                     --patterns LIST       The file name patterns a file page opens\n\
                     --command TEXT        The command line of a formatter, a fixer or a language server\n\
                     --appearance KIND     dark or light, the kind of theme (default: dark)\n\
                     --type TYPE           The type of a setting or input\n\
                     --default VALUE       The default value of a setting or input\n\
                     --options LIST        The options of a choice or flags setting or input\n\
                     --fields LIST         The keys of the settings and inputs a dialog shows (default: all)\n\
                     --regexp TEXT         The expression of a problem pattern\n\
                     --groups LIST         What each capture group holds, in order\n\
                     --url URL             The page that explains how to install a required program",
                    "--id ID               命令、页面或动作的 ID，设置或输入的键，或语言的 ID\n\
                     \x20                     （默认值：由其他答案生成）\n\
                     --title TEXT          命令、按钮、菜单项、页面、输入或对话框的标题\n\
                     --name TEXT           语言、主题或问题模式的名称\n\
                     --program NAME        命令、requires 条目或终端所用的程序\n\
                     --args TEXT           命令的参数，用空格分隔\n\
                     --in PLACE            命令的运行位置，terminal 或 background（默认值：terminal）\n\
                     --target TARGET       按钮、菜单项或快捷键运行的目标：命令 ID、\n\
                     \x20                     page:ID.PAGE、dialog:ID.DIALOG、main:ID.ACTION 或内置命令\n\
                     --where PLACE         按钮用 toolbar、tabbar、statusbar、sidebar 或 gitCommit，\n\
                     \x20                     菜单项用菜单列表，页面用 tab、sidebar、section、panel 或 dock\n\
                     --key KEYS            快捷键条目或动作的按键组合\n\
                     --language ID         代码片段、格式化器、修复器、服务器或文件类型的语言\n\
                     --languages LIST      要跟踪、补全、装饰或预览的语言，* 表示所有语言\n\
                     --extensions LIST     不带点的文件扩展名\n\
                     --patterns LIST       文件页面打开的文件名模式\n\
                     --command TEXT        格式化器、修复器或语言服务器的命令行\n\
                     --appearance KIND     dark 或 light，主题的明暗类型（默认值：dark）\n\
                     --type TYPE           设置或输入的类型\n\
                     --default VALUE       设置或输入的默认值\n\
                     --options LIST        choice 或 flags 类型的设置或输入的选项\n\
                     --fields LIST         对话框显示的设置和输入的键（默认值：全部）\n\
                     --regexp TEXT         问题模式的表达式\n\
                     --groups LIST         每个捕获组所含的内容，按顺序\n\
                     --url URL             说明如何安装所需程序的页面"
                ),
            ),
        ],
    )
}
