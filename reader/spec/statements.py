#!/usr/bin/env python3
import sys
import tomllib
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}
IGNORED = {"conformance", "rs-conf-req", "sec-contentdocs"}


class Spec(HTMLParser):
    def __init__(self):
        super().__init__()
        self.stack, self.ids, self.statements = [], set(), {}

    def handle_starttag(self, tag, attributes):
        if tag in VOID:
            return
        attributes = dict(attributes)
        id = attributes.get("id")
        if id:
            self.ids.add(id)
            for element in self.stack:
                if id.startswith("confreq"):
                    element.setdefault("inner", id)
        self.stack.append({"tag": tag, "id": id, "text": ""})
        if "rfc2119" in (attributes.get("class") or ""):
            block = next(e for e in reversed(self.stack) if e["tag"] in ("li", "p", "dd", "td", "div"))
            block["statement"] = True

    def handle_data(self, data):
        for element in self.stack:
            element["text"] += data

    def handle_endtag(self, tag):
        while self.stack:
            element = self.stack.pop()
            if element.get("statement"):
                parent = next((e["id"] for e in reversed(self.stack) if e["id"]), None)
                id = element["id"] or element.get("inner") or parent
                self.statements.setdefault(id, []).append(" ".join(element["text"].split()))
            if element["tag"] == tag:
                break


sections = tomllib.loads(Path(__file__).with_name("requirements.toml").read_text())["section"]
requirements = [r for s in sections if "spec" not in s for r in s["requirements"]]
problems = 0
for version in ["33", "34"]:
    address = f"https://www.w3.org/TR/epub-rs-{version}/"
    spec = Spec()
    with urllib.request.urlopen(address) as page:
        spec.feed(page.read().decode())
    named = {r.get(f"v{version}", r.get("at")) for r in requirements} - {None}
    print(f"{address}: {sum(map(len, spec.statements.values()))} statements")
    for id in sorted(named - spec.ids):
        problems += 1
        print(f"  gone: {id}")
    for id, texts in spec.statements.items():
        if id not in named | IGNORED:
            problems += len(texts)
            print(*(f"  new: {id}: {text}" for text in texts), sep="\n")
sys.exit(problems > 0)
