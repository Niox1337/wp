# wp

A guided command-line tool for writing [Winc](https://github.com/DEEIX-AI/Winc) plugins. It asks one
question at a time and explains each step, so a first plugin takes minutes, not an afternoon of reading.

## Install

```bash
npm install -g winc-wp
```

The npm package installs the prebuilt binary for macOS, Linux or Windows on x64 and arm64. wp is a single
binary with no runtime dependencies, so `cargo install --git https://github.com/Niox1337/wp` works as
well, as do the archives on the GitHub releases page.

## Commands

| Command | What it does |
| ------- | ------------ |
| `wp init` | Creates a plugin in `plugins/` after you review the settings |
| `wp add [WHAT]` | Adds a command, page, setting, permission or another contribution to an existing plugin |
| `wp import EXTENSION` | Turns a VS Code extension with themes, snippets or languages into a plugin |
| `wp theme NAME` | Starts a color theme from a built-in theme of Winc |
| `wp icon [FOLDER]` | Checks the SVG icons, `--fix` removes what Winc does not draw |
| `wp locale [FOLDER]` | Lists, adds, fills, exports and imports languages |
| `wp build [FOLDER]` | Builds a compiled process into `.winc-bin/`, `--all-targets` for every platform |
| `wp check [FOLDER]` | Reports problems before the plugin is loaded or published |
| `wp lint [FOLDER]` | Runs the linters and format checks of the process language |
| `wp test [FOLDER]` | Tests the process against a pretend Winc and what the manifest declares |
| `wp dev [FOLDER]` | Opens a separate Winc with the plugin loaded for manual testing |
| `wp screenshot [FOLDER]` | Saves a picture of the Winc that `wp dev` opened, on macOS |
| `wp link`, `wp unlink` | Loads the plugin as a development plugin in your own Winc, or removes it |
| `wp pack [FOLDER]` | Packs the plugin into an archive and checks it |
| `wp release [FOLDER]` | Bumps the version, packages prebuilt programs, tags and creates the GitHub release |
| `wp publish [FOLDER]` | Registers the plugin in Winc Registry, changes its registration or shows its status |
| `wp guide` | Writes or refreshes the guide for coding agents |
| `wp upgrade [FOLDER]` | Brings an older plugin up to date with what Winc Registry expects |
| `wp docs QUERY` | Searches the plugin docs offline |
| `wp explain TERM` | Says what a field, permission, check code or error code means |
| `wp language [LANGUAGE]` | Shows or sets the interface language |
| `wp completions SHELL` | Prints the completion script for bash, zsh, fish or PowerShell |

`wp <command> --help` explains a command and its flags. Without a folder, a command works on the plugin in
the current folder or the only one in `plugins/`. Every command takes `--json` for one JSON object on
standard output, `--yes` to answer every question with its default, and `--winc PATH` to pick the Winc
program, which is otherwise the `WINC` variable, `winc` on the `PATH` or the installed app. Every step
that leaves the machine asks first.

Run `wp language` to choose English (`en`) or Simplified Chinese (`zh`). wp remembers your choice.
`wp language auto` clears it and restores the default order of `LC_ALL`, `LC_MESSAGES`, `LANG`, then
the system language. `--json` is always in English. `NO_COLOR` turns colors off.

wp collects nothing about you. It makes no network calls of its own, except that `wp release` and
`wp publish` use GitHub through `git` and `gh`. The tools of your language that wp runs may download
dependencies.

## wp init

```bash
wp init
```

Run `wp init` where you keep your plugins. A toolbar command takes four prompts with Git's
`user.name` set and a free folder.

1. Choose **A command with a toolbar button**.
2. Enter a plugin name such as `Git Status`. wp derives the id from your Git name and the plugin
   name. It asks for an id if the suggestion is invalid or the folder is taken.
3. Enter the command, for example `git status --short`. wp splits it on whitespace and runs it
   in a terminal without a shell.
4. Review the summary. Choose **Create**, **Change something** to edit one item, or **Cancel**.
   Esc cancels without writing files. The id is permanent once the plugin is registered.

The first menu also offers snippets, a formatter, a language server, a file type, an interface
language for Winc or several of these together. For a code plugin, choose a tab, sidebar or side
panel, then a programming language. Choose **Another code plugin** for previews, file viewers, completion or document tracking.

wp writes the plugin to `plugins/<last part of the id>` with an MIT license by default.

| File | Purpose |
| ---- | ------- |
| `plugin.json` | The manifest, with `$schema` set for editor completion and the `manifestVersion`, `type` and `license` fields the registry requires |
| `locales/en-US.json` | The texts the manifest references as `%key%` |
| `main.py`, `main.ts`, `main.js`, `main.go`, `src/main.rs`, `src/main.zig` or `main.c` | A working process with a handler for every capability you picked, plus `Cargo.toml`, `go.mod`, `build.zig` or `CMakeLists.txt` for compiled ones |
| `snippets/*.json` | An example snippet, when you picked snippets |
| `README.md` | What the plugin does and needs, shown to users in Winc and the registry |
| `CHANGELOG.md` | One heading per version |
| `LICENSE` | The MIT or Apache-2.0 text. For another license the author adds the text |
| `DEVELOPMENT.md` | The files explained, how to load and try the plugin, how to publish it, and links to the docs |

By default wp writes `AGENTS.md` and a `CLAUDE.md` that imports it at the repository root.
Existing guides are kept. In an empty folder wp also sets up Git, `README.md`, `.gitignore`
and a GitHub Actions workflow. The official plugins repository accepts only declarative plugins.
There wp uses the repository license, skips the guides and asks which README table to update.

See `wp init --help` for flags. With `--yes` or without a terminal, wp uses defaults for omitted
options and reports missing required flags.

`wp add` adds one thing to a plugin that exists. It edits `plugin.json` in place and keeps its comments and
layout, adds the texts to every locale file, and prints the handler code when the process needs some.

`categories` in `plugin.json` names where the Plugins page of Winc lists the plugin. `wp init` picks them
from what the plugin contains, `tools` when nothing else fits, and `wp add` adds the category of a new
language, snippet file, formatter, theme or viewer. Winc 0.3.1030 and older ignore the member.

The `winc` version range comes from the version of the Winc wp finds. Otherwise it is `>=0.3.601` for
declarative plugins and `>=0.4.0`, the first release that loads code plugins, for code plugins. A code
plugin never gets a range below `>=0.4.0`, even when the Winc wp finds is older.
A compiled process lives in `.winc-bin/`, where Winc puts the prebuilt program it downloads from
`main.binaries`, and `DEVELOPMENT.md` explains how to publish it.

The process templates depend on nothing beyond the language itself, `serde_json` for Rust and cJSON,
included in the plugin under its MIT license, for C. They show the protocol plainly: framing, requests,
notifications and answers.

## wp build

A process that runs from source needs no build. For a program in `.winc-bin/`, wp runs the toolchain the
plugin folder uses (`Cargo.toml`, `go.mod`, `build.zig`, `CMakeLists.txt` or a `build` script in
`package.json`) and copies the program to where `main.command` points. A `wp.toml` at the repository root
can name another build:

```toml
[plugins.my-plugin]
build = "make release"
output = "out/my-plugin"
```

`--all-targets` cross-compiles where the toolchain can, for trying the plugin on other systems.

## wp check

Runs `winc plugin check` when Winc is found, then adds what Winc leaves out: the registry rules (license,
README, folder layout, file sizes), versions that disagree between `plugin.json`, the process manifest and
`CHANGELOG.md`, locale keys missing in one language or never used, path rules, and dependencies a
run-from-source process needs. A permission audit explains what each permission allows and suggests a
narrower one. A scan looks for network use, telemetry, code loaded at run time, shell subprocesses,
minified source and secrets committed to the repository. The exit code is 1 when there are errors.
`wp explain CODE` tells what a finding means, and `--ci` adds GitHub annotations.

## wp test

For a code plugin, wp starts the process the way Winc does and plays Winc: it opens every page, clicks every button, sends
documents, asks for completion, runs every action, sends an unknown request and exits, checking every
answer and every rendered node tree. It measures startup, the slowest answer, peak memory and CPU use
while idle against a budget that `wp.toml` can change:

```toml
[plugins.my-plugin.budget]
startup_ms = 1000
answer_ms = 250
memory_mb = 200
idle_cpu_ms = 50
```

Tests live outside the plugin, in `tests/<folder>/` at the repository root, so they never ship with it.
Each `tests/<folder>/*.json` is a scenario of messages to send and partial messages to expect, described
in `wp test --help`. A `tests/<folder>/project` folder is the workspace the process sees.

- `--snapshots` saves the node tree of every page, and later runs fail when a page differs.
- Files in `formatters/<language>/` and `patterns/` test formatters, fixers and problem patterns.
- Snippets, the programs of commands and language servers are checked for every plugin, code or not.
- The run fails when the process connects to another machine or writes outside the test project.
- The report ends with what no test exercised. `--ci` adds GitHub annotations.

## wp dev

Builds the plugin and opens a separate Winc whose settings, state and cache live in `.wp/profile/` at the
repository root, so your own Winc and its settings stay as they are. The plugin is loaded as a
development plugin in `tests/<folder>/project`, or in a sample project wp writes with a file for every
language the plugin works with. `--approve` grants its permissions in that profile, `--fresh` starts from
an empty profile and `--watch` rebuilds when a file changes. `--as-user` installs the packed plugin the way
a user does, with the approval dialog. `--locale` and `--theme` pick the language and the theme.

## wp release and wp publish

`wp release` raises the version in `plugin.json`, the process manifest and `CHANGELOG.md`, runs check and
test, commits, tags and pushes. For a compiled process it first pushes the new version, waits for GitHub
Actions to build the programs, packages one for each platform into an archive with its checksum in
`main.binaries`, and creates the GitHub release. A repository without a workflow that uploads artifacts gets
one. A workflow of your own has to start on push and upload one file per platform, named `macos-arm64`,
`macos-x64`, `linux-arm64`, `linux-x64`, `windows-arm64.exe` and `windows-x64.exe`. When a release stops
before its tag, `--version` with the same version continues it.

`wp publish` fills in the registration file from the manifest and the GitHub repository and opens the pull
request in the Winc Registry with a link to the run that built the programs. It updates the pull request
when one for the plugin is still open. `--run URL` names the run when another workflow made the release.
Before that it downloads the archives in `main.binaries` and the artifacts of the run, and stops when an
archive holds a file that the run did not build.

Both check the committed files against the current schemas and rules of the registry and stop when it would
reject them. The flags of `wp publish` also deprecate, unlist or transfer a plugin, and `--status` shows the
checks and reviews of the pull request. Both show every step and ask before it leaves the machine, and `--dry-run`
only prints them.

## Documentation

The plugin docs are at <https://niox1337.github.io/winc-plugin-docs/>.

## Development

```bash
cargo clippy --all-targets -- -D warnings
cargo test
```

`npm/` holds the npm packages. The release workflow builds wp for every platform on a `v*` tag, stages
the packages with `npm/stage.mjs` and publishes them on npm through trusted publishing, the platform packages
before `winc-wp`.

`templates/docs.md` is the documentation part of the agent guide. Refresh it from a checkout of the
plugin docs with `python3 scripts/docs.py <docs>/content/en/docs`.

The process templates live in `templates/`. A line `@@if feature` keeps the lines up to its `@@end` only
for plugins with that feature, and `{{name}}` is replaced with the plugin name as a string literal.

## License

wp is licensed under the [GNU General Public License v3.0 or later](LICENSE), with an
[exception](EXCEPTION.md): the files wp writes into your plugin or repository are yours to license as
you choose.
