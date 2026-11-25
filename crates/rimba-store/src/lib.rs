//! Rimba's local storage: a SQLite database in the data directory.
//!
//! Numbered migrations live in `migrations/` and run in order; `PRAGMA user_version` is the
//! schema version. A database written by a newer Rimba is never touched (`Error::Newer`), and a
//! file that is not a database is moved aside (`Store::open_or_recover`), not deleted.

use rusqlite::{Connection, OpenFlags, params};
use std::path::{Path, PathBuf};

/// Migrations in order; index + 1 is the schema version each one produces.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_tabs.sql")];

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
    /// Open (creating and migrating) the database at `path`.
    pub fn open(path: &Path) -> Result<Store, Error> {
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
        if found > SCHEMA_VERSION {
            return Err(Error::Newer {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(classify)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(classify)?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
            let tx = conn.unchecked_transaction().map_err(classify)?;
            tx.execute_batch(sql).map_err(classify)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)
                .map_err(classify)?;
            tx.commit().map_err(classify)?;
        }
        Ok(Store { conn })
    }

    /// Like `open`, but a damaged file is moved to `<name>.damaged-<unix time>` and a fresh
    /// database is created. Returns the store and a note for the log when that happened.
    /// A database from a newer Rimba is returned as an error, untouched.
    pub fn open_or_recover(path: &Path) -> Result<(Store, Option<String>), Error> {
        match retrying(|| Store::open(path)) {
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
        c.pragma_update(None, "user_version", SCHEMA_VERSION)
            .unwrap();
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
}
