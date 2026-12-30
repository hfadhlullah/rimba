//! Settings (`migrations/0005_settings.sql`): typed values with a fixed set of keys, the sites
//! where ad blocking is off, and the bookmark import into the Box.

use super::{Error, Store, classify};
use rusqlite::params;

/// Search engine ids (the names and address templates are in the app).
pub const ENGINES: [&str; 4] = ["duckduckgo", "google", "brave", "startpage"];

/// Every setting key.
pub const KEYS: [&str; 17] = [
    "theme",
    "search",
    "adblock",
    "fav_in_bar",
    "sleep_min",
    "reveal",
    "start_pinned",
    "shelf_count",
    "throw_to",
    "list_easylist",
    "list_easyprivacy",
    "list_fanboy",
    "cosmetic",
    "predict",
    "palette",
    "switcher",
    "vault_storage",
];

/// Is `value` allowed for `key`?
pub fn valid(key: &str, value: &str) -> bool {
    match key {
        "theme" => matches!(value, "system" | "light" | "dark"),
        // The colour: Rimba's green, or monochrome (each in light and dark).
        "palette" => matches!(value, "green" | "mono"),
        "switcher" => matches!(value, "preview" | "simple"),
        // Where Rimba Vault keeps the vault: Bitwarden's cloud, or the server Rimba runs here.
        "vault_storage" => matches!(value, "cloud" | "local"),
        "search" => ENGINES.contains(&value),
        "adblock" | "fav_in_bar" => matches!(value, "0" | "1"),
        // Minutes in the background before a tab sleeps; 0 is never.
        "sleep_min" => matches!(value, "0" | "5" | "15" | "30" | "60"),
        // How long the pointer rests at the left edge before the sidebar opens.
        "reveal" => matches!(value, "instant" | "short" | "relaxed"),
        // Open with the sidebar pinned, instead of how it was left.
        "start_pinned" => matches!(value, "0" | "1"),
        // How many saves the Shelf shows.
        "shelf_count" => matches!(value, "6" | "9"),
        // The collection new saves go to (0 is Unsorted; a collection that is gone reads as 0).
        "throw_to" => {
            !value.is_empty() && value.len() <= 9 && value.bytes().all(|b| b.is_ascii_digit())
        }
        // The built-in filter lists, each on or off.
        "list_easylist" | "list_easyprivacy" | "list_fanboy" => matches!(value, "0" | "1"),
        // Hide ad boxes (cosmetic filtering) and open likely sites early (command bar), each on
        // or off (run 2026-12-03-feel-faster).
        "cosmetic" | "predict" => matches!(value, "0" | "1"),
        _ => false,
    }
}

/// The value of a key that was never set.
pub fn default_of(key: &str) -> &'static str {
    match key {
        "theme" => "system",
        "palette" => "green",
        "switcher" => "preview",
        "vault_storage" => "cloud",
        "search" => "duckduckgo",
        "sleep_min" => "15",
        "reveal" => "instant",
        "start_pinned" | "throw_to" => "0",
        "shelf_count" => "6",
        _ => "1",
    }
}

/// A site for the allow list: lowercase letters, digits, dots and hyphens only (no scheme, path,
/// port or space), at most 253 characters. None for anything else.
pub fn clean_host(host: &str) -> Option<String> {
    let h = host.trim().to_ascii_lowercase();
    // Page hosts are matched without "www." (see host_of), so store it the same way.
    let h = h.strip_prefix("www.").map(str::to_string).unwrap_or(h);
    let ok = !h.is_empty()
        && h.len() <= 253
        && !h.starts_with(['.', '-'])
        && !h.ends_with(['.', '-'])
        && !h.contains("..")
        && h.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-');
    ok.then_some(h)
}

/// What an import did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    pub collection: i64,
    pub added: usize,
    pub skipped: usize,
}

impl Store {
    /// Every setting, defaults filled in: `(key, value)` for every key in `KEYS`.
    pub fn settings_all(&self) -> Result<Vec<(String, String)>, Error> {
        let mut out = Vec::new();
        for key in KEYS {
            let v: Option<String> =
                match self
                    .conn
                    .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                        r.get(0)
                    }) {
                    Ok(v) => Some(v),
                    Err(rusqlite::Error::QueryReturnedNoRows) => None,
                    Err(e) => return Err(classify(e)),
                };
            // A stored value that is no longer allowed reads as the default.
            let v = v.filter(|v| valid(key, v));
            out.push((
                key.to_string(),
                v.unwrap_or_else(|| default_of(key).to_string()),
            ));
        }
        Ok(out)
    }

    /// Set one setting. An unknown key or a value that is not allowed is refused.
    pub fn setting_set(&self, key: &str, value: &str) -> Result<(), Error> {
        if !valid(key, value) {
            return Err(Error::Other(format!(
                "{value:?} is not allowed for {key:?}"
            )));
        }
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Sites where blocking is off, in alphabetical order.
    pub fn allow_list(&self) -> Result<Vec<String>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT host FROM adblock_allow ORDER BY host")
            .map_err(classify)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// Add a site (lowercased). Returns the stored host; a host that is not plain is refused.
    pub fn allow_add(&self, host: &str) -> Result<String, Error> {
        let h = clean_host(host).ok_or_else(|| Error::Other(format!("{host:?} is not a site")))?;
        self.conn
            .execute(
                "INSERT OR IGNORE INTO adblock_allow (host) VALUES (?1)",
                [&h],
            )
            .map_err(classify)?;
        Ok(h)
    }

    pub fn allow_remove(&self, host: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "DELETE FROM adblock_allow WHERE host = ?1",
                [host.trim().to_ascii_lowercase()],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Put `links` (address, title) into the collection called `name` as `link` items, in one
    /// transaction. The collection is created the first time and found by name after that; an
    /// address already in it, or twice in `links`, is skipped.
    pub fn import_links(
        &self,
        name: &str,
        links: &[(String, String)],
        now_ms: i64,
    ) -> Result<Imported, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let existing: Option<i64> = match tx.query_row(
            "SELECT id FROM collections WHERE name = ?1 ORDER BY position LIMIT 1",
            [name],
            |r| r.get(0),
        ) {
            Ok(id) => Some(id),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => return Err(classify(e)),
        };
        let collection = match existing {
            Some(id) => id,
            None => {
                let count: i64 = tx
                    .query_row("SELECT COUNT(*) FROM collections", [], |r| r.get(0))
                    .map_err(classify)?;
                tx.execute(
                    "INSERT INTO collections (name, position) VALUES (?1, ?2)",
                    params![name, count],
                )
                .map_err(classify)?;
                tx.last_insert_rowid()
            }
        };
        let mut seen: std::collections::HashSet<String> = {
            let mut stmt = tx
                .prepare("SELECT url FROM box_items WHERE collection_id = ?1")
                .map_err(classify)?;
            let rows = stmt
                .query_map([collection], |r| r.get(0))
                .map_err(classify)?;
            rows.collect::<Result<_, _>>().map_err(classify)?
        };
        let (mut added, mut skipped) = (0, 0);
        {
            let mut ins = tx
                .prepare(
                    "INSERT INTO box_items (kind, title, url, source_host, collection_id, added_ms) \
                     VALUES ('link', ?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(classify)?;
            for (url, title) in links {
                if !seen.insert(url.clone()) {
                    skipped += 1;
                    continue;
                }
                ins.execute(params![title, url, crate::host_of(url), collection, now_ms])
                    .map_err(classify)?;
                added += 1;
            }
        }
        tx.commit().map_err(classify)?;
        Ok(Imported {
            collection,
            added,
            skipped,
        })
    }
}

/// The `(address, title)` of every bookmark in a Firefox `places.sqlite` (a copy: the live file
/// is locked while Firefox runs). Only `http` and `https` addresses; an empty title is left empty.
pub fn firefox_bookmarks(path: &std::path::Path) -> Result<Vec<(String, String)>, Error> {
    use rusqlite::{Connection, OpenFlags};
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(classify)?;
    let mut stmt = conn
        .prepare(
            "SELECT p.url, COALESCE(NULLIF(b.title, ''), p.title, '') \
             FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk \
             WHERE b.type = 1 ORDER BY b.id",
        )
        .map_err(classify)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(classify)?;
    let mut out = Vec::new();
    for row in rows {
        let (url, title) = row.map_err(classify)?;
        if url.starts_with("http://") || url.starts_with("https://") {
            out.push((url, title));
        }
    }
    Ok(out)
}
