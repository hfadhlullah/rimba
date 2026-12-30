"""Writes the licence texts of the Rust crates and interface packages Rimba ships into one file:
python notices.py <rust target> <out file>. Run from the repository's root."""

import json
import pathlib
import re
import subprocess
import sys

target, out = sys.argv[1:]
LICENCE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)
# The interface's packages that end up in ui/dist (its other packages are build tools).
UI = ["svelte", "@lucide/svelte", "@fontsource/figtree", "@fontsource/instrument-serif"]


def texts(folder):
    for f in sorted(pathlib.Path(folder).iterdir()):
        if f.is_file() and LICENCE.match(f.name):
            yield f.name, f.read_text("utf-8", "replace").strip()


def entry(name, version, licence, source, folder):
    parts = [f"{'=' * 78}\n{name} {version}\nLicence: {licence}\nSource: {source}"]
    parts += [f"--- {n}\n{t}" for n, t in texts(folder)]
    return "\n\n".join(parts)


meta = json.loads(
    subprocess.run(
        ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target],
        check=True,
        stdout=subprocess.PIPE,
    ).stdout
)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
todo = [p["id"] for p in meta["packages"] if p["name"] == "rimba" and p["source"] is None]
seen = set()
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    # Normal dependencies only: build and test tools are not shipped.
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

entries = []
for p in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    if p["source"] is None:
        continue
    where = p["repository"] or f"https://crates.io/crates/{p['name']}"
    folder = pathlib.Path(p["manifest_path"]).parent
    entries.append(entry(p["name"], p["version"], p["license"] or "see below", where, folder))
for name in UI:
    folder = pathlib.Path("ui/node_modules") / name
    p = json.loads((folder / "package.json").read_text("utf-8"))
    where = f"https://www.npmjs.com/package/{name}"
    entries.append(entry(name, p["version"], p.get("license", "see below"), where, folder))

pathlib.Path(out).write_text("\n\n".join(entries) + "\n", "utf-8")
print(f"{len(entries)} notices")
