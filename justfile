# Rimba developer commands. Run inside the toolbox: `toolbox run -c rimba-dev just <recipe>`
# (or `toolbox enter rimba-dev` once and run `just <recipe>` there).

cef_dir := justfile_directory() / "third_party/cef"

# Fetch the CEF binary pinned in tools/cef.env into third_party/cef (ignored by git; one that is
# there is only checked, never replaced) and install JS deps.
setup:
    if [ -e "{{cef_dir}}" ]; then python3 -I tools/cef.py check "{{cef_dir}}"; else python3 -I tools/cef.py fetch "{{cef_dir}}"; fi
    pnpm -C ui install --frozen-lockfile

# Build the Svelte interface to ui/dist.
ui:
    pnpm -C ui build

# Build the Rimba binary and assemble target/bundle (CEF files hard-linked next to it).
build profile="debug": ui
    #!/usr/bin/env bash
    set -euo pipefail
    export CEF_PATH="{{cef_dir}}"
    python3 -I tools/cef.py check "{{cef_dir}}"
    flag=""; [ "{{profile}}" = "release" ] && flag="--release"
    cargo build $flag -p rimba
    python3 -I tools/cef.py check "{{cef_dir}}"
    rm -rf target/bundle && mkdir -p target/bundle
    cp -al "{{cef_dir}}"/. target/bundle/
    cp -f target/{{profile}}/rimba target/bundle/rimba
    cp -r ui/dist target/bundle/ui
    # Ad blocking works out of the box: EasyList, EasyPrivacy and Fanboy's Annoyance list ship with the bundle (fetched
    # once into third_party/filters, refreshed when older than a week). Rimba prefers newer
    # copies in ~/.local/share/rimba/filters when there are any.
    mkdir -p third_party/filters
    for l in easylist easyprivacy fanboy-annoyance; do
      f="third_party/filters/$l.txt"
      if [ ! -s "$f" ] || [ -n "$(find "$f" -mtime +7)" ]; then
        curl -fsSL --max-time 60 "https://easylist.to/easylist/$l.txt" -o "$f.new" && mv "$f.new" "$f" || rm -f "$f.new"
      fi
    done
    if ls third_party/filters/*.txt >/dev/null 2>&1; then
      mkdir -p target/bundle/filters && cp third_party/filters/*.txt target/bundle/filters/
    else
      echo "warning: no filter lists (offline?): ad blocking is off in this bundle" >&2
    fi
    # Rimba Vault: Bitwarden's open-source (GPL-3, "oss") browser extension, pinned and checked,
    # fetched once into third_party/bitwarden. The bundle copy gets a fixed public key so its
    # id (and the vault data Chromium keeps under it) is the same in every install.
    # The versions are in tools/vault.env (the Windows build reads them too).
    . tools/vault.env
    bw_ver=$BW_VER bw_zip_sha=$BW_ZIP_SHA bw_lic_sha=$BW_LIC_SHA
    bw=third_party/bitwarden/$bw_ver
    bw_url="https://github.com/bitwarden/clients/releases/download/browser-v$bw_ver/oss-dist-chrome-$bw_ver.zip"
    bw_lic_url="https://raw.githubusercontent.com/bitwarden/clients/browser-v$bw_ver/LICENSE_GPL.txt"
    mkdir -p "$bw"
    [ -s "$bw/dist.zip" ] || { curl -fsSL --max-time 300 "$bw_url" -o "$bw/dist.zip.new" && mv "$bw/dist.zip.new" "$bw/dist.zip"; } || rm -f "$bw/dist.zip.new"
    [ -s "$bw/LICENSE_GPL.txt" ] || { curl -fsSL --max-time 60 "$bw_lic_url" -o "$bw/lic.new" && mv "$bw/lic.new" "$bw/LICENSE_GPL.txt"; } || rm -f "$bw/lic.new"
    if echo "$bw_zip_sha  $bw/dist.zip" | sha256sum -c --quiet - 2>/dev/null \
       && echo "$bw_lic_sha  $bw/LICENSE_GPL.txt" | sha256sum -c --quiet - 2>/dev/null; then
      ext=target/bundle/extensions/rimba-vault
      mkdir -p "$ext" && unzip -q -o "$bw/dist.zip" -d "$ext"
      python3 -I -c 'import json,sys; p=sys.argv[1]; m=json.load(open(p)); m["key"]=open(sys.argv[2]).read().strip(); json.dump(m,open(p,"w"),indent=2)' "$ext/manifest.json" assets/extensions/rimba-vault.pubkey
      cp "$bw/LICENSE_GPL.txt" "$ext/LICENSE_GPL.txt"
      printf '%s\n' "Rimba Vault is Bitwarden's browser extension $bw_ver, unmodified except for the" \
        "\"key\" in manifest.json (a fixed extension id). Bitwarden is a trademark of Bitwarden Inc." \
        "Licence: GPL-3.0, see LICENSE_GPL.txt. Source: https://github.com/bitwarden/clients/tree/browser-v$bw_ver" \
        "(and $bw_url)." > "$ext/NOTICE-RIMBA.txt"
    else
      echo "warning: Bitwarden $bw_ver missing or its checksum is wrong: Rimba Vault is not in this bundle" >&2
      rm -f "$bw/dist.zip" "$bw/LICENSE_GPL.txt"
    fi
    # Rimba Vault Local: Vaultwarden (AGPL-3.0), built once from its pinned source into
    # third_party/vaultwarden (several minutes the first time), shipped next to Rimba.
    vw_ver=$VW_VER vw_rev=$VW_REV
    vw=third_party/vaultwarden/$vw_ver
    if [ ! -x "$vw/bin/vaultwarden" ]; then
      cargo install --git https://github.com/dani-garcia/vaultwarden --rev "$vw_rev" --features sqlite --locked --root "$vw" \
        || echo "warning: Vaultwarden did not build: Rimba Vault Local is not in this bundle" >&2
    fi
    if [ -x "$vw/bin/vaultwarden" ]; then
      mkdir -p target/bundle/vaultwarden && cp -f "$vw/bin/vaultwarden" target/bundle/vaultwarden/vaultwarden
      [ -s "$vw/LICENSE.txt" ] || curl -fsSL --max-time 60 "https://raw.githubusercontent.com/dani-garcia/vaultwarden/$vw_rev/LICENSE.txt" -o "$vw/LICENSE.txt" || true
      if [ -s "$vw/LICENSE.txt" ]; then
        cp -f "$vw/LICENSE.txt" target/bundle/vaultwarden/LICENSE.txt
      else
        echo "warning: Vaultwarden's licence could not be fetched: this bundle must not be shared until it has LICENSE.txt" >&2
      fi
      printf '%s\n' "Vaultwarden $vw_ver (AGPL-3.0, see LICENSE.txt), unmodified, built with --features sqlite." \
        "Source: https://github.com/dani-garcia/vaultwarden/tree/$vw_rev" \
        "Rimba runs it for Rimba Vault's Local storage, on 127.0.0.1 only." > target/bundle/vaultwarden/NOTICE-RIMBA.txt
    fi
    echo "bundle ready: target/bundle/rimba"

# Install a release build for daily use in ~/.local/opt/rimba-dev and add Rimba to the app
# launcher. Re-run at the end of each phase; your data in ~/.local/share/rimba is kept. The
# Flatpak install replaces this in phase 8.
install-dev: (build "release")
    #!/usr/bin/env bash
    set -euo pipefail
    dest="$HOME/.local/opt/rimba-dev"
    mkdir -p "$HOME/.local/opt" "$HOME/.local/share/applications"
    rm -rf "$dest.new" && cp -a target/bundle "$dest.new"
    if [ -d "$dest" ]; then mv "$dest" "$dest.old"; fi
    mv "$dest.new" "$dest" && rm -rf "$dest.old"
    printf '%s\n' \
      '[Desktop Entry]' 'Type=Application' 'Name=Rimba (dev)' \
      'GenericName=Web Browser' 'Comment=Rimba development build' \
      "Exec=$dest/rimba --ozone-platform=x11 %U" "Path=$dest" \
      "Icon=$HOME/.local/share/icons/hicolor/256x256/apps/rimba-dev.png" 'StartupWMClass=Rimba' 'Terminal=false' 'StartupNotify=true' \
      'Categories=Network;WebBrowser;' \
      'MimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;' \
      > "$HOME/.local/share/applications/rimba-dev.desktop"
    # Rimba's icon, every size, as rimba-dev (the Flatpak will ship it as its app id).
    for f in assets/icons/hicolor/*/apps/rimba.*; do
      d="$HOME/.local/share/icons/hicolor/$(basename "$(dirname "$(dirname "$f")")")/apps"
      mkdir -p "$d" && cp "$f" "$d/rimba-dev.${f##*.}"
    done
    # The entry names the file itself: launchers that do not search ~/.local/share/icons
    # (Vicinae) show it too.
    update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
    echo "installed: $dest (launcher: Rimba (dev))"

# Pack a release build as one file for any Linux: target/dist/Rimba-x86_64.AppImage
# (README, "One file for any Linux").
appimage: (build "release")
    tools/appimage/build.sh

# The bundle as an older Rimba that takes its updates from tools/e2e/g111-update.mjs, for that check
# only: target/bundle-update-test beside target/bundle (build that first, with the same profile).
build-update-test profile="debug":
    #!/usr/bin/env bash
    set -euo pipefail
    export CEF_PATH="{{cef_dir}}"
    eval "$(sed 's/^/export /' tools/e2e/update-test.env)"
    flag=""; [ "{{profile}}" = "release" ] && flag="--release"
    cp -f target/bundle/rimba target/rimba-real
    cargo build $flag -p rimba --features update-test
    rm -rf target/bundle-update-test && cp -al target/bundle target/bundle-update-test
    rm target/bundle-update-test/rimba && cp target/{{profile}}/rimba target/bundle-update-test/rimba
    # What `just build` made stays the one in target/<profile>.
    mv -f target/rimba-real target/{{profile}}/rimba

# Run Rimba (X11 through XWayland). Extra args go to the app, e.g. `just run https://example.com`.
run *args: build
    cd target/bundle && ./rimba --ozone-platform=x11 {{args}}

# Benchmark Rimba against Chrome and Firefox (see bench/README.md).
bench *args:
    cargo run --release -p rimba-bench -- {{args}}

# Regenerate ui/src/lib/messages.ts from crates/rimba/src/messages.rs (CI fails when it is stale).
types:
    UPDATE_TYPES=1 CEF_PATH="{{cef_dir}}" cargo test -p rimba types_are_current

# Type check the Windows port from Linux (no Microsoft SDK, nothing linked or run).
check-windows:
    tools/windows/check.sh clippy

# Everything CI runs.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    pnpm -C ui check
    pnpm -C ui build
