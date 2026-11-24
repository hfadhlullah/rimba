# Extensions

Rimba loads every unpacked extension found in `~/.local/share/rimba/extensions/<name>/`
(a folder with a `manifest.json`) at start, through Chrome's `--load-extension`.

Bitwarden, Manifest V3:

```sh
gh release download browser-v2026.11.0 -R bitwarden/clients -p "bit-dist-chrome-*.zip"
mkdir -p ~/.local/share/rimba/extensions/bitwarden
unzip bit-dist-chrome-2026.11.0.zip -d ~/.local/share/rimba/extensions/bitwarden
```

The sidebar's puzzle button opens the extension's popup page in its own small window (Rimba
has no toolbar to anchor a popup to). Bitwarden's inline autofill menu works in pages
without the popup.
