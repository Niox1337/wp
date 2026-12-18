//! The files that turn the folder of a new plugin into a repository: README, `.gitignore` and
//! the workflow that checks and tests the plugins.

use crate::plugin::{Kind, Plugin, Runtime};
use crate::template;

/// The files, relative to the repository root, in the order of [`files`].
pub const NAMES: [&str; 3] = ["README.md", ".gitignore", ".github/workflows/plugins.yml"];

const GITIGNORE: &str =
    "target/\nbuild/\nzig-out/\n.zig-cache/\n.winc-bin/\nnode_modules/\n__pycache__/\n.wp/\n";

/// The texts of [`NAMES`] for a repository called `name` that holds `plugin` in `plugins/<directory>`.
pub fn files(plugin: &Plugin, directory: &str, name: &str) -> [String; 3] {
    let cell = |text: &str| text.replace('|', "\\|");
    let readme = format!(
        "# {name}\n\n\
         Plugins for [Winc](https://github.com/DEEIX-AI/Winc).\n\n\
         | Plugin | Description |\n\
         | ------ | ----------- |\n\
         | [{}](plugins/{directory}) | {} |\n\n\
         ## Install\n\n\
         In Winc, open \"Settings → Plugins\" and pick the plugin from the list. A plugin that is not listed\n\
         there can be packed with `wp pack plugins/{directory}` and added with \"Add Plugin → Choose ZIP\n\
         Archive\".\n",
        cell(&plugin.name),
        cell(&plugin.description),
    );
    let feature = match &plugin.kind {
        Kind::Code(code) => match code.runtime {
            Runtime::Python => "python",
            Runtime::TypeScript | Runtime::Node => "node",
            Runtime::Deno => "deno",
            Runtime::Go => "go",
            Runtime::Rust => "rust",
            Runtime::Zig => "zig",
            Runtime::C | Runtime::Other => "",
        },
        Kind::Declarative(_) => "",
    };
    let workflow = template::expand(
        include_str!("../../templates/workflow.yml"),
        &[feature],
        &[],
    );
    [readme, GITIGNORE.to_owned(), workflow]
}
