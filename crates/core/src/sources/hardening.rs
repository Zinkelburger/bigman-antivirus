use super::{Collected, Ctx, Gap, Source};
use crate::{
    checks::hardening::{self, HardeningReview},
    model::{Observation, Severity, SourceId},
    runner::Cancel,
    store::{db::Db, Store},
};
use std::{collections::BTreeSet, time::Duration};

/// Suggestions rated Review or High at the last review, kept ones included.
const PRESENT: &str = "hardening.present";

/// Hardening suggestions as they become open. Every ten minutes the settings
/// are read the way Protect > Hardening reads them; a suggestion rated Review
/// or High that was not there before gets one entry, so it counts like any
/// other item until you make the change or leave it as it is. One that goes
/// away because its setting is now in place no longer applies and closes. Kept
/// ones ("Leave as it is") stay quiet. Optional (Info) suggestions stay in
/// Protect > Hardening.
pub struct Hardening {
    review: Box<Reader>,
}

/// Reads the settings the way Protect > Hardening does; `None` when the read was cut short.
type Reader = dyn FnMut(&Store) -> Option<HardeningReview> + Send;

impl Hardening {
    pub fn new(stop: Cancel) -> Self {
        Self::reading(move |store| {
            let review = hardening::review(store, &stop).ok();
            // A cancelled read is partial; the next run reads again.
            review.filter(|_| !stop.load(std::sync::atomic::Ordering::Relaxed))
        })
    }
    /// With another reader of the settings; tests substitute reviews.
    pub fn reading(review: impl FnMut(&Store) -> Option<HardeningReview> + Send + 'static) -> Self {
        Self {
            review: Box::new(review),
        }
    }
}

/// Suggestions rated Review or High at the last review, kept ones included:
/// the ones Protect > Hardening still lists.
pub fn open_suggestions(db: &Db) -> BTreeSet<String> {
    db.setting(PRESENT)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// The item key of a suggestion.
pub fn hardening_key(id: &str) -> String {
    format!("harden:{id}")
}

impl Source for Hardening {
    fn name(&self) -> &'static str {
        "hardening"
    }
    fn interval(&self) -> Duration {
        Duration::from_secs(600)
    }
    fn collect(&mut self, ctx: &Ctx) -> Result<Collected, Gap> {
        let Some(review) = (self.review)(ctx.store) else {
            return Ok(Collected::default());
        };
        // The first review enters what Protect > Hardening already listed; it is
        // counted, not announced.
        let first = ctx.db.setting(PRESENT).ok().flatten().is_none();
        let previous = open_suggestions(ctx.db);
        let rated: Vec<_> = review
            .suggestions
            .iter()
            .filter(|s| s.severity != Severity::Info)
            .collect();
        let present: BTreeSet<String> = rated.iter().map(|s| s.id.clone()).collect();
        let observations = rated
            .iter()
            // New since the last review, or never entered at all (kept before it
            // was ever entered, then suggested again).
            .filter(|s| {
                !s.kept
                    && (!previous.contains(&s.id)
                        || !ctx.db.seen(&hardening_key(&s.id)).unwrap_or(true))
            })
            .map(|s| Observation {
                at: ctx.now,
                source: SourceId::Hardening,
                key: hardening_key(&s.id),
                rule: Some(s.rule.clone()),
                severity: s.severity,
                summary: s.summary.clone(),
                evidence: format!("{}\n{}", s.title, s.evidence),
                link: None,
            })
            .collect();
        // A setting that could not be read is not a setting now in place: until
        // every setting was read, what was there is remembered, not closed.
        let complete = review.report.coverage.skipped.is_empty() && review.report.errors.is_empty();
        let (remembered, no_longer) = if complete {
            let gone = previous
                .difference(&present)
                .map(|id| (SourceId::Hardening, hardening_key(id)))
                .collect();
            (present, gone)
        } else {
            (previous.union(&present).cloned().collect(), vec![])
        };
        let _ = ctx.db.set_setting(
            PRESENT,
            &serde_json::to_string(&remembered).unwrap_or_default(),
        );
        Ok(Collected {
            observations,
            no_longer,
            quiet: first,
            ..Default::default()
        })
    }
}
