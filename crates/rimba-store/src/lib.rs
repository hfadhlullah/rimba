//! Rimba's local storage: a SQLite database in the data directory (tabs, interface state and
//! the history of visited pages, see `history.rs`, the favorites, see `favorites.rs`, and the
//! Box with its collections, see `box_items.rs`, and the settings, see `settings.rs`).
//!
//! Numbered migrations live in `migrations/` and run in order; `PRAGMA user_version` is the
//! schema version. A database written by a newer Rimba is never touched (`Error::Newer`), and a
//! file that is not a database is moved aside (`Store::open_or_recover`), not deleted.

mod box_items;
mod favorites;
mod history;
mod settings;

pub use box_items::{BoxCounts, BoxItem, CollectionRow, Shelf};
pub use favorites::FavoriteRow;
pub use history::{History, HistoryHit, host_of, recordable};
pub use settings::{
    ENGINES, Imported, clean_host, default_of, firefox_bookmarks, valid as setting_valid,
};

use rusqlite::{Connection, OpenFlags, params};
use std::path::{Path, PathBuf};

/// Migrations in order; index + 1 is the schema version each one produces.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_tabs.sql"),
    include_str!("../migrations/0002_history.sql"),
    include_str!("../migrations/0003_favorites.sql"),
    include_str!("../migrations/0004_box.sql"),
    include_str!("../migrations/0005_settings.sql"),
];

/// The schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

#[derive(Debug)]
pub enum Error {
    /// The database was written by a newer Rimba: do not open it for writing.
    Newer {
        found: i64,
        supported: i64,
    },
    /// The file is not a usable database (not a database at all, a damaged page, or rows whose
    /// values cannot be decoded). Only this kind of error lets the file be moved aside.
    Corrupt(String),
    /// A failure that may pass by itself (the file is busy or locked, an I/O error, a full
    /// disk): the file is not moved, the caller retries or runs without a store.
    Transient(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Newer { found, supported } => write!(
                f,
                "the database has schema version {found}, this Rimba understands up to {supported}"
            ),
            Error::Corrupt(why) => write!(f, "the database is damaged: {why}"),
            Error::Transient(why) => write!(f, "the database is not available right now: {why}"),
            Error::Other(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

fn classify(e: rusqlite::Error) -> Error {
    use rusqlite::Error as E;
    use rusqlite::ErrorCode::*;
    match &e {
        E::SqliteFailure(f, _) if matches!(f.code, NotADatabase | DatabaseCorrupt) => {
            Error::Corrupt(e.to_string())
        }
        E::SqliteFailure(f, _)
            if matches!(
                f.code,
                DatabaseBusy
                    | DatabaseLocked
                    | SystemIoFailure
                    | DiskFull
                    | CannotOpen
                    | OutOfMemory
                    | OperationInterrupted
                    | FileLockingProtocolFailed
                    | ReadOnly
            ) =>
        {
            Error::Transient(e.to_string())
        }
        // The rows are there but do not have the shape this Rimba wrote.
        E::InvalidColumnType(..)
        | E::InvalidColumnIndex(_)
        | E::InvalidColumnName(_)
        | E::FromSqlConversionFailure(..)
        | E::Utf8Error(_)
        | E::IntegralValueOutOfRange(..) => Error::Corrupt(e.to_string()),
        _ => Error::Other(e.to_string()),
    }
}

/// Create `path` (a directory) owner-only, and tighten it when it already exists. Contents are
/// not touched.
#[cfg(unix)]
pub fn private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
pub fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)
}

/// Make sure the file at `path` exists and is readable by its owner only.
#[cfg(unix)]
fn private_file(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn private_file(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn private_file_if_exists(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        private_file(path)?;
    }
    Ok(())
}

/// How often a transient failure is retried before giving up, and the wait between tries.
const RETRIES: u32 = 4;
const RETRY_WAIT_MS: u64 = 150;

fn retrying<T>(mut f: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    let mut tries = 0;
    loop {
        match f() {
            Err(Error::Transient(_)) if tries < RETRIES => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(RETRY_WAIT_MS));
            }
            other => return other,
        }
    }
}

/// One saved tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabRow {
    pub url: String,
    pub title: String,
    pub favicon: String,
    pub active: bool,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// How often `url` was visited (0 when never). The command bar's prediction loads only
    /// pages visited often.
    pub fn visit_count(&self, url: &str) -> i64 {
        self.conn
            .query_row(
                "SELECT visit_count FROM history WHERE url = ?1",
                [url],
                |r| r.get(0),
            )
            .unwrap_or(0)
    }

    /// Open (creating and migrating) the database at `path`.
    pub fn open(path: &Path) -> Result<Store, Error> {
        Store::open_with(path, MIGRATIONS)
    }

    /// `open` with an explicit migration list (the tests break one on purpose).
    fn open_with(path: &Path, migrations: &[&str]) -> Result<Store, Error> {
        // The file holds browsing history: owner only, from the first byte (SQLite gives the
        // WAL and shared-memory files the mode of the main file).
        private_file(path).map_err(|e| Error::Transient(e.to_string()))?;
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )
        .map_err(classify)?;
        // Short: a locked file is retried by the caller, not waited on for seconds.
        conn.busy_timeout(std::time::Duration::from_millis(150))
            .map_err(classify)?;
        // Reading the version is the first real access: a non-database file fails here.
        let found: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(classify)?;
        let supported = migrations.len() as i64;
        if found > supported {
            return Err(Error::Newer { found, supported });
        }
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(classify)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(classify)?;
        for (i, sql) in migrations.iter().enumerate().skip(found as usize) {
            let tx = conn.unchecked_transaction().map_err(classify)?;
            tx.execute_batch(sql).map_err(classify)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)
                .map_err(classify)?;
            tx.commit().map_err(classify)?;
        }
        for ext in ["-wal", "-shm"] {
            let mut side = path.as_os_str().to_owned();
            side.push(ext);
            let _ = private_file_if_exists(Path::new(&side));
        }
        Ok(Store { conn })
    }

    /// Like `open`, but a damaged file is moved to `<name>.damaged-<unix time>` and a fresh
    /// database is created. Returns the store and a note for the log when that happened.
    /// A database from a newer Rimba is returned as an error, untouched.
    pub fn open_or_recover(path: &Path) -> Result<(Store, Option<String>), Error> {
        Store::open_or_recover_with(path, MIGRATIONS)
    }

    fn open_or_recover_with(
        path: &Path,
        migrations: &[&str],
    ) -> Result<(Store, Option<String>), Error> {
        match retrying(|| Store::open_with(path, migrations)) {
            Ok(s) => Ok((s, None)),
            Err(Error::Corrupt(why)) => Store::start_fresh(path, &why),
            Err(e) => Err(e),
        }
    }

    /// Open the database and read the saved tabs in one step, so rows that cannot be read are
    /// never written over: a database that opens but is damaged (`SQLITE_CORRUPT`, not a
    /// database, a value that cannot be decoded) is moved aside like a damaged file, before anything is saved, and the run starts
    /// with a fresh one. A transient failure (busy, I/O) is retried for about a second and then
    /// returned as an error with the file untouched. Returns the store, the saved tabs and a note for the log.
    pub fn open_and_load(path: &Path) -> Result<(Store, Vec<TabRow>, Option<String>), Error> {
        let (store, note) = Store::open_or_recover(path)?;
        match retrying(|| store.load_tabs()) {
            Ok(rows) => Ok((store, rows, note)),
            // Busy, I/O and other errors that say nothing about the file's content: nothing is
            // moved; the caller runs without a store this time.
            Err(e @ (Error::Transient(_) | Error::Other(_) | Error::Newer { .. })) => Err(e),
            Err(e) => {
                drop(store);
                let (fresh, moved) =
                    Store::start_fresh(path, &format!("cannot read the saved tabs ({e})"))?;
                Ok((fresh, Vec::new(), moved.or(note)))
            }
        }
    }

    /// Move the file (and its WAL side files) aside as `<name>.damaged-<unix time>` and create a
    /// new database in its place.
    fn start_fresh(path: &Path, why: &str) -> Result<(Store, Option<String>), Error> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut aside: PathBuf = path.to_path_buf();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        aside.set_file_name(format!("{}.damaged-{stamp}", name.unwrap_or_default()));
        // Two in one second must not overwrite each other.
        let mut n = 1;
        while aside.exists() {
            let base = aside.file_name().map(|n| n.to_string_lossy().into_owned());
            let base = base.unwrap_or_default();
            let base = base.split("-copy").next().unwrap_or(&base).to_string();
            aside.set_file_name(format!("{base}-copy{n}"));
            n += 1;
        }
        std::fs::rename(path, &aside).map_err(|e| Error::Other(e.to_string()))?;
        // The WAL may hold the rows that were not yet in the main file: keep it with the copy.
        for ext in ["-wal", "-shm"] {
            let mut side = path.as_os_str().to_owned();
            side.push(ext);
            let mut to = aside.as_os_str().to_owned();
            to.push(ext);
            let _ = std::fs::rename(side, to);
        }
        let store = Store::open(path)?;
        Ok((
            store,
            Some(format!(
                "{why}; moved it to {} and started fresh",
                aside.display()
            )),
        ))
    }

    /// Saved tabs in order.
    pub fn load_tabs(&self) -> Result<Vec<TabRow>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT url, title, favicon, active FROM tabs ORDER BY position")
            .map_err(classify)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(TabRow {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    favicon: r.get(2)?,
                    active: r.get::<_, i64>(3)? != 0,
                })
            })
            .map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// Replace the saved tabs with `tabs`, in one transaction.
    pub fn save_tabs(&self, tabs: &[TabRow]) -> Result<(), Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        tx.execute("DELETE FROM tabs", []).map_err(classify)?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO tabs (position, url, title, favicon, active) VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(classify)?;
            for (i, t) in tabs.iter().enumerate() {
                stmt.execute(params![
                    i as i64,
                    t.url,
                    t.title,
                    t.favicon,
                    t.active as i64
                ])
                .map_err(classify)?;
            }
        }
        tx.commit().map_err(classify)
    }

    pub fn get_state(&self, key: &str) -> Option<String> {
        self.conn
            .query_row("SELECT value FROM ui_state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .ok()
    }

    pub fn set_state(&self, key: &str, value: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO ui_state (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(classify)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "rimba-store-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn row(url: &str, active: bool) -> TabRow {
        TabRow {
            url: url.into(),
            title: format!("title of {url}"),
            favicon: String::new(),
            active,
        }
    }

    #[test]
    fn fresh_database_is_empty_and_current() {
        let dir = temp_dir("fresh");
        let s = Store::open(&dir.join("rimba.db")).unwrap();
        assert!(s.load_tabs().unwrap().is_empty());
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
    }

    #[test]
    fn tabs_round_trip_in_order_with_the_active_one() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("rimba.db");
        let tabs = vec![
            row("https://a.test/", false),
            row("https://b.test/", true),
            row("https://c.test/", false),
        ];
        {
            let s = Store::open(&path).unwrap();
            s.save_tabs(&tabs).unwrap();
            s.set_state("pinned", "1").unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.load_tabs().unwrap(), tabs);
        assert_eq!(s.get_state("pinned").as_deref(), Some("1"));
        s.save_tabs(&tabs[..1]).unwrap();
        assert_eq!(s.load_tabs().unwrap().len(), 1);
    }

    #[test]
    fn corrupt_file_is_rejected_and_recovery_keeps_it_aside() {
        let dir = temp_dir("corrupt");
        let path = dir.join("rimba.db");
        std::fs::write(
            &path,
            b"this is not a sqlite database, not even close, padding padding padding padding",
        )
        .unwrap();
        assert!(matches!(Store::open(&path), Err(Error::Corrupt(_))));
        let (s, note) = Store::open_or_recover(&path).unwrap();
        assert!(note.is_some());
        assert!(s.load_tabs().unwrap().is_empty());
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".damaged-"))
            .collect();
        assert_eq!(kept.len(), 1, "the damaged file is kept, not deleted");
        assert!(
            std::fs::read(kept[0].path())
                .unwrap()
                .starts_with(b"this is not")
        );
    }

    #[test]
    fn rows_that_cannot_be_read_are_moved_aside_before_anything_is_saved() {
        let dir = temp_dir("unreadable");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            s.save_tabs(&[row("https://a.test/", true), row("https://b.test/", false)])
                .unwrap();
            // A value of the wrong type in a column the reader needs: the file opens fine and the
            // version is current, but the tabs cannot be read.
            s.conn
                .execute("UPDATE tabs SET active = 'maybe' WHERE position = 1", [])
                .unwrap();
        }
        assert!(Store::open(&path).unwrap().load_tabs().is_err());
        let (s, rows, note) = Store::open_and_load(&path).unwrap();
        assert!(rows.is_empty());
        assert!(note.unwrap().contains("cannot read the saved tabs"));
        // The first save of the run goes to the fresh database ...
        s.save_tabs(&[row("https://new.test/", true)]).unwrap();
        // ... and the unreadable rows are still there, in the file that was moved aside.
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".damaged-"))
            .collect();
        assert_eq!(kept.len(), 1);
        let old =
            Connection::open_with_flags(kept[0].path(), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let n: i64 = old
            .query_row("SELECT COUNT(*) FROM tabs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2, "the saved rows survive in the moved file");
        assert_eq!(s.load_tabs().unwrap().len(), 1);
    }

    #[test]
    fn readable_rows_are_loaded_and_nothing_is_moved() {
        let dir = temp_dir("readable");
        let path = dir.join("rimba.db");
        Store::open(&path)
            .unwrap()
            .save_tabs(&[row("https://a.test/", true)])
            .unwrap();
        let (_s, rows, note) = Store::open_and_load(&path).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(note.is_none());
        assert!(
            !std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("damaged"))
        );
    }

    #[test]
    fn newer_schema_is_refused_and_left_untouched() {
        let dir = temp_dir("newer");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            s.save_tabs(&[row("https://a.test/", true)]).unwrap();
            s.conn
                .pragma_update(None, "user_version", SCHEMA_VERSION + 5)
                .unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        match Store::open_or_recover(&path) {
            Err(Error::Newer { found, supported }) => {
                assert_eq!(found, SCHEMA_VERSION + 5);
                assert_eq!(supported, SCHEMA_VERSION);
            }
            other => panic!("expected Newer, got {:?}", other.map(|_| ())),
        }
        // Opening it read-only afterwards still shows the old data and the future version.
        let ro = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let v: i64 = ro
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION + 5);
        let n: i64 = ro
            .query_row("SELECT COUNT(*) FROM tabs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        assert!(
            !std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("damaged"))
        );
        let _ = before;
    }

    /// A file in rollback-journal mode with an exclusive lock held by another connection: every
    /// open of it fails with SQLITE_BUSY until the lock goes.
    fn locked_db(dir: &Path) -> (PathBuf, Connection) {
        let path = dir.join("rimba.db");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(include_str!("../migrations/0001_tabs.sql"))
            .unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO tabs (position, url, title, favicon, active) VALUES (0, 'https://a.test/', 't', '', 1)",
            [],
        )
        .unwrap();
        let holder = Connection::open(&path).unwrap();
        holder.execute_batch("BEGIN EXCLUSIVE").unwrap();
        (path, holder)
    }

    #[test]
    fn a_busy_database_is_not_moved_aside() {
        let dir = temp_dir("busy");
        let (path, holder) = locked_db(&dir);
        match Store::open_and_load(&path) {
            Err(Error::Transient(_)) => {}
            other => panic!("expected Transient, got {:?}", other.map(|_| ())),
        }
        assert!(path.exists(), "the database stays where it is");
        assert!(
            !std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("damaged"))
        );
        holder.execute_batch("COMMIT").unwrap();
        let (_s, rows, note) = Store::open_and_load(&path).unwrap();
        assert_eq!(
            rows.len(),
            1,
            "the saved tabs are still there once it is free"
        );
        assert!(note.is_none());
    }

    #[test]
    fn a_database_that_is_busy_for_a_moment_is_opened_after_a_retry() {
        let dir = temp_dir("blip");
        let (path, holder) = locked_db(&dir);
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            holder.execute_batch("COMMIT").unwrap();
        });
        let (_s, rows, note) = Store::open_and_load(&path).unwrap();
        t.join().unwrap();
        assert_eq!(rows.len(), 1);
        assert!(note.is_none());
    }

    #[test]
    fn only_corruption_and_decode_failures_count_as_damage() {
        use rusqlite::ffi;
        let code = |c| rusqlite::Error::SqliteFailure(ffi::Error::new(c), None);
        assert!(matches!(
            classify(code(ffi::SQLITE_CORRUPT)),
            Error::Corrupt(_)
        ));
        assert!(matches!(
            classify(code(ffi::SQLITE_NOTADB)),
            Error::Corrupt(_)
        ));
        assert!(matches!(
            classify(code(ffi::SQLITE_BUSY)),
            Error::Transient(_)
        ));
        assert!(matches!(
            classify(code(ffi::SQLITE_IOERR)),
            Error::Transient(_)
        ));
        assert!(matches!(
            classify(rusqlite::Error::InvalidColumnType(
                3,
                "active".into(),
                rusqlite::types::Type::Text
            )),
            Error::Corrupt(_)
        ));
    }

    /// A database as phase 2 wrote it: schema 1, tabs and the pinned state, no history.
    fn phase2_db(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(include_str!("../migrations/0001_tabs.sql"))
            .unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        for (i, url) in ["https://a.test/", "https://b.test/", "https://c.test/"]
            .iter()
            .enumerate()
        {
            c.execute(
                "INSERT INTO tabs (position, url, title, favicon, active) VALUES (?1, ?2, ?3, '', ?4)",
                params![i as i64, url, format!("title of {url}"), (i == 1) as i64],
            )
            .unwrap();
        }
        c.execute(
            "INSERT INTO ui_state (key, value) VALUES ('pinned', '1')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn a_phase_2_database_upgrades_with_its_tabs_intact() {
        let dir = temp_dir("v1");
        let path = dir.join("rimba.db");
        phase2_db(&path);
        let (s, rows, note) = Store::open_and_load(&path).unwrap();
        assert!(note.is_none());
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].url, "https://b.test/");
        assert!(rows[1].active);
        assert_eq!(s.get_state("pinned").as_deref(), Some("1"));
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        // The new table is there and empty, and history works on the upgraded file.
        let h = History::writer(&path).unwrap();
        h.record_visit("https://a.test/", "A", false, 1000).unwrap();
        assert_eq!(
            History::reader(&path)
                .unwrap()
                .search("a.t", 5, 2000)
                .unwrap()
                .len(),
            1
        );
    }

    fn history(tag: &str) -> (PathBuf, History, History) {
        let dir = temp_dir(tag);
        let path = dir.join("rimba.db");
        Store::open(&path).unwrap();
        let w = History::writer(&path).unwrap();
        let r = History::reader(&path).unwrap();
        (path, w, r)
    }

    const DAY: i64 = 86_400_000;

    fn urls(hits: Vec<HistoryHit>) -> Vec<String> {
        hits.into_iter().map(|h| h.url).collect()
    }

    #[test]
    fn a_visit_is_recorded_retitled_and_found_by_title_and_host() {
        let (_p, w, r) = history("record");
        w.record_visit("https://www.Example.org/docs/rust#intro", "", false, 1000)
            .unwrap();
        // The fragment is dropped, the title arrives later and replaces the empty one.
        w.set_title("https://www.Example.org/docs/rust", "Rust docs")
            .unwrap();
        let hits = r.search("rust", 6, 2000).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Rust docs");
        assert_eq!(
            hits[0].host, "example.org",
            "www. is dropped, the case is folded"
        );
        assert_eq!(
            urls(r.search("example.org", 6, 2000).unwrap()),
            ["https://www.Example.org/docs/rust"]
        );
        // A repeat adds a visit to the same row and keeps the title when the new one is empty.
        w.record_visit("https://www.Example.org/docs/rust", "", false, 3000)
            .unwrap();
        let n: i64 = r
            .conn
            .query_row("SELECT visit_count FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(r.search("RUST DOC", 6, 4000).unwrap()[0].title, "Rust docs");
        assert!(r.search("zzzz", 6, 4000).unwrap().is_empty());
        assert!(r.search("   ", 6, 4000).unwrap().is_empty());
    }

    #[test]
    fn only_web_pages_are_recorded() {
        let (_p, w, r) = history("schemes");
        for u in [
            "rimba://ui/index.html",
            "about:blank",
            "data:text/html,hello",
            "file:///etc/hostname",
            "chrome://version/",
            "chrome-extension://abc/popup.html",
        ] {
            w.record_visit(u, "x", false, 1000).unwrap();
        }
        let n: i64 = r
            .conn
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
        w.record_visit("http://a.test/", "a", false, 1000).unwrap();
        assert_eq!(r.search("a.test", 6, 2000).unwrap().len(), 1);
    }

    #[test]
    fn frequent_and_recent_beats_once_and_old_and_typed_beats_clicked() {
        let (_p, w, r) = history("rank");
        let now = 100 * DAY;
        // Often and recently, against once and long ago.
        for i in 0..5 {
            w.record_visit("https://often.test/page", "Notes", false, now - i * DAY)
                .unwrap();
        }
        w.record_visit("https://once.test/page", "Notes", false, now - 90 * DAY)
            .unwrap();
        assert_eq!(
            urls(r.search("notes", 6, now).unwrap()),
            ["https://often.test/page", "https://once.test/page"]
        );
        // The same visits and age: the typed one first.
        w.record_visit("https://clicked.test/x", "Garden", false, now - DAY)
            .unwrap();
        w.record_visit("https://typed.test/x", "Garden", true, now - DAY)
            .unwrap();
        assert_eq!(
            urls(r.search("garden", 6, now).unwrap()),
            ["https://typed.test/x", "https://clicked.test/x"]
        );
        // Two visits a month ago, against one yesterday: the weight halves every two weeks,
        // so yesterday still wins.
        w.record_visit("https://old.test/", "Weather", false, now - 60 * DAY)
            .unwrap();
        w.record_visit("https://old.test/", "Weather", false, now - 60 * DAY)
            .unwrap();
        w.record_visit("https://new.test/", "Weather", false, now - DAY)
            .unwrap();
        assert_eq!(
            r.search("weather", 1, now).unwrap()[0].url,
            "https://new.test/"
        );
        // A host that starts with the query gets a bonus over a path that only contains it.
        w.record_visit("https://sites.test/github-notes", "Pages", false, now)
            .unwrap();
        w.record_visit("https://github.com/", "Pages", false, now)
            .unwrap();
        assert_eq!(
            r.search("github", 1, now).unwrap()[0].url,
            "https://github.com/"
        );
    }

    #[test]
    fn one_and_two_letter_queries_match_host_starts_and_title_words() {
        let (_p, w, r) = history("short");
        w.record_visit("https://www.github.com/", "GitHub", false, 1000)
            .unwrap();
        w.record_visit("https://news.test/", "The Go blog", false, 1000)
            .unwrap();
        w.record_visit("https://other.test/", "Nothing here", false, 1000)
            .unwrap();
        assert_eq!(
            urls(r.search("gi", 6, 2000).unwrap()),
            ["https://www.github.com/"]
        );
        assert_eq!(
            urls(r.search("g", 6, 2000).unwrap()).len(),
            2,
            "github.com and the Go blog"
        );
        assert_eq!(
            urls(r.search("go", 6, 2000).unwrap()),
            ["https://news.test/"]
        );
        // A word that is not at the start of a title or host does not match.
        assert!(r.search("ot", 6, 2000).unwrap().len() == 1);
        // A short word next to a long one filters the long one's matches.
        assert_eq!(
            urls(r.search("github g", 6, 2000).unwrap()),
            ["https://www.github.com/"]
        );
        // Wildcards typed by the user are plain characters.
        assert!(r.search("%", 6, 2000).unwrap().is_empty());
        assert!(r.search("a\"b", 6, 2000).unwrap().is_empty());
    }

    #[test]
    fn host_of_handles_ports_users_and_ipv6() {
        assert_eq!(
            host_of("https://user:pw@www.Example.com:8080/a?b#c"),
            "example.com"
        );
        assert_eq!(host_of("http://[::1]:3000/x"), "::1");
        assert_eq!(host_of("http://localhost:8124/index.html"), "localhost");
        assert_eq!(host_of("about:blank"), "about");
    }

    /// `cargo test -p rimba-store --release -- --ignored --nocapture`: search time at 100,000
    /// visits (the speed gate's database, seeded the same way as `tools/e2e/g22`).
    #[test]
    #[ignore]
    fn search_time_at_100000_visits() {
        let (path, w, r) = history("big");
        let words = [
            "garden", "rust", "recipe", "news", "docs", "forum", "wiki", "shop", "travel", "music",
            "bike", "cloud", "design", "science", "photo", "market", "health", "learn", "code",
            "film",
        ];
        let now = 1_700_000_000_000i64;
        {
            let tx = w.conn.unchecked_transaction().unwrap();
            for i in 0..100_000usize {
                let (a, b, c) = (words[i % 20], words[(i / 20) % 20], words[(i / 400) % 20]);
                let url = format!("https://{a}{}.example.com/{b}/{c}-{i}", (i / 8000) % 12);
                w.record_visit(
                    &url,
                    &format!("{a} {b} {c} page {i}"),
                    i % 50 == 0,
                    now - (i as i64 % 400) * DAY,
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        let _ = path;
        for q in [
            "g",
            "ga",
            "gar",
            "garden",
            "garden rec",
            "exa",
            "com",
            "garden recipe docs",
            "zzz",
        ] {
            let t = std::time::Instant::now();
            let n = (0..20)
                .map(|_| r.search(q, 6, now).unwrap().len())
                .last()
                .unwrap();
            eprintln!(
                "{q:?}: {n} hits, {:.2} ms each",
                t.elapsed().as_secs_f64() * 1000.0 / 20.0
            );
        }
    }

    #[test]
    fn a_migration_that_fails_partway_rolls_back_and_leaves_the_file_alone() {
        let dir = temp_dir("badmigration");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            s.save_tabs(&[row("https://a.test/", true)]).unwrap();
        }
        // One more migration whose second statement fails after its first one worked.
        let mut broken: Vec<&str> = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE half_done (a); INSERT INTO no_such_table VALUES (1);");
        match Store::open_or_recover_with(&path, &broken) {
            Err(Error::Other(_)) => {}
            other => panic!("expected Other, got {:?}", other.map(|_| ())),
        }
        let ro = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let v: i64 = ro
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION, "the version is not bumped");
        let half: i64 = ro
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'half_done'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(half, 0, "the first statement was rolled back");
        let tabs: i64 = ro
            .query_row("SELECT COUNT(*) FROM tabs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(tabs, 1, "the saved tab is still there");
        // Not moved aside, no fresh file next to it.
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!names.iter().any(|n| n.contains("damaged")), "{names:?}");
        // And the real list still opens it.
        assert_eq!(Store::open(&path).unwrap().load_tabs().unwrap().len(), 1);
    }

    /// A database as phase 3 wrote it: schema 2, tabs, history and the pinned state.
    fn phase3_db(path: &Path) {
        let c = Connection::open(path).unwrap();
        c.execute_batch(include_str!("../migrations/0001_tabs.sql"))
            .unwrap();
        c.execute_batch(include_str!("../migrations/0002_history.sql"))
            .unwrap();
        c.pragma_update(None, "user_version", 2).unwrap();
        for (i, url) in ["https://a.test/", "https://b.test/"].iter().enumerate() {
            c.execute(
                "INSERT INTO tabs (position, url, title, favicon, active) VALUES (?1, ?2, ?3, '', ?4)",
                params![i as i64, url, format!("title of {url}"), (i == 0) as i64],
            )
            .unwrap();
        }
        c.execute(
            "INSERT INTO ui_state (key, value) VALUES ('pinned', '1')",
            [],
        )
        .unwrap();
        drop(c);
        History::writer(path)
            .unwrap()
            .record_visit("https://a.test/", "A page", true, 1000)
            .unwrap();
    }

    #[test]
    fn a_phase_3_database_upgrades_with_tabs_and_history_intact() {
        let dir = temp_dir("v2");
        let path = dir.join("rimba.db");
        phase3_db(&path);
        let (s, rows, note) = Store::open_and_load(&path).unwrap();
        assert!(note.is_none());
        assert_eq!(rows.len(), 2);
        assert!(rows[0].active);
        assert_eq!(s.get_state("pinned").as_deref(), Some("1"));
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        // The new table is there and empty; history is untouched.
        assert!(s.favorites().unwrap().is_empty());
        let hits = History::reader(&path)
            .unwrap()
            .search("a page", 5, 2000)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "A page");
    }

    fn urls_of(s: &Store) -> Vec<String> {
        s.favorites().unwrap().into_iter().map(|f| f.url).collect()
    }

    fn positions(s: &Store) -> Vec<i64> {
        let mut stmt = s
            .conn
            .prepare("SELECT position FROM favorites ORDER BY position")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn favorites_keep_their_order_through_add_move_remove_and_undo() {
        let dir = temp_dir("favs");
        let path = dir.join("rimba.db");
        let s = Store::open(&path).unwrap();
        let a = s.favorite_insert(99, "https://a.test/", "A", "").unwrap();
        let b = s.favorite_insert(99, "https://b.test/", "B", "").unwrap();
        let c = s.favorite_insert(1, "https://c.test/", "C", "").unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://a.test/", "https://c.test/", "https://b.test/"]
        );
        assert_eq!(positions(&s), [0, 1, 2]);
        // Move to the front, to the end, and by a too-large index.
        s.favorite_move(b, 0).unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://b.test/", "https://a.test/", "https://c.test/"]
        );
        s.favorite_move(b, 2).unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://a.test/", "https://c.test/", "https://b.test/"]
        );
        s.favorite_move(a, 50).unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://c.test/", "https://b.test/", "https://a.test/"]
        );
        s.favorite_move(12345, 0).unwrap(); // unknown id: nothing happens
        assert_eq!(positions(&s), [0, 1, 2]);
        // Remove the middle one and put it back in the same place, with the same id.
        let (row, pos) = s.favorite_remove(b).unwrap().unwrap();
        assert_eq!((row.url.as_str(), pos), ("https://b.test/", 1));
        assert_eq!(urls_of(&s), ["https://c.test/", "https://a.test/"]);
        assert_eq!(positions(&s), [0, 1]);
        s.favorite_restore(&row, pos).unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://c.test/", "https://b.test/", "https://a.test/"]
        );
        assert_eq!(s.favorites().unwrap()[1].id, b);
        assert_eq!(positions(&s), [0, 1, 2]);
        assert!(s.favorite_remove(9999).unwrap().is_none());
        // Undo after another favorite was added meanwhile: ids are never reused, so the old id
        // is still free and the restore does not fail.
        // (c has the highest id: without AUTOINCREMENT the new row would take it.)
        let (last, lpos) = s.favorite_remove(c).unwrap().unwrap();
        let d = s.favorite_insert(99, "https://d.test/", "D", "").unwrap();
        assert_ne!(d, c);
        s.favorite_restore(&last, lpos).unwrap();
        assert_eq!(s.favorites().unwrap().len(), 4);
        assert_eq!(s.favorites().unwrap()[0].id, c);
        s.favorite_remove(d).unwrap().unwrap();
        assert_eq!(positions(&s), [0, 1, 2]);
        // Names and icons: an empty value leaves the old one.
        s.favorite_set_title_icon(c, "C2", "data:x").unwrap();
        s.favorite_set_title_icon(c, "", "").unwrap();
        let f = &s.favorites().unwrap()[0];
        assert_eq!((f.title.as_str(), f.favicon.as_str()), ("C2", "data:x"));
        // It all survives a reopen.
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(
            urls_of(&s),
            ["https://c.test/", "https://b.test/", "https://a.test/"]
        );
    }

    /// A database as phase 4 wrote it: schema 3, tabs, history and a favorite.
    fn phase4_db(path: &Path) {
        phase3_db(path);
        let c = Connection::open(path).unwrap();
        c.execute_batch(include_str!("../migrations/0003_favorites.sql"))
            .unwrap();
        c.pragma_update(None, "user_version", 3).unwrap();
        c.execute(
            "INSERT INTO favorites (position, url, title, favicon) VALUES (0, 'https://f.test/', 'F', '')",
            [],
        )
        .unwrap();
    }

    #[test]
    fn a_phase_4_database_upgrades_with_tabs_history_and_favorites_intact() {
        let dir = temp_dir("v3");
        let path = dir.join("rimba.db");
        phase4_db(&path);
        let (s, rows, note) = Store::open_and_load(&path).unwrap();
        assert!(note.is_none());
        assert_eq!(rows.len(), 2);
        assert_eq!(s.get_state("pinned").as_deref(), Some("1"));
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
        assert_eq!(urls_of(&s), ["https://f.test/"]);
        let hits = History::reader(&path)
            .unwrap()
            .search("a page", 5, 2000)
            .unwrap();
        assert_eq!(hits.len(), 1);
        // The Box tables are there and empty.
        assert!(s.box_list(Shelf::All, 10, 0).unwrap().is_empty());
        assert!(s.collections().unwrap().is_empty());
        assert_eq!(s.box_counts().unwrap(), BoxCounts::default());
    }

    fn saved(s: &Store, kind: &str, title: &str, at: i64) -> i64 {
        s.box_insert(&BoxItem {
            kind: kind.into(),
            title: title.into(),
            url: format!("https://{title}.test/"),
            source_host: format!("{title}.test"),
            added_ms: at,
            ..Default::default()
        })
        .unwrap()
    }

    fn titles(v: Vec<BoxItem>) -> Vec<String> {
        v.into_iter().map(|i| i.title).collect()
    }

    #[test]
    fn a_removed_item_comes_back_with_the_same_id_even_after_another_was_saved() {
        let dir = temp_dir("boxundo");
        let path = dir.join("rimba.db");
        let s = Store::open(&path).unwrap();
        let a = saved(&s, "link", "a", 1000);
        let _b = saved(&s, "page", "b", 2000);
        let c = saved(&s, "quote", "c", 3000);
        assert_eq!(
            titles(s.box_list(Shelf::All, 10, 0).unwrap()),
            ["c", "b", "a"]
        );
        // Newest first with a limit and an offset.
        assert_eq!(titles(s.box_list(Shelf::All, 2, 0).unwrap()), ["c", "b"]);
        assert_eq!(titles(s.box_list(Shelf::All, 2, 2).unwrap()), ["a"]);
        // Remove the newest (it has the highest id), save another, then Undo.
        let gone = s.box_remove(c).unwrap().unwrap();
        assert_eq!(gone.title, "c");
        let d = saved(&s, "link", "d", 4000);
        assert_ne!(d, c, "AUTOINCREMENT: the id is not reused");
        s.box_restore(&gone).unwrap();
        assert_eq!(s.box_get(c).unwrap().unwrap(), gone);
        assert_eq!(
            titles(s.box_list(Shelf::All, 10, 0).unwrap()),
            ["d", "c", "b", "a"]
        );
        assert!(s.box_remove(9999).unwrap().is_none());
        // Restoring over a live row fails and changes nothing.
        assert!(s.box_restore(&gone).is_err());
        // The files the rows point to.
        let mut with_files = s.box_get(a).unwrap().unwrap();
        with_files.image = "x1.png".into();
        with_files.file_name = "f1.pdf".into();
        s.box_remove(a).unwrap();
        s.box_restore(&with_files).unwrap();
        let files = s.box_files().unwrap();
        assert!(files.contains("x1.png") && files.contains("f1.pdf") && files.len() == 2);
        // Search: title, host, text; `%` and `_` are plain characters.
        assert_eq!(
            titles(s.box_search(Shelf::All, "B.TEST", 10).unwrap()),
            ["b"]
        );
        assert!(s.box_search(Shelf::All, "%", 10).unwrap().is_empty());
        // It survives a reopen.
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(s.box_list(Shelf::All, 10, 0).unwrap().len(), 4);
    }

    #[test]
    fn collections_move_items_and_deleting_one_sends_them_to_unsorted_until_undo() {
        let dir = temp_dir("boxcoll");
        let s = Store::open(&dir.join("rimba.db")).unwrap();
        let a = saved(&s, "link", "a", 1000);
        let b = saved(&s, "link", "b", 2000);
        let c = saved(&s, "link", "c", 3000);
        let work = s.collection_create("Work").unwrap();
        let home = s.collection_create("Home").unwrap();
        let names = |s: &Store| -> Vec<String> {
            s.collections()
                .unwrap()
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        assert_eq!(names(&s), ["Work", "Home"]);
        s.box_move(a, Some(work)).unwrap();
        s.box_move(b, Some(work)).unwrap();
        s.box_move(c, Some(home)).unwrap();
        assert_eq!(
            s.box_counts().unwrap(),
            BoxCounts {
                total: 3,
                unsorted: 0,
                per_collection: vec![(work, 2), (home, 1)]
            }
        );
        assert_eq!(
            titles(s.box_list(Shelf::Collection(work), 10, 0).unwrap()),
            ["b", "a"]
        );
        assert_eq!(s.box_list(Shelf::Unsorted, 10, 0).unwrap().len(), 0);
        // A search matches a collection's name too.
        assert_eq!(titles(s.box_search(Shelf::All, "hom", 10).unwrap()), ["c"]);
        // Search inside one shelf, and the place of an item in a shelf's newest-first list.
        assert_eq!(
            titles(s.box_search(Shelf::Collection(work), "a", 10).unwrap()),
            ["a"]
        );
        assert!(s.box_search(Shelf::Unsorted, "a", 10).unwrap().is_empty());
        assert_eq!(s.box_rank(Shelf::All, c).unwrap(), Some(0));
        assert_eq!(s.box_rank(Shelf::All, a).unwrap(), Some(2));
        assert_eq!(s.box_rank(Shelf::Collection(work), a).unwrap(), Some(1));
        assert_eq!(s.box_rank(Shelf::Collection(work), c).unwrap(), None);
        assert_eq!(s.box_rank(Shelf::All, 9999).unwrap(), None);
        s.collection_rename(home, "Houses").unwrap();
        assert_eq!(names(&s), ["Work", "Houses"]);
        // Reorder.
        s.collection_move(home, 0).unwrap();
        assert_eq!(names(&s), ["Houses", "Work"]);
        // Move to a collection that does not exist: Unsorted.
        s.box_move(c, Some(9999)).unwrap();
        assert_eq!(s.box_get(c).unwrap().unwrap().collection_id, None);
        s.box_move(c, Some(home)).unwrap();
        // Delete "Work": a and b go to Unsorted, "Houses" stays in place.
        let (row, pos, ids) = s.collection_delete(work).unwrap().unwrap();
        assert_eq!((row.name.as_str(), pos), ("Work", 1));
        assert_eq!(ids.len(), 2);
        assert_eq!(names(&s), ["Houses"]);
        assert_eq!(s.box_counts().unwrap().unsorted, 2);
        assert!(s.collection_delete(work).unwrap().is_none());
        // One of its items was moved elsewhere meanwhile: Undo leaves it where it is.
        s.box_move(a, Some(home)).unwrap();
        s.collection_restore(&row, pos, &ids).unwrap();
        assert_eq!(names(&s), ["Houses", "Work"]);
        assert_eq!(s.box_get(b).unwrap().unwrap().collection_id, Some(work));
        assert_eq!(s.box_get(a).unwrap().unwrap().collection_id, Some(home));
        // An item restored into a collection that is gone is Unsorted.
        let mut it = s.box_remove(b).unwrap().unwrap();
        s.collection_delete(work).unwrap().unwrap();
        it.collection_id = Some(work);
        s.box_restore(&it).unwrap();
        assert_eq!(s.box_get(b).unwrap().unwrap().collection_id, None);
    }

    #[test]
    fn a_failed_migration_after_the_box_tables_rolls_back_whole() {
        let dir = temp_dir("boxbad");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            saved(&s, "link", "a", 1);
        }
        let mut broken: Vec<&str> = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE half_done (a); INSERT INTO no_such_table VALUES (1);");
        assert!(Store::open_or_recover_with(&path, &broken).is_err());
        let s = Store::open(&path).unwrap();
        assert_eq!(s.box_list(Shelf::All, 10, 0).unwrap().len(), 1);
    }

    /// A database as phase 5 wrote it: schema 4 with tabs, history, a favorite and Box items.
    fn phase5_db(path: &Path) {
        phase4_db(path);
        let c = Connection::open(path).unwrap();
        c.execute_batch(include_str!("../migrations/0004_box.sql"))
            .unwrap();
        c.pragma_update(None, "user_version", 4).unwrap();
        c.execute(
            "INSERT INTO box_items (kind, title, url, added_ms) VALUES ('link', 'kept', 'https://k.test/', 1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO collections (name, position) VALUES ('Work', 0)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn a_phase_5_database_upgrades_with_everything_intact_and_default_settings() {
        let dir = temp_dir("v4");
        let path = dir.join("rimba.db");
        phase5_db(&path);
        let (s, rows, note) = Store::open_and_load(&path).unwrap();
        assert!(note.is_none());
        assert_eq!(rows.len(), 2);
        assert_eq!(urls_of(&s), ["https://f.test/"]);
        assert_eq!(s.box_list(Shelf::All, 10, 0).unwrap().len(), 1);
        assert_eq!(s.collections().unwrap().len(), 1);
        assert_eq!(
            History::reader(&path)
                .unwrap()
                .search("a page", 5, 2000)
                .unwrap()
                .len(),
            1
        );
        let v: i64 = s
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 5);
        let all = s.settings_all().unwrap();
        let get = |k: &str| all.iter().find(|(a, _)| a == k).unwrap().1.clone();
        assert_eq!(
            [
                get("theme"),
                get("search"),
                get("adblock"),
                get("fav_in_bar"),
                get("sleep_min")
            ],
            ["system", "duckduckgo", "1", "1", "15"]
        );
        assert!(s.allow_list().unwrap().is_empty());
    }

    #[test]
    fn a_database_from_a_newer_rimba_is_left_alone() {
        let dir = temp_dir("v6");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            s.conn.pragma_update(None, "user_version", 6).unwrap();
        }
        assert!(matches!(
            Store::open(&path),
            Err(Error::Newer { found: 6, .. })
        ));
    }

    #[test]
    fn a_failed_migration_after_settings_rolls_back_whole() {
        let dir = temp_dir("setbad");
        let path = dir.join("rimba.db");
        {
            let s = Store::open(&path).unwrap();
            s.setting_set("theme", "dark").unwrap();
            s.allow_add("a.test").unwrap();
        }
        let mut broken: Vec<&str> = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE half_done (a); INSERT INTO no_such_table VALUES (1);");
        assert!(Store::open_or_recover_with(&path, &broken).is_err());
        let s = Store::open(&path).unwrap();
        assert_eq!(s.settings_all().unwrap()[0].1, "dark");
        assert_eq!(s.allow_list().unwrap(), ["a.test"]);
    }

    #[test]
    fn settings_refuse_unknown_keys_and_bad_values() {
        let dir = temp_dir("setvals");
        let path = dir.join("rimba.db");
        let s = Store::open(&path).unwrap();
        assert!(s.setting_set("theme", "x").is_err());
        assert!(s.setting_set("search", "x").is_err());
        assert!(s.setting_set("adblock", "2").is_err());
        assert!(s.setting_set("fav_in_bar", "yes").is_err());
        assert!(s.setting_set("sleep_min", "7").is_err());
        assert!(s.setting_set("sleep_min", "").is_err());
        assert!(s.setting_set("nope", "1").is_err());
        assert!(s.setting_set("palette", "blue").is_err());
        assert!(s.setting_set("switcher", "simple").is_ok());
        assert!(s.setting_set("switcher", "big").is_err());
        assert_eq!(s.settings_all().unwrap()[0].1, "system");
        for (k, v) in [
            ("theme", "light"),
            ("search", "brave"),
            ("adblock", "0"),
            ("fav_in_bar", "0"),
            ("sleep_min", "0"),
        ] {
            s.setting_set(k, v).unwrap();
        }
        drop(s);
        let s = Store::open(&path).unwrap();
        let v: Vec<String> = s
            .settings_all()
            .unwrap()
            .into_iter()
            .map(|(_, v)| v)
            .collect();
        assert_eq!(v[..5], ["light", "brave", "0", "0", "0"]);
    }

    #[test]
    fn the_concept_settings_have_defaults_and_refuse_bad_values() {
        let dir = temp_dir("setconcept");
        let path = dir.join("rimba.db");
        let s = Store::open(&path).unwrap();
        let all = s.settings_all().unwrap();
        let get = |k: &str| all.iter().find(|(a, _)| a == k).unwrap().1.clone();
        assert_eq!(
            [
                get("reveal"),
                get("start_pinned"),
                get("shelf_count"),
                get("throw_to"),
                get("list_easylist"),
                get("list_easyprivacy")
            ],
            ["instant", "0", "6", "0", "1", "1"]
        );
        for (k, v) in [
            ("reveal", "slow"),
            ("start_pinned", "2"),
            ("shelf_count", "7"),
            ("throw_to", "-1"),
            ("throw_to", ""),
            ("throw_to", "1x"),
            ("list_easylist", "yes"),
            ("list_ublock", "1"),
        ] {
            assert!(s.setting_set(k, v).is_err(), "{k}={v}");
        }
        for (k, v) in [
            ("reveal", "relaxed"),
            ("start_pinned", "1"),
            ("shelf_count", "9"),
            ("throw_to", "12"),
            ("list_easylist", "0"),
        ] {
            s.setting_set(k, v).unwrap();
        }
        drop(s);
        let s = Store::open(&path).unwrap();
        let all = s.settings_all().unwrap();
        let get = |k: &str| all.iter().find(|(a, _)| a == k).unwrap().1.clone();
        assert_eq!(
            [
                get("reveal"),
                get("start_pinned"),
                get("shelf_count"),
                get("throw_to"),
                get("list_easylist")
            ],
            ["relaxed", "1", "9", "12", "0"]
        );
    }

    #[test]
    fn the_allow_list_keeps_plain_lowercase_hosts_only() {
        let dir = temp_dir("allow");
        let s = Store::open(&dir.join("rimba.db")).unwrap();
        assert_eq!(s.allow_add("  Example.COM ").unwrap(), "example.com");
        s.allow_add("example.com").unwrap();
        s.allow_add("127.0.0.1").unwrap();
        for bad in [
            "a/b",
            "https://a.test",
            "a.test:80",
            "",
            "a b",
            ".a",
            "a..b",
            "a.test/",
        ] {
            assert!(s.allow_add(bad).is_err(), "{bad:?}");
        }
        assert_eq!(s.allow_list().unwrap(), ["127.0.0.1", "example.com"]);
        s.allow_remove("EXAMPLE.com").unwrap();
        assert_eq!(s.allow_list().unwrap(), ["127.0.0.1"]);
    }

    #[test]
    fn clearing_history_keeps_tabs_favorites_and_the_box() {
        let dir = temp_dir("clearhist");
        let path = dir.join("rimba.db");
        let s = Store::open(&path).unwrap();
        s.save_tabs(&[row("https://a.test/", true)]).unwrap();
        s.favorite_insert(0, "https://f.test/", "F", "").unwrap();
        saved(&s, "link", "a", 1);
        let h = History::writer(&path).unwrap();
        h.record_visit("https://visited.test/", "Visited", false, 5)
            .unwrap();
        h.clear().unwrap();
        assert!(h.search("visited", 5, 10).unwrap().is_empty());
        assert_eq!(s.load_tabs().unwrap().len(), 1);
        assert_eq!(s.favorites().unwrap().len(), 1);
        assert_eq!(s.box_list(Shelf::All, 10, 0).unwrap().len(), 1);
    }

    #[test]
    fn importing_links_skips_what_is_already_in_the_collection() {
        let dir = temp_dir("import");
        let s = Store::open(&dir.join("rimba.db")).unwrap();
        let l = |u: &str, t: &str| (u.to_string(), t.to_string());
        let links = vec![
            l("https://a.test/", "A"),
            l("https://b.test/x", "B"),
            l("https://a.test/", "A again"),
        ];
        let r = s.import_links("Imported from Chrome", &links, 100).unwrap();
        assert_eq!((r.added, r.skipped), (2, 1));
        let r2 = s.import_links("Imported from Chrome", &links, 200).unwrap();
        assert_eq!((r2.added, r2.skipped), (0, 3));
        assert_eq!(r.collection, r2.collection);
        assert_eq!(s.collections().unwrap().len(), 1);
        let items = s.box_list(Shelf::Collection(r.collection), 10, 0).unwrap();
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                .all(|i| i.kind == "link" && i.source_host.ends_with(".test"))
        );
        // The same address in another browser's collection is not a duplicate.
        let r3 = s
            .import_links("Imported from Firefox", &links[..1], 300)
            .unwrap();
        assert_eq!(r3.added, 1);
        assert_eq!(s.collections().unwrap().len(), 2);
    }

    #[test]
    fn firefox_bookmarks_are_read_from_a_copy_without_folders_or_other_schemes() {
        let dir = temp_dir("ff");
        let path = dir.join("places.sqlite");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, title TEXT);
             INSERT INTO moz_places VALUES (1,'https://a.test/','Page A'),(2,'place:sort=8','Recent'),(3,'javascript:alert(1)','js'),(4,'http://b.test/','');
             INSERT INTO moz_bookmarks VALUES (1,2,NULL,'Folder'),(2,1,1,'Mark A'),(3,1,2,'Smart'),(4,1,3,'Bookmarklet'),(5,1,4,'');",
        )
        .unwrap();
        drop(c);
        assert_eq!(
            firefox_bookmarks(&path).unwrap(),
            [
                ("https://a.test/".to_string(), "Mark A".to_string()),
                ("http://b.test/".to_string(), String::new())
            ]
        );
        // Not a database, and a missing file, are errors, never a panic.
        let bad = dir.join("bad.sqlite");
        std::fs::write(
            &bad,
            b"not a database at all, just text, padding padding padding padding",
        )
        .unwrap();
        assert!(firefox_bookmarks(&bad).is_err());
        assert!(firefox_bookmarks(&dir.join("missing.sqlite")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_data_directory_and_database_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let base = temp_dir("private");
        let data = base.join("rimba");
        private_dir(&data).unwrap();
        assert_eq!(mode(&data), 0o700);
        let path = data.join("rimba.db");
        let s = Store::open(&path).unwrap();
        s.save_tabs(&[row("https://a.test/", true)]).unwrap();
        let hist = History::writer(&path).unwrap();
        hist.record_visit("https://a.test/", "A", false, 1).unwrap();
        for f in ["rimba.db", "rimba.db-wal", "rimba.db-shm"] {
            let p = data.join(f);
            assert!(p.exists(), "{f} should exist while open");
            assert_eq!(mode(&p), 0o600, "{f}");
        }
        drop((s, hist));
        // An existing, loose directory and file are tightened and keep their contents.
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        private_dir(&data).unwrap();
        let s = Store::open(&path).unwrap();
        assert_eq!(mode(&data), 0o700);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(s.load_tabs().unwrap().len(), 1);
    }
}

/// Rimba Vault's local server (Vaultwarden) keeps its own SQLite database; Rimba only reads how
/// many accounts it has (to close signups once there is one) and copies it for a backup.
pub mod vault_db {
    use std::path::Path;

    /// How many accounts the server's database has (0 when it does not exist yet).
    pub fn users(db: &Path) -> Result<i64, String> {
        if !db.exists() {
            return Ok(0);
        }
        let c =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| e.to_string())?;
        let has: bool = c
            .query_row(
                "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'users'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !has {
            return Ok(0);
        }
        c.query_row("SELECT count(*) FROM users", [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    /// A consistent copy of the database at `to` (SQLite's `VACUUM INTO`, safe while the server
    /// runs); `to` must not exist.
    pub fn copy(db: &Path, to: &Path) -> Result<(), String> {
        let c =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| e.to_string())?;
        c.execute("VACUUM INTO ?1", [to.to_string_lossy().as_ref()])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
