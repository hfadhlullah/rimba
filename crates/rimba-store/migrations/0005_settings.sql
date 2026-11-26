-- Settings: one row per key that is not at its default (theme, search, adblock, fav_in_bar; the
-- allowed values are checked in `settings.rs`), and the sites where ad blocking is off.
-- `adblock_allow.host` is stored lowercase, without a port.
CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE adblock_allow (
    host TEXT PRIMARY KEY
);
