//! What needs your attention: open items, how they close and reopen, and the one
//! function that records every closing.
//!
//! An item is what the timeline folds together (one source and key). It is open
//! while it has an entry rated Review or High newer than its last closing. It
//! closes when you decide on the thing with the verb its view already has (I
//! recognise this, Leave as it is, the hardening change, Quarantine), or with
//! Mark as reviewed for an entry that has none. Taking the
//! decision back reopens it; so does a new Review or High entry for it.
use crate::{timeline::Timeline, Daemon};
use bigman_core::{
    actions::Action,
    checks::{known, running, scan, skills},
    model::{
        clean, Closing, DecidedItem, Event, Finding, Link, OpenItem, PastDecision, Report,
        Severity, SourceId, Verb, BY_BIGMAND,
    },
    sources::{hardening_key, open_suggestions},
    store::Store,
};
use std::collections::HashMap;

/// Outcomes of a complete run of a check. A later complete run of the same
/// check of the same thing that does not find what an earlier one did means
/// the earlier one no longer applies. A run that could not finish
/// ("incomplete") replaces nothing: it says nothing about what it did not
/// reach.
const OUTCOMES: [&str; 3] = ["clear", "review", "high"];
/// What a complete run replaces: an earlier run's findings, under whichever
/// outcome they were filed. An incomplete run files the findings it did reach
/// under "incomplete", and a later complete run has looked at all of it.
const REPLACED: [&str; 3] = ["review", "high", "incomplete"];

/// Report kinds whose entries close with a verb of their own.
const STARTUP: &str = "Persistence changes";
const BASELINE_ACCEPTED: &str = "Baseline accepted";
const FILE_SCAN: &str = "File scan";

impl Timeline {
    /// The single function that closes or reopens items (with `close_shown`,
    /// which shares its body). Every closing and
    /// reopening goes through here and lands in the store's `closings` table
    /// (who decided, with which verb, when, on what); anything that forwards
    /// decisions elsewhere reads them from there with `Db::closings`. Items
    /// already in the requested state are left alone and not recorded.
    pub fn record_closings(
        &self,
        items: &[(SourceId, String)],
        verb: Verb,
        by: &str,
        subject: &str,
    ) -> Vec<Closing> {
        self.record(items, verb, by, subject, None)
    }

    /// Mark as reviewed from a client, covering only the entries up to the one
    /// it showed: a newer entry keeps the item open.
    pub fn close_shown(&self, source: SourceId, key: &str, through: i64) -> Vec<Closing> {
        let person = self.person.clone();
        self.record(
            &[(source, key.to_string())],
            Verb::Looked,
            &person,
            key,
            Some(through),
        )
    }

    fn record(
        &self,
        items: &[(SourceId, String)],
        verb: Verb,
        by: &str,
        subject: &str,
        through: Option<i64>,
    ) -> Vec<Closing> {
        let now = bigman_core::model::now();
        let mut done = vec![];
        for (source, key) in items {
            let result = if verb.closes() {
                self.db
                    .close_through(*source, key, verb, by, subject, now, through)
            } else {
                self.db.reopen(*source, key, verb, by, subject, now)
            };
            match result {
                Ok(Some(c)) => done.push(c),
                Ok(None) => {}
                Err(e) => eprintln!(
                    "bigmand: could not record {} for {key}: {e:#}",
                    verb.as_str()
                ),
            }
        }
        if !done.is_empty() {
            self.publish_attention();
        }
        done
    }

    /// Entries that reach the timeline after the person already decided on
    /// their thing (every flagged file quarantined, or the startup files
    /// accepted, in the seconds before the report was entered): the decision
    /// closes them as it would have.
    pub fn decided_before(&self, store: &Store, events: &[Event]) {
        for e in events.iter().filter(|e| e.severity != Severity::Info) {
            let Some(Link::Report { id }) = &e.link else {
                continue;
            };
            let verb = if e.key.starts_with(&format!("report:{STARTUP}:")) {
                baseline_accepted(store, id).then_some(Verb::AcceptBaseline)
            } else {
                all_quarantined(store, id).then_some(Verb::Quarantine)
            };
            if let Some(verb) = verb {
                self.record_closings(&[(e.source, e.key.clone())], verb, &self.person, id);
            }
        }
    }

    /// After entries were recorded: a later run of the same check of the same
    /// thing that no longer finds what an earlier one did closes the earlier
    /// one, as no longer applying.
    pub fn supersede(&self, events: &[Event]) {
        for e in events {
            let Some(rest) = e.key.strip_prefix("report:") else {
                continue;
            };
            let Some((thing, outcome)) = rest.rsplit_once(':') else {
                continue;
            };
            if !OUTCOMES.contains(&outcome) {
                continue;
            }
            let replaced: Vec<(SourceId, String)> = REPLACED
                .iter()
                .filter(|o| **o != outcome)
                .map(|o| (e.source, format!("report:{thing}:{o}")))
                // Only what came before it, by time: reports saved in the same
                // second reach the timeline in no reliable order, and a finding is
                // never replaced by a clear run that may have come first.
                .filter(|(s, k)| {
                    self.db
                        .last_entry(*s, k)
                        .ok()
                        .flatten()
                        .filter(|last| *last < e.id)
                        .and_then(|last| self.db.entry_at(last).ok().flatten())
                        .is_some_and(|at| at < e.at)
                })
                .collect();
            let subject = match &e.link {
                Some(Link::Report { id }) => id.clone(),
                _ => e.key.clone(),
            };
            self.record_closings(&replaced, Verb::NoLongerApplies, BY_BIGMAND, &subject);
        }
    }
}

/// Rows of a key, every version: the event keys are the row's key and a hex
/// digest of what it was (`running:{key}:{pin}`, `skill:{key}:{hash}`).
fn versions(daemon: &Daemon, source: SourceId, prefix: &str) -> Vec<(SourceId, String)> {
    daemon
        .timeline
        .db
        .items_with_prefix(source, prefix)
        .unwrap_or_default()
        .into_iter()
        .filter(|k| k[prefix.len()..].chars().all(|c| c.is_ascii_hexdigit()))
        .map(|k| (source, k))
        .collect()
}

/// The versions a mark or approval decided: the one it recorded (by digest) and
/// any older one, but not a newer version that arrived after the report the
/// person read, which still needs them.
fn decided_versions(
    daemon: &Daemon,
    source: SourceId,
    prefix: &str,
    digest: Option<String>,
    report: &str,
) -> Vec<(SourceId, String)> {
    let db = &daemon.timeline.db;
    let Some(digest) = digest else {
        return vec![];
    };
    let decided = format!("{prefix}{digest}");
    let bound = [
        db.last_entry(source, &decided).ok().flatten(),
        db.last_linking(&Link::Report {
            id: report.to_string(),
        })
        .ok()
        .flatten(),
    ]
    .into_iter()
    .flatten()
    .max();
    versions(daemon, source, prefix)
        .into_iter()
        .filter(|(s, k)| {
            *k == decided
                || bound.is_some_and(|b| {
                    db.last_entry(*s, k)
                        .ok()
                        .flatten()
                        .is_some_and(|last| last <= b)
                })
        })
        .collect()
}

/// Items whose last closing was by `verb`, so taking that decision back reopens
/// them and nothing closed some other way.
fn closed_by(
    daemon: &Daemon,
    items: Vec<(SourceId, String)>,
    verb: Verb,
) -> Vec<(SourceId, String)> {
    items
        .into_iter()
        .filter(|(s, k)| {
            daemon
                .timeline
                .db
                .last_closing(*s, k)
                .ok()
                .flatten()
                .is_some_and(|c| !c.reopen && c.verb == verb)
        })
        .collect()
}

fn startup_items(daemon: &Daemon) -> Vec<(SourceId, String)> {
    let prefix = format!("report:{}:", STARTUP);
    daemon
        .timeline
        .db
        .items_with_prefix(SourceId::Scan, &prefix)
        .unwrap_or_default()
        .into_iter()
        .map(|k| (SourceId::Scan, k))
        .collect()
}

/// Whether the startup inventory a comparison report showed was accepted as the
/// baseline: an acceptance records the digest of exactly what it accepted.
fn baseline_accepted(store: &Store, report: &str) -> bool {
    let history = store.history().unwrap_or_default();
    let Some(shown) = history
        .iter()
        .find(|r| r.id == report)
        .and_then(|r| r.sha256.as_deref())
    else {
        return false;
    };
    history
        .iter()
        .any(|r| r.kind == BASELINE_ACCEPTED && r.sha256.as_deref() == Some(shown))
}

/// Whether every file a scan flagged is in quarantine now.
fn all_quarantined(store: &Store, report: &str) -> bool {
    let Ok(items) = scan::inventory(store, report) else {
        return false;
    };
    let held = scan::quarantined(store).unwrap_or_default();
    let flagged: Vec<_> = items.iter().filter(|i| i.detected).collect();
    !flagged.is_empty()
        && flagged.iter().all(|i| {
            held.iter()
                .any(|q| !q.restored && q.original == i.path && q.hash == i.hash)
        })
}

/// After a previewed action was applied: the items it decided on close, and
/// taking a decision back reopens what that decision closed.
pub fn after_action(daemon: &Daemon, action: &Action) {
    let t = &daemon.timeline;
    let by = t.person.as_str();
    match action {
        Action::MarkKnown { report, key } => {
            let pin = known::load(&daemon.store)
                .ok()
                .and_then(|m| m.get(key).map(|k| k.pin.clone()));
            let items = decided_versions(
                daemon,
                SourceId::Running,
                &format!("running:{key}:"),
                pin,
                report,
            );
            t.record_closings(&items, Verb::MarkKnown, by, key);
        }
        Action::ForgetKnown { key } => {
            let items = versions(daemon, SourceId::Running, &format!("running:{key}:"));
            t.record_closings(
                &closed_by(daemon, items, Verb::MarkKnown),
                Verb::TakeBackMark,
                by,
                key,
            );
        }
        Action::ApproveSkill { report, key } => {
            let hash = skills::approvals(&daemon.store)
                .ok()
                .and_then(|a| a.get(key).map(|a| a.hash.clone()));
            let items = decided_versions(
                daemon,
                SourceId::Skill,
                &format!("skill:{key}:"),
                hash,
                report,
            );
            t.record_closings(&items, Verb::Approve, by, key);
        }
        Action::RevokeSkillApproval { key } => {
            let items = versions(daemon, SourceId::Skill, &format!("skill:{key}:"));
            t.record_closings(
                &closed_by(daemon, items, Verb::Approve),
                Verb::TakeBackApproval,
                by,
                key,
            );
        }
        Action::AcceptBaseline { report } => {
            t.record_closings(&startup_items(daemon), Verb::AcceptBaseline, by, report);
            // Compare against the new list on the next pass, not six hours later.
            bigman_core::sources::run_soon(&t.db, "startup");
        }
        Action::RestorePreviousBaseline => {
            let items = closed_by(daemon, startup_items(daemon), Verb::AcceptBaseline);
            t.record_closings(&items, Verb::RestoreBaseline, by, "previous baseline");
            bigman_core::sources::run_soon(&t.db, "startup");
        }
        // Fetches the lists it looks packages up in, which are not here yet.
        Action::PackageGuard { remove: false } => {
            bigman_core::sources::run_soon(&t.db, "installs");
        }
        Action::Harden { id } => {
            t.record_closings(
                &[(SourceId::Hardening, hardening_key(id))],
                Verb::Harden,
                by,
                id,
            );
        }
        Action::UndoHardening { id } => {
            let items = closed_by(
                daemon,
                vec![(SourceId::Hardening, hardening_key(id))],
                Verb::Harden,
            );
            t.record_closings(&items, Verb::UndoHardening, by, id);
        }
        Action::KeepSetting { id, keep: true } => {
            t.record_closings(
                &[(SourceId::Hardening, hardening_key(id))],
                Verb::LeaveAsIs,
                by,
                id,
            );
        }
        Action::KeepSetting { id, keep: false } => {
            let items = closed_by(
                daemon,
                vec![(SourceId::Hardening, hardening_key(id))],
                Verb::LeaveAsIs,
            );
            t.record_closings(&items, Verb::SuggestAgain, by, id);
        }
        // A scan's entry is dealt with once every file it flagged is in quarantine.
        Action::Quarantine { report, .. } if all_quarantined(&daemon.store, report) => {
            let items =
                t.db.items_linking(&Link::Report { id: report.clone() })
                    .unwrap_or_default();
            t.record_closings(&items, Verb::Quarantine, by, report);
        }
        Action::Restore { id } => {
            let Some(q) = scan::quarantined(&daemon.store)
                .unwrap_or_default()
                .into_iter()
                .find(|q| &q.id == id)
            else {
                return;
            };
            // The items its quarantine closed: their closing names the scan report.
            let items: Vec<(SourceId, String)> =
                t.db.closed_with(Verb::Quarantine)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|(_, _, report)| {
                        scan::inventory(&daemon.store, report).is_ok_and(|items| {
                            items
                                .iter()
                                .any(|i| i.path == q.original && i.hash == q.hash)
                        })
                    })
                    .map(|(s, k, _)| (s, k))
                    .collect();
            t.record_closings(&items, Verb::Restore, by, id);
        }
        _ => {}
    }
}

/// Every open item, with the verb that closes it where it is decided.
pub fn open_items(daemon: &Daemon) -> anyhow::Result<Vec<OpenItem>> {
    let events = daemon.timeline.db.open_items()?;
    let store = &daemon.store;
    let history = store.history().unwrap_or_default();
    let by_id: HashMap<&str, &Report> = history.iter().map(|r| (r.id.as_str(), r)).collect();
    let newest = |kind: &str| {
        history
            .iter()
            .find(|r| r.kind == kind)
            .map(|r| r.id.clone())
    };
    // Read only when an item needs them.
    let mut rows: Option<Vec<running::RunningItem>> = None;
    let mut skill_items: Option<Vec<skills::SkillItem>> = None;
    let mut suggestions = None;
    let mut out = vec![];
    for event in events {
        let report = match &event.link {
            Some(Link::Report { id }) => by_id.get(id.as_str()).copied(),
            _ => None,
        };
        let decide = match event.source {
            SourceId::Running => {
                let rows = rows.get_or_insert_with(|| {
                    newest(running::KIND)
                        .and_then(|id| running::items(store, &id).ok())
                        .unwrap_or_default()
                });
                let key = row_key(&event.key, "running:");
                if rows
                    .iter()
                    .any(|r| Some(r.key.as_str()) == key && r.section.markable())
                {
                    Verb::MarkKnown
                } else {
                    Verb::Looked
                }
            }
            SourceId::Skill => {
                let items = skill_items.get_or_insert_with(|| {
                    newest(skills::INVENTORY)
                        .and_then(|id| skills::items(store, &id).ok())
                        .unwrap_or_default()
                });
                let key = row_key(&event.key, "skill:");
                if items.iter().any(|i| Some(i.key.as_str()) == key) {
                    Verb::Approve
                } else {
                    Verb::Looked
                }
            }
            SourceId::Hardening => {
                let open = suggestions.get_or_insert_with(|| open_suggestions(&daemon.timeline.db));
                let id = event.key.strip_prefix("harden:").unwrap_or_default();
                if open.contains(id) {
                    Verb::LeaveAsIs
                } else {
                    Verb::Looked
                }
            }
            _ => match report {
                Some(r) if r.kind == STARTUP && r.errors.is_empty() => Verb::AcceptBaseline,
                Some(r) if r.kind == FILE_SCAN && has_unquarantined(store, &r.id) => {
                    Verb::Quarantine
                }
                _ => Verb::Looked,
            },
        };
        let (headline, more) = match (event.source, &event.link) {
            // The entry's evidence opens with the suggestion's title, the one
            // Protect > Hardening shows.
            (SourceId::Hardening, _) => (
                event
                    .evidence
                    .lines()
                    .next()
                    .filter(|title| !title.trim().is_empty())
                    .map(str::to_string),
                0,
            ),
            // These sentences already say what was found.
            (SourceId::Running | SourceId::Skill | SourceId::Canary, _) => (None, 0),
            (_, Some(Link::Report { id })) => match report {
                // The history summary: most severe first, in the report's
                // order within a rating, with the real count beside it.
                Some(r) => headline(&r.findings, r.summary.map(|s| s.to_review)),
                // Older than the history lists: the report itself.
                None => store
                    .report(id)
                    .map_or((None, 0), |r| headline(&r.findings, None)),
            },
            (_, Some(Link::Receipt { id })) => daemon
                .timeline
                .db
                .receipt(id)
                .ok()
                .flatten()
                .map_or((None, 0), |r| headline(&r.findings, None)),
            _ => (None, 0),
        };
        out.push(OpenItem {
            report_kind: report.map(|r| r.kind.clone()),
            important: bigman_core::notify::important(event.rule.as_deref()),
            event,
            decide,
            headline,
            more,
        });
    }
    Ok(out)
}

/// The sentence of the highest-rated finding (the first of that rating, in
/// the order given) and how many other findings are rated Review or High.
/// `to_review` is the real number of those when `findings` is a shortened list.
fn headline(findings: &[Finding], to_review: Option<u32>) -> (Option<String>, u32) {
    let rated = || findings.iter().filter(|f| f.severity != Severity::Info);
    let top = rated().fold(None::<&Finding>, |best, f| match best {
        Some(b) if b.severity >= f.severity => Some(b),
        _ => Some(f),
    });
    match top {
        Some(f) => (
            Some(clean(&f.summary)),
            to_review
                .unwrap_or(rated().count() as u32)
                .saturating_sub(1),
        ),
        None => (None, 0),
    }
}

/// Past decisions for Activity › Decisions, newest first: the closings and
/// reopenings recorded together (same verb, account, moment and subject) as
/// one decision, with the action that takes it back while it is still the
/// last word on every item it covered.
pub fn past_decisions(daemon: &Daemon, limit: u32) -> anyhow::Result<Vec<PastDecision>> {
    let db = &daemon.timeline.db;
    // Several items per decision: read enough rows to fill `limit` groups.
    let rows = db.recent_closings(limit.saturating_mul(8).clamp(1, 4_000))?;
    let mut out: Vec<PastDecision> = vec![];
    let mut groups: Vec<Vec<Closing>> = vec![];
    for c in rows {
        match groups.last_mut() {
            Some(g)
                if g[0].at == c.at
                    && g[0].verb == c.verb
                    && g[0].by == c.by
                    && g[0].subject == c.subject
                    && g[0].reopen == c.reopen =>
            {
                g.push(c)
            }
            _ => {
                if groups.len() as u32 == limit {
                    break;
                }
                groups.push(vec![c]);
            }
        }
    }
    // Only the newest acceptance can be taken back: undo puts back the one before.
    let mut newest_baseline = true;
    for g in groups {
        let first = &g[0];
        let holds = g.iter().all(|c| {
            db.last_closing(c.source, &c.key)
                .ok()
                .flatten()
                .is_some_and(|last| last.id == c.id)
        });
        let decided = !first.reopen && first.by != BY_BIGMAND && holds;
        let undo = match first.verb {
            _ if !decided => None,
            Verb::MarkKnown => Some(Action::ForgetKnown {
                key: first.subject.clone(),
            }),
            Verb::Approve => Some(Action::RevokeSkillApproval {
                key: first.subject.clone(),
            }),
            Verb::AcceptBaseline if newest_baseline => Some(Action::RestorePreviousBaseline),
            Verb::LeaveAsIs => Some(Action::KeepSetting {
                id: first.subject.clone(),
                keep: false,
            }),
            Verb::Harden => Some(Action::UndoHardening {
                id: first.subject.clone(),
            }),
            _ => None,
        };
        if first.verb == Verb::AcceptBaseline && !first.reopen {
            newest_baseline = false;
        }
        let items = g
            .iter()
            .map(|c| {
                let entry = db.item_entry(c.source, &c.key, c.through).ok().flatten();
                DecidedItem {
                    source: c.source,
                    key: c.key.clone(),
                    summary: entry.as_ref().map(|e| e.summary.clone()),
                    severity: entry.map(|e| e.severity),
                }
            })
            .collect();
        out.push(PastDecision {
            id: first.id,
            at: first.at,
            verb: first.verb,
            reopen: first.reopen,
            by: first.by.clone(),
            subject: first.subject.clone(),
            items,
            undo,
            reopenable: decided && first.verb == Verb::Looked,
        });
    }
    Ok(out)
}

/// The row or skill key inside an entry key `{prefix}{key}:{digest}`.
fn row_key<'a>(event_key: &'a str, prefix: &str) -> Option<&'a str> {
    event_key
        .strip_prefix(prefix)?
        .rsplit_once(':')
        .map(|(k, _)| k)
}

fn has_unquarantined(store: &Store, report: &str) -> bool {
    let Ok(items) = scan::inventory(store, report) else {
        return false;
    };
    let held = scan::quarantined(store).unwrap_or_default();
    items.iter().filter(|i| i.detected).any(|i| {
        !held
            .iter()
            .any(|q| !q.restored && q.original == i.path && q.hash == i.hash)
    })
}

/// Decisions found in Bigman's own records that the open items do not show
/// yet: made with the `bigman` command, or while bigmand was not running, or
/// before this version tracked items. Run when bigmand starts and when the
/// command reports a decision (`Request::Reconcile`). Each closing or reopening
/// is the verb that was used, by this account; only the records are trusted,
/// never the client that asked.
pub fn reconcile(daemon: &Daemon, subject: &str) {
    let t = &daemon.timeline;
    let store = &daemon.store;
    let by = t.person.as_str();
    let marks = known::load(store).unwrap_or_default();
    let approvals = skills::approvals(store).unwrap_or_default();
    let kept = bigman_core::checks::hardening::kept(store);
    let digest_of = |key: &str| key.rsplit_once(':').map(|(_, d)| d.to_string());
    // What a record says about one item: Some(true) decided, Some(false) taken back, None no record kind.
    let decided =
        |source: SourceId, key: &str, link: Option<&Link>| -> Option<(bool, Verb, Verb)> {
            match source {
                SourceId::Running => {
                    let row = row_key(key, "running:")?;
                    // Only an exact mark closes; no mark at all reopens what a mark closed.
                    Some((
                        marks
                            .get(row)
                            .is_some_and(|m| digest_of(key).as_deref() == Some(m.pin.as_str())),
                        Verb::MarkKnown,
                        Verb::TakeBackMark,
                    ))
                    .filter(|(yes, _, _)| *yes || !marks.contains_key(row))
                }
                SourceId::Skill => {
                    let skill = row_key(key, "skill:")?;
                    Some((
                        approvals
                            .get(skill)
                            .is_some_and(|a| digest_of(key).as_deref() == Some(a.hash.as_str())),
                        Verb::Approve,
                        Verb::TakeBackApproval,
                    ))
                    .filter(|(yes, _, _)| *yes || !approvals.contains_key(skill))
                }
                SourceId::Hardening => {
                    let id = key.strip_prefix("harden:")?;
                    Some((kept.contains(id), Verb::LeaveAsIs, Verb::SuggestAgain))
                }
                _ => match link {
                    Some(Link::Report { id }) if key.starts_with(&format!("report:{STARTUP}:")) => {
                        // Taking back an acceptance has its own action; a record alone does not reopen it.
                        Some((
                            baseline_accepted(store, id),
                            Verb::AcceptBaseline,
                            Verb::RestoreBaseline,
                        ))
                        .filter(|(yes, _, _)| *yes)
                    }
                    Some(Link::Report { id }) if scan::inventory(store, id).is_ok() => {
                        Some((all_quarantined(store, id), Verb::Quarantine, Verb::Restore))
                    }
                    _ => None,
                },
            }
        };
    for e in t.db.open_items().unwrap_or_default() {
        if let Some((true, verb, _)) = decided(e.source, &e.key, e.link.as_ref()) {
            // A quarantine closing names its scan report, so a Restore finds it.
            let on = match (&e.link, verb) {
                (Some(Link::Report { id }), Verb::Quarantine) => id.clone(),
                _ => subject.to_string(),
            };
            t.record_closings(&[(e.source, e.key)], verb, by, &on);
        }
    }
    let mut reopen: HashMap<Verb, Vec<(SourceId, String)>> = HashMap::new();
    for verb in [
        Verb::MarkKnown,
        Verb::Approve,
        Verb::LeaveAsIs,
        Verb::Quarantine,
    ] {
        for (source, key, closed_on) in t.db.closed_with(verb).unwrap_or_default() {
            let link = (verb == Verb::Quarantine).then_some(Link::Report { id: closed_on });
            if let Some((false, _, back)) = decided(source, &key, link.as_ref()) {
                reopen.entry(back).or_default().push((source, key));
            }
        }
    }
    for (verb, items) in reopen {
        t.record_closings(&items, verb, by, subject);
    }
}

const CARRIED: &str = "attention.carried";

/// Once, after upgrading to a version that tracks open items: a later run of
/// the same check of the same thing with another result replaced an earlier
/// finding, as `supersede` does for what arrives from now on.
pub fn carry_over(daemon: &Daemon) {
    let t = &daemon.timeline;
    if t.db.setting(CARRIED).ok().flatten().is_some() {
        return;
    }
    let mut superseded = vec![];
    for e in t.db.open_items().unwrap_or_default() {
        let Some((thing, outcome)) = e
            .key
            .strip_prefix("report:")
            .and_then(|rest| rest.rsplit_once(':'))
        else {
            continue;
        };
        let later =
            t.db.events(&bigman_core::store::db::EventQuery {
                since: e.at,
                until: None,
                sources: vec![e.source],
                limit: 2_000,
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|l| l.id > e.id)
            .filter_map(|l| {
                let (t2, o) = l.key.strip_prefix("report:")?.rsplit_once(':')?;
                (t2 == thing).then(|| o.to_string())
            })
            .any(|o| o != outcome && OUTCOMES.contains(&o.as_str()));
        if later {
            superseded.push((e.source, e.key.clone()));
        }
    }
    t.record_closings(
        &superseded,
        Verb::NoLongerApplies,
        BY_BIGMAND,
        "A later check replaced it",
    );
    let _ = t.db.set_setting(CARRIED, "1");
}
