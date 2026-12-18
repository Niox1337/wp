//! What each code of a finding means, for `wp explain`. Each row is the code, the docs page
//! relative to [`super::DOCS`] and one line of explanation.

const PUBLISH: &str = "usage/publish/#checks-before-publishing";
const README: &str = "usage/publish/#documentation-files";
const LAYOUT: &str = "start/layout/#path-rules";
const LOCALIZATION: &str = "manifest/localization/";
const PACKAGING: &str = "code-plugins/packaging/";
const VERSIONS: &str = "code-plugins/packaging/#versions";
const MANIFEST: &str = "code-plugins/manifest/";
const SECURITY: &str = "usage/security/#requirements-for-plugin-authors";

pub const CODES: &[(&str, &str, &str)] = &[
    (
        "winc.check",
        "usage/cli/#check",
        "A finding of winc plugin check, in its own words",
    ),
    (
        "winc.not-run",
        "usage/cli/#check",
        "Winc was not found or its check failed to start, so only the checks of wp ran",
    ),
    (
        "official.validate",
        PUBLISH,
        "A line of scripts/validate.py of the official plugins repository about this plugin, or a note that python3 could not run it",
    ),
    (
        "registry.manifest-version",
        PUBLISH,
        "manifestVersion is not the integer 1, which the registry requires",
    ),
    (
        "registry.type",
        PUBLISH,
        "type is not declarative or code, or it disagrees with whether main is present",
    ),
    (
        "registry.license",
        PUBLISH,
        "license is empty or longer than 512 characters",
    ),
    (
        "registry.id",
        PUBLISH,
        "The id is not two or more dot-separated parts of lowercase letters, digits, - and _",
    ),
    (
        "registry.official-namespace",
        PUBLISH,
        "ids that start with winc. are reserved for the official plugin repository",
    ),
    (
        "registry.version",
        PUBLISH,
        "version is not a semantic version",
    ),
    (
        "registry.json",
        PUBLISH,
        "The file has comments or trailing commas and the registry reads strict JSON",
    ),
    (
        "registry.layout",
        PUBLISH,
        "The plugin folder is not plugins/<dir> of a repository, where the registry looks",
    ),
    (
        "registry.directory",
        PUBLISH,
        "The folder name starts with a dot, ends with a dot or a space, or is __MACOSX",
    ),
    (
        "registry.license-file",
        PUBLISH,
        "LICENSE is missing, empty, not UTF-8 text or over 1 MiB",
    ),
    (
        "registry.readme",
        PUBLISH,
        "README.md or a translated README is missing, empty, not UTF-8 text or over 1 MiB",
    ),
    (
        "registry.readme-locale",
        PUBLISH,
        "The part of README.<tag>.md between the dots is not a language tag such as zh-CN",
    ),
    (
        "registry.size",
        PUBLISH,
        "A file is over 64 MiB or the plugin is over 256 MiB in all",
    ),
    (
        "version.cargo",
        VERSIONS,
        "The version in Cargo.toml differs from the one in plugin.json",
    ),
    (
        "version.package-json",
        VERSIONS,
        "The version in package.json differs from the one in plugin.json",
    ),
    (
        "version.changelog",
        VERSIONS,
        "CHANGELOG.md is missing or has no heading for the version in plugin.json",
    ),
    (
        "locales.limit",
        LOCALIZATION,
        "More than 32 locale files, Winc reads at most 32",
    ),
    (
        "locales.size",
        LOCALIZATION,
        "A locale file is over 64 KiB and Winc ignores it",
    ),
    (
        "locales.parse",
        LOCALIZATION,
        "A locale file is not valid UTF-8 JSON",
    ),
    (
        "locales.shape",
        LOCALIZATION,
        "A locale file is not an object whose values are all text, and Winc ignores it",
    ),
    (
        "locales.key",
        LOCALIZATION,
        "A key does not start with a letter or has characters other than letters, digits, . - and _",
    ),
    (
        "locales.missing-key",
        LOCALIZATION,
        "A language lacks a key another one defines and Winc falls back to the other. wp locale --sync adds it",
    ),
    (
        "locales.undefined-key",
        LOCALIZATION,
        "The manifest uses a %key% no locale file defines, so Winc shows the reference as it is",
    ),
    (
        "locales.unused-key",
        LOCALIZATION,
        "A key is used by neither the manifest nor a source file. wp locale --prune removes it",
    ),
    (
        "files.symlink",
        LAYOUT,
        "Symbolic links are not allowed in a plugin",
    ),
    (
        "files.path",
        LAYOUT,
        "A path is absolute, has .., an empty segment, a Windows reserved name or a character Windows does not allow",
    ),
    (
        "files.case",
        LAYOUT,
        "Two files differ only in case and cannot both exist on a case-insensitive file system",
    ),
    (
        "files.missing",
        LAYOUT,
        "The manifest references a file that does not exist",
    ),
    (
        "files.snippet",
        "contributions/snippets/",
        "A snippet file is too large, not JSON or has a snippet without a prefix or a body",
    ),
    (
        "files.icon",
        "code-plugins/packaging/#icons",
        "A button icon is not an SVG file of at most 16 KiB",
    ),
    (
        "icon.file",
        "contributions/buttons/#icons",
        "An icon file is missing, behind a symbolic link, not named .svg, not UTF-8 text or over 16 KiB",
    ),
    (
        "icon.xml",
        "contributions/buttons/#icons",
        "An icon is not well-formed XML, its root element is not svg or it nests over 512 levels",
    ),
    (
        "icon.text",
        "contributions/buttons/#icons",
        "An icon has text, which Winc does not draw",
    ),
    (
        "icon.external",
        "contributions/buttons/#icons",
        "An icon refers to an external file, image or style sheet, which Winc does not load",
    ),
    (
        "icon.script",
        "contributions/buttons/#icons",
        "An icon has a script, which Winc does not run",
    ),
    (
        "icon.animation",
        "contributions/buttons/#icons",
        "An icon has animation elements, which Winc does not play",
    ),
    (
        "icon.tidy",
        "contributions/buttons/#icons",
        "An icon has comments, metadata, editor data or unused ids that Winc ignores, wp icon --fix removes them",
    ),
    (
        "patterns.regex",
        "contributions/problem-patterns/",
        "A problem pattern is not a valid regular expression",
    ),
    (
        "code.main-command",
        MANIFEST,
        "main.command is missing, empty or cannot be split into a program and arguments",
    ),
    (
        "code.main-missing",
        MANIFEST,
        "main.command runs a file of the plugin that does not exist",
    ),
    (
        "code.program-missing",
        "code-plugins/packaging/#prebuilt-programs",
        "The program in .winc-bin is not built yet, wp build builds it",
    ),
    (
        "code.node-dependencies",
        PACKAGING,
        "package.json lists dependencies and node_modules is missing or ignored by git, so an installed plugin cannot run",
    ),
    (
        "code.python-dependencies",
        PACKAGING,
        "Python dependencies are listed and none are vendored into the plugin folder",
    ),
    (
        "manifest.shell",
        "contributions/commands/#direct-launch",
        "A command with shell true runs through the system shell, where quoting mistakes become injection",
    ),
    (
        "manifest.document-text",
        "manifest/variables/",
        "Selected document text becomes part of a command line and can inject arguments",
    ),
    (
        "source.network",
        SECURITY,
        "A network client or socket in the source, a plugin that reaches the network can send what it reads elsewhere",
    ),
    (
        "source.telemetry",
        SECURITY,
        "A telemetry or analytics SDK, collecting usage data unasked is not allowed",
    ),
    (
        "source.dynamic-code",
        SECURITY,
        "Code evaluated or loaded at run time hides what the plugin does",
    ),
    (
        "source.shell",
        SECURITY,
        "A subprocess started through a shell, pass the program and its arguments separately",
    ),
    (
        "source.outside-write",
        SECURITY,
        "A write to an absolute path or the home folder, keep files in the workspace and the plugin folder",
    ),
    (
        "source.obfuscated",
        SECURITY,
        "Minified or encoded source that a reviewer cannot read",
    ),
    (
        "secret.private-key",
        SECURITY,
        "A private key is committed to the repository",
    ),
    (
        "secret.github",
        SECURITY,
        "A GitHub token is committed to the repository",
    ),
    (
        "secret.aws",
        SECURITY,
        "An AWS key is committed to the repository",
    ),
    (
        "secret.slack",
        SECURITY,
        "A Slack token is committed to the repository",
    ),
    (
        "secret.api-key",
        SECURITY,
        "An API key is committed to the repository",
    ),
    (
        "license.text",
        PUBLISH,
        "LICENSE does not hold the text of the license named in plugin.json",
    ),
    (
        "license.vendored",
        PUBLISH,
        "Third-party code ships with no license file beside it and no mention in README.md",
    ),
    (
        "readme.program",
        README,
        "README.md does not name a program the manifest starts",
    ),
    (
        "readme.platform",
        README,
        "README.md does not name a platform the manifest limits the plugin to",
    ),
];
