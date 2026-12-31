# Dependencies

Every dependency and why it is here. Licenses are the crate or package licenses.

| Dependency | Version | License | Why |
|---|---|---|---|
| cef (tauri-apps/cef-rs) and CEF 156.0.35 / Chromium 156.0.8078.149 (pinned in `tools/cef.env`) | 156.7.0 (made for CEF 156.0.31; the API is the same) | MIT or Apache-2.0 (bindings); BSD-3-Clause (CEF, Chromium) | the engine; Chrome style gives Chrome's extension system |
| adblock (Brave) | 0.13.6 | MPL-2.0 | EasyList-compatible request matching |
| serde_json | 1.0.154 (lockfile) | MIT or Apache-2.0 | bridge messages, extension manifest |
| sha2 | 0.10.8 | MIT or Apache-2.0 | Chrome's extension id from the folder path; the hash of a downloaded update |
| ring | 0.17.14 | Apache-2.0 and ISC | the Ed25519 signature of the update list (`update.rs`); already in the build through rcgen |
| x11-dl | 2.21.0 | MIT | the pointer position for the hidden sidebar's edge, resize strips on the window edges, taskbar and pager flags, window moves and state changes for the overlays to follow, and real button and key presses (XInput2) so a page opens one tab per click |
| libc | 0.2.191 | MIT or Apache-2.0 | `poll(2)`: the X event thread sleeps until the server or the UI thread wakes it, instead of a timer |
| rusqlite (bundled SQLite) | 0.37 | MIT (SQLite: public domain) | local storage: tabs and the pinned sidebar (`crates/rimba-store`), numbered migrations |
| ts-rs | 11 | MIT | the interface message types are written once in Rust (`messages.rs`) and generated as TypeScript (`just types`); CI fails when `ui/src/lib/messages.ts` is stale |
| tungstenite (benchmark only) | 0.24.0 | MIT or Apache-2.0 | DevTools websocket for load times |
| svelte | 5.59.1 | MIT | interface framework |
| vite, @sveltejs/vite-plugin-svelte | 8.3.8, 7.3.1 | MIT | build the interface |
| typescript, svelte-check, @tsconfig/svelte | 6.0.3, 4.7.8, 5.0.9 | Apache-2.0, MIT, MIT | type checks |
| @lucide/svelte | 1.78.0 | ISC | icons (per the design guide) |
| @fontsource/figtree, @fontsource/instrument-serif | 5.3.0 | SIL OFL 1.1 | fonts, bundled locally (texts in `ui/src/fonts/`); no web font requests |

Used to build, not shipped: Inno Setup 6 (its own free licence), which makes the Windows installer
(`tools/windows/installer.iss`) on GitHub's Windows machine, where it is preinstalled. The installer
holds its small setup and removal programs, which that licence allows.

Not shipped, used only to test: Bitwarden (extension), Vaultwarden (a local test server),
Chrome and Firefox (benchmark).
