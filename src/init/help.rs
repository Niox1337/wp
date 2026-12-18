//! The text of `wp init --help`.

use crate::style;

/// Each group of flags with its flags: the flag as typed and what it answers.
const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Plugin",
        &[
            ("--kind declarative|code", "The kind of plugin"),
            (
                "--id ID",
                "The plugin id, such as acme.word-count (default: the git user name and the plugin name)",
            ),
            (
                "--name TEXT",
                "The display name (default: made from --id when it is given)",
            ),
            (
                "--description TEXT",
                "The one-line description (default: none)",
            ),
        ],
    ),
    (
        "License, agent and repository",
        &[
            (
                "--license MIT|Apache-2.0|SPDX",
                "The license (default: MIT). Another SPDX id means you add its text",
            ),
            (
                "--holder TEXT",
                "The copyright holder for MIT (default: git user.name)",
            ),
            (
                "--agent claude|agents|both|none",
                "The agent guide to write (default: claude)",
            ),
            (
                "--repository yes|no",
                "Also set up the repository: README, .gitignore, workflow and git init. Only for an empty folder (default: yes)",
            ),
        ],
    ),
    (
        "Official plugins repository",
        &[
            (
                "--folder NAME",
                "The folder in plugins/, which makes the id winc.NAME (default: the plugin name in lowercase with - between words)",
            ),
            (
                "--section TEXT",
                "The heading of the README table that lists the plugin",
            ),
        ],
    ),
    (
        "Declarative plugins",
        &[
            (
                "--add LIST",
                "Any of command, snippets, formatter, server, filetype, separated by commas",
            ),
            ("--program NAME", "The program a command runs"),
            (
                "--args TEXT",
                "Its arguments, separated by spaces (default: none)",
            ),
            (
                "--title TEXT",
                "The command title (default: NAME: Run PROGRAM)",
            ),
            (
                "--in terminal|background",
                "Where the command runs (default: terminal)",
            ),
            (
                "--button toolbar|tabbar|statusbar|none",
                "The command's button (default: toolbar)",
            ),
            (
                "--key KEYS",
                "A keyboard shortcut for the command, or for a code plugin's action (default: none, ctrl+alt+h for an action)",
            ),
            (
                "--snippets-language ID",
                "The snippet language, or * for all",
            ),
            (
                "--formatter-language ID",
                "The language the formatter formats",
            ),
            ("--formatter COMMAND", "The formatter command line"),
            ("--server-language ID", "The language the server serves"),
            ("--server COMMAND", "The language server command line"),
            (
                "--filetype-language ID",
                "The language the extensions map to",
            ),
            (
                "--extensions LIST",
                "The file extensions, separated by commas",
            ),
        ],
    ),
    (
        "Code plugins",
        &[
            (
                "--language NAME",
                "python, typescript, node, deno, go, rust, zig, c or other",
            ),
            (
                "--command COMMAND",
                "For other: the command line that starts the process (default: a program in .winc-bin)",
            ),
            (
                "--page tab|sidebar|panel|preview|viewer|none",
                "Where the page shows (default: tab)",
            ),
            (
                "--preview-languages LIST",
                "The languages a preview covers (default: markdown)",
            ),
            (
                "--patterns LIST",
                "The file name patterns a viewer opens (default: *.csv)",
            ),
            (
                "--capabilities LIST",
                "Any of action, documents, completion, file, edit (default: none)",
            ),
            (
                "--documents-languages LIST",
                "The languages whose documents it follows (default: *)",
            ),
        ],
    ),
    (
        "Options",
        &[
            (
                "--json",
                "Print one JSON object with the plugin, folder, files and guides",
            ),
            ("--yes", "Ask nothing: use the flags and the defaults"),
            ("--winc PATH", "The Winc program to read the version from"),
            ("-h, --help", "Show this help"),
        ],
    ),
];

pub fn text() -> String {
    let mut text = format!(
        "{} ask about a new plugin step by step and write it\n\n{}\n  wp init [OPTIONS]\n\n\
         The plugin goes into plugins/<last part of the id> in the current folder.\n\n\
         In the official plugins repository (a remote is DEEIX-AI/winc-plugins) the plugin is declarative with\n\
         the id winc.<folder> and the license of the repository, wp asks about neither, and writes the\n\
         files of the other plugins there. It adds a row to the table of the README that lists the plugin.\n\n\
         Every question has a flag, and a question whose flag is given is not asked. Without a\n\
         terminal, or with --yes, a question without a flag takes its default, or fails naming the\n\
         flag when it has none. A flag that the other answers make useless is an error.\n",
        style::accent("wp init"),
        style::bold("Usage"),
    );
    for (title, flags) in GROUPS {
        text.push_str(&format!("\n{}\n", style::bold(title)));
        for (flag, explanation) in *flags {
            text.push_str(&format!("  {flag}\n      {}\n", style::dim(explanation)));
        }
    }
    text
}
