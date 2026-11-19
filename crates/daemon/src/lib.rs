//! bigmand: the per-user collector daemon. It owns the store and runs every check;
//! the CLI, desktop app and native host talk to it over a private Unix socket.
pub mod attention;
pub mod server;
pub mod timeline;

use bigman_core::{
    actions,
    checks::{
        canary, changes, doctor, hardening, inspect, integrations, packages, pdf, route, scan,
        setup,
    },
    ipc::{DaemonHealth, ErrorBody, ProtectionStatus, Request, Response},
    model::{now, Report, SampleSeries, Verb},
    platform::{linux::ProcSockets, ProcessSockets},
    runner::Cancel,
    sources::network_snapshot,
    store::{db::EventQuery, Store},
};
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
        let daemon = Self {
            timeline: Timeline::open(&store)?,
            sockets: Box::new(ProcSockets),
            store,
            started: now(),
            stop: bigman_core::runner::cancel(),
        };
        attention::carry_over(&daemon);
        attention::reconcile(&daemon, "Found in Bigman's records when bigmand started");
        Ok(daemon)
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
                    self.timeline.db.set_setting(
                        bigman_core::sources::Preferences::KEY,
                        &serde_json::to_string(&preferences)?,
                    )?;
                    self.timeline.apply_preferences(&preferences);
                    Response::Preferences(preferences)
                }
                Request::SetNotifications { settings } => {
                    self.timeline.set_notifications(&settings)?;
                    Response::Notifications(settings)
                }
                // Served by the connection loop, which streams it.
                Request::Subscribe { .. } => error("Subscribe needs a connection of its own"),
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
