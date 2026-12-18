//! What each code of a finding means, for `wp explain`. Each row is the code, the docs page
//! relative to [`super::DOCS`] and one line of explanation in English and in Chinese.

use std::sync::LazyLock;

use crate::lang::t;

const PUBLISH: &str = "usage/publish/#checks-before-publishing";
const README: &str = "usage/publish/#documentation-files";
const LAYOUT: &str = "start/layout/#path-rules";
const LOCALIZATION: &str = "manifest/localization/";
const PACKAGING: &str = "code-plugins/packaging/";
const VERSIONS: &str = "code-plugins/packaging/#versions";
const MANIFEST: &str = "code-plugins/manifest/";
const SECURITY: &str = "usage/security/#requirements-for-plugin-authors";

const ROWS: &[(&str, &str, &str, &str)] = &[
    (
        "winc.check",
        "usage/cli/#check",
        "A finding of winc plugin check, in its own words",
        "winc plugin check 的一条发现，保持它的原话",
    ),
    (
        "winc.not-run",
        "usage/cli/#check",
        "Winc was not found or its check failed to start, so only the checks of wp ran",
        "没有找到 Winc，或者它的检查无法启动，所以只运行了 wp 自己的检查",
    ),
    (
        "official.validate",
        PUBLISH,
        "A line of scripts/validate.py of the official plugins repository about this plugin, or a note that python3 could not run it",
        "官方插件仓库的 scripts/validate.py 针对此插件的一行输出，或者 python3 无法运行它的提示",
    ),
    (
        "registry.manifest-version",
        PUBLISH,
        "manifestVersion is not the integer 1, which the registry requires",
        "manifestVersion 不是整数 1，而 Winc Registry 要求它是 1",
    ),
    (
        "registry.type",
        PUBLISH,
        "type is not declarative or code, or it disagrees with whether main is present",
        "type 不是 declarative 或 code，或者与是否有 main 不一致",
    ),
    (
        "registry.license",
        PUBLISH,
        "license is empty or longer than 512 characters",
        "license 为空或超过 512 个字符",
    ),
    (
        "registry.id",
        PUBLISH,
        "The id is not two or more dot-separated parts of lowercase letters, digits, - and _",
        "id 不是两段或更多由点分隔的部分，或含有小写字母、数字、- 和 _ 以外的字符",
    ),
    (
        "registry.official-namespace",
        PUBLISH,
        "ids that start with winc. are reserved for the official plugin repository",
        "以 winc. 开头的 id 保留给官方插件仓库",
    ),
    (
        "registry.version",
        PUBLISH,
        "version is not a semantic version",
        "version 不是语义化版本",
    ),
    (
        "registry.json",
        PUBLISH,
        "The file has comments or trailing commas and the registry reads strict JSON",
        "文件含有注释或多余的尾逗号，而 Winc Registry 按严格的 JSON 读取",
    ),
    (
        "registry.layout",
        PUBLISH,
        "The plugin folder is not plugins/<dir> of a repository, where the registry looks",
        "插件目录不是仓库里的 plugins/<dir>，而 Winc Registry 只在这个路径下查找",
    ),
    (
        "registry.directory",
        PUBLISH,
        "The folder name starts with a dot, ends with a dot or a space, or is __MACOSX",
        "目录名以点开头，以点或空格结尾，或者是 __MACOSX",
    ),
    (
        "registry.license-file",
        PUBLISH,
        "LICENSE is missing, empty, not UTF-8 text or over 1 MiB",
        "LICENSE 不存在、为空、不是 UTF-8 文本或超过 1 MiB",
    ),
    (
        "registry.readme",
        PUBLISH,
        "README.md or a translated README is missing, empty, not UTF-8 text or over 1 MiB",
        "README.md 或某个翻译版 README 不存在、为空、不是 UTF-8 文本或超过 1 MiB",
    ),
    (
        "registry.readme-locale",
        PUBLISH,
        "The part of README.<tag>.md between the dots is not a language tag such as zh-CN",
        "README.<tag>.md 两个点之间的部分不是 zh-CN 这样的语言标签",
    ),
    (
        "registry.size",
        PUBLISH,
        "A file is over 64 MiB or the plugin is over 256 MiB in all",
        "某个文件超过 64 MiB，或插件总大小超过 256 MiB",
    ),
    (
        "version.cargo",
        VERSIONS,
        "The version in Cargo.toml differs from the one in plugin.json",
        "Cargo.toml 里的版本与 plugin.json 里的不同",
    ),
    (
        "version.package-json",
        VERSIONS,
        "The version in package.json differs from the one in plugin.json",
        "package.json 里的版本与 plugin.json 里的不同",
    ),
    (
        "version.changelog",
        VERSIONS,
        "CHANGELOG.md is missing or has no heading for the version in plugin.json",
        "CHANGELOG.md 不存在，或没有 plugin.json 里那个版本的标题",
    ),
    (
        "locales.limit",
        LOCALIZATION,
        "More than 32 locale files, Winc reads at most 32",
        "本地化文件超过 32 个，而 Winc 最多读取 32 个",
    ),
    (
        "locales.size",
        LOCALIZATION,
        "A locale file is over 64 KiB and Winc ignores it",
        "某个本地化文件超过 64 KiB，Winc 会忽略它",
    ),
    (
        "locales.parse",
        LOCALIZATION,
        "A locale file is not valid UTF-8 JSON",
        "某个本地化文件不是有效的 UTF-8 JSON",
    ),
    (
        "locales.shape",
        LOCALIZATION,
        "A locale file is not an object whose values are all text, and Winc ignores it",
        "某个本地化文件不是值全为文本的对象，Winc 会忽略它",
    ),
    (
        "locales.key",
        LOCALIZATION,
        "A key does not start with a letter or has characters other than letters, digits, . - and _",
        "某个键不是以字母开头，或含有字母、数字、. - 和 _ 以外的字符",
    ),
    (
        "locales.missing-key",
        LOCALIZATION,
        "A language lacks a key another one defines and Winc falls back to the other. wp locale --sync adds it",
        "某种语言缺少另一种语言定义了的键，Winc 会回退到另一种语言。wp locale --sync 会补上它",
    ),
    (
        "locales.undefined-key",
        LOCALIZATION,
        "The manifest uses a %key% no locale file defines, so Winc shows the reference as it is",
        "清单使用了没有任何本地化文件定义的 %key%，所以 Winc 会原样显示这个引用",
    ),
    (
        "locales.unused-key",
        LOCALIZATION,
        "A key is used by neither the manifest nor a source file. wp locale --prune removes it",
        "某个键既没有被清单使用，也没有被源文件使用。wp locale --prune 会删除它",
    ),
    (
        "files.symlink",
        LAYOUT,
        "Symbolic links are not allowed in a plugin",
        "插件里不允许符号链接",
    ),
    (
        "files.path",
        LAYOUT,
        "A path is absolute, has .., an empty segment, a Windows reserved name or a character Windows does not allow",
        "路径是绝对路径，含有 ..、空的段、Windows 保留名，或 Windows 不允许的字符",
    ),
    (
        "files.case",
        LAYOUT,
        "Two files differ only in case and cannot both exist on a case-insensitive file system",
        "两个文件只有大小写不同，无法在不区分大小写的文件系统上同时存在",
    ),
    (
        "files.missing",
        LAYOUT,
        "The manifest references a file that does not exist",
        "清单引用了一个不存在的文件",
    ),
    (
        "files.snippet",
        "contributions/snippets/",
        "A snippet file is too large, not JSON or has a snippet without a prefix or a body",
        "代码片段文件太大、不是 JSON，或有的代码片段没有 prefix 或 body",
    ),
    (
        "files.icon",
        "code-plugins/packaging/#icons",
        "A button icon is not an SVG file of at most 16 KiB",
        "按钮图标不是不超过 16 KiB 的 SVG 文件",
    ),
    (
        "icon.file",
        "contributions/buttons/#icons",
        "An icon file is missing, behind a symbolic link, not named .svg, not UTF-8 text or over 16 KiB",
        "图标文件不存在、在符号链接之后、扩展名不是 .svg、不是 UTF-8 文本或超过 16 KiB",
    ),
    (
        "icon.xml",
        "contributions/buttons/#icons",
        "An icon is not well-formed XML, its root element is not svg or it nests over 512 levels",
        "图标不是格式良好的 XML，根元素不是 svg，或嵌套超过 512 层",
    ),
    (
        "icon.text",
        "contributions/buttons/#icons",
        "An icon has text, which Winc does not draw",
        "图标里有文本，而 Winc 不会绘制它",
    ),
    (
        "icon.external",
        "contributions/buttons/#icons",
        "An icon refers to an external file, image or style sheet, which Winc does not load",
        "图标引用了外部文件、图片或样式表，而 Winc 不会加载它们",
    ),
    (
        "icon.script",
        "contributions/buttons/#icons",
        "An icon has a script, which Winc does not run",
        "图标里有脚本，而 Winc 不会运行它",
    ),
    (
        "icon.animation",
        "contributions/buttons/#icons",
        "An icon has animation elements, which Winc does not play",
        "图标里有动画元素，而 Winc 不会播放它们",
    ),
    (
        "icon.tidy",
        "contributions/buttons/#icons",
        "An icon has comments, metadata, editor data or unused ids that Winc ignores, wp icon --fix removes them",
        "图标里有 Winc 会忽略的注释、元数据、编辑器数据或未使用的 id，wp icon --fix 会删除它们",
    ),
    (
        "patterns.regex",
        "contributions/problem-patterns/",
        "A problem pattern is not a valid regular expression",
        "某个问题模式不是有效的正则表达式",
    ),
    (
        "code.main-command",
        MANIFEST,
        "main.command is missing, empty or cannot be split into a program and arguments",
        "main.command 缺失、为空，或无法拆分为程序和参数",
    ),
    (
        "code.main-missing",
        MANIFEST,
        "main.command runs a file of the plugin that does not exist",
        "main.command 运行的插件文件不存在",
    ),
    (
        "code.program-missing",
        "code-plugins/packaging/#prebuilt-programs",
        "The program in .winc-bin is not built yet, wp build builds it",
        ".winc-bin 里的程序还没有构建，wp build 会构建它",
    ),
    (
        "code.node-dependencies",
        PACKAGING,
        "package.json lists dependencies and node_modules is missing or ignored by git, so an installed plugin cannot run",
        "package.json 列出了依赖，但 node_modules 不存在或被 git 忽略，所以安装后的插件无法运行",
    ),
    (
        "code.python-dependencies",
        PACKAGING,
        "Python dependencies are listed and none are vendored into the plugin folder",
        "列出了 Python 依赖，但没有一个被放进插件目录",
    ),
    (
        "manifest.shell",
        "contributions/commands/#direct-launch",
        "A command with shell true runs through the system shell, where quoting mistakes become injection",
        "shell 为 true 的命令会通过系统 shell 运行，引号写错就会变成注入",
    ),
    (
        "manifest.document-text",
        "manifest/variables/",
        "Selected document text becomes part of a command line and can inject arguments",
        "选中的文档文本会成为命令行的一部分，可以注入参数",
    ),
    (
        "source.network",
        SECURITY,
        "A network client or socket in the source, a plugin that reaches the network can send what it reads elsewhere",
        "源码里有网络客户端或套接字，能访问网络的插件可以把读到的内容发送到别处",
    ),
    (
        "source.telemetry",
        SECURITY,
        "A telemetry or analytics SDK, collecting usage data unasked is not allowed",
        "遥测或分析 SDK，不允许在用户没有要求的情况下收集使用数据",
    ),
    (
        "source.dynamic-code",
        SECURITY,
        "Code evaluated or loaded at run time hides what the plugin does",
        "在运行时求值或加载的代码会隐藏插件的行为",
    ),
    (
        "source.shell",
        SECURITY,
        "A subprocess started through a shell, pass the program and its arguments separately",
        "通过 shell 启动的子进程，请把程序和参数分开传递",
    ),
    (
        "source.outside-write",
        SECURITY,
        "A write to an absolute path or the home folder, keep files in the workspace and the plugin folder",
        "写入绝对路径或主目录，请把文件放在工作区和插件目录里",
    ),
    (
        "source.obfuscated",
        SECURITY,
        "Minified or encoded source that a reviewer cannot read",
        "审核者无法阅读的压缩或编码过的源码",
    ),
    (
        "secret.private-key",
        SECURITY,
        "A private key is committed to the repository",
        "私钥已提交到仓库",
    ),
    (
        "secret.github",
        SECURITY,
        "A GitHub token is committed to the repository",
        "GitHub 令牌已提交到仓库",
    ),
    (
        "secret.aws",
        SECURITY,
        "An AWS key is committed to the repository",
        "AWS 密钥已提交到仓库",
    ),
    (
        "secret.slack",
        SECURITY,
        "A Slack token is committed to the repository",
        "Slack 令牌已提交到仓库",
    ),
    (
        "secret.api-key",
        SECURITY,
        "An API key is committed to the repository",
        "API 密钥已提交到仓库",
    ),
    (
        "license.text",
        PUBLISH,
        "LICENSE does not hold the text of the license named in plugin.json",
        "LICENSE 不是 plugin.json 里所写许可证的文本",
    ),
    (
        "license.vendored",
        PUBLISH,
        "Third-party code ships with no license file beside it and no mention in README.md",
        "随插件分发的第三方代码旁边没有许可证文件，README.md 里也没有提到",
    ),
    (
        "readme.program",
        README,
        "README.md does not name a program the manifest starts",
        "README.md 没有提到清单启动的某个程序",
    ),
    (
        "readme.platform",
        README,
        "README.md does not name a platform the manifest limits the plugin to",
        "README.md 没有提到清单限定的某个平台",
    ),
];

/// The rows with the explanation in the language of the interface.
pub static CODES: LazyLock<Vec<(&str, &str, &str)>> = LazyLock::new(|| {
    ROWS.iter()
        .map(|&(code, page, english, chinese)| (code, page, t!(english, chinese)))
        .collect()
});
