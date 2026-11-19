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
    export::{self as records, ExportSettings, Record},
    ipc::{DaemonHealth, ErrorBody, ProtectionStatus, Request, Response},
    model::{now, Report, SampleSeries, Verb},
    notify::NotificationSettings,
    platform::{linux::ProcSockets, ProcessSockets},
    runner::Cancel,
    sources::{network_snapshot, Preferences},
    store::{db::EventQuery, Store},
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
    /// Settings changes one at a time, so each is recorded against the last.
    settings: Mutex<()>,
}

/// A replacement for one group of settings, applied by `Daemon::change_settings`.
pub enum Setting {
    Preferences(Preferences),
    Notifications(NotificationSettings),
    Export(ExportSettings),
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
    /// Opens the timeline store. Collection starts separately, with `timeline::start`.
    pub fn new(store: Store) -> anyhow::Result<Self> {
        let timeline = Timeline::open(&store)?;
        let daemon = Self {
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

    /// Settings no request may change. Empty until the policy file
    /// (/etc/bigman/policy.toml) is read; names are `export::Change::setting`s.
    fn locked(&self) -> Vec<String> {
        vec![]
    }

    /// The one path every settings change takes: refused if locked, recorded
    /// for the export as settings_changed, then saved and applied.
    pub fn change_settings(&self, new: Setting) -> anyhow::Result<()> {
        let _one = self.settings.lock().unwrap_or_else(|p| p.into_inner());
        let db = &self.timeline.db;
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
        records::refuse_locked(&changes, &self.locked())?;
        self.exporter
            .change(&self.timeline, &old_export, &new_export, &changes, || {
                match &new {
                    Setting::Preferences(p) => {
                        db.set_setting(Preferences::KEY, &serde_json::to_string(p)?)?;
                        self.timeline.apply_preferences(p);
                    }
                    Setting::Notifications(n) => self.timeline.set_notifications(n)?,
                    Setting::Export(e) => {
                        db.set_setting(ExportSettings::KEY, &serde_json::to_string(e)?)?
                    }
                }
                Ok(())
            })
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
        records::refuse_locked(
            &records::changes(records::EXPORT, &current, new),
            &self.locked(),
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
                    self.change_settings(Setting::Preferences(preferences.clone()))?;
                    Response::Preferences(preferences)
                }
                Request::SetNotifications { settings } => {
                    self.change_settings(Setting::Notifications(settings.clone()))?;
                    Response::Notifications(settings)
                }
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
                } => Response::Done(Box::new(self.apply_export(&settings)?)),
                Request::Preview { action } => {
                    Response::Plan(Box::new(actions::preview(&action, store)?))
                }
                Request::Apply { action } => {
                    let outcome = actions::apply(&action, store, stop)?;
                    attention::after_action(self, &action);
                    Response::Done(Box::new(outcome))
                }
                Request::Attention => Response::Attention(self.timeline.db.attention()?),
                Request::OpenItems => Response::OpenItems(attention::open_items(self)?),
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

    fn status(&self) -> anyhow::Result<ProtectionStatus> {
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
            services: setup::services_installed(),
            monitor_expected: canary::setup::expected(&self.store),
        })
    }
}
