"""Index NixOS AppStream components by exact package attribute at build time."""
import gzip
import json
from pathlib import Path
import re
import sys
import tarfile
from urllib.parse import urlsplit
import xml.etree.ElementTree as ET

LANG = "{http://www.w3.org/XML/1998/namespace}lang"


def english(node, path):
    return [e for e in node.findall(path) if e.get(LANG, "en") == "en"]


def text(node, path):
    return next((" ".join("".join(e.itertext()).split()) for e in english(node, path)), "")


def screenshots(node):
    for shot in english(node, "screenshots/screenshot"):
        for image in english(shot, "image"):
            url = (image.text or "").strip()
            parts = urlsplit(url)
            if (parts.scheme == "https" and re.fullmatch(r"[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}", parts.netloc)
                    and not parts.netloc.endswith((".local", ".internal", ".localhost"))):
                yield url
                break


def catalog(xml, archive):
    with tarfile.open(archive, "r:gz") as tar:
        icons = {m.name: tar.extractfile(m).read() for m in tar
                 if m.isfile() and m.name.endswith(".png") and m.size < 512 * 1024}
    with gzip.open(xml) as stream:
        for _, node in ET.iterparse(stream):
            if node.tag != "component":
                continue
            attr = text(node, "pkgname")
            name = text(node, "name")
            if name and re.fullmatch(r"[A-Za-z0-9_+][A-Za-z0-9_.+-]*", attr):
                paragraphs = [text(p, ".") for desc in english(node, "description")
                              for p in english(desc, "p")]
                icon = next((icons[e.text] for e in node.findall("icon[@type='cached']")
                             if e.text in icons), None)
                record = dict(name=name, summary=text(node, "summary"),
                              description="\n\n".join(filter(None, paragraphs))[:4000],
                              screenshots=list(dict.fromkeys(screenshots(node)))[:2],
                              component=text(node, "id"), license=text(node, "metadata_license"))
                # A suite can export several components under one package name.
                rank = (node.get("type") == "desktop-application",
                        name.lower() == attr.split(".")[-1].lower(),
                        bool(icon), bool(record["screenshots"]), bool(record["description"]))
                yield attr, rank, record, icon
            node.clear()


out = Path(sys.argv[1])
out.mkdir()
best = {}
for xml, archive in zip(sys.argv[2::2], sys.argv[3::2], strict=True):
    for attr, rank, record, icon in catalog(xml, archive):
        if attr not in best or rank > best[attr][0]:
            best[attr] = rank, record, icon
for attr, (_, record, icon) in best.items():
    (out / f"{attr}.json").write_text(json.dumps(record))
    if icon:
        (out / f"{attr}.png").write_bytes(icon)
if not best:
    raise ValueError("Empty NixOS AppStream catalog")
