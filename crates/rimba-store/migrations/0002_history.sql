-- Pages visited: one row per address, with a full-text index (trigram: any 3 letters of the
-- title or address match) kept in step by triggers. The host is stored without "www." so a
-- short query can use an index.
CREATE TABLE history (
    id          INTEGER PRIMARY KEY,
    url         TEXT    NOT NULL UNIQUE,
    host        TEXT    NOT NULL DEFAULT '',
    title       TEXT    NOT NULL DEFAULT '',
    visit_count INTEGER NOT NULL DEFAULT 1,
    typed_count INTEGER NOT NULL DEFAULT 0,
    first_visit INTEGER NOT NULL,
    last_visit  INTEGER NOT NULL
);
CREATE INDEX history_host ON history (host COLLATE NOCASE);
CREATE INDEX history_recent ON history (last_visit);

CREATE VIRTUAL TABLE history_fts USING fts5(
    title, url, content = 'history', content_rowid = 'id', tokenize = 'trigram'
);
CREATE TRIGGER history_ai AFTER INSERT ON history BEGIN
    INSERT INTO history_fts (rowid, title, url) VALUES (new.id, new.title, new.url);
END;
CREATE TRIGGER history_ad AFTER DELETE ON history BEGIN
    INSERT INTO history_fts (history_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.url);
END;
CREATE TRIGGER history_au AFTER UPDATE OF title, url ON history
WHEN old.title IS NOT new.title OR old.url IS NOT new.url BEGIN
    INSERT INTO history_fts (history_fts, rowid, title, url) VALUES ('delete', old.id, old.title, old.url);
    INSERT INTO history_fts (rowid, title, url) VALUES (new.id, new.title, new.url);
END;
