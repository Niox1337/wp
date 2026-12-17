//! wp: a guided command-line tool for writing Winc plugins.

mod development;
mod init;
mod plugin;
mod style;
mod template;

use std::process::ExitCode;

fn usage() -> String {
    format!(
        "{} a guided tool for writing Winc plugins\n\n\
         {}\n  wp <command>\n\n\
         {}\n  init [FOLDER]   Ask about a new plugin step by step and write its folder\n\n\
         {}\n  -h, --help      Show this help\n  -V, --version   Show the version\n",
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
        Some(other) => {
            eprintln!("{} unknown command \"{other}\"\n", style::error("error:"));
            eprint!("{}", usage());
            ExitCode::from(2)
        }
    }
}
