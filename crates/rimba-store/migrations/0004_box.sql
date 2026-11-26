-- The Box: things saved while browsing (pictures, links, quotes, pages, files) and the
-- collections they can be sorted into. "Unsorted" is not a row: it is an item with no
-- collection. AUTOINCREMENT on both: an id is never reused, so Undo can put a removed item or
-- collection back under its old id. `image` and `file_name` are names of files in the private
-- `box/` folder next to this database (a picture and a copy of a dropped file); `title` of a
-- file item is the name it had when it was dropped.
CREATE TABLE collections (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    name     TEXT    NOT NULL,
    position INTEGER NOT NULL
);

CREATE TABLE box_items (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    kind          TEXT    NOT NULL,
    title         TEXT    NOT NULL DEFAULT '',
    url           TEXT    NOT NULL DEFAULT '',
    text          TEXT    NOT NULL DEFAULT '',
    source_host   TEXT    NOT NULL DEFAULT '',
    image         TEXT    NOT NULL DEFAULT '',
    file_name     TEXT    NOT NULL DEFAULT '',
    file_size     INTEGER NOT NULL DEFAULT 0,
    collection_id INTEGER,
    added_ms      INTEGER NOT NULL
);

CREATE INDEX box_items_by_added ON box_items (added_ms DESC, id DESC);
CREATE INDEX box_items_by_collection ON box_items (collection_id, added_ms DESC, id DESC);
