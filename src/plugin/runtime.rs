//! The languages a code plugin's process can be written in, and the files each one needs.

/// The language the process is written in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Python,
    TypeScript,
    Node,
    Deno,
    Go,
    Rust,
    Zig,
    C,
    /// Any other language: the author supplies the command line, or builds the program.
    Other,
}

/// A file of the process: its path in the plugin folder, its content and whether the content is a
/// template that wp expands.
pub struct SourceFile {
    pub path: &'static str,
    pub text: &'static str,
    pub template: bool,
}

const fn template(path: &'static str, text: &'static str) -> SourceFile {
    SourceFile {
        path,
        text,
        template: true,
    }
}

const fn copied(path: &'static str, text: &'static str) -> SourceFile {
    SourceFile {
        path,
        text,
        template: false,
    }
}

impl Runtime {
    /// The entry file the author edits, relative to the plugin folder.
    pub fn entry(self) -> Option<&'static str> {
        match self {
            Self::Python => Some("main.py"),
            Self::TypeScript | Self::Deno => Some("main.ts"),
            Self::Node => Some("main.js"),
            Self::Go => Some("main.go"),
            Self::Rust => Some("src/main.rs"),
            Self::Zig => Some("src/main.zig"),
            Self::C => Some("main.c"),
            Self::Other => None,
        }
    }

    /// The command line of a process that runs from source, or `None` when the process is a
    /// program built into `.winc-bin`.
    pub fn source_command(self) -> Option<&'static str> {
        match self {
            Self::Python => Some("python3 ${plugin:dir}/main.py"),
            Self::TypeScript => Some("node ${plugin:dir}/main.ts"),
            Self::Node => Some("node ${plugin:dir}/main.js"),
            Self::Deno => Some("deno run ${plugin:dir}/main.ts"),
            Self::Go | Self::Rust | Self::Zig | Self::C | Self::Other => None,
        }
    }

    /// What the user needs on the machine, as shown in the README. A built program needs
    /// nothing because Winc downloads it from `main.binaries`. Zig is listed for the author,
    /// because the build files follow the Zig release they were written for.
    pub fn requirement(self) -> Option<&'static str> {
        match self {
            Self::Python => Some("Python 3 (`python3`)"),
            Self::TypeScript => Some("Node.js 22.18 or later (`node`)"),
            Self::Node => Some("Node.js (`node`)"),
            Self::Deno => Some("Deno (`deno`)"),
            Self::Zig => Some("Zig 0.17.1 or a later 0.17 release to build the process (`zig`)"),
            Self::Go | Self::Rust | Self::C | Self::Other => None,
        }
    }

    /// The files of the process. Templates use `{{name}}` and `{{crate}}`.
    pub fn files(self) -> Vec<SourceFile> {
        match self {
            Self::Python => vec![
                template("main.py", include_str!("../../templates/main.py")),
                copied(".gitignore", "__pycache__/\n.winc-bin/\n"),
            ],
            Self::TypeScript => vec![
                template("main.ts", include_str!("../../templates/main.ts")),
                copied(".gitignore", "node_modules/\n.winc-bin/\n"),
            ],
            Self::Node => vec![
                template("main.js", include_str!("../../templates/main.js")),
                copied(".gitignore", "node_modules/\n.winc-bin/\n"),
            ],
            Self::Deno => vec![
                template("main.ts", include_str!("../../templates/main.deno.ts")),
                copied(".gitignore", ".winc-bin/\n"),
            ],
            Self::Go => vec![
                template("main.go", include_str!("../../templates/main.go")),
                template("go.mod", include_str!("../../templates/go.mod.in")),
                copied(".gitignore", ".winc-bin/\n"),
            ],
            Self::Rust => vec![
                template("Cargo.toml", include_str!("../../templates/Cargo.toml.in")),
                template("src/main.rs", include_str!("../../templates/main.rs")),
                copied(".gitignore", "target/\n.winc-bin/\n"),
            ],
            Self::Zig => vec![
                template("build.zig", include_str!("../../templates/build.zig.in")),
                template("src/main.zig", include_str!("../../templates/main.zig")),
                copied(".gitignore", "zig-out/\n.zig-cache/\n.winc-bin/\n"),
            ],
            Self::C => vec![
                template(
                    "CMakeLists.txt",
                    include_str!("../../templates/c/CMakeLists.txt.in"),
                ),
                template("main.c", include_str!("../../templates/c/main.c")),
                copied("cjson/cJSON.c", include_str!("../../templates/c/cJSON.c")),
                copied("cjson/cJSON.h", include_str!("../../templates/c/cJSON.h")),
                copied("cjson/LICENSE", include_str!("../../templates/c/LICENSE")),
                copied(".gitignore", "build/\n.winc-bin/\n"),
            ],
            Self::Other => vec![copied(".gitignore", ".winc-bin/\n")],
        }
    }
}
