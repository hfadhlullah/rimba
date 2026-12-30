#!/usr/bin/env bash
# Make a release ready in target/release-<version>: the files, their update list (update.json) and
# its signature. Nothing is published; the last lines say how.
#   tools/release.sh <Rimba-x86_64.AppImage> <Rimba-Setup-x64.exe>
# The private key is not in this repository and must never be: RIMBA_SIGNING_KEY names its file
# (default ~/.config/rimba-release/update-signing.key). Every installed Rimba carries the public half
# (crates/rimba/src/update.rs) and takes no update signed with another key. Keep a copy of it.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
linux="${1:?the AppImage}"
windows="${2:?the Windows installer}"
key="${RIMBA_SIGNING_KEY:-$HOME/.config/rimba-release/update-signing.key}"
version=$(sed -n 's/^version = "\([0-9.]*\)"/\1/p' Cargo.toml | head -1)
public=$(sed -n '/not(feature = "update-test")/,/^}/s/.*KEY: &str = "\([0-9a-f]*\)".*/\1/p' crates/rimba/src/update.rs)
out=target/release-$version
fail() { echo "$1" >&2; exit 1; }

[ -s "$key" ] || fail "no signing key in $key"
[ "$(stat -c %a "$key")" = 600 ] || fail "others may read the signing key: chmod 600 $key"
[ "$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')" = "$public" ] \
  || fail "this is not the key Rimba trusts"
[ "$(head -c 4 "$linux" | od -An -c | tr -d ' \n')" = '177ELF' ] || fail "$linux is not an AppImage"
[ "$(head -c 2 "$windows")" = MZ ] || fail "$windows is not a program for Windows"
# The version each was built as: the installer says it in its details, the AppImage in its program.
python3 -I - "$windows" "$version" <<'PY' || fail "the installer is not version $version"
import sys
sys.exit(sys.argv[2].encode("utf-16-le") not in open(sys.argv[1], "rb").read())
PY
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp "$linux" "$tmp/app" && chmod +x "$tmp/app"
(cd "$tmp" && ./app --appimage-extract usr/lib/rimba/rimba >/dev/null)
program=$tmp/squashfs-root/usr/lib/rimba/rimba
grep -aqF "$public" "$program" || fail "the AppImage does not trust the signing key"
grep -aqF "$version" "$program" || fail "the AppImage is not version $version"
# The build for the update check is never released.
! grep -aqF "$(sed -n 's/^RIMBA_TEST_KEY=//p' tools/e2e/update-test.env)" "$program" || fail "the AppImage is the test build"

rm -rf "$out" && mkdir -p "$out"
install -m755 "$linux" "$out/Rimba-x86_64.AppImage"
install -m644 "$windows" "$out/Rimba-Setup-x64.exe"
python3 -I - "$out" "$version" <<'PY'
import hashlib, json, os, sys
out, version = sys.argv[1:]
def entry(name):
    path = os.path.join(out, name)
    with open(path, "rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    return {"name": name, "size": os.path.getsize(path), "sha256": digest}
files = {"linux-x86_64": entry("Rimba-x86_64.AppImage"), "windows-x86_64": entry("Rimba-Setup-x64.exe")}
with open(os.path.join(out, "update.json"), "w") as f:
    json.dump({"version": version, "files": files}, f, indent=2)
    f.write("\n")
PY
openssl pkeyutl -sign -rawin -inkey "$key" -in "$out/update.json" -out "$tmp/sig"
openssl pkey -in "$key" -pubout -out "$tmp/pub"
openssl pkeyutl -verify -rawin -pubin -inkey "$tmp/pub" -in "$out/update.json" -sigfile "$tmp/sig" >/dev/null
od -An -v -tx1 "$tmp/sig" | tr -d ' \n' > "$out/update.json.sig"
(cd "$out" && sha256sum Rimba-x86_64.AppImage Rimba-Setup-x64.exe > SHA256SUMS)
cat "$out/update.json"
echo
echo "Ready in $out. To publish it (people's \"Check for updates\" finds it at once):"
echo "  gh release create v$version $out/* --title 'Rimba $version' --notes-file <notes> --latest"
