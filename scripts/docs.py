"""Writes templates/docs.md from the English plugin docs: a map of every page and the reference pages.

Usage: python3 scripts/docs.py PATH/TO/winc-plugin-docs/content/en/docs
"""

import pathlib
import re
import sys

SITE = "https://niox1337.github.io/winc-plugin-docs"
ROOT = pathlib.Path(sys.argv[1])
OUT = pathlib.Path(__file__).resolve().parent.parent / "templates" / "docs.md"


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
