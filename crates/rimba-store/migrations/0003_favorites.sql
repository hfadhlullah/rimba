-- Favorites: sites kept in the sidebar grid, in order. Each is its own tab while loaded; only
-- its address, name and icon are kept here. AUTOINCREMENT: an id is never reused, so Undo can
-- put a removed favorite back under its old id. Which one was shown at quit is in ui_state.
CREATE TABLE favorites (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    position INTEGER NOT NULL,
    url      TEXT    NOT NULL,
    title    TEXT    NOT NULL DEFAULT '',
    favicon  TEXT    NOT NULL DEFAULT ''
);
