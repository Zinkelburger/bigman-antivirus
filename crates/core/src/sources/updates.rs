use super::{Collected, Ctx, Gap, Source};
use crate::{
    checks::advisories::{advisories, os_release, Options},
    model::{Report, Severity, SourceId},
    runner,
    store::db::EventQuery,
};
use std::{collections::BTreeSet, time::Duration};

const DAY: u64 = 86_400;
/// After a package transaction, wait for the package manager to finish.
const SETTLE: u64 = 120;

/// Re-checks security updates once a day and shortly after each package
/// transaction, so updates you installed stop being listed on their own. The
/// check posts its own entry, and only when it says something the last one did
/// not: an update not listed before, or a different result. The same list day
/// after day would otherwise reopen an entry you had dealt with.
#[derive(Default)]
pub struct Updates;

const LAST: &str = "advisories.last_run";
/// The key and the rated findings of the last daily check, to compare the next with.
const POSTED: &str = "advisories.posted";

/// What makes two rated findings the same update.
pub(super) fn identities(r: &Report) -> BTreeSet<String> {
    r.findings
        .iter()
        .filter(|f| f.severity != Severity::Info)
        .map(|f| {
            format!(
                "{}\0{:?}\0{}\0{}",
                f.rule, f.severity, f.summary, f.evidence
            )
        })
        .collect()
}

/// Whether a daily check is worth an entry, given what the last one listed.
pub fn worth_posting(r: &Report, previous: Option<&(String, BTreeSet<String>)>) -> bool {
    let Some((key, listed)) = previous else {
        return true;
    };
    *key != super::reports::report_key(r) || !identities(r).is_subset(listed)
}

impl Source for Updates {
    fn name(&self) -> &'static str {
        "updates"
    }
    fn interval(&self) -> Duration {
        Duration::from_secs(60)
    }
    fn collect(&mut self, ctx: &Ctx) -> Result<Collected, Gap> {
        let Some(last) = ctx
            .db
            .setting(LAST)
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u64>().ok())
        else {
            // A fresh install waits ten minutes before its first check, not at start.
            let _ = ctx
                .db
                .set_setting(LAST, &(ctx.now + 600).saturating_sub(DAY).to_string());
            return Ok(Collected::default());
        };
        let transaction = ctx
            .db
            .events(&EventQuery {
                since: last + 1,
                until: None,
                sources: vec![SourceId::Receipt],
                limit: 1,
            })
            .unwrap_or_default()
            .into_iter()
            .next();
        let after_change = transaction.is_some_and(|t| t.at + SETTLE <= ctx.now);
        if ctx.now < last + DAY && !after_change {
            return Ok(Collected::default());
        }
        let _ = ctx.db.set_setting(LAST, &ctx.now.to_string());
        // The report is this source's to post; the reports source leaves it alone.
        let distro = os_release(&std::fs::read_to_string("/etc/os-release").unwrap_or_default());
        let subject = if distro.pretty.is_empty() {
            distro.id
        } else {
            distro.pretty
        };
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .insert(subject.clone());
        let result = advisories(ctx.store, Options::default(), &runner::cancel());
        if let Ok(r) = &result {
            let _ = ctx
                .db
                .touch(&format!("report-id:{}", r.id), SourceId::Scan, r.created);
        }
        super::downloads::IN_FLIGHT.lock().unwrap().remove(&subject);
        let r =
            result.map_err(|e| super::gap(crate::model::SkipReason::Failed, format!("{e:#}")))?;
        let previous: Option<(String, BTreeSet<String>)> = ctx
            .db
            .setting(POSTED)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok());
        let post = worth_posting(&r, previous.as_ref());
        let now = (super::reports::report_key(&r), identities(&r));
        let _ = ctx
            .db
            .set_setting(POSTED, &serde_json::to_string(&now).unwrap_or_default());
        Ok(Collected {
            observations: if post {
                vec![super::reports::report_observation(&r)]
            } else {
                vec![]
            },
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Finding;

    fn report(findings: &[(&str, Severity, &str)]) -> Report {
        let mut r = Report::new("Security updates", "Fedora Linux 44");
        for (rule, severity, evidence) in findings {
            r.findings.push(Finding {
                rule: (*rule).into(),
                severity: *severity,
                summary: "Security update".into(),
                evidence: (*evidence).into(),
                action: String::new(),
                command: None,
            });
        }
        r
    }

    #[test]
    fn the_same_updates_day_after_day_post_once() {
        let first = report(&[("advisory.update-available", Severity::Review, "FEDORA-1")]);
        assert!(worth_posting(&first, None));
        let listed = (
            super::super::reports::report_key(&first),
            identities(&first),
        );
        let same = report(&[("advisory.update-available", Severity::Review, "FEDORA-1")]);
        assert!(
            !worth_posting(&same, Some(&listed)),
            "nothing new: no entry"
        );
        let fewer = report(&[]);
        assert!(
            worth_posting(&fewer, Some(&listed)),
            "a different result is an entry (here: nothing left, rated Info)"
        );
        let more = report(&[
            ("advisory.update-available", Severity::Review, "FEDORA-1"),
            ("advisory.update-available", Severity::Review, "FEDORA-2"),
        ]);
        assert!(
            worth_posting(&more, Some(&listed)),
            "a new update is an entry"
        );
        let installed_one = report(&[("advisory.update-available", Severity::Review, "FEDORA-2")]);
        let both = (super::super::reports::report_key(&more), identities(&more));
        assert!(
            !worth_posting(&installed_one, Some(&both)),
            "installing some of them is not a reason to ask again"
        );
    }
}
