#!/usr/bin/env python3
"""Fetch the pinned CEF (tools/cef.env), or check that a folder holds it.

  tools/cef.py fetch <dir> [--force]   download it, check its hash, lay it out for CEF_PATH
  tools/cef.py adopt <dir>             the same for a CEF compiled here, already laid out
  tools/cef.py check <dir> [--built]   fail unless <dir> is that version; --built: a packed Rimba
                                       (the engine's library only, no headers)

It stands in for export-cef-dir, which only gets the CEF its own release was made for. The bindings'
build script refuses an archive.json newer than itself and then quietly downloads the older CEF into
<dir>/<version>, so archive.json names the bindings' version here and `check` looks at the engine.
"""
import hashlib, json, mmap, os, re, shutil, sys, tarfile, tempfile, urllib.parse, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(HERE, "cef.env"), encoding="utf-8") as f:
    PIN = dict(line.strip().split("=", 1) for line in f if "=" in line and not line.startswith("#"))
VERSION, CHROMIUM = PIN["CEF_VERSION"], PIN["CEF_VERSION"].split("chromium-")[1]
WINDOWS = sys.platform == "win32"


def fail(why):
    sys.exit(f"cef: {why}")


def library(folder):
    for name in ("libcef.so", "libcef.dll"):
        if os.path.isfile(os.path.join(folder, name)):
            return os.path.join(folder, name)
    fail(f"no engine in {folder}")


def check(folder, built=False):
    path = library(folder)
    with open(path, "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as data:
        # Every build of this Chromium version it names, in either spelling Windows uses.
        series = re.escape(CHROMIUM.rsplit(".", 1)[0] + ".")
        found = {m.decode() for m in re.findall(series.encode() + rb"\d+", data)}
        wide = b"".join(rb"\x%02x\x00" % c for c in (CHROMIUM.rsplit(".", 1)[0] + ".").encode())
        found |= {m.decode("utf-16-le") for m in re.findall(wide + rb"(?:\d\x00)+", data)}
    if found != {CHROMIUM}:
        fail(f"{path} is not Chromium {CHROMIUM} (found: {', '.join(sorted(found)) or 'no known version'})")
    if built:
        return
    def header(name):
        with open(os.path.join(folder, "include", name), encoding="utf-8") as f:
            return f.read()
    if f'#define CEF_VERSION "{VERSION}"' not in header("cef_version.h"):
        fail(f"the headers in {folder} are not CEF {VERSION}")
    if f"#define CEF_API_VERSION_LAST CEF_API_VERSION_{PIN['CEF_API']}" not in header("cef_api_versions.h"):
        fail("this CEF has another API version than the bindings: move the `cef` crate too")
    if os.path.exists(os.path.join(folder, PIN["CEF_BINDINGS"])):
        fail(f"the bindings downloaded their own older CEF into {folder}/{PIN['CEF_BINDINGS']}: remove it")


def fetch(folder, force):
    folder = os.path.abspath(folder)
    if os.path.exists(folder) and not force:
        fail(f"{folder} exists. It may be the build with H.264 (docs/dependencies.md); --force replaces it")
    system = "windows64" if WINDOWS else "linux64"
    name = f"cef_binary_{VERSION}_{system}_minimal"
    os.makedirs(os.path.dirname(folder), exist_ok=True)
    with tempfile.TemporaryDirectory(dir=os.path.dirname(folder)) as tmp:
        archive, digest = os.path.join(tmp, "cef.tar.xz"), hashlib.sha256()
        url = "https://cef-builds.spotifycdn.com/" + urllib.parse.quote(name + ".tar.xz")
        with urllib.request.urlopen(url, timeout=60) as r, open(archive, "wb") as f:
            while part := r.read(1 << 20):
                digest.update(part)
                f.write(part)
        if digest.hexdigest() != PIN[f"CEF_SHA256_{system.upper()}"]:
            fail(f"wrong checksum: {url}")
        with tarfile.open(archive) as t:
            t.extractall(tmp, filter="data")
        top = os.path.join(tmp, name)
        new = os.path.join(top, "Release")
        for entry in os.listdir(os.path.join(top, "Resources")):
            shutil.move(os.path.join(top, "Resources", entry), new)
        for entry in ("CMakeLists.txt", "cmake", "include", "libcef_dll", "CREDITS.html"):
            shutil.move(os.path.join(top, entry), new)
        bindings(new)
        check(new)
        if os.path.exists(folder):
            shutil.rmtree(folder)
        shutil.move(new, folder)
    print(f"CEF {VERSION} is in {folder}")


def bindings(folder):
    """What cef-dll-sys' build script reads before it takes a folder."""
    with open(os.path.join(folder, "archive.json"), "w", encoding="utf-8") as f:
        json.dump({"type": "minimal", "name": f"cef_binary_{PIN['CEF_BINDINGS']}+compatible", "sha1": ""}, f)


def main(args):
    flags = {a for a in args if a.startswith("--")}
    words = [a for a in args if not a.startswith("--")]
    if len(words) != 2 or words[0] not in ("fetch", "check", "adopt") or flags - {"--force", "--built"}:
        fail("usage: cef.py fetch <dir> [--force] | check <dir> [--built] | adopt <dir>")
    if words[0] == "fetch":
        fetch(words[1], "--force" in flags)
    else:
        if words[0] == "adopt":  # a CEF compiled here (H.264), laid out already
            bindings(words[1])
        check(words[1], "--built" in flags)
        print(f"{words[1]}: Chromium {CHROMIUM}")


main(sys.argv[1:])
