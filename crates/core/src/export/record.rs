//! The `bigman.event/1` record: one JSON object per line, everything under a
//! top-level `bigman` key so a collector's flattened names are `bigman.<field>`.
//! Absent optional fields are omitted, never null. A field is never renamed or
//! retyped within `/1`; new fields may be added.
use super::{By, EvidenceMode, ExportSettings};
use crate::{
    model::{clean, Closing, Event, Link, Severity, SkipReason, SourceId, Verb, BY_BIGMAND},
    policy::{Applied, PolicyError},
    sources::{Preferences, SourceStatus},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "bigman.event/1";
/// Evidence longer than this many bytes is cut on a character boundary.
pub const EVIDENCE_CAP: usize = 8 * 1024;
/// The HMAC message that turns the machine ID into `host_id`.
pub const HOST_ID_MESSAGE: &[u8] = b"bigman.export.host/1";
const MACHINE_ID: &str = "/etc/machine-id";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A timeline row.
    Event,
    Heartbeat,
    Started,
    Stopped,
    SettingsChanged,
    /// A source (or export sink) stopped or started working, or was turned off or on.
    SourceChanged,
    /// Someone dealt with an open item (or Bigman closed one that no longer applies).
    ItemClosed,
    /// A closed item was opened again by taking its decision back.
    ItemReopened,
    /// The administrator's policy file appeared, changed, went away, or stopped
    /// or started being usable.
    PolicyChanged,
    /// Sent by `bigman export test`; never a finding.
    Test,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Event => "event",
            Kind::Heartbeat => "heartbeat",
            Kind::Started => "started",
            Kind::Stopped => "stopped",
            Kind::SettingsChanged => "settings_changed",
            Kind::SourceChanged => "source_changed",
            Kind::ItemClosed => "item_closed",
            Kind::ItemReopened => "item_reopened",
            Kind::PolicyChanged => "policy_changed",
            Kind::Test => "test",
        }
    }
}

/// A source's health as a heartbeat carries it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceState {
    pub name: String,
    pub ok: bool,
    pub off: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<SkipReason>,
}

/// What the export itself is set to, so a heartbeat shows whether entries are
/// being held back.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExportState {
    pub journald: bool,
    pub file: bool,
    pub min_severity: Severity,
    pub evidence: EvidenceMode,
}

/// When the daemon last stopped, carried by `started`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Previous {
    pub at: String,
    /// It stopped normally; false when it was killed, crashed or lost power.
    pub clean: bool,
}

/// No encoded record is longer than this: Wazuh cuts log lines and journal
/// messages at about 64 KiB including its own prefix.
pub const MAX_RECORD: usize = 60_000;

/// One record. Which fields are present depends on `kind` (docs/export.md).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Record {
    pub schema: String,
    pub kind: Kind,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_id: Option<i64>,
    pub at: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    pub uid: u32,
    pub version: String,
    /// Random per event store, so ids stay unique after Bigman's data is reset.
    pub store_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_truncated: Option<bool>,
    /// Set when `summary` or `key` was shortened, or `policy_unknown` or
    /// `policy_invalid` lost entries, to keep the record under `MAX_RECORD` bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_seen: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen_before: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    // Heartbeat and started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uptime_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_sha256: Option<String>,
    /// Why a policy file that is there is not in force.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_error: Option<PolicyError>,
    /// Policy keys this version does not know, ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_unknown: Option<Vec<String>>,
    /// Policy keys whose value was refused. Those settings stay the user's,
    /// except `export.evidence` and `export.min_severity`, held at `none`
    /// and `high` (`policy::parse`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_invalid: Option<Vec<String>>,
    /// The policy file read, when it is not /etc/bigman/policy.toml.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy_path: Option<String>,
    /// Policy changed: the settings the policy now locks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<BTreeMap<String, bool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub export: Option<ExportState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sources: Option<Vec<SourceState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_event_id: Option<i64>,
    // Started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<Previous>,
    // Stopped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    // Settings changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setting: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lowered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
    // Source changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<SkipReason>,
    // Item closed and reopened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through_event_id: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct Envelope<T> {
    bigman: T,
}

/// Who and where a record comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub host: String,
    pub host_id: Option<String>,
    pub user: Option<String>,
    pub uid: u32,
    pub version: String,
    pub store_id: String,
}

impl Identity {
    /// This process: kernel hostname, derived host ID, account and version.
    pub fn current(store_id: &str) -> Identity {
        let uid = unsafe { libc::geteuid() };
        Identity {
            host: hostname(),
            host_id: std::fs::read(MACHINE_ID).ok().and_then(|b| host_id(&b)),
            user: user_name(uid),
            uid,
            version: env!("CARGO_PKG_VERSION").into(),
            store_id: store_id.into(),
        }
    }

    /// The start every record id shares: host, account and event store.
    fn prefix(&self) -> String {
        format!(
            "{}:{}:{}",
            self.host_id.as_deref().unwrap_or(&self.host),
            self.uid,
            self.store_id
        )
    }
}

/// The kernel hostname, or an empty string when it cannot be read.
fn hostname() -> String {
    let mut buf = [0u8; 256];
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return String::new();
    }
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

/// The account name for a user ID, from the password database.
pub fn user_name(uid: u32) -> Option<String> {
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0u8; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            &mut pwd,
            buf.as_mut_ptr().cast(),
            buf.len(),
            &mut result,
        )
    };
    if rc != 0 || result.is_null() || pwd.pw_name.is_null() {
        return None;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) };
    Some(name.to_string_lossy().into_owned())
}

/// HMAC-SHA256 (RFC 2104) with SHA-256's 64-byte block.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(block.map(|b| b ^ 0x36));
    inner.update(message);
    let mut outer = Sha256::new();
    outer.update(block.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

/// The first 32 hex characters of HMAC-SHA256(key = the machine ID as read,
/// trimmed; message = `bigman.export.host/1`). The machine ID itself is
/// confidential (machine-id(5)) and never sent. None for an empty ID.
pub fn host_id(machine_id: &[u8]) -> Option<String> {
    let trimmed = machine_id.trim_ascii();
    if trimmed.is_empty() {
        return None;
    }
    let mac = hmac_sha256(trimmed, HOST_ID_MESSAGE);
    Some(mac[..16].iter().map(|b| format!("{b:02x}")).collect())
}

/// RFC 3339 in UTC to the second with a `Z` suffix: `2026-11-19T14:02:11Z`.
pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Howard Hinnant's civil_from_days, for the proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// Severity as a number a collector can compare: Info 1, Review 2, High 3.
pub fn level(s: Severity) -> u8 {
    match s {
        Severity::Info => 1,
        Severity::Review => 2,
        Severity::High => 3,
    }
}

fn severity_str(s: Severity) -> &'static str {
    match s {
        Severity::Info => "info",
        Severity::Review => "review",
        Severity::High => "high",
    }
}

/// Cuts `text` to at most `EVIDENCE_CAP` bytes without splitting a character.
pub fn cap_evidence(text: &str) -> (String, bool) {
    if text.len() <= EVIDENCE_CAP {
        return (text.to_string(), false);
    }
    let mut end = EVIDENCE_CAP;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

/// What a heartbeat (and `started`) reports besides identity.
#[derive(Debug, Clone)]
pub struct Health<'a> {
    pub interval_secs: u64,
    pub uptime_secs: u64,
    /// The policy as applied.
    pub policy: &'a Applied,
    pub preferences: &'a Preferences,
    pub export: &'a ExportSettings,
    pub sources: &'a [SourceStatus],
    pub last_event_id: Option<i64>,
}

impl Record {
    fn base(identity: &Identity, kind: Kind, id: String, at: u64) -> Record {
        Record {
            schema: SCHEMA.into(),
            kind,
            id,
            event_id: None,
            at: rfc3339(at),
            host: identity.host.clone(),
            host_id: identity.host_id.clone(),
            user: identity.user.clone(),
            uid: identity.uid,
            version: identity.version.clone(),
            store_id: identity.store_id.clone(),
            source: None,
            rule: None,
            severity: None,
            level: None,
            summary: None,
            evidence: None,
            evidence_truncated: None,
            truncated: None,
            key: None,
            first_seen: None,
            seen_before: None,
            first_at: None,
            link: None,
            interval_secs: None,
            uptime_secs: None,
            managed: None,
            policy_sha256: None,
            policy_error: None,
            policy_unknown: None,
            policy_invalid: None,
            policy_path: None,
            locked: None,
            checks: None,
            export: None,
            sources: None,
            last_event_id: None,
            previous: None,
            reason: None,
            setting: None,
            from: None,
            to: None,
            lowered: None,
            name: None,
            ok: None,
            off: None,
            why: None,
            verb: None,
            by: None,
            through_event_id: None,
        }
    }

    /// A timeline row.
    pub fn event(e: &Event, identity: &Identity, evidence: EvidenceMode) -> Record {
        let (evidence, truncated) = match evidence {
            EvidenceMode::Full => {
                // Redacted before it is cut, so a cut can never leave part of a
                // secret that the whole one would have matched.
                let (text, cut) = cap_evidence(&clean(&e.evidence));
                (Some(text), Some(cut))
            }
            EvidenceMode::None => (None, None),
        };
        Record {
            event_id: Some(e.id),
            source: Some(e.source.as_str().into()),
            rule: e.rule.clone(),
            severity: Some(e.severity),
            level: Some(level(e.severity)),
            summary: Some(clean(&e.summary)),
            evidence,
            evidence_truncated: truncated,
            key: Some(clean(&e.key)),
            first_seen: Some(e.seen_before == 0),
            seen_before: Some(e.seen_before),
            first_at: Some(rfc3339(e.first_at)),
            link: e.link.clone(),
            ..Record::base(
                identity,
                Kind::Event,
                format!("{}:{}", identity.prefix(), e.id),
                e.at,
            )
        }
    }

    /// A record that is not a timeline row. `n` makes the id unique: the
    /// outbox row for queued records, the second or millisecond otherwise.
    pub fn lifecycle(identity: &Identity, kind: Kind, n: u64, at: u64) -> Record {
        let id = format!("{}:{}:{n}", identity.prefix(), kind.as_str());
        Record::base(identity, kind, id, at)
    }

    /// Fills in the heartbeat body (also the body of `started`).
    pub fn with_health(mut self, h: &Health) -> Record {
        let p = h.preferences;
        self = self.with_policy(h.policy);
        self.interval_secs = Some(h.interval_secs);
        self.uptime_secs = Some(h.uptime_secs);
        self.checks = Some(BTreeMap::from([
            ("check_updates".into(), p.check_updates),
            ("watch_downloads".into(), p.watch_downloads),
            ("watch_projects".into(), p.watch_projects),
            ("update_signatures".into(), p.update_signatures),
            ("check_installs".into(), p.check_installs),
        ]));
        self.export = Some(ExportState {
            journald: h.export.journald,
            file: h.export.file.is_some(),
            min_severity: h.export.min_severity,
            evidence: h.export.evidence,
        });
        self.sources = Some(
            h.sources
                .iter()
                .map(|s| SourceState {
                    name: s.name.clone(),
                    ok: s.ok,
                    off: s.off,
                    why: s.why,
                })
                .collect(),
        );
        self.last_event_id = h.last_event_id;
        self.summary = Some(match self.kind {
            Kind::Started => "Bigman started".into(),
            _ => "Bigman is running".into(),
        });
        self
    }

    /// The policy fields heartbeats, `started` and policy_changed share:
    /// `managed`, the SHA-256 while managed, why a file is not in force, the
    /// keys that were ignored, and the path when it is not the administrator's.
    fn with_policy(mut self, a: &Applied) -> Record {
        let some = |v: Vec<String>| (!v.is_empty()).then_some(v);
        self.managed = Some(a.managed());
        self.policy_sha256 = a.managed().then(|| a.sha256.clone()).flatten();
        self.policy_error = a.error;
        self.policy_unknown = some(a.policy.unknown.clone());
        self.policy_invalid = some(a.policy.invalid.iter().map(|p| p.key.clone()).collect());
        self.policy_path = a.other_path();
        self
    }

    /// The policy went from `old` to `new`. `from` and `to` are the SHA-256 of
    /// the file in force before and after, absent when none was; `lowered`
    /// is true when a setting locked before is not locked now.
    pub fn policy_changed(
        identity: &Identity,
        n: u64,
        at: u64,
        old: &Applied,
        new: &Applied,
    ) -> Record {
        let path = new.path.display();
        let count = |n: usize| match n {
            1 => "1 setting".to_string(),
            n => format!("{n} settings"),
        };
        let mut summary = match (old.in_force(), new.in_force(), new.error) {
            (_, false, Some(e)) => format!("Policy {path} is not used: {}", e.reason()),
            (true, false, None) => {
                format!("Policy {path} was removed; the user's own settings apply again")
            }
            (false, false, None) => format!("Policy {path} was removed"),
            (false, true, _) => format!(
                "Policy {path} is in force and locks {}",
                count(new.locks().len())
            ),
            (true, true, _) => format!(
                "Policy {path} changed and locks {}",
                count(new.locks().len())
            ),
        };
        let ignored = new.policy.unknown.len() + new.policy.invalid.len();
        if new.in_force() && ignored > 0 {
            summary.push_str(&format!(
                "; {} ignored",
                match ignored {
                    1 => "1 key".to_string(),
                    n => format!("{n} keys"),
                }
            ));
        }
        Record {
            summary: Some(summary),
            from: old.sha256.clone().map(serde_json::Value::String),
            to: new.sha256.clone().map(serde_json::Value::String),
            locked: Some(new.locked()),
            lowered: Some(old.locks().keys().any(|k| !new.locks().contains_key(k))),
            ..Record::lifecycle(identity, Kind::PolicyChanged, n, at)
        }
        .with_policy(new)
    }

    /// When the daemon last stopped and whether cleanly, for `started`.
    pub fn with_previous(mut self, previous: Option<(u64, bool)>) -> Record {
        self.previous = previous.map(|(at, clean)| Previous {
            at: rfc3339(at),
            clean,
        });
        self
    }

    pub fn stopped(identity: &Identity, n: u64, at: u64, reason: &str) -> Record {
        Record {
            reason: Some(reason.into()),
            summary: Some(format!("Bigman stopped ({reason})")),
            ..Record::lifecycle(identity, Kind::Stopped, n, at)
        }
    }

    pub fn settings_changed(identity: &Identity, n: u64, at: u64, c: &super::Change) -> Record {
        let text = |v: &Option<serde_json::Value>| match v {
            None => "unset".to_string(),
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        };
        Record {
            summary: Some(format!(
                "{} {} from {} to {}",
                match c.by {
                    By::User => "Changed",
                    By::Policy => "The policy changed",
                    By::Bigmand => "Bigman changed",
                },
                c.setting,
                text(&c.from),
                text(&c.to)
            )),
            setting: Some(c.setting.clone()),
            from: c.from.clone(),
            to: c.to.clone(),
            lowered: Some(c.lowered),
            by: Some(c.by),
            ..Record::lifecycle(identity, Kind::SettingsChanged, n, at)
        }
    }

    /// A source's status flipped: it stopped or started working, or was
    /// turned off or on.
    pub fn source_changed(identity: &Identity, n: u64, at: u64, s: &SourceStatus) -> Record {
        let sink = s.name.starts_with("export_");
        let state = match (s.off, s.ok, sink) {
            (true, _, _) => "turned off",
            (false, true, false) => "collecting",
            (false, true, true) => "sending",
            (false, false, false) => "not collected",
            (false, false, true) => "not sending",
        };
        Record {
            summary: Some(format!("{}: {state}", s.label)),
            name: Some(s.name.clone()),
            ok: Some(s.ok),
            off: Some(s.off),
            why: s.why,
            ..Record::lifecycle(identity, Kind::SourceChanged, n, at)
        }
    }

    /// A closing or reopening of an open item, from the store's closings log.
    /// `item` is the item's newest Review or High entry the closing covered
    /// (for a reopening, the one it opened again), when the store still has it.
    pub fn closing(identity: &Identity, n: u64, c: &Closing, item: Option<&Event>) -> Record {
        let who = if c.by == BY_BIGMAND {
            "Bigman"
        } else {
            c.by.as_str()
        };
        let what = item.map_or_else(|| clean(&c.key), |e| clean(&e.summary));
        let (kind, done) = if c.reopen {
            (Kind::ItemReopened, "Reopened")
        } else {
            (Kind::ItemClosed, "Closed")
        };
        Record {
            source: Some(c.source.as_str().into()),
            key: Some(clean(&c.key)),
            verb: Some(c.verb.as_str().into()),
            by: Some(if c.by == BY_BIGMAND {
                By::Bigmand
            } else {
                By::User
            }),
            through_event_id: (c.through > 0).then_some(c.through),
            rule: item.and_then(|e| e.rule.clone()),
            // The item's rating, so a collector can tell what was dealt with.
            // No `level`: a closing is not itself a finding to compare.
            severity: item.map(|e| e.severity),
            summary: Some(format!("{done} by {who}, {}: {what}", verb_words(c.verb))),
            ..Record::lifecycle(identity, kind, n, c.at)
        }
    }

    /// The record `bigman export test` sends.
    pub fn test(identity: &Identity, millis: u64) -> Record {
        Record {
            summary: Some("Test record from bigman export test; not a finding".into()),
            ..Record::lifecycle(identity, Kind::Test, millis, millis / 1_000)
        }
    }

    /// The record as one line of JSON, without the newline, never longer than
    /// `MAX_RECORD` bytes.
    pub fn to_line(&self) -> String {
        let r = self.cleaned();
        // Serializing plain strings, numbers and maps cannot fail.
        let line = serde_json::to_string(&Envelope { bigman: &r }).unwrap_or_default();
        if line.len() <= MAX_RECORD {
            return line;
        }
        r.fitted().to_line_unchecked()
    }

    /// The free-text fields redacted and escaped as Activity shows them
    /// (`model::clean`). The constructors already did this; doing it again on
    /// the way out means no record reaches a sink without it. Cleaning is
    /// idempotent.
    fn cleaned(&self) -> Record {
        let mut r = self.clone();
        for text in [
            &mut r.summary,
            &mut r.evidence,
            &mut r.key,
            &mut r.reason,
            &mut r.policy_path,
        ]
        .into_iter()
        .flatten()
        {
            *text = clean(text);
        }
        // Settings values (an export file's path) and the keys a policy file
        // named, which an administrator wrote and the record repeats.
        for value in [&mut r.from, &mut r.to].into_iter().flatten() {
            if let serde_json::Value::String(text) = value {
                *text = clean(text);
            }
        }
        for list in [&mut r.policy_unknown, &mut r.policy_invalid, &mut r.locked]
            .into_iter()
            .flatten()
        {
            for text in list.iter_mut() {
                *text = clean(text);
            }
        }
        r
    }

    fn to_line_unchecked(&self) -> String {
        serde_json::to_string(&Envelope { bigman: self }).unwrap_or_default()
    }

    /// A copy short enough to send. A heartbeat, `started` or policy_changed
    /// record over the limit got there through the keys of a policy file it
    /// lists (a file may hold thousands), so `policy_unknown` and
    /// `policy_invalid` lose entries from the end first, the longer list
    /// first; `managed`, `policy_sha256`, `policy_error` and `locked` always
    /// stay. Then evidence is cut further, then the summary, then the key,
    /// each on a character boundary. Whatever was shortened is flagged.
    pub fn fitted(&self) -> Record {
        let mut r = self.clone();
        while r.to_line_unchecked().len() > MAX_RECORD {
            let longest = [&mut r.policy_unknown, &mut r.policy_invalid]
                .into_iter()
                .flatten()
                .max_by_key(|list| list.len())
                .filter(|list| !list.is_empty());
            let Some(list) = longest else {
                break;
            };
            // Halved, so a list of thousands is short in a few rounds.
            list.truncate(list.len() / 2);
            r.truncated = Some(true);
        }
        for field in 0..3 {
            loop {
                let over = r.to_line_unchecked().len().saturating_sub(MAX_RECORD);
                if over == 0 {
                    return r;
                }
                let text = match field {
                    0 => r.evidence.as_mut(),
                    1 => r.summary.as_mut(),
                    _ => r.key.as_mut(),
                };
                let Some(text) = text.filter(|t| !t.is_empty()) else {
                    break;
                };
                // Escaping only grows text, so cutting `over` raw bytes removes at
                // least `over` encoded ones; a second round mops up the rest.
                let mut end = text.len().saturating_sub(over);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
                if field == 0 {
                    r.evidence_truncated = Some(true);
                } else {
                    r.truncated = Some(true);
                }
            }
        }
        r
    }

    /// The same record indented for reading, fields in the order they are sent.
    pub fn to_pretty(&self) -> String {
        serde_json::to_string_pretty(&Envelope {
            bigman: self.cleaned().fitted(),
        })
        .unwrap_or_default()
    }

    pub fn from_line(line: &str) -> serde_json::Result<Record> {
        Ok(serde_json::from_str::<Envelope<Record>>(line)?.bigman)
    }

    /// The syslog priority journald files it under: 6 for Info and every
    /// lifecycle record (a closing included, whatever the item's rating), 5 for
    /// Review, 4 for High.
    pub fn priority(&self) -> u8 {
        match self.event_severity() {
            Some(Severity::High) => 4,
            Some(Severity::Review) => 5,
            _ => 6,
        }
    }

    /// The severity of a timeline entry; None for every other kind.
    fn event_severity(&self) -> Option<Severity> {
        self.severity.filter(|_| self.kind == Kind::Event)
    }

    /// `severity` as journald's BIGMAN_SEVERITY carries it: timeline entries only.
    pub fn severity_str(&self) -> Option<&'static str> {
        self.event_severity().map(severity_str)
    }
}

/// How a closing record's summary names the decision: the words the app's
/// Decisions list uses (VERB_LABEL in crates/app/ui/src/design/attention.tsx),
/// lower-cased; a test keeps the two the same.
fn verb_words(verb: Verb) -> &'static str {
    match verb {
        Verb::MarkKnown => "recognised",
        Verb::Approve => "recognised",
        Verb::AcceptBaseline => "recognised the startup files",
        Verb::LeaveAsIs => "left as it is",
        Verb::Harden => "made the suggested change",
        Verb::Quarantine => "quarantined every flagged file",
        Verb::Looked => "marked as reviewed",
        Verb::NoLongerApplies => "no longer applies",
        Verb::Seen => "marked as seen, before this version",
        Verb::CarriedOver => "decided before this version",
        Verb::TakeBackMark => "took back Recognised",
        Verb::TakeBackApproval => "took back Recognised",
        Verb::RestoreBaseline => "took back Recognised on the startup files",
        Verb::SuggestAgain => "took back Leave as it is",
        Verb::UndoHardening => "undid the change",
        Verb::Restore => "restored a quarantined file",
        Verb::Reopen => "took back Mark as reviewed",
    }
}

/// The policy the samples' managed heartbeat has in force.
const SAMPLE_POLICY: &str = "[checks]\ncheck_updates = true\nwatch_downloads = true\n\n[notifications]\nfindings = true\n\n[export]\njournald = true\nevidence = \"full\"\n\n[contact]\nname = \"IT Security\"\nurl = \"https://intranet.example/security\"\n";

/// Fixed records, one per kind plus an event without the optional fields and
/// a settings change made by a policy, for integrators to test against. `bigman export sample` prints these and
/// tests/golden/export-sample.jsonl keeps a copy.
pub fn samples() -> Vec<Record> {
    let identity = Identity {
        host: "dev-laptop-17".into(),
        host_id: host_id(b"4c4c4544003910548052b4c04f4b4d32\n"),
        user: Some("alice".into()),
        uid: 1000,
        version: env!("CARGO_PKG_VERSION").into(),
        store_id: "9f3c2a7d51e04b86".into(),
    };
    let at = 1_795_096_931; // 2026-11-19T14:02:11Z
    let first = Event {
        id: 4812,
        at,
        source: SourceId::Skill,
        key: "skill:claude:/home/alice/.claude/skills/pdf-tools".into(),
        rule: Some("skill.runs-on-load".into()),
        severity: Severity::Review,
        summary: "A skill runs shell commands as soon as it is used: pdf-tools".into(),
        evidence: "/home/alice/.claude/skills/pdf-tools/SKILL.md:7\n  !`pdftotext -v`".into(),
        seen_before: 0,
        first_at: at,
        link: Some(Link::Report {
            id: "1795096931-skills-3a9e".into(),
        }),
    };
    let repeat = Event {
        id: 4813,
        at: at + 40,
        source: SourceId::Network,
        key: "net:firefox:151.101.0.0/16".into(),
        rule: None,
        severity: Severity::Info,
        summary: "Firefox connected to 151.101.1.69".into(),
        evidence: "firefox (pid 3120) → 151.101.1.69:443 tcp".into(),
        seen_before: 3,
        first_at: at - 86_400,
        link: None,
    };
    let preferences = Preferences {
        watch_projects: false,
        ..Preferences::default()
    };
    let export = ExportSettings {
        journald: true,
        ..ExportSettings::default()
    };
    let status = |name: &str, ok: bool, off: bool, why: Option<SkipReason>| SourceStatus {
        name: name.into(),
        label: crate::sources::label(name).into(),
        last_run: Some(at),
        ok,
        off,
        why,
        detail: String::new(),
    };
    let sources = [
        status("connections", true, false, None),
        status("denials", false, false, Some(SkipReason::PermissionDenied)),
        status("downloads", true, false, None),
        status("projects", true, true, None),
        status("export_journald", true, false, None),
    ];
    let unmanaged = Applied::default();
    let managed = Applied::from_read(
        std::path::Path::new(crate::policy::DEFAULT_PATH),
        true,
        crate::policy::Read::Text {
            sha256: crate::store::digest(SAMPLE_POLICY.as_bytes()),
            text: SAMPLE_POLICY.into(),
        },
        &crate::policy::Account {
            user: "alice".into(),
            home: "/home/alice".into(),
        },
    );
    let health = |interval_secs| Health {
        interval_secs,
        uptime_secs: 0,
        policy: &unmanaged,
        preferences: &preferences,
        export: &export,
        sources: &sources,
        last_event_id: Some(4811),
    };
    let heartbeat =
        Record::lifecycle(&identity, Kind::Heartbeat, at + 300, at + 300).with_health(&Health {
            uptime_secs: 7_500,
            last_event_id: Some(4813),
            policy: &managed,
            ..health(300)
        });
    // Mark as reviewed on the skill entry, then its Undo.
    let reviewed = Closing {
        id: 7,
        at: at + 680,
        source: first.source,
        key: first.key.clone(),
        verb: Verb::Looked,
        reopen: false,
        by: "alice".into(),
        through: first.id,
        subject: first.key.clone(),
    };
    let reopened = Closing {
        id: 8,
        at: at + 690,
        verb: Verb::Reopen,
        reopen: true,
        ..reviewed.clone()
    };
    let projects_off = super::changes(
        super::CHECKS,
        &Preferences::default(),
        &Preferences {
            watch_projects: false,
            ..Preferences::default()
        },
    );
    let updates_on = super::Change {
        by: By::Policy,
        ..super::changes(
            super::CHECKS,
            &Preferences {
                check_updates: false,
                ..Preferences::default()
            },
            &Preferences::default(),
        )
        .remove(0)
    };
    vec![
        Record::event(&first, &identity, EvidenceMode::Full),
        Record::event(&repeat, &identity, EvidenceMode::None),
        heartbeat,
        Record::lifecycle(&identity, Kind::Started, 17, at - 7_200)
            .with_health(&health(300))
            .with_previous(Some((at - 7_260, false))),
        Record::stopped(&identity, 18, at + 600, "signal"),
        Record::settings_changed(&identity, 19, at + 660, &projects_off[0]),
        Record::policy_changed(&identity, 21, at + 100, &unmanaged, &managed),
        Record::settings_changed(&identity, 22, at + 100, &updates_on),
        Record::source_changed(&identity, 20, at - 7_195, &sources[1]),
        Record::closing(&identity, 23, &reviewed, Some(&first)),
        Record::closing(&identity, 24, &reopened, Some(&first)),
        Record::test(&identity, (at + 720) * 1_000),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 1.
        assert_eq!(
            hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // Test case 2.
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Test case 6: a key longer than the block is hashed first.
        assert_eq!(
            hex(&hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn host_id_is_a_keyed_hash_of_the_trimmed_machine_id() {
        let id = host_id(b"4c4c4544003910548052b4c04f4b4d32\n").unwrap();
        assert_eq!(id.len(), 32);
        assert!(id
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_eq!(
            id,
            hex(&hmac_sha256(
                b"4c4c4544003910548052b4c04f4b4d32",
                HOST_ID_MESSAGE
            ))[..32]
        );
        assert_eq!(
            host_id(b"  4c4c4544003910548052b4c04f4b4d32 \n").unwrap(),
            id
        );
        assert!(
            !id.contains("4c4c4544"),
            "the machine ID itself never appears"
        );
        assert_eq!(host_id(b"\n"), None);
        assert_eq!(host_id(b""), None);
    }

    #[test]
    fn timestamps_are_utc_seconds_with_z() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_795_096_931), "2026-11-19T14:02:11Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(4_107_542_399), "2100-02-28T23:59:59Z");
        assert_eq!(rfc3339(4_107_542_400), "2100-03-01T00:00:00Z");
        assert_eq!(rfc3339(1_704_067_199), "2023-12-31T23:59:59Z");
    }

    #[test]
    fn evidence_is_cut_on_a_character_boundary() {
        let short = "x".repeat(EVIDENCE_CAP);
        assert_eq!(cap_evidence(&short), (short.clone(), false));
        // "é" is two bytes; 8191 ASCII bytes then "é" would end at 8193.
        let text = format!("{}é tail", "x".repeat(EVIDENCE_CAP - 1));
        let (cut, truncated) = cap_evidence(&text);
        assert!(truncated);
        assert_eq!(cut.len(), EVIDENCE_CAP - 1);
        assert!(cut.ends_with('x'));
        let emoji = "🦀".repeat(EVIDENCE_CAP); // 4 bytes each
        let (cut, truncated) = cap_evidence(&emoji);
        assert!(truncated && cut.len() == EVIDENCE_CAP && cut.chars().all(|c| c == '🦀'));
    }

    fn identity(host_id: Option<&str>) -> Identity {
        Identity {
            host: "dev-laptop-17".into(),
            host_id: host_id.map(String::from),
            user: Some("alice".into()),
            uid: 1000,
            version: "0.2.0".into(),
            store_id: "9f3c2a7d51e04b86".into(),
        }
    }

    fn event(severity: Severity, seen_before: u32, rule: Option<&str>) -> Event {
        Event {
            id: 7,
            at: 1_795_096_931,
            source: SourceId::Download,
            key: "download:/home/alice/Downloads/x".into(),
            rule: rule.map(String::from),
            severity,
            summary: "A file arrived in Downloads".into(),
            evidence: "line one\nline two".into(),
            seen_before,
            first_at: 1_795_000_000,
            link: None,
        }
    }

    #[test]
    fn an_event_record_has_every_field_the_contract_names() {
        let r = Record::event(
            &event(Severity::Review, 0, Some("download.desktop-file")),
            &identity(Some("0123456789abcdef0123456789abcdef")),
            EvidenceMode::Full,
        );
        let line = r.to_line();
        assert!(!line.contains('\n'), "one line per record");
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        let b = &v["bigman"];
        assert_eq!(v.as_object().unwrap().len(), 1, "everything under one key");
        assert_eq!(b["schema"], "bigman.event/1");
        assert_eq!(b["kind"], "event");
        assert_eq!(
            b["id"],
            "0123456789abcdef0123456789abcdef:1000:9f3c2a7d51e04b86:7"
        );
        assert_eq!(b["event_id"], 7);
        assert_eq!(b["at"], "2026-11-19T14:02:11Z");
        assert_eq!(b["first_at"], rfc3339(1_795_000_000));
        assert_eq!(b["host"], "dev-laptop-17");
        assert_eq!(b["user"], "alice");
        assert_eq!(b["uid"], 1000);
        assert_eq!(b["source"], "download");
        assert_eq!(b["rule"], "download.desktop-file");
        assert_eq!(
            (b["severity"].as_str(), b["level"].as_u64()),
            (Some("review"), Some(2))
        );
        assert_eq!(b["evidence"], "line one\nline two");
        assert_eq!(b["evidence_truncated"], false);
        assert_eq!(
            (b["first_seen"].as_bool(), b["seen_before"].as_u64()),
            (Some(true), Some(0))
        );
        assert!(b.get("link").is_none());
        assert_eq!(Record::from_line(&line).unwrap(), r);
        assert!(
            !line.contains("null"),
            "absent fields are omitted, never null"
        );
    }

    #[test]
    fn optional_fields_are_omitted_not_null() {
        let r = Record::event(
            &event(Severity::Info, 2, None),
            &identity(None),
            EvidenceMode::None,
        );
        let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
        let b = v["bigman"].as_object().unwrap();
        for absent in [
            "rule",
            "host_id",
            "evidence",
            "evidence_truncated",
            "link",
            "setting",
            "reason",
        ] {
            assert!(!b.contains_key(absent), "{absent} should be omitted");
        }
        assert_eq!(b["first_seen"], false);
        // Without a host ID the hostname keeps the id unique per machine.
        assert_eq!(b["id"], "dev-laptop-17:1000:9f3c2a7d51e04b86:7");
    }

    #[test]
    fn levels_and_priorities_follow_severity() {
        let id = identity(None);
        for (s, l, p) in [
            (Severity::Info, 1, 6),
            (Severity::Review, 2, 5),
            (Severity::High, 3, 4),
        ] {
            let r = Record::event(&event(s, 0, None), &id, EvidenceMode::Full);
            assert_eq!((r.level, r.priority()), (Some(l), p));
        }
        assert_eq!(Record::stopped(&id, 1, 0, "signal").priority(), 6);
    }

    #[test]
    fn long_evidence_is_capped_and_marked() {
        let mut e = event(Severity::High, 0, None);
        e.evidence = "é".repeat(EVIDENCE_CAP);
        let r = Record::event(&e, &identity(None), EvidenceMode::Full);
        assert_eq!(r.evidence_truncated, Some(true));
        assert_eq!(r.evidence.unwrap().len(), EVIDENCE_CAP);
    }

    #[test]
    fn lifecycle_ids_name_the_kind() {
        let id = identity(Some("ab"));
        assert_eq!(
            Record::stopped(&id, 18, 0, "request").id,
            "ab:1000:9f3c2a7d51e04b86:stopped:18"
        );
        let t = Record::test(&id, 1_795_096_931_250);
        assert_eq!(
            (t.id.as_str(), t.at.as_str()),
            (
                "ab:1000:9f3c2a7d51e04b86:test:1795096931250",
                "2026-11-19T14:02:11Z"
            )
        );
    }

    #[test]
    fn samples_match_the_golden_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/golden/export-sample.jsonl");
        let actual: String = samples().iter().map(|r| r.to_line() + "\n").collect();
        if std::env::var_os("BIGMAN_UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, &actual).unwrap();
        }
        let golden = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            golden == actual,
            "tests/golden/export-sample.jsonl is out of date; after an intentional change run \
             BIGMAN_UPDATE_GOLDEN=1 cargo test -p bigman-core export::record"
        );
        let kinds: Vec<Kind> = samples().iter().map(|r| r.kind).collect();
        for k in [
            Kind::Event,
            Kind::Heartbeat,
            Kind::Started,
            Kind::Stopped,
            Kind::SettingsChanged,
            Kind::SourceChanged,
            Kind::ItemClosed,
            Kind::ItemReopened,
            Kind::PolicyChanged,
            Kind::Test,
        ] {
            assert!(kinds.contains(&k), "{k:?} missing from the samples");
        }
    }

    #[test]
    fn samples_rate_each_rule_as_the_registry_does() {
        for r in samples().iter().filter(|r| r.kind == Kind::Event) {
            if let Some(rule) = &r.rule {
                let registered = crate::rules::get(rule).expect("a registered rule");
                assert_eq!(r.severity, Some(registered.severity), "{rule}");
            }
        }
    }

    #[test]
    fn a_pathological_record_is_shortened_to_fit_and_says_so() {
        let mut e = event(Severity::High, 0, Some("download.desktop-file"));
        // Control characters are escaped as Activity shows them (`\u{1}`, six
        // bytes, seven in JSON); quotes escape to two bytes.
        e.evidence = "\"".repeat(EVIDENCE_CAP);
        e.summary = "\u{1}".repeat(5_000) + "é" + &"x".repeat(40_000);
        e.key = "🦀".repeat(1_000);
        let r = Record::event(&e, &identity(Some("ab")), EvidenceMode::Full);
        let line = r.to_line();
        assert!(line.len() <= MAX_RECORD, "{} bytes", line.len());
        assert!(
            line.len() > MAX_RECORD - 64,
            "cut no more than needed: {}",
            line.len()
        );
        let back = Record::from_line(&line).unwrap();
        assert_eq!(back.evidence_truncated, Some(true));
        assert_eq!(back.truncated, Some(true));
        assert_eq!(back.evidence.as_deref(), Some(""), "evidence goes first");
        let summary = back.summary.unwrap();
        assert!(summary.starts_with("\\u{1}") && !summary.contains('\u{1}'));
        assert!(
            summary.len() < clean(&e.summary).len(),
            "the summary was cut"
        );
        assert_eq!(
            back.key.as_deref(),
            Some(e.key.as_str()),
            "the key is kept when that is enough"
        );

        // Then the key, on a character boundary.
        e.key = "🦀".repeat(30_000);
        let line = Record::event(&e, &identity(Some("ab")), EvidenceMode::Full).to_line();
        assert!(line.len() <= MAX_RECORD, "{} bytes", line.len());
        let back = Record::from_line(&line).unwrap();
        assert!(back.key.unwrap().chars().all(|c| c == '🦀'));
        assert_eq!(back.truncated, Some(true));
        let r = Record::event(&e, &identity(Some("ab")), EvidenceMode::Full);
        // An ordinary record is left alone, without the flag.
        let plain = Record::event(
            &event(Severity::Info, 0, None),
            &identity(None),
            EvidenceMode::Full,
        );
        assert_eq!(Record::from_line(&plain.to_line()).unwrap(), plain);
        assert!(!plain.to_line().contains("\"truncated\""));
        // The journal entry carrying it stays under the cap plus its few fields.
        let fields = super::super::journald::fields(&r);
        assert!(fields.iter().all(|(_, v)| !v.is_empty()));
        assert!(
            fields
                .iter()
                .map(|(k, v)| k.len() + v.len() + 2)
                .sum::<usize>()
                < MAX_RECORD + 200
        );
    }

    #[test]
    fn a_heartbeat_under_a_policy_with_thousands_of_stray_keys_still_fits() {
        // A policy file within the 64 KiB that is read, nearly all of it keys
        // this version does not know: each takes more room in a record than
        // in the file.
        let mut text = String::from("[export]\njournald = true\n[checks]\n");
        for n in 0..5_000 {
            text.push_str(&format!("k{n:04} = 1\n"));
        }
        assert!(text.len() < 64 * 1024);
        let policy = applied(
            crate::policy::DEFAULT_PATH,
            true,
            crate::policy::Read::Text {
                sha256: "ab".repeat(32),
                text,
            },
        );
        assert_eq!(policy.policy.unknown.len(), 5_000);
        let preferences = Preferences::default();
        let export = ExportSettings::default();
        let heartbeat = Record::lifecycle(&identity(Some("ab")), Kind::Heartbeat, 1, 1)
            .with_health(&Health {
                interval_secs: 300,
                uptime_secs: 1,
                policy: &policy,
                preferences: &preferences,
                export: &export,
                sources: &[],
                last_event_id: None,
            });
        assert!(heartbeat.to_line_unchecked().len() > MAX_RECORD);
        for record in [
            heartbeat,
            Record::policy_changed(&identity(Some("ab")), 2, 1, &Applied::default(), &policy),
        ] {
            let line = record.to_line();
            assert!(line.len() <= MAX_RECORD, "{} bytes", line.len());
            let back = Record::from_line(&line).unwrap();
            assert_eq!(back.truncated, Some(true), "says the list is not whole");
            let listed = back.policy_unknown.unwrap();
            assert!(
                listed.len() >= 1_250 && listed.len() < 5_000,
                "{} listed",
                listed.len()
            );
            assert_eq!(listed[0], "checks.k0000");
            // What a collector alerts on is all still there.
            assert_eq!(back.managed, Some(true));
            assert_eq!(back.policy_sha256, Some("ab".repeat(32)));
            assert!(back.summary.is_some_and(|s| !s.is_empty()));
            if back.kind == Kind::PolicyChanged {
                assert_eq!(back.locked.unwrap(), ["export.journald"]);
            }
        }
    }

    fn applied(path: &str, admin: bool, read: crate::policy::Read) -> Applied {
        Applied::from_read(
            std::path::Path::new(path),
            admin,
            read,
            &crate::policy::Account {
                user: "alice".into(),
                home: "/home/alice".into(),
            },
        )
    }

    fn text(t: &str) -> crate::policy::Read {
        crate::policy::Read::Text {
            sha256: "5".repeat(64),
            text: t.into(),
        }
    }

    fn beat(policy: &Applied) -> serde_json::Value {
        let (prefs, export) = (Preferences::default(), ExportSettings::default());
        let r =
            Record::lifecycle(&identity(Some("ab")), Kind::Heartbeat, 1, 1).with_health(&Health {
                interval_secs: 300,
                uptime_secs: 1,
                policy,
                preferences: &prefs,
                export: &export,
                sources: &[],
                last_event_id: None,
            });
        serde_json::from_str::<serde_json::Value>(&r.to_line()).unwrap()["bigman"].clone()
    }

    #[test]
    fn heartbeats_say_whether_a_policy_is_in_force_and_why_not() {
        use crate::policy::{PolicyError, Read, DEFAULT_PATH};
        let none = beat(&Applied::default());
        assert_eq!(none["managed"], false);
        for absent in [
            "policy_sha256",
            "policy_error",
            "policy_path",
            "policy_unknown",
            "policy_invalid",
        ] {
            assert!(none.get(absent).is_none(), "{absent}");
        }
        let managed = beat(&applied(
            DEFAULT_PATH,
            true,
            text("[checks]\nwatch_downloads = true\nwatch_all = true\n[export]\nheartbeat_secs = 1\n"),
        ));
        assert_eq!(managed["managed"], true);
        assert_eq!(managed["policy_sha256"], "5".repeat(64));
        assert_eq!(
            managed["policy_unknown"],
            serde_json::json!(["checks.watch_all"])
        );
        assert_eq!(
            managed["policy_invalid"],
            serde_json::json!(["export.heartbeat_secs"])
        );
        let refused = beat(&applied(
            DEFAULT_PATH,
            true,
            Read::Refused(PolicyError::Untrusted, "mode 0666".into()),
        ));
        assert_eq!(
            (
                refused["managed"].as_bool(),
                refused["policy_error"].as_str()
            ),
            (Some(false), Some("untrusted"))
        );
        assert!(refused.get("policy_sha256").is_none());
        let broken = beat(&applied(DEFAULT_PATH, true, text("[checks")));
        assert_eq!(broken["policy_error"], "invalid");
        // A file named with --policy-path is enforced but never managed, and named.
        let tried = beat(&applied(
            "/run/user/1000/p.toml",
            false,
            text("[checks]\nwatch_downloads = true\n"),
        ));
        assert_eq!(tried["managed"], false);
        assert!(tried.get("policy_sha256").is_none());
        assert_eq!(tried["policy_path"], "/run/user/1000/p.toml");
        // Even with no file there, the other path is named.
        let nothing = beat(&applied("/run/user/1000/none.toml", false, Read::Missing));
        assert_eq!(nothing["policy_path"], "/run/user/1000/none.toml");
    }

    #[test]
    fn a_policy_change_names_both_hashes_what_is_locked_and_whether_it_lowered() {
        use crate::policy::{PolicyError, Read, DEFAULT_PATH};
        let id = identity(Some("ab"));
        let none = Applied::default();
        let on = applied(
            DEFAULT_PATH,
            true,
            text("[checks]\nwatch_downloads = true\n[export]\njournald = true\n"),
        );
        let r = Record::policy_changed(&id, 3, 0, &none, &on);
        let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
        let b = &v["bigman"];
        assert_eq!(b["kind"], "policy_changed");
        assert!(b.get("from").is_none());
        assert_eq!(b["to"], "5".repeat(64));
        assert_eq!(
            b["locked"],
            serde_json::json!(["checks.watch_downloads", "export.journald"])
        );
        assert_eq!(
            (b["managed"].as_bool(), b["lowered"].as_bool()),
            (Some(true), Some(false))
        );
        assert_eq!(
            b["summary"],
            "Policy /etc/bigman/policy.toml is in force and locks 2 settings"
        );
        let gone = Record::policy_changed(&id, 4, 0, &on, &none);
        assert_eq!(gone.lowered, Some(true));
        assert!(gone.to.is_none() && gone.from.is_some());
        assert_eq!(gone.locked, Some(vec![]));
        assert_eq!(
            gone.summary.as_deref(),
            Some("Policy /etc/bigman/policy.toml was removed; the user's own settings apply again")
        );
        let bad = applied(
            DEFAULT_PATH,
            true,
            Read::Refused(PolicyError::Symlink, "x".into()),
        );
        let r = Record::policy_changed(&id, 5, 0, &on, &bad);
        assert_eq!(
            (r.lowered, r.policy_error, r.managed),
            (Some(true), Some(PolicyError::Symlink), Some(false))
        );
        assert_eq!(
            r.summary.as_deref(),
            Some("Policy /etc/bigman/policy.toml is not used: it is a symbolic link")
        );
    }

    #[test]
    fn a_settings_change_says_who_made_it() {
        let c = super::super::changes(
            super::super::CHECKS,
            &Preferences::default(),
            &Preferences {
                watch_downloads: false,
                ..Preferences::default()
            },
        )
        .remove(0);
        let user = Record::settings_changed(&identity(None), 1, 0, &c);
        assert_eq!(user.by, Some(By::User));
        assert_eq!(
            user.summary.as_deref(),
            Some("Changed checks.watch_downloads from true to false")
        );
        let policy = Record::settings_changed(
            &identity(None),
            2,
            0,
            &super::super::Change {
                by: By::Policy,
                ..c
            },
        );
        assert!(policy.to_line().contains("\"by\":\"policy\""));
        assert_eq!(
            policy.summary.as_deref(),
            Some("The policy changed checks.watch_downloads from true to false")
        );
    }

    #[test]
    fn source_changes_and_previous_stops_have_their_fields() {
        let id = identity(Some("ab"));
        let s = SourceStatus {
            name: "export_file".into(),
            label: "Sending records to a file".into(),
            last_run: None,
            ok: false,
            off: false,
            why: Some(SkipReason::PermissionDenied),
            detail: "denied".into(),
        };
        let r = Record::source_changed(&id, 5, 0, &s);
        let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
        let b = &v["bigman"];
        assert_eq!(
            (b["kind"].as_str(), b["name"].as_str()),
            (Some("source_changed"), Some("export_file"))
        );
        assert_eq!(
            (b["ok"].as_bool(), b["off"].as_bool(), b["why"].as_str()),
            (Some(false), Some(false), Some("permission_denied"))
        );
        assert_eq!(b["summary"], "Sending records to a file: not sending");
        assert!(
            b.get("detail").is_none(),
            "error text stays in the status, not the record"
        );
        let started = Record::lifecycle(&id, Kind::Started, 1, 100).with_previous(Some((40, true)));
        let v: serde_json::Value = serde_json::from_str(&started.to_line()).unwrap();
        assert_eq!(
            v["bigman"]["previous"],
            serde_json::json!({"at": "1970-01-01T00:00:40Z", "clean": true})
        );
        assert!(Record::lifecycle(&id, Kind::Started, 1, 100)
            .with_previous(None)
            .previous
            .is_none());
    }

    /// A GitHub token in the shape the redaction recognises (36 characters after ghp_).
    const TOKEN: &str = "ghp_A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8";

    #[test]
    fn a_secret_in_an_entry_never_reaches_a_record() {
        let mut e = event(Severity::High, 0, Some("download.desktop-file"));
        e.summary = format!("Script fetches with {TOKEN}");
        e.key = format!("download:https://x-access-token:{TOKEN}@example.org/a.sh");
        // The token straddles the 8 KiB cap: cutting first would leave most of
        // it, too short for the pattern to recognise.
        e.evidence = format!("{}GITHUB_TOKEN={TOKEN} curl", "x".repeat(EVIDENCE_CAP - 20));
        for r in [
            Record::event(&e, &identity(None), EvidenceMode::Full),
            Record::closing(
                &identity(None),
                1,
                &Closing {
                    id: 1,
                    at: 0,
                    source: e.source,
                    key: e.key.clone(),
                    verb: Verb::Looked,
                    reopen: false,
                    by: "alice".into(),
                    through: e.id,
                    subject: e.key.clone(),
                },
                Some(&e),
            ),
        ] {
            let line = r.to_line();
            assert!(!line.contains(&TOKEN[4..16]), "{line}");
            assert!(line.contains("[redacted"), "{line}");
            assert!(!r.to_pretty().contains(&TOKEN[4..16]));
        }
    }

    #[test]
    fn closings_say_who_decided_what_with_which_verb() {
        let id = identity(Some("ab"));
        let item = event(Severity::High, 2, Some("download.desktop-file"));
        let closing = Closing {
            id: 3,
            at: 1_795_096_931,
            source: SourceId::Download,
            key: item.key.clone(),
            verb: Verb::Looked,
            reopen: false,
            by: "alice".into(),
            through: 7,
            subject: item.key.clone(),
        };
        let r = Record::closing(&id, 12, &closing, Some(&item));
        let v: serde_json::Value = serde_json::from_str(&r.to_line()).unwrap();
        let b = &v["bigman"];
        assert_eq!(b["kind"], "item_closed");
        assert_eq!(b["id"], "ab:1000:9f3c2a7d51e04b86:item_closed:12");
        assert_eq!(b["at"], "2026-11-19T14:02:11Z");
        assert_eq!(
            (b["source"].as_str(), b["key"].as_str()),
            (Some("download"), Some(item.key.as_str()))
        );
        assert_eq!(
            (b["verb"].as_str(), b["by"].as_str(), b["user"].as_str()),
            (Some("looked"), Some("user"), Some("alice"))
        );
        assert_eq!(b["through_event_id"], 7);
        assert_eq!(
            (b["rule"].as_str(), b["severity"].as_str()),
            (Some("download.desktop-file"), Some("high"))
        );
        assert_eq!(
            b["summary"],
            "Closed by alice, marked as reviewed: A file arrived in Downloads"
        );
        assert!(b.get("level").is_none() && b.get("event_id").is_none());
        // Filed as a lifecycle record, not as the High finding it closes.
        assert_eq!(r.priority(), 6);
        let fields = super::super::journald::fields(&r);
        assert!(fields.iter().all(|(k, _)| *k != "BIGMAN_SEVERITY"));
        assert!(fields.contains(&("BIGMAN_KIND", "item_closed".into())));

        // Bigman's own closing of an item whose entries are gone, then a reopening.
        let gone = Closing {
            verb: Verb::NoLongerApplies,
            by: BY_BIGMAND.into(),
            ..closing.clone()
        };
        let r = Record::closing(&id, 13, &gone, None);
        assert_eq!(
            r.summary.as_deref(),
            Some("Closed by Bigman, no longer applies: download:/home/alice/Downloads/x")
        );
        assert_eq!((r.rule.as_ref(), r.severity), (None, None));
        assert_eq!(r.by, Some(By::Bigmand));
        let back = Closing {
            verb: Verb::TakeBackMark,
            reopen: true,
            ..closing
        };
        let r = Record::closing(&id, 14, &back, Some(&item));
        assert_eq!(r.kind, Kind::ItemReopened);
        assert_eq!(
            r.summary.as_deref(),
            Some("Reopened by alice, took back Recognised: A file arrived in Downloads")
        );
        assert_eq!(Record::from_line(&r.to_line()).unwrap(), r);
    }

    #[test]
    fn every_source_is_named_in_a_record_as_the_contract_spells_it() {
        for source in crate::model::ALL_SOURCES {
            let mut e = event(Severity::Info, 0, None);
            e.source = source;
            let v: serde_json::Value = serde_json::from_str(
                &Record::event(&e, &identity(None), EvidenceMode::None).to_line(),
            )
            .unwrap();
            assert_eq!(v["bigman"]["source"], source.as_str());
            assert_eq!(serde_json::to_value(source).unwrap(), source.as_str());
        }
        // docs/export.md lists every value a collector can see.
        let docs = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/export.md"),
        )
        .unwrap();
        let row = docs
            .lines()
            .find(|l| l.starts_with("| `source` | string | Always:"))
            .expect("the source row");
        for source in crate::model::ALL_SOURCES {
            assert!(
                row.contains(&format!("`{}`", source.as_str())),
                "docs/export.md does not list {}",
                source.as_str()
            );
        }
    }

    #[test]
    fn a_secret_in_policy_and_settings_records_is_redacted() {
        let id = identity(Some("ab"));
        let file = format!("/srv/export/{TOKEN}/events.jsonl");
        let change = super::super::Change {
            setting: "export.file".into(),
            from: None,
            to: Some(serde_json::Value::String(file.clone())),
            lowered: false,
            by: By::Policy,
        };
        let mut policy = Record::settings_changed(&id, 1, 0, &change);
        policy.policy_unknown = Some(vec![format!("contact.token={TOKEN}")]);
        policy.policy_path = Some(format!("/home/alice/{TOKEN}.toml"));
        let line = policy.to_line();
        assert!(!line.contains(&TOKEN[4..16]), "{line}");
        assert!(line.contains("[redacted"), "{line}");
    }

    #[test]
    fn closing_summaries_use_the_apps_words_for_each_decision() {
        let ui = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../app/ui/src/design/attention.tsx"),
        )
        .unwrap();
        let table = &ui[ui.find("export const VERB_LABEL").expect("VERB_LABEL")..];
        let table = &table[..table.find("};").unwrap()];
        for verb in crate::model::ALL_VERBS {
            let line = table
                .lines()
                .find(|l| l.trim_start().starts_with(&format!("{}:", verb.as_str())))
                .unwrap_or_else(|| panic!("VERB_LABEL has no {}", verb.as_str()));
            let label = line.split('"').nth(1).unwrap();
            let mut words = label.chars();
            let first = words.next().unwrap().to_lowercase().collect::<String>();
            assert_eq!(
                verb_words(verb),
                first + words.as_str(),
                "{}",
                verb.as_str()
            );
        }
    }
}
