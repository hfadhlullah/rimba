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
    echo "bundle ready: target/bundle/rimba"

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
