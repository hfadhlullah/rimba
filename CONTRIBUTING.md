# Contributing to Rimba

Thank you for helping. Found a bug or have an idea? [Open an issue](https://github.com/hfadhlullah/rimba/issues/new).
Want to change the code? For anything bigger than a small fix, open an issue first so we can agree on it.

## Build and run

You need Linux with [toolbox](https://containertoolbx.org). Everything builds inside a Fedora toolbox, so your
own system stays clean.

```sh
tools/toolbox-setup.sh                      # once: creates the rimba-dev toolbox
toolbox run -c rimba-dev just setup         # once: gets Chromium (CEF) and the JS packages
toolbox run -c rimba-dev just run           # build and start
toolbox run -c rimba-dev just check         # format, lints, tests, interface check
```

### Windows

GitHub's `windows` workflow builds and tests Rimba for Windows on each push to `main` and keeps the folder as
`Rimba-windows-x64`, and the installer as `Rimba-Setup-x64`. The Windows side of the window code is in `crates/rimba/src/windows/`.

```sh
tools\windows\build.ps1                      # on Windows, with MSVC, Rust, Node and Python (see the workflow)
toolbox run -c rimba-dev just check-windows  # from Linux: type check and lints only
```

`build.ps1 -Installer` also makes the installer (Inno Setup 6). `tools/windows/checks.json` lists the interface checks
the workflow runs; started by hand it takes the names of a few (`-f checks="w08-icon.mjs"`).

### One file for any Linux

```sh
toolbox run -c rimba-dev just appimage       # target/dist/Rimba-x86_64.AppImage
tools/appimage/check.sh fedora               # tests it in a clean container: fedora, arch, ubuntu24, ubuntu22, debian12
```

It needs `squashfs-tools zstd desktop-file-utils` in the toolbox, and runs on x86-64 systems with glibc 2.35 or newer.

### A release

"Check for updates" in Settings, About reads `update.json` and `update.json.sig` of the newest GitHub release, and takes
only what is signed with the key whose public half is in `crates/rimba/src/update.rs`.

```sh
tools/release.sh target/dist/Rimba-x86_64.AppImage Rimba-Setup-x64.exe   # checks both, writes and signs the list
toolbox run -c rimba-dev just build-update-test                          # an older Rimba, for g111-update.mjs only
```

Raise the version in `Cargo.toml` first. The private key stays outside the repository.

## Send a change

1. Fork the repository and make a branch.
2. Make your change. The look follows [the design guide](docs/design/DESIGN.md).
3. Run `just check`. For a change you can see, also run the checks in `tools/e2e` that cover it:
   `toolbox run -c rimba-dev tools/e2e/run.sh g10-tabs.mjs`. They use a screen of their own and stay under a memory limit.
4. Open a pull request that says what changes for the person using Rimba, with a picture if it shows.

A new dependency needs a line in [docs/dependencies.md](docs/dependencies.md) that says why it is here.

## Layout

| Path | What |
|---|---|
| `crates/rimba` | the app: tab windows, overlay windows (sidebar, drop zone, command bar, toast, Save hint, Box, Settings), `rimba://` scheme, bridge, drop zone, saving into the Box, extensions |
| `crates/rimba-store` | SQLite storage (tabs, interface state, favorites, history with a full-text index, the Box's items and collections, settings) |
| `crates/rimba-adblock` | network ad blocking on Brave's adblock engine, with tests |
| `crates/rimba-bench` | the benchmark harness |
| `ui/` | Svelte interface (sidebar with the Shelf, drop zone, command bar, toast, Save hint, Box, Settings), built to `ui/dist` and served from `rimba://ui/` |
| `docs/design/` | the approved design guide and tokens |
| `tools/` | toolbox setup, bundling, filter lists, scripted checks (`tools/e2e`) |
| `bench/` | sites, results, how the numbers are measured |

Extensions: [tools/extensions/README.md](tools/extensions/README.md). Benchmark: [bench/README.md](bench/README.md).
