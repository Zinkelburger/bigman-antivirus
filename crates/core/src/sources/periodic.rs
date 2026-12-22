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
    checks::{changes, channels, inventory, known_bad, scan, setup},
    model::{Report, SkipReason, SourceId},
    runner::{self, Cancel},
    store::{db::EventQuery, Store},
};
use std::{collections::BTreeSet, time::Duration};

const HOUR: u64 = 3_600;
const DAY: u64 = 86_400;
/// After a package transaction, wait for the package manager to finish.
const SETTLE: u64 = 120;

/// How soon after one run a changed file may bring the next: with the pass that
/// sees the change and the one that finds it settled, ten minutes in all.
const SOONEST: u64 = 8 * 60;
/// The longest a changed startup file waits for its comparison.
pub const STARTUP_NOTICED: u64 = 10 * 60;

/// What one run does: `Ok(None)` when it is not due after all (the signatures
/// were brought up to date by the packaged timer, say), so the next try comes
/// on the next pass rather than a period later; `Err` when it cannot run at
/// all (no ClamAV), which Setup shows as a gap, not as a check that ran.
type Run = dyn FnMut(&Ctx, &Cancel) -> Result<Option<anyhow::Result<Report>>, Gap> + Send;

pub struct Periodic {
    name: &'static str,
    /// Between runs that happened.
    every: u64,
    /// Before the first run on a fresh install, so starting Bigman (or a test)
    /// does not begin with heavy reads or a download.
    first: u64,
    /// Also run once a package transaction has settled.
    after_packages: bool,
    /// Also run soon after this changes: a cheap look at what the check reads.
    stamp: Option<Box<dyn FnMut() -> String + Send>>,
    /// How soon after one run such a change may bring the next.
    soonest: u64,
    /// The stamp of the last pass, to see that a change has settled.
    seen: Option<String>,
    /// The report subject, so the reports source leaves the report to this one.
    subject: &'static str,
    run: Box<Run>,
    stop: Cancel,
}

/// The setting that holds when a scheduled check last ran. It is written only
/// by a run (and, as 0, by `run_soon`), so it is absent until the check ran.
pub fn last_run_key(name: &str) -> String {
    format!("{name}.last_run")
}

/// The setting that holds when a check that never ran is first due: the wait
/// after a fresh install, kept apart from `last_run` so that "when it last
/// ran" stays empty until it has.
fn first_due_key(name: &str) -> String {
    format!("{name}.first_due")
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
/// person said they recognise the startup files, the view should show the comparison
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
    /// The startup and login files against the list you recognised,
    /// within ten minutes of a change to one of them, after package changes,
    /// and every six hours whatever happened. The first comparison, ten
    /// minutes after Bigman first starts, lists what is there for you to look
    /// through and say you recognise; Bigman never does that for you.
    pub fn startup(stop: Cancel) -> Self {
        Periodic {
            name: "startup",
            every: 6 * HOUR,
            first: 600,
            after_packages: true,
            stamp: Some(Box::new(changes::stamp)),
            soonest: SOONEST,
            seen: None,
            subject: "Startup and system configuration",
            run: Box::new(|ctx, stop| {
                Ok(Some(changes::changes(ctx.store, stop).and_then(|r| {
                    ctx.store.save(&r)?;
                    Ok(r)
                })))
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
            stamp: None,
            soonest: SOONEST,
            seen: None,
            subject: "This computer",
            run: Box::new(|ctx, _| {
                let r = channels::channels();
                Ok(Some(ctx.store.save(&r).map(|_| r)))
            }),
            stop,
        }
    }

    /// What you install with npm, pip, cargo and the like, and as extensions,
    /// looked up in public lists of malicious ones within a few minutes of a
    /// change. The lists are downloaded then, when the copy here is a day old,
    /// and never on a day nothing was installed. No name is sent anywhere.
    pub fn installs(stop: Cancel) -> Self {
        let mut watch = inventory::Watch::default();
        let halt = stop.clone();
        let mut failed = 0;
        Periodic {
            name: "installs",
            // Only after a change.
            every: 100 * 365 * DAY,
            first: 600,
            after_packages: false,
            stamp: Some(Box::new(move || {
                watch.stamp(&inventory::Where::current(), &halt)
            })),
            soonest: 120,
            seen: None,
            subject: known_bad::SUBJECT,
            run: Box::new(move |ctx, stop| {
                // With no network the lists are asked for again in an hour.
                if ctx.now < failed + HOUR {
                    return Ok(None);
                }
                if let Err(e) = known_bad::refresh(ctx.store, stop) {
                    failed = ctx.now;
                    return Err(gap(SkipReason::Failed, format!("{e:#}")));
                }
                let all = inventory::take(&inventory::Where::current(), stop);
                Ok(Some(known_bad::check(
                    ctx.store,
                    &all,
                    Default::default(),
                    stop,
                )))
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
            stamp: None,
            soonest: SOONEST,
            seen: None,
            subject: "Private ClamAV definitions",
            run: Box::new(|ctx, stop| {
                if !runner::available("freshclam") {
                    return Err(gap(
                        SkipReason::ToolMissing,
                        "ClamAV is not installed, so there are no malware signatures to download. Install ClamAV, or turn Update malware signatures off.",
                    ));
                }
                // The same rule as the packaged timer's run (bigman update
                // --scheduled): at most one download a day, whoever asks first.
                let updated = match scan::update_if_due(ctx.store, stop) {
                    Ok(None) => return Ok(None),
                    Ok(Some(r)) => Ok(r),
                    Err(e) => Err(e),
                };
                if updated.as_ref().is_ok_and(|r| r.errors.is_empty()) {
                    first_scan(ctx, stop);
                }
                Ok(Some(updated))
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
        let stored = |key: &str| {
            ctx.db
                .setting(key)
                .ok()
                .flatten()
                .and_then(|v| v.parse::<u64>().ok())
        };
        // Taken before the run, so a change during it brings another.
        let stamp = self.stamp.as_mut().map(|look| look());
        let stamp_key = format!("{}.stamp", self.name);
        let settled = std::mem::replace(&mut self.seen, stamp.clone()) == stamp;
        let due = match stored(&key) {
            // Asked for with `run_soon`, or ran before: on its period, or
            // once a package transaction since then has settled.
            Some(0) => true,
            Some(last) => {
                ctx.now >= last + self.every
                    || (settled
                        && ctx.now >= last + self.soonest
                        && stamp.is_some()
                        && ctx
                            .db
                            .setting(&stamp_key)
                            .ok()
                            .flatten()
                            .is_some_and(|then| Some(then) != stamp))
                    || (self.after_packages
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
                            .is_some_and(|t| t.at + SETTLE <= ctx.now))
            }
            // Never ran. A fresh install waits before its first run, not at
            // start; when that is due has a setting of its own.
            None => {
                let first = first_due_key(self.name);
                match stored(&first) {
                    Some(at) => ctx.now >= at,
                    None => {
                        let _ = ctx
                            .db
                            .set_setting(&first, &(ctx.now + self.first).to_string());
                        false
                    }
                }
            }
        };
        if !due {
            return Ok(Collected::default());
        }
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .insert(self.subject.to_string());
        let ran = (self.run)(ctx, &self.stop);
        if let Ok(Some(Ok(r))) = &ran {
            // The report is this source's to post; the reports source leaves it alone.
            let _ = ctx
                .db
                .touch(&format!("report-id:{}", r.id), SourceId::Scan, r.created);
        }
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .remove(self.subject);
        let Some(result) = ran? else {
            return Ok(Collected::default());
        };
        let _ = ctx.db.set_setting(&key, &ctx.now.to_string());
        if let Some(stamp) = &stamp {
            let _ = ctx.db.set_setting(&stamp_key, stamp);
        }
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
            stamp: None,
            soonest: SOONEST,
            seen: None,
            subject: "Startup and system configuration",
            run: Box::new(move |ctx, _| {
                runs.fetch_add(1, Ordering::SeqCst);
                let mut r = Report::new("Persistence changes", "Startup and system configuration");
                for (rule, severity) in findings.lock().unwrap().iter() {
                    r.add(rule, *severity, rule, "evidence", "");
                }
                Ok(Some(ctx.store.save(&r).map(|_| r)))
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
        assert_eq!(last_run(&w.db, "startup"), None);
        pass(&mut p, &w, t);
        pass(&mut p, &w, t + 60);
        assert_eq!(runs.load(Ordering::SeqCst), 0, "nothing runs at start");
        assert_eq!(
            last_run(&w.db, "startup"),
            None,
            "waiting for the first run is not having run"
        );
        pass(&mut p, &w, t + 599);
        assert_eq!(runs.load(Ordering::SeqCst), 0);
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
    fn a_check_that_cannot_run_is_a_gap_and_has_no_last_run() {
        let w = world();
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = tries.clone();
        let installed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tool = installed.clone();
        // As the signature download does without ClamAV, then with it and
        // signatures the packaged timer already brought up to date.
        let mut p = Periodic {
            name: "signatures",
            every: HOUR,
            first: 600,
            after_packages: false,
            stamp: None,
            soonest: SOONEST,
            seen: None,
            subject: "Private ClamAV definitions",
            run: Box::new(move |_, _| {
                counted.fetch_add(1, Ordering::SeqCst);
                if tool.load(Ordering::SeqCst) {
                    Ok(None)
                } else {
                    Err(gap(SkipReason::ToolMissing, "ClamAV is not installed"))
                }
            }),
            stop: runner::cancel(),
        };
        let t = 4_000_000;
        let ctx = |now| Ctx {
            db: &w.db,
            store: &w.store,
            now,
        };
        assert!(p.collect(&ctx(t)).is_ok(), "the wait after install");
        assert_eq!(tries.load(Ordering::SeqCst), 0);
        let missing = p.collect(&ctx(t + 600)).err().expect("a gap");
        assert_eq!(missing.why, SkipReason::ToolMissing);
        assert_eq!(last_run(&w.db, "signatures"), None, "it did not run");
        // Still a gap a pass later, and again a day later.
        assert!(p.collect(&ctx(t + 660)).is_err());
        assert!(p.collect(&ctx(t + DAY)).is_err());
        assert_eq!(last_run(&w.db, "signatures"), None);
        // The tool arrives; nothing was due, so there is still no run to show.
        installed.store(true, Ordering::SeqCst);
        assert!(p.collect(&ctx(t + DAY + 60)).is_ok());
        assert_eq!(last_run(&w.db, "signatures"), None);
        assert_eq!(tries.load(Ordering::SeqCst), 4);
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
    fn a_changed_startup_file_is_compared_within_ten_minutes_once_it_settles() {
        let w = world();
        let runs = Arc::new(AtomicUsize::new(0));
        let mut p = counting(Arc::default(), runs.clone());
        let files = Arc::new(std::sync::Mutex::new("a".to_string()));
        let look = files.clone();
        p.stamp = Some(Box::new(move || look.lock().unwrap().clone()));
        let ran = || runs.load(Ordering::SeqCst);
        let t = 5_000_000;
        pass(&mut p, &w, t);
        pass(&mut p, &w, t + 600);
        assert_eq!(ran(), 1);
        for minute in 1..60 {
            pass(&mut p, &w, t + 600 + 60 * minute);
        }
        assert_eq!(ran(), 1, "nothing changed");

        let changed = t + 600 + HOUR;
        *files.lock().unwrap() = "b".into();
        pass(&mut p, &w, changed);
        assert_eq!(ran(), 1, "it may still be being written");
        *files.lock().unwrap() = "c".into();
        pass(&mut p, &w, changed + 60);
        assert_eq!(ran(), 1);
        pass(&mut p, &w, changed + 120);
        assert_eq!(ran(), 2, "settled");
        // One that comes right after a run waits, but not longer than promised.
        *files.lock().unwrap() = "d".into();
        let again = changed + 121;
        let mut at = again;
        while ran() == 2 {
            at += 60;
            pass(&mut p, &w, at);
        }
        assert!(at - changed - 120 >= SOONEST, "not after every change");
        assert!(at - again <= STARTUP_NOTICED, "{}", at - again);
        for minute in 1..60 {
            pass(&mut p, &w, at + 60 * minute);
        }
        assert_eq!(ran(), 3, "once for each change");
    }

    #[test]
    fn an_install_is_looked_up_within_five_minutes_and_a_quiet_year_never() {
        let w = world();
        let runs = Arc::new(AtomicUsize::new(0));
        let mut p = counting(Arc::default(), runs.clone());
        let real = Periodic::installs(Cancel::default());
        (p.every, p.first, p.soonest) = (real.every, real.first, real.soonest);
        let files = Arc::new(std::sync::Mutex::new(0));
        let look = files.clone();
        p.stamp = Some(Box::new(move || look.lock().unwrap().to_string()));
        let ran = || runs.load(Ordering::SeqCst);
        let t = 5_000_000;
        pass(&mut p, &w, t);
        let first = t + p.first;
        pass(&mut p, &w, first);
        assert_eq!(ran(), 1, "what is there already, once");
        for day in 1..365 {
            pass(&mut p, &w, t + day * DAY);
        }
        assert_eq!(ran(), 1);
        // The next install, and one right after its look.
        let mut at = t + 366 * DAY;
        for n in 2..4 {
            *files.lock().unwrap() = n;
            let changed = at;
            while ran() < n {
                at += 60;
                assert!(at - changed <= 300, "install {n}");
                pass(&mut p, &w, at);
            }
        }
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
