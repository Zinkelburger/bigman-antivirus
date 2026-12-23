//! The contract between `bigmand` and its clients (CLI, desktop app, native host).
//!
//! Transport: a Unix stream socket in `$XDG_RUNTIME_DIR/bigman/`, mode 0600, with the
//! peer uid checked by the server. Framing: one JSON object per line, at most
//! `MAX_FRAME` bytes. A client sends `ClientFrame`s and reads `ServerFrame`s.
pub mod client;

use crate::{
    actions::{Action, ActionOutcome, ActionPlan},
    checks::{
        canary::{CanaryState, Health as MonitorHealth},
        doctor::{SignatureState, ToolState},
        hardening::HardeningReview,
        receipt::Receipt,
        respawn::{Program, Stops},
        running::RunningItem,
        scan::{Quarantined, ScanItem},
        setup::ToolGroup,
        skills::SkillItem,
    },
    export::{ExportStatus, SinkResult},
    model::{
        Attention, Event, OpenItem, PastDecision, Report, Sample, SampleSeries, SourceId,
        TrafficReport,
    },
    notify::NotificationSettings,
    policy::PolicyStatus,
    rules::RuleInfo,
    sources::{NetworkSnapshot, Preferences, SourceStatus},
    usage::{UsageEntry, UsageLog},
};
use anyhow::{bail, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    io::{BufRead, Read, Write},
    path::PathBuf,
};
use ts_rs::TS;

/// Largest accepted frame. Reports with full evidence stay well below this.
pub const MAX_FRAME: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Request {
    Health,
    /// Stops bigmand cleanly. Whatever started it (the app, the service manager
    /// at login) starts it again next time.
    Shutdown,
    /// Protection state for the Overview tiles. Read-only and fast.
    Status,
    /// Run the read-only security checkup and save its report.
    Doctor,
    /// Passwords and tokens in plain files in your home folder and projects:
    /// where they are and what kind, never what they are.
    Secrets,
    /// Settings you could change to harden this computer. Read-only; not saved.
    Hardening,
    /// Most recent reports first, as history summaries (full evidence via the report id).
    History {
        limit: u32,
    },
    /// One saved report with its full evidence.
    Report {
        id: String,
    },
    // Checks. Each saves and returns a report; closing the connection cancels it.
    Scan {
        path: PathBuf,
    },
    UpdateSignatures,
    Pdf {
        path: PathBuf,
    },
    /// Any file, folder or HTTPS URL, with the inspector chosen from the target.
    InspectAny {
        target: String,
    },
    /// An installer script by local path or HTTPS URL.
    Inspect {
        target: String,
    },
    Packages {
        path: PathBuf,
    },
    /// What a project folder could run on open: IDE tasks, direnv, devcontainers,
    /// git hooks, AI-tool settings and CI workflows.
    RepoCheck {
        path: PathBuf,
    },
    /// A lockfile's non-registry sources, missing hashes and install hooks; with
    /// `against`, only what changed since that older copy.
    Lockfile {
        path: PathBuf,
        against: Option<PathBuf>,
    },
    Changes,
    /// Installed skills and plugins for Claude Code, OpenCode and Codex, with
    /// what each runs without asking and whether you recognise it.
    Skills,
    /// The skills and plugins an inventory report listed, with their files.
    SkillItems {
        report: String,
    },
    /// The running system looked at more than one way: processes, kernel modules
    /// and sockets that one view shows and another does not, programs running
    /// from memory or deleted files, packet access, BPF programs and watchers of
    /// credential folders.
    Running,
    /// The rows a Running system report listed, with what you said you recognise.
    RunningItems {
        report: String,
    },
    /// Your programs, each with whether Bigman will stop it for Stop and watch.
    Programs,
    /// Stop and watch: the watches running now, and stopped programs that can be
    /// started again.
    Stops,
    /// Where packages come from: signatures, transport, key scope, priority
    /// overrides and personal or third-party repositories.
    PackageSources,
    /// Pending security updates from the distribution's data (fetches public data).
    Advisories {
        refresh: bool,
        offline: bool,
    },
    /// `lynis`, `osv` (project path) or `osquery`.
    Audit {
        tool: String,
        path: PathBuf,
    },
    Yara {
        rules: PathBuf,
        target: PathBuf,
    },
    CanaryTest {
        id: String,
    },
    // Inventories.
    ScanItems {
        report: String,
    },
    Quarantined,
    Canaries,
    /// One decoy's access log, newest first.
    CanaryLog {
        id: String,
    },
    ToolGroups,
    /// The rule registry: what each finding's rule means and what to do.
    Rules,
    /// Opens a desktop tool; currently only `firewall` (OpenSnitch).
    OpenTool {
        tool: String,
    },
    // The timeline and live collection.
    /// Timeline entries in `[since, until]`, newest first, optionally from some sources.
    Events {
        since: u64,
        until: Option<u64>,
        sources: Vec<SourceId>,
        limit: u32,
    },
    /// From a package-manager hook (as root): the receipt of a transaction about to
    /// run. Answered within `preview::DECISION_SECS` with whether to continue.
    PreviewTransaction {
        receipt: Box<Receipt>,
    },
    /// The app's answer to a pushed preview.
    Decide {
        id: String,
        proceed: bool,
    },
    /// One install receipt, by the id an event links to.
    Receipt {
        id: String,
    },
    /// Throughput in `[since, until]`, averaged to about `points` per interface.
    Samples {
        since: u64,
        until: u64,
        points: u32,
    },
    /// TCP traffic by program in `[since, until]`, in about `points` intervals.
    Traffic {
        since: u64,
        until: u64,
        points: u32,
    },
    /// Current connections and listeners.
    Network,
    /// Each source's health, for Setup and the timeline's coverage.
    Sources,
    Notifications,
    Preferences,
    SetPreferences {
        preferences: Preferences,
    },
    SetNotifications {
        settings: NotificationSettings,
    },
    /// Whether the usage log is kept, and where. Off until you turn it on.
    UsageLog,
    SetUsageLog {
        on: bool,
    },
    /// What the app showed and which of its controls were pressed. Ignored
    /// while the log is off.
    AddUsage {
        entries: Vec<UsageEntry>,
    },
    /// The export settings and each sink's cursor and last error. Changing
    /// them is `Action::Export`, previewed like any other change.
    Export,
    /// Sends one record marked as a test through every sink that is on.
    ExportTest,
    /// The administrator's policy as bigmand applies it: what is locked, who
    /// to contact, and why a file that is there is not in force.
    Policy,
    /// Pushes `Live` frames carrying this request's id until the connection closes.
    /// It keeps its connection busy, so open one for it.
    Subscribe {
        events: bool,
        samples: bool,
    },
    // State changes: preview first, then apply.
    Preview {
        action: Action,
    },
    Apply {
        action: Action,
        /// The fingerprint of the preview the person was shown
        /// (`ActionPlan::fingerprint`); required for a change that reaches root.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        fingerprint: Option<String>,
    },
    /// How many items are open: the one number every attention signal shows.
    Attention,
    /// Every open item with its newest Review or High entry, High first.
    OpenItems,
    /// Mark as reviewed: closes an item that has no verb of its own (or whose
    /// verb no longer applies). It records that you read it, nothing more.
    /// `through` is the newest entry you were shown; a newer one keeps it open.
    CloseItem {
        source: SourceId,
        key: String,
        through: i64,
    },
    /// Undoes Mark as reviewed.
    ReopenItem {
        source: SourceId,
        key: String,
    },
    /// Past decisions, newest first, from the record of every closing and
    /// reopening, each with the way to take it back while it holds.
    Decisions {
        limit: u32,
    },
    /// Bigman's own readiness in one answer: what Setup's Readiness view, Overview
    /// and the status strip read, and when each scheduled check last ran.
    Readiness,
    /// From the `bigman` command after it made a decision itself (recognised
    /// a row, a skill or the startup files, left a setting, quarantined or
    /// restored): bigmand checks its own records and closes or reopens the
    /// items they decide.
    Reconcile,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[ts(export)]
pub enum Response {
    Health(DaemonHealth),
    Status(Box<ProtectionStatus>),
    Report(Box<Report>),
    Hardening(Box<HardeningReview>),
    History(Vec<Report>),
    ScanItems(Vec<ScanItem>),
    SkillItems(Vec<SkillItem>),
    RunningItems(Vec<RunningItem>),
    Programs(Vec<Program>),
    Stops(Stops),
    Quarantined(Vec<Quarantined>),
    Canaries(Box<CanaryState>),
    CanaryLog(Vec<crate::checks::canary::Access>),
    ToolGroups(Vec<ToolGroup>),
    Rules(Vec<RuleInfo>),
    Events(Vec<Event>),
    Receipt(Box<Receipt>),
    Decision(Decision),
    Samples(SampleSeries),
    Traffic(Box<TrafficReport>),
    Network(Box<NetworkSnapshot>),
    Sources(Vec<SourceStatus>),
    Notifications(NotificationSettings),
    Preferences(Preferences),
    UsageLog(UsageLog),
    Export(Box<ExportStatus>),
    ExportTest(Vec<SinkResult>),
    Policy(Box<PolicyStatus>),
    Live(Live),
    Plan(Box<ActionPlan>),
    Done(Box<ActionOutcome>),
    Error(ErrorBody),
    Attention(Attention),
    OpenItems(Vec<OpenItem>),
    Decisions(Vec<PastDecision>),
    Readiness(Box<Readiness>),
}

/// One push on a subscription.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[ts(export)]
pub enum Live {
    Event(Event),
    Samples(Vec<Sample>),
    /// A transaction waiting to be stopped or let through.
    Preview(Box<Waiting>),
    /// A waiting preview was answered or timed out, here or elsewhere.
    PreviewDone(Decision),
    /// The open count, first on subscribing and whenever an item opens or
    /// closes. Clients reload the open items when it arrives.
    Attention(Attention),
}

/// A previewed transaction and when it goes ahead without an answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct Waiting {
    pub receipt: Receipt,
    /// Unix seconds.
    pub deadline: u64,
}

/// Whether a previewed transaction goes ahead, and who decided.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct Decision {
    pub id: String,
    pub proceed: bool,
    /// "you", or "timeout" when nobody answered within a minute.
    pub by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct DaemonHealth {
    pub version: String,
    pub pid: u32,
    pub started: u64,
    pub state_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ProtectionStatus {
    pub checked_at: u64,
    pub tools: Vec<ToolState>,
    pub signatures: Option<SignatureState>,
    /// The canary monitor's latest heartbeat, when it is fresh.
    pub monitor: Option<MonitorHealth>,
    pub last_scan: Option<Report>,
    /// The folder scans and the browser extension default to.
    pub downloads: PathBuf,
    /// The package-manager hook that previews receipts, when it is installed.
    pub receipt_hook: Option<PathBuf>,
    /// bigmand (with the canary and startup monitor) starts at login, whoever
    /// turned that on: `login.daemon` is not off.
    pub services: bool,
    /// What starts at login, who turned it on (you, or an administrator for
    /// every account) and from which units.
    pub login: crate::checks::setup::LoginServices,
    /// Canaries are set up, so the monitor should be running. Without them
    /// nothing about the monitor is shown.
    pub monitor_expected: bool,
}

/// Bigman's own readiness: its tools, signatures, background service, the
/// startup baseline, each source and sink, and the checks it runs on a
/// schedule. None of it is a finding about the computer, so none of it is
/// ever rated.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Readiness {
    /// Unix seconds.
    pub checked_at: u64,
    /// bigmand starts when you log in, whoever turned that on.
    pub services: bool,
    /// What starts at login and who turned it on (you, or an administrator
    /// for every account), and whose unit files are used.
    pub login: crate::checks::setup::LoginServices,
    /// ClamAV can scan (clamscan is installed).
    pub clamav: bool,
    pub signatures: Option<SignatureState>,
    /// When you last said you recognise the startup files (the baseline written).
    pub baseline: Option<u64>,
    /// Canaries are set up, so the monitor should be running.
    pub monitor_expected: bool,
    /// The canary monitor answered recently.
    pub monitor: bool,
    /// The package-manager hook that previews receipts is installed.
    pub receipt_hook: bool,
    /// Why the hook cannot be turned on here, while it is off and cannot (it
    /// needs the Bigman package, or no package manager it knows is installed).
    pub receipt_hook_unavailable: Option<String>,
    /// Your shell asks Bigman before npm and the like install something.
    pub package_guard: bool,
    /// Bigman's administrator helper (the packaged bigman-admin and its polkit
    /// policy) is installed, so changes made as root say in the password
    /// dialog what they change and may take several steps.
    pub admin_helper: bool,
    pub tools: Vec<ToolGroup>,
    /// Every source and export sink, with whether it can read or send.
    pub sources: Vec<SourceStatus>,
    /// The checks Bigman runs on its own, with when each last ran.
    pub checks: Vec<ScheduledCheck>,
}

/// One check Bigman runs without being asked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ScheduledCheck {
    /// The source name: running, skills, hardening, updates, startup,
    /// package_sources, signatures.
    pub name: String,
    /// Unix seconds of the last run, if there was one.
    pub last: Option<u64>,
    /// Seconds between runs.
    pub every: u64,
    /// Turned off in Setup or by the organization's policy.
    pub off: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ErrorBody {
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ClientFrame {
    pub id: u64,
    pub request: Request,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ServerFrame {
    pub id: u64,
    pub response: Response,
}

/// `BIGMAN_SOCKET` overrides the location for tests and separate profiles.
pub fn socket_path() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("BIGMAN_SOCKET") {
        return Ok(PathBuf::from(p));
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").context(
        "XDG_RUNTIME_DIR is not set; the daemon socket needs a private runtime directory",
    )?;
    Ok(PathBuf::from(runtime).join("bigman/bigmand.sock"))
}

pub fn write_frame<T: Serialize>(out: &mut impl Write, frame: &T) -> Result<()> {
    let mut line = serde_json::to_vec(frame)?;
    if line.len() as u64 > MAX_FRAME {
        bail!("Frame exceeds {MAX_FRAME} bytes");
    }
    line.push(b'\n');
    out.write_all(&line)?;
    out.flush()?;
    Ok(())
}

/// Reads one frame. `Ok(None)` means the peer closed the connection cleanly.
pub fn read_frame<T: DeserializeOwned>(input: &mut impl BufRead) -> Result<Option<T>> {
    let mut line = Vec::new();
    let n = input
        .by_ref()
        .take(MAX_FRAME + 1)
        .read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        bail!("Frame too large or truncated");
    }
    Ok(Some(serde_json::from_slice(&line)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_roundtrip_and_oversize_is_rejected() {
        let mut buf = Vec::new();
        let frame = ClientFrame {
            id: 7,
            request: Request::Health,
        };
        write_frame(&mut buf, &frame).unwrap();
        let back: ClientFrame = read_frame(&mut buf.as_slice()).unwrap().unwrap();
        assert_eq!(back, frame);
        assert!(read_frame::<ClientFrame>(&mut b"".as_slice())
            .unwrap()
            .is_none());
        assert!(read_frame::<ClientFrame>(&mut b"{\"id\":1".as_slice()).is_err());
    }
}
