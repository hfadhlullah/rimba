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

The Windows version and the Linux AppImage are built on their own branches, `feat/windows` and `feat/appimage`.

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
