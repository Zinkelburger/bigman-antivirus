//! The daemon's SQLite store: timeline events with first-seen counts, throughput
//! samples, receipts and settings. Only bigmand opens it; clients ask the daemon.
use crate::model::{
    clean, Attention, Closing, Coverage, Event, Flow, FlowSample, Link, Observation, ProgramSeries,
    ProgramTotal, Sample, Severity, SourceId, TrafficReport, Verb,
};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::{path::Path, sync::Mutex};

/// Forward-only migrations, applied in order. Never edit a shipped one.
const MIGRATIONS: &[&str] = &[
    include_str!("migrations/0001_initial.sql"),
    include_str!("migrations/0002_traffic.sql"),
    include_str!("migrations/0003_export.sql"),
    include_str!("migrations/0004_attention.sql"),
    include_str!("migrations/0005_export_order.sql"),
];

/// A table each migration from 3 on creates, checked whenever the store opens.
/// Two development branches each numbered their first migration 3 (the export
/// queue and the attention tables) and the version number is all `schema_version`
/// keeps, so a store one of those builds wrote could otherwise be taken for
/// another schema and migrated wrongly. No release shipped either.
const MIGRATION_TABLES: &[(u32, &str)] = &[(3, "export_outbox"), (4, "attention"), (4, "closings")];

/// How many program, address and port combinations a traffic report lists.
pub const FLOW_LIMIT: usize = 2_000;
/// How many programs a traffic report gives a series of their own.
pub const SERIES_PROGRAMS: usize = 8;
/// Traffic rows become minute sums after two hours and hour sums after two days,
/// and go after thirty days.
const TRAFFIC_AGES: [(i64, i64, i64); 2] = [(5, 60, 7_200), (60, 3_600, 2 * 86_400)];
const TRAFFIC_KEPT: i64 = 30 * 86_400;

pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

pub struct Db {
    conn: Mutex<Connection>,
}

/// Which events to return, newest first.
#[derive(Debug, Clone, Default)]
pub struct EventQuery {
    pub since: u64,
    pub until: Option<u64>,
    pub sources: Vec<SourceId>,
    pub limit: u32,
}

fn severity_str(s: Severity) -> &'static str {
    match s {
        Severity::Info => "info",
        Severity::Review => "review",
        Severity::High => "high",
    }
}

fn severity_parse(s: &str) -> Severity {
    match s {
        "high" => Severity::High,
        "review" => Severity::Review,
        _ => Severity::Info,
    }
}

/// A source or verb this version has no name for: a newer Bigman wrote the
/// row. It is never read as another one (an unknown verb is not "marked as
/// reviewed", an unknown source is not "imported"): lists leave the row out
/// (`known`), and a read of that one row fails.
fn not_known(column: usize, value: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("\"{value}\" is not known to this version of Bigman").into(),
    )
}

/// The rows this version understands; see `not_known`.
fn known<T>(rows: impl Iterator<Item = rusqlite::Result<T>>) -> rusqlite::Result<Vec<T>> {
    rows.filter(|r| !matches!(r, Err(rusqlite::Error::FromSqlConversionFailure(..))))
        .collect()
}

/// `source IN (…)` over the sources this version knows, for queries whose
/// LIMIT must count only rows that `known` keeps.
fn known_sources() -> &'static str {
    static SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let names: Vec<String> = crate::model::ALL_SOURCES
            .iter()
            .map(|s| format!("'{}'", s.as_str()))
            .collect();
        format!("source IN ({})", names.join(","))
    });
    &SQL
}

fn event_from_row(row: &rusqlite::Row) -> rusqlite::Result<Event> {
    let source: String = row.get(2)?;
    let link: Option<String> = row.get(10)?;
    Ok(Event {
        id: row.get(0)?,
        at: row.get::<_, i64>(1)? as u64,
        source: SourceId::parse(&source).ok_or_else(|| not_known(2, &source))?,
        key: row.get(3)?,
        rule: row.get(4)?,
        severity: severity_parse(&row.get::<_, String>(5)?),
        summary: row.get(6)?,
        evidence: row.get(7)?,
        seen_before: row.get::<_, i64>(8)? as u32,
        first_at: row.get::<_, i64>(9)? as u64,
        link: link.and_then(|l| serde_json::from_str::<Link>(&l).ok()),
    })
}

/// Every item with a Review or High entry, with its newest such entry.
const ITEMS: &str = "SELECT source, key, max(id) AS last FROM events
                     WHERE severity != 'info' GROUP BY source, key";

const CLOSING_COLUMNS: &str = "id, at, source, key, verb, reopen, by, through, subject";

fn closing_from_row(row: &rusqlite::Row) -> rusqlite::Result<Closing> {
    let source: String = row.get(2)?;
    let verb: String = row.get(4)?;
    Ok(Closing {
        id: row.get(0)?,
        at: row.get::<_, i64>(1)? as u64,
        source: SourceId::parse(&source).ok_or_else(|| not_known(2, &source))?,
        key: row.get(3)?,
        verb: Verb::parse(&verb).ok_or_else(|| not_known(4, &verb))?,
        reopen: row.get(5)?,
        by: row.get(6)?,
        through: row.get(7)?,
        subject: row.get(8)?,
    })
}

/// The newest Review or High entry of an item, if it has one.
fn item_last(conn: &Connection, source: SourceId, key: &str) -> Result<Option<i64>> {
    Ok(conn.query_row(
        "SELECT max(id) FROM events WHERE severity != 'info' AND source = ?1 AND key = ?2",
        params![source.as_str(), key],
        |r| r.get(0),
    )?)
}

/// A queued export record, as `Db::queued_after` reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub id: i64,
    /// The newest event when it was queued: events up to this one go out first.
    pub after_event: i64,
    pub line: String,
}

/// A new row in the export queue, its line filled in by the caller, with the
/// newest event now.
fn insert_queued(conn: &Connection, at: u64) -> Result<i64> {
    conn.execute(
        "INSERT INTO export_outbox (at, line, after_event)
         VALUES (?1, '', (SELECT coalesce(max(id), 0) FROM events))",
        [at as i64],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The newest Review or High entry of an item numbered `through` or lower
/// (any, when `through` is 0).
fn item_entry(
    conn: &Connection,
    source: SourceId,
    key: &str,
    through: i64,
) -> Result<Option<Event>> {
    Ok(conn
        .query_row(
            "SELECT id, at, source, key, rule, severity, summary, evidence, seen_before, first_at, link
             FROM events WHERE source = ?1 AND key = ?2 AND severity != 'info'
               AND (?3 = 0 OR id <= ?3)
             ORDER BY id DESC LIMIT 1",
            params![source.as_str(), key, through],
            event_from_row,
        )
        .optional()?)
}

fn closed_through(conn: &Connection, source: SourceId, key: &str) -> Result<i64> {
    Ok(conn
        .query_row(
            "SELECT closed_through FROM attention WHERE source = ?1 AND key = ?2",
            params![source.as_str(), key],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

#[allow(clippy::too_many_arguments)]
fn log_closing(
    conn: &Connection,
    at: u64,
    source: SourceId,
    key: &str,
    verb: Verb,
    reopen: bool,
    by: &str,
    through: i64,
    subject: &str,
) -> Result<Closing> {
    conn.execute(
        "INSERT INTO closings (at, source, key, verb, reopen, by, through, subject)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            at as i64,
            source.as_str(),
            key,
            verb.as_str(),
            reopen,
            by,
            through,
            subject
        ],
    )?;
    Ok(Closing {
        id: conn.last_insert_rowid(),
        at,
        source,
        key: key.into(),
        verb,
        reopen,
        by: by.into(),
        through,
        subject: subject.into(),
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn =
            Connection::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
        let db = Db {
            conn: Mutex::new(conn),
        };
        let opened = (|| -> Result<()> {
            let conn = db.lock();
            conn.pragma_update(None, "journal_mode", "WAL")?;
            // With WAL, NORMAL cannot damage the store; a power cut can lose the
            // last moments of history. FULL made every one-second sample wait
            // for the disk.
            conn.pragma_update(None, "synchronous", "NORMAL")?;
            conn.pragma_update(None, "foreign_keys", "ON")?;
            drop(conn);
            db.migrate(path)
        })();
        opened.map_err(|e| {
            let damaged = e.chain().any(|c| {
                c.downcast_ref::<rusqlite::Error>().is_some_and(|r| {
                    matches!(
                        r.sqlite_error_code(),
                        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
                    )
                })
            });
            let file = path.display();
            if damaged {
                e.context(format!("The event store {file} is damaged. Stop bigmand, move {file}, {file}-wal and {file}-shm aside, and bigmand starts a new store"))
            } else {
                e.context(format!("Cannot use the event store {file}"))
            }
        })?;
        Ok(db)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn migrate(&self, path: &Path) -> Result<()> {
        let mut conn = self.lock();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL)")?;
        let current: u32 = conn
            .query_row("SELECT max(version) FROM schema_version", [], |r| {
                r.get::<_, Option<u32>>(0)
            })?
            .unwrap_or(0);
        if current > SCHEMA_VERSION {
            bail!("The event store was written by a newer Bigman (schema {current}); this version understands up to {SCHEMA_VERSION}");
        }
        for &(version, table) in MIGRATION_TABLES.iter().filter(|(v, _)| *v <= current) {
            let present: i64 = conn.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                [table],
                |r| r.get(0),
            )?;
            if present == 0 {
                let file = path.display();
                bail!("The event store says it is at schema {current}, but the {table} table that schema {version} adds is missing. A development build that numbered its migrations differently wrote it. Stop bigmand, move {file}, {file}-wal and {file}-shm aside (the last two are there only while the store is in use), and bigmand starts a new store");
            }
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(current as usize) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [index as u32 + 1],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .lock()
            .query_row("SELECT max(version) FROM schema_version", [], |r| r.get(0))?)
    }

    /// Numbers an observation and counts how often its key was seen before.
    pub fn record(&self, o: &Observation) -> Result<Event> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let previous: Option<(i64, i64)> = tx
            .query_row(
                "SELECT count, first_at FROM first_seen WHERE key = ?1",
                [&o.key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (seen_before, first_at) = previous.unwrap_or((0, o.at as i64));
        tx.execute(
            "INSERT INTO first_seen (key, source, first_at, count) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(key) DO UPDATE SET count = count + 1",
            params![o.key, o.source.as_str(), first_at],
        )?;
        let link = o.link.as_ref().map(serde_json::to_string).transpose()?;
        let evidence = clean(&o.evidence);
        let summary = clean(&o.summary);
        tx.execute(
            "INSERT INTO events (at, source, key, rule, severity, summary, evidence, seen_before, first_at, link)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![o.at as i64, o.source.as_str(), o.key, o.rule, severity_str(o.severity), summary, evidence, seen_before, first_at, link],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Event {
            id,
            at: o.at,
            source: o.source,
            key: o.key.clone(),
            rule: o.rule.clone(),
            severity: o.severity,
            summary,
            evidence,
            seen_before: seen_before as u32,
            first_at: first_at as u64,
            link: o.link.clone(),
        })
    }

    /// Counts a sighting of `key` without adding a timeline row, for things noticed
    /// alongside another entry (a new program's first address range).
    pub fn touch(&self, key: &str, source: SourceId, at: u64) -> Result<()> {
        self.lock().execute(
            "INSERT INTO first_seen (key, source, first_at, count) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(key) DO UPDATE SET count = count + 1",
            params![key, source.as_str(), at as i64],
        )?;
        Ok(())
    }

    /// Whether a key has ever been recorded, without recording it.
    pub fn seen(&self, key: &str) -> Result<bool> {
        Ok(self
            .lock()
            .query_row("SELECT 1 FROM first_seen WHERE key = ?1", [key], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn events(&self, q: &EventQuery) -> Result<Vec<Event>> {
        let conn = self.lock();
        // Source names are our own enum's, so they are safe to inline as literals.
        let filter = if q.sources.is_empty() {
            String::new()
        } else {
            let names: Vec<String> = q
                .sources
                .iter()
                .map(|s| format!("'{}'", s.as_str()))
                .collect();
            format!("AND source IN ({})", names.join(","))
        };
        let mut stmt = conn.prepare(&format!(
            "SELECT id, at, source, key, rule, severity, summary, evidence, seen_before, first_at, link
             FROM events WHERE at >= ?1 AND at <= ?2 {filter} ORDER BY at DESC, id DESC LIMIT ?3"
        ))?;
        let rows = stmt.query_map(
            params![
                q.since as i64,
                q.until.map_or(i64::MAX, |u| u as i64),
                q.limit.max(1) as i64
            ],
            event_from_row,
        )?;
        Ok(known(rows)?)
    }

    /// Events numbered after `after`, oldest first: what an export sink has not
    /// had yet. Ids only grow, and every observation including a repeat is a row.
    pub fn events_after(&self, after: i64, limit: u32) -> Result<Vec<Event>> {
        self.events_between(after, i64::MAX, limit)
    }

    /// Events numbered after `after` and up to `through`, oldest first.
    pub fn events_between(&self, after: i64, through: i64, limit: u32) -> Result<Vec<Event>> {
        let conn = self.lock();
        // Only sources this version knows, so a batch is never all rows it
        // would leave out and an export position always moves on.
        let mut stmt = conn.prepare(&format!(
            "SELECT id, at, source, key, rule, severity, summary, evidence, seen_before, first_at, link
             FROM events WHERE id > ?1 AND id <= ?2 AND {} ORDER BY id LIMIT ?3",
            known_sources()
        ))?;
        let rows = stmt.query_map(params![after, through, limit.max(1) as i64], event_from_row)?;
        Ok(known(rows)?)
    }

    /// The newest event's id, if there is any event.
    pub fn last_event_id(&self) -> Result<Option<i64>> {
        Ok(self
            .lock()
            .query_row("SELECT max(id) FROM events", [], |r| r.get(0))?)
    }

    /// How many events are numbered after `after`.
    pub fn count_events_after(&self, after: i64) -> Result<u64> {
        Ok(self
            .lock()
            .query_row("SELECT count(*) FROM events WHERE id > ?1", [after], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// Queues one export record. `line` gets the row id, which the record's own
    /// id is built from, and returns the JSON line to keep. The newest event at
    /// this moment is kept with it, so it is sent after every event before it.
    pub fn queue_export(&self, at: u64, line: impl FnOnce(i64) -> String) -> Result<i64> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let id = insert_queued(&tx, at)?;
        tx.execute(
            "UPDATE export_outbox SET line = ?1 WHERE id = ?2",
            params![line(id), id],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Queued export records numbered after `after`, oldest first.
    pub fn export_after(&self, after: i64, limit: u32) -> Result<Vec<(i64, String)>> {
        Ok(self
            .queued_after(after, limit)?
            .into_iter()
            .map(|q| (q.id, q.line))
            .collect())
    }

    /// Queued export records numbered after `after`, oldest first, each with
    /// the newest event there was when it was queued.
    pub fn queued_after(&self, after: i64, limit: u32) -> Result<Vec<Queued>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, after_event, line FROM export_outbox WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![after, limit.max(1) as i64], |r| {
            Ok(Queued {
                id: r.get(0)?,
                after_event: r.get(1)?,
                line: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The highest export record number ever given out, even if since removed.
    pub fn last_export_id(&self) -> Result<i64> {
        Ok(self
            .lock()
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name = 'export_outbox'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    /// Drops queued records every sink has had (through `through`), and any
    /// older than `before`, so a sink that stays broken cannot grow the queue
    /// without bound.
    pub fn prune_export(&self, through: i64, before: u64) -> Result<()> {
        self.lock().execute(
            "DELETE FROM export_outbox WHERE id <= ?1 OR at < ?2",
            params![through, before as i64],
        )?;
        Ok(())
    }

    /// When `key` was first seen, if ever.
    pub fn first_at(&self, key: &str) -> Result<Option<u64>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT first_at FROM first_seen WHERE key = ?1",
                [key],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|at| at as u64))
    }

    /// How many items are open, how many of those are rated High, and how many
    /// are ones to look at first. An item is
    /// one source and key; it is open while its newest Review or High entry is
    /// newer than its last closing.
    pub fn attention(&self) -> Result<Attention> {
        let first = crate::notify::IMPORTANT
            .map(|r| format!("'{r}'"))
            .join(", ");
        let (open, high, important) = self.lock().query_row(
            &format!(
                "SELECT count(*), coalesce(sum(e.severity = 'high'), 0),
                        coalesce(sum(coalesce(e.rule IN ({first}), 0)), 0) FROM ({ITEMS}) i
                 JOIN events e ON e.id = i.last
                 LEFT JOIN attention a ON a.source = i.source AND a.key = i.key
                 WHERE coalesce(a.closed_through, 0) < i.last"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(Attention {
            open,
            high,
            important,
        })
    }

    /// The newest Review or High entry of every open item: High first, then newest.
    pub fn open_items(&self) -> Result<Vec<Event>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT e.id, e.at, e.source, e.key, e.rule, e.severity, e.summary, e.evidence,
                    e.seen_before, e.first_at, e.link
             FROM ({ITEMS}) i
             JOIN events e ON e.id = i.last
             LEFT JOIN attention a ON a.source = i.source AND a.key = i.key
             WHERE coalesce(a.closed_through, 0) < i.last
             ORDER BY e.severity = 'high' DESC, e.at DESC, e.id DESC"
        ))?;
        let rows = stmt.query_map([], event_from_row)?;
        Ok(known(rows)?)
    }

    /// The id of an item's newest Review or High entry, if it has one.
    pub fn last_entry(&self, source: SourceId, key: &str) -> Result<Option<i64>> {
        item_last(&self.lock(), source, key)
    }

    /// When an entry was made (its `at`, Unix seconds).
    pub fn entry_at(&self, id: i64) -> Result<Option<u64>> {
        Ok(self
            .lock()
            .query_row("SELECT at FROM events WHERE id = ?1", [id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .map(|at| at as u64))
    }

    /// The id of the newest Review or High entry that links to this report or receipt.
    pub fn last_linking(&self, link: &Link) -> Result<Option<i64>> {
        Ok(self.lock().query_row(
            "SELECT max(id) FROM events WHERE severity != 'info' AND link = ?1",
            [serde_json::to_string(link)?],
            |r| r.get(0),
        )?)
    }

    /// Whether this item is open now.
    pub fn is_open(&self, source: SourceId, key: &str) -> Result<bool> {
        let conn = self.lock();
        let last = item_last(&conn, source, key)?;
        Ok(last.is_some_and(|last| closed_through(&conn, source, key).unwrap_or(0) < last))
    }

    /// Closes an item with a verb: everything up to its newest Review or High
    /// entry counts as dealt with. Nothing happens to an item that is already
    /// closed or has no such entry. Only bigmand's single closing function calls
    /// this, so every closing is also recorded there.
    pub fn close(
        &self,
        source: SourceId,
        key: &str,
        verb: Verb,
        by: &str,
        subject: &str,
        at: u64,
    ) -> Result<Option<Closing>> {
        self.close_through(source, key, verb, by, subject, at, None)
    }

    /// Like `close`, covering entries only up to `through` when given: the
    /// newest one the person was shown. One that arrived after it keeps the
    /// item open.
    #[allow(clippy::too_many_arguments)]
    pub fn close_through(
        &self,
        source: SourceId,
        key: &str,
        verb: Verb,
        by: &str,
        subject: &str,
        at: u64,
        through: Option<i64>,
    ) -> Result<Option<Closing>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let Some(newest) = item_last(&tx, source, key)? else {
            return Ok(None);
        };
        let last = through.map_or(newest, |t| t.min(newest));
        if closed_through(&tx, source, key)? >= last {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO attention (source, key, closed_through) VALUES (?1, ?2, ?3)
             ON CONFLICT(source, key) DO UPDATE SET closed_through = excluded.closed_through",
            params![source.as_str(), key, last],
        )?;
        let closing = log_closing(&tx, at, source, key, verb, false, by, last, subject)?;
        tx.commit()?;
        Ok(Some(closing))
    }

    /// Opens a closed item again, when the decision behind its closing is taken
    /// back. The person did that themselves, so it is not announced again.
    pub fn reopen(
        &self,
        source: SourceId,
        key: &str,
        verb: Verb,
        by: &str,
        subject: &str,
        at: u64,
    ) -> Result<Option<Closing>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let Some(last) = item_last(&tx, source, key)? else {
            return Ok(None);
        };
        if closed_through(&tx, source, key)? < last {
            return Ok(None);
        }
        tx.execute(
            "UPDATE attention SET closed_through = 0, notified_through = max(notified_through, ?3)
             WHERE source = ?1 AND key = ?2",
            params![source.as_str(), key, last],
        )?;
        // `through` names the entry that is open again, so a forwarded reopening
        // points at what the person has to look at once more.
        let closing = log_closing(&tx, at, source, key, verb, true, by, last, subject)?;
        tx.commit()?;
        Ok(Some(closing))
    }

    /// The newest closing or reopening of an item.
    pub fn last_closing(&self, source: SourceId, key: &str) -> Result<Option<Closing>> {
        Ok(self
            .lock()
            .query_row(
                &format!(
                    "SELECT {CLOSING_COLUMNS} FROM closings WHERE source = ?1 AND key = ?2
                     ORDER BY id DESC LIMIT 1"
                ),
                params![source.as_str(), key],
                closing_from_row,
            )
            .optional()?)
    }

    /// Closings and reopenings after `after`, oldest first: the record of what
    /// people decided, for anything that forwards it elsewhere.
    pub fn closings(&self, after: i64, limit: u32) -> Result<Vec<Closing>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CLOSING_COLUMNS} FROM closings WHERE id > ?1 ORDER BY id LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![after, limit.max(1)], closing_from_row)?;
        Ok(known(rows)?)
    }

    /// The newest closings and reopenings first, for Activity › Decisions.
    pub fn recent_closings(&self, limit: u32) -> Result<Vec<Closing>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {CLOSING_COLUMNS} FROM closings ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit.max(1)], closing_from_row)?;
        Ok(known(rows)?)
    }

    /// The newest Review or High entry of an item numbered `through` or lower
    /// (any, when `through` is 0): what a closing covered.
    pub fn item_entry(&self, source: SourceId, key: &str, through: i64) -> Result<Option<Event>> {
        item_entry(&self.lock(), source, key, through)
    }

    /// Moves closings recorded after the position saved under `position` into
    /// the export queue, one queued record each (`line` gets the closing, the
    /// entry it covered and the record number), and moves the position past
    /// them, all in one transaction: a closing is queued exactly once, and a
    /// crash leaves it either queued or still waiting. `floor` is the lowest
    /// severity that is sent: a closing or reopening of an item whose entry
    /// is rated below it is passed over like the entry itself was (so is one
    /// whose entry the store no longer has, when only High is sent: its
    /// rating cannot be shown to reach the floor). When `floor` is None
    /// (nothing is sent), or the position was never set (export turned on
    /// for the first time), the position moves to the newest closing without
    /// queuing anything: export starts from now, as it does for timeline
    /// entries. Returns how many were queued.
    pub fn queue_closings(
        &self,
        position: &str,
        floor: Option<Severity>,
        line: impl Fn(&Closing, Option<&Event>, i64) -> String,
    ) -> Result<usize> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let saved: Option<i64> = tx
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                [position],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|v| v.parse().ok());
        let newest: i64 = tx.query_row("SELECT coalesce(max(id), 0) FROM closings", [], |r| {
            r.get(0)
        })?;
        let mut queued = 0;
        let through = match (saved, floor) {
            (Some(after), Some(floor)) => {
                let closings: Vec<Closing> = {
                    let mut stmt = tx.prepare(&format!(
                        "SELECT {CLOSING_COLUMNS} FROM closings WHERE id > ?1 ORDER BY id LIMIT 500"
                    ))?;
                    let rows = stmt.query_map([after], closing_from_row)?;
                    known(rows)?
                };
                // The position moves past every row read, the ones this
                // version leaves out included.
                let read: i64 = tx.query_row(
                    "SELECT coalesce(max(id), ?1) FROM (SELECT id FROM closings WHERE id > ?1 ORDER BY id LIMIT 500)",
                    [after],
                    |r| r.get(0),
                )?;
                for c in &closings {
                    let item = item_entry(&tx, c.source, &c.key, c.through)?;
                    // Every item has an entry rated Review or High, so one the
                    // store no longer has reaches any floor but High.
                    let sent = item
                        .as_ref()
                        .map_or(floor <= Severity::Review, |e| e.severity >= floor);
                    if !sent {
                        continue;
                    }
                    let id = insert_queued(&tx, c.at)?;
                    tx.execute(
                        "UPDATE export_outbox SET line = ?1 WHERE id = ?2",
                        params![line(c, item.as_ref(), id), id],
                    )?;
                    queued += 1;
                }
                read
            }
            _ => newest,
        };
        if saved != Some(through) {
            tx.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![position, through.to_string()],
            )?;
        }
        tx.commit()?;
        Ok(queued)
    }

    /// Items whose newest closing record closed them with `verb`, with the
    /// subject that closing named.
    pub fn closed_with(&self, verb: Verb) -> Result<Vec<(SourceId, String, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT c.source, c.key, c.subject FROM closings c
             WHERE c.verb = ?1 AND c.reopen = 0
               AND c.id = (SELECT max(id) FROM closings WHERE source = c.source AND key = c.key)",
        )?;
        let rows = stmt.query_map([verb.as_str()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        Ok(rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(s, k, subject)| Some((SourceId::parse(&s)?, k, subject)))
            .collect())
    }

    /// Items with a Review or High entry whose key starts with `prefix`.
    pub fn items_with_prefix(&self, source: SourceId, prefix: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT key FROM events
             WHERE severity != 'info' AND source = ?1 AND substr(key, 1, length(?2)) = ?2",
        )?;
        let rows = stmt.query_map(params![source.as_str(), prefix], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Items with a Review or High entry that links to this report or receipt.
    pub fn items_linking(&self, link: &Link) -> Result<Vec<(SourceId, String)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT DISTINCT source, key FROM events WHERE severity != 'info' AND link = ?1",
        )?;
        let rows = stmt.query_map([serde_json::to_string(link)?], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        Ok(rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(s, k)| Some((SourceId::parse(&s)?, k)))
            .collect())
    }

    /// Whether a just-recorded entry should be announced: it is rated Review or
    /// High and its item has not been announced since it last closed. Records
    /// the announcement, so a recurring entry is announced once per opening.
    /// One exception: an entry to look at first (`notify::IMPORTANT`) is announced
    /// although its item is open for something that could wait, which by default
    /// showed nothing: a malware match in a folder whose last scan had a lesser
    /// finding must not pass in silence.
    pub fn announce(&self, e: &Event) -> Result<bool> {
        if e.severity == Severity::Info {
            return Ok(false);
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let (closed, notified): (i64, i64) = tx
            .query_row(
                "SELECT closed_through, notified_through FROM attention WHERE source = ?1 AND key = ?2",
                params![e.source.as_str(), e.key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((0, 0));
        let first = |rule: Option<String>| crate::notify::important(rule.as_deref());
        let outranks = |conn: &Connection| -> Result<bool> {
            if !first(e.rule.clone()) {
                return Ok(false);
            }
            let before = conn
                .query_row("SELECT rule FROM events WHERE id = ?1", [notified], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()?;
            Ok(!first(before.flatten()))
        };
        if e.id <= closed || (notified > closed && !outranks(&tx)?) {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO attention (source, key, notified_through) VALUES (?1, ?2, ?3)
             ON CONFLICT(source, key) DO UPDATE SET notified_through = excluded.notified_through",
            params![e.source.as_str(), e.key, e.id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Whether this item is closed and its newest entry had this rule and
    /// severity. A source that cannot tell whether a thing it sees went away
    /// in between (an SSH tunnel whose process was replaced within one check,
    /// or that was already there when bigmand started) asks this, and stays
    /// quiet about what you dealt with. A thing a source saw go away and come
    /// back is entered without asking, and so opens its item again.
    pub fn closed_unchanged(
        &self,
        source: SourceId,
        key: &str,
        rule: Option<&str>,
        severity: Severity,
    ) -> Result<bool> {
        let conn = self.lock();
        let Some(last) = item_last(&conn, source, key)? else {
            return Ok(false);
        };
        if closed_through(&conn, source, key)? < last {
            return Ok(false);
        }
        let (was_rule, was_severity): (Option<String>, String) = conn.query_row(
            "SELECT rule, severity FROM events WHERE id = ?1",
            [last],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(was_rule.as_deref() == rule && severity_parse(&was_severity) == severity)
    }

    pub fn add_samples(&self, samples: &[Sample]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        for s in samples {
            tx.execute(
                "INSERT INTO samples (at, iface, rx, tx, resolution) VALUES (?1, ?2, ?3, ?4, 1)",
                params![s.at as i64, s.iface, s.rx, s.tx],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Samples in `[since, until]`, averaged into buckets so a range returns at most
    /// about `points` rows per interface. A missing bucket is a gap in collection.
    pub fn samples(&self, since: u64, until: u64, points: u64) -> Result<(u64, Vec<Sample>)> {
        let bucket = ((until.saturating_sub(since)) / points.max(1)).max(1);
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT (at / ?3) * ?3 AS b, iface, avg(rx), avg(tx) FROM samples
             WHERE at >= ?1 AND at <= ?2 GROUP BY iface, b ORDER BY b",
        )?;
        let rows = stmt.query_map(params![since as i64, until as i64, bucket as i64], |r| {
            Ok(Sample {
                at: r.get::<_, i64>(0)? as u64,
                iface: r.get(1)?,
                rx: r.get(2)?,
                tx: r.get(3)?,
            })
        })?;
        Ok((bucket, rows.collect::<rusqlite::Result<_>>()?))
    }

    /// Keeps the samples table small: live rows become minute averages after a day,
    /// minute rows become hour averages after a month, hour rows go after a year.
    pub fn downsample(&self, now: u64) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        for (from, to, age) in [(1i64, 60i64, 86_400i64), (60, 3_600, 30 * 86_400)] {
            let cutoff = now as i64 - age;
            tx.execute(
                "INSERT INTO samples (at, iface, rx, tx, resolution)
                 SELECT (at / ?2) * ?2, iface, avg(rx), avg(tx), ?2 FROM samples
                 WHERE resolution = ?1 AND at < ?3 GROUP BY iface, at / ?2",
                params![from, to, cutoff],
            )?;
            tx.execute(
                "DELETE FROM samples WHERE resolution = ?1 AND at < ?2",
                params![from, cutoff],
            )?;
        }
        tx.execute(
            "DELETE FROM samples WHERE at < ?1",
            [now as i64 - 365 * 86_400],
        )?;
        for (from, to, age) in TRAFFIC_AGES {
            // Whole coarse intervals only, so one is never split across two rows.
            let cutoff = (now as i64 - age) / to * to;
            tx.execute(
                "INSERT INTO traffic (at, program, uid, remote, port, inbound, rx, tx, resolution)
                 SELECT (at / ?2) * ?2, program, uid, remote, port, inbound, sum(rx), sum(tx), ?2
                 FROM traffic WHERE resolution = ?1 AND at < ?3
                 GROUP BY at / ?2, program, uid, remote, port, inbound",
                params![from, to, cutoff],
            )?;
            tx.execute(
                "DELETE FROM traffic WHERE resolution = ?1 AND at < ?2",
                params![from, cutoff],
            )?;
        }
        tx.execute(
            "DELETE FROM traffic WHERE at < ?1",
            [now as i64 - TRAFFIC_KEPT],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_traffic(&self, flows: &[FlowSample]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        for f in flows {
            tx.execute(
                "INSERT INTO traffic (at, program, uid, remote, port, inbound, rx, tx, resolution)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    f.at as i64,
                    f.program,
                    f.uid,
                    f.remote.to_string(),
                    f.port,
                    f.inbound,
                    f.rx,
                    f.tx,
                    crate::sources::TRAFFIC_STEP as i64
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Traffic in `[since, until]` in about `points` intervals: every program's
    /// total, the largest program, address and port combinations, and bytes per
    /// interval for the programs that moved the most. An interval is never
    /// shorter than the coarsest stored row in the range, so older, summed rows
    /// do not show as spikes. Coverage and the account are left for the caller.
    pub fn traffic(&self, since: u64, until: u64, points: u64) -> Result<TrafficReport> {
        let conn = self.lock();
        let range = params![since as i64, until as i64];
        let coarsest: i64 = conn.query_row(
            "SELECT coalesce(max(resolution), ?3) FROM traffic WHERE at >= ?1 AND at <= ?2",
            params![
                since as i64,
                until as i64,
                crate::sources::TRAFFIC_STEP as i64
            ],
            |r| r.get(0),
        )?;
        let coarsest = coarsest.max(1) as u64;
        let wanted = (until.saturating_sub(since) / points.clamp(1, 2_000)).max(1);
        let bucket = wanted.div_ceil(coarsest) * coarsest;

        let mut stmt = conn.prepare(
            "SELECT program, uid, sum(rx), sum(tx) FROM traffic WHERE at >= ?1 AND at <= ?2
             GROUP BY program, uid ORDER BY sum(rx) + sum(tx) DESC, program, uid",
        )?;
        let programs: Vec<ProgramTotal> = stmt
            .query_map(range, |r| {
                Ok(ProgramTotal {
                    program: r.get(0)?,
                    uid: r.get(1)?,
                    rx: r.get(2)?,
                    tx: r.get(3)?,
                    first_at: None,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;

        let mut stmt = conn.prepare(
            "SELECT program, uid, remote, port, inbound, sum(rx), sum(tx) FROM traffic
             WHERE at >= ?1 AND at <= ?2 GROUP BY program, uid, remote, port, inbound
             ORDER BY sum(rx) + sum(tx) DESC, remote, port",
        )?;
        let mut flows: Vec<Flow> = stmt
            .query_map(range, |r| {
                Ok(Flow {
                    program: r.get(0)?,
                    uid: r.get(1)?,
                    remote: r.get(2)?,
                    port: r.get(3)?,
                    inbound: r.get(4)?,
                    rx: r.get(5)?,
                    tx: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let flows_omitted = flows.len().saturating_sub(FLOW_LIMIT) as u32;
        flows.truncate(FLOW_LIMIT);

        let first = since / bucket * bucket;
        let at: Vec<u64> = (first..=until).step_by(bucket as usize).collect();
        let empty = || vec![0.0; at.len()];
        let mut series: Vec<ProgramSeries> = programs
            .iter()
            .take(SERIES_PROGRAMS)
            .map(|p| ProgramSeries {
                program: p.program.clone(),
                uid: p.uid,
                rx: empty(),
                tx: empty(),
            })
            .collect();
        let (mut rest_rx, mut rest_tx) = (empty(), empty());
        // The collector was running wherever throughput or traffic was written.
        let mut recorded = vec![false; at.len()];
        let mut stmt = conn.prepare(
            "SELECT DISTINCT (at / ?3) * ?3 FROM samples WHERE at >= ?1 AND at <= ?2
             UNION SELECT DISTINCT (at / ?3) * ?3 FROM traffic WHERE at >= ?1 AND at <= ?2",
        )?;
        let mut rows = stmt.query(params![first as i64, until as i64, bucket as i64])?;
        while let Some(r) = rows.next()? {
            let slot = (r.get::<_, i64>(0)? as u64).saturating_sub(first) / bucket;
            if let Some(seen) = recorded.get_mut(slot as usize) {
                *seen = true;
            }
        }
        drop(rows);
        let mut stmt = conn.prepare(
            "SELECT (at / ?3) * ?3, program, uid, sum(rx), sum(tx) FROM traffic
             WHERE at >= ?1 AND at <= ?2 GROUP BY 1, program, uid",
        )?;
        let mut rows = stmt.query(params![since as i64, until as i64, bucket as i64])?;
        while let Some(r) = rows.next()? {
            let start = r.get::<_, i64>(0)? as u64;
            let Some(slot) = start.checked_sub(first).map(|d| (d / bucket) as usize) else {
                continue;
            };
            if slot >= at.len() {
                continue;
            }
            let (program, uid): (Option<String>, u32) = (r.get(1)?, r.get(2)?);
            let (rx, tx): (f64, f64) = (r.get(3)?, r.get(4)?);
            match series
                .iter_mut()
                .find(|s| s.program == program && s.uid == uid)
            {
                Some(s) => {
                    s.rx[slot] += rx;
                    s.tx[slot] += tx;
                }
                None => {
                    rest_rx[slot] += rx;
                    rest_tx[slot] += tx;
                }
            }
        }
        Ok(TrafficReport {
            since,
            until,
            own_uid: 0,
            bucket,
            at,
            recorded,
            series,
            rest_rx,
            rest_tx,
            programs,
            flows,
            flows_omitted,
            coverage: Coverage::default(),
        })
    }

    /// Stores (or replaces, when after-effects are attached) one install receipt.
    pub fn save_receipt(&self, r: &crate::checks::receipt::Receipt) -> Result<()> {
        self.lock().execute(
            "INSERT INTO receipts (id, at, body) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET body = excluded.body",
            params![r.id, r.at as i64, serde_json::to_string(r)?],
        )?;
        Ok(())
    }

    pub fn receipt(&self, id: &str) -> Result<Option<crate::checks::receipt::Receipt>> {
        let body: Option<String> = self
            .lock()
            .query_row("SELECT body FROM receipts WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        body.map(|b| serde_json::from_str(&b).context("A stored receipt could not be read"))
            .transpose()
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation(key: &str, at: u64) -> Observation {
        Observation {
            at,
            source: SourceId::Network,
            key: key.into(),
            rule: None,
            severity: Severity::Info,
            summary: format!("saw {key}"),
            evidence: String::new(),
            link: None,
        }
    }

    #[test]
    fn counts_repeats_and_keeps_first_sighting() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        let first = db.record(&observation("firefox", 100)).unwrap();
        let again = db.record(&observation("firefox", 200)).unwrap();
        assert_eq!((first.seen_before, first.first_at), (0, 100));
        assert_eq!((again.seen_before, again.first_at), (1, 100));
        assert_eq!(
            db.attention().unwrap(),
            Attention::default(),
            "Info entries are never open items"
        );
        let events = db
            .events(&EventQuery {
                since: 0,
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            events.iter().map(|e| e.at).collect::<Vec<_>>(),
            vec![200, 100]
        );
        let other = db
            .events(&EventQuery {
                since: 0,
                limit: 10,
                sources: vec![SourceId::Canary],
                ..Default::default()
            })
            .unwrap();
        assert!(other.is_empty());
    }

    #[test]
    fn samples_downsample_without_losing_the_range() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let day = 86_400;
        let old: Vec<Sample> = (0..120)
            .map(|i| Sample {
                at: 1_000 + i,
                iface: "eth0".into(),
                rx: 10.0,
                tx: 2.0,
            })
            .collect();
        db.add_samples(&old).unwrap();
        db.downsample(1_000 + day * 2).unwrap();
        let (_, rows) = db.samples(0, 1_000 + day * 2, 1_000).unwrap();
        assert!(!rows.is_empty() && rows.iter().all(|s| (s.rx - 10.0).abs() < 1e-9));
        let count: i64 = db
            .lock()
            .query_row("SELECT count(*) FROM samples", [], |r| r.get(0))
            .unwrap();
        assert!(count <= 3, "120 one-second rows became {count} minute rows");
    }

    fn flow(at: u64, program: Option<&str>, remote: &str, port: u16, rx: f64) -> FlowSample {
        FlowSample {
            at,
            program: program.map(String::from),
            uid: if program.is_some() { 1000 } else { 0 },
            remote: remote.parse().unwrap(),
            port,
            inbound: false,
            rx,
            tx: rx / 10.0,
        }
    }

    #[test]
    fn traffic_adds_up_by_program_flow_and_interval() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        db.add_traffic(&[
            flow(1_000, Some("firefox"), "93.184.215.14", 443, 4_000.0),
            flow(1_005, Some("firefox"), "93.184.215.14", 443, 6_000.0),
            flow(1_005, Some("firefox"), "151.101.1.69", 443, 500.0),
            flow(1_010, Some("curl"), "1.1.1.1", 80, 200.0),
            flow(1_010, None, "192.168.1.20", 22, 50.0),
            flow(5_000, Some("curl"), "1.1.1.1", 80, 9e9),
        ])
        .unwrap();
        let r = db.traffic(1_000, 1_019, 4).unwrap();
        assert_eq!(
            (r.bucket, r.at.clone()),
            (5, vec![1_000, 1_005, 1_010, 1_015])
        );
        let names: Vec<_> = r.programs.iter().map(|p| p.program.as_deref()).collect();
        assert_eq!(names, [Some("firefox"), Some("curl"), None]);
        assert_eq!((r.programs[0].rx, r.programs[0].tx), (10_500.0, 1_050.0));
        assert_eq!(r.series[0].rx, [4_000.0, 6_500.0, 0.0, 0.0]);
        assert_eq!(r.series[1].rx, [0.0, 0.0, 200.0, 0.0]);
        assert!(
            r.rest_rx.iter().all(|v| *v == 0.0),
            "three programs all get a series"
        );
        assert_eq!(
            r.recorded,
            [true, true, true, false],
            "nothing was written after 1,010"
        );
        assert_eq!(r.flows.len(), 4);
        assert_eq!(
            (r.flows[0].remote.as_str(), r.flows[0].rx),
            ("93.184.215.14", 10_000.0)
        );
        assert_eq!(r.flows_omitted, 0);
        // A range with nothing in it is a row of zeros, not an error.
        db.add_samples(&[Sample {
            at: 2_031,
            iface: "eth0".into(),
            rx: 0.0,
            tx: 0.0,
        }])
        .unwrap();
        let quiet = db.traffic(2_000, 2_060, 6).unwrap();
        assert!(quiet.programs.is_empty() && quiet.at.len() == 7 && quiet.bucket == 10);
        // Throughput was being written at 2,031: the collector ran and nothing moved.
        assert_eq!(
            quiet.recorded,
            [false, false, false, true, false, false, false]
        );
    }

    #[test]
    fn traffic_is_summed_as_it_ages_and_intervals_never_undercut_stored_rows() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let start = 1_000_000 / 3_600 * 3_600;
        let rows: Vec<FlowSample> = (0..720)
            .map(|i| flow(start + i * 5, Some("firefox"), "93.184.215.14", 443, 100.0))
            .collect();
        db.add_traffic(&rows).unwrap();
        let count = |db: &Db| -> i64 {
            db.lock()
                .query_row("SELECT count(*) FROM traffic", [], |r| r.get(0))
                .unwrap()
        };
        db.downsample(start + 3 * 3_600).unwrap();
        assert_eq!(
            count(&db),
            60,
            "an hour of five-second rows became minute rows"
        );
        let r = db.traffic(start, start + 3_599, 360).unwrap();
        assert_eq!(
            r.bucket, 60,
            "ten-second intervals were asked for; minute rows are stored"
        );
        assert!(r.series[0].rx.iter().all(|v| *v == 1_200.0));
        assert_eq!(r.programs[0].rx, 72_000.0);
        db.downsample(start + 3 * 86_400).unwrap();
        assert_eq!(count(&db), 1);
        assert_eq!(
            db.traffic(0, start + 86_400, 100).unwrap().programs[0].rx,
            72_000.0
        );
        db.downsample(start + 40 * 86_400).unwrap();
        assert_eq!(count(&db), 0, "traffic older than thirty days is dropped");
    }

    fn finding(source: SourceId, key: &str, severity: Severity, at: u64) -> Observation {
        Observation {
            source,
            rule: Some("rule.one".into()),
            severity,
            ..observation(key, at)
        }
    }

    #[test]
    fn an_item_opens_closes_with_a_verb_and_reopens_on_a_new_entry() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let l = SourceId::Listener;
        db.record(&finding(l, "listener:a", Severity::Review, 100))
            .unwrap();
        db.record(&finding(l, "listener:a", Severity::Review, 110))
            .unwrap();
        db.record(&finding(l, "listener:b", Severity::High, 120))
            .unwrap();
        db.record(&observation("net:curl", 130)).unwrap();
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 2,
                high: 1,
                ..Default::default()
            },
            "repeats fold into one item; Info is not an item"
        );
        let open = db.open_items().unwrap();
        assert_eq!(
            open.iter()
                .map(|e| (e.key.as_str(), e.at))
                .collect::<Vec<_>>(),
            [("listener:b", 120), ("listener:a", 110)],
            "High first, each with its newest entry"
        );

        let closing = db
            .close(l, "listener:a", Verb::Looked, "sam", "listener:a", 200)
            .unwrap()
            .expect("an open item closes");
        assert_eq!(
            (closing.verb, closing.reopen, closing.by.as_str()),
            (Verb::Looked, false, "sam")
        );
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 1,
                high: 1,
                ..Default::default()
            }
        );
        assert!(!db.is_open(l, "listener:a").unwrap());
        assert!(
            db.close(l, "listener:a", Verb::Looked, "sam", "", 201)
                .unwrap()
                .is_none(),
            "closing a closed item records nothing"
        );
        assert!(db
            .close(l, "listener:none", Verb::Looked, "sam", "", 201)
            .unwrap()
            .is_none());

        // The same thing seen again after it closed opens it again.
        db.record(&finding(l, "listener:a", Severity::Review, 300))
            .unwrap();
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 2,
                high: 1,
                ..Default::default()
            }
        );
        // An Info entry for a closed item does not.
        db.close(l, "listener:a", Verb::Looked, "sam", "", 310)
            .unwrap();
        db.record(&Observation {
            source: l,
            ..observation("listener:a", 320)
        })
        .unwrap();
        assert!(!db.is_open(l, "listener:a").unwrap());

        // Marked as reviewed from what was shown: an entry that arrived after
        // that keeps the item open, and closing it later covers the rest.
        let shown = db
            .reopen(l, "listener:a", Verb::Reopen, "sam", "", 321)
            .unwrap();
        assert!(shown.is_some());
        let newer = db
            .record(&finding(l, "listener:a", Severity::High, 322))
            .unwrap();
        db.close_through(
            l,
            "listener:a",
            Verb::Looked,
            "sam",
            "",
            323,
            Some(newer.id - 1),
        )
        .unwrap();
        assert!(
            db.is_open(l, "listener:a").unwrap(),
            "the High entry was not shown yet"
        );
        db.close(l, "listener:a", Verb::Looked, "sam", "", 324)
            .unwrap();
        assert!(!db.is_open(l, "listener:a").unwrap());

        // Taking a decision back reopens it, and that is recorded too.
        let back = db
            .reopen(l, "listener:a", Verb::Reopen, "sam", "", 330)
            .unwrap()
            .expect("a closed item reopens");
        assert!(back.reopen);
        assert!(db.is_open(l, "listener:a").unwrap());
        assert!(db
            .reopen(l, "listener:a", Verb::Reopen, "sam", "", 331)
            .unwrap()
            .is_none());
        let log = db.closings(0, 100).unwrap();
        assert_eq!(
            log.iter().map(|c| (c.verb, c.reopen)).collect::<Vec<_>>(),
            [
                (Verb::Looked, false),
                (Verb::Looked, false),
                (Verb::Reopen, true),
                (Verb::Looked, false),
                (Verb::Looked, false),
                (Verb::Reopen, true)
            ]
        );
        assert_eq!(db.closings(log[4].id, 100).unwrap().len(), 1);
        assert_eq!(db.last_closing(l, "listener:a").unwrap(), Some(back));
    }

    #[test]
    fn an_opening_is_announced_once_and_again_after_it_reopens() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let l = SourceId::Listener;
        let first = db
            .record(&finding(l, "listener:a", Severity::Review, 100))
            .unwrap();
        assert!(db.announce(&first).unwrap());
        let repeat = db
            .record(&finding(l, "listener:a", Severity::Review, 110))
            .unwrap();
        assert!(
            !db.announce(&repeat).unwrap(),
            "no repeat while it stays open"
        );
        let info = db.record(&observation("net:curl", 115)).unwrap();
        assert!(!db.announce(&info).unwrap());
        db.close(l, "listener:a", Verb::Looked, "sam", "", 120)
            .unwrap();
        let again = db
            .record(&finding(l, "listener:a", Severity::Review, 130))
            .unwrap();
        assert!(db.announce(&again).unwrap(), "a new one when it reopens");
        // Reopened by taking the decision back: the person knows; no announcement.
        db.close(l, "listener:a", Verb::Looked, "sam", "", 140)
            .unwrap();
        db.reopen(l, "listener:a", Verb::Reopen, "sam", "", 150)
            .unwrap();
        let after_undo = db
            .record(&finding(l, "listener:a", Severity::Review, 160))
            .unwrap();
        assert!(!db.announce(&after_undo).unwrap());
    }

    #[test]
    fn a_closed_state_seen_again_unchanged_is_known_to_sources() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let l = SourceId::Listener;
        db.record(&finding(l, "listener:a", Severity::Review, 100))
            .unwrap();
        assert!(!db
            .closed_unchanged(l, "listener:a", Some("rule.one"), Severity::Review)
            .unwrap());
        db.close(l, "listener:a", Verb::Looked, "sam", "", 110)
            .unwrap();
        assert!(db
            .closed_unchanged(l, "listener:a", Some("rule.one"), Severity::Review)
            .unwrap());
        assert!(!db
            .closed_unchanged(l, "listener:a", Some("rule.one"), Severity::High)
            .unwrap());
        assert!(!db
            .closed_unchanged(l, "listener:a", Some("rule.two"), Severity::Review)
            .unwrap());
    }

    #[test]
    fn items_are_found_by_key_prefix_and_by_link() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let link = Link::Report { id: "r1".into() };
        db.record(&Observation {
            link: Some(link.clone()),
            ..finding(
                SourceId::Scan,
                "report:File scan:/d:review",
                Severity::Review,
                1,
            )
        })
        .unwrap();
        db.record(&finding(
            SourceId::Running,
            "running:a:1",
            Severity::High,
            2,
        ))
        .unwrap();
        db.record(&finding(
            SourceId::Running,
            "running:ab:1",
            Severity::High,
            3,
        ))
        .unwrap();
        let mut found = db
            .items_with_prefix(SourceId::Running, "running:a:")
            .unwrap();
        found.sort();
        assert_eq!(found, ["running:a:1"]);
        assert_eq!(
            db.items_linking(&link).unwrap(),
            [(SourceId::Scan, "report:File scan:/d:review".to_string())]
        );
    }

    #[test]
    fn upgrading_keeps_what_was_marked_seen_dealt_with_and_announces_nothing() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("events.sqlite");
        // A version 2 store, as the previous release left it.
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_version (version INTEGER NOT NULL);
                 INSERT INTO schema_version (version) VALUES (1), (2);",
            )
            .unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.execute_batch(MIGRATIONS[1]).unwrap();
            let row = |id: i64, key: &str, severity: &str| {
                conn.execute(
                    "INSERT INTO events (id, at, source, key, rule, severity, summary, evidence, seen_before, first_at, link)
                     VALUES (?1, ?1, 'listener', ?2, NULL, ?3, 's', '', 0, ?1, NULL)",
                    params![id, key, severity],
                )
                .unwrap();
            };
            row(1, "listener:old", "review");
            row(2, "listener:new", "high");
            row(3, "listener:info", "info");
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('activity.seen_through', '1')",
                [],
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 1,
                high: 1,
                ..Default::default()
            }
        );
        assert!(!db.is_open(SourceId::Listener, "listener:old").unwrap());
        let log = db.closings(0, 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(
            (log[0].verb, log[0].by.as_str()),
            (Verb::Seen, crate::model::BY_BIGMAND)
        );
        let recur = db
            .record(&finding(
                SourceId::Listener,
                "listener:new",
                Severity::High,
                10,
            ))
            .unwrap();
        assert!(
            !db.announce(&recur).unwrap(),
            "already announced before the upgrade"
        );
    }

    /// A store at `version` with the given migrations applied in that order, and
    /// one Review entry.
    fn store_with(path: &Path, version: u32, applied: &[&str]) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch("CREATE TABLE schema_version (version INTEGER NOT NULL);")
            .unwrap();
        for (n, sql) in applied.iter().enumerate() {
            conn.execute_batch(sql).unwrap();
            conn.execute(
                "INSERT INTO schema_version (version) VALUES (?1)",
                [n as u32 + 1],
            )
            .unwrap();
        }
        assert_eq!(applied.len() as u32, version);
        conn.execute(
            "INSERT INTO events (id, at, source, key, rule, severity, summary, evidence, seen_before, first_at, link)
             VALUES (1, 1, 'listener', 'listener:a', NULL, 'review', 's', '', 0, 1, NULL)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn a_store_from_the_previous_release_gains_the_export_queue_and_attention() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("events.sqlite");
        store_with(&path, 2, &MIGRATIONS[..2]);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(db.queue_export(5, |id| format!("record {id}")).unwrap(), 1);
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 1,
                high: 0,
                ..Default::default()
            }
        );
    }

    #[test]
    fn a_store_at_the_export_migration_gains_attention() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("events.sqlite");
        store_with(&path, 3, &MIGRATIONS[..3]);
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(
            db.attention().unwrap(),
            Attention {
                open: 1,
                high: 0,
                ..Default::default()
            }
        );
        db.queue_export(5, |id| format!("record {id}")).unwrap();
    }

    #[test]
    fn a_store_whose_third_migration_was_attention_is_refused_untouched() {
        // A development build of the attention branch numbered its migration 3.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("events.sqlite");
        store_with(&path, 3, &[MIGRATIONS[0], MIGRATIONS[1], MIGRATIONS[3]]);
        let err = format!("{:#}", Db::open(&path).err().expect("refused"));
        assert!(err.contains("export_outbox"), "{err}");
        // The message names the store's real files, all three of them.
        let file = path.display().to_string();
        for named in [
            format!("move {file},"),
            format!("{file}-wal"),
            format!("{file}-shm"),
        ] {
            assert!(err.contains(&named), "{named}: {err}");
        }
        let conn = Connection::open(&path).unwrap();
        let version: u32 = conn
            .query_row("SELECT max(version) FROM schema_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 3, "nothing was applied");
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'export_outbox'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0);
    }

    #[test]
    fn closings_are_queued_for_export_once_and_only_while_it_is_on() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        let l = SourceId::Listener;
        let line = |c: &Closing, item: Option<&Event>, n: i64| {
            format!(
                "{n} {} {} {}",
                c.verb.as_str(),
                c.through,
                item.map_or("-".into(), |e| e.id.to_string())
            )
        };
        let entry = db
            .record(&finding(l, "listener:a", Severity::Review, 100))
            .unwrap();
        db.close(l, "listener:a", Verb::Looked, "sam", "", 110)
            .unwrap();
        // Export turned on for the first time starts after what is there.
        let all = Some(Severity::Info);
        assert_eq!(db.queue_closings("pos", all, line).unwrap(), 0);
        let back = db
            .reopen(l, "listener:a", Verb::Reopen, "sam", "", 120)
            .unwrap()
            .unwrap();
        assert_eq!(
            back.through, entry.id,
            "a reopening names the entry open again"
        );
        db.close(l, "listener:a", Verb::Looked, "sam", "", 130)
            .unwrap();
        assert_eq!(db.queue_closings("pos", all, line).unwrap(), 2);
        assert_eq!(db.queue_closings("pos", all, line).unwrap(), 0, "once");
        let queued: Vec<String> = db
            .export_after(0, 10)
            .unwrap()
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(
            queued,
            [
                format!("1 reopen {} {}", entry.id, entry.id),
                format!("2 looked {} {}", entry.id, entry.id)
            ]
        );
        // While export is off the position moves on without queuing.
        db.reopen(l, "listener:a", Verb::Reopen, "sam", "", 140)
            .unwrap();
        assert_eq!(db.queue_closings("pos", None, line).unwrap(), 0);
        assert_eq!(db.queue_closings("pos", all, line).unwrap(), 0);
        assert_eq!(db.export_after(0, 10).unwrap().len(), 2);
        assert_eq!(
            db.item_entry(l, "listener:a", 0).unwrap().map(|e| e.id),
            Some(entry.id)
        );
    }

    #[test]
    fn closings_below_the_severity_floor_are_not_queued() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let l = SourceId::Listener;
        let line =
            |c: &Closing, _: Option<&Event>, _: i64| format!("{} {}", c.verb.as_str(), c.key);
        db.queue_closings("pos", Some(Severity::High), line)
            .unwrap();
        db.record(&finding(l, "listener:review", Severity::Review, 100))
            .unwrap();
        db.record(&finding(l, "listener:high", Severity::High, 100))
            .unwrap();
        for key in ["listener:review", "listener:high"] {
            db.close(l, key, Verb::Looked, "sam", "", 110).unwrap();
            db.reopen(l, key, Verb::Reopen, "sam", "", 120).unwrap();
        }
        // With only High sent, the Review item's closing and reopening are
        // passed over, and the position still moves past them.
        assert_eq!(
            db.queue_closings("pos", Some(Severity::High), line)
                .unwrap(),
            2
        );
        let queued: Vec<String> = db
            .export_after(0, 10)
            .unwrap()
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert_eq!(queued, ["looked listener:high", "reopen listener:high"]);
        assert_eq!(
            db.queue_closings("pos", Some(Severity::Info), line)
                .unwrap(),
            0,
            "what the floor passed over is not sent when the floor drops later"
        );
        // Review and High sent: both go.
        db.close(l, "listener:review", Verb::Looked, "sam", "", 130)
            .unwrap();
        assert_eq!(
            db.queue_closings("pos", Some(Severity::Review), line)
                .unwrap(),
            1
        );
    }

    #[test]
    fn a_source_or_verb_from_a_newer_version_is_left_out_not_renamed() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("bigman.db");
        let db = Db::open(&path).unwrap();
        let l = SourceId::Listener;
        db.record(&finding(l, "listener:a", Severity::Review, 100))
            .unwrap();
        db.close(l, "listener:a", Verb::Looked, "sam", "", 110)
            .unwrap();
        {
            let conn = db.lock();
            conn.execute(
                "INSERT INTO events (at, source, key, rule, severity, summary, evidence, seen_before, first_at, link)
                 VALUES (120, 'hologram', 'hologram:x', NULL, 'review', 'from the future', '', 0, 120, NULL)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO closings (at, source, key, verb, reopen, by, through, subject)
                 VALUES (130, 'listener', 'listener:b', 'teleported', 0, 'sam', 1, '')",
                [],
            )
            .unwrap();
        }
        db.record(&finding(l, "listener:c", Severity::Review, 140))
            .unwrap();
        let all = db
            .events(&EventQuery {
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert!(
            all.iter().all(|e| e.source == l) && all.len() == 2,
            "never shown as an import: {all:?}"
        );
        // The export reads past it to the entry after.
        let next: Vec<i64> = db
            .events_after(1, 1)
            .unwrap()
            .iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(next, [3]);
        assert!(db.open_items().unwrap().iter().all(|e| e.source == l));
        // The closing with a verb this version lacks is not "marked as reviewed".
        let verbs: Vec<Verb> = db.closings(0, 10).unwrap().iter().map(|c| c.verb).collect();
        assert_eq!(verbs, [Verb::Looked]);
        assert_eq!(db.recent_closings(10).unwrap().len(), 1);
        assert!(
            db.last_closing(l, "listener:b").is_err(),
            "one row read alone fails rather than passing for another"
        );
        // Queuing for export moves past it without sending it.
        db.set_setting("pos", "0").unwrap();
        let line = |c: &Closing, _: Option<&Event>, _: i64| c.verb.as_str().to_string();
        assert_eq!(
            db.queue_closings("pos", Some(Severity::Info), line)
                .unwrap(),
            1
        );
        assert_eq!(db.setting("pos").unwrap().as_deref(), Some("2"));
    }

    #[test]
    fn export_reads_events_in_id_order_and_queues_records() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("events.sqlite")).unwrap();
        assert_eq!(db.last_event_id().unwrap(), None);
        // Recorded out of time order: ids, not times, decide what was exported.
        for (key, at) in [("a", 300), ("b", 100), ("a", 200)] {
            db.record(&observation(key, at)).unwrap();
        }
        let after = db.events_after(1, 10).unwrap();
        assert_eq!(
            after.iter().map(|e| (e.id, e.at)).collect::<Vec<_>>(),
            [(2, 100), (3, 200)]
        );
        assert_eq!(after[1].seen_before, 1, "a repeat is its own row");
        assert_eq!(db.last_event_id().unwrap(), Some(3));
        assert_eq!(db.count_events_after(1).unwrap(), 2);

        assert_eq!(db.last_export_id().unwrap(), 0);
        let first = db.queue_export(50, |id| format!("record {id}")).unwrap();
        let second = db.queue_export(60, |id| format!("record {id}")).unwrap();
        assert_eq!(
            db.export_after(0, 10).unwrap(),
            [
                (first, "record 1".to_string()),
                (second, "record 2".to_string())
            ]
        );
        db.prune_export(first, 0).unwrap();
        assert_eq!(db.export_after(0, 10).unwrap().len(), 1);
        db.prune_export(0, 61).unwrap();
        assert!(db.export_after(0, 10).unwrap().is_empty());
        assert_eq!(
            db.last_export_id().unwrap(),
            second,
            "numbers are never reused"
        );
    }

    #[test]
    fn a_damaged_store_is_named_in_the_error() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("bigman.db");
        std::fs::write(&path, vec![0x5a; 8192]).unwrap();
        let err = format!("{:#}", Db::open(&path).err().expect("refused"));
        assert!(err.contains(&path.display().to_string()), "{err}");
        assert!(err.contains("move"), "says what to do: {err}");
    }

    #[test]
    fn refuses_a_newer_schema() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("events.sqlite");
        drop(Db::open(&path).unwrap());
        Connection::open(&path)
            .unwrap()
            .execute("INSERT INTO schema_version (version) VALUES (99)", [])
            .unwrap();
        assert!(Db::open(&path).is_err());
    }
}
