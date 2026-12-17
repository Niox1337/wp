# wp

A guided command-line tool for writing [Winc](https://github.com/DEEIX-AI/Winc) plugins. It asks one
question at a time and explains each step, so a first plugin takes minutes, not an afternoon of reading.

## Install

```bash
cargo install --path .
```

wp is a single binary with no runtime dependencies.

## wp init

```bash
wp init [FOLDER]
```

The wizard starts with the kind of plugin and follows the branches:

- **Declarative** plugins are a manifest only. Pick any of a command that runs a program (with a
  toolbar, tab bar or status bar button and a shortcut), snippets, a formatter, a language server and
  file extensions for an existing language.
- **Code** plugins also run a process you write. Pick Python, Node.js or Rust, where the page goes (a
  tab, the sidebar, the bottom panel, a live preview, a file viewer or no page), then the capabilities:
  an action shortcut, following open documents, completion, and the `file` and `edit` permissions.

It then asks for a license and the folder, which defaults to `plugins/<name>`, the layout
[Winc Registry](https://github.com/DEEIX-AI/winc-registry) expects. wp writes a folder that Winc loads as
it is and that the registry accepts:

| File | Purpose |
| ---- | ------- |
| `plugin.json` | The manifest, with `$schema` set for editor completion and the `manifestVersion`, `type` and `license` fields the registry requires |
| `locales/en-US.json` | The texts the manifest references as `%key%` |
| `main.py`, `main.js` or `Cargo.toml` and `src/main.rs` | A working process with a handler for every capability you picked |
| `snippets/*.json` | An example snippet, when you picked snippets |
| `README.md` | What the plugin does and needs, shown to users in Winc and the registry |
| `CHANGELOG.md` | One heading per version |
| `LICENSE` | The MIT or Apache-2.0 text. For another license the author adds the text |
| `DEVELOPMENT.md` | The files explained, how to load and try the plugin, how to publish it, and links to the docs |

wp also asks which coding agent you use and writes its guide at the repository root, the folder above
`plugins/`: `CLAUDE.md` for Claude Code, `AGENTS.md` for Codex, Cursor and other agents, or both, with
`CLAUDE.md` importing `AGENTS.md`. The guide holds the rules for the agent's code and commits (small and
fast code, no malicious code, no data collection, least permission, no AI co-author lines), how to use wp,
test and publish, a map of every docs page and the reference pages. A guide that already exists is kept.

The `winc` version range comes from `winc --version` when Winc is on the `PATH`. Otherwise it is
`>=0.3.601` for declarative plugins and `>=0.3.602`, the first release with the code plugin protocol,
for code plugins. A Rust process lives in `.winc-bin/`, where Winc puts the
prebuilt program it downloads from `main.binaries`, and `DEVELOPMENT.md` explains how to publish it.

The process templates depend on nothing beyond the language itself, and `serde_json` for Rust. They show
the protocol plainly: framing, requests, notifications and answers.

## Documentation

The plugin docs are at <https://niox1337.github.io/winc-plugin-docs/>.

## Development

```bash
cargo clippy --all-targets -- -D warnings
cargo test
```

`templates/docs.md` is the documentation part of the agent guide. Refresh it from a checkout of the
plugin docs with `python3 scripts/docs.py <docs>/content/en/docs`.

The process templates live in `templates/`. A line `@@if feature` keeps the lines up to its `@@end` only
for plugins with that feature, and `{{name}}` is replaced with the plugin name as a string literal.

## License

wp is licensed under the [GNU General Public License v3.0 or later](LICENSE), with an
[exception](EXCEPTION.md): the files wp writes into your plugin or repository are yours to license as
you choose.
