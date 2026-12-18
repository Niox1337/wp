//! The text of `wp add --help`.

use crate::args;

use super::{SPEC, WHATS};

/// The WHAT names with their descriptions, for the plugins that can take them.
fn list(code: bool) -> String {
    (WHATS.iter())
        .filter(|what| what.code == code)
        .map(|what| format!("{:<17}{}", what.name, what.about))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn text() -> String {
    let every = list(false);
    let code = list(true);
    args::help(
        "wp add",
        "add one contribution or capability to an existing plugin",
        SPEC.usage,
        &[
            (
                "What it does",
                "Asks the fewest questions that give a working entry and edits plugin.json as text, so\n\
                 comments and formatting stay. A file the entry needs (a theme, a snippet file, a grammar,\n\
                 an icon) is created with a small working example and never overwritten. Texts go to\n\
                 locales/en-US.json as %key% when the plugin has it, and to the other locale files with the\n\
                 same English text. A permission the entry needs is added and named.\n\
                 Adding something that exists fails and changes nothing. Without WHAT it asks with a list.",
            ),
            ("WHAT for every plugin", &every),
            ("WHAT for code plugins", &code),
            (
                "The process",
                "A capability of a code plugin also needs code in the process. wp never edits your source.\n\
                 It prints the handler to add: the lines of the template for the plugin's language when the\n\
                 template has them, otherwise the messages to handle and the address of the docs page.",
            ),
            (
                "Flags",
                "--id ID               The id of a command, page or action, or the key of a setting or input,\n\
                 \x20                     or the id of a language (default: made from the other answers)\n\
                 --title TEXT          The title of a command, button, menu item, page, input or dialog\n\
                 --name TEXT           The name of a language, theme or problem pattern\n\
                 --program NAME        The program of a command, requirement or terminal\n\
                 --args TEXT           The arguments of a command, separated by spaces\n\
                 --in PLACE            terminal or background, where a command runs (default: terminal)\n\
                 --target TARGET       What a button, menu item or keybinding runs: a command id,\n\
                 \x20                     page:ID.PAGE, dialog:ID.DIALOG, main:ID.ACTION or a built-in command\n\
                 --where PLACE         toolbar, tabbar or statusbar for a button, a list of menus for a\n\
                 \x20                     menu item, tab, sidebar or panel for a page\n\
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
            ),
        ],
    )
}
