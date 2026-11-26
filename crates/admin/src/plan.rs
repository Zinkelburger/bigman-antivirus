//! What an operation does on this computer: a short list of steps worked out
//! from the operation and the system's current state. The same function gives
//! the explanation (`--explain`, which Bigman's preview shows) and the steps a
//! real run performs, so the two cannot differ unless the system changed in
//! between, and a real run given the explanation's digest refuses if it did.
use crate::{
    hook,
    ops::{Firewall, Op},
};
use bigman_canary_helper::{
    LEGACY_BINARY, LOCK_ALLOWED, PACKAGED_BINARY, PACKAGED_UNIT, UNIT_NAME, UNIT_PATH,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// One thing root does. Programs are named by full path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// A program with fixed arguments, in a fixed environment.
    Run(Vec<String>),
    /// Replace a file's contents atomically; root's, mode 0644.
    Write { path: PathBuf, content: String },
    /// Delete a file.
    Remove(PathBuf),
    /// Create a folder and any missing parents; root's, mode 0755.
    MakeDir(PathBuf),
    /// Delete a folder if it is empty.
    RemoveDir(PathBuf),
}

/// The steps for one operation, and what it replaces for the undo to put back.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
}

/// One systemd unit's state, from `systemctl show`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnitState {
    pub load: String,
    pub enabled: String,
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

/// What the plans read. Every read here is one any account can make, so the
/// explanation, made as you, sees what root sees. Checks only root can make
/// are in [`root_checks`] and can only refuse, never change the steps.
pub trait System {
    /// Units by their Id, from `systemctl show`.
    fn units(&self, names: &[&str]) -> Result<BTreeMap<String, UnitState>, String>;
    fn exists(&self, path: &Path) -> bool;
    /// A small text file, or None when it cannot be read.
    fn read(&self, path: &Path) -> Option<String>;
    /// A system program by full path, or why there is none.
    fn program(&self, name: &str) -> Result<PathBuf, String>;
    /// Ok when nobody but root could have replaced the file.
    fn root_only(&self, path: &Path) -> Result<(), String>;
    /// The account the operation is for: the one that asked through pkexec.
    fn invoking_user(&self) -> Result<(u32, String), String>;
    /// A group's members, or None when there is no such group.
    fn group_members(&self, group: &str) -> Option<Vec<String>>;
    /// Whether an RPM package is installed.
    fn rpm_installed(&self, name: &str) -> bool;
    fn is_root(&self) -> bool;
    /// firewalld's permanent zones (root only).
    fn zones(&self) -> Result<Vec<String>, String>;
    /// A firewalld zone's permanent port list (root only).
    fn zone_ports(&self, zone: &str) -> Result<Vec<String>, String>;
}

fn run(sys: &dyn System, program: &str, args: &[&str]) -> Result<Step, String> {
    let mut argv = vec![sys.program(program)?.to_string_lossy().into_owned()];
    argv.extend(args.iter().map(|a| a.to_string()));
    Ok(Step::Run(argv))
}

fn run_owned(sys: &dyn System, program: &str, args: Vec<String>) -> Result<Step, String> {
    let mut argv = vec![sys.program(program)?.to_string_lossy().into_owned()];
    argv.extend(args);
    Ok(Step::Run(argv))
}

/// MakeDir for `dir` when it is missing.
fn ensure_dir(sys: &dyn System, dir: &str, steps: &mut Vec<Step>) {
    if !sys.exists(Path::new(dir)) {
        steps.push(Step::MakeDir(dir.into()));
    }
}

pub const LLMNR_DROPIN: &str = "/etc/systemd/resolved.conf.d/90-bigman-llmnr.conf";
pub const LLMNR_CONTENT: &str =
    "# Written by Bigman. Remove this file to undo.\n[Resolve]\nLLMNR=no\n";
const RESOLVED: &str = "systemd-resolved.service";
const FIREWALLD: &str = "firewalld.service";
/// The program the package-manager hook runs: the packaged one only.
pub const PACKAGED_BIGMAN: &str = "/usr/bin/bigman";

pub fn sysctl_content(key: &str, value: &str) -> String {
    format!("# Written by Bigman. Remove this file to undo.\n{key} = {value}\n")
}

fn sysctl_path(key: &str) -> PathBuf {
    Path::new("/proc/sys").join(key.replace('.', "/"))
}

/// The distribution family `tool-install` uses, from /etc/os-release.
fn family(sys: &dyn System) -> Option<&'static str> {
    let text = sys
        .read(Path::new("/etc/os-release"))
        .or_else(|| sys.read(Path::new("/usr/lib/os-release")))?;
    let id = text
        .lines()
        .find_map(|l| l.strip_prefix("ID="))?
        .trim()
        .trim_matches('"');
    match id {
        "fedora" => Some("fedora"),
        "debian" | "ubuntu" => Some("debian"),
        "arch" => Some("arch"),
        _ => None,
    }
}

fn user(sys: &dyn System) -> Result<(u32, String), String> {
    let (uid, name) = sys.invoking_user()?;
    if uid == 0 {
        return Err(
            "This changes the account that asked, and root asked. Ask from the account it is for."
                .into(),
        );
    }
    Ok((uid, name))
}

fn member(sys: &dyn System, group: &str, user: &str) -> Result<bool, String> {
    let members = sys
        .group_members(group)
        .ok_or_else(|| format!("This system has no {group} group"))?;
    Ok(members.iter().any(|m| m == user))
}

/// The UIDs in the lock opt-in file that are written as plain numbers.
pub fn lock_uids(text: &str) -> Vec<u32> {
    text.lines()
        .filter(|l| !l.is_empty() && l.len() <= 10 && l.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|l| l.parse().ok())
        .collect()
}

/// Whether the unit at [`UNIT_PATH`], which takes the place of the packaged
/// one, is there, and if so whether Bigman may delete it: only the unit an
/// older Bigman wrote for its copy of the helper, told by its `ExecStart`
/// line as `packaging/linux/postinst` tells it. Anything else there is an
/// administrator's: a unit of their own, or a mask (a link to /dev/null) that
/// keeps the helper off. Err is the sentence that says why Bigman stops.
fn own_helper_unit(sys: &dyn System, turning: &str) -> Result<bool, String> {
    let path = Path::new(UNIT_PATH);
    if !sys.exists(path) {
        return Ok(false);
    }
    let legacy = format!("ExecStart={LEGACY_BINARY}");
    if sys
        .read(path)
        .is_some_and(|text| text.lines().any(|l| l == legacy))
    {
        return Ok(true);
    }
    Err(format!(
        "{UNIT_PATH} is not a file Bigman wrote: it is an administrator's own unit, or a mask that keeps the service off. It takes the place of the packaged unit, and Bigman does not change or delete it, so reader identification was not turned {turning}. To let Bigman manage the service, an administrator removes that file first."
    ))
}

/// The steps for `op` on the system `sys` sees, or why it does not apply.
pub fn plan(op: &Op, sys: &dyn System) -> Result<Plan, String> {
    let mut steps = vec![];
    let mut before = None;
    match op {
        Op::ServiceOff(s) => {
            let states = sys.units(s.units)?;
            let on: Vec<(&str, &UnitState)> = s
                .units
                .iter()
                .filter_map(|u| states.get(*u).map(|st| (*u, st)))
                .filter(|(_, st)| st.is_enabled() || st.is_active())
                .collect();
            if on.is_empty() {
                return Err(format!(
                    "Nothing to change: {} is already off (none of {} is enabled or running).",
                    s.name,
                    s.units.join(", ")
                ));
            }
            let mut args = vec!["disable".to_string(), "--now".into()];
            args.extend(on.iter().map(|(u, _)| u.to_string()));
            steps.push(run_owned(sys, "systemctl", args)?);
            let enabled: Vec<&str> = on
                .iter()
                .filter(|(_, st)| st.is_enabled())
                .map(|(u, _)| *u)
                .collect();
            let started: Vec<&str> = on
                .iter()
                .filter(|(_, st)| st.is_active() && !st.is_enabled())
                .map(|(u, _)| *u)
                .collect();
            before = Some(serde_json::json!({"enabled": enabled, "started": started}));
        }
        Op::ServiceOn {
            service,
            enable,
            start,
        } => {
            let names: Vec<&str> = enable.iter().chain(start).map(String::as_str).collect();
            let states = sys.units(&names)?;
            for u in &names {
                if !states.get(*u).is_some_and(UnitState::installed) {
                    return Err(format!(
                        "{u} is not installed, so {} cannot be turned on again.",
                        service.name
                    ));
                }
            }
            if !enable.is_empty() {
                let mut args = vec!["enable".to_string(), "--now".into()];
                args.extend(enable.iter().cloned());
                steps.push(run_owned(sys, "systemctl", args)?);
            }
            if !start.is_empty() {
                let mut args = vec!["start".to_string()];
                args.extend(start.iter().cloned());
                steps.push(run_owned(sys, "systemctl", args)?);
            }
        }
        Op::FirewallOn(f) | Op::FirewallOff(f) => {
            let on = matches!(op, Op::FirewallOn(_));
            match f {
                Firewall::Firewalld => {
                    let states = sys.units(&[FIREWALLD])?;
                    if !states.get(FIREWALLD).is_some_and(UnitState::installed) {
                        return Err("firewalld is not installed.".into());
                    }
                    steps.push(run(
                        sys,
                        "systemctl",
                        &[if on { "enable" } else { "disable" }, "--now", FIREWALLD],
                    )?);
                }
                Firewall::Ufw => {
                    steps.push(if on {
                        run(sys, "ufw", &["--force", "enable"])?
                    } else {
                        run(sys, "ufw", &["disable"])?
                    });
                }
            }
        }
        Op::ZoneClose { zone, ranges } | Op::ZoneReopen { zone, ranges } => {
            let option = if matches!(op, Op::ZoneClose { .. }) {
                "--remove-port"
            } else {
                "--add-port"
            };
            let mut args = vec!["--permanent".to_string(), format!("--zone={zone}")];
            args.extend(ranges.iter().map(|r| format!("{option}={r}")));
            steps.push(run_owned(sys, "firewall-cmd", args)?);
            steps.push(run(sys, "firewall-cmd", &["--reload"])?);
            if matches!(op, Op::ZoneClose { .. }) {
                before = Some(serde_json::json!({"ports": ranges}));
            }
        }
        Op::SysctlSet(k) | Op::SysctlReset(k) => {
            if !sys.exists(&sysctl_path(k.key)) {
                return Err(format!("This kernel does not have the setting {}.", k.key));
            }
            if matches!(op, Op::SysctlSet(_)) {
                // Only from 0, as the message says: a stricter value (2 or 3)
                // would be loosened to 1, now and at every boot.
                let now = sys.read(&sysctl_path(k.key));
                match now.as_deref().map(str::trim) {
                    Some("0") => {}
                    Some(v) if !v.is_empty() => {
                        return Err(format!(
                            "Nothing to change: {} is {v}, not 0, and Bigman sets it to {} only from 0.",
                            k.key, k.value
                        ))
                    }
                    _ => {
                        return Err(format!(
                            "The kernel setting {} cannot be read, so Bigman does not change it.",
                            k.key
                        ))
                    }
                }
                ensure_dir(sys, "/etc/sysctl.d", &mut steps);
                steps.push(Step::Write {
                    path: k.file.into(),
                    content: sysctl_content(k.key, k.value),
                });
                steps.push(run(
                    sys,
                    "sysctl",
                    &["-w", &format!("{}={}", k.key, k.value)],
                )?);
            } else {
                if sys.exists(Path::new(k.file)) {
                    steps.push(Step::Remove(k.file.into()));
                }
                steps.push(run(sys, "sysctl", &["-w", &format!("{}=0", k.key)])?);
            }
        }
        Op::LlmnrOff | Op::LlmnrOn => {
            let states = sys.units(&[RESOLVED])?;
            if !states.get(RESOLVED).is_some_and(UnitState::installed) {
                return Err("systemd-resolved is not installed.".into());
            }
            if matches!(op, Op::LlmnrOff) {
                ensure_dir(sys, "/etc/systemd/resolved.conf.d", &mut steps);
                steps.push(Step::Write {
                    path: LLMNR_DROPIN.into(),
                    content: LLMNR_CONTENT.into(),
                });
            } else if sys.exists(Path::new(LLMNR_DROPIN)) {
                steps.push(Step::Remove(LLMNR_DROPIN.into()));
            } else {
                return Err("Nothing to change: Bigman's LLMNR setting is not there.".into());
            }
            steps.push(run(sys, "systemctl", &["restart", RESOLVED])?);
        }
        Op::DockerLeave | Op::DockerJoin | Op::JournalJoin | Op::JournalLeave => {
            let (_, name) = user(sys)?;
            let group = if matches!(op, Op::DockerLeave | Op::DockerJoin) {
                "docker"
            } else {
                "systemd-journal"
            };
            let join = matches!(op, Op::DockerJoin | Op::JournalJoin);
            let is_member = member(sys, group, &name)?;
            match (join, is_member) {
                (true, true) => {
                    return Err(format!("Nothing to change: {name} is already in {group}."))
                }
                (false, false) => {
                    return Err(format!("Nothing to change: {name} is not in {group}."))
                }
                (true, false) => steps.push(run(sys, "usermod", &["-aG", group, &name])?),
                (false, true) => steps.push(run(sys, "gpasswd", &["-d", &name, group])?),
            }
        }
        Op::ToolInstall(t) => {
            let (program, mut args, packages) = match family(sys) {
                Some("fedora") => ("dnf", vec!["install", "-y"], t.fedora),
                Some("debian") => ("apt-get", vec!["install", "-y"], t.debian),
                Some("arch") => ("pacman", vec!["-S", "--needed", "--noconfirm"], t.arch),
                _ => return Err("Automatic package setup supports Fedora, Debian, Ubuntu and Arch Linux. Use your distribution's package manager on this system.".into()),
            };
            args.extend(packages.iter().copied());
            steps.push(run(sys, program, &args)?);
        }
        Op::HookInstall => {
            if !sys.exists(Path::new(PACKAGED_BIGMAN)) {
                return Err("The package-manager hook needs the Bigman package for your distribution (.deb, .rpm or the Arch package): the package manager runs /usr/bin/bigman as root.".into());
            }
            sys.root_only(Path::new(PACKAGED_BIGMAN)).map_err(|why| {
                format!("The package manager runs this hook as root, so it needs the Bigman package installed: {why}.")
            })?;
            let manager =
                hook::detect(sys).ok_or("Bigman found no dnf, apt or pacman to add a hook to.")?;
            if manager == hook::Manager::Dnf && !sys.rpm_installed("libdnf5-plugin-actions") {
                steps.push(run(
                    sys,
                    "dnf",
                    &["install", "-y", "libdnf5-plugin-actions"],
                )?);
            }
            let path = PathBuf::from(hook::path(manager));
            if let Some(dir) = path.parent() {
                ensure_dir(sys, &dir.to_string_lossy(), &mut steps);
            }
            steps.push(Step::Write {
                path,
                content: hook::file(manager, Path::new(PACKAGED_BIGMAN)),
            });
        }
        Op::HookRemove => {
            for m in hook::Manager::ALL {
                let p = PathBuf::from(hook::path(m));
                if sys.exists(&p) {
                    steps.push(Step::Remove(p));
                }
            }
            if steps.is_empty() {
                return Err(
                    "Nothing to change: Bigman's package-manager hook is not installed.".into(),
                );
            }
        }
        Op::HelperOn => {
            if !sys.exists(Path::new(PACKAGED_UNIT)) || !sys.exists(Path::new(PACKAGED_BINARY)) {
                return Err("Reader identification needs the Bigman package for your distribution (.deb, .rpm or the Arch package), which installs its helper as a system service.".into());
            }
            for p in [PACKAGED_UNIT, PACKAGED_BINARY] {
                sys.root_only(Path::new(p)).map_err(|why| {
                    format!("Reader identification runs the packaged helper, and it is not usable: {why}.")
                })?;
            }
            let override_unit = own_helper_unit(sys, "on")?;
            if override_unit {
                steps.push(Step::Remove(UNIT_PATH.into()));
                steps.push(run(sys, "systemctl", &["daemon-reload"])?);
            }
            steps.push(run(sys, "systemctl", &["enable", "--now", UNIT_NAME])?);
            if override_unit {
                steps.push(run(sys, "systemctl", &["restart", UNIT_NAME])?);
            }
        }
        Op::HelperOff => {
            let written = own_helper_unit(sys, "off")?;
            if written || sys.exists(Path::new(PACKAGED_UNIT)) {
                steps.push(run(sys, "systemctl", &["disable", "--now", UNIT_NAME])?);
            }
            for p in [UNIT_PATH, LEGACY_BINARY, LOCK_ALLOWED] {
                if sys.exists(Path::new(p)) {
                    steps.push(Step::Remove(p.into()));
                }
            }
            for p in [LEGACY_BINARY, LOCK_ALLOWED] {
                if let Some(dir) = Path::new(p).parent().filter(|d| sys.exists(d)) {
                    steps.push(Step::RemoveDir(dir.into()));
                }
            }
            if written {
                steps.push(run(sys, "systemctl", &["daemon-reload"])?);
            }
            if steps.is_empty() {
                return Err(
                    "Nothing to change: reader identification is not set up on this computer."
                        .into(),
                );
            }
        }
        Op::LockAllow => {
            let (uid, name) = user(sys)?;
            let mut uids = sys
                .read(Path::new(LOCK_ALLOWED))
                .map(|t| lock_uids(&t))
                .unwrap_or_default();
            if uids.contains(&uid) {
                return Err(format!(
                    "Nothing to change: {name} may already be locked by the helper."
                ));
            }
            uids.push(uid);
            uids.sort_unstable();
            uids.dedup();
            if let Some(dir) = Path::new(LOCK_ALLOWED).parent() {
                ensure_dir(sys, &dir.to_string_lossy(), &mut steps);
            }
            steps.push(Step::Write {
                path: LOCK_ALLOWED.into(),
                content: uids.iter().map(|u| format!("{u}\n")).collect(),
            });
        }
    }
    Ok(Plan { steps, before })
}

/// Checks only root can make, done before a real run changes anything. They
/// can refuse the operation; they never change its steps.
pub fn root_checks(op: &Op, sys: &dyn System) -> Result<(), String> {
    match op {
        Op::ZoneClose { zone, ranges } | Op::ZoneReopen { zone, ranges } => {
            if !sys.zones()?.contains(zone) {
                return Err(format!("firewalld has no zone named {zone}."));
            }
            if matches!(op, Op::ZoneClose { .. }) {
                let open = sys.zone_ports(zone)?;
                if let Some(r) = ranges.iter().find(|r| !open.contains(r)) {
                    return Err(format!(
                        "The {zone} zone does not open {r}, so there is nothing of it to close."
                    ));
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Single-quoted for /bin/sh when it needs it.
pub fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,".contains(c))
    {
        return s.into();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn path_text(p: &Path) -> String {
    quote(&p.to_string_lossy())
}

/// The steps as a reader checks them: one command per line, a file's new
/// contents indented under it.
pub fn render(steps: &[Step]) -> String {
    let mut out = String::new();
    for step in steps {
        match step {
            Step::Run(argv) => {
                out.push_str(&argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "))
            }
            Step::Write { path, content } => {
                out.push_str(&format!("write {} (mode 0644):", path.display()));
                for line in content.lines() {
                    out.push_str(&format!("\n    {line}"));
                }
            }
            Step::Remove(p) => out.push_str(&format!("rm -f -- {}", path_text(p))),
            Step::MakeDir(p) => out.push_str(&format!("mkdir -p -m 0755 -- {}", path_text(p))),
            Step::RemoveDir(p) => out.push_str(&format!(
                "rmdir --ignore-fail-on-non-empty -- {}",
                path_text(p)
            )),
        }
        out.push('\n');
    }
    out.trim_end().into()
}

/// The steps as commands to type yourself, each run with sudo.
pub fn render_for_sudo(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|step| match step {
            Step::Run(argv) => format!(
                "sudo {}",
                argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
            ),
            Step::Write { path, content } => format!(
                "printf '%s' {} | sudo tee {} > /dev/null",
                quote(content),
                path_text(path)
            ),
            Step::Remove(p) => format!("sudo rm -f -- {}", path_text(p)),
            Step::MakeDir(p) => format!("sudo mkdir -p -m 0755 -- {}", path_text(p)),
            Step::RemoveDir(p) => {
                format!("sudo rmdir --ignore-fail-on-non-empty -- {}", path_text(p))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A short fingerprint of the steps: a real run given the explanation's
/// fingerprint refuses when its own steps differ. Not a security measure;
/// it only keeps a preview from describing a change other than the one made.
pub fn digest(steps: &[Step]) -> String {
    let text = serde_json::to_string(steps).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::ops::{KNOBS, SERVICES, TOOLS};
    use std::{cell::RefCell, collections::BTreeSet};

    /// A system described in memory.
    #[derive(Default)]
    pub struct Fake {
        pub units: BTreeMap<String, UnitState>,
        pub files: BTreeMap<String, String>,
        pub groups: BTreeMap<String, Vec<String>>,
        pub rpms: BTreeSet<String>,
        pub user: (u32, String),
        pub root: bool,
        pub missing_programs: BTreeSet<String>,
        pub not_root_only: BTreeSet<String>,
        pub zones: BTreeMap<String, Vec<String>>,
        pub asked: RefCell<Vec<String>>,
        /// Paths in `files` that are there but are not regular files to read:
        /// a link to /dev/null, a folder.
        pub not_files: BTreeSet<String>,
    }

    impl Fake {
        pub fn unit(mut self, name: &str, enabled: &str, active: &str) -> Self {
            self.units.insert(
                name.into(),
                UnitState {
                    load: "loaded".into(),
                    enabled: enabled.into(),
                    active: active.into(),
                },
            );
            self
        }
        pub fn file(mut self, path: &str, content: &str) -> Self {
            self.files.insert(path.into(), content.into());
            self
        }
    }

    impl System for Fake {
        fn units(&self, names: &[&str]) -> Result<BTreeMap<String, UnitState>, String> {
            Ok(names
                .iter()
                .map(|n| {
                    (
                        n.to_string(),
                        self.units.get(*n).cloned().unwrap_or(UnitState {
                            load: "not-found".into(),
                            ..Default::default()
                        }),
                    )
                })
                .collect())
        }
        fn exists(&self, path: &Path) -> bool {
            let p = path.to_string_lossy();
            self.files.contains_key(p.as_ref())
                || self.files.keys().any(|k| k.starts_with(&format!("{p}/")))
        }
        fn read(&self, path: &Path) -> Option<String> {
            let p = path.to_string_lossy();
            if self.not_files.contains(p.as_ref()) {
                return None;
            }
            self.files.get(p.as_ref()).cloned()
        }
        fn program(&self, name: &str) -> Result<PathBuf, String> {
            if self.missing_programs.contains(name) {
                return Err(format!("{name} is not installed"));
            }
            Ok(PathBuf::from("/usr/bin").join(name))
        }
        fn root_only(&self, path: &Path) -> Result<(), String> {
            let p = path.to_string_lossy().into_owned();
            if self.not_root_only.contains(&p) || !self.exists(path) {
                return Err(format!("{p} is not owned by root"));
            }
            Ok(())
        }
        fn invoking_user(&self) -> Result<(u32, String), String> {
            Ok(self.user.clone())
        }
        fn group_members(&self, group: &str) -> Option<Vec<String>> {
            self.groups.get(group).cloned()
        }
        fn rpm_installed(&self, name: &str) -> bool {
            self.rpms.contains(name)
        }
        fn is_root(&self) -> bool {
            self.root
        }
        fn zones(&self) -> Result<Vec<String>, String> {
            self.asked.borrow_mut().push("zones".into());
            Ok(self.zones.keys().cloned().collect())
        }
        fn zone_ports(&self, zone: &str) -> Result<Vec<String>, String> {
            self.asked.borrow_mut().push(format!("ports {zone}"));
            Ok(self.zones.get(zone).cloned().unwrap_or_default())
        }
    }

    fn op(a: &[&str]) -> Op {
        Op::parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    fn shown(o: &Op, sys: &Fake) -> String {
        render(&plan(o, sys).unwrap().steps)
    }

    #[test]
    fn turning_a_service_off_reads_which_units_are_on_and_records_them() {
        let sys = Fake::default()
            .unit("sshd.service", "enabled", "active")
            .unit("sshd.socket", "disabled", "active")
            .unit("ssh.socket", "disabled", "inactive");
        let p = plan(&op(&["service-off.sshd"]), &sys).unwrap();
        assert_eq!(
            render(&p.steps),
            "/usr/bin/systemctl disable --now sshd.service sshd.socket"
        );
        assert_eq!(
            p.before.unwrap(),
            serde_json::json!({"enabled": ["sshd.service"], "started": ["sshd.socket"]})
        );
        let off = Fake::default().unit("sshd.service", "disabled", "inactive");
        assert!(plan(&op(&["service-off.sshd"]), &off)
            .unwrap_err()
            .contains("already off"));
        let undo = op(&[
            "service-on.sshd",
            "--enable",
            "sshd.service",
            "--start",
            "sshd.socket",
        ]);
        assert_eq!(
            shown(&undo, &sys),
            "/usr/bin/systemctl enable --now sshd.service\n/usr/bin/systemctl start sshd.socket"
        );
        // A unit that is not installed cannot be turned on.
        let gone = op(&["service-on.sshd", "--enable", "ssh.service"]);
        assert!(plan(&gone, &sys).unwrap_err().contains("not installed"));
    }

    #[test]
    fn every_operation_has_a_plan_on_a_system_where_it_applies() {
        let mut sys = Fake {
            user: (1000, "ana".into()),
            ..Fake::default()
        }
        .unit("firewalld.service", "disabled", "inactive")
        .unit("systemd-resolved.service", "enabled", "active")
        .file("/etc/os-release", "NAME=Fedora\nID=fedora\n")
        .file("/usr/bin/bigman", "")
        .file(PACKAGED_UNIT, "")
        .file(PACKAGED_BINARY, "")
        .file("/var/lib/rpm/x", "")
        .file("/etc/sysctl.d/x", "")
        .file(LLMNR_DROPIN, LLMNR_CONTENT)
        .file(hook::path(hook::Manager::Dnf), "x")
        .file(UNIT_PATH, &older_unit())
        .file(LOCK_ALLOWED, "55\n");
        for s in SERVICES {
            sys = sys.unit(s.units[0], "enabled", "active");
        }
        for k in KNOBS {
            let p = sysctl_path(k.key).to_string_lossy().into_owned();
            sys = sys.file(&p, "0");
        }
        sys.groups.insert("docker".into(), vec!["ana".into()]);
        sys.groups.insert("systemd-journal".into(), vec![]);
        for a in crate::ops::actions() {
            let o = match a.name.as_str() {
                "zone-close" | "zone-reopen" => op(&[&a.name, "public", "1025-65535/tcp"]),
                n if n.starts_with("service-on.") => {
                    let s = SERVICES
                        .iter()
                        .find(|s| n.ends_with(&format!(".{}", s.key)))
                        .unwrap();
                    op(&[n, "--enable", s.units[0]])
                }
                n => op(&[n]),
            };
            // docker-join is for an account that left; the fake has ana in docker.
            if a.name == "docker-join" || a.name == "journal-leave" {
                assert!(
                    plan(&o, &sys).unwrap_err().contains("Nothing to change"),
                    "{}",
                    a.name
                );
                continue;
            }
            let p = plan(&o, &sys).unwrap_or_else(|e| panic!("{}: {e}", a.name));
            assert!(!p.steps.is_empty(), "{}", a.name);
            for s in &p.steps {
                if let Step::Run(argv) = s {
                    assert!(argv[0].starts_with('/'), "{}: {argv:?}", a.name);
                    // No shell, no interpreter: only the programs these changes need.
                    let program = argv[0].rsplit('/').next().unwrap();
                    assert!(
                        [
                            "systemctl",
                            "firewall-cmd",
                            "ufw",
                            "sysctl",
                            "usermod",
                            "gpasswd",
                            "dnf",
                            "apt-get",
                            "pacman"
                        ]
                        .contains(&program),
                        "{}: {argv:?}",
                        a.name
                    );
                }
            }
            // A plan is the same each time it is worked out.
            assert_eq!(digest(&p.steps), digest(&plan(&o, &sys).unwrap().steps));
        }
        let _ = TOOLS;
    }

    #[test]
    fn files_are_written_whole_and_the_lock_list_keeps_other_accounts() {
        let sys = Fake {
            user: (1000, "ana".into()),
            ..Fake::default()
        }
        .file(LOCK_ALLOWED, "junk\n55\n1000x\n\n7\n");
        let p = plan(&Op::LockAllow, &sys).unwrap();
        assert_eq!(
            p.steps,
            [Step::Write {
                path: LOCK_ALLOWED.into(),
                content: "7\n55\n1000\n".into()
            }]
        );
        let root = Fake {
            user: (0, "root".into()),
            ..Fake::default()
        };
        assert!(plan(&Op::LockAllow, &root)
            .unwrap_err()
            .contains("root asked"));
        let again = Fake {
            user: (55, "bo".into()),
            ..Fake::default()
        }
        .file(LOCK_ALLOWED, "55\n");
        assert!(plan(&Op::LockAllow, &again)
            .unwrap_err()
            .contains("already"));
        let fresh = Fake {
            user: (1000, "ana".into()),
            ..Fake::default()
        };
        assert_eq!(
            render(&plan(&Op::LockAllow, &fresh).unwrap().steps),
            "mkdir -p -m 0755 -- /etc/bigman-canary\nwrite /etc/bigman-canary/lock-uids (mode 0644):\n    1000"
        );
    }

    #[test]
    fn the_hook_and_the_helper_need_the_packaged_programs() {
        let sys = Fake::default().file("/var/lib/rpm/x", "");
        assert!(plan(&Op::HookInstall, &sys)
            .unwrap_err()
            .contains("needs the Bigman package"));
        assert!(plan(&Op::HelperOn, &sys)
            .unwrap_err()
            .contains("needs the Bigman package"));
        // A bigman or helper that another account could replace is refused too.
        let mut mine = Fake::default()
            .file("/var/lib/rpm/x", "")
            .file("/usr/bin/bigman", "")
            .file(PACKAGED_UNIT, "")
            .file(PACKAGED_BINARY, "");
        mine.not_root_only.insert("/usr/bin/bigman".into());
        mine.not_root_only.insert(PACKAGED_BINARY.into());
        assert!(plan(&Op::HookInstall, &mine)
            .unwrap_err()
            .contains("is not owned by root"));
        assert!(plan(&Op::HelperOn, &mine)
            .unwrap_err()
            .contains("is not owned by root"));
        let pkg = Fake::default()
            .file("/usr/bin/bigman", "")
            .file("/var/lib/rpm/x", "")
            .file(PACKAGED_UNIT, "")
            .file(PACKAGED_BINARY, "");
        assert_eq!(
            shown(&Op::HookInstall, &pkg),
            format!(
                "/usr/bin/dnf install -y libdnf5-plugin-actions\nmkdir -p -m 0755 -- /etc/dnf/libdnf5-plugins/actions.d\nwrite {} (mode 0644):\n{}",
                hook::path(hook::Manager::Dnf),
                hook::file(hook::Manager::Dnf, Path::new("/usr/bin/bigman"))
                    .lines()
                    .map(|l| format!("    {l}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        );
        assert_eq!(
            shown(&Op::HelperOn, &pkg),
            format!("/usr/bin/systemctl enable --now {UNIT_NAME}")
        );
        assert_eq!(
            shown(&Op::HelperOff, &pkg),
            format!("/usr/bin/systemctl disable --now {UNIT_NAME}")
        );
        assert!(plan(&Op::HelperOff, &Fake::default())
            .unwrap_err()
            .contains("Nothing to change"));
    }

    /// The unit an older Bigman wrote for its copy of the helper.
    fn older_unit() -> String {
        format!("[Unit]\nDescription=Bigman canary reader identification\n\n[Service]\nExecStart={LEGACY_BINARY}\nRuntimeDirectory=bigman-canary\n\n[Install]\nWantedBy=multi-user.target\n")
    }

    #[test]
    fn an_administrators_unit_or_mask_stops_helper_on_and_off() {
        let packaged = || {
            Fake::default()
                .file(PACKAGED_UNIT, "")
                .file(PACKAGED_BINARY, "")
        };
        // The unit an older version wrote is moved out of the packaged one's way.
        let older = packaged()
            .file(UNIT_PATH, &older_unit())
            .file(LEGACY_BINARY, "");
        assert_eq!(
            shown(&Op::HelperOn, &older),
            format!(
                "rm -f -- {UNIT_PATH}\n/usr/bin/systemctl daemon-reload\n/usr/bin/systemctl enable --now {UNIT_NAME}\n/usr/bin/systemctl restart {UNIT_NAME}"
            )
        );
        assert_eq!(
            shown(&Op::HelperOff, &older),
            format!(
                "/usr/bin/systemctl disable --now {UNIT_NAME}\nrm -f -- {UNIT_PATH}\nrm -f -- {LEGACY_BINARY}\nrmdir --ignore-fail-on-non-empty -- /usr/local/libexec/bigman\n/usr/bin/systemctl daemon-reload"
            )
        );
        // An administrator's own unit, a unit that only mentions the older
        // copy, and a mask (a link to /dev/null: there, but nothing to read)
        // are theirs: neither operation deletes the file, or does anything.
        let own = packaged().file(
            UNIT_PATH,
            "[Service]\nExecStart=/usr/bin/bigman-canary-helper --verbose\n",
        );
        let mentions = packaged().file(
            UNIT_PATH,
            &format!(
                "[Service]\n# was ExecStart={LEGACY_BINARY}\nExecStart=/opt/x {LEGACY_BINARY}\n"
            ),
        );
        let mut mask = packaged().file(UNIT_PATH, "");
        mask.not_files.insert(UNIT_PATH.into());
        for sys in [&own, &mentions, &mask] {
            for (op, turned) in [(Op::HelperOn, "on"), (Op::HelperOff, "off")] {
                let why = plan(&op, sys).unwrap_err();
                assert!(why.contains("is not a file Bigman wrote"), "{why}");
                assert!(why.contains(&format!("was not turned {turned}")), "{why}");
                assert!(why.starts_with(UNIT_PATH), "{why}");
            }
        }
        // Turning it off still clears what Bigman set up when no such file is there.
        let opted = packaged().file(LOCK_ALLOWED, "1000\n");
        assert_eq!(
            shown(&Op::HelperOff, &opted),
            format!(
                "/usr/bin/systemctl disable --now {UNIT_NAME}\nrm -f -- {LOCK_ALLOWED}\nrmdir --ignore-fail-on-non-empty -- /etc/bigman-canary"
            )
        );
    }

    /// pkexec shows "set ... to 1, so programs can no longer ..." for any
    /// caller, Bigman's preview or not. Where the kernel is already stricter
    /// (ptrace_scope 2 or 3, kptr_restrict 2), writing 1 would loosen it, now
    /// and at every boot, under a message that says it tightens it.
    #[test]
    fn a_kernel_setting_is_set_to_1_only_from_0() {
        for k in KNOBS {
            let proc = sysctl_path(k.key).to_string_lossy().into_owned();
            let set = Op::SysctlSet(k);
            let from = |value: &str| plan(&set, &Fake::default().file(&proc, value));
            assert!(from("0\n").is_ok(), "{}", k.key);
            for stricter in ["1\n", "2\n", "3\n", "", "x\n"] {
                let why = from(stricter).unwrap_err();
                assert!(why.contains(k.key), "{}: {stricter:?}: {why}", k.key);
            }
            // The reset says it sets 0, whatever the value is now.
            assert!(plan(&Op::SysctlReset(k), &Fake::default().file(&proc, "2\n")).is_ok());
        }
    }

    #[test]
    fn zone_checks_only_refuse_and_run_only_as_root() {
        let close = op(&["zone-close", "public", "1025-65535/tcp"]);
        let mut sys = Fake::default();
        let steps = plan(&close, &sys).unwrap().steps;
        assert_eq!(
            render(&steps),
            "/usr/bin/firewall-cmd --permanent --zone=public --remove-port=1025-65535/tcp\n/usr/bin/firewall-cmd --reload"
        );
        assert!(
            sys.asked.borrow().is_empty(),
            "explaining reads nothing only root may read"
        );
        assert!(root_checks(&close, &sys)
            .unwrap_err()
            .contains("no zone named public"));
        sys.zones
            .insert("public".into(), vec!["1025-65535/udp".into()]);
        assert!(root_checks(&close, &sys)
            .unwrap_err()
            .contains("does not open 1025-65535/tcp"));
        sys.zones
            .insert("public".into(), vec!["1025-65535/tcp".into()]);
        assert!(root_checks(&close, &sys).is_ok());
        assert_eq!(plan(&close, &sys).unwrap().steps, steps);
    }

    #[test]
    fn steps_render_for_sudo_and_fingerprint_stably() {
        let steps = vec![
            Step::MakeDir("/etc/x".into()),
            Step::Write {
                path: "/etc/x/it's".into(),
                content: "a b\n".into(),
            },
            Step::Remove("/etc/y".into()),
            Step::Run(vec!["/usr/bin/sysctl".into(), "-w".into(), "k=1".into()]),
        ];
        assert_eq!(
            render_for_sudo(&steps),
            "sudo mkdir -p -m 0755 -- /etc/x\nprintf '%s' 'a b\n' | sudo tee '/etc/x/it'\\''s' > /dev/null\nsudo rm -f -- /etc/y\nsudo /usr/bin/sysctl -w k=1"
        );
        assert_eq!(digest(&steps).len(), 16);
        assert_ne!(digest(&steps), digest(&steps[1..]));
    }
}
