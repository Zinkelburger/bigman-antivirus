use super::{gap, Collected, Ctx, Gap, Source};
use crate::model::{Link, Observation, Report, Severity, SkipReason, SourceId};
use std::time::Duration;

/// Every saved report, from the CLI or the daemon, enters the timeline.
#[derive(Default)]
pub struct Reports {
    changed: Option<std::time::SystemTime>,
}

const SEEDED: &str = "cursor.reports";

/// The same check of the same thing with the same kind of result folds together;
/// a run with findings never folds into later clean runs.
pub fn report_key(r: &Report) -> String {
    let outcome = if r.is_incomplete() {
        "incomplete".to_string()
    } else {
        r.findings
            .iter()
            .map(|f| f.severity)
            .filter(|s| *s != Severity::Info)
            .max()
            .map_or("clear".to_string(), |s| format!("{s:?}").to_lowercase())
    };
    format!("report:{}:{}:{outcome}", r.kind, r.subject)
}

/// One plain sentence for a report, e.g. "Scanned /home/sam/Downloads · no findings".
pub fn report_sentence(r: &Report) -> String {
    // This one may interrupt, so it says which package or extension it is.
    if r.kind == crate::checks::known_bad::KIND {
        let rated = |f: &&crate::model::Finding| f.severity != Severity::Info;
        if let Some(f) = crate::notify::lead(&r.findings).filter(rated) {
            return match r.findings.iter().filter(rated).count() {
                1 => f.summary.clone(),
                n => format!("{}, and {} more", f.summary, n - 1),
            };
        }
    }
    let what = match r.kind.as_str() {
        "Security checkup" => "Ran a checkup".to_string(),
        crate::checks::secrets::KIND => {
            "Looked for passwords and tokens in plain files".to_string()
        }
        "Canary triggered" => format!("A canary file was opened: {}", r.subject),
        "File scan" => format!("Scanned {}", r.subject),
        "PDF triage" => format!("Read the PDF {}", r.subject),
        "Installer inspection" => format!("Inspected {}", r.subject),
        "Package script inventory" => format!("Listed package scripts in {}", r.subject),
        "Persistence changes" => "Compared startup files".to_string(),
        "Baseline accepted" => "Recognised the startup files".to_string(),
        "Signature update" => "Updated virus signatures".to_string(),
        "Canary verification" => format!("Tested the canary {}", r.subject),
        "Local canary setup" => "Set up canary files".to_string(),
        "Monitor event loss" => "The canary monitor missed some events".to_string(),
        "YARA-X scan" => format!("Ran YARA rules on {}", r.subject),
        "Restricted installer rehearsal" => format!("Rehearsed {} in a sandbox", r.subject),
        "Stop and watch" => format!("Stopped {} and watched what started it again", r.subject),
        kind => format!("{kind}: {}", r.subject),
    };
    if r.kind == "Canary triggered" {
        what
    } else {
        format!("{what} · {}", report_outcome(r))
    }
}

/// "no findings", "2 findings to review" or "incomplete".
pub fn report_outcome(r: &Report) -> String {
    let to_review = r.summary.map(|s| s.to_review as usize).unwrap_or_else(|| {
        r.findings
            .iter()
            .filter(|f| f.severity != Severity::Info)
            .count()
    });
    if r.is_incomplete() {
        "incomplete".to_string()
    } else if to_review == 0 {
        "no findings".to_string()
    } else {
        format!(
            "{to_review} finding{} to review",
            if to_review == 1 { "" } else { "s" }
        )
    }
}

/// Reports whose rated rows are entered, and decided, one at a time by a source
/// of their own: their rows are the items, so the whole report is not one.
const ITEMIZED: [&str; 2] = [
    crate::checks::running::KIND,
    crate::checks::skills::INVENTORY,
];

/// The timeline entry for a saved report.
pub fn report_observation(r: &Report) -> Observation {
    let severity = r
        .findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(Severity::Info);
    Observation {
        at: r.created,
        source: if r.kind == "Canary triggered" {
            SourceId::Canary
        } else {
            SourceId::Scan
        },
        key: report_key(r),
        rule: crate::notify::lead(&r.findings).map(|f| f.rule.clone()),
        severity: if ITEMIZED.contains(&r.kind.as_str()) {
            Severity::Info
        } else {
            severity
        },
        summary: report_sentence(r),
        evidence: r.subject.clone(),
        link: Some(Link::Report { id: r.id.clone() }),
    }
}

impl Source for Reports {
    fn name(&self) -> &'static str {
        "reports"
    }
    fn interval(&self) -> Duration {
        Duration::from_secs(3)
    }
    fn collect(&mut self, ctx: &Ctx) -> Result<Collected, Gap> {
        // Saving a report rewrites its summary last, so an unchanged directory means
        // nothing new and the summaries need not be read again.
        let changed = ctx
            .store
            .path("summaries")
            .and_then(|p| Ok(std::fs::metadata(p)?.modified()?))
            .ok();
        if changed.is_some() && changed == self.changed {
            return Ok(Collected::default());
        }
        let mut reports = ctx
            .store
            .history()
            .map_err(|e| gap(SkipReason::Unreadable, format!("{e:#}")))?;
        let first_run = ctx.db.setting(SEEDED).ok().flatten().is_none();
        reports.sort_by_key(|r| r.created);
        let mut observations = vec![];
        for r in &reports {
            // The Downloads watch posts its own reports; leave them for it.
            if super::downloads::IN_FLIGHT
                .lock()
                .unwrap()
                .contains(&r.subject)
            {
                continue;
            }
            // Keyed by id, not time: a long scan saved late still arrives once.
            let id_key = format!("report-id:{}", r.id);
            if ctx.db.seen(&id_key).unwrap_or(false) {
                continue;
            }
            let _ = ctx.db.touch(&id_key, SourceId::Scan, r.created);
            // Bookkeeping from the monitor itself is not a timeline entry, and the
            // first run brings in one week rather than all history.
            let bookkeeping = matches!(
                r.kind.as_str(),
                "Monitor started" | "Monitor startup" | "Monitor stop"
            );
            if bookkeeping || (first_run && r.created + 7 * 86_400 < ctx.now) {
                continue;
            }
            observations.push(report_observation(r));
        }
        if first_run {
            let _ = ctx.db.set_setting(SEEDED, "1");
        }
        self.changed = changed;
        Ok(Collected {
            observations,
            ..Default::default()
        })
    }
}
