-- Schema version 5: the newest timeline entry when each queued export record
-- was made, so a sink is sent entries and queued records in the order they
-- happened: entries recorded before `stopped` go out before it, `started`
-- before the entries of its run, a closing after the entry it covers. Records
-- queued before this version count as coming before every entry.
ALTER TABLE export_outbox ADD COLUMN after_event INTEGER NOT NULL DEFAULT 0;
