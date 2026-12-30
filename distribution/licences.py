"""Écrit les licences des bibliothèques présentes dans les programmes distribués."""
import json
import os
import subprocess
import sys

TARGET = sys.argv[1] if len(sys.argv) > 1 else "x86_64-unknown-linux-gnu"
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""


def cargo(*args):
    return subprocess.run(["cargo", *args, "--locked"], check=True, capture_output=True, text=True).stdout


tree = cargo("tree", "--workspace", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
packages = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]
packages = [p for p in packages if (p["name"], "v" + p["version"]) in used and not p["name"].startswith("ruche")]
packages.sort(key=lambda p: (p["name"], p["version"]))

texts, missing = {}, []
for p in packages:
    folder = os.path.dirname(p["manifest_path"])
    found = []
    for base, _, files in os.walk(folder):
        if os.path.relpath(base, folder).count(os.sep) > 1:
            continue
        found += [os.path.join(base, f) for f in files if f.upper().startswith(("LICEN", "COPYING", "UNLICENSE", "NOTICE"))]
    found = [f for f in found if not f.endswith((".rs", ".py", ".toml"))]
    for f in sorted(found):
        text = open(f, encoding="utf-8", errors="replace").read().strip()
        texts.setdefault(text, []).append(f"{p['name']} {p['version']}")
    if not found:
        missing.append(p)

print("Bibliothèques présentes dans Ruche, avec leur licence\n")
for p in packages:
    print(f"- {p['name']} {p['version']} : {p['license']} ({p['repository'] or 'crates.io'})")
for p in missing:
    if "MIT" in p["license"]:
        body = MIT
    elif p["license"] == "BSL-1.0":
        body = open(os.path.join(os.path.dirname(__file__), "BSL-1.0.txt"), encoding="utf-8").read().strip()
    else:
        assert p["license"].startswith("Apache-2.0"), f"licence à ajouter à la main : {p['name']} {p['license']}"
        body = "Licensed under the Apache License, Version 2.0. Its full text appears in this file."
    owners = ", ".join(p["authors"]) or f"The {p['name']} authors"
    texts.setdefault(f"Copyright (c) {owners}\n\n{body}", []).append(f"{p['name']} {p['version']}")
assert any("Apache License" in t and "TERMS AND CONDITIONS" in t for t in texts)
for text, names in texts.items():
    print("\n" + "=" * 100 + "\n" + ", ".join(dict.fromkeys(names)) + "\n" + "-" * 100 + "\n" + text)
