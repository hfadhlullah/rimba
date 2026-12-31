#!/usr/bin/env bash
# Pack a finished release bundle (`just build release`) as one file:
# target/dist/Rimba-x86_64.AppImage. Run inside the rimba-dev toolbox, or `just appimage`.
#   BUNDLE=<dir>   the bundle to pack (default target/bundle; it is only read)
#   OUT=<file>     the file to make (default target/dist/Rimba-x86_64.AppImage)
#   JOBS=<n>       compression threads (default 6)
set -euo pipefail
cd "$(dirname "$0")/../.."
here=tools/appimage
bundle="${BUNDLE:-target/bundle}"
work=target/appimage
dl=$work/downloads
appdir=$work/Rimba.AppDir
app=$appdir/usr/lib/rimba
out="${OUT:-target/dist/Rimba-x86_64.AppImage}"

for t in curl ar tar zstd xz strip sha256sum desktop-file-validate; do
  command -v $t >/dev/null || { echo "missing: $t (sudo dnf install binutils zstd desktop-file-utils)" >&2; exit 1; }
done
[ -x "$bundle/rimba" ] || { echo "no bundle in $bundle: run just build release" >&2; exit 1; }
[ -x "$bundle/vaultwarden/vaultwarden" ] && [ -s "$bundle/vaultwarden/LICENSE.txt" ] && [ -s "$bundle/vaultwarden/NOTICE-RIMBA.txt" ] \
  && [ -s "$bundle/extensions/rimba-vault/LICENSE_GPL.txt" ] && [ -s "$bundle/extensions/rimba-vault/NOTICE-RIMBA.txt" ] \
  && [ -s "$bundle/CREDITS.html" ] && ls "$bundle"/filters/*.txt >/dev/null \
  || { echo "the bundle is incomplete (vault, filter lists or a licence is missing)" >&2; exit 1; }

# fetch <sha256> <url> <file>: once, and checked every time.
fetch() {
  [ -s "$3" ] || { curl -fsSL --retry 3 --max-time 300 "$2" -o "$3.new" && mv "$3.new" "$3"; }
  echo "$1  $3" | sha256sum -c --quiet - || { rm -f "$3"; echo "wrong checksum: $2" >&2; exit 1; }
}
mkdir -p "$dl/debs" target/dist
gh=https://github.com/AppImage
fetch ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
  $gh/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage "$dl/appimagetool-1.9.1"
fetch 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
  $gh/type2-runtime/releases/download/20251108/runtime-x86_64 "$dl/runtime-20251108"
chmod +x "$dl/appimagetool-1.9.1"

# --- the application: the bundle without what only builds CEF programs, and without
# chrome-sandbox (it must be setuid root, which nothing in an AppImage can be).
rm -rf "$appdir" && mkdir -p "$app"
tar -C "$bundle" --exclude=./include --exclude=./libcef_dll --exclude=./cmake --exclude=./CMakeLists.txt \
  --exclude=./archive.json --exclude=./chrome-sandbox --exclude='./extensions/*.map' -cf - . | tar -C "$app" -xf -
python3 -I tools/cef.py check "$app" --built
strip --strip-unneeded "$app/libcef.so" "$app/libvk_swiftshader.so" "$app/libvulkan.so.1" "$app/rimba"
printf '%s\n' "" "In the AppImage the source maps (*.map) are left out." >> "$app/extensions/rimba-vault/NOTICE-RIMBA.txt"
mv "$app/vaultwarden/vaultwarden" "$app/vaultwarden/vaultwarden.bin"
install -m755 $here/vaultwarden.sh "$app/vaultwarden/vaultwarden"
# The compiler writes the builder's home directory into error messages. It is replaced by a neutral
# name of the same length, so nothing in the programs moves.
printf '%s\n' "" "In the AppImage the builder's home directory in its error messages is replaced." >> "$app/vaultwarden/NOTICE-RIMBA.txt"
for home in "$(readlink -f "$HOME")" "$HOME"; do
  [ ${#home} -ge 6 ] || continue
  H="$home" perl -0777 -pi -e 'BEGIN { $h = $ENV{H}; $n = "/build" . "_" x (length($h) - 6) } s/\Q$h\E(?=\/)/$n/g' "$app/rimba" "$app/vaultwarden/vaultwarden.bin"
  if grep -rlF "$home/" "$appdir"; then echo "the builder's home directory is still in the files above" >&2; exit 1; fi
done
install -m644 $here/libs.sh "$app/libs.sh"

# --- libraries for systems that lack them, one directory per package.
base=$(sed -n 's/^# base //p' $here/fallback-libs.txt)
licences=$appdir/usr/share/licenses/rimba
mkdir -p "$licences"
while read -r sum path; do
  case $sum in ''|'#'*) continue ;; esac
  deb=$dl/debs/$(basename "$path"); pkg=$(basename "$path"); pkg=${pkg%%_*}
  fetch "$sum" "$base$path" "$deb"
  tmp=$(mktemp -d "$work/deb-XXXXXX")
  data=$(ar t "$deb" | grep '^data\.tar')  # .zst or .xz
  ar p "$deb" "$data" > "$tmp/$data" && tar -C "$tmp" -xf "$tmp/$data"
  mkdir -p "$app/fallback/$pkg"
  # NSS keeps its modules in nss/, some of them links to each other: all go in the one directory.
  for so in "$tmp"/{usr/,}lib/x86_64-linux-gnu/{,nss/}lib*.so*; do
    [ -e "$so" ] && cp -L "$so" "$app/fallback/$pkg/$(basename "$so")"
  done
  mkdir -p "$licences/$pkg" && cp -L "$tmp/usr/share/doc/$pkg/copyright" "$licences/$pkg/copyright"
  rm -rf "$tmp"
done < $here/fallback-libs.txt

# --- licences that are not in the bundle: CEF's own (it heads each of its headers) and the fonts'.
sed -n '/^\/\/ Copyright/,/^\/\/ ----*$/p' "$bundle/include/cef_app.h" | sed '$d; s|^// \{0,1\}||' > "$licences/CEF-LICENSE.txt"
grep -q 'Redistribution and use' "$licences/CEF-LICENSE.txt" || { echo "CEF's licence was not found" >&2; exit 1; }
find ui/src/fonts -iname '*OFL*' -o -iname '*licen*' -type f | while read -r f; do cp "$f" "$licences/"; done

# --- desktop entry and icons.
install -Dm644 $here/Rimba.desktop "$appdir/usr/share/applications/Rimba.desktop"
desktop-file-validate "$appdir/usr/share/applications/Rimba.desktop"
cp $here/Rimba.desktop "$appdir/"
mkdir -p "$appdir/usr/share/icons" && cp -r assets/icons/hicolor "$appdir/usr/share/icons/"
cp assets/icons/hicolor/256x256/apps/rimba.png "$appdir/rimba.png"
ln -sf rimba.png "$appdir/.DirIcon"
install -m755 $here/AppRun "$appdir/AppRun"

chmod -R u+rwX,go+rX,go-w "$appdir"
rm -f "$out"
ARCH=x86_64 nice -n 15 "$dl/appimagetool-1.9.1" --appimage-extract-and-run --no-appstream \
  --runtime-file "$dl/runtime-20251108" --comp zstd \
  --mksquashfs-opt -processors --mksquashfs-opt "${JOBS:-6}" \
  --mksquashfs-opt -Xcompression-level --mksquashfs-opt 19 "$appdir" "$out"
ls -l "$out"
(cd "$(dirname "$out")" && f=$(basename "$out") && sha256sum "$f" | tee "$f.sha256")
