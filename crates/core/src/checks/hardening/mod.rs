//! Hardening suggestions: settings on this computer that you could change to
//! close a path an attacker would use, each with the evidence that it applies
//! here, what it costs you, and either a previewed, reversible change Bigman can
//! make or the steps to make it yourself. docs/research/hardening.md has the
//! reasoning and sources for every rule.
//!
//! `gather` reads the facts without root; `assess` turns them into suggestions
//! and is pure, so fixtures drive it directly.
pub mod change;
pub mod edit;
pub mod editor;
pub mod files;
pub mod firewall;
pub mod gather;
pub mod packages;
pub mod ssh;

use crate::{
    model::{now, Coverage, Report, Severity, SkipReason},
    platform::{Protocol, Socket},
    runner::Cancel,
    store::Store,
};
use anyhow::{bail, Context, Result};
use bigman_admin::ops::{Firewall, Op};
use change::{run, Change, Step};
use firewall::{reach, FirewallState, Reach};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use ts_rs::TS;

/// The state of one systemd unit, from `systemctl show`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UnitState {
    /// "loaded" or "not-found".
    pub load: String,
    /// "enabled", "disabled", "static", "masked" ...
    pub enabled: String,
    /// "active", "inactive", "failed" ...
    pub active: String,
}

impl UnitState {
    pub fn installed(&self) -> bool {
        self.load == "loaded"
    }
    pub fn is_enabled(&self) -> bool {
        self.installed() && matches!(self.enabled.as_str(), "enabled" | "enabled-runtime")
    }
    pub fn is_active(&self) -> bool {
        self.installed() && matches!(self.active.as_str(), "active" | "activating" | "reloading")
    }
}

/// A network login found in the logs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteLogin {
    pub at: u64,
    pub user: String,
    pub from: String,
}

/// Network logins in the logs Bigman could read.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LoginHistory {
    /// The oldest moment the logs cover.
    pub since: u64,
    pub logins: Vec<RemoteLogin>,
    /// "the system journal", "wtmp".
    pub read: Vec<String>,
}

/// A sysctl drop-in that sets a key.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SysctlSetting {
    pub file: PathBuf,
    pub value: String,
    /// The package that installed the file, when one did.
    pub package: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SysctlState {
    pub value: String,
    /// Files that set the key, in the order systemd-sysctl applies them.
    pub set_by: Vec<SysctlSetting>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Desktop {
    Kde,
    Gnome,
}

/// Whether the screen locks by itself. `raw` holds each setting as stored
/// (absent: the default), so an undo writes back exactly what was there.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScreenLock {
    pub desktop: Desktop,
    pub auto_lock: bool,
    /// Idle minutes before locking; 0 means never.
    pub minutes: u32,
    pub on_resume: bool,
    #[serde(default)]
    pub raw: BTreeMap<String, Option<String>>,
    /// GNOME keys an administrator locked with dconf: a user cannot change them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked: Vec<String>,
}

/// A display-manager file that logs someone in without a password.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Autologin {
    pub file: PathBuf,
    pub user: String,
    /// "gdm", "sddm", "plasmalogin" or "lightdm".
    pub manager: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MountEncryption {
    pub mount: String,
    pub encrypted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NpmState {
    pub version: String,
    pub ignore_scripts: String,
}

impl NpmState {
    /// npm 12 blocks dependency install scripts unless the project allows them.
    pub fn blocks_by_default(&self) -> bool {
        self.version
            .split('.')
            .next()
            .and_then(|m| m.parse::<u32>().ok())
            .is_some_and(|m| m >= 12)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HomeState {
    pub path: PathBuf,
    pub mode: u32,
    /// Other people's login accounts on this computer.
    pub other_accounts: Vec<String>,
}

/// Everything the hardening rules read. `None` means Bigman could not find out.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Inputs {
    pub now: u64,
    pub user: String,
    pub units: BTreeMap<String, UnitState>,
    /// Listening TCP sockets and bound UDP sockets.
    pub listeners: Vec<Socket>,
    pub firewall: FirewallState,
    pub logins: Option<LoginHistory>,
    /// Your current sessions that came over the network.
    pub remote_sessions: Vec<String>,
    pub sysctl: BTreeMap<String, SysctlState>,
    /// systemd-resolved's global LLMNR mode ("yes", "resolve", "no").
    pub llmnr: Option<String>,
    pub screen_lock: Option<ScreenLock>,
    pub autologin: Vec<Autologin>,
    /// Groups your account belongs to.
    pub groups: Vec<String>,
    pub home: Option<HomeState>,
    /// npm's version and effective `ignore-scripts`, when you use npm.
    pub npm: Option<NpmState>,
    pub encryption: Option<Vec<MountEncryption>>,
    /// None when the computer did not boot with UEFI or the variable is unreadable.
    pub secure_boot: Option<bool>,
    /// The package managers you use, with their waiting periods.
    pub waits: Vec<packages::Wait>,
    /// Your ~/.ssh/config, as far as it applies to every server.
    pub ssh_client: Option<ssh::Client>,
    /// Private keys in ~/.ssh without a passphrase.
    pub ssh_open_keys: Option<Vec<ssh::OpenKey>>,
    /// Files with secrets that other accounts can read.
    pub exposed_files: Option<Vec<files::Exposed>>,
    /// Cursor's settings, when you use it.
    pub cursor: Option<editor::Cursor>,
    /// What could not be read, and why.
    pub unread: Vec<(String, SkipReason, String)>,
}

/// How a suggestion gets done.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Fix {
    /// Bigman can make the change after a preview. `admin` when polkit asks for a password.
    Bigman { admin: bool, verb: String },
    /// Steps for you to follow; Bigman cannot make this change safely.
    Manual { steps: String },
    /// Bigman could make it, but not now.
    Blocked { reason: String },
}

/// One thing you could change.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Suggestion {
    /// Stable: the rule, plus the unit or zone when one rule suggests several changes.
    pub id: String,
    pub rule: String,
    pub severity: Severity,
    /// What to do, imperative: "Turn off the SSH server".
    pub title: String,
    /// What was found here, in one or two sentences.
    pub summary: String,
    /// The facts, verbatim.
    pub evidence: String,
    /// What the change protects against.
    pub why: String,
    /// What stops working, and how to get it back.
    pub tradeoff: String,
    pub fix: Fix,
    /// You chose to keep this setting.
    pub kept: bool,
    /// The change, and what it replaces for the undo to put back.
    #[serde(skip)]
    #[ts(skip)]
    pub change: Option<(Work, Before)>,
}

/// How a change is made: an operation of Bigman's administrator entry point,
/// run as root after polkit asks for a password, or steps run as you.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Admin(Op),
    User(Change),
}

impl Work {
    pub fn admin(&self) -> bool {
        matches!(self, Work::Admin(_))
    }
}

/// The administrator operation `argv` names, checked as the entry point checks it.
fn op(argv: &[String]) -> Result<Op> {
    Op::parse(argv).map_err(anyhow::Error::msg)
}

/// What a change replaced, which is all Bigman records about it. The undo's
/// commands are never stored: [`undo_change`] works them out from the
/// suggestion's id and this, for the preview and again when the undo runs, so
/// the preview is exactly what runs. The record lives in your data folder,
/// where any program running as you can edit it, so every value is checked
/// against what the change for that id could have replaced: an edited record
/// can at most ask for the reverse of a change Bigman offers, shown as such.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Before {
    /// The undo is the same whatever was there before.
    Fixed,
    /// The service's units that were enabled, and those that were only running.
    Units {
        enabled: Vec<String>,
        started: Vec<String>,
    },
    /// The firewall that was installed but off: "firewalld" or "ufw".
    Firewall { name: String },
    /// The port ranges the zone opened, as firewalld writes them.
    Ports { ports: Vec<String> },
    /// Screen-lock settings as they were; None was the default.
    ScreenLock {
        desktop: Desktop,
        settings: Vec<(String, Option<String>)>,
    },
    /// The home folder's permission bits.
    Mode { mode: u32 },
    /// Files in the home folder and the permission bits each had.
    Modes { files: Vec<(String, u32)> },
    /// Lines Bigman added to a settings file, and whether it made the file
    /// and the folder it is in.
    Added {
        text: String,
        created: bool,
        folder: bool,
    },
    /// Lines of a settings file that were turned off.
    Lines { lines: Vec<String> },
}

/// A change Bigman made, kept so it can be undone later.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AppliedChange {
    pub id: String,
    pub title: String,
    pub at: u64,
    /// The undo, as it will run.
    pub undo: String,
}

/// How a change is kept in the store. Records written before Bigman stopped
/// storing commands have `revert` instead of `before`; it is only read to work
/// out `before`, never run.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    title: String,
    at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<Before>,
    #[serde(default, skip_serializing)]
    revert: Option<Change>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HardeningReview {
    /// Findings for the open suggestions, with coverage, like any check.
    pub report: Report,
    /// Every suggestion, open first; kept ones last.
    pub suggestions: Vec<Suggestion>,
    /// Checks whose setting is already in place, with what Bigman saw.
    pub in_place: Vec<InPlace>,
    /// Changes Bigman made that can still be undone.
    pub applied: Vec<AppliedChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct InPlace {
    pub check: String,
    pub detail: String,
}

/// A network service Bigman knows how to suggest turning off.
struct Daemon {
    key: &'static str,
    rule: &'static str,
    name: &'static str,
    units: &'static [&'static str],
    ports: &'static [(Protocol, u16)],
    does: &'static str,
    tradeoff: &'static str,
}

use Protocol::{Tcp, Udp};

const SSH_UNITS: &[&str] = &["sshd.service", "sshd.socket", "ssh.service", "ssh.socket"];

const DAEMONS: &[Daemon] = &[
    Daemon {
        key: "sshd",
        rule: "harden.sshd",
        name: "the SSH server",
        units: SSH_UNITS,
        ports: &[(Tcp, 22)],
        does: "lets people log in to this computer from other computers",
        tradeoff: "You can no longer log in to this computer from another one with ssh. Your own ssh to other computers, git over SSH and scp to servers keep working.",
    },
    Daemon {
        key: "cups-browsed",
        rule: "harden.service.cups_browsed",
        name: "cups-browsed",
        units: &["cups-browsed.service"],
        ports: &[(Udp, 631)],
        does: "adds printers it hears about on the network to your printer list",
        tradeoff: "Network printers no longer get permanent entries by themselves, and ones cups-browsed added may leave the list. Printers you added yourself keep working, and most programs still find driverless network printers through CUPS directly.",
    },
    Daemon {
        key: "rpcbind",
        rule: "harden.service.network",
        name: "rpcbind",
        units: &["rpcbind.service", "rpcbind.socket"],
        ports: &[(Tcp, 111), (Udp, 111)],
        does: "is needed only for NFS version 3 and NIS",
        tradeoff: "NFS version 3 shares and NIS stop working. NFS version 4 does not need it.",
    },
    Daemon {
        key: "samba",
        rule: "harden.service.network",
        name: "Samba file sharing",
        units: &["smb.service", "nmb.service", "smbd.service", "nmbd.service"],
        ports: &[(Tcp, 139), (Tcp, 445), (Udp, 137), (Udp, 138)],
        does: "shares folders on this computer with Windows and other computers",
        tradeoff: "Folders you share from this computer stop being reachable. Opening shares on other computers keeps working.",
    },
    Daemon {
        key: "vsftpd",
        rule: "harden.service.network",
        name: "the vsftpd FTP server",
        units: &["vsftpd.service"],
        ports: &[(Tcp, 21)],
        does: "serves files over FTP, which sends passwords unencrypted",
        tradeoff: "Nobody can fetch files from this computer over FTP any more.",
    },
    Daemon {
        key: "telnet",
        rule: "harden.service.network",
        name: "the telnet server",
        units: &["telnet.socket"],
        ports: &[(Tcp, 23)],
        does: "accepts remote logins with no encryption at all",
        tradeoff: "Telnet logins to this computer stop. Use SSH if you need remote logins.",
    },
    Daemon {
        key: "xrdp",
        rule: "harden.service.network",
        name: "the xrdp remote desktop server",
        units: &["xrdp.service"],
        ports: &[(Tcp, 3389)],
        does: "lets people open a desktop on this computer from other computers",
        tradeoff: "Remote desktop connections to this computer stop.",
    },
    Daemon {
        key: "cockpit",
        rule: "harden.service.network",
        name: "the Cockpit web console",
        units: &["cockpit.socket"],
        ports: &[(Tcp, 9090)],
        does: "offers an administration website for this computer",
        tradeoff: "The Cockpit website on port 9090 stops answering.",
    },
];

impl Daemon {
    /// The entry point's table entry for this service; a test keeps the units equal.
    fn service(&self) -> &'static bigman_admin::ops::Service {
        bigman_admin::ops::SERVICES
            .iter()
            .find(|s| s.key == self.key)
            .expect("every service Bigman offers to turn off is in the entry point's table")
    }
}

/// Every unit `gather` asks systemd about.
pub fn known_units() -> Vec<&'static str> {
    let mut units: Vec<&str> = DAEMONS
        .iter()
        .flat_map(|d| d.units.iter().copied())
        .collect();
    units.extend([
        "firewalld.service",
        "ufw.service",
        "nftables.service",
        "iptables.service",
        "systemd-resolved.service",
    ]);
    units
}

/// A kernel setting that limits what a program running as you can reach.
struct Knob {
    key: &'static str,
    rule: &'static str,
    file: &'static str,
    value: &'static str,
    severity: Severity,
    title: &'static str,
    found: &'static str,
    why: &'static str,
    tradeoff: &'static str,
}

impl Knob {
    /// The entry point's table entry for this setting; a test keeps file and value equal.
    fn admin(&self) -> &'static bigman_admin::ops::Knob {
        bigman_admin::ops::KNOBS
            .iter()
            .find(|k| k.key == self.key)
            .expect("every kernel setting Bigman offers to change is in the entry point's table")
    }
}

const KNOBS: &[Knob] = &[
    Knob {
        key: "kernel.yama.ptrace_scope",
        rule: "harden.sysctl.ptrace_scope",
        file: "/etc/sysctl.d/90-bigman-ptrace-scope.conf",
        value: "1",
        severity: Severity::Review,
        title: "Stop programs from reading each other's memory",
        found: "Any program running as you can attach to your other programs (ptrace_scope is 0) and read their memory: your browser's cookies, an unlocked password manager, ssh-agent keys.",
        why: "With ptrace_scope at 1, a program can only debug the programs it started itself. Malware that arrives through a package or an editor extension can no longer read secrets out of programs that are already running.",
        tradeoff: "Attaching to a program that is already running (gdb -p, strace -p, reptyr, py-spy --pid) needs sudo. Starting a program under the debugger, which is what IDEs do, still works.",
    },
    Knob {
        key: "kernel.kptr_restrict",
        rule: "harden.sysctl.kptr_restrict",
        file: "/etc/sysctl.d/90-bigman-kptr-restrict.conf",
        value: "1",
        severity: Severity::Info,
        title: "Hide kernel addresses from programs",
        found: "Kernel memory addresses are visible to every program (kptr_restrict is 0).",
        why: "Kernel exploits need to know where the kernel is in memory. Hiding the addresses makes a local privilege-escalation bug harder to use.",
        tradeoff: "perf and other profilers show kernel symbols only when run with sudo.",
    },
    Knob {
        key: "kernel.dmesg_restrict",
        rule: "harden.sysctl.dmesg_restrict",
        file: "/etc/sysctl.d/90-bigman-dmesg-restrict.conf",
        value: "1",
        severity: Severity::Info,
        title: "Keep the kernel log private",
        found: "Every program can read the kernel log (dmesg_restrict is 0).",
        why: "The kernel log can reveal addresses and hardware details that help an exploit. Most distributions already restrict it.",
        tradeoff: "Reading dmesg needs sudo; journalctl -k keeps working for members of wheel or adm.",
    },
];

/// A file in a directory and its sort key: systemd-sysctl applies files in
/// filename order, so a later name wins.
fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn ago_days(now: u64, at: u64) -> String {
    let days = now.saturating_sub(at) / 86_400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d => format!("{d} days ago"),
    }
}

/// Collects suggestions, in-place checks and coverage as rules run.
struct Builder<'a> {
    inputs: &'a Inputs,
    suggestions: Vec<Suggestion>,
    in_place: Vec<InPlace>,
    coverage: Coverage,
}

impl Builder<'_> {
    fn ok(&mut self, check: &str, detail: impl Into<String>) {
        self.coverage.checked(check);
        self.in_place.push(InPlace {
            check: check.into(),
            detail: detail.into(),
        });
    }
    fn checked(&mut self, check: &str) {
        self.coverage.checked(check);
    }
    fn skip(&mut self, check: &str, why: SkipReason, detail: impl Into<String>) {
        self.coverage.skip(check, why, detail);
    }
    #[allow(clippy::too_many_arguments)]
    fn suggest(
        &mut self,
        id: String,
        rule: &str,
        severity: Severity,
        title: &str,
        summary: String,
        evidence: String,
        why: &str,
        tradeoff: String,
        fix: Fix,
        change: Option<(Work, Before)>,
    ) {
        self.suggestions.push(Suggestion {
            id,
            rule: rule.into(),
            severity,
            title: title.into(),
            summary,
            evidence,
            why: why.into(),
            tradeoff,
            fix,
            kept: false,
            change,
        });
    }

    fn reach_of(&self, protocol: Protocol, port: u16) -> Vec<(Socket, Reach)> {
        self.inputs
            .listeners
            .iter()
            .filter(|s| s.protocol == protocol && s.local.port() == port)
            .map(|s| {
                (
                    s.clone(),
                    reach(&self.inputs.firewall, s.local.ip(), protocol, port),
                )
            })
            .collect()
    }
}

fn proto(p: Protocol) -> &'static str {
    match p {
        Tcp => "tcp",
        Udp => "udp",
    }
}

fn units_fix(d: &Daemon, units: &BTreeMap<String, UnitState>) -> (Work, Before, Vec<String>) {
    let on: Vec<(&str, &UnitState)> = d
        .units
        .iter()
        .filter_map(|u| units.get(*u).map(|s| (*u, s)))
        .filter(|(_, s)| s.is_enabled() || s.is_active())
        .collect();
    let enabled = on
        .iter()
        .filter(|(_, s)| s.is_enabled())
        .map(|(u, _)| u.to_string())
        .collect();
    let started = on
        .iter()
        .filter(|(_, s)| s.is_active() && !s.is_enabled())
        .map(|(u, _)| u.to_string())
        .collect();
    let lines = on
        .iter()
        .map(|(u, s)| format!("{u}: {}, {}", s.enabled, s.active))
        .collect();
    (
        Work::Admin(Op::ServiceOff(d.service())),
        Before::Units { enabled, started },
        lines,
    )
}

/// The id of a network service's suggestion.
fn daemon_id(d: &Daemon) -> String {
    if d.rule == "harden.service.network" {
        format!("{}:{}", d.rule, d.key)
    } else {
        d.rule.to_string()
    }
}

fn daemons(b: &mut Builder) {
    for d in DAEMONS {
        let check = format!("Network service: {}", d.name);
        let present: Vec<&UnitState> = d
            .units
            .iter()
            .filter_map(|u| b.inputs.units.get(*u))
            .filter(|s| s.installed())
            .collect();
        if b.inputs.units.is_empty() {
            b.skip(
                &check,
                SkipReason::Failed,
                "systemd unit states could not be read",
            );
            continue;
        }
        if present.is_empty() {
            b.checked(&check);
            continue;
        }
        if !present.iter().any(|s| s.is_enabled() || s.is_active()) {
            b.ok(&check, "Installed, but off.");
            continue;
        }
        let (change, undo, unit_lines) = units_fix(d, &b.inputs.units);
        let mut evidence = unit_lines;
        let mut exposed = false;
        let mut reaches = vec![];
        for (p, port) in d.ports {
            for (s, r) in b.reach_of(*p, *port) {
                exposed |= r.exposed();
                evidence.push(format!("{} {} {}", proto(*p), s.state, s.local));
                reaches.push(r.sentence());
            }
        }
        reaches.dedup();
        let id = daemon_id(d);
        let mut summary = format!("{} is on. It {}.", capital(d.name), d.does);
        if reaches.is_empty() {
            summary.push_str(" It is not listening on its usual port right now.");
        } else {
            summary.push(' ');
            summary.push_str(&reaches.join(" "));
        }
        let mut severity = if exposed {
            Severity::Review
        } else {
            Severity::Info
        };
        let mut fix = Fix::Bigman {
            admin: true,
            verb: "Turn off".into(),
        };
        let mut tradeoff = d.tradeoff.to_string();
        if d.key == "sshd" {
            match &b.inputs.logins {
                Some(h) => {
                    let days = b.inputs.now.saturating_sub(h.since) / 86_400;
                    let span = if days == 1 { "day".to_string() } else { format!("{days} days") };
                    evidence.push(format!("Login history: {}, the last {span}", h.read.join(" and ")));
                    match h.logins.iter().max_by_key(|l| l.at) {
                        None => summary.push_str(&format!(
                            " Nobody has logged in over the network in the last {span}, as far as the logs Bigman can read show."
                        )),
                        Some(last) => {
                            severity = Severity::Info;
                            summary.push_str(&format!(
                                " The last network login was {} by {} from {}. If that was you and you still need it, keep it.",
                                ago_days(b.inputs.now, last.at),
                                last.user,
                                last.from
                            ));
                            for l in h.logins.iter().rev().take(5) {
                                evidence.push(format!("Login {} by {} from {}", ago_days(b.inputs.now, l.at), l.user, l.from));
                            }
                        }
                    }
                }
                None => summary.push_str(" Bigman could not read the login history, so it cannot tell whether you use it."),
            }
            if let Some(s) = b.inputs.remote_sessions.first() {
                fix = Fix::Blocked {
                    reason: format!("You are logged in over the network right now ({s}). Turning the SSH server off would stop you from reconnecting, so do it from this computer's own keyboard."),
                };
            }
            tradeoff.push_str(" If you need it again, the undo turns it back on.");
        }
        let title = format!("Turn off {}", d.name);
        b.suggest(
            id,
            d.rule,
            severity,
            &title,
            summary,
            evidence.join("\n"),
            "Every service that accepts connections is a way in. One you do not use only adds risk: a weak password, a leaked key or an unpatched bug in it is enough.",
            tradeoff,
            fix,
            Some((change, undo)),
        );
        b.coverage.checked(check);
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// Listeners other computers could connect to, as evidence lines.
fn exposed_listeners(b: &Builder, only: impl Fn(&Socket) -> bool) -> Vec<String> {
    b.inputs
        .listeners
        .iter()
        .filter(|s| s.listening() || s.protocol == Udp)
        .filter(|s| only(s))
        .filter(|s| reach(&b.inputs.firewall, s.local.ip(), s.protocol, s.local.port()).exposed())
        .map(|s| {
            let who = s
                .process
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| {
                    if s.uid == 0 {
                        "a system program".into()
                    } else {
                        format!("uid {}", s.uid)
                    }
                });
            format!("{who} on {} {}", proto(s.protocol), s.local)
        })
        .collect()
}

fn firewall_rules(b: &mut Builder) {
    let check = "Firewall";
    match &b.inputs.firewall {
        FirewallState::Off { installed } => {
            let exposed = exposed_listeners(b, |s| s.protocol == Tcp);
            let severity = if exposed.is_empty() {
                Severity::Info
            } else {
                Severity::Review
            };
            let (fix, change) = match installed.as_deref() {
                Some("firewalld") => (
                    Fix::Bigman { admin: true, verb: "Turn on".into() },
                    Some((
                        Work::Admin(Op::FirewallOn(Firewall::Firewalld)),
                        Before::Firewall { name: "firewalld".into() },
                    )),
                ),
                Some("ufw") => (
                    Fix::Bigman { admin: true, verb: "Turn on".into() },
                    Some((
                        Work::Admin(Op::FirewallOn(Firewall::Ufw)),
                        Before::Firewall { name: "ufw".into() },
                    )),
                ),
                _ => (
                    Fix::Manual {
                        steps: "Install firewalld (Fedora, openSUSE) or ufw (Debian, Ubuntu, Arch) with your package manager, then turn it on: sudo systemctl enable --now firewalld, or sudo ufw enable.".into(),
                    },
                    None,
                ),
            };
            let mut summary = "No firewall is running.".to_string();
            summary.push_str(if exposed.is_empty() {
                " Nothing is listening for other computers right now, but anything that starts listening later is reachable at once."
            } else {
                " These programs are reachable from every network you join:"
            });
            b.suggest(
                "harden.firewall.off".into(),
                "harden.firewall.off",
                severity,
                "Turn on the firewall",
                summary,
                exposed.join("\n"),
                "A firewall decides which listening programs other computers may reach, so a program that opens a port by mistake, or a service you forgot, is not exposed on café or office Wi-Fi.",
                "Programs that accept connections from other computers (game servers, KDE Connect, development servers) stop being reachable until you allow them. Outgoing connections are not affected.".into(),
                fix,
                change,
            );
            b.checked(check);
        }
        FirewallState::Firewalld { zones } => {
            b.ok(
                check,
                format!(
                    "firewalld is running: {}.",
                    zones
                        .iter()
                        .map(|z| z.place())
                        .collect::<Vec<_>>()
                        .join("; ")
                ),
            );
            for z in zones
                .iter()
                .filter(|z| !z.interfaces.is_empty() || !z.sources.is_empty())
            {
                let wide: Vec<&firewall::PortRange> = z
                    .ports
                    .iter()
                    .filter(|r| r.width() >= 1000 && r.to > 1024)
                    .collect();
                if wide.is_empty() {
                    continue;
                }
                let through = exposed_listeners(b, |s| {
                    wide.iter().any(|r| r.contains(s.protocol, s.local.port()))
                        && z.allows(s.protocol, s.local.port())
                            .is_some_and(|w| w.starts_with("it opens"))
                });
                let specs: Vec<String> = wide.iter().map(|r| r.spec()).collect();
                let mut argv = vec!["zone-close".to_string(), z.name.clone()];
                argv.extend(specs.iter().cloned());
                let (fix, change) = match op(&argv) {
                    Ok(close) => (
                        Fix::Bigman {
                            admin: true,
                            verb: "Close".into(),
                        },
                        Some((
                            Work::Admin(close),
                            Before::Ports {
                                ports: specs.clone(),
                            },
                        )),
                    ),
                    Err(e) => (
                        Fix::Blocked {
                            reason: format!("Bigman cannot close these ranges itself: {e}."),
                        },
                        None,
                    ),
                };
                let mut summary = format!(
                    "The {} zone lets other computers reach any program that listens on {}. It applies to {}.",
                    z.name,
                    specs.join(" and "),
                    z.place().trim_start_matches(&format!("the {} zone ", z.name))
                );
                summary.push_str(if through.is_empty() {
                    " Nothing uses that opening right now."
                } else {
                    " These programs are reachable only because of it:"
                });
                b.suggest(
                    format!("harden.firewall.open_range:{}", z.name),
                    "harden.firewall.open_range",
                    if through.is_empty() { Severity::Info } else { Severity::Review },
                    &format!("Close the open port range in the {} zone", z.name),
                    summary,
                    through.join("\n"),
                    "Fedora Workstation opens every port above 1024 so that programs you start just work. It also means a development server, a debugger or malware listening on a high port is reachable from the whole network.",
                    format!(
                        "Programs that wait for connections from other computers on high ports (KDE Connect and GSConnect, Spotify Connect, Steam Remote Play, game and development servers) stop being reachable on these networks. Allow one again with: sudo firewall-cmd --permanent --zone={} --add-port=PORT/tcp && sudo firewall-cmd --reload",
                        z.name
                    ),
                    fix,
                    change,
                );
            }
        }
        FirewallState::Ufw => b.ok(
            check,
            "ufw is on. Its rules are readable only by an administrator.",
        ),
        FirewallState::Unknown { reason } => {
            b.skip(check, SkipReason::PermissionDenied, reason.clone())
        }
    }
}

fn sysctl_rules(b: &mut Builder) {
    for k in KNOBS {
        let check = format!("Kernel setting {}", k.key);
        let Some(state) = b.inputs.sysctl.get(k.key) else {
            b.skip(
                &check,
                SkipReason::NotApplicable,
                "This kernel does not have the setting",
            );
            continue;
        };
        if state.value.trim() != "0" {
            b.ok(&check, format!("{} is {}.", k.key, state.value.trim()));
            continue;
        }
        let ours = file_name(std::path::Path::new(k.file));
        let mut evidence = vec![format!("{} = {}", k.key, state.value.trim())];
        for s in &state.set_by {
            evidence.push(format!(
                "Set to {} by {}{}",
                s.value,
                s.file.display(),
                s.package
                    .as_deref()
                    .map(|p| format!(" (installed by the {p} package)"))
                    .unwrap_or_default()
            ));
        }
        let mut summary = k.found.to_string();
        if let Some(s) = state.set_by.iter().rev().find(|s| s.value == "0") {
            summary.push_str(&match &s.package {
                Some(p) => format!(" The {p} package sets it, in {}.", s.file.display()),
                None => format!(" {} sets it.", s.file.display()),
            });
        }
        let later = state
            .set_by
            .iter()
            .find(|s| file_name(&s.file) > ours && s.value != k.value);
        let fix = match later {
            Some(s) => Fix::Blocked {
                reason: format!(
                    "{} sets it to {} and is read after Bigman's file, so it would undo the change at the next boot. Edit that file instead.",
                    s.file.display(),
                    s.value
                ),
            },
            None => Fix::Bigman { admin: true, verb: "Change".into() },
        };
        let change = Work::Admin(Op::SysctlSet(k.admin()));
        // Only a value of 0 is suggested, so the undo always puts back 0.
        let undo = Before::Fixed;
        b.suggest(
            k.rule.into(),
            k.rule,
            k.severity,
            k.title,
            summary,
            evidence.join("\n"),
            k.why,
            k.tradeoff.into(),
            fix,
            Some((change, undo)),
        );
        b.checked(&check);
    }
}

fn llmnr_rule(b: &mut Builder) {
    let check = "Name lookups on the local network (LLMNR)";
    let resolved = b
        .inputs
        .units
        .get("systemd-resolved.service")
        .is_some_and(|u| u.is_active());
    match b.inputs.llmnr.as_deref() {
        _ if !resolved => b.checked(check),
        None => b.skip(
            check,
            SkipReason::Failed,
            "resolvectl status did not report the LLMNR setting",
        ),
        Some("no") => b.ok(check, "systemd-resolved does not use LLMNR."),
        Some(mode) => {
            let change = Work::Admin(Op::LlmnrOff);
            let undo = Before::Fixed;
            b.suggest(
                "harden.name.llmnr".into(),
                "harden.name.llmnr",
                Severity::Info,
                "Stop asking the local network for computer names",
                format!("When a name is not in DNS, this computer asks everyone on the local network for it (LLMNR is \"{mode}\"). Any device on the same Wi-Fi can answer and send you to itself."),
                format!("resolvectl status: LLMNR={mode}"),
                "On public Wi-Fi, any device on the network can answer these questions, to collect sign-in attempts or redirect connections. Names ending in .local (mDNS) and normal DNS are not affected.",
                "Short names of computers on a network without a DNS server (\"nas\", \"printer\") may stop resolving. Use their .local name or address instead.".into(),
                Fix::Bigman { admin: true, verb: "Turn off".into() },
                Some((change, undo)),
            );
            b.checked(check);
        }
    }
}

fn screen_lock_rule(b: &mut Builder) {
    let check = "Screen lock";
    let Some(lock) = &b.inputs.screen_lock else {
        b.skip(
            check,
            SkipReason::NotApplicable,
            "Only GNOME and KDE Plasma lock settings are read",
        );
        return;
    };
    let never = !lock.auto_lock || lock.minutes == 0;
    if !never && lock.on_resume {
        b.ok(
            check,
            format!(
                "The screen locks after {} minutes and on resume.",
                lock.minutes
            ),
        );
        return;
    }
    let mut found = vec![];
    if !lock.auto_lock {
        found.push("does not lock by itself when you step away".to_string());
    } else if lock.minutes == 0 {
        found.push("never goes idle, so it never locks by itself".to_string());
    }
    if !lock.on_resume {
        found.push("does not lock when the computer wakes from sleep".to_string());
    }
    let raw = |k: &str| lock.raw.get(k).cloned().flatten();
    let (change, undo, evidence) = match lock.desktop {
        Desktop::Kde => {
            let mut set = vec![];
            let mut put_back = vec![];
            let mut touch = |key: &str, value: &str| {
                set.push(kde_write(key, Some(value)));
                put_back.push((key.to_string(), raw(key)));
            };
            if !lock.auto_lock {
                touch("Autolock", "true");
            }
            if lock.minutes == 0 {
                touch("Timeout", "5");
            }
            if !lock.on_resume {
                touch("LockOnResume", "true");
            }
            set.push(kde_reload());
            let evidence = ["Autolock", "Timeout", "LockOnResume"]
                .iter()
                .map(|k| {
                    format!(
                        "kscreenlockerrc [Daemon] {k}={}",
                        raw(k).unwrap_or_else(|| "(default)".into())
                    )
                })
                .collect::<Vec<_>>();
            (Work::User(Change::user(set)), put_back, evidence)
        }
        Desktop::Gnome => {
            let mut set = vec![];
            let mut put_back = vec![];
            let mut touch = |key: &str, value: &str| {
                if let Some(step) = gnome_write(key, Some(value)) {
                    set.push(step);
                    put_back.push((key.to_string(), raw(key)));
                }
            };
            if !lock.auto_lock {
                touch("lock-enabled", "true");
            }
            if lock.minutes == 0 {
                touch("idle-delay", "uint32 300");
            }
            if !lock.on_resume {
                touch("ubuntu-lock-on-suspend", "true");
            }
            let evidence = ["lock-enabled", "idle-delay", "ubuntu-lock-on-suspend"]
                .iter()
                .filter_map(|k| raw(k).map(|v| format!("{k} {v}")))
                .collect();
            (Work::User(Change::user(set)), put_back, evidence)
        }
    };
    let undo = Before::ScreenLock {
        desktop: lock.desktop,
        settings: undo,
    };
    // A key an administrator locked cannot be written as you, so the change would fail.
    let locked: Vec<&str> = [
        (!lock.auto_lock, "lock-enabled"),
        (lock.minutes == 0, "idle-delay"),
        (!lock.on_resume, "ubuntu-lock-on-suspend"),
    ]
    .into_iter()
    .filter(|(needed, key)| *needed && lock.locked.iter().any(|l| l == key))
    .map(|(_, key)| key)
    .collect();
    let mut evidence = evidence;
    evidence.extend(
        locked
            .iter()
            .map(|k| format!("{k}: locked by an administrator (dconf)")),
    );
    let fix = if locked.is_empty() {
        Fix::Bigman {
            admin: false,
            verb: "Turn on".into(),
        }
    } else {
        Fix::Blocked {
            reason: format!(
                "An administrator has locked {} for every account on this computer (a dconf lock under /etc/dconf/db), so only they can change it.",
                locked.join(" and ")
            ),
        }
    };
    b.suggest(
        "harden.screen_lock".into(),
        "harden.screen_lock",
        Severity::Review,
        "Lock the screen when you step away",
        format!("Your screen {}.", found.join(" and ")),
        evidence.join("\n"),
        "An unlocked session lets anyone at the keyboard read your mail, use your logged-in accounts or run a command as you in seconds.",
        "You type your password when you come back after five minutes away, or after the computer sleeps. You can pick a longer delay in your desktop's screen-locking settings.".into(),
        fix,
        Some((change, undo)),
    );
    b.checked(check);
}

fn root_encrypted(inputs: &Inputs) -> Option<bool> {
    inputs.encryption.as_ref().map(|m| {
        m.iter()
            .filter(|m| m.mount == "/" || m.mount == "/home")
            .all(|m| m.encrypted)
    })
}

fn boot_rules(b: &mut Builder) {
    let check = "Automatic login";
    if b.inputs.autologin.is_empty() {
        b.ok(check, "Nobody is logged in automatically at startup.");
    } else {
        let a = &b.inputs.autologin[0];
        let unencrypted = root_encrypted(b.inputs) == Some(false);
        let steps = match a.manager.as_str() {
            "gdm" => format!("Open Settings > Users and turn off Automatic Login, or, as administrator, delete the AutomaticLoginEnable and AutomaticLogin lines from {}.", a.file.display()),
            "lightdm" => format!("As administrator, delete the autologin-user line from {}.", a.file.display()),
            _ => format!("Open System Settings > Login Screen > Behavior and turn off automatic login, or, as administrator, delete the User= line under [Autologin] in {}.", a.file.display()),
        };
        b.suggest(
            "harden.autologin".into(),
            "harden.autologin",
            if unencrypted { Severity::Review } else { Severity::Info },
            "Ask for a password at startup",
            format!(
                "{} logs in {} at startup without a password.{}",
                a.manager,
                a.user,
                if unencrypted { " The disk is not encrypted either, so anyone who switches the computer on gets your session." } else { "" }
            ),
            b.inputs.autologin.iter().map(|a| format!("{}: logs in {}", a.file.display(), a.user)).collect::<Vec<_>>().join("\n"),
            "Whoever turns the computer on, or steals it, is logged in as you with your browser sessions and keys.",
            "You type your password once after each start.".into(),
            Fix::Manual { steps },
            None,
        );
        b.checked(check);
    }

    let check = "Disk encryption";
    match root_encrypted(b.inputs) {
        None => b.skip(
            check,
            SkipReason::Failed,
            "lsblk did not describe the disks",
        ),
        Some(true) => b.ok(
            check,
            "The system and home folders are on an encrypted disk.",
        ),
        Some(false) => {
            let mounts = b
                .inputs
                .encryption
                .iter()
                .flatten()
                .filter(|m| m.mount == "/" || m.mount == "/home")
                .map(|m| {
                    format!(
                        "{}: {}",
                        m.mount,
                        if m.encrypted {
                            "encrypted"
                        } else {
                            "not encrypted"
                        }
                    )
                })
                .collect::<Vec<_>>();
            b.suggest(
                "harden.disk_encryption".into(),
                "harden.disk_encryption",
                Severity::Info,
                "Encrypt the disk",
                "Your files are stored unencrypted. Anyone who takes the disk out, or boots the laptop from a USB stick, can read them.".into(),
                mounts.join("\n"),
                "Full-disk encryption protects everything on a lost or stolen computer, including saved passwords and SSH keys.",
                "You type a passphrase every time the computer starts.".into(),
                Fix::Manual {
                    steps: "Encryption is chosen when installing. Back up your files, then reinstall with \"Encrypt my data\" (Fedora) or \"Use LVM and encryption\" (Ubuntu, Debian). Bigman cannot encrypt a disk that is in use.".into(),
                },
                None,
            );
            b.checked(check);
        }
    }

    let check = "Secure Boot";
    match b.inputs.secure_boot {
        None => b.skip(
            check,
            SkipReason::NotApplicable,
            "This computer did not start with UEFI, or the Secure Boot variable is unreadable",
        ),
        Some(true) => b.ok(check, "Secure Boot is on."),
        Some(false) => {
            b.suggest(
                "harden.secure_boot".into(),
                "harden.secure_boot",
                Severity::Info,
                "Turn on Secure Boot",
                "Secure Boot is off, so the firmware starts any boot loader and kernel, including a modified one.".into(),
                "SecureBoot EFI variable: 0".into(),
                "Secure Boot stops boot-level malware (bootkits) that would load before Linux and hide from everything running after it.",
                "Kernel modules you built or installed outside the distribution (NVIDIA from a third-party repository, VirtualBox) stop loading until their signing key is enrolled.".into(),
                Fix::Manual {
                    steps: "If you use out-of-tree kernel modules, enroll their signing key first (for example sudo mokutil --import with the key your distribution documents). Then restart, open the firmware setup (usually F2, F12 or Delete at power-on) and turn Secure Boot on.".into(),
                },
                None,
            );
            b.checked(check);
        }
    }
}

fn account_rules(b: &mut Builder) {
    let check = "Groups that grant administrator access";
    let user = b.inputs.user.clone();
    if b.inputs.groups.iter().any(|g| g == "docker") && !user.is_empty() {
        b.suggest(
            "harden.group.docker".into(),
            "harden.group.docker",
            Severity::Review,
            "Leave the docker group",
            format!("{user} is in the docker group. Any program you run can start a container that mounts the whole disk, which is the same as having administrator rights without a password."),
            format!("{user} is a member of docker"),
            "Malware running as you would otherwise become root through the Docker socket, without any prompt.",
            "docker commands need sudo, or switch to rootless Docker or Podman, which run containers without root. The change applies from your next login.".into(),
            Fix::Bigman { admin: true, verb: "Leave".into() },
            Some((Work::Admin(Op::DockerLeave), Before::Fixed)),
        );
        b.checked(check);
    } else if b.inputs.groups.is_empty() {
        b.skip(
            check,
            SkipReason::Unreadable,
            "/etc/group could not be read",
        );
    } else {
        b.ok(check, "You are not in the docker group.");
    }

    let check = "Home folder privacy";
    match &b.inputs.home {
        None => b.skip(
            check,
            SkipReason::Unreadable,
            "The home folder's permissions could not be read",
        ),
        Some(h) if h.mode & 0o007 == 0 => b.ok(
            check,
            format!(
                "Only you can open {} (mode {:o}).",
                h.path.display(),
                h.mode & 0o777
            ),
        ),
        Some(h) => {
            let path = h.path.to_string_lossy().into_owned();
            let new = h.mode & 0o770;
            b.suggest(
                "harden.home.readable".into(),
                "harden.home.readable",
                if h.other_accounts.is_empty() { Severity::Info } else { Severity::Review },
                "Make your home folder private",
                format!(
                    "Other accounts on this computer can open {path} (mode {:o}).{}",
                    h.mode & 0o777,
                    if h.other_accounts.is_empty() { String::new() } else { format!(" Accounts that can: {}.", h.other_accounts.join(", ")) }
                ),
                format!("{path} mode {:o}", h.mode & 0o777),
                "Files you never shared, such as documents, shell history and project folders, are readable by other people's accounts and by system services that get compromised.",
                "Other accounts can no longer open files in your home folder, including a ~/public_html website if you serve one.".into(),
                Fix::Bigman { admin: false, verb: "Make private".into() },
                Some((
                    Work::User(Change::user(vec![run(&["chmod", &format!("{new:o}"), &path])])),
                    Before::Mode { mode: h.mode & 0o7777 },
                )),
            );
            b.checked(check);
        }
    }

    let check = "npm install scripts";
    match b.inputs.npm.as_ref() {
        None => b.checked(check),
        Some(n) if n.ignore_scripts == "true" => b.ok(
            check,
            "npm does not run dependency install scripts (ignore-scripts=true).",
        ),
        Some(n) if n.blocks_by_default() => b.ok(
            check,
            format!(
                "npm {} runs dependency install scripts only for packages your project allows.",
                n.version
            ),
        ),
        Some(n) => {
            let value = &n.ignore_scripts;
            b.suggest(
                "harden.npm.ignore_scripts".into(),
                "harden.npm.ignore_scripts",
                Severity::Info,
                "Stop npm from running install scripts",
                format!("npm runs every dependency's install scripts during npm install (ignore-scripts is {value})."),
                format!("npm {}\nnpm config get ignore-scripts: {value}", n.version),
                "Self-spreading npm worms (Shai-Hulud in 2025) ran from postinstall scripts, stealing tokens the moment a poisoned version was installed. npm 12, pnpm 10 and Bun skip these scripts by default; this npm does not.",
                "Packages that build something at install time (native add-ons, esbuild, sharp, Prisma) need npm rebuild <package> or an explicit allow. Bigman's Inspect tab shows which of your packages have install scripts.".into(),
                Fix::Bigman { admin: false, verb: "Turn off scripts".into() },
                Some((
                    Work::User(Change::user(vec![run(&["npm", "config", "set", "ignore-scripts", "true", "--location=user"])])),
                    Before::Fixed,
                )),
            );
            b.checked(check);
        }
    }
}

/// The hardening rules over gathered inputs. Suggestions in `kept` are marked
/// and listed last.
pub fn assess(
    inputs: &Inputs,
    kept: &BTreeSet<String>,
) -> (Vec<Suggestion>, Vec<InPlace>, Coverage) {
    let mut b = Builder {
        inputs,
        suggestions: vec![],
        in_place: vec![],
        coverage: Coverage::default(),
    };
    daemons(&mut b);
    firewall_rules(&mut b);
    sysctl_rules(&mut b);
    llmnr_rule(&mut b);
    screen_lock_rule(&mut b);
    boot_rules(&mut b);
    account_rules(&mut b);
    packages::assess(&mut b);
    ssh::assess(&mut b);
    files::assess(&mut b);
    editor::assess(&mut b);
    for (what, why, detail) in &inputs.unread {
        b.skip(what, *why, detail.clone());
    }
    for s in &mut b.suggestions {
        s.kept = kept.contains(&s.id);
    }
    b.suggestions
        .sort_by_key(|s| (s.kept, std::cmp::Reverse(s.severity)));
    b.coverage.push("Read-only: settings, service states and logs were read without administrator rights. Nothing changes until you confirm a previewed change.".into());
    (b.suggestions, b.in_place, b.coverage)
}

const KEPT: &str = "hardening-kept.json";
const APPLIED: &str = "hardening-applied.json";

pub fn kept(store: &Store) -> BTreeSet<String> {
    store.read(KEPT).unwrap_or_default()
}

fn records(store: &Store) -> Vec<Record> {
    store.read(APPLIED).unwrap_or_default()
}

/// What a record says the change replaced: `before`, or for an older record,
/// what its stored steps show. Those steps are only read here, never run, and
/// what comes out is checked by [`undo_change`] like any other record.
fn before_of(r: &Record) -> Option<Before> {
    r.before
        .clone()
        .or_else(|| legacy_before(&r.id, r.revert.as_ref()?))
}

/// The commands a change or undo runs, as the preview shows them.
pub fn describe(work: &Work) -> Result<String> {
    Ok(match work {
        Work::User(c) => c.describe(),
        Work::Admin(op) => {
            bigman_admin::plan::render(&crate::privileged::explain(op)?.report.steps)
        }
    })
}

/// Changes Bigman made, each with its undo as it will run, or why it cannot.
fn applied(store: &Store) -> Vec<AppliedChange> {
    records(store)
        .into_iter()
        .map(|r| AppliedChange {
            undo: match before_of(&r)
                .context(UNREADABLE)
                .and_then(|b| describe(&undo_change(&r.id, &b)?))
            {
                Ok(text) => text,
                Err(e) => e.to_string(),
            },
            id: r.id,
            title: r.title,
            at: r.at,
        })
        .collect()
}

/// Without the administrator entry point, an administrator change of more
/// than one step is not made by Bigman: such a suggestion offers the steps to
/// run yourself instead of a button whose preview would refuse.
fn without_entry_point(suggestions: &mut [Suggestion]) {
    if crate::privileged::entry_point().is_some() {
        return;
    }
    for s in suggestions {
        let Some((Work::Admin(op), _)) = &s.change else {
            continue;
        };
        if !matches!(s.fix, Fix::Bigman { .. }) {
            continue;
        }
        if let Ok(e) = crate::privileged::explain(op) {
            if let crate::privileged::Via::Refused { why } = e.via {
                s.fix = Fix::Manual { steps: why };
            }
        }
    }
}

/// The report form of a review: one finding per open suggestion.
pub fn report_of(suggestions: &[Suggestion], coverage: Coverage) -> Report {
    let mut r = Report::new("Hardening review", "This computer's settings");
    for s in suggestions.iter().filter(|s| !s.kept) {
        let next = match &s.fix {
            Fix::Bigman { .. } => format!(
                "{}. Preview the change in Protect > Hardening or with bigman harden {}.",
                s.title, s.id
            ),
            Fix::Manual { steps } => steps.clone(),
            Fix::Blocked { reason } => reason.clone(),
        };
        r.add(&s.rule, s.severity, &s.summary, &s.evidence, &next);
    }
    let kept = suggestions.iter().filter(|s| s.kept).count();
    r.coverage = coverage;
    if kept > 0 {
        r.coverage.push(format!(
            "You chose to leave {kept} setting{} as {}; {} not counted.",
            if kept == 1 { "" } else { "s" },
            if kept == 1 { "it is" } else { "they are" },
            if kept == 1 { "it is" } else { "they are" }
        ));
    }
    r
}

/// Gathers, assesses and reads Bigman's own records.
pub fn review(store: &Store, stop: &Cancel) -> Result<HardeningReview> {
    let inputs = gather::gather(stop);
    let (mut suggestions, in_place, coverage) = assess(&inputs, &kept(store));
    without_entry_point(&mut suggestions);
    Ok(HardeningReview {
        report: report_of(&suggestions, coverage),
        suggestions,
        in_place,
        applied: applied(store),
    })
}

/// The open suggestion with this id and the change Bigman would make for it.
pub fn find(store: &Store, id: &str, stop: &Cancel) -> Result<(Suggestion, Work, Before)> {
    let review = review(store, stop)?;
    let s = review
        .suggestions
        .into_iter()
        .find(|s| s.id == id)
        .context(
            "This suggestion no longer applies: the setting may have changed since you last looked",
        )?;
    match &s.fix {
        Fix::Bigman { .. } => {}
        Fix::Manual { .. } => {
            bail!("Bigman does not make this change itself; follow the steps shown with it")
        }
        Fix::Blocked { reason } => bail!("{reason}"),
    }
    let (change, undo) = s
        .change
        .clone()
        .context("This suggestion has no change Bigman can make")?;
    Ok((s, change, undo))
}

/// Makes the change, records what it replaced, and checks that it took.
pub fn apply(store: &Store, id: &str, stop: &Cancel) -> Result<String> {
    let (s, work, before) = find(store, id, stop)?;
    // Refused before anything changes when no undo could be worked out later.
    undo_change(&s.id, &before)?;
    let before = match &work {
        Work::User(c) => {
            c.confirmed(store, stop)?;
            before
        }
        // What root found and replaced, when it says and Bigman can undo it;
        // otherwise what the review saw.
        Work::Admin(op) => match crate::privileged::run(op, stop) {
            Ok(report) => report
                .before
                .and_then(|b| reported_before(&s.id, b))
                .unwrap_or(before),
            Err(e) => {
                // A step failed after others had run: part of the change is
                // in place. It gets its record like a finished one, saying so,
                // so its Undo is offered and can put back the steps that ran.
                let Some(partial) = e
                    .downcast_ref::<crate::privileged::Incomplete>()
                    .filter(|p| p.ran > 0)
                else {
                    return Err(e);
                };
                let before = partial
                    .before
                    .clone()
                    .and_then(|b| reported_before(&s.id, b))
                    .unwrap_or(before);
                // When none of the steps that ran is one its Undo puts back
                // (a folder made, the setting itself never written), a record
                // would offer an Undo that only ever says there is nothing to
                // change.
                let nothing_to_undo = undo_change(&s.id, &before)
                    .and_then(|w| describe(&w))
                    .is_err_and(|u| u.to_string().starts_with("Nothing to change"));
                if nothing_to_undo {
                    bail!("{e}\nNone of the steps that ran changed the setting itself, so there is nothing to undo.");
                }
                remember(store, &s, before, Some((partial.ran, partial.steps)))?;
                bail!(
                    "{e}\nBigman kept a record of this change, marked as not completed: its Undo (bigman harden {} --undo) puts back the steps that ran.",
                    s.id
                );
            }
        },
    };
    remember(store, &s, before, None)?;
    let after = review(store, stop)?;
    Ok(if after.suggestions.iter().any(|x| x.id == s.id) {
        format!("{}: the commands finished, but Bigman still sees the old setting. Some changes apply from your next login; check again then.", s.title)
    } else {
        format!(
            "{}: done. Bigman checked again and the new setting is in place.",
            s.title
        )
    })
}

/// Records a change Bigman made to `s` and what it replaced, in place of any
/// earlier record of the same change. `partial` is how many of its steps ran,
/// of how many, when a step failed part-way: the record's title then says so
/// wherever the change and its Undo are listed.
fn remember(
    store: &Store,
    s: &Suggestion,
    before: Before,
    partial: Option<(usize, usize)>,
) -> Result<()> {
    let mut done = records(store);
    done.retain(|a| a.id != s.id);
    done.push(Record {
        id: s.id.clone(),
        title: match partial {
            Some((ran, steps)) => {
                format!("{} (not completed: {ran} of {steps} steps ran)", s.title)
            }
            None => s.title.clone(),
        },
        at: now(),
        before: Some(before),
        revert: None,
    });
    store.write(APPLIED, &done)
}

const UNREADABLE: &str = "Bigman cannot tell from its record what this change replaced, so it cannot undo it. Put the setting back yourself.";

/// What the entry point reported a change replaced, as a record keeps it,
/// when the undo for `id` can be worked out from it.
fn reported_before(id: &str, value: serde_json::Value) -> Option<Before> {
    let before =
        if let (Some(enabled), Some(started)) = (value.get("enabled"), value.get("started")) {
            Before::Units {
                enabled: serde_json::from_value(enabled.clone()).ok()?,
                started: serde_json::from_value(started.clone()).ok()?,
            }
        } else {
            Before::Ports {
                ports: serde_json::from_value(value.get("ports")?.clone()).ok()?,
            }
        };
    undo_change(id, &before).ok().map(|_| before)
}

/// A change Bigman made and the undo it runs, worked out now from the record.
/// The preview shows exactly this change and the undo runs exactly it.
pub fn undo_plan(store: &Store, id: &str) -> Result<(AppliedChange, Work)> {
    let r = records(store)
        .into_iter()
        .find(|a| a.id == id)
        .context("Bigman has no record of making this change")?;
    let work = undo_change(&r.id, &before_of(&r).context(UNREADABLE)?)?;
    Ok((
        AppliedChange {
            undo: describe(&work)?,
            id: r.id,
            title: r.title,
            at: r.at,
        },
        work,
    ))
}

pub fn undo(store: &Store, id: &str, stop: &Cancel) -> Result<String> {
    let (a, work) = undo_plan(store, id)?;
    match &work {
        Work::User(c) => c.confirmed(store, stop)?,
        Work::Admin(op) => {
            crate::privileged::run(op, stop)?;
        }
    }
    let mut done = records(store);
    done.retain(|x| x.id != id);
    store.write(APPLIED, &done)?;
    Ok(format!("Put back as it was before \"{}\".", a.title))
}

const SCREEN_LOCK_KEYS: &[(&str, &str)] = &[
    ("lock-enabled", "org.gnome.desktop.screensaver"),
    ("idle-delay", "org.gnome.desktop.session"),
    ("ubuntu-lock-on-suspend", "org.gnome.desktop.screensaver"),
];
const KDE_LOCK_KEYS: &[&str] = &["Autolock", "Timeout", "LockOnResume"];

/// Sets one GNOME screen-lock key, or resets it to the default with `None`.
/// None for a key Bigman does not change.
fn gnome_write(key: &str, value: Option<&str>) -> Option<Step> {
    let (_, schema) = SCREEN_LOCK_KEYS.iter().find(|(k, _)| *k == key)?;
    Some(match value {
        Some(v) => run(&["gsettings", "set", schema, key, v]),
        None => run(&["gsettings", "reset", schema, key]),
    })
}

/// Sets one KDE screen-locker key, or deletes it with `None`.
fn kde_write(key: &str, value: Option<&str>) -> Step {
    let mut argv = vec![
        "kwriteconfig6",
        "--file",
        "kscreenlockerrc",
        "--group",
        "Daemon",
        "--key",
        key,
    ];
    argv.push(value.unwrap_or("--delete"));
    run(&argv)
}

fn kde_reload() -> Step {
    run(&[
        "dbus-send",
        "--session",
        "--type=method_call",
        "--dest=org.freedesktop.ScreenSaver",
        "/ScreenSaver",
        "org.kde.screensaver.configure",
    ])
}

/// The undo of the change for suggestion `id`, from what the change replaced.
/// Every value is checked against what that change could have replaced (and
/// the entry point checks an administrator undo's values again, as root); the
/// account and home folder come from this process, not the record.
pub fn undo_change(id: &str, before: &Before) -> Result<Work> {
    let unexpected = || {
        anyhow::anyhow!("Bigman's record of this change does not match a change Bigman makes, so it will not undo it. Put the setting back yourself.")
    };
    let admin = |argv: Vec<String>| op(&argv).map(Work::Admin).map_err(|_| unexpected());
    if let Some(d) = DAEMONS.iter().find(|d| daemon_id(d) == id) {
        let Before::Units { enabled, started } = before else {
            return Err(unexpected());
        };
        let mut argv = vec![format!("service-on.{}", d.key)];
        for u in enabled {
            argv.extend(["--enable".to_string(), u.clone()]);
        }
        for u in started {
            argv.extend(["--start".to_string(), u.clone()]);
        }
        return admin(argv);
    }
    if let Some(k) = KNOBS.iter().find(|k| k.rule == id) {
        if *before != Before::Fixed {
            return Err(unexpected());
        }
        return Ok(Work::Admin(Op::SysctlReset(k.admin())));
    }
    if let Some(zone) = id.strip_prefix("harden.firewall.open_range:") {
        let Before::Ports { ports } = before else {
            return Err(unexpected());
        };
        let mut argv = vec!["zone-reopen".to_string(), zone.to_string()];
        argv.extend(ports.iter().cloned());
        return admin(argv);
    }
    let home = crate::store::home();
    let yours = |c: Option<Change>| c.map(Work::User).ok_or_else(unexpected);
    if let Some(manager) = id.strip_prefix(packages::RULE) {
        let (
            Some(manager),
            Before::Added {
                text,
                created,
                folder,
            },
        ) = (manager.strip_prefix(':'), before)
        else {
            return Err(unexpected());
        };
        return yours(packages::undo(manager, text, *created, *folder, &home));
    }
    Ok(match (id, before) {
        (editor::RULE, Before::Added { text, created, .. }) => {
            yours(editor::undo(text, *created, &home))?
        }
        (ssh::FORWARD | ssh::HOST_KEYS, Before::Lines { lines }) => {
            yours(ssh::undo(id, lines, &home))?
        }
        (files::RULE, Before::Modes { files }) => yours(files::undo(files, &home))?,
        ("harden.firewall.off", Before::Firewall { name }) => Work::Admin(Op::FirewallOff(
            Firewall::from_name(name).ok_or_else(unexpected)?,
        )),
        ("harden.name.llmnr", Before::Fixed) => Work::Admin(Op::LlmnrOn),
        ("harden.group.docker", Before::Fixed) => Work::Admin(Op::DockerJoin),
        ("harden.npm.ignore_scripts", Before::Fixed) => Work::User(Change::user(vec![run(&[
            "npm",
            "config",
            "delete",
            "ignore-scripts",
            "--location=user",
        ])])),
        ("harden.home.readable", Before::Mode { mode }) if *mode <= 0o7777 => {
            Work::User(Change::user(vec![run(&[
                "chmod",
                &format!("{mode:o}"),
                &home.to_string_lossy(),
            ])]))
        }
        ("harden.screen_lock", Before::ScreenLock { desktop, settings })
            if !settings.is_empty() =>
        {
            let mut steps = vec![];
            for (key, value) in settings {
                steps.push(match desktop {
                    Desktop::Gnome => gnome_write(key, value.as_deref()).ok_or_else(unexpected)?,
                    Desktop::Kde if KDE_LOCK_KEYS.contains(&key.as_str()) => {
                        kde_write(key, value.as_deref())
                    }
                    Desktop::Kde => return Err(unexpected()),
                });
            }
            if *desktop == Desktop::Kde {
                steps.push(kde_reload());
            }
            Work::User(Change::user(steps))
        }
        _ => return Err(unexpected()),
    })
}

/// What an older record's stored steps show the change replaced. Only the
/// shapes Bigman wrote are understood; anything else gives None.
fn legacy_before(id: &str, revert: &Change) -> Option<Before> {
    let argvs: Vec<&[String]> = revert
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Run { argv } => Some(argv.as_slice()),
            _ => None,
        })
        .collect();
    fn words(a: &[String]) -> Vec<&str> {
        a.iter().map(String::as_str).collect()
    }
    if DAEMONS.iter().any(|d| daemon_id(d) == id) {
        let (mut enabled, mut started) = (vec![], vec![]);
        for a in &argvs {
            match words(a).as_slice() {
                ["systemctl", "enable", "--now", units @ ..] => {
                    enabled.extend(units.iter().map(|u| u.to_string()))
                }
                ["systemctl", "start", units @ ..] => {
                    started.extend(units.iter().map(|u| u.to_string()))
                }
                _ => return None,
            }
        }
        return Some(Before::Units { enabled, started });
    }
    if id.starts_with("harden.firewall.open_range:") {
        let ports = argvs
            .first()?
            .iter()
            .filter_map(|w| w.strip_prefix("--add-port="))
            .map(String::from)
            .collect();
        return Some(Before::Ports { ports });
    }
    Some(match id {
        "harden.firewall.off" => Before::Firewall {
            name: if words(argvs.first()?).first() == Some(&"ufw") {
                "ufw".into()
            } else {
                "firewalld".into()
            },
        },
        "harden.home.readable" => match words(argvs.first()?).as_slice() {
            ["chmod", mode, _] => Before::Mode {
                mode: u32::from_str_radix(mode, 8).ok()?,
            },
            _ => return None,
        },
        "harden.screen_lock" => {
            let mut settings = vec![];
            let mut desktop = Desktop::Gnome;
            for a in &argvs {
                match words(a).as_slice() {
                    ["gsettings", "set", _, key, value] => {
                        settings.push((key.to_string(), Some(value.to_string())))
                    }
                    ["gsettings", "reset", _, key] => settings.push((key.to_string(), None)),
                    ["kwriteconfig6", .., "--key", key, value] => {
                        desktop = Desktop::Kde;
                        let value = (*value != "--delete").then(|| value.to_string());
                        settings.push((key.to_string(), value));
                    }
                    ["dbus-send", ..] => {}
                    _ => return None,
                }
            }
            Before::ScreenLock { desktop, settings }
        }
        _ => Before::Fixed,
    })
}

/// Stops (or resumes) suggesting this change.
pub fn keep(store: &Store, id: &str, keep: bool) -> Result<()> {
    let mut set = kept(store);
    if keep {
        set.insert(id.into());
    } else {
        set.remove(id);
    }
    store.write(KEPT, &set)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change as a test compares it: the entry point's operation and values,
    /// or the commands run as you.
    fn shown(w: &Work) -> String {
        match w {
            Work::Admin(op) => op.argv().join(" "),
            Work::User(c) => c.describe(),
        }
    }

    fn sshd_on() -> Inputs {
        let mut units = BTreeMap::new();
        units.insert(
            "sshd.service".into(),
            UnitState {
                load: "loaded".into(),
                enabled: "enabled".into(),
                active: "active".into(),
            },
        );
        units.insert(
            "sshd.socket".into(),
            UnitState {
                load: "loaded".into(),
                enabled: "disabled".into(),
                active: "inactive".into(),
            },
        );
        Inputs {
            now: 1_800_000_000,
            user: "user".into(),
            units,
            listeners: serde_json::from_str(r#"[{"protocol":"tcp","local":"0.0.0.0:22","remote":null,"state":"listen","uid":0,"process":null}]"#).unwrap(),
            firewall: FirewallState::Off { installed: None },
            logins: Some(LoginHistory { since: 1_800_000_000 - 40 * 86_400, logins: vec![], read: vec!["the system journal".into()] }),
            ..Default::default()
        }
    }

    #[test]
    fn an_unused_ssh_server_open_to_every_network_is_worth_a_look() {
        let (s, _, _) = assess(&sshd_on(), &BTreeSet::new());
        let ssh = s.iter().find(|s| s.id == "harden.sshd").unwrap();
        assert_eq!(ssh.severity, Severity::Review);
        assert!(
            ssh.summary.contains("No firewall is running"),
            "{}",
            ssh.summary
        );
        assert!(
            ssh.summary.contains("in the last 40 days"),
            "{}",
            ssh.summary
        );
        let (change, before) = ssh.change.clone().unwrap();
        assert_eq!(shown(&change), "service-off.sshd");
        assert_eq!(
            shown(&undo_change(&ssh.id, &before).unwrap()),
            "service-on.sshd --enable sshd.service"
        );
    }

    #[test]
    fn recent_logins_and_a_remote_session_change_the_advice() {
        let mut i = sshd_on();
        i.logins.as_mut().unwrap().logins.push(RemoteLogin {
            at: i.now - 86_400,
            user: "user".into(),
            from: "192.0.2.4".into(),
        });
        i.remote_sessions.push("session 7 from 192.0.2.4".into());
        let (s, _, _) = assess(&i, &BTreeSet::new());
        let ssh = s.iter().find(|s| s.id == "harden.sshd").unwrap();
        assert_eq!(ssh.severity, Severity::Info);
        assert!(ssh.summary.contains("yesterday by user from 192.0.2.4"));
        assert!(matches!(ssh.fix, Fix::Blocked { .. }));
    }

    #[test]
    fn kept_suggestions_go_last_and_leave_the_report() {
        let mut i = sshd_on();
        i.groups = vec!["docker".into()];
        let kept: BTreeSet<String> = ["harden.sshd".to_string()].into();
        let (s, _, coverage) = assess(&i, &kept);
        assert!(s.last().unwrap().kept);
        let r = report_of(&s, coverage);
        assert!(r.findings.iter().all(|f| f.rule != "harden.sshd"));
        assert!(r
            .coverage
            .notes
            .iter()
            .any(|n| n.contains("leave 1 setting")));
    }

    #[test]
    fn a_screen_lock_key_an_administrator_locked_is_not_offered_as_a_change() {
        let lock = |locked: Vec<String>| Inputs {
            screen_lock: Some(ScreenLock {
                desktop: Desktop::Gnome,
                auto_lock: false,
                minutes: 5,
                on_resume: true,
                raw: [("lock-enabled".to_string(), Some("false".to_string()))].into(),
                locked,
            }),
            ..Default::default()
        };
        let (s, _, _) = assess(&lock(vec![]), &BTreeSet::new());
        assert!(matches!(s[0].fix, Fix::Bigman { admin: false, .. }));
        // A lock on a key the change does not touch changes nothing.
        let (s, _, _) = assess(&lock(vec!["idle-delay".into()]), &BTreeSet::new());
        assert!(matches!(s[0].fix, Fix::Bigman { .. }));
        let (s, _, _) = assess(&lock(vec!["lock-enabled".into()]), &BTreeSet::new());
        assert!(
            matches!(&s[0].fix, Fix::Blocked { reason } if reason.contains("locked lock-enabled"))
        );
        assert!(s[0]
            .evidence
            .contains("lock-enabled: locked by an administrator"));
    }

    #[test]
    fn a_later_sysctl_file_blocks_the_change() {
        let mut i = Inputs::default();
        i.sysctl.insert(
            "kernel.yama.ptrace_scope".into(),
            SysctlState {
                value: "0".into(),
                set_by: vec![SysctlSetting {
                    file: "/etc/sysctl.d/50-cursor.conf".into(),
                    value: "0".into(),
                    package: Some("cursor".into()),
                }],
            },
        );
        let (s, _, _) = assess(&i, &BTreeSet::new());
        assert!(s[0]
            .summary
            .contains("The cursor package sets it, in /etc/sysctl.d/50-cursor.conf."));
        assert!(matches!(s[0].fix, Fix::Bigman { .. }));
        i.sysctl
            .get_mut("kernel.yama.ptrace_scope")
            .unwrap()
            .set_by
            .push(SysctlSetting {
                file: "/etc/sysctl.d/99-sysctl.conf".into(),
                value: "0".into(),
                package: None,
            });
        let (s, _, _) = assess(&i, &BTreeSet::new());
        assert!(matches!(&s[0].fix, Fix::Blocked { reason } if reason.contains("99-sysctl.conf")));
    }

    #[test]
    fn every_change_bigman_offers_has_an_undo_it_can_work_out() {
        let mut i = sshd_on();
        i.firewall = FirewallState::Off {
            installed: Some("firewalld".into()),
        };
        i.sysctl.insert(
            "kernel.kptr_restrict".into(),
            SysctlState {
                value: "0".into(),
                set_by: vec![],
            },
        );
        i.units.insert(
            "systemd-resolved.service".into(),
            UnitState {
                load: "loaded".into(),
                enabled: "enabled".into(),
                active: "active".into(),
            },
        );
        i.llmnr = Some("yes".into());
        i.groups = vec!["docker".into()];
        i.home = Some(HomeState {
            path: "/home/user".into(),
            mode: 0o755,
            other_accounts: vec![],
        });
        i.npm = Some(NpmState {
            version: "10.9.0".into(),
            ignore_scripts: "false".into(),
        });
        i.screen_lock = Some(ScreenLock {
            desktop: Desktop::Kde,
            auto_lock: false,
            minutes: 0,
            on_resume: true,
            raw: [("Timeout".to_string(), Some("0".to_string()))].into(),
            locked: vec![],
        });
        let (s, _, _) = assess(&i, &BTreeSet::new());
        let offered: Vec<&Suggestion> = s
            .iter()
            .filter(|s| matches!(s.fix, Fix::Bigman { .. }))
            .collect();
        assert!(offered.len() >= 8, "{offered:?}");
        for s in offered {
            let (change, before) = s.change.clone().unwrap();
            // The record goes through the store as JSON.
            let before: Before =
                serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();
            let undo = undo_change(&s.id, &before).unwrap_or_else(|e| panic!("{}: {e}", s.id));
            assert_eq!(undo.admin(), change.admin(), "{}", s.id);
            // Both are operations the entry point accepts as they are.
            if let (Work::Admin(a), Work::Admin(b)) = (&change, &undo) {
                assert_eq!(&Op::parse(&a.argv()).unwrap(), a);
                assert_eq!(&Op::parse(&b.argv()).unwrap(), b);
            }
        }
        let lock = s.iter().find(|s| s.id == "harden.screen_lock").unwrap();
        let (_, before) = lock.change.clone().unwrap();
        assert_eq!(
            shown(&undo_change(&lock.id, &before).unwrap()),
            "kwriteconfig6 --file kscreenlockerrc --group Daemon --key Autolock --delete\n\
             kwriteconfig6 --file kscreenlockerrc --group Daemon --key Timeout 0\n\
             dbus-send --session --type=method_call --dest=org.freedesktop.ScreenSaver /ScreenSaver org.kde.screensaver.configure"
        );
    }

    #[test]
    fn a_record_from_an_older_bigman_is_undone_by_what_it_replaced() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let old = serde_json::json!([
            {"id": "harden.sshd", "title": "Turn off the SSH server", "at": 1,
             "undo": "systemctl enable --now sshd.service\nsystemctl start sshd.socket",
             "revert": {"admin": true, "steps": [
                 {"step": "run", "argv": ["systemctl", "enable", "--now", "sshd.service"]},
                 {"step": "run", "argv": ["systemctl", "start", "sshd.socket"]}]}},
            {"id": "harden.firewall.open_range:FedoraWorkstation", "title": "Close", "at": 2,
             "undo": "",
             "revert": {"admin": true, "steps": [
                 {"step": "run", "argv": ["firewall-cmd", "--permanent", "--zone=FedoraWorkstation", "--add-port=1025-65535/tcp", "--add-port=1025-65535/udp"]},
                 {"step": "run", "argv": ["firewall-cmd", "--reload"]}]}},
            {"id": "harden.screen_lock", "title": "Lock", "at": 3, "undo": "",
             "revert": {"admin": false, "steps": [
                 {"step": "run", "argv": ["gsettings", "set", "org.gnome.desktop.screensaver", "lock-enabled", "false"]},
                 {"step": "run", "argv": ["gsettings", "reset", "org.gnome.desktop.session", "idle-delay"]}]}},
            {"id": "harden.sysctl.ptrace_scope", "title": "Ptrace", "at": 4, "undo": "",
             "revert": {"admin": true, "steps": [
                 {"step": "remove", "path": "/etc/sysctl.d/90-bigman-ptrace-scope.conf"},
                 {"step": "run", "argv": ["sysctl", "-w", "kernel.yama.ptrace_scope=0"]}]}}
        ]);
        store.write(APPLIED, &old).unwrap();
        let undo = |id: &str| {
            let r = records(&store).into_iter().find(|r| r.id == id).unwrap();
            shown(&undo_change(id, &before_of(&r).unwrap()).unwrap())
        };
        assert_eq!(
            undo("harden.sshd"),
            "service-on.sshd --enable sshd.service --start sshd.socket"
        );
        assert_eq!(
            undo("harden.firewall.open_range:FedoraWorkstation"),
            "zone-reopen FedoraWorkstation 1025-65535/tcp 1025-65535/udp"
        );
        assert_eq!(
            undo("harden.screen_lock"),
            "gsettings set org.gnome.desktop.screensaver lock-enabled false\ngsettings reset org.gnome.desktop.session idle-delay"
        );
        assert_eq!(
            undo("harden.sysctl.ptrace_scope"),
            "sysctl-reset.ptrace-scope"
        );
        // The list shows the same undo the preview would.
        if let Ok((a, change)) = undo_plan(&store, "harden.sshd") {
            assert_eq!(applied(&store)[0].undo, describe(&change).unwrap());
            assert_eq!(a.undo, describe(&change).unwrap());
        }
    }

    #[test]
    fn an_undo_is_held_to_what_its_change_could_have_replaced() {
        let ports = |p: &[&str]| Before::Ports {
            ports: p.iter().map(|s| s.to_string()).collect(),
        };
        let zone = "harden.firewall.open_range:public";
        assert!(undo_change(zone, &ports(&["1025-65535/tcp"])).is_ok());
        // Narrow ranges, low ports, bad zones and other kinds are refused.
        assert!(undo_change(zone, &ports(&["22/tcp"])).is_err());
        assert!(undo_change(zone, &ports(&["1-999/tcp"])).is_err());
        assert!(undo_change(zone, &ports(&[])).is_err());
        assert!(undo_change(zone, &ports(&["1025-65535/tcp", "x"])).is_err());
        assert!(undo_change(
            "harden.firewall.open_range:a b",
            &ports(&["1025-65535/tcp"])
        )
        .is_err());
        assert!(undo_change("harden.firewall.open_range:", &ports(&["1025-65535/tcp"])).is_err());
        assert!(undo_change(zone, &Before::Fixed).is_err());
        let fw = |n: &str| Before::Firewall { name: n.into() };
        assert!(undo_change("harden.firewall.off", &fw("ufw")).is_ok());
        assert!(undo_change("harden.firewall.off", &fw("iptables")).is_err());
        assert!(undo_change("harden.home.readable", &Before::Mode { mode: 0o10000 }).is_err());
        let lock = |key: &str| Before::ScreenLock {
            desktop: Desktop::Gnome,
            settings: vec![(key.into(), None)],
        };
        assert!(undo_change("harden.screen_lock", &lock("idle-delay")).is_ok());
        assert!(undo_change("harden.screen_lock", &lock("picture-uri")).is_err());
        assert!(undo_change("nothing-bigman-suggests", &Before::Fixed).is_err());
        // The account is never in the record: the entry point takes it from pkexec.
        assert_eq!(
            undo_change("harden.group.docker", &Before::Fixed).unwrap(),
            Work::Admin(Op::DockerJoin)
        );
        // Units of another service, or none at all, are refused.
        let units = |e: &[&str]| Before::Units {
            enabled: e.iter().map(|s| s.to_string()).collect(),
            started: vec![],
        };
        assert!(undo_change("harden.sshd", &units(&["cups-browsed.service"])).is_err());
        assert!(undo_change("harden.sshd", &units(&[])).is_err());
        assert!(undo_change("harden.sshd", &units(&["--system"])).is_err());
    }

    #[test]
    fn the_tables_agree_with_the_entry_points() {
        for d in DAEMONS {
            assert_eq!(d.service().units, d.units, "{}", d.key);
        }
        for k in KNOBS {
            assert_eq!(
                (k.admin().file, k.admin().value),
                (k.file, k.value),
                "{}",
                k.key
            );
        }
        assert_eq!(DAEMONS.len(), bigman_admin::ops::SERVICES.len());
        // What the entry point reports a service-off replaced becomes the record.
        let b = reported_before(
            "harden.sshd",
            serde_json::json!({"enabled": ["sshd.service"], "started": ["sshd.socket"]}),
        );
        assert_eq!(
            b,
            Some(Before::Units {
                enabled: vec!["sshd.service".into()],
                started: vec!["sshd.socket".into()]
            })
        );
        assert_eq!(
            reported_before(
                "harden.sshd",
                serde_json::json!({"enabled": ["evil.service"], "started": []})
            ),
            None
        );
        let p = reported_before(
            "harden.firewall.open_range:public",
            serde_json::json!({"ports": ["1025-65535/tcp"]}),
        );
        assert_eq!(
            p,
            Some(Before::Ports {
                ports: vec!["1025-65535/tcp".into()]
            })
        );
    }

    #[test]
    fn keeping_and_records_survive_in_the_store() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        keep(&store, "harden.sshd", true).unwrap();
        assert!(kept(&store).contains("harden.sshd"));
        keep(&store, "harden.sshd", false).unwrap();
        assert!(kept(&store).is_empty());
        assert!(undo_plan(&store, "harden.sshd").is_err());
    }

    #[test]
    fn a_change_that_stopped_part_way_still_has_its_record_and_its_undo() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let (s, _, _) = assess(&sshd_on(), &BTreeSet::new());
        let ssh = s.iter().find(|s| s.id == "harden.sshd").unwrap();
        let (_, before) = ssh.change.clone().unwrap();
        // One of two steps ran as root before the other failed.
        remember(&store, ssh, before.clone(), Some((1, 2))).unwrap();
        let listed = applied(&store);
        assert_eq!(listed.len(), 1);
        assert_eq!(
            listed[0].title,
            format!("{} (not completed: 1 of 2 steps ran)", ssh.title)
        );
        // Its undo is the one a finished change would have.
        let (a, work) = undo_plan(&store, "harden.sshd").unwrap();
        assert_eq!(shown(&work), "service-on.sshd --enable sshd.service");
        assert!(a.title.contains("not completed"));
        // Made again and finished, the one record no longer says so.
        remember(&store, ssh, before, None).unwrap();
        let listed = applied(&store);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].title, ssh.title);
    }
}
