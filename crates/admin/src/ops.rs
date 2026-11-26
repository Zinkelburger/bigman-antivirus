//! The closed set of operations, the fixed tables their identifiers come from,
//! and each operation's polkit action and message.
//!
//! An operation is named by its first argument, which is also the last part of
//! its polkit action ID: `service-off.sshd` is `org.bigman.admin.service-off.sshd`.
//! pkexec picks an action only by the program's path and its first argument
//! (polkit's pkexec.c, `find_action_for_path`), so whatever the approver must be
//! able to tell apart (turning off sshd or cups-browsed) is part of that first
//! argument. Later arguments are only values checked against what the
//! operation could have replaced; nothing is a path, a command or free text.
use crate::{ACTION_PREFIX, PACKAGED_PATH};

/// A network service Bigman can turn off, and its systemd units.
#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub key: &'static str,
    /// As a sentence names it: "the SSH server".
    pub name: &'static str,
    pub units: &'static [&'static str],
    /// What stops when it is off, one sentence.
    pub off: &'static str,
}

pub const SERVICES: &[Service] = &[
    Service {
        key: "sshd",
        name: "the SSH server",
        units: &["sshd.service", "sshd.socket", "ssh.service", "ssh.socket"],
        off: "Nobody can log in to this computer from another one with ssh until it is turned on again.",
    },
    Service {
        key: "cups-browsed",
        name: "cups-browsed",
        units: &["cups-browsed.service"],
        off: "Printers announced on the network are no longer added to the printer list by themselves.",
    },
    Service {
        key: "rpcbind",
        name: "rpcbind",
        units: &["rpcbind.service", "rpcbind.socket"],
        off: "NFS version 3 shares and NIS stop working.",
    },
    Service {
        key: "samba",
        name: "Samba file sharing",
        units: &["smb.service", "nmb.service", "smbd.service", "nmbd.service"],
        off: "Folders shared from this computer stop being reachable.",
    },
    Service {
        key: "vsftpd",
        name: "the vsftpd FTP server",
        units: &["vsftpd.service"],
        off: "Nobody can fetch files from this computer over FTP.",
    },
    Service {
        key: "telnet",
        name: "the telnet server",
        units: &["telnet.socket"],
        off: "Telnet logins to this computer stop.",
    },
    Service {
        key: "xrdp",
        name: "the xrdp remote desktop server",
        units: &["xrdp.service"],
        off: "Remote desktop connections to this computer stop.",
    },
    Service {
        key: "cockpit",
        name: "the Cockpit web console",
        units: &["cockpit.socket"],
        off: "The Cockpit website on port 9090 stops answering.",
    },
];

/// A kernel setting Bigman sets to 1 from 0, with the drop-in that keeps it.
#[derive(Debug, PartialEq, Eq)]
pub struct Knob {
    pub short: &'static str,
    pub key: &'static str,
    pub file: &'static str,
    pub value: &'static str,
    /// What setting it changes, after "so" / "which".
    pub set: &'static str,
    /// What the value 0 means, the same way. Not "again": root sets it to 0
    /// and cannot know what it was before Bigman set it.
    pub reset: &'static str,
}

pub const KNOBS: &[Knob] = &[
    Knob {
        short: "ptrace-scope",
        key: "kernel.yama.ptrace_scope",
        file: "/etc/sysctl.d/90-bigman-ptrace-scope.conf",
        value: "1",
        set: "so programs can no longer read the memory of programs they did not start",
        reset: "so programs can read the memory of every other program running as the same account",
    },
    Knob {
        short: "kptr-restrict",
        key: "kernel.kptr_restrict",
        file: "/etc/sysctl.d/90-bigman-kptr-restrict.conf",
        value: "1",
        set: "which hides kernel memory addresses from programs",
        reset: "which shows kernel memory addresses to every program",
    },
    Knob {
        short: "dmesg-restrict",
        key: "kernel.dmesg_restrict",
        file: "/etc/sysctl.d/90-bigman-dmesg-restrict.conf",
        value: "1",
        set: "so only administrators can read the kernel log",
        reset: "so every program can read the kernel log",
    },
];

/// An optional tool group Setup installs, with its packages per distribution family.
#[derive(Debug, PartialEq, Eq)]
pub struct Tool {
    pub id: &'static str,
    pub label: &'static str,
    pub fedora: &'static [&'static str],
    pub debian: &'static [&'static str],
    pub arch: &'static [&'static str],
}

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "clamav",
        label: "ClamAV",
        fedora: &["clamav"],
        debian: &["clamav"],
        arch: &["clamav"],
    },
    Tool {
        id: "shellcheck",
        label: "ShellCheck",
        fedora: &["ShellCheck"],
        debian: &["shellcheck"],
        arch: &["shellcheck"],
    },
    Tool {
        id: "sandbox",
        label: "Bubblewrap and strace",
        fedora: &["bubblewrap", "strace"],
        debian: &["bubblewrap", "strace"],
        arch: &["bubblewrap", "strace"],
    },
    Tool {
        id: "pdf",
        label: "Poppler utilities",
        fedora: &["poppler-utils"],
        debian: &["poppler-utils"],
        arch: &["poppler"],
    },
    Tool {
        id: "container",
        label: "Podman",
        fedora: &["podman"],
        debian: &["podman"],
        arch: &["podman"],
    },
    Tool {
        id: "lynis",
        label: "Lynis",
        fedora: &["lynis"],
        debian: &["lynis"],
        arch: &["lynis"],
    },
    Tool {
        id: "firewall",
        label: "OpenSnitch",
        fedora: &["opensnitch"],
        debian: &["opensnitch"],
        arch: &["opensnitch"],
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firewall {
    Firewalld,
    Ufw,
}

impl Firewall {
    pub const ALL: [Firewall; 2] = [Firewall::Firewalld, Firewall::Ufw];
    pub fn name(self) -> &'static str {
        match self {
            Firewall::Firewalld => "firewalld",
            Firewall::Ufw => "ufw",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.name() == name)
    }
}

/// At most this many port ranges in one zone operation.
pub const MAX_RANGES: usize = 16;

/// One operation with its checked identifiers and values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    ServiceOff(&'static Service),
    /// The undo of ServiceOff: units that were enabled, and units that were only running.
    ServiceOn {
        service: &'static Service,
        enable: Vec<String>,
        start: Vec<String>,
    },
    FirewallOn(Firewall),
    FirewallOff(Firewall),
    ZoneClose {
        zone: String,
        ranges: Vec<String>,
    },
    ZoneReopen {
        zone: String,
        ranges: Vec<String>,
    },
    SysctlSet(&'static Knob),
    SysctlReset(&'static Knob),
    LlmnrOff,
    LlmnrOn,
    DockerLeave,
    DockerJoin,
    JournalJoin,
    JournalLeave,
    ToolInstall(&'static Tool),
    HookInstall,
    HookRemove,
    HelperOn,
    HelperOff,
    LockAllow,
}

/// A firewalld zone name as firewalld itself allows it.
pub fn valid_zone(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
}

/// A port range Bigman closes, as firewalld writes it: at least 1000 ports,
/// ending above 1024, tcp or udp. Returns it in firewalld's own form.
pub fn wide_range(text: &str) -> Option<String> {
    let (ports, proto) = text.split_once('/')?;
    if proto != "tcp" && proto != "udp" {
        return None;
    }
    let (from, to) = ports.split_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(from) || !digits(to) {
        return None;
    }
    let (from, to): (u32, u32) = (from.parse().ok()?, to.parse().ok()?);
    (from >= 1 && from <= to && to <= 65535 && to - from + 1 >= 1000 && to > 1024)
        .then(|| format!("{from}-{to}/{proto}"))
}

/// A systemd unit name from a fixed table, or a value that looks like one.
pub fn unit_like(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ":-_.@\\".contains(c))
}

fn found<T>(table: &'static [T], key: impl Fn(&T) -> bool) -> Option<&'static T> {
    table.iter().find(|t| key(t))
}

impl Op {
    /// The first argument, which picks the polkit action.
    pub fn name(&self) -> String {
        match self {
            Op::ServiceOff(s) => format!("service-off.{}", s.key),
            Op::ServiceOn { service, .. } => format!("service-on.{}", service.key),
            Op::FirewallOn(f) => format!("firewall-on.{}", f.name()),
            Op::FirewallOff(f) => format!("firewall-off.{}", f.name()),
            Op::ZoneClose { .. } => "zone-close".into(),
            Op::ZoneReopen { .. } => "zone-reopen".into(),
            Op::SysctlSet(k) => format!("sysctl-set.{}", k.short),
            Op::SysctlReset(k) => format!("sysctl-reset.{}", k.short),
            Op::LlmnrOff => "llmnr-off".into(),
            Op::LlmnrOn => "llmnr-on".into(),
            Op::DockerLeave => "docker-leave".into(),
            Op::DockerJoin => "docker-join".into(),
            Op::JournalJoin => "journal-join".into(),
            Op::JournalLeave => "journal-leave".into(),
            Op::ToolInstall(t) => format!("tool-install.{}", t.id),
            Op::HookInstall => "hook-install".into(),
            Op::HookRemove => "hook-remove".into(),
            Op::HelperOn => "helper-on".into(),
            Op::HelperOff => "helper-off".into(),
            Op::LockAllow => "lock-allow".into(),
        }
    }

    /// The values after the name.
    pub fn args(&self) -> Vec<String> {
        match self {
            Op::ServiceOn { enable, start, .. } => {
                let mut a = vec![];
                for u in enable {
                    a.extend(["--enable".to_string(), u.clone()]);
                }
                for u in start {
                    a.extend(["--start".to_string(), u.clone()]);
                }
                a
            }
            Op::ZoneClose { zone, ranges } | Op::ZoneReopen { zone, ranges } => {
                let mut a = vec![zone.clone()];
                a.extend(ranges.iter().cloned());
                a
            }
            _ => vec![],
        }
    }

    pub fn argv(&self) -> Vec<String> {
        let mut a = vec![self.name()];
        a.extend(self.args());
        a
    }

    pub fn action_id(&self) -> String {
        action_id(&self.name())
    }

    /// The text polkit shows for this operation's action.
    pub fn message(&self) -> String {
        message(&self.name()).unwrap_or_default()
    }

    /// The operation named by `argv` (the name, then its values), or why not.
    ///
    /// The name must be the operation's own, to the letter. pkexec picks the
    /// polkit action by comparing the first argument with each action's
    /// `exec.argv1`, so any other spelling that still named an operation
    /// ("helper-on." with a trailing period) would run it under pkexec's
    /// generic action, past an organization's rule on the operation's own.
    pub fn parse(argv: &[String]) -> Result<Op, String> {
        let op = Self::parse_loosely(argv)?;
        match argv.first() {
            Some(name) if *name == op.name() => Ok(op),
            Some(name) => Err(format!("{name} is not an operation of {PACKAGED_PATH}")),
            None => Err("No operation was named".into()),
        }
    }

    /// [`Op::parse`] before the name is held to its exact spelling.
    fn parse_loosely(argv: &[String]) -> Result<Op, String> {
        let Some((name, rest)) = argv.split_first() else {
            return Err("No operation was named".into());
        };
        let none = |op: Op| -> Result<Op, String> {
            if rest.is_empty() {
                Ok(op)
            } else {
                Err(format!("{name} takes no values"))
            }
        };
        let (base, target) = name.split_once('.').unwrap_or((name, ""));
        let unknown = || format!("{name} is not an operation of {PACKAGED_PATH}");
        match base {
            "service-off" => {
                let s = found(SERVICES, |s| s.key == target).ok_or_else(unknown)?;
                none(Op::ServiceOff(s))
            }
            "service-on" => {
                let service = found(SERVICES, |s| s.key == target).ok_or_else(unknown)?;
                let (mut enable, mut start) = (vec![], vec![]);
                let mut it = rest.iter();
                while let Some(flag) = it.next() {
                    let unit = it
                        .next()
                        .ok_or_else(|| format!("{flag} needs a unit name"))?;
                    if !service.units.contains(&unit.as_str()) {
                        return Err(format!(
                            "{unit} is not one of {}'s units ({})",
                            service.name,
                            service.units.join(", ")
                        ));
                    }
                    if enable.contains(unit) || start.contains(unit) {
                        return Err(format!("{unit} is named twice"));
                    }
                    match flag.as_str() {
                        "--enable" => enable.push(unit.clone()),
                        "--start" => start.push(unit.clone()),
                        _ => return Err(format!("{flag} is not a value of {name}")),
                    }
                }
                if enable.is_empty() && start.is_empty() {
                    return Err(format!("{name} needs the units to enable or start"));
                }
                Ok(Op::ServiceOn {
                    service,
                    enable,
                    start,
                })
            }
            "firewall-on" | "firewall-off" => {
                let f = Firewall::from_name(target).ok_or_else(unknown)?;
                none(if base == "firewall-on" {
                    Op::FirewallOn(f)
                } else {
                    Op::FirewallOff(f)
                })
            }
            "zone-close" | "zone-reopen" if target.is_empty() => {
                let Some((zone, ranges)) = rest.split_first() else {
                    return Err(format!("{name} needs a firewalld zone and port ranges"));
                };
                if !valid_zone(zone) {
                    return Err(format!("{zone:?} is not a firewalld zone name"));
                }
                if ranges.is_empty() || ranges.len() > MAX_RANGES {
                    return Err(format!("{name} takes 1 to {MAX_RANGES} port ranges"));
                }
                let mut checked: Vec<String> = vec![];
                for r in ranges {
                    let w = wide_range(r).filter(|w| w == r).ok_or_else(|| {
                        format!("{r} is not a range of 1000 or more ports above 1024, written like 1025-65535/tcp")
                    })?;
                    if checked.contains(&w) {
                        return Err(format!("{r} is named twice"));
                    }
                    checked.push(w);
                }
                let zone = zone.clone();
                Ok(if base == "zone-close" {
                    Op::ZoneClose {
                        zone,
                        ranges: checked,
                    }
                } else {
                    Op::ZoneReopen {
                        zone,
                        ranges: checked,
                    }
                })
            }
            "sysctl-set" | "sysctl-reset" => {
                let k = found(KNOBS, |k| k.short == target).ok_or_else(unknown)?;
                none(if base == "sysctl-set" {
                    Op::SysctlSet(k)
                } else {
                    Op::SysctlReset(k)
                })
            }
            "tool-install" => {
                let t = found(TOOLS, |t| t.id == target).ok_or_else(unknown)?;
                none(Op::ToolInstall(t))
            }
            _ if !target.is_empty() => Err(unknown()),
            "llmnr-off" => none(Op::LlmnrOff),
            "llmnr-on" => none(Op::LlmnrOn),
            "docker-leave" => none(Op::DockerLeave),
            "docker-join" => none(Op::DockerJoin),
            "journal-join" => none(Op::JournalJoin),
            "journal-leave" => none(Op::JournalLeave),
            "hook-install" => none(Op::HookInstall),
            "hook-remove" => none(Op::HookRemove),
            "helper-on" => none(Op::HelperOn),
            "helper-off" => none(Op::HelperOff),
            "lock-allow" => none(Op::LockAllow),
            _ => Err(unknown()),
        }
    }
}

pub fn action_id(name: &str) -> String {
    format!("{ACTION_PREFIX}.{name}")
}

/// One polkit action: the operation name (pkexec's argv1), the dialog's
/// message and the short description `pkaction` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub name: String,
    pub description: String,
    pub message: String,
}

impl Action {
    pub fn id(&self) -> String {
        action_id(&self.name)
    }
}

fn units_text(s: &Service) -> String {
    match s.units {
        [one] => one.to_string(),
        many => {
            let (last, rest) = many.split_last().unwrap_or((&"", &[]));
            format!("{} or {last}", rest.join(", "))
        }
    }
}

/// Every action, in a fixed order: the policy file, the documentation and the
/// tests all come from this list.
///
/// A message says what the operation will do, all of it, and nothing root
/// cannot check. The operations Bigman offers as an Undo are run by whoever
/// asks, on whatever the system is now, so their messages do not say "as it
/// was before Bigman changed it": they name the change. Where what happens
/// depends on the values (which units, which zone and ranges), the message
/// ends with `$(command_line)`, which polkit replaces with them.
pub fn actions() -> Vec<Action> {
    let mut out = vec![];
    let mut add = |name: String, description: String, message: String| {
        out.push(Action {
            name,
            description,
            message,
        })
    };
    for s in SERVICES {
        add(
            format!("service-off.{}", s.key),
            format!("Turn off {}", s.name),
            format!(
                "Bigman asks to turn off {} ({}) on this computer and keep it from starting at boot. {}",
                s.name,
                units_text(s),
                s.off
            ),
        );
        add(
            format!("service-on.{}", s.key),
            format!("Turn on {}", s.name),
            format!(
                "Bigman asks to turn on {} ({}). It then accepts connections from other computers. Which of its units are started now (--start) and which are also started at every boot (--enable) is in this command: $(command_line)",
                s.name,
                units_text(s)
            ),
        );
    }
    for f in Firewall::ALL {
        let n = f.name();
        add(
            format!("firewall-on.{n}"),
            format!("Turn on the {n} firewall"),
            format!("Bigman asks to turn on the {n} firewall and start it at every boot. Programs that accept connections from other computers stop being reachable until they are allowed."),
        );
        add(
            format!("firewall-off.{n}"),
            format!("Turn off the {n} firewall"),
            format!("Bigman asks to turn off the {n} firewall and keep it from starting at boot. Every program that listens for connections becomes reachable from other computers."),
        );
    }
    add(
        "zone-close".into(),
        "Close wide port ranges in a firewalld zone".into(),
        "Bigman asks to close port ranges of 1000 or more ports above 1024 in a firewalld zone, so programs listening on them stop being reachable from other computers. Zone and ranges, in this command: $(command_line)".into(),
    );
    add(
        "zone-reopen".into(),
        "Open wide port ranges in a firewalld zone".into(),
        "Bigman asks to open port ranges of 1000 or more ports above 1024 in a firewalld zone. Programs listening on those ports become reachable from other computers. Zone and ranges, in this command: $(command_line)".into(),
    );
    for k in KNOBS {
        add(
            format!("sysctl-set.{}", k.short),
            format!("Set {} to {}", k.key, k.value),
            format!(
                "Bigman asks to set the kernel setting {} to {}, now and at every boot, {}.",
                k.key, k.value, k.set
            ),
        );
        add(
            format!("sysctl-reset.{}", k.short),
            format!("Set {} to 0", k.key),
            format!(
                "Bigman asks to set the kernel setting {} to 0 and delete {}, the file that sets it to {} at every boot, {}.",
                k.key, k.file, k.value, k.reset
            ),
        );
    }
    add(
        "llmnr-off".into(),
        "Stop asking the local network for computer names".into(),
        "Bigman asks to stop systemd-resolved from asking the local network for computer names (LLMNR), and to restart systemd-resolved.".into(),
    );
    add(
        "llmnr-on".into(),
        "Let systemd-resolved ask the local network for computer names".into(),
        "Bigman asks to delete /etc/systemd/resolved.conf.d/90-bigman-llmnr.conf, the file that keeps systemd-resolved from asking the local network for computer names (LLMNR), and to restart systemd-resolved. It then asks the local network unless another setting on this computer turns that off.".into(),
    );
    add(
        "docker-leave".into(),
        "Leave the docker group".into(),
        "Bigman asks to remove the account that asked from the docker group. That account then needs sudo for docker commands, from its next login.".into(),
    );
    add(
        "docker-join".into(),
        "Join the docker group".into(),
        "Bigman asks to add the account that asked to the docker group. Members of docker can get full administrator rights without a password.".into(),
    );
    add(
        "journal-join".into(),
        "Join systemd-journal".into(),
        "Bigman asks to add the account that asked to the systemd-journal group, so it can read the system journal, which includes other system logs.".into(),
    );
    add(
        "journal-leave".into(),
        "Leave systemd-journal".into(),
        "Bigman asks to remove the account that asked from the systemd-journal group.".into(),
    );
    for t in TOOLS {
        add(
            format!("tool-install.{}", t.id),
            format!("Install {}", t.label),
            format!(
                "Bigman asks to install {} from this computer's configured package repositories.",
                t.label
            ),
        );
    }
    add(
        "hook-install".into(),
        "Add Bigman's package-manager hook".into(),
        "Bigman asks to add a hook that makes the package manager run /usr/bin/bigman as root before each install or upgrade, to show the packages to the person logged in first. Where the package manager is dnf and its actions plugin is missing, Bigman first installs that plugin (the package libdnf5-plugin-actions) from this computer's configured package repositories.".into(),
    );
    add(
        "hook-remove".into(),
        "Remove Bigman's package-manager hook".into(),
        "Bigman asks to remove its package-manager hook, so installs and upgrades no longer wait for Bigman.".into(),
    );
    add(
        "helper-on".into(),
        "Turn on reader identification".into(),
        "Bigman asks to turn on its reader-identification service, /usr/bin/bigman-canary-helper running as root. Every account on this computer can then learn the process and account behind each access to a file it owns, as Bigman does for its decoy files.".into(),
    );
    add(
        "helper-off".into(),
        "Turn off reader identification".into(),
        "Bigman asks to turn off its reader-identification service and delete what it set up for it, including the list of accounts it may lock.".into(),
    );
    add(
        "lock-allow".into(),
        "Allow account locking".into(),
        "Bigman asks to let its reader-identification service lock the account that asked whenever any program running as that account asks it to. Bigman asks when that account touches one of its decoy files. Until an administrator unlocks it, the account then cannot log in or use sudo.".into(),
    );
    out
}

/// The message of the action named `name`.
pub fn message(name: &str) -> Option<String> {
    actions()
        .into_iter()
        .find(|a| a.name == name)
        .map(|a| a.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn every_action_is_an_operation_and_back() {
        let all = actions();
        let mut names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        let len = names.len();
        names.dedup();
        assert_eq!(len, names.len(), "action names are unique");
        for a in &all {
            // polkit allows only [A-Za-z0-9.-] in action IDs (polkit(8)).
            assert!(
                a.id()
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)),
                "{}",
                a.id()
            );
            let op = match a.name.as_str() {
                "zone-close" | "zone-reopen" => {
                    Op::parse(&argv(&[&a.name, "public", "1025-65535/tcp"])).unwrap()
                }
                n if n.starts_with("service-on.") => {
                    let key = n.trim_start_matches("service-on.");
                    let s = SERVICES.iter().find(|s| s.key == key).unwrap();
                    Op::parse(&argv(&[n, "--enable", s.units[0]])).unwrap()
                }
                n => Op::parse(&argv(&[n])).unwrap(),
            };
            assert_eq!(op.name(), a.name);
            assert_eq!(op.message(), a.message);
            assert_eq!(Op::parse(&op.argv()).unwrap(), op, "{}", a.name);
            assert!(!a.message.contains("$(") || a.message.contains("$(command_line)"));
            // A message names the change. It does not say how things were
            // before Bigman changed them, which root cannot check: an undo
            // runs for whoever asks, on the system as it is now.
            for claim in ["as it was", "as they were", "as it did", "before bigman"] {
                assert!(
                    !a.message.to_lowercase().contains(claim),
                    "{claim} in {}",
                    a.message
                );
            }
            // The product's copy rules: no alarm words, no reassurance words.
            let lower = a.message.to_lowercase();
            for word in [
                "threat", "attack", "infected", "danger", "critical", "safe", "clean", "protect",
                "secure",
            ] {
                assert!(!lower.contains(word), "{word} in {}", a.message);
            }
            // The app's vocabulary: I recognise this, Leave as it is and Mark as
            // reviewed are decisions about what Bigman found, taken back with
            // Take back; a password dialog is always a change to the computer,
            // whose reverse is another change (Undo in the app), so none of
            // the decision words belong in one.
            for text in [&a.message, &a.description] {
                let lower = text.to_lowercase();
                for phrase in [
                    "approve",
                    "baseline",
                    "recognise",
                    "mark as known",
                    "marked as known",
                    "mark as reviewed",
                    "leave as it is",
                    "take back",
                    "taken back",
                ] {
                    assert!(!lower.contains(phrase), "{phrase} in {text}");
                }
            }
        }
        assert_eq!(
            all.len(),
            SERVICES.len() * 2 + 4 + 2 + KNOBS.len() * 2 + 2 + 4 + TOOLS.len() + 5
        );
        // Everything an operation may do is in its message: adding the hook
        // can install a package first, and which units are turned on, and
        // how, is only in the values.
        assert!(message("hook-install")
            .unwrap()
            .contains("libdnf5-plugin-actions"));
        for s in SERVICES {
            assert!(message(&format!("service-on.{}", s.key))
                .unwrap()
                .ends_with("$(command_line)"));
        }
        // Root cannot tell a decoy from any other file, or a touched decoy
        // from a program that just asks: the helper serves every account,
        // for any file it owns, and locks an account that opted in whenever
        // a program running as it asks.
        let lock = message("lock-allow").unwrap();
        assert!(
            lock.contains("any program running as that account"),
            "{lock}"
        );
        let helper = message("helper-on").unwrap();
        assert!(
            helper.contains("Every account on this computer") && helper.contains("a file it owns"),
            "{helper}"
        );
    }

    #[test]
    fn unknown_names_values_and_extra_arguments_are_refused() {
        for bad in [
            &[][..],
            &["service-off"],
            &["service-off.evil"],
            &["service-off.sshd", "x"],
            &["service-off.sshd", "--enable", "sshd.service"],
            &["service-on.sshd"],
            &["service-on.sshd", "--enable"],
            &["service-on.sshd", "--enable", "evil.service"],
            &["service-on.sshd", "--enable", "cups-browsed.service"],
            &[
                "service-on.sshd",
                "--enable",
                "sshd.service",
                "--start",
                "sshd.service",
            ],
            &["service-on.sshd", "--stop", "sshd.service"],
            &["firewall-on"],
            &["firewall-on.iptables"],
            &["zone-close"],
            &["zone-close", "public"],
            &["zone-close", "a b", "1025-65535/tcp"],
            &["zone-close", "", "1025-65535/tcp"],
            &["zone-close", "public", "22/tcp"],
            &["zone-close", "public", "1-999/tcp"],
            &["zone-close", "public", "1025-1999/tcp"],
            &["zone-close", "public", "1025-65535/sctp"],
            &["zone-close", "public", "01025-65535/tcp"],
            &["zone-close", "public", "1025-65535/tcp", "1025-65535/tcp"],
            &["zone-close.public", "1025-65535/tcp"],
            &["sysctl-set.kernel.yama.ptrace_scope"],
            &["sysctl-set.evil"],
            &["tool-install.curl"],
            &["llmnr-off.x"],
            &["llmnr-off", "x"],
            &["--explain"],
            &["/bin/sh"],
            &["helper-on", "--enable", "x"],
            // Another spelling of a real name matches no action's argv1, so
            // pkexec would run it under its generic action.
            &["zone-close.", "public", "1025-65535/tcp"],
            &["zone-reopen.", "public", "1025-65535/tcp"],
            &["llmnr-off."],
            &["llmnr-on."],
            &["docker-leave."],
            &["docker-join."],
            &["journal-join."],
            &["journal-leave."],
            &["hook-install."],
            &["hook-remove."],
            &["helper-on."],
            &["helper-off."],
            &["lock-allow."],
            &["service-off.sshd."],
            &["Helper-on"],
            &["helper-on "],
        ] {
            assert!(Op::parse(&argv(bad)).is_err(), "{bad:?}");
        }
        // Every operation without a target, with a period after its name: the
        // same refusal an unknown name gets, and never the operation.
        for a in actions().iter().filter(|a| !a.name.contains('.')) {
            let mut dotted = vec![format!("{}.", a.name)];
            if a.name.starts_with("zone-") {
                dotted.extend(["public".to_string(), "1025-65535/tcp".into()]);
            }
            let why = Op::parse(&dotted).unwrap_err();
            assert!(why.contains("is not an operation"), "{dotted:?}: {why}");
        }
        let many: Vec<String> = std::iter::once("zone-close".to_string())
            .chain(std::iter::once("public".into()))
            .chain((0..=MAX_RANGES).map(|i| format!("{}-65535/tcp", 1025 + i)))
            .collect();
        assert!(Op::parse(&many).is_err());
        assert_eq!(
            wide_range("1025-65535/udp").as_deref(),
            Some("1025-65535/udp")
        );
        assert_eq!(
            wide_range("1025-2024/tcp").as_deref(),
            Some("1025-2024/tcp")
        );
        assert_eq!(wide_range("1025-2023/tcp"), None);
        assert!(unit_like("sshd.service") && !unit_like("--system") && !unit_like("a b"));
    }

    #[test]
    fn values_come_back_in_the_order_given() {
        let op = Op::parse(&argv(&[
            "service-on.sshd",
            "--enable",
            "sshd.service",
            "--start",
            "sshd.socket",
        ]))
        .unwrap();
        assert_eq!(
            op.args(),
            ["--enable", "sshd.service", "--start", "sshd.socket"]
        );
        assert_eq!(op.action_id(), "org.bigman.admin.service-on.sshd");
    }
}
