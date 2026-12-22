//! When the daemon raises a desktop notification. Deterministic and quiet: entries
//! gather for 30 seconds into one notification, at most one a minute, and only for
//! the categories the user keeps on. Activity always has everything.
//!
//! By default only the few findings in `IMPORTANT` interrupt; everything else
//! rated Review or High waits in Overview and Activity (`minor_findings` turns
//! notifications for those on too). Either interrupts once per opening of its
//! item: not again while the item stays open, and again if it reopens after you
//! dealt with it.
use crate::model::{Event, Finding, Severity, SourceId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Gather this long after the first entry before notifying.
pub const BATCH_SECS: u64 = 30;
/// Never notify more often than this.
pub const MIN_GAP_SECS: u64 = 60;

/// The findings worth interrupting someone for: each one is specific, rare on a
/// working computer, and better known now than tonight. Anything that ordinary
/// work sets off (a new project folder, an updated AI skill, pending updates)
/// does not belong here, whatever its rating.
pub const IMPORTANT: [&str; 6] = [
    "clamav.match",
    "canary.event",
    "ssh.key.added",
    "net.listener.docker_api",
    "package.known-malicious",
    "extension.known-malicious",
];

/// Whether a finding of this rule is one to look at first.
pub fn important(rule: Option<&str>) -> bool {
    rule.is_some_and(|r| IMPORTANT.contains(&r))
}

/// The finding an entry about several is named after: the highest rated, and
/// among those one worth interrupting for, so it is never hidden behind another.
pub fn lead(findings: &[Finding]) -> Option<&Finding> {
    findings
        .iter()
        .max_by_key(|f| (f.severity, important(Some(&f.rule))))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
#[ts(export)]
pub struct NotificationSettings {
    /// The findings to look at first (`IMPORTANT`).
    pub findings: bool,
    /// Everything else rated Review or High, from any source.
    pub minor_findings: bool,
    /// A program on the network for the first time, or reaching somewhere new.
    pub new_connections: bool,
    /// A program starting to listen for connections.
    pub new_listeners: bool,
    /// Package installs, updates and removals.
    pub packages: bool,
    /// SELinux and AppArmor stopping a program.
    pub denials: bool,
    /// Unix seconds until which nothing is shown.
    pub paused_until: Option<u64>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        NotificationSettings {
            findings: true,
            minor_findings: false,
            new_connections: false,
            new_listeners: false,
            packages: false,
            denials: false,
            paused_until: None,
        }
    }
}

impl NotificationSettings {
    pub const KEY: &'static str = "notifications";

    /// The categories in effect: your stored choice under any policy lock.
    pub fn load(db: &crate::store::db::Db) -> NotificationSettings {
        crate::policy::overlay(
            crate::export::NOTIFICATIONS,
            &Self::stored(db),
            crate::policy::Applied::load(db).locks(),
        )
    }

    /// Your own choice as stored, which a policy lock does not overwrite.
    pub fn stored(db: &crate::store::db::Db) -> NotificationSettings {
        db.setting(Self::KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    /// Whether an entry interrupts. `opens` says it opened its item and that
    /// opening was not announced yet (the store keeps that, see `Db::announce`).
    pub fn wants(&self, e: &Event, opens: bool) -> bool {
        if e.severity != Severity::Info {
            // The decoy monitor announces a touched decoy itself, at once.
            return opens
                && e.source != SourceId::Canary
                && if important(e.rule.as_deref())
                    // Rated Review, a name on a list may be another package.
                    && (e.severity == Severity::High
                        || !e.rule.as_deref().is_some_and(|r| r.ends_with(".known-malicious")))
                {
                    self.findings
                } else {
                    self.minor_findings
                };
        }
        // Repeats are in Activity's count, not worth a notification.
        if e.seen_before > 0 {
            return false;
        }
        match e.source {
            SourceId::Network => self.new_connections,
            SourceId::Listener => self.new_listeners,
            SourceId::Receipt => self.packages,
            SourceId::Denial => self.denials,
            _ => false,
        }
    }

    pub fn paused(&self, now: u64) -> bool {
        self.paused_until.is_some_and(|until| now < until)
    }
}

/// Entries waiting to be announced.
#[derive(Debug, Default)]
pub struct Batch {
    pending: Vec<Event>,
    since: Option<u64>,
    last_sent: Option<u64>,
}

/// One notification: a title and a body of plain sentences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// The rules behind it, for the usage log: which findings interrupt.
    pub rules: Vec<String>,
}

impl Batch {
    pub fn push(&mut self, settings: &NotificationSettings, e: &Event, opens: bool, now: u64) {
        if settings.wants(e, opens) {
            self.since.get_or_insert(now);
            self.pending.push(e.clone());
        }
    }

    /// The notification to show now, if one is due. While paused, entries are
    /// dropped rather than saved up for a burst when the pause ends. `open` is
    /// the number of open items now that these settings notify about; `still_open` leaves out an entry whose item
    /// was dealt with while its notification waited.
    pub fn due(
        &mut self,
        settings: &NotificationSettings,
        now: u64,
        open: u32,
        still_open: impl Fn(&Event) -> bool,
    ) -> Option<Notice> {
        // A time still to come was taken before the clock was set back: count
        // the waits from now, or they would last as long as the clock went back.
        let since = self.since?.min(now);
        self.since = Some(since);
        self.last_sent = self.last_sent.map(|t| t.min(now));
        if settings.paused(now) {
            self.pending.clear();
            self.since = None;
            return None;
        }
        if now < since + BATCH_SECS || self.last_sent.is_some_and(|t| now < t + MIN_GAP_SECS) {
            return None;
        }
        let mut events = std::mem::take(&mut self.pending);
        self.since = None;
        events.retain(|e| e.severity == Severity::Info || still_open(e));
        if events.is_empty() {
            return None;
        }
        self.last_sent = Some(now);
        Some(notice(&events, open))
    }
}

fn notice(events: &[Event], open: u32) -> Notice {
    let opened = events
        .iter()
        .filter(|e| e.severity != Severity::Info)
        .count() as u32;
    let title = match (opened, events.len()) {
        (0, 1) => "1 first sighting in Activity".to_string(),
        (0, n) => format!("{n} first sightings in Activity"),
        // Every entry here opened an item that is still open, so `open` is at least `opened`.
        _ => match open.max(opened) {
            1 => "1 entry to review".to_string(),
            n => format!("{n} entries to review"),
        },
    };
    // Most severe first, then oldest first; three lines at most.
    let mut ordered: Vec<&Event> = events.iter().collect();
    ordered.sort_by_key(|e| (std::cmp::Reverse(e.severity), e.at));
    let mut lines: Vec<String> = ordered.iter().take(3).map(|e| e.summary.clone()).collect();
    if events.len() > 3 {
        lines.push(format!("and {} more", events.len() - 3));
    }
    let mut rules: Vec<String> = events.iter().filter_map(|e| e.rule.clone()).collect();
    rules.sort();
    rules.dedup();
    Notice {
        title,
        body: lines.join("\n"),
        rules,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(source: SourceId, severity: Severity, seen_before: u32, summary: &str) -> Event {
        Event {
            id: 1,
            at: 0,
            source,
            key: summary.into(),
            rule: (severity != Severity::Info).then(|| "net.listener.docker_api".into()),
            severity,
            summary: summary.into(),
            evidence: String::new(),
            seen_before,
            first_at: 0,
            link: None,
        }
    }

    #[test]
    fn findings_notify_by_default_and_everything_else_is_opt_in() {
        let s = NotificationSettings::default();
        assert!(s.wants(
            &event(SourceId::Listener, Severity::High, 3, "dockerd"),
            true
        ));
        assert!(
            !s.wants(
                &event(SourceId::Listener, Severity::High, 4, "dockerd"),
                false
            ),
            "an item already announced while it stays open does not notify again"
        );
        assert!(!s.wants(&event(SourceId::Network, Severity::Info, 0, "curl"), false));
        let s = NotificationSettings {
            new_connections: true,
            ..s
        };
        assert!(s.wants(&event(SourceId::Network, Severity::Info, 0, "curl"), false));
        assert!(
            !s.wants(&event(SourceId::Network, Severity::Info, 2, "curl"), false),
            "repeats never notify"
        );
        let off = NotificationSettings {
            findings: false,
            ..s
        };
        assert!(!off.wants(
            &event(SourceId::Listener, Severity::High, 0, "dockerd"),
            true
        ));
    }

    #[test]
    fn only_the_important_findings_interrupt_unless_you_ask_for_the_rest() {
        let named = |rule: &str, source| Event {
            rule: Some(rule.into()),
            ..event(source, Severity::High, 0, "x")
        };
        let s = NotificationSettings::default();
        // What a working day sets off, as recorded on the owner's computer on
        // 2026-12-19: project folders, AI skills, updates, an open port.
        for (rule, source) in [
            ("shell.execute-download", SourceId::Project),
            ("repo.envrc", SourceId::Project),
            ("skill.binary", SourceId::Skill),
            ("advisory.update-available", SourceId::Scan),
            ("net.listener.wildcard", SourceId::Listener),
        ] {
            assert!(!s.wants(&named(rule, source), true), "{rule} can wait");
        }
        for (rule, source) in [
            ("clamav.match", SourceId::Download),
            ("ssh.key.added", SourceId::Ssh),
            ("net.listener.docker_api", SourceId::Listener),
        ] {
            assert!(s.wants(&named(rule, source), true), "{rule} interrupts");
        }
        let all = NotificationSettings {
            minor_findings: true,
            ..s
        };
        assert!(all.wants(&named("repo.envrc", SourceId::Project), true));
        // The monitor already showed this one itself.
        assert!(!all.wants(&named("canary.event", SourceId::Canary), true));
    }

    #[test]
    fn settings_saved_before_a_category_existed_keep_their_choices() {
        let old = r#"{"findings":false,"new_connections":true,"new_listeners":false,"packages":false,"denials":false,"paused_until":null}"#;
        let s: NotificationSettings = serde_json::from_str(old).unwrap();
        assert!(!s.findings && s.new_connections && !s.minor_findings);
    }

    #[test]
    fn an_entry_is_named_after_the_finding_worth_interrupting_for() {
        let finding = |rule: &str, severity| Finding {
            rule: rule.into(),
            severity,
            summary: String::new(),
            evidence: String::new(),
            action: String::new(),
            command: None,
        };
        let f = [
            finding("clamav.match", Severity::High),
            finding("shell.execute-download", Severity::High),
            finding("shell.delete", Severity::Review),
        ];
        assert_eq!(lead(&f).unwrap().rule, "clamav.match");
        assert_eq!(lead(&f[1..]).unwrap().rule, "shell.execute-download");
    }

    #[test]
    fn entries_gather_for_thirty_seconds_and_notify_at_most_once_a_minute() {
        let s = NotificationSettings::default();
        let mut b = Batch::default();
        b.push(
            &s,
            &event(
                SourceId::Listener,
                Severity::High,
                0,
                "dockerd is listening on 2375",
            ),
            true,
            100,
        );
        b.push(
            &s,
            &event(
                SourceId::Scan,
                Severity::Review,
                0,
                "Scanned Downloads · 1 finding to review",
            ),
            true,
            110,
        );
        assert_eq!(b.due(&s, 129, 2, |_| true), None);
        let n = b.due(&s, 130, 3, |_| true).unwrap();
        assert_eq!(
            n.title, "3 entries to review",
            "the title is the open count"
        );
        assert_eq!(
            n.body,
            "dockerd is listening on 2375\nScanned Downloads · 1 finding to review"
        );
        b.push(
            &s,
            &event(SourceId::Scan, Severity::Review, 0, "later"),
            true,
            140,
        );
        assert_eq!(
            b.due(&s, 175, 3, |_| true),
            None,
            "within a minute of the last one"
        );
        assert!(b.due(&s, 190, 3, |_| true).is_some());
    }

    #[test]
    fn a_clock_set_back_delays_a_notification_by_the_usual_wait_only() {
        let s = NotificationSettings::default();
        let finding = |summary| event(SourceId::Scan, Severity::Review, 0, summary);
        let mut b = Batch::default();
        b.push(&s, &finding("first"), true, 10_000);
        assert!(b.due(&s, 10_030, 1, |_| true).is_some());
        // The time of day goes back an hour (set by hand, or by NTP after a
        // resume) while the next entry waits.
        b.push(&s, &finding("second"), true, 6_500);
        assert_eq!(b.due(&s, 6_529, 2, |_| true), None);
        assert!(
            b.due(&s, 6_600, 2, |_| true).is_some(),
            "not an hour later, when the clock is back where it was"
        );
        // And an entry gathered before the clock went back is not held either.
        b.push(&s, &finding("third"), true, 20_000);
        assert!(b.due(&s, 16_500, 3, |_| true).is_none());
        assert!(b.due(&s, 16_590, 3, |_| true).is_some());
    }

    #[test]
    fn an_item_dealt_with_while_its_notification_waited_is_left_out() {
        let s = NotificationSettings {
            new_connections: true,
            ..Default::default()
        };
        let mut b = Batch::default();
        b.push(
            &s,
            &event(SourceId::Listener, Severity::High, 0, "dockerd"),
            true,
            100,
        );
        assert_eq!(b.due(&s, 130, 0, |_| false), None, "nothing left to say");
        b.push(
            &s,
            &event(SourceId::Listener, Severity::High, 0, "dockerd"),
            true,
            200,
        );
        b.push(
            &s,
            &event(SourceId::Network, Severity::Info, 0, "curl reached 1.1.1.x"),
            false,
            200,
        );
        let n = b.due(&s, 230, 0, |_| false).unwrap();
        assert_eq!(n.title, "1 first sighting in Activity");
        assert_eq!(n.body, "curl reached 1.1.1.x");
    }

    #[test]
    fn a_pause_drops_entries_instead_of_saving_a_burst() {
        let s = NotificationSettings {
            paused_until: Some(1000),
            ..Default::default()
        };
        let mut b = Batch::default();
        b.push(
            &s,
            &event(SourceId::Scan, Severity::High, 0, "x"),
            true,
            100,
        );
        assert_eq!(b.due(&s, 200, 1, |_| true), None);
        assert_eq!(b.due(&s, 1100, 1, |_| true), None);
    }
}
