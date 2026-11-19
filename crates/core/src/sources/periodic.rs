//! Read-only checks Bigman runs on a schedule, so nobody has to press a
//! button for them: the startup-file comparison, the package-source audit and
//! the malware signature download. Each runs on its period (some also shortly
//! after a package transaction), saves its report when the result differs from
//! the last one it saved, and enters it in the timeline only when it says
//! something the last entry did not, as the daily updates check does. The same
//! result run after run is not a new entry, so it never reopens an entry you
//! dealt with.
use super::{gap, Collected, Ctx, Gap, Source};
use crate::{
    checks::{changes, channels, doctor, scan, setup},
    model::{Report, SkipReason, SourceId},
    runner::{self, Cancel},
    store::{db::EventQuery, Store},
};
use std::{collections::BTreeSet, time::Duration};

const HOUR: u64 = 3_600;
const DAY: u64 = 86_400;
/// After a package transaction, wait for the package manager to finish.
const SETTLE: u64 = 120;

/// What one run does: `None` when it is not due after all (no ClamAV, say),
/// so the next try comes on the next pass rather than a period later.
type Run = dyn FnMut(&Ctx, &Cancel) -> Option<anyhow::Result<Report>> + Send;

pub struct Periodic {
    name: &'static str,
    /// Between runs that happened.
    every: u64,
    /// Before the first run on a fresh install, so starting Bigman (or a test)
    /// does not begin with heavy reads or a download.
    first: u64,
    /// Also run once a package transaction has settled.
    after_packages: bool,
    /// The report subject, so the reports source leaves the report to this one.
    subject: &'static str,
    run: Box<Run>,
    stop: Cancel,
}

/// The setting that holds when a scheduled check last ran.
pub fn last_run_key(name: &str) -> String {
    format!("{name}.last_run")
}

/// When a scheduled check last ran, if it ever did.
pub fn last_run(db: &crate::store::db::Db, name: &str) -> Option<u64> {
    db.setting(&last_run_key(name))
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|t| *t > 0)
}

/// Asks a scheduled check to run on its next pass (within a minute): after the
/// startup files were marked as known, the view should show the comparison
/// against the new baseline without waiting six hours.
pub fn run_soon(db: &crate::store::db::Db, name: &str) {
    let _ = db.set_setting(&last_run_key(name), "0");
}

/// The period of each scheduled check, for Setup and the views that say when
/// the next one comes.
pub fn period(name: &str) -> Option<u64> {
    match name {
        "startup" => Some(6 * HOUR),
        "package_sources" => Some(DAY),
        "signatures" => Some(DAY),
        _ => None,
    }
}

/// Everything that makes two reports of one check the same result: what was
/// found, what could not be read, and the digest of what was looked at.
fn fingerprint(r: &Report) -> String {
    let skipped: Vec<_> = r
        .coverage
        .skipped
        .iter()
        .map(|s| (&s.what, &s.detail))
        .collect();
    let findings: Vec<_> = r
        .findings
        .iter()
        .map(|f| (&f.rule, f.severity, &f.summary, &f.evidence))
        .collect();
    crate::store::digest(
        serde_json::to_string(&(&r.kind, &r.subject, findings, &r.errors, skipped, &r.sha256))
            .unwrap_or_default()
            .as_bytes(),
    )
}

impl Periodic {
    /// The startup and login files against the baseline you marked as known,
    /// every six hours and after package changes. The first comparison, ten
    /// minutes after Bigman first starts, lists what is there for you to look
    /// through and mark as known; Bigman never does that for you.
    pub fn startup(stop: Cancel) -> Self {
        Periodic {
            name: "startup",
            every: 6 * HOUR,
            first: 600,
            after_packages: true,
            subject: "Startup and system configuration",
            run: Box::new(|ctx, stop| {
                Some(changes::changes(ctx.store, stop).and_then(|r| {
                    ctx.store.save(&r)?;
                    Ok(r)
                }))
            }),
            stop,
        }
    }

    /// Package sources (repositories, keys, priorities), read from their
    /// configuration once a day and after package changes. Nothing is contacted.
    pub fn package_sources(stop: Cancel) -> Self {
        Periodic {
            name: "package_sources",
            every: DAY,
            first: 900,
            after_packages: true,
            subject: "This computer",
            run: Box::new(|ctx, _| {
                let r = channels::channels();
                Some(ctx.store.save(&r).map(|_| r))
            }),
            stop,
        }
    }

    /// ClamAV's malware signatures, into Bigman's private folder, once they
    /// are a day old (or missing) and ClamAV is installed; a failed download is
    /// tried again an hour later. Uses the network for public data only. The
    /// first time signatures arrive, the files already in Downloads are scanned
    /// once, when Check new downloads is on, so the first scan needs nobody.
    pub fn signatures(stop: Cancel) -> Self {
        Periodic {
            name: "signatures",
            every: HOUR,
            first: 600,
            after_packages: false,
            subject: "Private ClamAV definitions",
            run: Box::new(|ctx, stop| {
                if !runner::available("freshclam") {
                    return None;
                }
                let fresh = doctor::signatures(ctx.store)
                    .is_some_and(|s| ctx.now.saturating_sub(s.updated) < DAY);
                if fresh {
                    return None;
                }
                let updated = scan::update(ctx.store, stop);
                if updated.as_ref().is_ok_and(|r| r.errors.is_empty()) {
                    first_scan(ctx, stop);
                }
                Some(updated)
            }),
            stop,
        }
    }
}

const FIRST_SCAN: &str = "signatures.first_scan";

/// Once: the files already in Downloads, scanned with the first signatures.
/// New ones are checked by the Downloads watch as they arrive.
fn first_scan(ctx: &Ctx, stop: &Cancel) {
    if ctx.db.setting(FIRST_SCAN).ok().flatten().is_some()
        || !super::Preferences::load(ctx.db).watch_downloads
    {
        return;
    }
    let _ = ctx.db.set_setting(FIRST_SCAN, &ctx.now.to_string());
    let already = ctx
        .store
        .history()
        .unwrap_or_default()
        .iter()
        .any(|r| r.kind == "File scan");
    let downloads = setup::downloads();
    if !already && downloads.is_dir() {
        // Its report enters the timeline like any scan you run.
        let _ = scan::scan(ctx.store, &downloads, stop);
    }
}

impl Source for Periodic {
    fn name(&self) -> &'static str {
        self.name
    }
    fn interval(&self) -> Duration {
        Duration::from_secs(60)
    }
    fn collect(&mut self, ctx: &Ctx) -> Result<Collected, Gap> {
        let key = last_run_key(self.name);
        let Some(last) = ctx
            .db
            .setting(&key)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
        else {
            // A fresh install waits before its first run, not at start.
            let _ = ctx.db.set_setting(
                &key,
                &(ctx.now + self.first)
                    .saturating_sub(self.every)
                    .to_string(),
            );
            return Ok(Collected::default());
        };
        let after_change = self.after_packages
            && ctx
                .db
                .events(&EventQuery {
                    since: last + 1,
                    until: None,
                    sources: vec![SourceId::Receipt],
                    limit: 1,
                })
                .unwrap_or_default()
                .first()
                .is_some_and(|t| t.at + SETTLE <= ctx.now);
        if ctx.now < last + self.every && !after_change {
            return Ok(Collected::default());
        }
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .insert(self.subject.to_string());
        let ran = (self.run)(ctx, &self.stop);
        if let Some(Ok(r)) = &ran {
            // The report is this source's to post; the reports source leaves it alone.
            let _ = ctx
                .db
                .touch(&format!("report-id:{}", r.id), SourceId::Scan, r.created);
        }
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .remove(self.subject);
        let Some(result) = ran else {
            return Ok(Collected::default());
        };
        let _ = ctx.db.set_setting(&key, &ctx.now.to_string());
        let r = result.map_err(|e| gap(SkipReason::Failed, format!("{e:#}")))?;
        Ok(Collected {
            observations: self.entry(ctx.db, ctx.store, &r).into_iter().collect(),
            ..Default::default()
        })
    }
}

impl Periodic {
    /// Keeps the report only when its result differs from the last one kept,
    /// and returns its timeline entry when it is worth one.
    fn entry(
        &self,
        db: &crate::store::db::Db,
        store: &Store,
        r: &Report,
    ) -> Option<crate::model::Observation> {
        let saved_key = format!("{}.saved", self.name);
        let print = fingerprint(r);
        if db.setting(&saved_key).ok().flatten().as_deref() == Some(print.as_str()) {
            // The same result as the last one kept: this run's copy is not needed.
            forget(store, &r.id);
            return None;
        }
        let _ = db.set_setting(&saved_key, &print);
        let posted_key = format!("{}.posted", self.name);
        let previous: Option<(String, BTreeSet<String>)> = db
            .setting(&posted_key)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok());
        let post = super::updates::worth_posting(r, previous.as_ref());
        let now = (super::reports::report_key(r), super::updates::identities(r));
        let _ = db.set_setting(
            &posted_key,
            &serde_json::to_string(&now).unwrap_or_default(),
        );
        post.then(|| super::reports::report_observation(r))
    }
}

/// Removes a report that repeats the last one kept, so a check that runs four
/// times a day does not fill the history with copies.
fn forget(store: &Store, id: &str) {
    if uuid::Uuid::parse_str(id).is_err() {
        return;
    }
    for folder in ["reports", "summaries"] {
        let _ = std::fs::remove_file(store.root.join(folder).join(format!("{id}.json")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::Severity, store::db::Db};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct World {
        _dir: tempfile::TempDir,
        db: Db,
        store: Store,
    }

    fn world() -> World {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(Some(dir.path().join("state"))).unwrap();
        let db = Db::open(&dir.path().join("bigman.db")).unwrap();
        World {
            _dir: dir,
            db,
            store,
        }
    }

    /// A check that returns what `findings` holds at each run, counting runs.
    fn counting(
        findings: Arc<std::sync::Mutex<Vec<(&'static str, Severity)>>>,
        runs: Arc<AtomicUsize>,
    ) -> Periodic {
        Periodic {
            name: "startup",
            every: 6 * HOUR,
            first: 600,
            after_packages: true,
            subject: "Startup and system configuration",
            run: Box::new(move |ctx, _| {
                runs.fetch_add(1, Ordering::SeqCst);
                let mut r = Report::new("Persistence changes", "Startup and system configuration");
                for (rule, severity) in findings.lock().unwrap().iter() {
                    r.add(rule, *severity, rule, "evidence", "");
                }
                Some(ctx.store.save(&r).map(|_| r))
            }),
            stop: runner::cancel(),
        }
    }

    fn pass(p: &mut Periodic, w: &World, now: u64) -> Collected {
        p.collect(&Ctx {
            db: &w.db,
            store: &w.store,
            now,
        })
        .unwrap()
    }

    #[test]
    fn waits_after_a_fresh_install_then_runs_on_its_period() {
        let w = world();
        let findings = Arc::new(std::sync::Mutex::new(vec![]));
        let runs = Arc::new(AtomicUsize::new(0));
        let mut p = counting(findings, runs.clone());
        let t = 1_000_000;
        pass(&mut p, &w, t);
        pass(&mut p, &w, t + 60);
        assert_eq!(runs.load(Ordering::SeqCst), 0, "nothing runs at start");
        pass(&mut p, &w, t + 600);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            1,
            "the first run comes ten minutes in"
        );
        assert_eq!(last_run(&w.db, "startup"), Some(t + 600));
        pass(&mut p, &w, t + 600 + HOUR);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        pass(&mut p, &w, t + 600 + 6 * HOUR);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "then every six hours");
        run_soon(&w.db, "startup");
        assert_eq!(last_run(&w.db, "startup"), None);
        pass(&mut p, &w, t + 600 + 6 * HOUR + 60);
        assert_eq!(
            runs.load(Ordering::SeqCst),
            3,
            "run_soon runs it on the next pass"
        );
    }

    #[test]
    fn the_same_result_is_kept_and_entered_once() {
        let w = world();
        let findings = Arc::new(std::sync::Mutex::new(vec![(
            "persistence.change",
            Severity::Review,
        )]));
        let runs = Arc::new(AtomicUsize::new(0));
        let mut p = counting(findings.clone(), runs);
        let t = 2_000_000;
        pass(&mut p, &w, t);
        let first = pass(&mut p, &w, t + 600);
        assert_eq!(first.observations.len(), 1, "the first result is an entry");
        let again = pass(&mut p, &w, t + 600 + 6 * HOUR);
        assert!(again.observations.is_empty(), "the same result is not");
        let kept = w
            .store
            .history()
            .unwrap()
            .iter()
            .filter(|r| r.kind == "Persistence changes")
            .count();
        assert_eq!(kept, 1, "nor is it kept twice");
        findings.lock().unwrap().clear();
        let cleared = pass(&mut p, &w, t + 600 + 12 * HOUR);
        assert_eq!(
            cleared.observations.len(),
            1,
            "a different result is an entry"
        );
        assert!(w
            .db
            .seen(&format!("report-id:{}", w.store.history().unwrap()[0].id))
            .unwrap());
    }

    #[test]
    fn a_settled_package_transaction_brings_the_next_run_forward() {
        let w = world();
        let runs = Arc::new(AtomicUsize::new(0));
        let mut p = counting(Arc::default(), runs.clone());
        let t = 3_000_000;
        pass(&mut p, &w, t);
        pass(&mut p, &w, t + 600);
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        w.db.record(&crate::model::Observation {
            at: t + 700,
            source: SourceId::Receipt,
            key: "receipt:dnf:1".into(),
            rule: None,
            severity: Severity::Info,
            summary: "dnf installed 1 package".into(),
            evidence: String::new(),
            link: None,
        })
        .unwrap();
        pass(&mut p, &w, t + 760);
        assert_eq!(runs.load(Ordering::SeqCst), 1, "not while it settles");
        pass(&mut p, &w, t + 830);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "then at once");
    }
}
