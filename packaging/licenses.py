#!/usr/bin/env python3
"""Writes target/THIRD-PARTY-LICENSES.txt: the licenses of all Rust libraries inside the program.

Works offline from the sources that cargo builds with (registry or vendored).
"""
import json
import os
import re
import subprocess
import sys

NAMES = ("LICEN", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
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


def packages():
    """Everything linked into the program, without build and test tools."""
    host = re.search(r"host: (\S+)", subprocess.check_output(["rustc", "-vV"], text=True))[1]
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", host, *sys.argv[1:]]
    data = json.loads(subprocess.check_output(command))
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    root, seen = data["resolve"]["root"], set()
    todo = [root]
    while todo:
        current = todo.pop()
        if current not in seen:
            seen.add(current)
            todo += [d["pkg"] for d in nodes[current]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((p for p in data["packages"] if p["id"] in seen - {root}), key=lambda p: (p["name"], p["version"]))


def texts(package):
    folder = os.path.dirname(package["manifest_path"])
    files = sorted(f for f in os.listdir(folder) if f.upper().startswith(NAMES) and os.path.isfile(os.path.join(folder, f)))
    found = [open(os.path.join(folder, f), encoding="utf-8", errors="replace").read().strip() for f in files]
    if found:
        return found
    # Some libraries come without the file, but name their license
    name, license = package["name"], package["license"] or ""
    if name.startswith("iced_"):
        return [open("patches/iced_winit/LICENSE", encoding="utf-8").read().strip()]
    if "MIT" in license:
        authors = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in package["authors"]) or f"the {name} developers"
        return [f"MIT License\n\nCopyright (c) {authors}\n\n{MIT}"]
    if "Apache-2.0" in license:
        return [open("packaging/Apache-2.0.txt", encoding="utf-8").read().strip()]
    if license == "CC0-1.0":
        return ["CC0 1.0 Universal, dedicated to the public domain: https://creativecommons.org/publicdomain/zero/1.0/legalcode"]
    sys.exit(f"{name} {package['version']} ({license}) has no license text")


used, all_packages = {}, packages()
for package in all_packages:
    for text in texts(package):
        used.setdefault(re.sub(r"\s+", " ", text), (text, []))[1].append(f"{package['name']} {package['version']}")

line = "=" * 80
out = ["MonkeyOne contains these libraries. Their license texts follow below.\n"]
out += [f"{p['name']} {p['version']}: {p['license']}{', ' + p['repository'] if p['repository'] else ''}" for p in all_packages]
for text, names in sorted(used.values(), key=lambda u: -len(u[1])):
    out += [f"\n{line}\n{', '.join(names)}\n{line}\n", text]
os.makedirs("target", exist_ok=True)
with open("target/THIRD-PARTY-LICENSES.txt", "w", encoding="utf-8") as file:
    file.write("\n".join(out) + "\n")
print(f"{len(all_packages)} libraries, {len(used)} license texts")
