//! bigmand: the per-user collector daemon. It owns the store and runs every check;
//! the CLI, desktop app and native host talk to it over a private Unix socket.
pub mod attention;
pub mod export;
pub mod server;
pub mod timeline;

use bigman_core::{
    actions,
    checks::{
        canary, changes, doctor, hardening, inspect, integrations, packages, pdf, route, scan,
        setup,
    },
    export::{self as records, By, ExportSettings, Record},
    ipc::{
        DaemonHealth, ErrorBody, ProtectionStatus, Readiness, Request, Response, ScheduledCheck,
    },
    model::{now, Observation, Report, SampleSeries, Severity, SourceId, Verb},
    notify::{Notice, NotificationSettings},
    platform::{linux::ProcSockets, ProcessSockets},
    policy::{self, Applied},
    runner::Cancel,
    sources::{network_snapshot, Preferences},
    store::{db::EventQuery, Store},
    usage,
};
use std::sync::Mutex;
use timeline::Timeline;

/// Shared daemon state handed to every connection.
pub struct Daemon {
    pub store: Store,
    pub timeline: Timeline,
    /// Where the Network tab's tables come from; tests substitute a fake.
    pub sockets: Box<dyn ProcessSockets>,
    pub started: u64,
    /// Set to stop serving and collecting: by a signal, or by `Request::Shutdown`.
    pub stop: Cancel,
    /// Why `stop` was set: "request" for `Request::Shutdown`; a signal otherwise.
    pub stop_reason: Mutex<Option<&'static str>>,
    pub exporter: export::Exporter,
    /// Where the administrator's policy is read from: /etc/bigman/policy.toml,
    /// or another file named with `bigmand --policy-path`.
    pub policy: policy::Source,
    /// Settings changes one at a time, so each is recorded against the last.
    settings: Mutex<()>,
}

/// The file in the data folder a running bigmand holds locked.
pub const INSTANCE_LOCK: &str = "bigmand.lock";

/// Another bigmand already runs with this data folder. Like
/// `server::AlreadyRunning`, not a failure: there is nothing for this one to do.
#[derive(Debug)]
pub struct StateInUse(pub std::path::PathBuf);

impl std::fmt::Display for StateInUse {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "Another bigmand is already running with the data folder {}",
            self.0.display()
        )
    }
}

impl std::error::Error for StateInUse {}

/// A replacement for one group of settings, applied by `Daemon::change_settings`.
pub enum Setting {
    Preferences(Preferences),
    Notifications(NotificationSettings),
    Export(ExportSettings),
}

/// The Activity entry and the notification for a policy change after which
/// Bigman sends more than before, or somewhere else (`records::widens`): the
/// person whose records they are is told what is now sent and where, in
/// Activity and once on the desktop, not only the collector. None when the
/// change sends the same or less.
fn policy_widened_export(
    old: &ExportSettings,
    new: &ExportSettings,
    policy: &Applied,
) -> Option<(Observation, Notice)> {
    if !records::widens(old, new) {
        return None;
    }
    let path = policy.path.display();
    let fixed = records::FixedBy::from_policy(policy);
    let file = if policy.admin {
        format!("Your organization's settings file ({path})")
    } else {
        format!("The settings file {path}")
    };
    let now_sent = records::sent(new);
    let starting = !old.enabled();
    // The policy fixes export settings, or it stopped fixing them and your
    // own choice applies again.
    let (title, summary) = match (&fixed, starting) {
        (Some(_), true) => (
            "Bigman now writes records for a log collector",
            format!("{file} turned on sending records to a log collector: Bigman now writes {now_sent}"),
        ),
        (Some(_), false) => (
            "Bigman now writes more for a log collector",
            format!("{file} changed what is sent: Bigman now writes {now_sent}"),
        ),
        (None, _) => (
            "Bigman now writes more for a log collector",
            format!("{file} no longer fixes what is sent, so your own export settings apply again: Bigman now writes {now_sent}"),
        ),
    };
    let mut detail = vec![format!(
        "Before: {}",
        if starting {
            "Bigman wrote no records for a log collector".to_string()
        } else {
            format!("Bigman wrote {}", records::sent(old))
        }
    )];
    detail.push(format!("Now: Bigman writes {now_sent}"));
    if let Some(f) = &fixed {
        let settings: Vec<String> = policy::keys()
            .filter_map(|key| {
                f.settings.get(key).map(|value| match value {
                    // As the policy file writes "no file".
                    serde_json::Value::Null => format!("{key} = false"),
                    value => format!("{key} = {value}"),
                })
            })
            .collect();
        detail.push(format!(
            "Fixed by {path}{}: {}",
            policy
                .sha256
                .as_deref()
                .map(|sha| format!(" (SHA-256 {sha})"))
                .unwrap_or_default(),
            settings.join(", ")
        ));
        detail.push("You cannot change a fixed setting in Setup or with bigman export set. Bigman runs as you, so you can stop it at any time; stopping is itself written as a record.".into());
        let c = &f.contact;
        let contact: Vec<&str> = [&c.name, &c.email, &c.url]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        if !contact.is_empty() {
            detail.push(format!("Who to ask: {}", contact.join(", ")));
        }
    }
    detail.push(records::contents(new.evidence).into());
    detail.push(format!("On every record: {}", records::ON_EVERY_RECORD));
    detail.push(format!("Other records: {}", records::OTHER_RECORDS));
    detail.push("A log collector your organization runs can forward these records from there; Bigman itself sends nothing over the network.".into());
    let entry = Observation {
        at: now(),
        source: SourceId::Policy,
        key: "policy:export".into(),
        rule: None,
        severity: Severity::Info,
        summary: summary.clone(),
        evidence: detail.join("\n"),
        link: None,
    };
    let notice = Notice {
        title: title.into(),
        body: format!("{summary}. Activity has the details."),
        rules: vec![],
    };
    Some((entry, notice))
}

/// How long a stop waits for collectors to finish what they are doing. Each one
/// checks the stop flag in its long loops and kills the programs it runs within
/// a moment, so this is only reached by work that cannot be interrupted (one
/// large read of a kernel table on a very busy machine). What is left is ended
/// with the process; every store write is a transaction, so nothing is half done.
pub const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(4);

/// Joins `threads`, waiting at most `wait` in all. Returns the names of those
/// still running then, which are left to end with the process.
pub fn join_within(
    threads: Vec<std::thread::JoinHandle<()>>,
    wait: std::time::Duration,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + wait;
    let mut left = vec![];
    for thread in threads {
        while !thread.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
        } else {
            left.push(thread.thread().name().unwrap_or("a collector").to_string());
        }
    }
    left
}

pub fn error(message: impl ToString) -> Response {
    Response::Error(ErrorBody {
        message: message.to_string(),
    })
}

fn report(result: anyhow::Result<Report>) -> Response {
    match result {
        Ok(r) => Response::Report(Box::new(r)),
        Err(e) => error(format!("{e:#}")),
    }
}

impl Daemon {
    /// Opens the timeline store, with the administrator's policy file.
    /// Collection starts separately, with `timeline::start`.
    pub fn new(store: Store) -> anyhow::Result<Self> {
        Self::with_policy(store, policy::Source::admin())
    }

    /// The same with the policy read from `policy`. Nothing is read until
    /// `refresh_policy`; until then the policy last applied stays in force.
    pub fn with_policy(store: Store, policy: policy::Source) -> anyhow::Result<Self> {
        let timeline = Timeline::open(&store)?;
        let daemon = Self {
            policy,
            exporter: export::Exporter::new(&timeline.db)?,
            timeline,
            sockets: Box::new(ProcSockets),
            store,
            started: now(),
            stop: bigman_core::runner::cancel(),
            stop_reason: Mutex::default(),
            settings: Mutex::default(),
        };
        attention::carry_over(&daemon);
        attention::reconcile(&daemon, "Found in Bigman's records when bigmand started");
        Ok(daemon)
    }

    /// The one path every settings change takes: refused whole if it would
    /// change a locked setting, recorded for the export as settings_changed,
    /// then saved and applied. What is saved keeps your own value for each
    /// locked field, so removing the policy gives your choice back. Returns
    /// the settings now in effect.
    pub fn change_settings(&self, new: Setting) -> anyhow::Result<Setting> {
        let _one = self.settings.lock().unwrap_or_else(|p| p.into_inner());
        let db = &self.timeline.db;
        let applied = Applied::load(db);
        let locks = applied.locks();
        let old_export = ExportSettings::load(db);
        let (changes, new_export) = match &new {
            Setting::Preferences(p) => (
                records::changes(records::CHECKS, &Preferences::load(db), p),
                old_export.clone(),
            ),
            Setting::Notifications(n) => (
                records::changes(records::NOTIFICATIONS, &self.timeline.notifications(), n),
                old_export.clone(),
            ),
            Setting::Export(e) => {
                e.validate()?;
                (records::changes(records::EXPORT, &old_export, e), e.clone())
            }
        };
        policy::refuse(&changes, &applied)?;
        self.exporter.change(
            &self.timeline,
            &old_export,
            &new_export,
            &changes,
            None,
            || {
                match &new {
                    Setting::Preferences(p) => {
                        let keep = policy::keep_stored(
                            records::CHECKS,
                            p,
                            &Preferences::stored(db),
                            locks,
                        );
                        db.set_setting(Preferences::KEY, &serde_json::to_string(&keep)?)?;
                        self.timeline.apply_preferences(p);
                    }
                    Setting::Notifications(n) => {
                        self.timeline.set_notifications(&policy::keep_stored(
                            records::NOTIFICATIONS,
                            n,
                            &NotificationSettings::stored(db),
                            locks,
                        ))?
                    }
                    Setting::Export(e) => db.set_setting(
                        ExportSettings::KEY,
                        &serde_json::to_string(&policy::keep_stored(
                            records::EXPORT,
                            e,
                            &ExportSettings::stored(db),
                            locks,
                        ))?,
                    )?,
                }
                Ok(())
            },
        )?;
        Ok(match new {
            Setting::Preferences(_) => Setting::Preferences(Preferences::load(db)),
            Setting::Notifications(_) => Setting::Notifications(self.timeline.notifications()),
            Setting::Export(_) => Setting::Export(ExportSettings::load(db)),
        })
    }

    /// Reads the policy file and, when what it says differs from what was
    /// applied (it appeared, changed, went away, or became usable or not),
    /// applies it: a policy_changed record, a settings_changed record for each
    /// setting whose value in effect changed (`by: policy`), the sinks and
    /// sources brought in line, and the new state saved. Called at start and
    /// before every pass of the forwarder, about once a second, so a change is
    /// in force within a second and always before the next heartbeat.
    pub fn refresh_policy(&self) {
        let new = self.policy.read();
        let _one = self.settings.lock().unwrap_or_else(|p| p.into_inner());
        let db = &self.timeline.db;
        let old = Applied::load(db);
        if new == old {
            return;
        }
        if new.same_as(&old) {
            // No file either way; only where bigmand looks changed.
            if let Err(e) = new.save(db) {
                eprintln!("bigmand: could not save the policy state: {e:#}");
            }
            return;
        }
        let (prefs, notes, export) = (
            Preferences::stored(db),
            NotificationSettings::stored(db),
            ExportSettings::stored(db),
        );
        let (old_export, new_export) = (
            policy::overlay(records::EXPORT, &export, old.locks()),
            policy::overlay(records::EXPORT, &export, new.locks()),
        );
        let new_prefs = policy::overlay(records::CHECKS, &prefs, new.locks());
        let mut changes = records::changes(
            records::CHECKS,
            &policy::overlay(records::CHECKS, &prefs, old.locks()),
            &new_prefs,
        );
        changes.extend(records::changes(
            records::NOTIFICATIONS,
            &policy::overlay(records::NOTIFICATIONS, &notes, old.locks()),
            &policy::overlay(records::NOTIFICATIONS, &notes, new.locks()),
        ));
        changes.extend(records::changes(records::EXPORT, &old_export, &new_export));
        for c in &mut changes {
            c.by = By::Policy;
        }
        let record = Record::policy_changed(&self.exporter.identity, 0, now(), &old, &new);
        eprintln!(
            "bigmand: {}",
            bigman_core::model::clean(record.summary.as_deref().unwrap_or_default())
        );
        let result = self.exporter.change(
            &self.timeline,
            &old_export,
            &new_export,
            &changes,
            Some((&old, &new)),
            || {
                new.save(db)?;
                self.timeline.apply_preferences(&new_prefs);
                Ok(())
            },
        );
        match result {
            // Once per change: only a policy that differs from the one
            // applied gets this far, and only an applied one is announced.
            Ok(()) => {
                if let Some((entry, notice)) = policy_widened_export(&old_export, &new_export, &new)
                {
                    self.timeline.note(&entry, notice);
                }
            }
            Err(e) => eprintln!("bigmand: could not apply the policy: {e:#}"),
        }
    }

    /// The policy as applied, for Setup and `bigman policy status`.
    pub fn policy_status(&self) -> policy::PolicyStatus {
        Applied::load(&self.timeline.db).status()
    }

    /// A real record as `settings` would send it: the newest entry it lets
    /// through, or a heartbeat when there is none.
    fn export_sample(&self, settings: &ExportSettings) -> Record {
        let newest = self
            .timeline
            .db
            .events(&EventQuery {
                since: 0,
                until: None,
                sources: vec![],
                limit: 500,
            })
            .unwrap_or_default()
            .into_iter()
            .find(|e| settings.sends(e.severity));
        match newest {
            Some(e) => Record::event(&e, &self.exporter.identity, settings.evidence),
            None => self
                .exporter
                .heartbeat(&self.timeline, settings, now(), self.started),
        }
    }

    fn export_plan(&self, new: &ExportSettings) -> anyhow::Result<actions::ActionPlan> {
        let current = ExportSettings::load(&self.timeline.db);
        policy::refuse(
            &records::changes(records::EXPORT, &current, new),
            &Applied::load(&self.timeline.db),
        )?;
        records::plan(&current, new, Some(&self.export_sample(new)))
    }

    fn apply_export(&self, new: &ExportSettings) -> anyhow::Result<actions::ActionOutcome> {
        let old = ExportSettings::load(&self.timeline.db);
        self.change_settings(Setting::Export(new.clone()))?;
        let message = if !new.enabled() && !old.enabled() {
            "Saved. Export stays off.".to_string()
        } else if !new.enabled() {
            format!(
                "Bigman no longer sends records. A last record saying so went to {}.",
                records::destinations(&old)
            )
        } else if !old.enabled() {
            format!(
                "Sending to {}. A heartbeat goes out now; bigman export status shows whether records arrive.",
                records::destinations(new)
            )
        } else {
            format!("Saved. Sending to {}.", records::destinations(new))
        };
        Ok(actions::ActionOutcome {
            message,
            report: None,
            undo: Some(actions::Action::Export { settings: old }),
        })
    }

    /// Runs one request. `stop` is set when the client disconnects, so long checks
    /// end early and report themselves as incomplete.
    pub fn handle(&self, request: Request, stop: &Cancel) -> Response {
        let store = &self.store;
        let result = (|| -> anyhow::Result<Response> {
            Ok(match request {
                Request::Health => Response::Health(DaemonHealth {
                    version: env!("CARGO_PKG_VERSION").into(),
                    pid: std::process::id(),
                    started: self.started,
                    state_dir: store.root.clone(),
                }),
                Request::Shutdown => {
                    self.stop_reason
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get_or_insert("request");
                    self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    Response::Done(Box::new(actions::ActionOutcome {
                        message: "Background checks stopped.".into(),
                        report: None,
                        undo: None,
                    }))
                }
                Request::Status => Response::Status(Box::new(self.status()?)),
                Request::Doctor => report(doctor::doctor(store, stop)),
                Request::Secrets => report(bigman_core::checks::secrets::secrets(store, stop)),
                Request::Hardening => {
                    Response::Hardening(Box::new(hardening::review(store, stop)?))
                }
                Request::History { limit } => {
                    let mut reports = store.history()?;
                    reports.truncate(limit as usize);
                    Response::History(reports)
                }
                Request::Report { id } => report(store.report(&id)),
                Request::Scan { path } => report(scan::scan(store, &path, stop)),
                Request::UpdateSignatures => report(scan::update(store, stop)),
                Request::Pdf { path } => report(pdf::scan_pdf(store, &path, stop)),
                Request::InspectAny { target } => report(route::inspect_any(store, &target, stop)),
                Request::Inspect { target } => report(inspect::inspect(store, &target, stop)),
                Request::Packages { path } => report(packages::packages(store, &path)),
                Request::Lockfile { path, against } => report(
                    bigman_core::checks::lockfile::lockfile(&path, against.as_deref()).and_then(
                        |r| {
                            store.save(&r)?;
                            Ok(r)
                        },
                    ),
                ),
                Request::RepoCheck { path } => {
                    report(bigman_core::checks::repo::repo_check(&path).and_then(|r| {
                        store.save(&r)?;
                        Ok(r)
                    }))
                }
                Request::PackageSources => {
                    let r = bigman_core::checks::channels::channels();
                    report(store.save(&r).map(|_| r))
                }
                Request::Advisories { refresh, offline } => {
                    report(bigman_core::checks::advisories::advisories(
                        store,
                        bigman_core::checks::advisories::Options { refresh, offline },
                        stop,
                    ))
                }
                Request::Changes => {
                    let r = changes::changes(store, stop)?;
                    store.save(&r)?;
                    Response::Report(Box::new(r))
                }
                Request::Skills => report(bigman_core::checks::skills::inventory(store)),
                Request::SkillItems { report } => {
                    Response::SkillItems(bigman_core::checks::skills::items(store, &report)?)
                }
                Request::Running => report(bigman_core::checks::running::run(store, stop)),
                Request::Stops => Response::Stops(bigman_core::checks::respawn::stops(store)),
                Request::Programs => Response::Programs(bigman_core::checks::respawn::programs()),
                Request::RunningItems { report } => {
                    Response::RunningItems(bigman_core::checks::running::items(store, &report)?)
                }
                Request::Audit { tool, path } => {
                    report(integrations::integration(store, &tool, &path, stop))
                }
                Request::Yara { rules, target } => {
                    report(integrations::yara(store, &rules, &target, stop))
                }
                Request::CanaryTest { id } => report(canary::setup::verify(store, &id, stop)),
                Request::ScanItems { report } => {
                    Response::ScanItems(scan::inventory(store, &report)?)
                }
                Request::Quarantined => Response::Quarantined(scan::quarantined(store)?),
                Request::Canaries => Response::Canaries(Box::new(canary::state(store)?)),
                Request::CanaryLog { id } => Response::CanaryLog(canary::respond::log(store, &id)?),
                Request::ToolGroups => Response::ToolGroups(setup::tool_groups()),
                Request::Rules => Response::Rules(bigman_core::rules::infos()),
                Request::OpenTool { tool } => {
                    setup::open_tool(&tool)?;
                    Response::Done(Box::new(actions::ActionOutcome {
                        message: "Opened.".into(),
                        report: None,
                        undo: None,
                    }))
                }
                Request::Events {
                    since,
                    until,
                    sources,
                    limit,
                } => Response::Events(self.timeline.db.events(&EventQuery {
                    since,
                    until,
                    sources,
                    limit: limit.min(20_000),
                })?),
                Request::PreviewTransaction { receipt } => {
                    Response::Decision(self.timeline.preview(*receipt, stop))
                }
                Request::Decide { id, proceed } => {
                    self.timeline.decide(&id, proceed)?;
                    Response::Done(Box::new(actions::ActionOutcome {
                        message: if proceed {
                            "The transaction continues."
                        } else {
                            "The transaction was stopped."
                        }
                        .into(),
                        report: None,
                        undo: None,
                    }))
                }
                Request::Receipt { id } => match self.timeline.db.receipt(&id)? {
                    Some(r) => Response::Receipt(Box::new(r)),
                    None => error(format!("No receipt {id}")),
                },
                Request::Samples {
                    since,
                    until,
                    points,
                } => {
                    let (bucket, samples) =
                        self.timeline
                            .db
                            .samples(since, until, u64::from(points.clamp(1, 2000)))?;
                    Response::Samples(SampleSeries { bucket, samples })
                }
                Request::Traffic {
                    since,
                    until,
                    points,
                } => {
                    let mut report = bigman_core::sources::traffic_report(
                        &self.timeline.db,
                        since,
                        until,
                        u64::from(points),
                    )?;
                    // A collector that cannot read the counters is a gap, not quiet.
                    if let Some(status) = self
                        .timeline
                        .statuses()
                        .into_iter()
                        .find(|s| s.name == "traffic" && !s.ok)
                    {
                        report.coverage.checked.clear();
                        report.coverage.skip(
                            status.label,
                            status.why.unwrap_or(bigman_core::model::SkipReason::Failed),
                            status.detail,
                        );
                    }
                    Response::Traffic(Box::new(report))
                }
                Request::Network => Response::Network(Box::new(network_snapshot(
                    self.sockets.as_ref(),
                    &self.timeline.db,
                    now(),
                ))),
                Request::Sources => Response::Sources(self.timeline.statuses()),
                Request::Notifications => Response::Notifications(self.timeline.notifications()),
                Request::Preferences => Response::Preferences(
                    bigman_core::sources::Preferences::load(&self.timeline.db),
                ),
                Request::SetPreferences { preferences } => {
                    match self.change_settings(Setting::Preferences(preferences))? {
                        Setting::Preferences(p) => Response::Preferences(p),
                        _ => unreachable!("a change answers with its own kind"),
                    }
                }
                Request::SetNotifications { settings } => {
                    match self.change_settings(Setting::Notifications(settings))? {
                        Setting::Notifications(n) => Response::Notifications(n),
                        _ => unreachable!("a change answers with its own kind"),
                    }
                }
                Request::UsageLog => Response::UsageLog(usage::log(store)),
                Request::SetUsageLog { on } => Response::UsageLog(usage::turn(store, on)?),
                Request::AddUsage { entries } => {
                    usage::add(store, &entries)?;
                    Response::UsageLog(usage::log(store))
                }
                Request::Policy => Response::Policy(Box::new(self.policy_status())),
                Request::Export => {
                    Response::Export(Box::new(self.exporter.status(&self.timeline)?))
                }
                Request::ExportTest => Response::ExportTest(self.exporter.test(&self.timeline)?),
                // Served by the connection loop, which streams it.
                Request::Subscribe { .. } => error("Subscribe needs a connection of its own"),
                // Export settings live in the event store, which only the daemon has.
                Request::Preview {
                    action: actions::Action::Export { settings },
                } => Response::Plan(Box::new(self.export_plan(&settings)?)),
                Request::Apply {
                    action: actions::Action::Export { settings },
                    ..
                } => Response::Done(Box::new(self.apply_export(&settings)?)),
                Request::Preview { action } => {
                    Response::Plan(Box::new(actions::preview(&action, store)?))
                }
                Request::Apply {
                    action,
                    fingerprint,
                } => {
                    let outcome =
                        actions::apply_previewed(&action, store, stop, fingerprint.as_deref())?;
                    attention::after_action(self, &action);
                    Response::Done(Box::new(outcome))
                }
                Request::Attention => Response::Attention(self.timeline.db.attention()?),
                Request::OpenItems => Response::OpenItems(attention::open_items(self)?),
                Request::Decisions { limit } => {
                    Response::Decisions(attention::past_decisions(self, limit.clamp(1, 500))?)
                }
                Request::Readiness => Response::Readiness(Box::new(self.readiness())),
                Request::CloseItem {
                    source,
                    key,
                    through,
                } => {
                    if !self.timeline.db.is_open(source, &key)? {
                        anyhow::ensure!(
                            self.timeline.db.last_closing(source, &key)?.is_some(),
                            "There is nothing to review for this entry."
                        );
                    }
                    self.timeline.close_shown(source, &key, through);
                    Response::Attention(self.timeline.db.attention()?)
                }
                Request::Reconcile => {
                    attention::reconcile(self, "Decided with the bigman command");
                    Response::Attention(self.timeline.db.attention()?)
                }
                Request::ReopenItem { source, key } => {
                    if let Some(c) = self.timeline.db.last_closing(source, &key)? {
                        anyhow::ensure!(
                            c.reopen || c.verb == Verb::Looked,
                            "This entry was dealt with where it is decided; take that decision back there."
                        );
                    }
                    self.timeline.record_closings(
                        &[(source, key.clone())],
                        Verb::Reopen,
                        &self.timeline.person,
                        &key,
                    );
                    Response::Attention(self.timeline.db.attention()?)
                }
            })
        })();
        result.unwrap_or_else(|e| error(format!("{e:#}")))
    }

    /// Bigman's own readiness in one answer, for Setup's Readiness view, Overview
    /// and the status strip.
    pub fn readiness(&self) -> Readiness {
        let db = &self.timeline.db;
        let sources = self.timeline.statuses();
        let prefs = Preferences::load(db);
        let status_run = |name: &str| {
            sources
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| s.last_run)
        };
        let setting_run = |key: &str| {
            db.setting(key)
                .ok()
                .flatten()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|t| *t > 0 && *t <= now())
        };
        let periodic =
            |name: &str| bigman_core::sources::scheduled_last_run(db, name).filter(|t| *t <= now());
        let check = |name: &str, last: Option<u64>, every: u64| ScheduledCheck {
            name: name.into(),
            last,
            every,
            off: !prefs.allows(name),
        };
        let period = |name: &str| bigman_core::sources::scheduled_period(name).unwrap_or(86_400);
        let checks = vec![
            check("running", status_run("running"), 600),
            check("skills", status_run("skills"), 120),
            check("hardening", status_run("hardening"), 600),
            check("updates", setting_run("advisories.last_run"), 86_400),
            check("startup", periodic("startup"), period("startup")),
            check(
                "package_sources",
                periodic("package_sources"),
                period("package_sources"),
            ),
            check("signatures", periodic("signatures"), period("signatures")),
        ];
        let tools = setup::tool_groups();
        let hook_on = bigman_core::checks::hooks::installed().is_some();
        let login = setup::login_services();
        Readiness {
            checked_at: now(),
            services: login.daemon != setup::StartedBy::Off,
            login: login.clone(),
            clamav: tools.iter().any(|t| t.id == "clamav" && t.installed),
            signatures: doctor::signatures(&self.store),
            baseline: changes::baseline_at(&self.store),
            monitor_expected: canary::setup::expected(&self.store),
            monitor: canary::setup::health(&self.store).is_some(),
            receipt_hook: hook_on,
            receipt_hook_unavailable: (!hook_on)
                .then(|| {
                    bigman_core::privileged::unavailable(&bigman_core::checks::hooks::operation(
                        false,
                    ))
                })
                .flatten(),
            package_guard: bigman_core::checks::guard::is_on(),
            admin_helper: bigman_core::privileged::entry_point().is_some(),
            tools,
            sources,
            checks,
        }
    }

    fn status(&self) -> anyhow::Result<ProtectionStatus> {
        let login = setup::login_services();
        let last_scan = self
            .store
            .history()?
            .into_iter()
            .find(|r| r.kind == "File scan");
        Ok(ProtectionStatus {
            checked_at: now(),
            tools: doctor::tools(),
            signatures: doctor::signatures(&self.store),
            monitor: canary::setup::health(&self.store),
            last_scan,
            downloads: setup::downloads(),
            receipt_hook: bigman_core::checks::hooks::installed().map(|(_, path)| path),
            services: login.daemon != setup::StartedBy::Off,
            login,
            monitor_expected: canary::setup::expected(&self.store),
        })
    }
}
