-- Schema version 3: what needs your attention. An item is what the timeline
-- folds together, one source and key. It is open while it has an entry rated
-- Review or High with an id above closed_through.
CREATE TABLE attention (
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    -- The newest entry id the last closing covered; 0 while it was never closed
    -- or after it was reopened.
    closed_through INTEGER NOT NULL DEFAULT 0,
    -- The entry a notification was last sent for. Above closed_through means
    -- this opening was already announced.
    notified_through INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (source, key)
);

-- Every closing and reopening, in order: who decided, with which verb, when.
CREATE TABLE closings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    verb TEXT NOT NULL,
    reopen INTEGER NOT NULL,
    by TEXT NOT NULL,
    through INTEGER NOT NULL,
    subject TEXT NOT NULL
);
CREATE INDEX closings_item ON closings(source, key, id);

-- The newest Review or High entry of each item, without reading Info entries.
CREATE INDEX events_attention ON events(source, key, id) WHERE severity != 'info';

-- Before this version "Mark all as seen" was the only way to deal with entries.
-- Entries marked seen that way stay dealt with; they count again if they recur.
-- Every existing item counts as announced, so upgrading sends no notifications.
INSERT INTO attention (source, key, closed_through, notified_through)
SELECT source, key,
       coalesce(max(CASE WHEN id <= coalesce((SELECT CAST(value AS INTEGER) FROM settings
                                              WHERE key = 'activity.seen_through'), 0)
                         THEN id END), 0),
       max(id)
FROM events WHERE severity != 'info' GROUP BY source, key;

INSERT INTO closings (at, source, key, verb, reopen, by, through, subject)
SELECT CAST(strftime('%s', 'now') AS INTEGER), source, key, 'seen', 0, 'bigmand',
       closed_through, 'Marked as seen in Activity before this version'
FROM attention WHERE closed_through > 0 ORDER BY closed_through;
