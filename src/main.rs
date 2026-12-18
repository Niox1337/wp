//! wp: a guided command-line tool for writing Winc plugins.

mod add;
mod args;
mod build;
mod check;
mod ci;
mod dev;
mod development;
mod docs;
mod edit;
mod explain;
mod git;
mod guide;
mod init;
mod link;
mod lint;
mod locale;
mod pack;
mod plugin;
mod project;
mod publish;
mod release;
mod steps;
mod style;
mod template;
mod test;
mod upgrade;
mod version;
mod winc;

use std::process::ExitCode;

fn usage() -> String {
    format!(
        "{} a guided tool for writing Winc plugins\n\n\
         {}\n  wp <command>\n\n\
         {}\n  init             Ask about a new plugin step by step and write it into plugins/\n  \
         add [WHAT]       Add a contribution or capability to an existing plugin\n  \
         build [FOLDER]   Build the process of a code plugin into .winc-bin\n  \
         check [FOLDER]   Report problems in a plugin folder before it is loaded or published\n  \
         test [FOLDER]    Run a code plugin against a pretend Winc and test what the manifest declares\n  \
         dev [FOLDER]     Open a separate Winc with the plugin loaded for manual testing\n  \
         lint [FOLDER]    Run the linters and format checks of the process language\n  \
         docs QUERY       Search the plugin docs offline or print one page\n  \
         locale [FOLDER]  List, add, fill, export and import the languages of a plugin\n  \
         explain TERM     Say what a field, permission, check code or error code means\n  \
         pack [FOLDER]    Pack the plugin into an archive and check it\n  \
         link [FOLDER]    Load the plugin as a development plugin in your own Winc\n  \
         unlink [FOLDER]  Remove the plugin from the development plugins of your own Winc\n  \
         release [FOLDER] Raise the version, build archives, commit, tag, push and release\n  \
         publish [FOLDER] Register the plugin in Winc Registry, change its registration or show its status\n  \
         guide            Write or refresh the guide for coding agents at the repository root\n  \
         upgrade [FOLDER] Bring an older plugin up to date with what Winc Registry expects\n\n\
         {}\n  --json           Print one JSON object instead of text\n  \
         --yes            Answer yes to every confirmation\n  \
         --winc PATH      The Winc program to use\n  \
         -h, --help       Show this help\n  -V, --version    Show the version\n\n\
         Without FOLDER a command uses the plugin in the current folder, or the only one in plugins/.\n\
         Run wp <command> --help for what a command does and its options.\n",
        style::accent("wp"),
        style::bold("Usage"),
        style::bold("Commands"),
        style::bold("Options"),
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("wp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("init") => init::run(&args[1..]),
        Some("add") => add::run(&args[1..]),
        Some("build") => build::run(&args[1..]),
        Some("check") => check::run(&args[1..]),
        Some("test") => test::run(&args[1..]),
        Some("dev") => dev::run(&args[1..]),
        Some("lint") => lint::run(&args[1..]),
        Some("docs") => docs::run(&args[1..]),
        Some("locale") => locale::run(&args[1..]),
        Some("explain") => explain::run(&args[1..]),
        Some("pack") => pack::run(&args[1..]),
        Some("link") => link::run(&args[1..], true),
        Some("unlink") => link::run(&args[1..], false),
        Some("release") => release::run(&args[1..]),
        Some("publish") => publish::run(&args[1..]),
        Some("guide") => guide::run(&args[1..]),
        Some("upgrade") => upgrade::run(&args[1..]),
        Some(other) => {
            eprintln!("{} unknown command \"{other}\"\n", style::error("error:"));
            eprint!("{}", usage());
            ExitCode::from(2)
        }
    }
}
