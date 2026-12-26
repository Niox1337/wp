"""Writes templates/docs.md from the English plugin docs: a map of every page and the reference pages.
Also writes templates/explain.tsv, the permissions and protocol error codes that docs.md lacks, as
tab separated kind, term, page below the docs address and text. And writes templates/docs.zip, every
page as it is in one deterministic archive that wp docs searches.

Usage: python3 scripts/docs.py PATH/TO/winc-plugin-docs/content/en/docs
"""

import pathlib
import re
import sys
import zipfile

SITE = "https://niox1337.github.io/winc-plugin-docs"
ROOT = pathlib.Path(sys.argv[1])
TEMPLATES = pathlib.Path(__file__).resolve().parent.parent / "templates"
OUT = TEMPLATES / "docs.md"
EXPLAIN = TEMPLATES / "explain.tsv"
ARCHIVE = TEMPLATES / "docs.zip"


def split(path):
    """Returns the front matter fields and the body of a page."""
    text = path.read_text(encoding="utf-8")
    _, head, body = text.split("---\n", 2)
    fields = dict(re.findall(r'^(\w+): "?(.*?)"?$', head, re.M))
    return fields, body.strip()


def url(path):
    """The published address of a page below ROOT."""
    relative = path.relative_to(ROOT).with_suffix("")
    if relative.name == "_index":
        relative = relative.parent
    return f"{SITE}/docs/{relative.as_posix()}/".replace("/./", "/")


def absolute(body):
    """Rewrites site links such as /docs/a/b.md#c to full addresses."""
    return re.sub(
        r"\]\(/docs/([^)#]+?)(?:\.md)?(#[^)]*)?\)",
        lambda m: f"]({SITE}/docs/{m.group(1)}/{m.group(2) or ''})",
        body,
    )


def weight(path):
    return int(split(path)[0].get("weight", 0))


sections = sorted((p for p in ROOT.iterdir() if p.is_dir()), key=lambda p: weight(p / "_index.md"))
lines = ["## Documentation map", ""]
lines.append(
    "Read the page for a feature before using it. Every page is listed with its address."
)
for section in sections:
    title = split(section / "_index.md")[0]["title"]
    lines += ["", f"### {title}", ""]
    pages = sorted((p for p in section.glob("*.md") if p.name != "_index.md"), key=weight)
    lines += [f"- [{split(p)[0]['title']}]({url(p)})" for p in pages]

for name in ("manifest-fields.md", "identifiers.md"):
    fields, body = split(ROOT / "reference" / name)
    body = re.sub(r"^(#+) ", r"#\1 ", body, flags=re.M)
    lines += ["", f"## {fields['title']}", "", f"From {url(ROOT / 'reference' / name)}", "", absolute(body)]

OUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
print(f"wrote {OUT} ({OUT.stat().st_size} bytes)")


def table(page, heading):
    """The rows of the table after `heading` in a page, without the header, as lists of cells."""
    after = (ROOT / page).read_text(encoding="utf-8").split(heading, 1)[1]
    lines = iter(after.splitlines())
    rows = []
    for line in lines:
        if line.startswith("|"):
            rows.append(line)
            break
    for line in lines:
        if not line.startswith("|"):
            break
        rows.append(line)
    return [[cell.strip() for cell in row.strip("|").split("|")] for row in rows[2:]]


def plain(text):
    """Text without Markdown links, backticks and escapes."""
    text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text)
    return text.replace("`", "").replace("\\<", "<").replace("\\", "")


def sentence(text):
    return plain(text).rstrip(".")


explain = []
for form, meaning, shown in table("code-plugins/permissions.md", "## Kinds of permissions"):
    kind = re.search(r'"(process|file|edit|keys|commands|projects|terminals)"', form).group(1)
    suffix = next((f"-{word}" for word in ("all", "args", "command") if f'"{word}"' in form), "")
    explain.append(
        (
            "permission",
            kind + suffix,
            "code-plugins/permissions/#kinds-of-permissions",
            f"{sentence(meaning)}. Shown at approval: {sentence(shown)}",
        )
    )
for code, meaning, notes in table("code-plugins/protocol.md", "### Error codes returned by Winc"):
    explain.append(
        (
            "protocol error code",
            code,
            "code-plugins/protocol/#error-codes-returned-by-winc",
            f"{sentence(meaning)}. {sentence(notes)}",
        )
    )
EXPLAIN.write_text("".join("\t".join(row) + "\n" for row in explain), encoding="utf-8")
print(f"wrote {EXPLAIN} ({EXPLAIN.stat().st_size} bytes)")

with zipfile.ZipFile(ARCHIVE, "w") as archive:
    for page in sorted(ROOT.rglob("*.md"), key=lambda p: p.relative_to(ROOT).as_posix()):
        entry = zipfile.ZipInfo(page.relative_to(ROOT).as_posix(), (1980, 1, 1, 0, 0, 0))
        entry.compress_type = zipfile.ZIP_DEFLATED
        entry.create_system = 3
        entry.external_attr = 0o644 << 16
        archive.writestr(entry, page.read_bytes(), compresslevel=9)
print(f"wrote {ARCHIVE} ({ARCHIVE.stat().st_size} bytes)")
