//! Sending Bigman's records to an organization's log collector: the
//! `bigman.event/1` record (`record`), the two sinks (`journald`, `file`) and the
//! settings that turn them on. Nothing here leaves the computer by itself: the
//! sinks write to the local journal or a local file, and a collector the
//! organization runs picks them up. See docs/export.md.
pub mod file;
pub mod journald;
pub mod record;

use crate::{model::Severity, store::db::Db};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};
use ts_rs::TS;

pub use record::{Identity, Record, SCHEMA};

/// Whether records carry each entry's evidence.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EvidenceMode {
    /// Verbatim evidence, up to `record::EVIDENCE_CAP` bytes per record.
    #[default]
    Full,
    /// No `evidence` or `evidence_truncated` fields at all.
    None,
}

impl EvidenceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceMode::Full => "full",
            EvidenceMode::None => "none",
        }
    }
}

/// The shortest heartbeat interval accepted, in seconds.
pub const MIN_HEARTBEAT_SECS: u64 = 60;
/// The longest, so a missing heartbeat is noticed within a day.
pub const MAX_HEARTBEAT_SECS: u64 = 86_400;

/// Where Bigman's records go. Everything is off by default; turning any of it
/// on is a previewed action, or an administrator's policy, which the daemon
/// then announces to the person at the keyboard (`Daemon::refresh_policy`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
#[ts(export)]
pub struct ExportSettings {
    /// Write each record to the system journal over its native socket.
    pub journald: bool,
    /// Append each record as a JSON line to this file.
    pub file: Option<PathBuf>,
    /// Timeline entries below this severity are not sent, nor are the
    /// closings and reopenings of items rated below it. The other lifecycle
    /// records (heartbeat, started, stopped, settings changed) always are.
    pub min_severity: Severity,
    pub evidence: EvidenceMode,
    /// Seconds between heartbeat records.
    pub heartbeat_secs: u64,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            journald: false,
            file: None,
            min_severity: Severity::Info,
            evidence: EvidenceMode::Full,
            heartbeat_secs: 300,
        }
    }
}

impl ExportSettings {
    pub const KEY: &'static str = "export";

    /// The settings in effect: your stored choice under any policy lock.
    pub fn load(db: &Db) -> ExportSettings {
        crate::policy::overlay(
            EXPORT,
            &Self::stored(db),
            crate::policy::Applied::load(db).locks(),
        )
    }

    /// Your own choice as stored, which a policy lock does not overwrite.
    pub fn stored(db: &Db) -> ExportSettings {
        db.setting(Self::KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    /// Whether any sink is on.
    pub fn enabled(&self) -> bool {
        self.journald || self.file.is_some()
    }

    /// Refuses settings the forwarder could not honour.
    pub fn validate(&self) -> Result<()> {
        if !(MIN_HEARTBEAT_SECS..=MAX_HEARTBEAT_SECS).contains(&self.heartbeat_secs) {
            bail!(
                "The heartbeat interval must be between {MIN_HEARTBEAT_SECS} and {MAX_HEARTBEAT_SECS} seconds, not {}",
                self.heartbeat_secs
            );
        }
        if let Some(path) = &self.file {
            file::check_path(path)?;
        }
        Ok(())
    }

    /// Whether an entry of this severity is sent.
    pub fn sends(&self, severity: Severity) -> bool {
        severity >= self.min_severity
    }
}

/// `$XDG_STATE_HOME/bigman/export/events.jsonl`, i.e. `~/.local/state/…`.
pub fn default_file() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| crate::store::home().join(".local/state"))
        .join("bigman/export/events.jsonl")
}

/// Who made a change a record reports: the person at the keyboard (through
/// Setup, the tray, the CLI or a view's decision; the record's `user` is the
/// account), the administrator's policy file appearing, changing or going, or
/// Bigman itself (an open item it closed because it no longer applies).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    User,
    Policy,
    Bigmand,
}

/// One setting that changed, named as a policy file would name it
/// (`checks.watch_downloads`, `notifications.findings`, `export.journald`).
/// Values are as stored: booleans for switches, strings and numbers otherwise;
/// an unset value (no export file) is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub setting: String,
    pub from: Option<serde_json::Value>,
    pub to: Option<serde_json::Value>,
    /// The change reduces what is checked, shown or sent.
    pub lowered: bool,
    pub by: By,
}

/// The settings groups whose changes are recorded, and the prefix each gets.
pub const CHECKS: &str = "checks";
pub const NOTIFICATIONS: &str = "notifications";
pub const EXPORT: &str = "export";

/// Fields that change often and turn nothing down: a notification pause leaves
/// every entry in Activity and in the export.
const NOT_RECORDED: &[&str] = &["notifications.paused_until"];

fn present(v: &serde_json::Value) -> Option<serde_json::Value> {
    (!v.is_null()).then(|| v.clone())
}

fn severity_rank(v: &serde_json::Value) -> u8 {
    match v.as_str() {
        Some("high") => 3,
        Some("review") => 2,
        _ => 1,
    }
}

/// Whether going from `from` to `to` reduces what is checked, shown or sent:
/// a switch turned off, the export file cleared, `min_severity` raised,
/// evidence left out, or heartbeats further apart.
fn lowers(setting: &str, from: &serde_json::Value, to: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (setting, from, to) {
        (_, Value::Bool(a), Value::Bool(b)) => *a && !*b,
        ("export.min_severity", a, b) => severity_rank(b) > severity_rank(a),
        ("export.evidence", a, b) => b == "none" && a != "none",
        ("export.heartbeat_secs", a, b) => b.as_u64() > a.as_u64(),
        // A value cleared: the export file turned off.
        (_, a, Value::Null) => !a.is_null(),
        _ => false,
    }
}

/// Every field that differs between two values of one settings struct, in
/// name order. Works on the serialized form so a field added later is
/// recorded without touching this.
pub fn changes<T: Serialize>(group: &str, from: &T, to: &T) -> Vec<Change> {
    let (Ok(serde_json::Value::Object(a)), Ok(serde_json::Value::Object(b))) =
        (serde_json::to_value(from), serde_json::to_value(to))
    else {
        return vec![];
    };
    let mut keys: Vec<&String> = a.keys().collect();
    keys.extend(b.keys().filter(|k| !a.contains_key(*k)));
    keys.into_iter()
        .filter_map(|k| {
            let (x, y) = (
                a.get(k).unwrap_or(&serde_json::Value::Null),
                b.get(k).unwrap_or(&serde_json::Value::Null),
            );
            let setting = format!("{group}.{k}");
            (x != y && !NOT_RECORDED.contains(&setting.as_str())).then(|| Change {
                lowered: lowers(&setting, x, y),
                from: present(x),
                to: present(y),
                setting,
                by: By::User,
            })
        })
        .collect()
}

/// A destination for records. `send` delivers in order and stops at the first
/// failure, saying how many went out first, so the caller's cursor never skips
/// a record.
pub trait Sink: Send {
    fn send(&mut self, records: &[Record]) -> std::result::Result<(), Partial>;
    /// How many more records the sink takes now without the receiver dropping
    /// any; the rest wait for a later pass. None: no such limit.
    fn room(&mut self) -> Option<usize> {
        None
    }
}

/// A send that stopped part way.
#[derive(Debug)]
pub struct Partial {
    /// Records delivered before the failure.
    pub sent: usize,
    pub error: anyhow::Error,
}

/// How far one sink has got, kept in the settings table as
/// `export.cursor.<sink>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// The socket or file the positions belong to; another target starts afresh.
    pub target: String,
    /// The last timeline entry sent (or skipped by `min_severity`).
    pub events: i64,
    /// The last queued lifecycle record sent.
    pub records: i64,
}

impl Cursor {
    fn key(sink: &str) -> String {
        format!("export.cursor.{sink}")
    }

    pub fn load(db: &Db, sink: &str) -> Option<Cursor> {
        db.setting(&Self::key(sink))
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
    }

    pub fn save(&self, db: &Db, sink: &str) -> Result<()> {
        db.set_setting(&Self::key(sink), &serde_json::to_string(self)?)
    }

    pub fn clear(db: &Db, sink: &str) -> Result<()> {
        db.delete_setting(&Self::key(sink))
    }

    /// At the newest entry and record: a sink turned on gets no history.
    pub fn from_now(db: &Db, target: &str) -> Result<Cursor> {
        Ok(Cursor {
            target: target.into(),
            events: db.last_event_id()?.unwrap_or(0),
            records: db.last_export_id()?,
        })
    }
}

/// This event store's random id, made on first use. It keeps record ids unique
/// when Bigman's data is deleted and event numbers start again from 1.
pub fn store_id(db: &Db) -> Result<String> {
    const KEY: &str = "export.store_id";
    if let Some(id) = db.setting(KEY)?.filter(|id| !id.is_empty()) {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..16].to_string();
    db.set_setting(KEY, &id)?;
    Ok(id)
}

/// The sinks, in the order they are listed. A sink's source status is named
/// `export_<sink>`.
pub const SINKS: [&str; 2] = ["journald", "file"];

/// The status name of a sink, as Setup's source list and the heartbeat show it.
pub fn status_name(sink: &str) -> &'static str {
    match sink {
        "journald" => "export_journald",
        _ => "export_file",
    }
}

/// Where a sink writes when it is on.
pub fn sink_target(sink: &str, settings: &ExportSettings) -> Option<String> {
    match sink {
        "journald" => settings
            .journald
            .then(|| journald::socket_path().display().to_string()),
        "file" => settings.file.as_deref().map(|p| p.display().to_string()),
        _ => None,
    }
}

/// The export settings and how each sink is doing, for Setup and
/// `bigman export status`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ExportStatus {
    pub settings: ExportSettings,
    /// The file a file sink uses unless another is chosen.
    pub default_file: PathBuf,
    /// The sinks that are on.
    pub sinks: Vec<SinkStatus>,
    /// The policy file that fixes export settings and which ones, when one
    /// does: export may be on, or sending what it sends, because an
    /// organization set it so and not because you did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fixed_by: Option<FixedBy>,
}

/// The export settings a policy file fixes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct FixedBy {
    /// The policy file.
    pub path: PathBuf,
    /// It is the administrator's file, /etc/bigman/policy.toml; false for a
    /// file being tried with `bigmand --policy-path`.
    pub managed: bool,
    /// The fixed settings by dotted name (`export.journald`), with the value
    /// each is fixed at.
    #[ts(type = "Record<string, unknown>")]
    pub settings: BTreeMap<String, serde_json::Value>,
    /// Who to ask, when the file says.
    pub contact: crate::policy::Contact,
}

impl FixedBy {
    /// What the policy as applied fixes about export; None when nothing.
    pub fn from_policy(applied: &crate::policy::Applied) -> Option<FixedBy> {
        let settings: BTreeMap<String, serde_json::Value> = applied
            .locks()
            .iter()
            .filter(|(key, _)| key.starts_with("export."))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        (!settings.is_empty()).then(|| FixedBy {
            path: applied.path.clone(),
            managed: applied.managed(),
            settings,
            contact: applied.policy.contact.clone(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct SinkStatus {
    /// `journald` or `file`.
    pub name: String,
    pub label: String,
    /// The journal socket or the file.
    pub target: String,
    /// False while sending fails; records wait and are retried.
    pub ok: bool,
    /// The last failure, verbatim.
    pub last_error: Option<String>,
    /// When a record last reached it.
    pub last_sent: Option<u64>,
    /// When the next attempt is due after a failure.
    pub retry_at: Option<u64>,
    /// The last timeline entry it has (or that was skipped by `min_severity`).
    pub cursor: Option<i64>,
    /// Timeline entries after the cursor, not yet sent or skipped.
    pub pending: u64,
}

/// What `bigman export test` did at one sink.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct SinkResult {
    pub name: String,
    pub target: String,
    pub ok: bool,
    /// The record's id when sent, or the error verbatim.
    pub detail: String,
}

fn severity_words(s: Severity) -> &'static str {
    match s {
        Severity::Info => "every Activity entry",
        Severity::Review => "each Activity entry rated Review or High",
        Severity::High => "each Activity entry rated High",
    }
}

fn interval_words(secs: u64) -> String {
    if secs.is_multiple_of(3_600) {
        match secs / 3_600 {
            1 => "every hour".into(),
            n => format!("every {n} hours"),
        }
    } else if secs.is_multiple_of(60) {
        match secs / 60 {
            1 => "every minute".into(),
            n => format!("every {n} minutes"),
        }
    } else {
        format!("every {secs} seconds")
    }
}

/// What is written and where under `s`, to follow "Bigman writes": "every
/// Activity entry with its evidence, and a heartbeat every 5 minutes, to the
/// system journal". Empty when no sink is on.
pub fn sent(s: &ExportSettings) -> String {
    if !s.enabled() {
        return String::new();
    }
    format!(
        "{} {}, and a heartbeat {}, to {}",
        severity_words(s.min_severity),
        match s.evidence {
            EvidenceMode::Full => "with its evidence",
            EvidenceMode::None => "without its evidence",
        },
        interval_words(s.heartbeat_secs),
        destinations(s)
    )
}

/// Whether going from `old` to `new` sends more, or somewhere else: a sink
/// turned on or pointed at another place, a lower `min_severity`, or evidence
/// included where it was left out. False while nothing is sent under `new`.
pub fn widens(old: &ExportSettings, new: &ExportSettings) -> bool {
    new.enabled()
        && (SINKS.iter().any(|sink| {
            let now = sink_target(sink, new);
            now.is_some() && now != sink_target(sink, old)
        }) || new.min_severity < old.min_severity
            || (old.evidence == EvidenceMode::None && new.evidence == EvidenceMode::Full))
}

/// The destinations in a sentence: "the system journal and /home/…/events.jsonl".
pub fn destinations(s: &ExportSettings) -> String {
    let mut parts = vec![];
    if s.journald {
        parts.push("the system journal".to_string());
    }
    if let Some(f) = &s.file {
        parts.push(f.display().to_string());
    }
    parts.join(" and ")
}

/// The records written besides Activity entries and heartbeats, one sentence
/// per kind (item_closed and item_reopened; settings_changed and
/// policy_changed; started and stopped; source_changed; test), with what each
/// carries. The export preview shows this; `record::Kind` is the list it must cover.
pub const OTHER_RECORDS: &str = "An entry that is sent being closed or reopened: by which account, with which choice, and the entry's sentence. A change to a setting or to your organization's policy: the setting, its old and new value (the export file's path among them) and whether you, the policy or Bigman made it. Bigman starting or stopping, with when and how it last stopped. A check or a destination that stops or starts working. A test record when you run bigman export test.";

/// What every record carries about the computer and the account (`host`,
/// `host_id`, `user`, `uid`, `version`, `store_id`).
pub const ON_EVERY_RECORD: &str = "This computer's hostname and an ID derived from its machine ID (never the machine ID itself), your account name and user ID, Bigman's version, and a random ID for Bigman's data on this computer.";

/// What a heartbeat says besides that.
pub const IN_EACH_HEARTBEAT: &str = "That Bigman is running and for how long, which checks are on, whether each check and destination is working, these export settings, the newest entry's number, and which policy is in force.";

/// What records can contain, in a sentence, with and without evidence.
pub fn contents(evidence: EvidenceMode) -> &'static str {
    match evidence {
        EvidenceMode::Full => "Records can contain file paths (and so user and project names), file hashes, program names and command lines, network and web addresses, package names and, in the evidence, the lines of scripts, launchers and configuration files Bigman flagged. Passwords, tokens and keys Bigman recognises are replaced by a marker first.",
        EvidenceMode::None => "Records can contain file paths (and so user and project names), file hashes, program names, network and web addresses and package names, in their one-line summaries and in the keys that name each entry; evidence is left out.",
    }
}

/// The preview of a change to the export settings. `sample` is a real record
/// as the new settings would send it: the newest entry, or a heartbeat when
/// there is none yet.
pub fn plan(
    current: &ExportSettings,
    new: &ExportSettings,
    sample: Option<&Record>,
) -> Result<crate::actions::ActionPlan> {
    use crate::actions::{ActionPlan, PlanFact};
    new.validate()?;
    if let Some(f) = &new.file {
        file::check_dir(f)?;
    }
    if current == new {
        bail!("Nothing would change: these are the current export settings.");
    }
    let fact = |label: &str, value: String| PlanFact {
        label: label.into(),
        value,
    };
    let undo = Some("Undo puts the previous settings back.".to_string());
    if !current.enabled() && !new.enabled() {
        return Ok(ActionPlan {
            title: "Change export settings".into(),
            verb: "Save".into(),
            summary: "Export stays off and nothing is sent. These settings apply when you turn on the system journal or a file.".into(),
            details: String::new(),
            undo,
            careful: false,
            facts: vec![],
            note: None,
            details_label: None,
            fingerprint: None,
        });
    }
    if !new.enabled() {
        return Ok(ActionPlan {
            title: "Stop sending Bigman's records".into(),
            verb: "Stop sending".into(),
            summary: format!(
                "Bigman stops writing records to {}. One last record saying so is written first. Records already written stay where they are.",
                destinations(current)
            ),
            details: String::new(),
            undo,
            careful: false,
            facts: vec![],
            note: None,
            details_label: None,
            fingerprint: None,
        });
    }
    let starting = !current.enabled();
    let summary = format!(
        "Bigman writes {}, and a heartbeat {}, to {}. It also writes a record when one of those entries is closed or reopened, when a setting or your organization's policy changes, when Bigman starts or stops, and when a check or a destination stops or starts working. Every record names this computer and your account. A log collector your organization runs, such as a Wazuh agent, can forward them from there; Bigman itself sends nothing over the network.\n\n{} Bigman runs as you, so you can turn this off or stop Bigman at any time; turning it off is itself written as a record.",
        severity_words(new.min_severity),
        interval_words(new.heartbeat_secs),
        destinations(new),
        contents(new.evidence)
    );
    let mut facts = vec![fact(
        "System journal",
        if new.journald {
            format!(
                "On, through {} as SYSLOG_IDENTIFIER=bigman",
                journald::socket_path().display()
            )
        } else {
            "Off".into()
        },
    )];
    facts.push(fact(
        "File",
        match &new.file {
            Some(f) => format!(
                "{}, mode 0600 in a 0700 folder; a new file every {} MiB, {} kept",
                f.display(),
                file::MAX_BYTES / (1024 * 1024),
                file::KEEP
            ),
            None => "Off".into(),
        },
    ));
    facts.push(fact(
        "Entries sent",
        match new.min_severity {
            Severity::Info => "All: Info, Review and High".into(),
            Severity::Review => "Review and High; Info entries are not sent".into(),
            Severity::High => "High only".into(),
        },
    ));
    facts.push(fact(
        "Evidence",
        match new.evidence {
            EvidenceMode::Full => format!(
                "Included, up to {} KiB per entry",
                record::EVIDENCE_CAP / 1024
            ),
            EvidenceMode::None => "Left out".into(),
        },
    ));
    facts.push(fact("Heartbeat", {
        let mut w = interval_words(new.heartbeat_secs);
        w[..1].make_ascii_uppercase();
        w
    }));
    facts.push(fact("In each heartbeat", IN_EACH_HEARTBEAT.into()));
    facts.push(fact("Other records", OTHER_RECORDS.into()));
    facts.push(fact("On every record", ON_EVERY_RECORD.into()));
    let (details, details_label) = match sample {
        Some(r) => (
            r.to_pretty(),
            Some(if r.kind == record::Kind::Event {
                "Your newest Activity entry as it would be sent (one line of JSON, shown indented)"
                    .to_string()
            } else {
                "A heartbeat as it would be sent (one line of JSON, shown indented)".to_string()
            }),
        ),
        None => (String::new(), None),
    };
    Ok(ActionPlan {
        title: if starting {
            "Send Bigman's records to a log collector".into()
        } else {
            "Change what Bigman sends".into()
        },
        verb: if starting {
            "Start sending".into()
        } else {
            "Save".into()
        },
        summary,
        details,
        undo,
        careful: false,
        facts,
        note: starting.then(|| {
            "Sending starts with the next entry; earlier Activity is not sent.".to_string()
        }),
        details_label,
        fingerprint: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{notify::NotificationSettings, sources::Preferences};

    #[test]
    fn defaults_send_nothing_and_old_settings_load() {
        let s = ExportSettings::default();
        assert!(!s.enabled());
        assert_eq!(s.heartbeat_secs, 300);
        assert_eq!(s.min_severity, Severity::Info);
        assert_eq!(s.evidence, EvidenceMode::Full);
        // A stored value missing newer fields keeps their defaults.
        let partial: ExportSettings = serde_json::from_str(r#"{"journald":true}"#).unwrap();
        assert!(partial.journald && partial.heartbeat_secs == 300);
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"journald":false,"file":null,"min_severity":"info","evidence":"full","heartbeat_secs":300}"#
        );
    }

    #[test]
    fn without_evidence_the_preview_still_names_hashes_and_keys() {
        // Every record's `key` stays when evidence is left out, and some keys
        // are a path or a hash: `download:<path or sha256>`,
        // `skill:<skill>:<tree hash>`. The preview must not say less.
        let none = contents(EvidenceMode::None);
        assert!(none.contains("file hashes"), "{none}");
        assert!(none.contains("keys"), "{none}");
    }

    #[test]
    fn validation_bounds_the_heartbeat_and_wants_an_absolute_file() {
        let ok = ExportSettings::default();
        assert!(ok.validate().is_ok());
        for secs in [0, 59, 86_401] {
            let s = ExportSettings {
                heartbeat_secs: secs,
                ..Default::default()
            };
            assert!(s.validate().is_err(), "{secs}");
        }
        let relative = ExportSettings {
            file: Some("events.jsonl".into()),
            ..Default::default()
        };
        assert!(relative.validate().is_err());
    }

    #[test]
    fn widening_is_a_sink_on_a_lower_floor_or_evidence_included() {
        let off = ExportSettings::default();
        let on = ExportSettings {
            journald: true,
            min_severity: Severity::Review,
            evidence: EvidenceMode::None,
            ..off.clone()
        };
        assert!(widens(&off, &on), "a sink turned on");
        assert!(!widens(&on, &on));
        assert!(!widens(&on, &off), "turning it off sends less");
        let with_file = ExportSettings {
            file: Some("/home/alice/e.jsonl".into()),
            ..on.clone()
        };
        assert!(widens(&on, &with_file), "a second sink");
        let other_file = ExportSettings {
            file: Some("/home/alice/other.jsonl".into()),
            ..on.clone()
        };
        assert!(widens(&with_file, &other_file), "another place");
        assert!(!widens(&with_file, &on), "a sink turned off");
        let all = ExportSettings {
            min_severity: Severity::Info,
            ..on.clone()
        };
        assert!(widens(&on, &all) && !widens(&all, &on), "the floor lowered");
        let evidence = ExportSettings {
            evidence: EvidenceMode::Full,
            ..on.clone()
        };
        assert!(widens(&on, &evidence) && !widens(&evidence, &on));
        let slower = ExportSettings {
            heartbeat_secs: 600,
            ..on.clone()
        };
        assert!(!widens(&on, &slower) && !widens(&slower, &on));
        // While nothing is sent, nothing is sent more.
        let off_wider = ExportSettings {
            min_severity: Severity::Info,
            evidence: EvidenceMode::Full,
            ..off.clone()
        };
        assert!(!widens(
            &ExportSettings {
                min_severity: Severity::High,
                evidence: EvidenceMode::None,
                ..off.clone()
            },
            &off_wider
        ));
        assert_eq!(sent(&off), "");
        assert_eq!(
            sent(&on),
            "each Activity entry rated Review or High without its evidence, and a heartbeat every 5 minutes, to the system journal"
        );
        assert_eq!(
            sent(&ExportSettings {
                file: Some("/home/alice/e.jsonl".into()),
                ..all
            }),
            "every Activity entry without its evidence, and a heartbeat every 5 minutes, to the system journal and /home/alice/e.jsonl"
        );
    }

    #[test]
    fn severity_filter_compares_in_order() {
        let s = ExportSettings {
            min_severity: Severity::Review,
            ..Default::default()
        };
        assert!(!s.sends(Severity::Info));
        assert!(s.sends(Severity::Review) && s.sends(Severity::High));
    }

    #[test]
    fn changes_name_each_field_with_typed_values_and_say_when_they_lower() {
        use serde_json::json;
        let a = Preferences::default();
        let b = Preferences {
            watch_downloads: false,
            ..a.clone()
        };
        assert_eq!(
            changes(CHECKS, &a, &b),
            vec![Change {
                setting: "checks.watch_downloads".into(),
                from: Some(json!(true)),
                to: Some(json!(false)),
                lowered: true,
                by: By::User,
            }]
        );
        assert!(
            !changes(CHECKS, &b, &a)[0].lowered,
            "turning a check on raises"
        );
        let a = ExportSettings::default();
        let b = ExportSettings {
            file: Some("/home/alice/events.jsonl".into()),
            min_severity: Severity::High,
            heartbeat_secs: 600,
            evidence: EvidenceMode::None,
            ..a.clone()
        };
        let c = changes(EXPORT, &a, &b);
        let view: Vec<(
            &str,
            Option<serde_json::Value>,
            Option<serde_json::Value>,
            bool,
        )> = c
            .iter()
            .map(|c| (c.setting.as_str(), c.from.clone(), c.to.clone(), c.lowered))
            .collect();
        assert_eq!(
            view,
            [
                (
                    "export.evidence",
                    Some(json!("full")),
                    Some(json!("none")),
                    true
                ),
                (
                    "export.file",
                    None,
                    Some(json!("/home/alice/events.jsonl")),
                    false
                ),
                (
                    "export.heartbeat_secs",
                    Some(json!(300)),
                    Some(json!(600)),
                    true
                ),
                (
                    "export.min_severity",
                    Some(json!("info")),
                    Some(json!("high")),
                    true
                ),
            ]
        );
        // Every one of those reverses into a change that does not lower.
        assert!(
            changes(EXPORT, &b, &a)
                .iter()
                .all(|c| c.lowered == (c.setting == "export.file")),
            "clearing the file lowers"
        );
        let other_file = ExportSettings {
            file: Some("/home/alice/other.jsonl".into()),
            ..b.clone()
        };
        assert!(
            !changes(EXPORT, &b, &other_file)[0].lowered,
            "a new path is not less"
        );
        let journal = ExportSettings {
            journald: true,
            ..a.clone()
        };
        assert!(changes(EXPORT, &journal, &a)[0].lowered);
        assert!(changes(EXPORT, &a, &a).is_empty());
    }

    #[test]
    fn a_notification_pause_is_not_a_change_but_a_category_is() {
        let a = NotificationSettings::default();
        let paused = NotificationSettings {
            paused_until: Some(5_000),
            ..a.clone()
        };
        assert!(changes(NOTIFICATIONS, &a, &paused).is_empty());
        let quiet = NotificationSettings {
            findings: false,
            ..a.clone()
        };
        assert_eq!(
            changes(NOTIFICATIONS, &a, &quiet)[0].setting,
            "notifications.findings"
        );
    }

    fn sample() -> Record {
        record::samples().remove(0)
    }

    #[test]
    fn turning_on_previews_destinations_facts_and_the_sample() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("state/bigman/export/events.jsonl");
        let on = ExportSettings {
            journald: true,
            file: Some(file.clone()),
            ..Default::default()
        };
        let p = plan(&ExportSettings::default(), &on, Some(&sample())).unwrap();
        assert_eq!(
            (p.title.as_str(), p.verb.as_str()),
            ("Send Bigman's records to a log collector", "Start sending")
        );
        assert!(
            p.summary.starts_with(&format!(
                "Bigman writes every Activity entry, and a heartbeat every 5 minutes, to the system journal and {}.",
                file.display()
            )),
            "{}",
            p.summary
        );
        assert!(p.summary.contains("lines of scripts"));
        // Everything that is written is named: each record kind, and what
        // every record says about the computer and the account.
        let fact = |label: &str| {
            p.facts
                .iter()
                .find(|f| f.label == label)
                .map(|f| f.value.as_str())
                .unwrap_or_default()
        };
        for said in [
            "closed or reopened",
            "which account",
            "setting",
            "policy",
            "starting or stopping",
            "stops or starts working",
            "bigman export test",
        ] {
            assert!(fact("Other records").contains(said), "{said}");
        }
        for said in [
            "hostname",
            "machine ID",
            "account name",
            "user ID",
            "version",
            "ID for Bigman's data",
        ] {
            assert!(fact("On every record").contains(said), "{said}");
        }
        assert!(fact("In each heartbeat").contains("which checks are on"));
        // No wildcard: a new kind of record does not compile until the
        // preview says it is written.
        let shown = format!("{} {}", p.summary, fact("Other records"));
        for r in record::samples() {
            use record::Kind;
            let said = match r.kind {
                Kind::Event => "every Activity entry",
                Kind::Heartbeat => "a heartbeat every 5 minutes",
                Kind::Started | Kind::Stopped => "Bigman starting or stopping",
                Kind::SettingsChanged => "A change to a setting",
                Kind::PolicyChanged => "your organization's policy",
                Kind::SourceChanged => "A check or a destination that stops or starts working",
                Kind::ItemClosed | Kind::ItemReopened => "being closed or reopened",
                Kind::Test => "A test record",
            };
            assert!(shown.contains(said), "{:?}: {said}", r.kind);
        }
        for said in [
            "closed or reopened",
            "policy changes",
            "starts or stops",
            "names this computer and your account",
            "command lines",
        ] {
            assert!(p.summary.contains(said), "{said}: {}", p.summary);
        }
        let facts: Vec<(&str, &str)> = p
            .facts
            .iter()
            .map(|f| (f.label.as_str(), f.value.as_str()))
            .collect();
        assert!(
            facts.contains(&("Evidence", "Included, up to 8 KiB per entry")),
            "{facts:?}"
        );
        assert!(
            facts.contains(&("Heartbeat", "Every 5 minutes")),
            "{facts:?}"
        );
        assert!(facts
            .iter()
            .any(|(l, v)| *l == "File" && v.contains("mode 0600") && v.contains("10 MiB, 3 kept")));
        assert!(facts
            .iter()
            .any(|(l, v)| *l == "System journal" && v.contains("SYSLOG_IDENTIFIER=bigman")));
        // The sample is the exact record, indented, its fields in the order sent.
        assert_eq!(Record::from_line(&p.details).unwrap(), sample());
        assert!(p.details.find("\"schema\"").unwrap() < p.details.find("\"at\"").unwrap());
        assert!(p
            .details_label
            .unwrap()
            .starts_with("Your newest Activity entry"));
        assert!(p.note.unwrap().contains("earlier Activity is not sent"));
        assert!(p.undo.is_some());
    }

    #[test]
    fn reducing_and_turning_off_say_what_changes() {
        let on = ExportSettings {
            journald: true,
            ..Default::default()
        };
        let less = ExportSettings {
            min_severity: Severity::High,
            evidence: EvidenceMode::None,
            heartbeat_secs: 3_600,
            ..on.clone()
        };
        let p = plan(&on, &less, None).unwrap();
        assert_eq!(
            (p.title.as_str(), p.verb.as_str()),
            ("Change what Bigman sends", "Save")
        );
        assert!(p.summary.starts_with("Bigman writes each Activity entry rated High, and a heartbeat every hour, to the system journal."), "{}", p.summary);
        assert!(p.summary.contains("evidence is left out"));
        assert!(p.note.is_none() && p.details.is_empty());
        let still_off = ExportSettings {
            evidence: EvidenceMode::None,
            ..Default::default()
        };
        let p = plan(&ExportSettings::default(), &still_off, None).unwrap();
        assert_eq!(p.verb, "Save");
        assert!(p.summary.starts_with("Export stays off"), "{}", p.summary);
        let off = plan(&on, &ExportSettings::default(), None).unwrap();
        assert_eq!(off.verb, "Stop sending");
        assert!(off
            .summary
            .contains("stops writing records to the system journal"));
        assert!(plan(&on, &on, None)
            .unwrap_err()
            .to_string()
            .starts_with("Nothing would change"));
        let bad = ExportSettings {
            heartbeat_secs: 10,
            ..on.clone()
        };
        assert!(plan(&on, &bad, None).is_err());
    }
}
