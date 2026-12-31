//! The Box: saved items and collections (`migrations/0004_box.sql`). Collection positions are
//! kept dense (0, 1, 2 ...) after every change.

use super::{Error, Store, classify};
use rusqlite::params;
use std::collections::HashSet;

/// One saved thing. `id` is ignored by `box_insert`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoxItem {
    pub id: i64,
    /// `image`, `link`, `quote`, `page` or `file`.
    pub kind: String,
    pub title: String,
    pub url: String,
    pub text: String,
    pub source_host: String,
    /// Name of the stored picture in `box/`, or empty.
    pub image: String,
    /// Name of the stored copy of a dropped file in `box/`, or empty.
    pub file_name: String,
    pub file_size: i64,
    /// None is Unsorted.
    pub collection_id: Option<i64>,
    pub added_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectionRow {
    pub id: i64,
    pub name: String,
}

/// Which items a list or a count is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf {
    All,
    Unsorted,
    Collection(i64),
}

/// Item counts: everything, Unsorted, and per collection (in collection order).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoxCounts {
    pub total: i64,
    pub unsorted: i64,
    pub per_collection: Vec<(i64, i64)>,
}

const COLS: &str = "id, kind, title, url, text, source_host, image, file_name, file_size, \
                    collection_id, added_ms";

fn item(r: &rusqlite::Row) -> rusqlite::Result<BoxItem> {
    Ok(BoxItem {
        id: r.get(0)?,
        kind: r.get(1)?,
        title: r.get(2)?,
        url: r.get(3)?,
        text: r.get(4)?,
        source_host: r.get(5)?,
        image: r.get(6)?,
        file_name: r.get(7)?,
        file_size: r.get(8)?,
        collection_id: r.get(9)?,
        added_ms: r.get(10)?,
    })
}

/// `%` and `_` in the user's text are plain characters in a LIKE pattern.
fn like(q: &str) -> String {
    let mut out = String::from("%");
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl Store {
    /// Save an item (its `id` is ignored). Returns the new id.
    pub fn box_insert(&self, it: &BoxItem) -> Result<i64, Error> {
        self.conn
            .execute(
                "INSERT INTO box_items (kind, title, url, text, source_host, image, file_name, \
                 file_size, collection_id, added_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    it.kind,
                    it.title,
                    it.url,
                    it.text,
                    it.source_host,
                    it.image,
                    it.file_name,
                    it.file_size,
                    it.collection_id,
                    it.added_ms
                ],
            )
            .map_err(classify)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// One item by id.
    pub fn box_get(&self, id: i64) -> Result<Option<BoxItem>, Error> {
        match self.conn.query_row(
            &format!("SELECT {COLS} FROM box_items WHERE id = ?1"),
            [id],
            item,
        ) {
            Ok(x) => Ok(Some(x)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(classify(e)),
        }
    }

    /// Remove an item. Returns its row, to put it back.
    pub fn box_remove(&self, id: i64) -> Result<Option<BoxItem>, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let found = match tx.query_row(
            &format!("SELECT {COLS} FROM box_items WHERE id = ?1"),
            [id],
            item,
        ) {
            Ok(x) => x,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(classify(e)),
        };
        tx.execute("DELETE FROM box_items WHERE id = ?1", [id])
            .map_err(classify)?;
        tx.commit().map_err(classify)?;
        Ok(Some(found))
    }

    /// Put a removed item back with its old id and time. A row with that id existing already
    /// is an error. Its collection is Unsorted if that collection is gone since.
    pub fn box_restore(&self, it: &BoxItem) -> Result<(), Error> {
        self.conn
            .execute(
                "INSERT INTO box_items (id, kind, title, url, text, source_host, image, file_name, \
                 file_size, collection_id, added_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, \
                 (SELECT id FROM collections WHERE id = ?10), ?11)",
                params![
                    it.id,
                    it.kind,
                    it.title,
                    it.url,
                    it.text,
                    it.source_host,
                    it.image,
                    it.file_name,
                    it.file_size,
                    it.collection_id,
                    it.added_ms
                ],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Move an item to a collection (None: Unsorted). An unknown collection means Unsorted.
    pub fn box_move(&self, id: i64, to: Option<i64>) -> Result<(), Error> {
        self.conn
            .execute(
                "UPDATE box_items SET collection_id = (SELECT id FROM collections WHERE id = ?2) \
                 WHERE id = ?1",
                params![id, to],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Give an item without a picture the stored picture `name`. False when the item is gone or has
    /// one.
    pub fn box_set_image(&self, id: i64, name: &str) -> Result<bool, Error> {
        self.conn
            .execute(
                "UPDATE box_items SET image = ?2 WHERE id = ?1 AND image = ''",
                params![id, name],
            )
            .map(|n| n == 1)
            .map_err(classify)
    }

    /// Items newest first, `limit` of them from `offset`.
    pub fn box_list(
        &self,
        which: Shelf,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<BoxItem>, Error> {
        let (filter, arg): (&str, Option<i64>) = match which {
            Shelf::All => ("1 = 1", None),
            Shelf::Unsorted => ("collection_id IS NULL", None),
            Shelf::Collection(c) => ("collection_id = ?3", Some(c)),
        };
        let sql = format!(
            "SELECT {COLS} FROM box_items WHERE {filter} ORDER BY added_ms DESC, id DESC \
             LIMIT ?1 OFFSET ?2"
        );
        let mut stmt = self.conn.prepare_cached(&sql).map_err(classify)?;
        let rows = match arg {
            Some(c) => stmt.query_map(params![limit as i64, offset as i64, c], item),
            None => stmt.query_map(params![limit as i64, offset as i64], item),
        }
        .map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// Items of `which` whose title (a file's name too), text, host or collection name contains
    /// `q`, newest first.
    pub fn box_search(&self, which: Shelf, q: &str, limit: usize) -> Result<Vec<BoxItem>, Error> {
        let pat = like(q.trim());
        let (filter, arg): (&str, Option<i64>) = match which {
            Shelf::All => ("1 = 1", None),
            Shelf::Unsorted => ("collection_id IS NULL", None),
            Shelf::Collection(c) => ("collection_id = ?3", Some(c)),
        };
        let mut stmt = self
            .conn
            .prepare_cached(&format!(
                "SELECT {COLS} FROM box_items WHERE {filter} AND (title LIKE ?1 ESCAPE '\\' \
                 OR text LIKE ?1 ESCAPE '\\' OR source_host LIKE ?1 ESCAPE '\\' \
                 OR collection_id IN (SELECT id FROM collections WHERE name LIKE ?1 ESCAPE '\\')) \
                 ORDER BY added_ms DESC, id DESC LIMIT ?2"
            ))
            .map_err(classify)?;
        let rows = match arg {
            Some(c) => stmt.query_map(params![pat, limit as i64, c], item),
            None => stmt.query_map(params![pat, limit as i64], item),
        }
        .map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// How many items of `which` are newer than item `id` (its place in the newest-first list),
    /// or none when it is not in `which`.
    pub fn box_rank(&self, which: Shelf, id: i64) -> Result<Option<usize>, Error> {
        let Some(it) = self.box_get(id)? else {
            return Ok(None);
        };
        let in_shelf = match which {
            Shelf::All => true,
            Shelf::Unsorted => it.collection_id.is_none(),
            Shelf::Collection(c) => it.collection_id == Some(c),
        };
        if !in_shelf {
            return Ok(None);
        }
        let filter = match which {
            Shelf::All => "1 = 1",
            Shelf::Unsorted => "collection_id IS NULL",
            Shelf::Collection(_) => "collection_id = ?3",
        };
        let sql = format!(
            "SELECT COUNT(*) FROM box_items WHERE {filter} AND (added_ms > ?1 OR (added_ms = ?1 AND id > ?2))"
        );
        let n: i64 = match which {
            Shelf::Collection(c) => self
                .conn
                .query_row(&sql, params![it.added_ms, id, c], |r| r.get(0)),
            _ => self
                .conn
                .query_row(&sql, params![it.added_ms, id], |r| r.get(0)),
        }
        .map_err(classify)?;
        Ok(Some(n as usize))
    }

    /// How many items there are, in total, in Unsorted and in each collection.
    pub fn box_counts(&self) -> Result<BoxCounts, Error> {
        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM box_items", [], |r| r.get(0))
            .map_err(classify)?;
        let unsorted: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM box_items WHERE collection_id IS NULL",
                [],
                |r| r.get(0),
            )
            .map_err(classify)?;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT c.id, (SELECT COUNT(*) FROM box_items b WHERE b.collection_id = c.id) \
                 FROM collections c ORDER BY c.position",
            )
            .map_err(classify)?;
        let per_collection = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(classify)?
            .collect::<Result<_, _>>()
            .map_err(classify)?;
        Ok(BoxCounts {
            total,
            unsorted,
            per_collection,
        })
    }

    /// Every stored file name some row points to (to find the ones nothing points to).
    pub fn box_files(&self) -> Result<HashSet<String>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT image, file_name FROM box_items")
            .map_err(classify)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(classify)?;
        let mut out = HashSet::new();
        for row in rows {
            let (a, b) = row.map_err(classify)?;
            for n in [a, b] {
                if !n.is_empty() {
                    out.insert(n);
                }
            }
        }
        Ok(out)
    }

    // ------------------------------------------------------------ collections

    pub fn collections(&self) -> Result<Vec<CollectionRow>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM collections ORDER BY position")
            .map_err(classify)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(CollectionRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })
            .map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// A new collection at the end. Returns its id.
    pub fn collection_create(&self, name: &str) -> Result<i64, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM collections", [], |r| r.get(0))
            .map_err(classify)?;
        tx.execute(
            "INSERT INTO collections (name, position) VALUES (?1, ?2)",
            params![name, count],
        )
        .map_err(classify)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(classify)?;
        Ok(id)
    }

    pub fn collection_rename(&self, id: i64, name: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "UPDATE collections SET name = ?2 WHERE id = ?1",
                params![id, name],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// Delete a collection; its items become Unsorted. Returns the collection, the place it had
    /// and the ids of the items that were in it, to put them all back.
    pub fn collection_delete(
        &self,
        id: i64,
    ) -> Result<Option<(CollectionRow, usize, Vec<i64>)>, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let found = tx.query_row(
            "SELECT id, name, position FROM collections WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    CollectionRow {
                        id: r.get(0)?,
                        name: r.get(1)?,
                    },
                    r.get::<_, i64>(2)? as usize,
                ))
            },
        );
        let (row, pos) = match found {
            Ok(x) => x,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(classify(e)),
        };
        let ids: Vec<i64> = {
            let mut stmt = tx
                .prepare("SELECT id FROM box_items WHERE collection_id = ?1")
                .map_err(classify)?;
            stmt.query_map([id], |r| r.get(0))
                .map_err(classify)?
                .collect::<Result<_, _>>()
                .map_err(classify)?
        };
        tx.execute(
            "UPDATE box_items SET collection_id = NULL WHERE collection_id = ?1",
            [id],
        )
        .map_err(classify)?;
        tx.execute("DELETE FROM collections WHERE id = ?1", [id])
            .map_err(classify)?;
        tx.execute(
            "UPDATE collections SET position = position - 1 WHERE position > ?1",
            [pos as i64],
        )
        .map_err(classify)?;
        tx.commit().map_err(classify)?;
        Ok(Some((row, pos, ids)))
    }

    /// Put a deleted collection back at `pos` with its old id, and its items into it again
    /// (those that still exist and are still Unsorted).
    pub fn collection_restore(
        &self,
        row: &CollectionRow,
        pos: usize,
        items: &[i64],
    ) -> Result<(), Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM collections", [], |r| r.get(0))
            .map_err(classify)?;
        let pos = (pos as i64).min(count);
        tx.execute(
            "UPDATE collections SET position = position + 1 WHERE position >= ?1",
            [pos],
        )
        .map_err(classify)?;
        tx.execute(
            "INSERT INTO collections (id, name, position) VALUES (?1, ?2, ?3)",
            params![row.id, row.name, pos],
        )
        .map_err(classify)?;
        for it in items {
            tx.execute(
                "UPDATE box_items SET collection_id = ?1 WHERE id = ?2 AND collection_id IS NULL",
                params![row.id, it],
            )
            .map_err(classify)?;
        }
        tx.commit().map_err(classify)
    }

    /// Move a collection to index `to` (clamped), the others close the gap and open the slot.
    pub fn collection_move(&self, id: i64, to: usize) -> Result<(), Error> {
        let mut ids: Vec<i64> = self.collections()?.into_iter().map(|c| c.id).collect();
        let Some(from) = ids.iter().position(|x| *x == id) else {
            return Ok(());
        };
        let moved = ids.remove(from);
        ids.insert(to.min(ids.len()), moved);
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE collections SET position = ?1 WHERE id = ?2",
                params![i as i64, id],
            )
            .map_err(classify)?;
        }
        tx.commit().map_err(classify)
    }
}
