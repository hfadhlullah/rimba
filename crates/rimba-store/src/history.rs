//! Pages visited: record, retitle and search. Lives in the same database as the tabs
//! (`migrations/0002_history.sql`); the shell opens its own connections here, on worker
//! threads, so the UI thread never waits on history.

use super::{Error, classify};
use rusqlite::{Connection, OpenFlags, named_params};
use std::path::Path;

/// One search result: a visited page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryHit {
    pub url: String,
    pub title: String,
    pub host: String,
}

/// A connection used for recording visits or for searching.
pub struct History {
    pub(crate) conn: Connection,
}

/// Frecency: how often (a typed address counts four times a click), discounted by age
/// (halved after two weeks), times 1.5 when the host starts with what was typed.
const SCORE: &str = "(h.visit_count + 3.0 * h.typed_count) \
    * (1.0 / (1.0 + max(:now - h.last_visit, 0) / 1209600000.0)) \
    * (CASE WHEN h.host LIKE :first || '%' ESCAPE '\\' THEN 1.5 ELSE 1.0 END)";

/// How many of the most recent visits a one- or two-letter query reads titles in.
const SHORT_TITLE_WINDOW: i64 = 3000;

/// Only web pages are history: `rimba:`, `about:`, `data:`, `file:`, `chrome:` and the rest
/// are never recorded.
pub fn recordable(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// The host of an address without `www.`, lower case; empty when there is none.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        // [::1]:8080
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    };
    host.strip_prefix("www.").unwrap_or(host).to_lowercase()
}

fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl History {
    /// A connection that records. The database must already be migrated (`Store::open`).
    pub fn writer(path: &Path) -> Result<History, Error> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(classify)?;
        // Off the UI thread, so it may wait for the tab saver's write to finish.
        conn.busy_timeout(std::time::Duration::from_millis(2000))
            .map_err(classify)?;
        conn.pragma_update(None, "synchronous", "NORMAL")
            .map_err(classify)?;
        Ok(History { conn })
    }

    /// A read-only connection for searching, with a large cache and mapped file so a search
    /// at 100,000 visits stays in memory.
    pub fn reader(path: &Path) -> Result<History, Error> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(classify)?;
        conn.busy_timeout(std::time::Duration::from_millis(500))
            .map_err(classify)?;
        conn.pragma_update(None, "cache_size", -65536)
            .map_err(classify)?;
        let _: i64 = conn
            .query_row("PRAGMA mmap_size = 268435456", [], |r| r.get(0))
            .unwrap_or(0);
        Ok(History { conn })
    }

    /// A page finished loading. One row per address (the part after `#` is dropped); a repeat
    /// adds a visit. `typed` marks an address that came from the command bar. An empty
    /// `title` keeps the one already known.
    pub fn record_visit(&self, url: &str, title: &str, typed: bool, now: i64) -> Result<(), Error> {
        if !recordable(url) {
            return Ok(());
        }
        let url = url.split('#').next().unwrap_or(url);
        self.conn
            .execute(
                "INSERT INTO history (url, host, title, visit_count, typed_count, first_visit, last_visit) \
                 VALUES (:url, :host, :title, 1, :typed, :now, :now) \
                 ON CONFLICT (url) DO UPDATE SET \
                   visit_count = visit_count + 1, \
                   typed_count = typed_count + :typed, \
                   last_visit = :now, \
                   title = CASE WHEN :title != '' THEN :title ELSE title END",
                named_params! {
                    ":url": url,
                    ":host": host_of(url),
                    ":title": title,
                    ":typed": typed as i64,
                    ":now": now,
                },
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Delete every visited page (and its search index). Tabs, favorites and the Box stay.
    pub fn clear(&self) -> Result<(), Error> {
        self.conn
            .execute("DELETE FROM history", [])
            .map(|_| ())
            .map_err(classify)
    }

    /// The page's title arrived or changed.
    pub fn set_title(&self, url: &str, title: &str) -> Result<(), Error> {
        let url = url.split('#').next().unwrap_or(url);
        self.conn
            .execute(
                "UPDATE history SET title = ?2 WHERE url = ?1 AND title != ?2",
                [url, title],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Visited pages matching `q`, best first, at most `limit`. Every word must match the
    /// title or the address. Words of three letters or more go through the trigram index; a
    /// query of only one or two letters matches the start of a host, or the start of a word
    /// in the titles of the most recent visits.
    pub fn search(&self, q: &str, limit: usize, now: i64) -> Result<Vec<HistoryHit>, Error> {
        let q = q.trim().to_lowercase();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let words: Vec<&str> = q.split_whitespace().collect();
        let long: Vec<&str> = words
            .iter()
            .copied()
            .filter(|w| w.chars().count() >= 3)
            .collect();
        let first = like_escape(words[0]);
        let limit = limit as i64;
        let map = |r: &rusqlite::Row| {
            Ok(HistoryHit {
                url: r.get(0)?,
                title: r.get(1)?,
                host: r.get(2)?,
            })
        };
        if long.is_empty() {
            let pat = like_escape(&q);
            let sql = format!(
                "SELECT h.url, h.title, h.host FROM ( \
                   SELECT * FROM history WHERE host LIKE :pat || '%' ESCAPE '\\' \
                   UNION \
                   SELECT * FROM history WHERE id IN \
                     (SELECT id FROM history ORDER BY last_visit DESC LIMIT {SHORT_TITLE_WINDOW}) \
                     AND (title LIKE :pat || '%' ESCAPE '\\' OR title LIKE '% ' || :pat || '%' ESCAPE '\\') \
                 ) h ORDER BY {SCORE} DESC LIMIT :limit"
            );
            let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
            // `first` is the host bonus' prefix: here the whole short query.
            let rows = stmt
                .query_map(
                    named_params! {":pat": pat, ":first": pat, ":now": now, ":limit": limit},
                    map,
                )
                .map_err(classify)?;
            return rows.collect::<Result<_, _>>().map_err(classify);
        }
        // Each long word is a quoted phrase; the short ones filter the rows that match.
        let matcher = long
            .iter()
            .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
        let shorts: Vec<&str> = words
            .iter()
            .copied()
            .filter(|w| w.chars().count() < 3)
            .collect();
        let extra: String = (0..shorts.len())
            .map(|i| format!(" AND (instr(lower(h.title), :s{i}) > 0 OR instr(h.url, :s{i}) > 0)"))
            .collect();
        let sql = format!(
            "SELECT h.url, h.title, h.host FROM history_fts \
             JOIN history h ON h.id = history_fts.rowid \
             WHERE history_fts MATCH :m{extra} \
             ORDER BY {SCORE} DESC LIMIT :limit"
        );
        let short_names: Vec<String> = (0..shorts.len()).map(|i| format!(":s{i}")).collect();
        let mut binds: Vec<(&str, &dyn rusqlite::ToSql)> = vec![
            (":m", &matcher),
            (":first", &first),
            (":now", &now),
            (":limit", &limit),
        ];
        for (name, w) in short_names.iter().zip(&shorts) {
            binds.push((name.as_str(), w));
        }
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        let rows = stmt.query_map(binds.as_slice(), map).map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }
}
