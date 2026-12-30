//! Bookmark import: finds Chrome and Firefox profiles at their fixed places under the home
//! folder and reads their bookmarks. It never writes there, and never reads a path the page
//! sends: the only input is which browser (`chrome` or `firefox`). `RIMBA_IMPORT_HOME` points the
//! search at another folder (the tests use fixtures).
//!
//! Only `http` and `https` addresses are kept. Chrome's `Bookmarks` is JSON read as it is;
//! Firefox's `places.sqlite` is locked while Firefox runs, so a copy (with its `-wal`) is made in
//! a temporary folder under the data folder, read, and deleted.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Browser {
    Chrome,
    Firefox,
}

impl Browser {
    pub fn id(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome",
            Browser::Firefox => "firefox",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Browser::Chrome => "Chrome",
            Browser::Firefox => "Firefox",
        }
    }
    pub fn from_id(id: &str) -> Option<Browser> {
        match id {
            "chrome" => Some(Browser::Chrome),
            "firefox" => Some(Browser::Firefox),
            _ => None,
        }
    }
    /// The name of the Box collection the bookmarks go into.
    pub fn collection(self) -> String {
        format!("Imported from {}", self.name())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub browser: Browser,
    /// The profile's folder name ("Default", "Profile 1", "abcd.default-release").
    pub profile: String,
    pub file: PathBuf,
}

/// The home folder the search starts from.
pub fn home() -> PathBuf {
    std::env::var_os("RIMBA_IMPORT_HOME")
        .map(PathBuf::from)
        .or_else(crate::app::home_dir)
        .unwrap_or_default()
}

// Windows' own places stand in the same lists: on the other system a folder is simply not there.
const CHROME_DIRS: [&str; 7] = [
    "AppData/Local/Google/Chrome/User Data",
    "AppData/Local/Chromium/User Data",
    ".config/google-chrome",
    ".config/chromium",
    ".var/app/com.google.Chrome/config/google-chrome",
    ".var/app/org.chromium.Chromium/config/chromium",
    "snap/chromium/common/chromium",
];
const FIREFOX_DIRS: [&str; 4] = [
    "AppData/Roaming/Mozilla/Firefox/Profiles",
    ".mozilla/firefox",
    ".var/app/org.mozilla.firefox/.mozilla/firefox",
    "snap/firefox/common/.mozilla/firefox",
];

/// Every profile with a bookmarks file under `home`, Chrome first, in a stable order.
pub fn find_sources(home: &Path) -> Vec<Source> {
    let mut out = Vec::new();
    for (browser, dirs, file) in [
        (Browser::Chrome, &CHROME_DIRS[..], "Bookmarks"),
        (Browser::Firefox, &FIREFOX_DIRS[..], "places.sqlite"),
    ] {
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(home.join(d)) else {
                continue;
            };
            let mut found: Vec<Source> = rd
                .flatten()
                .filter(|e| e.path().join(file).is_file())
                .map(|e| Source {
                    browser,
                    profile: e.file_name().to_string_lossy().into_owned(),
                    file: e.path().join(file),
                })
                .collect();
            found.sort_by(|a, b| a.profile.cmp(&b.profile));
            out.extend(found);
        }
    }
    out
}

/// The biggest bookmarks file read (a real one is a few megabytes at most).
const MAX_JSON: u64 = 64 * 1024 * 1024;

/// The `(address, title)` of every bookmark in Chrome's `Bookmarks` JSON, in file order.
pub fn chrome_bookmarks(json: &str) -> Result<Vec<(String, String)>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let roots = v
        .get("roots")
        .and_then(|r| r.as_object())
        .ok_or("no bookmark roots")?;
    let mut out = Vec::new();
    for root in roots.values() {
        walk(root, 0, &mut out);
    }
    Ok(out)
}

fn walk(node: &serde_json::Value, depth: usize, out: &mut Vec<(String, String)>) {
    if depth > 64 {
        return;
    }
    match node.get("type").and_then(|t| t.as_str()) {
        Some("url") => {
            let url = node.get("url").and_then(|u| u.as_str()).unwrap_or("");
            if url.starts_with("http://") || url.starts_with("https://") {
                let title = node.get("name").and_then(|n| n.as_str()).unwrap_or("");
                out.push((url.to_string(), title.to_string()));
            }
        }
        _ => {
            if let Some(kids) = node.get("children").and_then(|c| c.as_array()) {
                for k in kids {
                    walk(k, depth + 1, out);
                }
            }
        }
    }
}

/// The bookmarks of one profile, titles falling back to the host. `tmp` is a folder for the copy
/// of a Firefox database.
pub fn read(src: &Source, tmp: &Path) -> Result<Vec<(String, String)>, String> {
    let raw = match src.browser {
        Browser::Chrome => {
            let meta = std::fs::metadata(&src.file).map_err(|e| e.to_string())?;
            if meta.len() > MAX_JSON {
                return Err("the file is too large".into());
            }
            let text = std::fs::read_to_string(&src.file).map_err(|e| e.to_string())?;
            chrome_bookmarks(&text)?
        }
        Browser::Firefox => {
            std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
            let copy = tmp.join("places.sqlite");
            let result = (|| {
                std::fs::copy(&src.file, &copy).map_err(|e| e.to_string())?;
                let mut wal = src.file.as_os_str().to_owned();
                wal.push("-wal");
                if Path::new(&wal).is_file() {
                    let _ = std::fs::copy(&wal, tmp.join("places.sqlite-wal"));
                }
                rimba_store::firefox_bookmarks(&copy).map_err(|e| e.to_string())
            })();
            // The copy goes whatever happened.
            for f in ["places.sqlite", "places.sqlite-wal", "places.sqlite-shm"] {
                let _ = std::fs::remove_file(tmp.join(f));
            }
            let _ = std::fs::remove_dir(tmp);
            result?
        }
    };
    // One entry per address (a bookmark kept in two folders counts once).
    let mut seen = std::collections::HashSet::new();
    Ok(raw
        .into_iter()
        .filter(|(url, _)| seen.insert(url.clone()))
        .map(|(url, title)| {
            let title = title.trim();
            let title = if title.is_empty() {
                rimba_store::host_of(&url)
            } else {
                title.to_string()
            };
            (url, title)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = r#"{"roots":{
      "bookmark_bar":{"type":"folder","name":"Bar","children":[
        {"type":"url","name":"Alpha","url":"https://alpha.test/"},
        {"type":"folder","name":"Deep","children":[
          {"type":"url","name":"Beta","url":"http://beta.test/x?y=1"},
          {"type":"url","name":"Alpha twice","url":"https://alpha.test/"}]},
        {"type":"url","name":"Bookmarklet","url":"javascript:alert(1)"},
        {"type":"url","name":"Settings","url":"chrome://settings"},
        {"type":"url","name":"A file","url":"file:///etc/passwd"}]},
      "other":{"type":"folder","name":"Other","children":[]},
      "synced":{"type":"folder","name":"Mobile","children":[
        {"type":"url","name":"","url":"https://gamma.test/"}]}},
      "version":1}"#;

    #[test]
    fn chrome_bookmarks_skip_folders_and_other_schemes() {
        let v = chrome_bookmarks(CHROME).unwrap();
        let urls: Vec<&str> = v.iter().map(|(u, _)| u.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://alpha.test/",
                "http://beta.test/x?y=1",
                "https://alpha.test/",
                "https://gamma.test/"
            ]
        );
    }

    #[test]
    fn empty_and_damaged_chrome_files_are_errors_not_panics() {
        assert_eq!(chrome_bookmarks(r#"{"roots":{}}"#).unwrap().len(), 0);
        assert!(chrome_bookmarks("").is_err());
        assert!(chrome_bookmarks("{not json").is_err());
        assert!(chrome_bookmarks(r#"{"version":1}"#).is_err());
        // A deep nest does not overflow the stack.
        let mut deep = String::from(r#"{"roots":{"a":"#);
        for _ in 0..5000 {
            deep.push_str(r#"{"children":["#);
        }
        for _ in 0..5000 {
            deep.push_str("]}");
        }
        deep.push_str("}}");
        let _ = chrome_bookmarks(&deep);
    }

    #[test]
    fn profiles_are_found_at_the_fixed_places_only() {
        let home = std::env::temp_dir().join(format!("rimba-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for d in [
            ".config/google-chrome/Default",
            ".config/google-chrome/Profile 1",
            ".config/google-chrome/Crashpad",
            ".mozilla/firefox/abc.default",
            ".var/app/org.mozilla.firefox/.mozilla/firefox/def.default",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join(".config/google-chrome/Default/Bookmarks"), CHROME).unwrap();
        std::fs::write(home.join(".config/google-chrome/Profile 1/Bookmarks"), "{}").unwrap();
        std::fs::write(home.join(".mozilla/firefox/abc.default/places.sqlite"), "").unwrap();
        std::fs::write(
            home.join(".var/app/org.mozilla.firefox/.mozilla/firefox/def.default/places.sqlite"),
            "",
        )
        .unwrap();
        let found: Vec<(Browser, String)> = find_sources(&home)
            .into_iter()
            .map(|s| (s.browser, s.profile))
            .collect();
        assert_eq!(
            found,
            [
                (Browser::Chrome, "Default".to_string()),
                (Browser::Chrome, "Profile 1".to_string()),
                (Browser::Firefox, "abc.default".to_string()),
                (Browser::Firefox, "def.default".to_string()),
            ]
        );
        // Windows' places.
        let win = home.join("win");
        for (dir, file) in [
            ("AppData/Local/Google/Chrome/User Data/Default", "Bookmarks"),
            (
                "AppData/Roaming/Mozilla/Firefox/Profiles/xyz.default-release",
                "places.sqlite",
            ),
        ] {
            std::fs::create_dir_all(win.join(dir)).unwrap();
            std::fs::write(win.join(dir).join(file), CHROME).unwrap();
        }
        let found: Vec<String> = find_sources(&win).into_iter().map(|s| s.profile).collect();
        assert_eq!(found, ["Default", "xyz.default-release"]);
        // A missing home finds nothing.
        assert!(find_sources(&home.join("nowhere")).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn titles_fall_back_to_the_host() {
        let dir = std::env::temp_dir().join(format!("rimba-import-r-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Bookmarks"), CHROME).unwrap();
        let src = Source {
            browser: Browser::Chrome,
            profile: "Default".into(),
            file: dir.join("Bookmarks"),
        };
        let v = read(&src, &dir.join("tmp")).unwrap();
        // alpha.test is in the file twice: one entry.
        assert_eq!(v.len(), 3);
        assert_eq!(
            v.last().unwrap(),
            &("https://gamma.test/".to_string(), "gamma.test".to_string())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
