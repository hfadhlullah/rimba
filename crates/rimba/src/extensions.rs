//! Unpacked extensions (Bitwarden) from `~/.local/share/rimba/extensions/`.

/// Comma-separated extension directories for `--load-extension`, if any exist.
pub fn load_extension_arg() -> Option<String> {
    let dir = crate::app::data_dir().join("extensions");
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().join("manifest.json").exists())
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect();
    found.sort();
    (!found.is_empty()).then(|| found.join(","))
}

/// Open the extension's action popup. Filled in during the Bitwarden step.
pub fn open_popup() {
    eprintln!("[ext] popup requested");
}
