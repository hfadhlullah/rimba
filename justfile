# Rimba developer commands. Run inside the toolbox: `toolbox run -c rimba-dev just <recipe>`
# (or `toolbox enter rimba-dev` once and run `just <recipe>` there).

cef_version := "156.7.0+156.0.31"
cef_dir := justfile_directory() / "third_party/cef"

# Fetch the matching CEF binary into third_party/cef (ignored by git) and install JS deps.
setup:
    cargo install export-cef-dir --version "{{cef_version}}" --locked
    export-cef-dir --force "{{cef_dir}}"
    pnpm -C ui install --frozen-lockfile

# Build the Svelte interface to ui/dist.
ui:
    pnpm -C ui build

# Build the Rimba binary and assemble target/bundle (CEF files hard-linked next to it).
build profile="debug": ui
    #!/usr/bin/env bash
    set -euo pipefail
    export CEF_PATH="{{cef_dir}}"
    flag=""; [ "{{profile}}" = "release" ] && flag="--release"
    cargo build $flag -p rimba
    rm -rf target/bundle && mkdir -p target/bundle
    cp -al "{{cef_dir}}"/. target/bundle/
    cp -f target/{{profile}}/rimba target/bundle/rimba
    cp -r ui/dist target/bundle/ui
    # Ad blocking works out of the box: EasyList and EasyPrivacy ship with the bundle (fetched
    # once into third_party/filters, refreshed when older than a week). Rimba prefers newer
    # copies in ~/.local/share/rimba/filters when there are any.
    mkdir -p third_party/filters
    for l in easylist easyprivacy; do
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

# Run Rimba (X11 through XWayland). Extra args go to the app, e.g. `just run https://example.com`.
run *args: build
    cd target/bundle && ./rimba --ozone-platform=x11 {{args}}

# Benchmark Rimba against Chrome and Firefox (see bench/README.md).
bench *args:
    cargo run --release -p rimba-bench -- {{args}}

# Regenerate ui/src/lib/messages.ts from crates/rimba/src/messages.rs (CI fails when it is stale).
types:
    UPDATE_TYPES=1 CEF_PATH="{{cef_dir}}" cargo test -p rimba types_are_current

# Everything CI runs.
check:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    pnpm -C ui check
    pnpm -C ui build
