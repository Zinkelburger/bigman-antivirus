use crate::{
    model::{now, Report, Severity},
    runner::{self, Cancel},
    store::Store,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, process::Command};
use ts_rs::TS;

/// Optional tools Bigman can drive, with what each one adds.
pub const TOOLS: [(&str, &str); 14] = [
    ("clamscan", "Known-malware file scanning"),
    ("freshclam", "Signature updates"),
    ("shellcheck", "Shell correctness checks"),
    ("bwrap", "Restricted execution"),
    ("strace", "Execution traces"),
    ("podman", "Disposable containers"),
    ("lynis", "System hardening audit"),
    ("osv-scanner", "Dependency vulnerability checks"),
    ("osqueryi", "System inventory"),
    ("yr", "YARA-X rules"),
    ("pdfid.py", "PDF triage"),
    ("pdf-parser.py", "PDF structural inspection"),
    ("pdfinfo", "PDF metadata and links"),
    ("opensnitch-ui", "Application firewall interface"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ToolState {
    pub name: String,
    pub purpose: String,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct SignatureState {
    /// Modification time of the newest daily database file.
    pub updated: u64,
    pub location: PathBuf,
    /// Older than `SIGNATURES_STALE_SECS` when they were read.
    #[serde(default)]
    pub stale: bool,
}

/// Signatures older than this are out of date. The one threshold behind the
/// checkup, Overview, Protect > Scans and the tray.
pub const SIGNATURES_STALE_SECS: u64 = 3 * 86_400;

pub fn tools() -> Vec<ToolState> {
    TOOLS
        .iter()
        .map(|(name, purpose)| ToolState {
            name: (*name).into(),
            purpose: (*purpose).into(),
            available: runner::available(name),
        })
        .collect()
}

/// The private Bigman database when present, otherwise the distro default.
pub fn signatures(store: &Store) -> Option<SignatureState> {
    let root = crate::checks::scan::own_database(store)
        .unwrap_or_else(|| PathBuf::from("/var/lib/clamav"));
    let newest = ["daily.cld", "daily.cvd"]
        .iter()
        .filter_map(|name| fs::metadata(root.join(name)).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .max()?;
    Some(SignatureState {
        updated: newest,
        location: root,
        stale: now().saturating_sub(newest) > SIGNATURES_STALE_SECS,
    })
}

/// What the checkup's rules read. Gathered by `doctor`; fixtures supply it directly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorInputs {
    pub now: u64,
    pub tools: Vec<ToolState>,
    pub signatures: Option<SignatureState>,
    /// The monitor heartbeat, only when it is fresh.
    pub monitor: Option<crate::checks::canary::Health>,
    /// Global git credential helpers, or None when git is not installed.
    pub git_helpers: Option<Vec<String>>,
    /// Canaries are set up, so the monitor should be running. Fixtures from
    /// before this field assumed so.
    #[serde(default = "yes")]
    pub monitor_expected: bool,
}

fn yes() -> bool {
    true
}

/// The checkup's rules, over gathered inputs. No commands, no paths.
pub fn assess(r: &mut Report, inputs: &DoctorInputs) {
    for tool in &inputs.tools {
        if tool.available {
            r.details
                .push_str(&format!("Available: {} — {}\n", tool.name, tool.purpose));
        } else {
            r.add("tool.missing",Severity::Info,&format!("{} is not installed", tool.name),&tool.purpose,"Open Setup for an installation plan. Optional tools are not required for unrelated features.");
        }
    }
    // Without ClamAV there is nothing for signatures to serve: its tool.missing
    // line says so, and a High finding about signatures would only repeat it.
    let clamav_missing = inputs
        .tools
        .iter()
        .any(|t| t.name == "clamscan" && !t.available);
    let remedy = |rule: &str| crate::rules::get(rule).map_or("", |r| r.remediation);
    match &inputs.signatures {
        _ if clamav_missing => {}
        None => r.add(
            "clamav.no-definitions",
            Severity::High,
            "No malware signatures found",
            "Bigman's private signature folder and /var/lib/clamav have no daily.cvd or daily.cld",
            remedy("clamav.no-definitions"),
        ),
        Some(sig) if inputs.now.saturating_sub(sig.updated) > SIGNATURES_STALE_SECS => r.add(
            "clamav.stale",
            Severity::Review,
            "Malware signatures are out of date",
            format!(
                "The daily signature file in {} is {} days old",
                sig.location.display(),
                inputs.now.saturating_sub(sig.updated) / 86400
            ),
            remedy("clamav.stale"),
        ),
        Some(_) => {}
    }
    match &inputs.monitor {
        Some(h) => {
            r.details.push_str(&format!(
                "Canary monitor: {}/{} configured paths watched\n",
                h.watched, h.configured
            ));
            r.errors.extend(h.errors.iter().cloned());
        }
        // Canaries are optional: without any, a monitor that is not running is
        // how it should be, not something to review.
        None if !inputs.monitor_expected => {}
        None => r.add(
            "monitor.stopped",
            Severity::Review,
            "Canary monitoring is not reporting a fresh heartbeat",
            "No heartbeat within ten seconds",
            "Start monitoring from Canaries or enable the user service.",
        ),
    }
    if inputs
        .git_helpers
        .iter()
        .flatten()
        .any(|l| l.trim() == "store" || l.trim().starts_with("store "))
    {
        r.add(
            "git.plaintext-credentials",
            Severity::Review,
            "Git uses plaintext credential storage",
            "Global credential.helper includes store; credential contents were not read",
            "Migrate credentials to a supported desktop keyring helper and revoke obsolete tokens.",
        );
    }
}

pub fn doctor(store: &Store, stop: &Cancel) -> Result<Report> {
    let mut r = Report::new("Security checkup", "Local Linux workstation");
    let git_helpers = runner::available("git").then(|| {
        runner::run(
            Command::new("git").args(["config", "--global", "--get-all", "credential.helper"]),
            5,
            stop,
        )
        .map(|o| o.stdout.lines().map(String::from).collect())
        .unwrap_or_default()
    });
    let inputs = DoctorInputs {
        now: now(),
        tools: tools(),
        signatures: signatures(store),
        monitor: store
            .read::<crate::checks::canary::Health>("monitor-health.json")
            .ok()
            .filter(|h| now().saturating_sub(h.updated) < 10),
        git_helpers,
        monitor_expected: crate::checks::canary::setup::expected(store),
    };
    assess(&mut r, &inputs);
    for (name, args) in [
        ("getenforce", vec![]),
        ("ss", vec!["-lntup"]),
        (
            "systemctl",
            vec!["is-active", "firewalld", "ufw", "opensnitch"],
        ),
    ] {
        if runner::available(name) {
            let o = runner::run(Command::new(name).args(args), 10, stop)?;
            r.details.push_str(&format!(
                "\n{name} (exit {:?})\n{}{}",
                o.code, o.stdout, o.stderr
            ));
        }
    }
    r.coverage.push("Read-only local tool/configuration check. No vulnerability feeds refreshed, no credentials read, and no claim that existing malware is absent. Listening sockets are inventory, not detections.".into());
    store.save(&r)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(monitor_expected: bool, updated: u64) -> DoctorInputs {
        DoctorInputs {
            now: 10 * 86_400,
            tools: vec![],
            signatures: Some(SignatureState {
                updated,
                location: "/var/lib/clamav".into(),
                stale: false,
            }),
            monitor: None,
            git_helpers: None,
            monitor_expected,
        }
    }

    fn rules(i: &DoctorInputs) -> Vec<String> {
        let mut r = Report::new("Security checkup", "fixture");
        assess(&mut r, i);
        r.findings.into_iter().map(|f| f.rule).collect()
    }

    #[test]
    fn canaries_are_optional_and_signatures_share_one_threshold() {
        let fresh = 10 * 86_400 - SIGNATURES_STALE_SECS;
        assert!(
            rules(&inputs(false, fresh)).is_empty(),
            "no canaries set up: nothing about the monitor"
        );
        assert_eq!(rules(&inputs(true, fresh)), ["monitor.stopped"]);
        assert_eq!(rules(&inputs(false, fresh - 1)), ["clamav.stale"]);
    }

    /// A computer without ClamAV got a red High "No malware signatures found"
    /// next to the Info line saying clamscan is not installed.
    #[test]
    fn signatures_are_not_a_finding_without_clamav() {
        let missing = |name: &str| ToolState {
            name: name.into(),
            purpose: String::new(),
            available: false,
        };
        let mut i = inputs(false, 0);
        i.signatures = None;
        i.tools = vec![missing("clamscan"), missing("freshclam")];
        assert_eq!(rules(&i), ["tool.missing", "tool.missing"]);
        i.signatures = Some(SignatureState {
            updated: 0,
            location: "/var/lib/clamav".into(),
            stale: true,
        });
        assert_eq!(rules(&i), ["tool.missing", "tool.missing"]);
        i.tools[0].available = true;
        assert_eq!(rules(&i), ["tool.missing", "clamav.stale"]);
        i.signatures = None;
        assert_eq!(rules(&i), ["tool.missing", "clamav.no-definitions"]);
    }
}
