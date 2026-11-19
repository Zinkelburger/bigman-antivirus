-- Schema version 3: export records that are not timeline rows (started, stopped,
-- settings changed), kept until every export sink has them. Timeline rows are
-- exported straight from events; each sink's cursor lives in settings.
CREATE TABLE export_outbox (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    line TEXT NOT NULL
);
