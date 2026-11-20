use crate::{
    runner::{self, Cancel},
    store::{home, Store},
};
use anyhow::{bail, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
/// The Downloads folder: XDG_DOWNLOAD_DIR from user-dirs.dirs, which desktops
/// localise (~/Téléchargements), else ~/Downloads.
pub fn downloads() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    fs::read_to_string(config.join("user-dirs.dirs"))
        .ok()
        .and_then(|text| user_dir(&text, "XDG_DOWNLOAD_DIR", &home()))
        .unwrap_or_else(|| home().join("Downloads"))
}

/// One `XDG_..._DIR="$HOME/..."` line; only $HOME-relative or absolute paths.
fn user_dir(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))?
        .trim()
        .trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None if value.starts_with('/') => PathBuf::from(value),
        None => return None,
    };
    // "$HOME/" alone means the desktop turned the folder off.
    (path != home).then_some(path)
}
/// Optional tool groups Setup can install, with the binaries that show they are present.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct ToolGroup {
    pub id: String,
    pub label: String,
    pub purpose: String,
    pub installed: bool,
}

const TOOL_GROUPS: [(&str, &str, &str, &[&str]); 7] = [
    (
        "clamav",
        "ClamAV",
        "Known-malware file scanning and signature updates",
        &["clamscan", "freshclam"],
    ),
    (
        "shellcheck",
        "ShellCheck",
        "Shell correctness checks during installer inspection",
        &["shellcheck"],
    ),
    (
        "sandbox",
        "Bubblewrap and strace",
        "Offline installer rehearsal and isolated PDF parsing",
        &["bwrap", "strace"],
    ),
    (
        "pdf",
        "Poppler utilities",
        "PDF metadata and link extraction",
        &["pdfinfo"],
    ),
    (
        "container",
        "Podman",
        "Disposable containers for untrusted projects",
        &["podman"],
    ),
    ("lynis", "Lynis", "System hardening audit", &["lynis"]),
    (
        "firewall",
        "OpenSnitch",
        "Application firewall",
        &["opensnitch-ui"],
    ),
];

pub fn tool_groups() -> Vec<ToolGroup> {
    TOOL_GROUPS
        .iter()
        .map(|(id, label, purpose, binaries)| ToolGroup {
            id: (*id).into(),
            label: (*label).into(),
            purpose: (*purpose).into(),
            installed: binaries.iter().all(|b| runner::available(b)),
        })
        .collect()
}

pub fn tool_plan(tool: &str) -> Result<Vec<String>> {
    let os = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let fedora = os.lines().any(|l| l == "ID=fedora");
    let debian = os.lines().any(|l| l == "ID=ubuntu" || l == "ID=debian");
    let packages:Vec<&str>=match tool{"clamav"=>vec!["clamav"],"shellcheck"=>vec!["ShellCheck"],"sandbox"=>vec!["bubblewrap","strace"],"lynis"=>vec!["lynis"],"pdf"=>vec!["poppler-utils"],"container"=>vec!["podman"],"firewall"=>vec!["opensnitch"],_=>bail!("Install this optional tool using its upstream instructions; no verified package mapping is configured.")};
    if !fedora && !debian {
        bail!("Automatic package setup supports Fedora, Debian and Ubuntu. Use your distribution's package manager on this system.");
    }
    let mut argv = if fedora {
        vec!["dnf", "install", "-y"]
    } else {
        vec!["apt-get", "install", "-y"]
    };
    for p in packages {
        argv.push(if debian && p == "ShellCheck" {
            "shellcheck"
        } else {
            p
        });
    }
    crate::privileged::pkexec(&argv)
}
/// Your login name, from the password database rather than the environment.
pub fn login_name() -> Result<String> {
    let entry = unsafe { libc::getpwuid(libc::geteuid()) };
    if entry.is_null() {
        bail!("Your account is not in the password database");
    }
    let name = unsafe { std::ffi::CStr::from_ptr((*entry).pw_name) }
        .to_string_lossy()
        .into_owned();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        bail!("Unexpected login name {name:?}");
    }
    Ok(name)
}

/// The command that adds you to (or removes you from) systemd-journal, the group
/// that lets the denials source read the system journal without root.
pub fn journal_group_plan(remove: bool) -> Result<Vec<String>> {
    let group = std::ffi::CString::new("systemd-journal")?;
    if unsafe { libc::getgrnam(group.as_ptr()) }.is_null() {
        bail!("This system has no systemd-journal group; the journal may use adm or wheel instead");
    }
    let user = login_name()?;
    crate::privileged::pkexec(&if remove {
        ["gpasswd", "-d", &user, "systemd-journal"]
    } else {
        ["usermod", "-aG", "systemd-journal", &user]
    })
}

pub fn journal_group(remove: bool, stop: &Cancel) -> Result<String> {
    let plan = journal_group_plan(remove)?;
    let o = runner::run(Command::new(&plan[0]).args(&plan[1..]), 120, stop)?;
    if !o.ok() {
        bail!(
            "The group change did not complete: {:?}\n{}\n{}",
            o.code,
            o.stdout,
            o.stderr
        );
    }
    Ok(if remove {
        "You are no longer in systemd-journal. Denials stop being collected from your next login."
    } else {
        "You are now in systemd-journal. Log out and back in; denials are collected from then on."
    }
    .into())
}

pub fn install_tool(tool: &str, apply: bool, stop: &Cancel) -> Result<String> {
    let plan = tool_plan(tool)?;
    if !apply {
        return Ok(format!("Install from configured distribution repositories:\n{}\nAdministrator authentication will be handled by polkit.",plan.join(" ")));
    }
    let o = runner::run(Command::new(&plan[0]).args(&plan[1..]), 600, stop)?;
    if !o.ok() {
        bail!(
            "Installation did not complete: {:?}\n{}\n{}",
            o.code,
            o.stdout,
            o.stderr
        );
    }
    Ok(format!("{}\n{}", o.stdout, o.stderr))
}
fn quote(s: &str) -> Result<String> {
    if s.contains(['\n', '\r', '\0']) {
        bail!("Invalid service argument");
    }
    Ok(format!(
        "\"{}\"",
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    ))
}

/// A path as a unit's Condition…= value takes it: the rest of the line, with
/// `%` doubled (systemd expands specifiers there) and no quoting.
fn condition_path(s: &str) -> Result<String> {
    if s.contains(['\n', '\r', '\0']) || !s.starts_with('/') {
        bail!("Invalid service argument");
    }
    Ok(s.replace('%', "%%"))
}

const DAEMON_UNIT: &str = "bigmand.service";
const UPDATE_UNIT: &str = "bigman-update.service";
const TIMER_UNIT: &str = "bigman-update.timer";

/// Where the Bigman package installs its user units (systemd's directory for
/// user units that come with a package), disabled. An administrator turns them
/// on for every account with `systemctl --global enable`; see
/// docs/organizations.md.
pub const PACKAGED_UNIT_DIR: &str = "/usr/lib/systemd/user";
/// Where `systemctl --global enable`, or a preset, links user units for every account.
pub const GLOBAL_UNIT_DIR: &str = "/etc/systemd/user";
/// The program the packaged units run.
const PACKAGED_DAEMON: &str = "/usr/bin/bigmand";

/// The units Setup writes itself, when it does not use the packaged ones: for a
/// Bigman that is not the package's (a copy under ~/.local), or a separate
/// profile (`--state`). Each names its program by full path and the store.
///
/// - No NoNewPrivileges= on bigmand: it runs pkexec for the changes you
///   approve (installing a tool, turning reader identification on), and pkexec
///   refuses to run under it ("pkexec must be setuid root"; seen in a user
///   unit on Fedora 44, Debian 12, Ubuntu 22.04 and Arch). Earlier versions set
///   it, which made every such change fail once bigmand was started at login.
/// - ConditionFileIsExecutable=: once the program is uninstalled the unit is
///   skipped at login, instead of failing and restarting every 10 seconds.
pub fn service_plan(store: &Store) -> Result<Vec<(String, String)>> {
    units_for(&programs()?, &store.root)
}

/// `bigman` and `bigmand` as Setup's units name them.
fn programs() -> Result<(PathBuf, PathBuf)> {
    Ok((
        runner::bigman_executable()?,
        runner::sibling_executable("bigmand")?,
    ))
}

fn units_for(
    (exe, daemon_exe): &(PathBuf, PathBuf),
    state: &Path,
) -> Result<Vec<(String, String)>> {
    let base = format!(
        "{} --state {}",
        quote(&exe.to_string_lossy())?,
        quote(&state.to_string_lossy())?
    );
    let update = format!("[Unit]\nDescription=Bigman private signature update\nConditionFileIsExecutable={}\n[Service]\nType=oneshot\nExecStart={base} update\nNoNewPrivileges=true\nUMask=0077\n", condition_path(&exe.to_string_lossy())?);
    let daemon = format!(
        "[Unit]\nDescription=Bigman collector daemon\nConditionFileIsExecutable={}\n[Service]\nType=simple\nExecStart={} --state {}\nRestart=on-failure\nRestartSec=10\nUMask=0077\nLimitCORE=0\n[Install]\nWantedBy=default.target\n",
        condition_path(&daemon_exe.to_string_lossy())?,
        quote(&daemon_exe.to_string_lossy())?,
        quote(&state.to_string_lossy())?
    );
    let update_timer="[Unit]\nDescription=Daily Bigman definitions update\n[Timer]\nOnCalendar=daily\nPersistent=true\nRandomizedDelaySec=5m\n[Install]\nWantedBy=timers.target\n";
    Ok(vec![
        (DAEMON_UNIT.into(), daemon),
        (UPDATE_UNIT.into(), update),
        (TIMER_UNIT.into(), update_timer.into()),
    ])
}

/// What earlier versions of Setup wrote for the same programs and store, so
/// they are still recognised as Bigman's own and replaced rather than kept as
/// settings you chose.
fn earlier_units_for(
    (exe, daemon_exe): &(PathBuf, PathBuf),
    state: &Path,
) -> Result<Vec<(String, String)>> {
    let base = format!(
        "{} --state {}",
        quote(&exe.to_string_lossy())?,
        quote(&state.to_string_lossy())?
    );
    Ok(vec![
        (
            DAEMON_UNIT.into(),
            format!(
                "[Unit]\nDescription=Bigman collector daemon\n[Service]\nType=simple\nExecStart={} --state {}\nRestart=on-failure\nRestartSec=10\nNoNewPrivileges=true\nUMask=0077\n[Install]\nWantedBy=default.target\n",
                quote(&daemon_exe.to_string_lossy())?,
                quote(&state.to_string_lossy())?
            ),
        ),
        (
            UPDATE_UNIT.into(),
            format!("[Unit]\nDescription=Bigman private signature update\n[Service]\nType=oneshot\nExecStart={base} update\nNoNewPrivileges=true\nUMask=0077\n"),
        ),
    ])
}

/// Whether `contents` is a unit `name` that Setup wrote, now or in an earlier version.
fn written_by_setup(store: &Store, name: &str, contents: &[u8]) -> Result<bool> {
    written_by_setup_for(&programs()?, &store.root, name, contents)
}

fn written_by_setup_for(
    programs: &(PathBuf, PathBuf),
    state: &Path,
    name: &str,
    contents: &[u8],
) -> Result<bool> {
    Ok(units_for(programs, state)?
        .into_iter()
        .chain(earlier_units_for(programs, state)?)
        .any(|(n, c)| n == name && c.as_bytes() == contents))
}

/// Units earlier versions installed: the daily Downloads scan, which the
/// daemon's Downloads watch replaces. Installing or removing clears them.
const LEGACY: [&str; 2] = ["bigman-scan.timer", "bigman-scan.service"];

/// Where per-user units live.
fn unit_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("systemd/user")
}

/// Who makes a unit start on its own.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StartedBy {
    /// Nobody: it starts only when Bigman is opened (bigmand) or not at all.
    Off,
    /// You: Setup, `bigman services --apply`, canary setup or `systemctl --user enable`.
    You,
    /// An administrator, for every account on this computer
    /// (`systemctl --global enable`, or a preset). Only an administrator can
    /// turn it off; your own choices cannot.
    Everyone,
}

/// What starts at login, and from which units.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq, ts_rs::TS)]
#[ts(export)]
pub struct LoginServices {
    /// bigmand (and with it the canary and startup monitor) at login.
    pub daemon: StartedBy,
    /// The daily ClamAV signature download.
    pub update: StartedBy,
    /// The Bigman package installed its units in /usr/lib/systemd/user, and
    /// Setup turns those on rather than writing its own.
    pub packaged: bool,
    /// Unit files of your own in ~/.config/systemd/user (written by Setup or
    /// an earlier Bigman, or by you), which systemd uses instead of the
    /// packaged ones of the same name.
    pub own_units: bool,
}

/// The `.wants` folder `systemctl enable` links each unit from.
fn wants(unit: &str) -> &'static str {
    if unit == TIMER_UNIT {
        "timers.target.wants"
    } else {
        "default.target.wants"
    }
}

fn masked(dir: &Path, unit: &str) -> bool {
    fs::read_link(dir.join(unit)).is_ok_and(|target| target == Path::new("/dev/null"))
}

fn linked(dir: &Path, unit: &str) -> bool {
    dir.join(wants(unit)).join(unit).symlink_metadata().is_ok()
}

/// Who starts `unit`, from the folders systemd reads for your account: yours
/// (~/.config/systemd/user), the administrator's for every account
/// (/etc/systemd/user) and the package's (/usr/lib/systemd/user). A mask in
/// either of the first two wins, and so does the administrator's link, which
/// nothing you do removes.
fn started_by_in(own: &Path, global: &Path, packaged: &Path, unit: &str) -> StartedBy {
    if masked(own, unit) || masked(global, unit) {
        return StartedBy::Off;
    }
    // The timer starts the service, so the service's file must be there too.
    let files: &[&str] = if unit == TIMER_UNIT {
        &[TIMER_UNIT, UPDATE_UNIT]
    } else {
        &[unit]
    };
    let loadable = files
        .iter()
        .all(|f| [own, global, packaged].iter().any(|d| d.join(f).is_file()));
    if !loadable {
        StartedBy::Off
    } else if linked(global, unit) {
        StartedBy::Everyone
    } else if linked(own, unit) {
        StartedBy::You
    } else {
        StartedBy::Off
    }
}

fn packaged_in(packaged: &Path) -> bool {
    [DAEMON_UNIT, UPDATE_UNIT, TIMER_UNIT]
        .iter()
        .all(|u| packaged.join(u).is_file())
}

fn own_units_in(own: &Path) -> bool {
    [DAEMON_UNIT, UPDATE_UNIT, TIMER_UNIT]
        .iter()
        .any(|u| own.join(u).is_file())
}

/// What starts at login now, read from systemd's folders the way the user
/// service manager reads them (checked against `systemctl --user is-enabled`
/// by scripts/test-root-paths.sh).
pub fn login_services() -> LoginServices {
    let (own, global, packaged) = (
        unit_dir(),
        PathBuf::from(GLOBAL_UNIT_DIR),
        PathBuf::from(PACKAGED_UNIT_DIR),
    );
    LoginServices {
        daemon: started_by_in(&own, &global, &packaged, DAEMON_UNIT),
        update: started_by_in(&own, &global, &packaged, TIMER_UNIT),
        packaged: packaged_in(&packaged),
        own_units: own_units_in(&own),
    }
}

/// Whether the background services are on, so bigmand and the signature update
/// start at login. The timer tells this from canary setup, which turns on
/// bigmand alone.
pub fn services_installed() -> bool {
    login_services().update != StartedBy::Off
}

/// Whether Setup turns on the units the package installed instead of writing
/// its own: they are there, the bigmand next to this program is the one they
/// run, and the store is the default one, which they use.
pub fn uses_packaged_units(store: &Store) -> bool {
    packaged_in(Path::new(PACKAGED_UNIT_DIR))
        && runner::sibling_executable("bigmand").is_ok_and(|p| p == Path::new(PACKAGED_DAEMON))
        && store.root == crate::store::default_root()
}

fn systemctl_user(args: &[&str], stop: &Cancel) -> Result<runner::Output> {
    let mut all = vec!["--user"];
    all.extend_from_slice(args);
    runner::run(Command::new("systemctl").args(&all), 30, stop)
}

/// Where a unit of yours that Setup is about to drop goes: deleted when Setup
/// wrote it, else kept beside it as a backup.
fn set_aside(store: &Store, path: &Path, name: &str) -> Result<Option<PathBuf>> {
    let contents = fs::read(path)?;
    if written_by_setup(store, name, &contents)? {
        fs::remove_file(path)?;
        return Ok(None);
    }
    let backup = path.with_file_name(format!("{name}.{}.bak", crate::model::now()));
    fs::rename(path, &backup)?;
    Ok(Some(backup))
}

pub fn services(store: &Store, apply: bool, remove: bool, stop: &Cancel) -> Result<String> {
    if apply {
        adopt_monitor_service(store, stop)?;
    }
    let packaged = uses_packaged_units(store);
    let plan = service_plan(store)?;
    let root = unit_dir();
    let legacy: Vec<&str> = LEGACY
        .iter()
        .copied()
        .filter(|n| root.join(n).exists())
        .collect();
    let own: Vec<&str> = [DAEMON_UNIT, UPDATE_UNIT, TIMER_UNIT]
        .into_iter()
        .filter(|n| root.join(n).symlink_metadata().is_ok() && !masked(&root, n))
        .collect();
    let everyone: Vec<&str> = [DAEMON_UNIT, TIMER_UNIT]
        .into_iter()
        .filter(|n| linked(Path::new(GLOBAL_UNIT_DIR), n))
        .collect();
    if !apply {
        let replaced = if legacy.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nAlso stops and deletes {}, the daily Downloads scan from an earlier version; the collector daemon now checks each new download as it arrives.",
                legacy.join(" and ")
            )
        };
        let global = if everyone.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nAn administrator turned on {} for every account on this computer ({}); {}",
                everyone.join(" and "),
                GLOBAL_UNIT_DIR,
                if remove {
                    "removing yours does not stop that."
                } else {
                    "this adds your own choice beside theirs."
                }
            )
        };
        if packaged {
            let units = [DAEMON_UNIT, UPDATE_UNIT, TIMER_UNIT]
                .iter()
                .map(|n| {
                    let path = Path::new(PACKAGED_UNIT_DIR).join(n);
                    format!(
                        "\n{}\n{}",
                        path.display(),
                        fs::read_to_string(&path).unwrap_or_default()
                    )
                })
                .collect::<String>();
            let yours = if own.is_empty() {
                String::new()
            } else {
                format!(
                    "\n\nYour own {} in {} {} used instead of the packaged units of the same name; {}",
                    own.join(", "),
                    root.display(),
                    if own.len() == 1 { "is" } else { "are" },
                    if remove {
                        "they are deleted when Bigman wrote them, and kept as a .bak copy otherwise."
                    } else {
                        "they are deleted when Bigman wrote them, and kept as a .bak copy otherwise, so the packaged units apply."
                    }
                )
            };
            return Ok(format!(
                "{} for your account:\nsystemctl --user {} bigmand.service bigman-update.timer{yours}{global}{replaced}\n\nThe units are the Bigman package's, in {PACKAGED_UNIT_DIR}:\n{units}",
                if remove {
                    "Turn off the units the Bigman package installed"
                } else {
                    "Turn on the units the Bigman package installed"
                },
                if remove { "disable --now" } else { "enable --now" },
            ));
        }
        return Ok(format!(
            "{} per-user units in {}{global}{replaced}\n{}",
            if remove {
                "Remove"
            } else {
                "Install and enable"
            },
            root.display(),
            plan.iter()
                .map(|(n, c)| format!("\n{n}\n{c}"))
                .collect::<String>()
        ));
    }
    fs::create_dir_all(&root)?;
    if legacy.contains(&"bigman-scan.timer") {
        let o = systemctl_user(&["disable", "--now", "bigman-scan.timer"], stop)?;
        if !o.ok() {
            bail!("Could not disable the old daily scan: {}", o.stderr);
        }
    }
    for n in &legacy {
        fs::remove_file(root.join(n))?;
    }
    let mut kept = Vec::new();
    if remove || (packaged && !own.is_empty()) {
        // Links of yours go first: they may point at your own files.
        let o = systemctl_user(&["disable", "--now", DAEMON_UNIT, TIMER_UNIT], stop)?;
        if !o.ok() && remove {
            bail!("Could not disable units: {}", o.stderr);
        }
        for n in &own {
            let path = root.join(n);
            if packaged {
                kept.extend(set_aside(store, &path, n)?);
            } else if remove {
                fs::remove_file(path)?;
            }
        }
    }
    if !remove && !packaged {
        for (n, c) in &plan {
            let p = root.join(n);
            if p.exists() {
                let existing = fs::read(&p)?;
                if existing != c.as_bytes() && !written_by_setup(store, n, &existing)? {
                    fs::copy(&p, root.join(format!("{n}.{}.bak", crate::model::now())))?;
                }
            }
            let mut tmp = tempfile::NamedTempFile::new_in(&root)?;
            use std::io::Write;
            tmp.write_all(c.as_bytes())?;
            tmp.persist(p).map_err(|e| e.error)?;
        }
    }
    let o = systemctl_user(&["daemon-reload"], stop)?;
    if !o.ok() {
        bail!("Units written, but daemon reload failed: {}", o.stderr);
    }
    if !remove {
        let o = systemctl_user(&["enable", "--now", DAEMON_UNIT, TIMER_UNIT], stop)?;
        if !o.ok() {
            bail!("Units written, but enable failed: {}", o.stderr);
        }
    }
    let mut done = if remove {
        "User services removed.".to_string()
    } else {
        format!("The collector daemon, with the canary and startup monitor inside it, and the daily signature update are enabled{}. They follow your user session; no system-wide service or lingering was enabled. A daemon the app already started keeps running until you log out, and the service takes over from the next login.", if packaged { ", from the units the Bigman package installed" } else { "" })
    };
    if !kept.is_empty() {
        done.push_str(&format!(
            " Your own units, which had other settings, are kept as {}.",
            kept.iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if remove && !everyone.is_empty() {
        done.push_str(&format!(
            " An administrator turned on {} for every account on this computer ({GLOBAL_UNIT_DIR}), so {} still {} at login.",
            everyone.join(" and "),
            if everyone.len() == 1 { "it" } else { "they" },
            if everyone.len() == 1 { "starts" } else { "start" },
        ));
    }
    Ok(done)
}
/// Configures only bigmand at login, which carries the monitor; canary setup must
/// not enable the other units. Removing leaves it when the full background
/// services are installed, and never stops a running bigmand.
pub fn daemon_login_service(store: &Store, remove: bool, stop: &Cancel) -> Result<()> {
    let root = unit_dir();
    if remove && services_installed() {
        return Ok(());
    }
    let (name, contents) = service_plan(store)?
        .into_iter()
        .find(|(name, _)| name == DAEMON_UNIT)
        .unwrap();
    let path = root.join(&name);
    let own = path.symlink_metadata().is_ok();
    let started = login_services().daemon;
    // The package's unit, when Setup uses it and you have none of your own.
    let packaged = !own && uses_packaged_units(store);
    if packaged {
        // An administrator's link starts it already, and is not yours to remove.
        if started == StartedBy::Everyone || (started == StartedBy::Off) == remove {
            return Ok(());
        }
    } else if own {
        let existing = crate::store::read_file(&path, crate::store::MAX_INPUT)?;
        if existing != contents.as_bytes() && !written_by_setup(store, &name, &existing)? {
            bail!("Existing bigmand unit has different settings. Review it in Tools before replacing it: {}", path.display());
        }
    } else if remove {
        return Ok(());
    }
    let probe = systemctl_user(&["show-environment"], stop)?;
    if !probe.ok() {
        bail!("User service manager unavailable: {}", probe.stderr);
    }
    if remove {
        let result = systemctl_user(&["disable", &name], stop)?;
        if !result.ok() {
            bail!("Could not disable bigmand at login: {}", result.stderr);
        }
        if !packaged {
            fs::remove_file(&path)?;
        }
    } else if !packaged {
        fs::create_dir_all(&root)?;
        let mut file = tempfile::NamedTempFile::new_in(&root)?;
        use std::io::Write;
        file.write_all(contents.as_bytes())?;
        file.persist(&path).map_err(|e| e.error)?;
    }
    let reload = systemctl_user(&["daemon-reload"], stop)?;
    if !reload.ok() {
        bail!("bigmand unit changed, but reload failed: {}", reload.stderr);
    }
    if !remove {
        let result = systemctl_user(&["enable", &name], stop)?;
        if !result.ok() {
            bail!("Could not enable bigmand at login: {}", result.stderr);
        }
    }
    Ok(())
}

/// Earlier versions ran the monitor as its own login service, which kept running
/// after Bigman was stopped. Moves one Bigman wrote over to bigmand: the monitor
/// stays on, and only bigmand starts at login. A unit with other settings is left.
pub fn adopt_monitor_service(store: &Store, stop: &Cancel) -> Result<()> {
    let name = "bigman-monitor.service";
    let path = unit_dir().join(name);
    if path.symlink_metadata().is_err() {
        return Ok(());
    }
    let base = format!(
        "{} --state {}",
        quote(&runner::bigman_executable()?.to_string_lossy())?,
        quote(&store.root.to_string_lossy())?
    );
    let ours = format!("[Unit]\nDescription=Bigman local canary and persistence monitor\n[Service]\nType=simple\nExecStart={base} watch\nRestart=on-failure\nRestartSec=5\nNoNewPrivileges=true\nUMask=0077\n[Install]\nWantedBy=default.target\n");
    if crate::store::read_file(&path, crate::store::MAX_INPUT)? != ours.as_bytes() {
        return Ok(());
    }
    crate::checks::canary::setup::keep_on(store)?;
    let result = systemctl_user(&["disable", "--now", name], stop)?;
    if !result.ok() {
        bail!(
            "Could not disable the old monitor service: {}",
            result.stderr
        );
    }
    fs::remove_file(&path)?;
    daemon_login_service(store, false, stop)
}
pub fn open_tool(tool: &str) -> Result<()> {
    match tool {
        "firewall" => runner::spawn_detached(&mut Command::new("opensnitch-ui"))?,
        _ => bail!("Unsupported application"),
    };
    Ok(())
}
/// The Firefox build's add-on ID, set in browser-extension/manifest.json. Firefox
/// starts the host with the manifest's path and this ID as its two arguments.
pub const FIREFOX_EXTENSION_ID: &str = "link-detector@bigman-antivirus";
const HOST_MANIFEST: &str = "com.bigman.pdf_scanner.json";
fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}
/// Chrome and Chromium per-user native-messaging host manifests.
pub fn chrome_manifest_paths() -> Vec<PathBuf> {
    ["google-chrome", "chromium"]
        .iter()
        .map(|browser| {
            config_dir()
                .join(browser)
                .join("NativeMessagingHosts")
                .join(HOST_MANIFEST)
        })
        .collect()
}
/// Firefox per-user host manifests. Firefox 159 reads only ~/.mozilla, even when
/// its profiles live under ~/.config/mozilla; the XDG copy is for when it reads
/// that location too (Mozilla bug 2005167).
pub fn firefox_manifest_paths() -> Vec<PathBuf> {
    vec![
        home()
            .join(".mozilla/native-messaging-hosts")
            .join(HOST_MANIFEST),
        config_dir()
            .join("mozilla/native-messaging-hosts")
            .join(HOST_MANIFEST),
    ]
}
/// The manifests `register_native_hosts` writes: Firefox's always, Chrome's when
/// a Chrome extension ID is given.
pub fn native_manifest_paths(chrome_extension: Option<&str>) -> Vec<PathBuf> {
    let mut paths = if chrome_extension.is_some() {
        chrome_manifest_paths()
    } else {
        Vec::new()
    };
    paths.extend(firefox_manifest_paths());
    paths
}
fn valid_chrome_id(extension: &str) -> Result<()> {
    if extension.len() != 32 || !extension.bytes().all(|c| (b'a'..=b'p').contains(&c)) {
        bail!("Chrome extension ID must contain exactly 32 letters a–p");
    }
    Ok(())
}
fn write_host_manifest(path: &Path, allowed: (&str, String)) -> Result<()> {
    let mut manifest = serde_json::json!({"name":"com.bigman.pdf_scanner","description":"Bigman deterministic local security checks","path":runner::bigman_executable()?,"type":"stdio"});
    manifest[allowed.0] = serde_json::json!([allowed.1]);
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| anyhow::anyhow!("Missing parent"))?,
    )?;
    fs::write(path, serde_json::to_vec_pretty(&manifest)?)?;
    Ok(())
}
/// Lets the browser extension start this binary as its native host: in Firefox,
/// and in Chrome and Chromium too when given the extension's Chrome ID. Each
/// manifest allows only that one extension. Returns the files written.
pub fn register_native_hosts(chrome_extension: Option<&str>) -> Result<Vec<PathBuf>> {
    if let Some(id) = chrome_extension {
        valid_chrome_id(id)?;
    }
    let mut written = Vec::new();
    if let Some(id) = chrome_extension {
        for path in chrome_manifest_paths() {
            write_host_manifest(
                &path,
                ("allowed_origins", format!("chrome-extension://{id}/")),
            )?;
            written.push(path);
        }
    }
    for path in firefox_manifest_paths() {
        write_host_manifest(
            &path,
            ("allowed_extensions", FIREFOX_EXTENSION_ID.to_string()),
        )?;
        written.push(path);
    }
    Ok(written)
}
/// True when the process arguments are a browser starting the native host:
/// Chromium passes the extension's origin, Firefox the host manifest's path and
/// the add-on ID.
pub fn started_as_native_host(args: &[String]) -> bool {
    match args {
        [first, ..] if first.starts_with("chrome-extension://") => true,
        [manifest, id, ..] => manifest.ends_with(HOST_MANIFEST) && id == FIREFOX_EXTENSION_ID,
        _ => false,
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn the_downloads_folder_follows_user_dirs() {
        let home = Path::new("/home/sam");
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Bureau\"\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n";
        assert_eq!(
            user_dir(text, "XDG_DOWNLOAD_DIR", home),
            Some(PathBuf::from("/home/sam/Téléchargements"))
        );
        assert_eq!(
            user_dir("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", "XDG_DOWNLOAD_DIR", home),
            None
        );
        assert_eq!(
            user_dir("XDG_DOWNLOAD_DIR=\"/data/dl\"\n", "XDG_DOWNLOAD_DIR", home),
            Some(PathBuf::from("/data/dl"))
        );
    }

    use super::*;
    #[test]
    fn browsers_starting_the_native_host_are_recognised() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(started_as_native_host(&args(&[
            "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
        ])));
        assert!(started_as_native_host(&args(&[
            "/home/sam/.mozilla/native-messaging-hosts/com.bigman.pdf_scanner.json",
            FIREFOX_EXTENSION_ID
        ])));
        assert!(!started_as_native_host(&args(&[
            "scan",
            FIREFOX_EXTENSION_ID
        ])));
        assert!(!started_as_native_host(&args(&[
            "/home/sam/.mozilla/native-messaging-hosts/com.bigman.pdf_scanner.json",
            "other@example.org"
        ])));
        assert!(!started_as_native_host(&args(&[])));
        assert!(!started_as_native_host(&args(&[
            "inspect",
            "https://example.org"
        ])));
    }
    #[test]
    fn firefox_is_always_registered_and_chrome_only_with_an_id() {
        assert!(native_manifest_paths(None)
            .iter()
            .all(|p| p.to_string_lossy().contains("mozilla")));
        assert_eq!(native_manifest_paths(Some("x")).len(), 4);
        assert!(register_native_hosts(Some("not-an-id")).is_err());
    }
    #[test]
    fn who_starts_a_unit_is_read_as_the_user_manager_reads_it() {
        let d = tempfile::tempdir().unwrap();
        let (own, global, packaged) = (
            d.path().join("own"),
            d.path().join("etc"),
            d.path().join("usr"),
        );
        for dir in [&own, &global, &packaged] {
            fs::create_dir_all(dir.join("default.target.wants")).unwrap();
            fs::create_dir_all(dir.join("timers.target.wants")).unwrap();
        }
        let link = |dir: &Path, unit: &str| {
            std::os::unix::fs::symlink(packaged.join(unit), dir.join(wants(unit)).join(unit))
                .unwrap()
        };
        let by = |unit| started_by_in(&own, &global, &packaged, unit);
        assert_eq!(by(DAEMON_UNIT), StartedBy::Off, "no unit at all");
        link(&global, DAEMON_UNIT);
        assert_eq!(
            by(DAEMON_UNIT),
            StartedBy::Off,
            "a link to a unit that is not installed"
        );
        for unit in [DAEMON_UNIT, UPDATE_UNIT, TIMER_UNIT] {
            fs::write(packaged.join(unit), "").unwrap();
        }
        assert!(packaged_in(&packaged) && !own_units_in(&own));
        assert_eq!(by(DAEMON_UNIT), StartedBy::Everyone);
        assert_eq!(by(TIMER_UNIT), StartedBy::Off);
        link(&own, DAEMON_UNIT);
        link(&own, TIMER_UNIT);
        assert_eq!(
            by(DAEMON_UNIT),
            StartedBy::Everyone,
            "the administrator's link wins"
        );
        assert_eq!(by(TIMER_UNIT), StartedBy::You);
        // Your own unit of the same name replaces the packaged one, still started.
        fs::write(own.join(DAEMON_UNIT), "").unwrap();
        assert!(own_units_in(&own));
        assert_eq!(by(DAEMON_UNIT), StartedBy::Everyone);
        // A mask, yours or the administrator's, stops it.
        fs::remove_file(own.join(DAEMON_UNIT)).unwrap();
        std::os::unix::fs::symlink("/dev/null", own.join(DAEMON_UNIT)).unwrap();
        assert_eq!(by(DAEMON_UNIT), StartedBy::Off);
        assert!(!own_units_in(&own), "a mask is not a unit of your own");
        std::os::unix::fs::symlink("/dev/null", global.join(TIMER_UNIT)).unwrap();
        assert_eq!(by(TIMER_UNIT), StartedBy::Off);
        // The timer needs its service.
        fs::remove_file(global.join(TIMER_UNIT)).unwrap();
        fs::remove_file(packaged.join(UPDATE_UNIT)).unwrap();
        assert_eq!(by(TIMER_UNIT), StartedBy::Off);
    }

    #[test]
    fn setups_own_units_skip_a_missing_program_and_leave_pkexec_usable() {
        let programs = (
            PathBuf::from("/opt/b 1/bigman"),
            PathBuf::from("/opt/b 1/bigmand"),
        );
        let state = Path::new("/home/sam/.local/share/bigman");
        let plan = units_for(&programs, state).unwrap();
        let daemon = &plan.iter().find(|(n, _)| n == DAEMON_UNIT).unwrap().1;
        assert!(
            daemon.contains("\nConditionFileIsExecutable=/opt/b 1/bigmand\n")
                && daemon.contains(
                    "\nExecStart=\"/opt/b 1/bigmand\" --state \"/home/sam/.local/share/bigman\"\n"
                ),
            "{daemon}"
        );
        assert!(
            !daemon.contains("NoNewPrivileges"),
            "pkexec refuses to run under it"
        );
        // What earlier versions wrote is still Bigman's own, and so is today's.
        let earlier = earlier_units_for(&programs, state).unwrap();
        for (name, contents) in earlier.iter().chain(&plan) {
            assert!(
                written_by_setup_for(&programs, state, name, contents.as_bytes()).unwrap(),
                "{name}"
            );
        }
        let other = b"[Service]\nExecStart=/bin/true\n";
        assert!(!written_by_setup_for(&programs, state, DAEMON_UNIT, other).unwrap());
        assert_eq!(condition_path("/a/50%/b").unwrap(), "/a/50%%/b");
        assert!(condition_path("relative").is_err() && condition_path("/a\nb").is_err());
    }

    #[test]
    fn service_argument_escaping() {
        assert_eq!(quote("/home/a%/my tool").unwrap(), "\"/home/a%%/my tool\"");
        assert!(quote("bad\nExecStart=x").is_err());
    }
}
