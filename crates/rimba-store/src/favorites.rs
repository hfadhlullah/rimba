//! Favorites: the tile grid in the sidebar (`migrations/0003_favorites.sql`). Positions are
//! kept dense (0, 1, 2 ...) after every change, so a position is also an index.

use super::{Error, Store, classify};
use rusqlite::params;

/// One favorite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FavoriteRow {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub favicon: String,
}

impl Store {
    /// Favorites in order.
    pub fn favorites(&self) -> Result<Vec<FavoriteRow>, Error> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, url, title, favicon FROM favorites ORDER BY position")
            .map_err(classify)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(FavoriteRow {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    favicon: r.get(3)?,
                })
            })
            .map_err(classify)?;
        rows.collect::<Result<_, _>>().map_err(classify)
    }

    /// Add a favorite at `pos` (clamped to the end); the ones from there on move down. Returns
    /// its id.
    pub fn favorite_insert(
        &self,
        pos: usize,
        url: &str,
        title: &str,
        favicon: &str,
    ) -> Result<i64, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM favorites", [], |r| r.get(0))
            .map_err(classify)?;
        let pos = (pos as i64).min(count);
        tx.execute(
            "UPDATE favorites SET position = position + 1 WHERE position >= ?1",
            [pos],
        )
        .map_err(classify)?;
        tx.execute(
            "INSERT INTO favorites (position, url, title, favicon) VALUES (?1, ?2, ?3, ?4)",
            params![pos, url, title, favicon],
        )
        .map_err(classify)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(classify)?;
        Ok(id)
    }

    /// Remove a favorite. Returns its row and the position it had, to put it back.
    pub fn favorite_remove(&self, id: i64) -> Result<Option<(FavoriteRow, usize)>, Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let found = tx.query_row(
            "SELECT id, url, title, favicon, position FROM favorites WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    FavoriteRow {
                        id: r.get(0)?,
                        url: r.get(1)?,
                        title: r.get(2)?,
                        favicon: r.get(3)?,
                    },
                    r.get::<_, i64>(4)? as usize,
                ))
            },
        );
        let (row, pos) = match found {
            Ok(x) => x,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(classify(e)),
        };
        tx.execute("DELETE FROM favorites WHERE id = ?1", [id])
            .map_err(classify)?;
        tx.execute(
            "UPDATE favorites SET position = position - 1 WHERE position > ?1",
            [pos as i64],
        )
        .map_err(classify)?;
        tx.commit().map_err(classify)?;
        Ok(Some((row, pos)))
    }

    /// Put a removed favorite back at `pos` with its old id, so a tab that belongs to it still
    /// does. A row with that id existing already is an error.
    pub fn favorite_restore(&self, row: &FavoriteRow, pos: usize) -> Result<(), Error> {
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        let count: i64 = tx
            .query_row("SELECT COUNT(*) FROM favorites", [], |r| r.get(0))
            .map_err(classify)?;
        let pos = (pos as i64).min(count);
        tx.execute(
            "UPDATE favorites SET position = position + 1 WHERE position >= ?1",
            [pos],
        )
        .map_err(classify)?;
        tx.execute(
            "INSERT INTO favorites (id, position, url, title, favicon) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![row.id, pos, row.url, row.title, row.favicon],
        )
        .map_err(classify)?;
        tx.commit().map_err(classify)
    }

    /// Move a favorite to index `to` (clamped), the others close the gap and open the slot.
    pub fn favorite_move(&self, id: i64, to: usize) -> Result<(), Error> {
        let mut ids: Vec<i64> = self.favorites()?.into_iter().map(|f| f.id).collect();
        let Some(from) = ids.iter().position(|x| *x == id) else {
            return Ok(());
        };
        let moved = ids.remove(from);
        ids.insert(to.min(ids.len()), moved);
        let tx = self.conn.unchecked_transaction().map_err(classify)?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE favorites SET position = ?1 WHERE id = ?2",
                params![i as i64, id],
            )
            .map_err(classify)?;
        }
        tx.commit().map_err(classify)
    }

    /// The name and icon a loaded favorite's page gave it. An empty value is left as it was.
    pub fn favorite_set_title_icon(
        &self,
        id: i64,
        title: &str,
        favicon: &str,
    ) -> Result<(), Error> {
        self.conn
            .execute(
                "UPDATE favorites SET title = CASE WHEN ?2 = '' THEN title ELSE ?2 END, \
                 favicon = CASE WHEN ?3 = '' THEN favicon ELSE ?3 END WHERE id = ?1",
                params![id, title, favicon],
            )
            .map(|_| ())
            .map_err(classify)
    }

    /// A favorite opens at `url` from now on.
    pub fn favorite_set_url(&self, id: i64, url: &str) -> Result<(), Error> {
        self.conn
            .execute(
                "UPDATE favorites SET url = ?2 WHERE id = ?1",
                params![id, url],
            )
            .map(|_| ())
            .map_err(classify)
    }
}
