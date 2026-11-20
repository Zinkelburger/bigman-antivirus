//! The export forwarder: sends timeline entries and lifecycle records to the
//! sinks the user turned on, on its own thread so collection never waits for it.
//!
//! Delivery is at least once. Each sink has a cursor in the settings table: the
//! last timeline entry and the last queued lifecycle record it has. A record is
//! counted only after the sink took it (the file sink after the data reached the
//! disk), so a crash or a failing sink resends rather than skips. A sink turned
//! on starts from the newest entry. A failing sink keeps its cursor, is retried
//! with growing pauses, and shows as a gap among the source statuses, which
//! Setup lists and every heartbeat carries.
use crate::{timeline::Timeline, Daemon};
use anyhow::Result;
use bigman_core::{
    checks::heartbeat::Tracker,
    export::{
        self,
        file::FileSink,
        journald::Journald,
        record::{Health, Kind},
        Change, Cursor, ExportSettings, ExportStatus, Identity, Partial, Record, Sink, SinkResult,
        SinkStatus, SINKS,
    },
    model::{now, SkipReason},
    policy::Applied,
    sources::{label, Preferences, SourceStatus, DAEMON_STOPPED},
    store::db::Db,
};
use std::{
    collections::BTreeMap,
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Records read from the store per send.
const BATCH: u32 = 200;
/// The longest pause between retries of a failing sink.
const MAX_BACKOFF: u64 = 300;
/// Lifecycle records older than this are dropped even if a sink never took them.
const KEEP_QUEUED: u64 = 30 * 86_400;
/// How long the last records may take on the way out (shutdown, a sink turned off).
pub const FINAL_WAIT: Duration = Duration::from_secs(3);
/// The setting holding the last closing (Db::closings) put in the export queue.
const CLOSINGS_QUEUED: &str = "export.closings_queued";

fn load_cursor(db: &Db, sink: &str) -> Option<Cursor> {
    Cursor::load(db, sink)
}

fn save_cursor(db: &Db, sink: &str, c: &Cursor) {
    if let Err(e) = c.save(db, sink) {
        eprintln!("bigmand: could not save the export position of {sink}: {e:#}");
    }
}

fn open_sink(sink: &str, settings: &ExportSettings) -> Option<Box<dyn Sink>> {
    match sink {
        "journald" if settings.journald => {
            Some(Box::new(Journald::new(&export::journald::socket_path())))
        }
        "file" => settings
            .file
            .as_deref()
            .map(|p| Box::new(FileSink::new(p)) as Box<dyn Sink>),
        _ => None,
    }
}

/// How a sink is doing, kept apart from the sink itself so status reads never
/// wait on a slow send.
#[derive(Debug, Clone, Default)]
struct SinkHealth {
    failures: u32,
    retry_at: u64,
    last_error: Option<String>,
    why: Option<SkipReason>,
    last_sent: Option<u64>,
}

struct Active {
    target: String,
    sink: Box<dyn Sink>,
}

struct Beat {
    next: u64,
    last: u64,
}

pub struct Exporter {
    pub identity: Identity,
    active: Mutex<BTreeMap<&'static str, Active>>,
    health: Mutex<BTreeMap<&'static str, SinkHealth>>,
    beat: Mutex<Beat>,
    woken: Mutex<bool>,
    wake: Condvar,
}

/// When the daemon last stopped and whether that was a clean stop, read before
/// this run's heartbeat source overwrites it: a clean stop is recorded at exit
/// (DAEMON_STOPPED); otherwise the last time the heartbeat source ran is the
/// best estimate.
pub fn previous_stop(db: &Db) -> Option<(u64, bool)> {
    let setting = |k: &str| db.setting(k).ok().flatten();
    let stopped: Option<u64> = setting(DAEMON_STOPPED).and_then(|s| s.parse().ok());
    let last = setting(Tracker::KEY)
        .and_then(|s| serde_json::from_str::<Tracker>(&s).ok())
        .and_then(|t| t.daemon_last());
    match (stopped, last) {
        // The stop is written after the last heartbeat run, so a later run
        // means a start after it that ended without one.
        (Some(s), Some(l)) if s >= l => Some((s, true)),
        (_, Some(l)) => Some((l, false)),
        (Some(s), None) => Some((s, true)),
        (None, None) => None,
    }
}

/// The plain reason for a failure, from the first I/O error in the chain.
fn reason(e: &anyhow::Error) -> SkipReason {
    let denied = e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied)
    });
    if denied {
        SkipReason::PermissionDenied
    } else {
        SkipReason::Failed
    }
}

impl Exporter {
    pub fn new(db: &Db) -> Result<Self> {
        Ok(Exporter {
            identity: Identity::current(&export::store_id(db)?),
            active: Mutex::default(),
            health: Mutex::default(),
            beat: Mutex::new(Beat { next: 0, last: 0 }),
            woken: Mutex::new(false),
            wake: Condvar::new(),
        })
    }

    fn active(&self) -> MutexGuard<'_, BTreeMap<&'static str, Active>> {
        self.active.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn health(&self) -> MutexGuard<'_, BTreeMap<&'static str, SinkHealth>> {
        self.health.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Makes the next pass send a heartbeat.
    pub fn beat_now(&self) {
        self.beat.lock().unwrap().next = 0;
    }

    /// Runs the next pass now rather than within a second.
    pub fn wake(&self) {
        *self.woken.lock().unwrap() = true;
        self.wake.notify_all();
    }

    fn sleep(&self, timeout: Duration) {
        let woken = self.woken.lock().unwrap();
        let (mut woken, _) = self
            .wake
            .wait_timeout_while(woken, timeout, |w| !*w)
            .unwrap();
        *woken = false;
    }

    /// Opens sinks that were turned on and closes ones turned off, so the
    /// active set matches the settings. A sink with no cursor for its target
    /// starts from now.
    fn sync(
        &self,
        active: &mut BTreeMap<&'static str, Active>,
        db: &Db,
        settings: &ExportSettings,
        now: u64,
    ) {
        for sink in SINKS {
            let target = export::sink_target(sink, settings);
            let current = active.get(sink).map(|a| a.target.clone());
            if current == target {
                continue;
            }
            active.remove(sink);
            self.health().remove(sink);
            let (Some(target), Some(opened)) = (target, open_sink(sink, settings)) else {
                continue;
            };
            if load_cursor(db, sink).is_none_or(|c| c.target != target) {
                match Cursor::from_now(db, &target) {
                    Ok(c) => save_cursor(db, sink, &c),
                    Err(e) => {
                        eprintln!("bigmand: could not start exporting to {target}: {e:#}");
                        continue;
                    }
                }
            }
            active.insert(
                sink,
                Active {
                    target,
                    sink: opened,
                },
            );
            self.health().insert(sink, SinkHealth::default());
            // A sink just turned on gets a heartbeat right away.
            self.beat.lock().unwrap().next = now;
        }
    }

    /// Sends everything after `cursor` to one sink, until it is all sent, the
    /// sink fails or `deadline` passes. `saved` is called after each batch the
    /// sink took. Returns how many records went out.
    ///
    /// Records leave in the order things happened: each queued record (started,
    /// stopped, settings changed, a closing) keeps the newest timeline entry
    /// there was when it was queued, and every entry up to that one is sent
    /// before it. So `stopped` follows the last entry of its run, `started`
    /// comes before the first entry of the next, and a closing follows the
    /// entry it covers.
    fn deliver(
        &self,
        db: &Db,
        sink: &mut dyn Sink,
        cursor: &mut Cursor,
        settings: &ExportSettings,
        deadline: Instant,
        saved: &mut dyn FnMut(&Cursor),
    ) -> Result<usize> {
        let mut sent = 0;
        while Instant::now() < deadline {
            // A sink that takes no more now gets the rest in a later pass.
            let room = sink.room().unwrap_or(BATCH as usize);
            if room == 0 {
                break;
            }
            let batch_size = room.min(BATCH as usize) as u32;
            let queued = db.queued_after(cursor.records, batch_size)?;
            // Queued records whose entries have all gone out, in a run.
            let ready: Vec<(i64, Record)> = queued
                .iter()
                .take_while(|q| q.after_event <= cursor.events)
                .filter_map(|q| Record::from_line(&q.line).ok().map(|r| (q.id, r)))
                .collect();
            let ready_through = queued
                .iter()
                .take_while(|q| q.after_event <= cursor.events)
                .last()
                .map(|q| q.id);
            if let Some(last) = ready_through {
                let records: Vec<Record> = ready.iter().map(|(_, r)| r.clone()).collect();
                match sink.send(&records) {
                    Ok(()) => cursor.records = last,
                    Err(Partial { sent: n, error }) => {
                        cursor.records = ready[n].0 - 1;
                        saved(cursor);
                        return Err(error);
                    }
                }
                sent += records.len();
                saved(cursor);
                continue;
            }
            // Entries up to the next queued record, or all of them.
            let through = queued.first().map_or(i64::MAX, |q| q.after_event);
            let events = db.events_between(cursor.events, through, batch_size)?;
            let Some(last) = events.last().map(|e| e.id) else {
                match queued.first() {
                    // Entries it waits for are gone (the store was trimmed):
                    // nothing is left to send before it.
                    Some(q) => {
                        cursor.events = cursor.events.max(q.after_event);
                        continue;
                    }
                    None => break,
                }
            };
            let batch: Vec<(i64, Record)> = events
                .iter()
                .filter(|e| settings.sends(e.severity))
                .map(|e| (e.id, Record::event(e, &self.identity, settings.evidence)))
                .collect();
            let records: Vec<Record> = batch.iter().map(|(_, r)| r.clone()).collect();
            match sink.send(&records) {
                Ok(()) => cursor.events = last,
                Err(Partial { sent: n, error }) => {
                    cursor.events = batch[n].0 - 1;
                    saved(cursor);
                    return Err(error);
                }
            }
            sent += records.len();
            saved(cursor);
        }
        Ok(sent)
    }

    fn succeeded(&self, sink: &'static str, sent: usize, now: u64) {
        let mut health = self.health();
        let h = health.entry(sink).or_default();
        *h = SinkHealth {
            last_sent: if sent > 0 { Some(now) } else { h.last_sent },
            ..SinkHealth::default()
        };
    }

    fn failed(&self, sink: &'static str, e: &anyhow::Error, now: u64) {
        let mut health = self.health();
        let h = health.entry(sink).or_default();
        h.failures = h.failures.saturating_add(1);
        h.retry_at = now + (1u64 << h.failures.min(9)).min(MAX_BACKOFF);
        h.last_error = Some(format!("{e:#}"));
        h.why = Some(reason(e));
    }

    /// Mirrors each sink's health into the source statuses.
    fn publish(&self, timeline: &Timeline) {
        let health = self.health();
        for sink in SINKS {
            let name = export::status_name(sink);
            timeline.set_extra_status(
                name,
                health.get(sink).map(|h| SourceStatus {
                    name: name.into(),
                    label: label(name).into(),
                    last_run: h.last_sent,
                    ok: h.why.is_none(),
                    off: false,
                    why: h.why,
                    detail: h.last_error.clone().unwrap_or_default(),
                }),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn health_body<'a>(
        &self,
        settings: &'a ExportSettings,
        preferences: &'a Preferences,
        policy: &'a Applied,
        sources: &'a [SourceStatus],
        uptime: u64,
        last_event_id: Option<i64>,
    ) -> Health<'a> {
        Health {
            interval_secs: settings.heartbeat_secs,
            uptime_secs: uptime,
            policy,
            preferences,
            export: settings,
            sources,
            last_event_id,
        }
    }

    /// A heartbeat as it would be sent now.
    pub fn heartbeat(
        &self,
        timeline: &Timeline,
        settings: &ExportSettings,
        now: u64,
        started: u64,
    ) -> Record {
        let preferences = Preferences::load(&timeline.db);
        let policy = Applied::load(&timeline.db);
        let sources = timeline.statuses();
        let last = timeline.db.last_event_id().ok().flatten();
        Record::lifecycle(&self.identity, Kind::Heartbeat, now, now).with_health(&self.health_body(
            settings,
            &preferences,
            &policy,
            &sources,
            now.saturating_sub(started),
            last,
        ))
    }

    /// One round: match the settings, deliver to every sink that is due, send
    /// a heartbeat when one is due, show how each sink is doing, and drop
    /// lifecycle records every sink has.
    pub fn pass(&self, timeline: &Timeline, started: u64, deadline: Instant, retry_all: bool) {
        let db = &timeline.db;
        let settings = ExportSettings::load(db);
        let now = now();
        // Sources that started or stopped working since the last pass.
        let flips = timeline.take_flips();
        if settings.enabled() {
            for (at, status) in &flips {
                if let Err(e) = self.queue(db, |n| {
                    Record::source_changed(&self.identity, n, *at, status)
                }) {
                    eprintln!("bigmand: could not queue a source change: {e:#}");
                }
            }
        }
        self.queue_closings(db, settings.enabled());
        let mut active = self.active();
        self.sync(&mut active, db, &settings, now);
        // A sink just turned on shows as working until a send says otherwise,
        // so its first failure is a flip like any later one.
        self.publish(timeline);
        let heartbeat = {
            let mut beat = self.beat.lock().unwrap();
            // Never two heartbeats in one second: the second is part of the id.
            let due = !retry_all && now >= beat.next && now > beat.last && !active.is_empty();
            if due {
                beat.last = now;
                beat.next = now + settings.heartbeat_secs;
            }
            due
        };
        let heartbeat = heartbeat.then(|| self.heartbeat(timeline, &settings, now, started));
        for (&name, a) in active.iter_mut() {
            let due = retry_all || self.health().get(name).is_none_or(|h| h.retry_at <= now);
            if !due {
                continue;
            }
            let Some(mut cursor) = load_cursor(db, name) else {
                continue;
            };
            let mut save = |c: &Cursor| save_cursor(db, name, c);
            let result = self
                .deliver(
                    db,
                    a.sink.as_mut(),
                    &mut cursor,
                    &settings,
                    deadline,
                    &mut save,
                )
                .and_then(|n| match &heartbeat {
                    Some(r) => a
                        .sink
                        .send(std::slice::from_ref(r))
                        .map(|()| n + 1)
                        .map_err(|p| p.error),
                    None => Ok(n),
                });
            match result {
                Ok(n) => self.succeeded(name, n, now),
                Err(e) => self.failed(name, &e, now),
            }
        }
        let through = active
            .keys()
            .map(|name| load_cursor(db, name).map_or(0, |c| c.records))
            .min()
            .unwrap_or(i64::MAX);
        drop(active);
        if let Err(e) = db.prune_export(through, now.saturating_sub(KEEP_QUEUED)) {
            eprintln!("bigmand: could not drop sent export records: {e:#}");
        }
        self.publish(timeline);
    }

    /// Queues an item_closed or item_reopened record for each closing recorded
    /// since the last call, while anything is being sent; with export off the
    /// position just moves on, so turning it on sends no history. Closings
    /// reach the store first (Timeline::record_closings), and moving them into
    /// the queue is one transaction, so each is queued once even across a crash.
    pub fn queue_closings(&self, db: &Db, send: bool) {
        if let Err(e) = db.queue_closings(CLOSINGS_QUEUED, send, |c, item, n| {
            Record::closing(&self.identity, n as u64, c, item).to_line()
        }) {
            eprintln!("bigmand: could not queue closings for export: {e:#}");
        }
    }

    /// Queues a lifecycle record for every sink; `make` gets the record number.
    fn queue(&self, db: &Db, make: impl FnOnce(u64) -> Record) -> Result<()> {
        db.queue_export(now(), |id| make(id as u64).to_line())?;
        Ok(())
    }

    /// Records that the daemon started, when anything is being sent, with
    /// `previous`: when it last stopped and whether cleanly (`previous_stop`).
    pub fn started(&self, timeline: &Timeline, started: u64, previous: Option<(u64, bool)>) {
        let settings = ExportSettings::load(&timeline.db);
        if !settings.enabled() {
            return;
        }
        let preferences = Preferences::load(&timeline.db);
        let policy = Applied::load(&timeline.db);
        let sources = timeline.statuses();
        let last = timeline.db.last_event_id().ok().flatten();
        let body = self.health_body(&settings, &preferences, &policy, &sources, 0, last);
        let at = now().max(started);
        if let Err(e) = self.queue(&timeline.db, |n| {
            Record::lifecycle(&self.identity, Kind::Started, n, at)
                .with_health(&body)
                .with_previous(previous)
        }) {
            eprintln!("bigmand: could not queue the started record: {e:#}");
        }
        self.wake();
    }

    /// Records the stop and gives the sinks a last chance to take what is left.
    pub fn stopped(&self, timeline: &Timeline, started: u64, reason: &str) {
        if !ExportSettings::load(&timeline.db).enabled() {
            return;
        }
        let at = now();
        if let Err(e) = self.queue(&timeline.db, |n| {
            Record::stopped(&self.identity, n, at, reason)
        }) {
            eprintln!("bigmand: could not queue the stopped record: {e:#}");
        }
        self.pass(timeline, started, Instant::now() + FINAL_WAIT, true);
    }

    /// Applies a settings change around `save`: sinks being turned on start
    /// from now, a policy change (`policy`: before and after) is queued as a
    /// policy_changed record, every change as a settings_changed record, and a
    /// sink being turned off is sent what it has not had, the change included,
    /// before it is closed. Holding the sinks for the whole change keeps a
    /// concurrent pass from mixing old and new positions.
    pub fn change(
        &self,
        timeline: &Timeline,
        old: &ExportSettings,
        new: &ExportSettings,
        changes: &[Change],
        policy: Option<(&Applied, &Applied)>,
        save: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let db = &timeline.db;
        // Closings made under the old settings go out under them, before a
        // sink being turned off is sent its last records.
        self.queue_closings(db, old.enabled());
        // Only a change to the export itself touches the sinks; a check or a
        // notification category does not wait for a pass in progress.
        let mut active = (old != new).then(|| self.active());
        let mut leaving = vec![];
        for sink in SINKS {
            let (was, will) = (
                export::sink_target(sink, old),
                export::sink_target(sink, new),
            );
            if was == will {
                continue;
            }
            if was.is_some() {
                let opened = active.as_mut().and_then(|a| a.remove(sink));
                leaving.push((sink, opened, load_cursor(db, sink)));
                self.health().remove(sink);
            }
            match &will {
                Some(target) => Cursor::from_now(db, target)?.save(db, sink)?,
                None => Cursor::clear(db, sink)?,
            }
        }
        if old.enabled() || new.enabled() {
            let at = now();
            if let Some((before, after)) = policy {
                self.queue(db, |n| {
                    Record::policy_changed(&self.identity, n, at, before, after)
                })?;
            }
            for c in changes {
                self.queue(db, |n| Record::settings_changed(&self.identity, n, at, c))?;
            }
        }
        save()?;
        let deadline = Instant::now() + FINAL_WAIT;
        for (sink, opened, cursor) in leaving {
            let (Some(mut a), Some(mut cursor)) = (
                opened.or_else(|| {
                    export::sink_target(sink, old)
                        .and_then(|target| open_sink(sink, old).map(|sink| Active { target, sink }))
                }),
                cursor,
            ) else {
                continue;
            };
            if let Err(e) =
                self.deliver(db, a.sink.as_mut(), &mut cursor, old, deadline, &mut |_| {})
            {
                eprintln!(
                    "bigmand: the last records did not reach {}: {e:#}",
                    a.target
                );
            }
        }
        drop(active);
        self.publish(timeline);
        self.wake();
        Ok(())
    }

    /// Settings, each sink's cursor and how it is doing.
    pub fn status(&self, timeline: &Timeline) -> Result<ExportStatus> {
        let db = &timeline.db;
        let settings = ExportSettings::load(db);
        let health = self.health();
        let mut sinks = vec![];
        for sink in SINKS {
            let Some(target) = export::sink_target(sink, &settings) else {
                continue;
            };
            let h = health.get(sink).cloned().unwrap_or_default();
            let cursor = load_cursor(db, sink).filter(|c| c.target == target);
            sinks.push(SinkStatus {
                name: sink.into(),
                label: label(export::status_name(sink)).into(),
                target,
                ok: h.why.is_none(),
                last_error: h.last_error,
                last_sent: h.last_sent,
                retry_at: (h.retry_at > 0).then_some(h.retry_at),
                pending: cursor
                    .as_ref()
                    .map_or(Ok(0), |c| db.count_events_after(c.events))?,
                cursor: cursor.map(|c| c.events),
            });
        }
        Ok(ExportStatus {
            settings,
            default_file: export::default_file(),
            sinks,
        })
    }

    /// Sends one test record through each sink that is on. Positions do not move.
    pub fn test(&self, timeline: &Timeline) -> Result<Vec<SinkResult>> {
        let settings = ExportSettings::load(&timeline.db);
        if !settings.enabled() {
            anyhow::bail!("Nothing is being sent. Turn on the system journal or a file first: bigman export set --journald on");
        }
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let record = Record::test(&self.identity, millis);
        let mut active = self.active();
        self.sync(&mut active, &timeline.db, &settings, now());
        Ok(active
            .iter_mut()
            .map(|(name, a)| {
                let result = a.sink.send(std::slice::from_ref(&record));
                SinkResult {
                    name: (*name).into(),
                    target: a.target.clone(),
                    ok: result.is_ok(),
                    detail: match result {
                        Ok(()) => record.id.clone(),
                        Err(p) => format!("{:#}", p.error),
                    },
                }
            })
            .collect())
    }
}

/// The forwarder thread: a pass every second, or at once when woken. Each
/// pass first re-reads the policy file, so a change is in force within a
/// second and no heartbeat can carry a stale policy.
pub fn start(
    daemon: &std::sync::Arc<Daemon>,
    stop: &bigman_core::runner::Cancel,
) -> std::thread::JoinHandle<()> {
    let (daemon, stop) = (daemon.clone(), stop.clone());
    let forward = move || {
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            daemon.refresh_policy();
            daemon.exporter.pass(
                &daemon.timeline,
                daemon.started,
                Instant::now() + Duration::from_secs(10),
                false,
            );
            daemon.exporter.sleep(Duration::from_secs(1));
        }
    };
    std::thread::Builder::new()
        .name("export".into())
        .spawn(forward)
        .expect("a thread for the export forwarder")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bigman_core::model::{Observation, Severity, SourceId};

    /// Takes `room` records, then fails until given more room.
    struct Flaky {
        room: usize,
        got: Vec<String>,
    }

    impl Sink for Flaky {
        fn send(&mut self, records: &[Record]) -> Result<(), Partial> {
            for (sent, r) in records.iter().enumerate() {
                if self.room == 0 {
                    return Err(Partial {
                        sent,
                        error: anyhow::anyhow!("full"),
                    });
                }
                self.room -= 1;
                self.got.push(r.summary.clone().unwrap_or_default());
            }
            Ok(())
        }
    }

    fn record(db: &Db, key: &str, severity: Severity) {
        db.record(&Observation {
            at: 100,
            source: SourceId::Scan,
            key: key.into(),
            rule: None,
            severity,
            summary: key.into(),
            evidence: String::new(),
            link: None,
        })
        .unwrap();
    }

    #[test]
    fn a_send_that_stops_part_way_resumes_at_the_first_record_not_taken() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let exporter = Exporter::new(&db).unwrap();
        let settings = ExportSettings {
            min_severity: Severity::Review,
            ..ExportSettings::default()
        };
        for (key, severity) in [
            ("a", Severity::High),
            ("skipped", Severity::Info),
            ("b", Severity::Review),
            ("c", Severity::High),
            ("d", Severity::High),
        ] {
            record(&db, key, severity);
        }
        db.queue_export(100, |n| {
            Record::stopped(&exporter.identity, n as u64, 100, "signal").to_line()
        })
        .unwrap();
        let mut cursor = Cursor {
            target: "t".into(),
            events: 0,
            records: 0,
        };
        let mut sink = Flaky {
            room: 3,
            got: vec![],
        };
        let far = Instant::now() + Duration::from_secs(5);
        let mut saves = 0;
        let error = exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {
                saves += 1
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "full");
        // The stop was queued after every entry, so it waits for them.
        assert_eq!(sink.got, ["a", "b", "c"]);
        // "d" (id 5) is the first not taken: everything before it is done,
        // including the Info entry that was skipped on purpose.
        assert_eq!((cursor.records, cursor.events), (0, 4));
        assert!(saves >= 1, "the position is saved as it moves");

        sink.room = 10;
        let sent = exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(sent, 2);
        assert_eq!(
            sink.got,
            ["a", "b", "c", "d", "Bigman stopped (signal)"],
            "nothing lost, nothing twice"
        );
        assert_eq!((cursor.records, cursor.events), (1, 5));
    }

    /// Takes everything, but says it has room for only `room` more.
    struct Paced {
        room: usize,
        got: Vec<String>,
    }

    impl Sink for Paced {
        fn send(&mut self, records: &[Record]) -> Result<(), Partial> {
            self.room = self.room.saturating_sub(records.len());
            self.got.extend(
                records
                    .iter()
                    .map(|r| r.summary.clone().unwrap_or_default()),
            );
            Ok(())
        }

        fn room(&mut self) -> Option<usize> {
            Some(self.room)
        }
    }

    #[test]
    fn a_sink_out_of_room_gets_the_rest_later_without_a_failure() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let exporter = Exporter::new(&db).unwrap();
        let settings = ExportSettings::default();
        for key in ["a", "b", "c", "d", "e"] {
            record(&db, key, Severity::Info);
        }
        let mut cursor = Cursor {
            target: "t".into(),
            events: 0,
            records: 0,
        };
        let mut sink = Paced {
            room: 2,
            got: vec![],
        };
        let far = Instant::now() + Duration::from_secs(5);
        let sent = exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!((sent, cursor.events), (2, 2), "stops at the room it had");
        sink.room = 10;
        exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(sink.got, ["a", "b", "c", "d", "e"]);
        assert_eq!(cursor.events, 5);
    }

    #[test]
    fn a_paced_backlog_keeps_stopped_last_and_finishes_after_the_next_start() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let exporter = Exporter::new(&db).unwrap();
        let settings = ExportSettings::default();
        for key in ["a", "b", "c", "d", "e"] {
            record(&db, key, Severity::Info);
        }
        let queue = |make: &dyn Fn(u64) -> Record| {
            db.queue_export(100, |n| make(n as u64).to_line()).unwrap();
        };
        queue(&|n| Record::stopped(&exporter.identity, n, 100, "signal"));
        let mut cursor = Cursor {
            target: "t".into(),
            events: 0,
            records: 0,
        };
        // The stop's last pass, with room for only three under the pace:
        // stopped waits behind the entries before it, and nothing is dropped.
        let mut sink = Paced {
            room: 3,
            got: vec![],
        };
        let far = Instant::now() + Duration::from_secs(3);
        exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(sink.got, ["a", "b", "c"]);
        // The next start queues started after them; the rest go first, in order.
        queue(&|n| {
            let mut r = Record::lifecycle(&exporter.identity, Kind::Started, n, 200);
            r.summary = Some("Bigman started".into());
            r
        });
        sink.room = 100;
        exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(
            sink.got,
            [
                "a",
                "b",
                "c",
                "d",
                "e",
                "Bigman stopped (signal)",
                "Bigman started"
            ]
        );
        // With room, stopped goes out last in the same pass.
        record(&db, "f", Severity::Info);
        queue(&|n| Record::stopped(&exporter.identity, n, 300, "request"));
        sink.room = 2;
        exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(sink.got[7..], ["f", "Bigman stopped (request)"]);
    }

    #[test]
    fn entries_and_queued_records_leave_in_the_order_they_happened() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let exporter = Exporter::new(&db).unwrap();
        let settings = ExportSettings::default();
        let queue = |reason: &str| {
            db.queue_export(100, |n| {
                Record::stopped(&exporter.identity, n as u64, 100, reason).to_line()
            })
            .unwrap();
        };
        queue("first");
        record(&db, "a", Severity::Info);
        record(&db, "b", Severity::High);
        queue("second");
        queue("third");
        record(&db, "c", Severity::Review);
        queue("last");
        let mut cursor = Cursor {
            target: "t".into(),
            events: 0,
            records: 0,
        };
        let mut sink = Flaky {
            room: 100,
            got: vec![],
        };
        let far = Instant::now() + Duration::from_secs(5);
        let sent = exporter
            .deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {})
            .unwrap();
        assert_eq!(sent, 7);
        assert_eq!(
            sink.got,
            [
                "Bigman stopped (first)",
                "a",
                "b",
                "Bigman stopped (second)",
                "Bigman stopped (third)",
                "c",
                "Bigman stopped (last)"
            ]
        );
        // A sink that fails between them resumes in the same order.
        let mut cursor = Cursor {
            target: "t".into(),
            events: 0,
            records: 0,
        };
        let mut got = vec![];
        for room in [2, 1, 3, 100] {
            let mut sink = Flaky { room, got: vec![] };
            let _ = exporter.deliver(&db, &mut sink, &mut cursor, &settings, far, &mut |_| {});
            got.extend(sink.got);
        }
        assert_eq!(got, sink.got, "the same order, nothing lost or repeated");
    }

    #[test]
    fn the_previous_stop_is_clean_only_when_recorded_after_the_last_heartbeat() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        assert_eq!(previous_stop(&db), None, "a first start knows nothing");
        let beat = |last: u64| {
            let mut t: serde_json::Value = serde_json::to_value(Tracker::default()).unwrap();
            t["daemon_last"] = last.into();
            db.set_setting(Tracker::KEY, &t.to_string()).unwrap();
        };
        beat(1_000);
        assert_eq!(
            previous_stop(&db),
            Some((1_000, false)),
            "killed: last seen alive"
        );
        db.set_setting(DAEMON_STOPPED, "1002").unwrap();
        assert_eq!(previous_stop(&db), Some((1_002, true)));
        // Started again and killed a few seconds after the clean stop.
        beat(1_010);
        assert_eq!(previous_stop(&db), Some((1_010, false)));
    }

    #[test]
    fn failures_back_off_up_to_five_minutes_and_a_success_clears_them() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        let exporter = Exporter::new(&db).unwrap();
        let e = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let waits: Vec<u64> = (0..12)
            .map(|_| {
                exporter.failed("file", &e, 1_000);
                exporter.health()["file"].retry_at - 1_000
            })
            .collect();
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300, 300, 300]);
        assert_eq!(
            exporter.health()["file"].why,
            Some(SkipReason::PermissionDenied)
        );
        exporter.succeeded("file", 1, 2_000);
        let h = exporter.health()["file"].clone();
        assert!(
            h.why.is_none() && h.retry_at == 0 && h.failures == 0 && h.last_sent == Some(2_000)
        );
    }
}
