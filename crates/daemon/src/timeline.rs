//! Live collection: every source on its own thread and interval, results into the
//! store, pushes to subscribers, and the notification batch.
use crate::Daemon;
use anyhow::Result;
use bigman_core::{
    checks::{
        preview::DECISION_SECS,
        receipt::{self, Receipt},
    },
    ipc::{Decision, Live, Waiting},
    model::{now, Event, Link, Observation, Severity, SkipReason, SourceId},
    notify::{Batch, Notice, NotificationSettings},
    platform::Notifier,
    platform::Transaction,
    runner::Cancel,
    sources::{label, Ctx, Preferences, Source, SourceStatus},
    store::{db::Db, Store},
    usage::{self, UsageEntry, UsageKind},
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::Ordering,
        mpsc::{sync_channel, Receiver, SyncSender, TrySendError},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::Duration,
};

/// Pushes a subscriber may fall behind by before it is dropped; it then
/// resubscribes and reloads rather than silently missing entries.
const BACKLOG: usize = 4096;
/// Status flips kept for the export before the oldest are dropped.
const FLIPS_KEPT: usize = 1_000;

struct Subscriber {
    events: bool,
    samples: bool,
    tx: SyncSender<Live>,
}

pub struct Timeline {
    pub db: Db,
    subscribers: Mutex<Vec<Subscriber>>,
    statuses: Mutex<BTreeMap<&'static str, SourceStatus>>,
    /// Statuses that flipped (working to not, on to off, and back) since the
    /// export last took them, with when.
    flips: Mutex<Vec<(u64, SourceStatus)>>,
    /// Sources still showing the placeholder status they start with: their
    /// first real status is not a flip.
    fresh: Mutex<std::collections::HashSet<&'static str>>,
    batch: Mutex<Batch>,
    /// A notification about something Bigman itself was made to do (`note`),
    /// waiting for the notification thread.
    notice: Mutex<Option<Notice>>,
    /// Previewed transactions waiting for an answer, by receipt id.
    decisions: Mutex<HashMap<String, (std::sync::mpsc::Sender<bool>, Waiting)>>,
    notifier: Mutex<Option<Arc<dyn Notifier>>>,
    /// How long a preview waits for an answer; tests shorten it.
    pub decision_wait: Mutex<Duration>,
    /// The account whose daemon this is: who a closing made over the socket
    /// is recorded as (only this account can connect).
    pub person: String,
}

impl Timeline {
    pub fn open(store: &Store) -> Result<Self> {
        Ok(Timeline {
            db: Db::open(&store.path("bigman.db")?)?,
            subscribers: Mutex::default(),
            statuses: Mutex::default(),
            flips: Mutex::default(),
            fresh: Mutex::default(),
            batch: Mutex::default(),
            notice: Mutex::default(),
            decisions: Mutex::default(),
            notifier: Mutex::default(),
            decision_wait: Mutex::new(Duration::from_secs(DECISION_SECS)),
            person: bigman_core::checks::setup::login_name()
                .unwrap_or_else(|_| format!("uid {}", unsafe { libc::geteuid() })),
        })
    }

    pub fn subscribe(&self, events: bool, samples: bool) -> Receiver<Live> {
        let (tx, rx) = sync_channel(BACKLOG);
        // A window opened after a preview arrived still gets to answer it.
        if events {
            for (_, waiting) in self.decisions.lock().unwrap().values() {
                let _ = tx.try_send(Live::Preview(Box::new(waiting.clone())));
            }
        }
        self.subscribers.lock().unwrap().push(Subscriber {
            events,
            samples,
            tx,
        });
        rx
    }

    pub fn publish(&self, push: Live) {
        self.subscribers.lock().unwrap().retain(|s| {
            let wanted = match push {
                Live::Event(_) | Live::Attention(_) | Live::Preview(_) | Live::PreviewDone(_) => {
                    s.events
                }
                Live::Samples(_) => s.samples,
            };
            !wanted
                || !matches!(
                    s.tx.try_send(push.clone()),
                    Err(TrySendError::Full(_) | TrySendError::Disconnected(_))
                )
        });
    }

    /// Pushes the open count; clients reload the open items when it arrives.
    pub fn publish_attention(&self) {
        if let Ok(attention) = self.db.attention() {
            self.publish(Live::Attention(attention));
        }
    }

    /// Shows a transaction's receipt before it runs and waits up to a minute for
    /// the app's answer. Nobody answering, or the hook going away, continues.
    pub fn preview(&self, r: Receipt, stop: &Cancel) -> Decision {
        let (tx, rx) = std::sync::mpsc::channel();
        let wait = *self.decision_wait.lock().unwrap();
        let waiting = Waiting {
            receipt: r.clone(),
            deadline: now() + wait.as_secs(),
        };
        self.decisions
            .lock()
            .unwrap()
            .insert(r.id.clone(), (tx, waiting.clone()));
        let t = Transaction {
            id: r.transaction.clone(),
            at: r.at,
            manager: r.manager.clone(),
            command: r.command.clone(),
            changes: r.packages.clone(),
        };
        let sentence = receipt::sentence(&r, &t);
        let _ = self.db.save_receipt(&r);
        self.publish(Live::Preview(Box::new(waiting)));
        if let Some(n) = self.notifier.lock().unwrap().as_ref() {
            n.notify(
                "A package change is waiting",
                &format!("{sentence}\nIt continues in a minute unless you stop it in Bigman."),
            );
        }
        let deadline = std::time::Instant::now() + wait;
        let answer = loop {
            if stop.load(Ordering::Relaxed) {
                break None;
            }
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(proceed) => break Some(proceed),
                Err(_) if std::time::Instant::now() >= deadline => break None,
                Err(_) => {}
            }
        };
        self.decisions.lock().unwrap().remove(&r.id);
        let decision = Decision {
            id: r.id.clone(),
            proceed: answer.unwrap_or(true),
            by: if answer.is_some() { "you" } else { "timeout" }.into(),
        };
        self.publish(Live::PreviewDone(decision.clone()));
        let outcome = match (decision.proceed, answer.is_some()) {
            (false, _) => "stopped by you",
            (true, true) => "continued by you",
            (true, false) => "continued after a minute without an answer",
        };
        let worst = r.findings.iter().max_by_key(|f| f.severity);
        let o = Observation {
            at: now(),
            source: SourceId::Receipt,
            key: format!("preview:{}", r.id),
            rule: worst.map(|f| f.rule.clone()),
            severity: worst.map_or(Severity::Info, |f| f.severity),
            summary: format!("Previewed before it ran: {sentence}; {outcome}"),
            evidence: r.command.clone(),
            link: Some(Link::Receipt { id: r.id.clone() }),
        };
        if let Ok(e) = self.db.record(&o) {
            self.publish(Live::Event(e));
            self.publish_attention();
        }
        decision
    }

    pub fn decide(&self, id: &str, proceed: bool) -> Result<()> {
        let waiting = self
            .decisions
            .lock()
            .unwrap()
            .get(id)
            .map(|(tx, _)| tx.clone());
        match waiting {
            Some(tx) if tx.send(proceed).is_ok() => Ok(()),
            _ => anyhow::bail!("That transaction is no longer waiting; it went ahead after a minute or was answered elsewhere."),
        }
    }

    /// Enters in Activity something that is not a source's finding but that
    /// the person at the keyboard should be told (a policy turning export
    /// on), and holds `notice` for the notification thread. This one is not
    /// a category you can turn off, since it is about what Bigman sends
    /// elsewhere; it waits while you have notifications paused and is shown
    /// when the pause ends. A newer one replaces one still waiting.
    pub fn note(&self, o: &Observation, notice: Notice) {
        match self.db.record(o) {
            Ok(e) => self.publish(Live::Event(e)),
            Err(e) => eprintln!("bigmand: could not save an entry: {e:#}"),
        }
        *self.notice.lock().unwrap() = Some(notice);
    }

    /// The notice from `note` that is waiting, without taking it.
    pub fn waiting_notice(&self) -> Option<Notice> {
        self.notice.lock().unwrap().clone()
    }

    /// The notice from `note` to show now: None while notifications are paused.
    pub fn take_notice(&self, now: u64) -> Option<Notice> {
        if self.notifications().paused(now) {
            return None;
        }
        self.notice.lock().unwrap().take()
    }

    /// Remembers a status that flipped, for the export's source_changed records.
    fn note_flip(&self, old: Option<&SourceStatus>, new: &SourceStatus) {
        if old.is_some_and(|o| o.ok != new.ok || o.off != new.off) {
            let mut flips = self.flips.lock().unwrap();
            // Bounded while nothing takes them (export off and no forwarder yet).
            if flips.len() >= FLIPS_KEPT {
                flips.remove(0);
            }
            flips.push((now(), new.clone()));
        }
    }

    /// The flips since the last call.
    pub fn take_flips(&self) -> Vec<(u64, SourceStatus)> {
        std::mem::take(&mut *self.flips.lock().unwrap())
    }

    /// The notification due now, if any: its title counts the open items these
    /// settings notify about, and an entry whose item was dealt with while it waited is left out.
    pub fn due_notice(&self, now: u64) -> Option<bigman_core::notify::Notice> {
        let settings = self.notifications();
        let open = self.db.attention().map_or(0, |a| {
            if settings.minor_findings {
                a.open
            } else {
                a.important
            }
        });
        self.batch.lock().unwrap().due(&settings, now, open, |e| {
            self.db.is_open(e.source, &e.key).unwrap_or(true)
        })
    }

    pub fn statuses(&self) -> Vec<SourceStatus> {
        self.statuses.lock().unwrap().values().cloned().collect()
    }

    /// The categories in effect, under any policy lock.
    pub fn notifications(&self) -> NotificationSettings {
        NotificationSettings::load(&self.db)
    }

    pub fn set_notifications(&self, settings: &NotificationSettings) -> Result<()> {
        self.db
            .set_setting(NotificationSettings::KEY, &serde_json::to_string(settings)?)
    }

    fn set_status(
        &self,
        name: &'static str,
        last_run: Option<u64>,
        gap: Option<(SkipReason, String)>,
    ) {
        let (why, detail) = gap.map_or((None, String::new()), |(why, detail)| (Some(why), detail));
        let status = SourceStatus {
            name: name.into(),
            label: label(name).into(),
            last_run,
            ok: why.is_none(),
            off: false,
            why,
            detail,
        };
        let mut statuses = self.statuses.lock().unwrap();
        if !self.fresh.lock().unwrap().remove(name) {
            self.note_flip(statuses.get(name), &status);
        }
        statuses.insert(name, status);
    }

    /// Sets or removes a status that is not a source's own run, such as an
    /// export sink's.
    pub fn set_extra_status(&self, name: &'static str, status: Option<SourceStatus>) {
        let mut statuses = self.statuses.lock().unwrap();
        match status {
            Some(s) => {
                self.note_flip(statuses.get(name), &s);
                statuses.insert(name, s)
            }
            None => statuses.remove(name),
        };
    }

    /// Shows a change of Preferences in Setup at once, before each source's next run.
    pub fn apply_preferences(&self, preferences: &Preferences) {
        for status in self.statuses.lock().unwrap().values_mut() {
            let off = !preferences.allows(&status.name);
            if off != status.off {
                let changed = SourceStatus {
                    off,
                    last_run: None,
                    ok: true,
                    why: None,
                    detail: String::new(),
                    ..status.clone()
                };
                // A source off from the start is not a flip; later switches are.
                let fresh = self.fresh.lock().unwrap().remove(status.name.as_str());
                if !fresh {
                    self.note_flip(Some(&*status), &changed);
                }
                *status = changed;
            }
        }
    }

    /// One run of one source: record, push, and queue notifications.
    pub fn run_source(&self, source: &mut dyn Source, store: &Store, now: u64) -> Vec<Event> {
        let ctx = Ctx {
            db: &self.db,
            store,
            now,
        };
        let preferences = Preferences::load(&self.db);
        if !preferences.allows(source.name()) {
            source.turned_off(&ctx);
            self.apply_preferences(&preferences);
            return vec![];
        }
        let collected = match source.collect(&ctx) {
            Ok(c) => c,
            Err(gap) => {
                self.set_status(source.name(), Some(now), Some((gap.why, gap.detail)));
                return vec![];
            }
        };
        let mut events = vec![];
        let mut problem = None;
        for o in &collected.observations {
            match self.db.record(o) {
                Ok(e) => events.push(e),
                Err(e) => {
                    problem = Some((
                        SkipReason::Failed,
                        format!("Could not save an entry: {e:#}"),
                    ))
                }
            }
        }
        if !collected.samples.is_empty() {
            if let Err(e) = self.db.add_samples(&collected.samples) {
                problem = Some((SkipReason::Failed, format!("Could not save samples: {e:#}")));
            }
            self.publish(Live::Samples(collected.samples));
        }
        if !collected.traffic.is_empty() {
            if let Err(e) = self.db.add_traffic(&collected.traffic) {
                problem = Some((SkipReason::Failed, format!("Could not save traffic: {e:#}")));
            }
        }
        self.set_status(source.name(), Some(now), problem);
        if !events.is_empty() {
            let settings = self.notifications();
            let mut batch = self.batch.lock().unwrap();
            for e in &events {
                // An item announces its opening once; the store remembers that,
                // also while findings notifications are off or the source is quiet.
                let opens = self.db.announce(e).unwrap_or(false) && !collected.quiet;
                batch.push(&settings, e, opens, now);
                self.publish(Live::Event(e.clone()));
            }
            drop(batch);
            self.supersede(&events);
            self.decided_before(store, &events);
            self.publish_attention();
        }
        if !collected.no_longer.is_empty() {
            self.record_closings(
                &collected.no_longer,
                bigman_core::model::Verb::NoLongerApplies,
                bigman_core::model::BY_BIGMAND,
                source.name(),
            );
        }
        events
    }
}

/// Sleeps up to `duration`, returning early (false) once `stop` is set.
fn wait(stop: &Cancel, duration: Duration) -> bool {
    let step = Duration::from_millis(100);
    let mut left = duration;
    while !left.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let nap = left.min(step);
        std::thread::sleep(nap);
        left -= nap;
    }
    !stop.load(Ordering::Relaxed)
}

/// Starts every source and the notification and housekeeping thread.
/// Lists `sources` among the statuses, as not having run yet, before any of
/// them collects: the `started` export record carries this list and is queued
/// before the first entry of the run.
pub fn register(daemon: &Daemon, sources: &[Box<dyn Source>]) {
    for source in sources {
        daemon.timeline.set_status(source.name(), None, None);
        daemon.timeline.fresh.lock().unwrap().insert(source.name());
    }
}

pub fn start(
    daemon: &Arc<Daemon>,
    sources: Vec<Box<dyn Source>>,
    notifier: Box<dyn Notifier>,
    stop: &Cancel,
) -> Vec<JoinHandle<()>> {
    let notifier: Arc<dyn Notifier> = Arc::from(notifier);
    *daemon.timeline.notifier.lock().unwrap() = Some(notifier.clone());
    let mut threads = vec![];
    register(daemon, &sources);
    for mut source in sources {
        let (daemon, stop) = (daemon.clone(), stop.clone());
        // Named, so a stop that has to leave one behind can say which.
        let thread = std::thread::Builder::new()
            .name(format!("source {}", source.name()))
            .spawn(move || loop {
                daemon
                    .timeline
                    .run_source(source.as_mut(), &daemon.store, now());
                if !wait(&stop, source.interval()) {
                    break;
                }
            });
        match thread {
            Ok(t) => threads.push(t),
            Err(e) => eprintln!("bigmand: could not start a source: {e}"),
        }
    }
    let (daemon, stop) = (daemon.clone(), stop.clone());
    threads.push(std::thread::spawn(move || {
        let mut last_downsample = 0;
        loop {
            let now = now();
            for n in [
                daemon.timeline.due_notice(now),
                daemon.timeline.take_notice(now),
            ]
            .into_iter()
            .flatten()
            {
                notifier.notify(&n.title, &n.body);
                let shown = if n.rules.is_empty() {
                    vec![n.title]
                } else {
                    n.rules
                };
                let entries: Vec<UsageEntry> = shown
                    .into_iter()
                    .map(|name| UsageEntry {
                        at: now,
                        by: "bigman".into(),
                        kind: UsageKind::Notification,
                        name,
                    })
                    .collect();
                let _ = usage::add(&daemon.store, &entries);
            }
            if now >= last_downsample + 3600 {
                if let Err(e) = daemon.timeline.db.downsample(now) {
                    eprintln!("bigmand: could not downsample throughput history: {e:#}");
                }
                last_downsample = now;
            }
            if !wait(&stop, Duration::from_secs(1)) {
                break;
            }
        }
    }));
    threads
}
