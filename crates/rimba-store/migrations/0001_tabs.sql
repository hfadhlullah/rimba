-- Tabs of the one window, in order, and small interface state (the pinned sidebar).
CREATE TABLE tabs (
    id       INTEGER PRIMARY KEY,
    position INTEGER NOT NULL,
    url      TEXT    NOT NULL,
    title    TEXT    NOT NULL DEFAULT '',
    favicon  TEXT    NOT NULL DEFAULT '',
    active   INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE ui_state (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
