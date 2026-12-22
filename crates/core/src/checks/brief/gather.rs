//! Reads a server for `assess`: files under /etc and /proc, and at most a few
//! commands, each through the bounded runner with a time limit. No connection
//! to another computer, no walk of the disk, no program's environment. The
//! command line is read only of programs named like a tunnel or remote-control
//! tool, to find what they publish, and none of it is kept or printed.
use super::{
    Accepted, Account, Container, Facts, Group, Key, Listener, Logins, Process, State, Updates,
    Watched,
};
use crate::{
    checks::{exposure, hardening::gather::parse_accepted, running::temp_path, ssh},
    model::{now, SkipReason, Skipped},
    platform::{
        linux::{journal_readable, parse_proc_net},
        packagedb, FileState, Protocol,
    },
    runner::{self, Cancel},
    store::{digest, read_file},
};
use anyhow::{bail, Result};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

/// All commands of one run together get this long.
const TOTAL: Duration = Duration::from_secs(45);
const MAX_FILES: usize = 5_000;
/// Files up to this size are hashed; a larger program is told by its size,
/// inode and times.
const HASHED: u64 = 1024 * 1024;
const MAX_KEYS: u64 = 1024 * 1024;

/// The machine being read: the real one, or a folder made to look like one.
pub struct Machine<'a> {
    root: PathBuf,
    uid: u32,
    stop: &'a Cancel,
    until: Instant,
}

impl<'a> Machine<'a> {
    pub fn new(root: PathBuf, stop: &'a Cancel) -> Self {
        Machine {
            root,
            uid: unsafe { libc::geteuid() },
            stop,
            until: Instant::now() + TOTAL,
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// The path as the machine itself has it.
    fn shown(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(rel) => format!("/{}", rel.to_string_lossy()),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    fn text(&self, path: &str) -> String {
        fs::read(self.at(path))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    fn run(&self, program: &str, args: &[&str], seconds: u64) -> Result<runner::Output> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.as_secs() == 0 {
            bail!("the time limit for one brief was reached");
        }
        let mut cmd = Command::new(program);
        cmd.args(args);
        // A client pointed at another host would make a network connection.
        for var in ["DOCKER_HOST", "DOCKER_CONTEXT", "CONTAINER_HOST"] {
            cmd.env_remove(var);
        }
        let out = runner::run(&mut cmd, seconds.min(left.as_secs()), self.stop)?;
        if out.interrupted {
            bail!("{program} did not finish in time");
        }
        Ok(out)
    }
}

fn gap(facts: &mut Facts, what: &str, why: SkipReason, detail: impl ToString) {
    facts.gaps.push(Skipped {
        what: what.into(),
        why,
        detail: detail.to_string(),
    });
}

fn denied(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::PermissionDenied
}

/// Reads everything a brief compares.
pub fn gather(m: &Machine, state: Option<&State>) -> Facts {
    let mut f = Facts {
        now: now(),
        hostname: m.text("/proc/sys/kernel/hostname").trim().to_string(),
        ..Default::default()
    };
    accounts(m, &mut f);
    keys(m, &mut f);
    let before = installing(m);
    files(m, &mut f);
    let running = processes(m, &mut f);
    containers(m, &running, &mut f);
    logins(m, state, &mut f);
    updates(m, state, &mut f);
    if let Some(state) = state {
        explain(m, state, &mut f);
    }
    f.installing = before || installing(m);
    own_packages(m, &mut f);
    f.limits.extend([
        "whether files that packages installed were modified (no dpkg --verify)".to_string(),
        "per-user startup files, shell profiles and at jobs".into(),
        "what programs inside containers do, and web traffic".into(),
    ]);
    f
}

// --- Accounts and keys --------------------------------------------------------------------

struct Passwd {
    account: Account,
    home: String,
}

fn parse_passwd(text: &str) -> Vec<Passwd> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            let [name, _, uid, _, _, home, shell] = f[..] else {
                return None;
            };
            let program = shell.rsplit('/').next().unwrap_or_default();
            Some(Passwd {
                account: Account {
                    name: name.into(),
                    uid: uid.parse().ok()?,
                    // An empty shell field means /bin/sh.
                    login: !["nologin", "false", "sync", "halt", "shutdown"].contains(&program),
                },
                home: home.into(),
            })
        })
        .collect()
}

fn accounts(m: &Machine, f: &mut Facts) {
    let text = m.text("/etc/passwd");
    f.accounts = parse_passwd(&text).into_iter().map(|p| p.account).collect();
    if f.accounts.is_empty() {
        f.unread.insert("account:".into());
        gap(
            f,
            "Accounts",
            SkipReason::Unreadable,
            "/etc/passwd could not be read",
        );
    }
}

/// The values of a setting in sshd's configuration, drop-ins first, as sshd
/// takes the first one it reads. Match blocks are read like the rest: for
/// finding key files, a file only some accounts use counts too.
fn sshd_setting(m: &Machine, name: &str) -> Vec<Vec<String>> {
    let mut texts = vec![];
    let mut drop_ins: Vec<PathBuf> = fs::read_dir(m.at("/etc/ssh/sshd_config.d"))
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    drop_ins.sort();
    for p in drop_ins {
        if p.extension().is_some_and(|e| e == "conf") {
            texts.push(read_file(&p, HASHED).unwrap_or_default());
        }
    }
    texts.push(m.text("/etc/ssh/sshd_config").into_bytes());
    texts
        .iter()
        .flat_map(|t| {
            String::from_utf8_lossy(t)
                .lines()
                .filter_map(|l| {
                    let mut words = l
                        .trim()
                        .split(|c: char| c.is_whitespace() || c == '=')
                        .filter(|w| !w.is_empty())
                        .map(|w| w.trim_matches('"').to_string());
                    let key = words.next()?;
                    key.eq_ignore_ascii_case(name).then(|| words.collect())
                })
                .collect::<Vec<Vec<String>>>()
        })
        .collect()
}

fn keys(m: &Machine, f: &mut Facts) {
    let mut patterns: Vec<String> = sshd_setting(m, "AuthorizedKeysFile")
        .into_iter()
        .flatten()
        .filter(|p| p != "none")
        .collect();
    patterns.extend([".ssh/authorized_keys", ".ssh/authorized_keys2"].map(String::from));
    if sshd_setting(m, "AuthorizedKeysCommand")
        .iter()
        .any(|v| v.first().is_some_and(|c| c != "none"))
    {
        f.limits
            .push("SSH keys that sshd's AuthorizedKeysCommand supplies".into());
    }
    let mut passwd = parse_passwd(&m.text("/etc/passwd"));
    // A folder shared by several accounts is listed under one that can log in.
    passwd.sort_by_key(|p| (!p.account.login, p.account.uid));
    let mut seen = BTreeSet::new();
    let mut unreadable = 0;
    for p in &passwd {
        for pattern in &patterns {
            let expanded = pattern
                .replace("%%", "\0")
                .replace("%h", &p.home)
                .replace("%u", &p.account.name)
                .replace("%U", &p.account.uid.to_string())
                .replace('\0', "%");
            let path = if expanded.starts_with('/') {
                expanded
            } else {
                format!("{}/{expanded}", p.home.trim_end_matches('/'))
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            // sshd follows a link here, so the keys behind it count.
            let real = match fs::canonicalize(m.at(&path)) {
                Ok(real) => real,
                Err(e) if denied(&e) => {
                    f.unread.insert(format!("key:{path}:"));
                    unreadable += 1;
                    continue;
                }
                Err(_) => continue,
            };
            let text = match read_file(&real, MAX_KEYS) {
                Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                Err(_) => {
                    f.unread.insert(format!("key:{path}:"));
                    unreadable += 1;
                    continue;
                }
            };
            for k in ssh::parse_authorized_keys(&text) {
                f.keys.push(Key {
                    account: p.account.name.clone(),
                    file: path.clone(),
                    kind: k.kind,
                    fingerprint: k.fingerprint,
                    comment: k.comment,
                    options: (!k.options.is_empty()).then(|| digest(k.options.as_bytes())),
                });
            }
        }
    }
    if unreadable > 0 {
        let why = if m.uid == 0 {
            SkipReason::Unreadable
        } else {
            SkipReason::PermissionDenied
        };
        gap(
            f,
            "SSH keys",
            why,
            format!("{unreadable} key files of other accounts could not be read"),
        );
    }
}

// --- Files --------------------------------------------------------------------------------

/// What is watched: path, group, how deep.
const WATCHED: &[(&str, Group, usize)] = &[
    ("/etc/sudoers", Group::Sudo, 0),
    ("/etc/sudoers.d", Group::Sudo, 2),
    ("/etc/pam.d", Group::Pam, 1),
    ("/etc/ssh/sshd_config", Group::Sshd, 0),
    ("/etc/ssh/sshd_config.d", Group::Sshd, 1),
    ("/etc/ssh/sshrc", Group::Sshd, 0),
    ("/etc/systemd/system", Group::Units, 3),
    ("/usr/local/lib/systemd/system", Group::Units, 3),
    ("/usr/lib/systemd/system", Group::PackagedUnits, 2),
    ("/etc/crontab", Group::Cron, 0),
    ("/etc/anacrontab", Group::Cron, 0),
    ("/etc/cron.d", Group::Cron, 1),
    ("/etc/cron.hourly", Group::Cron, 1),
    ("/etc/cron.daily", Group::Cron, 1),
    ("/etc/cron.weekly", Group::Cron, 1),
    ("/etc/cron.monthly", Group::Cron, 1),
    ("/var/spool/cron", Group::Cron, 2),
    ("/etc/rc.local", Group::Boot, 0),
    ("/etc/init.d", Group::Boot, 1),
    ("/etc/profile.d", Group::Boot, 1),
    ("/etc/update-motd.d", Group::Boot, 1),
    ("/usr/local/bin", Group::Local, 2),
    ("/usr/local/sbin", Group::Local, 2),
];

fn watched(path: &Path, shown: String, group: Group) -> io::Result<Watched> {
    let meta = fs::symlink_metadata(path)?;
    if group == Group::PackagedUnits {
        return Ok(Watched {
            path: shown,
            group,
            digest: "present".into(),
            about: "in the folder packages install unit files into".into(),
            ..Default::default()
        });
    }
    if meta.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        let resolved = Path::new(&shown)
            .parent()
            .unwrap_or(Path::new("/"))
            .join(&target);
        return Ok(Watched {
            path: shown,
            group,
            digest: digest(format!("link\0{}", target.display()).as_bytes())[..16].into(),
            about: "a link".into(),
            link: Some(normal(&resolved).to_string_lossy().into_owned()),
            ..Default::default()
        });
    }
    let content = if meta.len() <= HASHED {
        match read_file(path, HASHED) {
            Ok(bytes) => digest(&bytes),
            Err(e) => {
                return Err(e
                    .downcast::<io::Error>()
                    .unwrap_or_else(|e| io::Error::other(e.to_string())))
            }
        }
    } else {
        format!(
            "{} {} {}.{}",
            meta.len(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        )
    };
    let mode = meta.permissions().mode() & 0o7777;
    Ok(Watched {
        path: shown,
        group,
        digest: digest(format!("{content}\0{mode:o}\0{}\0{}", meta.uid(), meta.gid()).as_bytes())
            [..16]
            .into(),
        about: format!(
            "mode {mode:04o}, owner uid {}, {} bytes",
            meta.uid(),
            meta.len()
        ),
        ..Default::default()
    })
}

/// A path without "." and "..", by its text alone.
fn normal(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

fn files(m: &Machine, f: &mut Facts) {
    let mut denied_paths: Vec<String> = vec![];
    'all: for (root, group, depth) in WATCHED {
        let start = m.at(root);
        if fs::symlink_metadata(&start).is_err() {
            continue;
        }
        for e in walkdir::WalkDir::new(&start)
            .follow_links(false)
            .max_depth(*depth)
        {
            let result = match e {
                Ok(e) if e.file_type().is_dir() => continue,
                Ok(e) => {
                    // Written by cron itself at every run of an at job.
                    if e.path().components().any(|c| {
                        ["atjobs", "atspool"].contains(&c.as_os_str().to_str().unwrap_or(""))
                    }) {
                        continue;
                    }
                    watched(e.path(), m.shown(e.path()), *group)
                        .map_err(|err| (m.shown(e.path()), err))
                }
                Err(e) => {
                    let path = e.path().map(|p| m.shown(p)).unwrap_or(root.to_string());
                    let err = e
                        .into_io_error()
                        .unwrap_or_else(|| io::Error::other("not readable"));
                    Err((path, err))
                }
            };
            match result {
                Ok(w) => f.files.push(w),
                // Gone between the listing and the read.
                Err((_, e)) if e.kind() == io::ErrorKind::NotFound => {}
                Err((path, _)) => {
                    let probe = Watched {
                        path: path.clone(),
                        group: *group,
                        ..Default::default()
                    };
                    f.unread.insert(super::file_id(&probe));
                    denied_paths.push(path);
                }
            }
            if f.files.len() >= MAX_FILES {
                gap(
                    f,
                    "Startup files",
                    SkipReason::LimitReached,
                    format!("more than {MAX_FILES} files; the rest were not read"),
                );
                f.unread
                    .extend(["startup:", "local:", "login-file:"].map(String::from));
                break 'all;
            }
        }
    }
    match fs::read(m.at("/etc/ld.so.preload")) {
        Ok(bytes) => f.preload = String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => {
            f.unread.insert("preload:".into());
            denied_paths.push("/etc/ld.so.preload".into());
        }
    }
    if !denied_paths.is_empty() {
        let n = denied_paths.len();
        denied_paths.truncate(3);
        let why = if m.uid == 0 {
            SkipReason::Unreadable
        } else {
            SkipReason::PermissionDenied
        };
        gap(
            f,
            "Sudo, scheduled job and startup files",
            why,
            format!("{n} could not be read, such as {}", denied_paths.join(", ")),
        );
    }
}

/// Units snapd writes at every refresh of a snap. Judged by what they can do,
/// not by their name: a mount of a snap's own image, or `snap run`.
fn snapd_unit(path: &str, text: &str) -> bool {
    let Some(name) = path.strip_prefix("/etc/systemd/system/") else {
        return false;
    };
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    // The last of several values counts, so every one has to be snapd's.
    let every = |key: &str, value: &str| {
        let mut set = lines.iter().filter_map(|l| l.strip_prefix(key)).peekable();
        set.peek().is_some() && set.all(|v| v.starts_with(value) && !v.contains(".."))
    };
    let runs = |l: &&&str| l.starts_with("Exec") || l.starts_with("Environment");
    if name.starts_with("snap-") && name.ends_with(".mount") {
        return !lines.iter().any(|l| l.starts_with("Exec"))
            && every("What=", "/var/lib/snapd/snaps/")
            && every("Where=", "/snap/");
    }
    name.starts_with("snap.")
        && lines.iter().filter(runs).all(|l| {
            ["ExecStart=", "ExecStop=", "ExecReload=", "ExecStopPost="]
                .iter()
                .any(|k| {
                    l.strip_prefix(k)
                        .is_some_and(|c| c.starts_with("/usr/bin/snap run "))
                })
                || l.starts_with("EnvironmentFile=-/etc/environment")
        })
}

/// Whether apt or dpkg is at work: one of them holds a lock on these files,
/// which only root can open. This only asks, and takes no lock.
fn installing(m: &Machine) -> bool {
    ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock"]
        .iter()
        .any(|path| {
            let Ok(file) = fs::File::open(m.at(path)) else {
                return false;
            };
            let mut lock: libc::flock = unsafe { std::mem::zeroed() };
            lock.l_type = libc::F_RDLCK as libc::c_short;
            lock.l_whence = libc::SEEK_SET as libc::c_short;
            let asked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) };
            asked == 0 && lock.l_type != libc::F_UNLCK as libc::c_short
        })
}

/// Says which new or changed files an installed package accounts for: a file
/// that is what the package put there, or a link that only turns on a unit a
/// package installed.
fn explain(m: &Machine, state: &State, f: &mut Facts) {
    let mut files = std::mem::take(&mut f.files);
    let mut compare = vec![];
    let mut owned = vec![];
    for w in state.unexplained(&mut files) {
        if ["snap-", "snap."]
            .iter()
            .any(|p| w.path.contains(&format!("/{p}")))
        {
            let unit = w.link.clone().unwrap_or_else(|| w.path.clone());
            if snapd_unit(&unit, &m.text(&unit)) {
                w.explained = Some("written by snapd".into());
                continue;
            }
        }
        match (&w.link, w.group) {
            (Some(target), _) => owned.push(PathBuf::from(target)),
            (_, Group::PackagedUnits) => owned.push(PathBuf::from(&w.path)),
            _ => compare.push(PathBuf::from(&w.path)),
        }
    }
    let answers = packagedb::owners(&owned, m.stop)
        .and_then(|o| Ok((o, packagedb::matches_package(&compare, m.stop)?)));
    match answers {
        Ok((owners, same)) => {
            let owners = owners.unwrap_or_default();
            let same = same.unwrap_or_default();
            for w in state.unexplained(&mut files) {
                if w.explained.is_some() {
                    continue;
                }
                let by_name = match (&w.link, w.group) {
                    // Only where links turn units on. A link in /etc/pam.d or
                    // /usr/local/bin to a packaged file is a choice someone made.
                    (Some(target), Group::Units) => Some(target.as_str()),
                    (_, Group::PackagedUnits) => Some(w.path.as_str()),
                    _ => None,
                };
                w.explained = match by_name {
                    Some(path) => owners
                        .get(Path::new(path))
                        .map(|p| format!("from the package {p}")),
                    None => same
                        .get(Path::new(&w.path))
                        .filter(|a| a.state == FileState::Verified)
                        .and_then(|a| a.package.as_ref())
                        .map(|p| format!("as the package {p} installs it")),
                };
            }
        }
        Err(e) => gap(
            f,
            "Which package changed files belong to",
            SkipReason::Failed,
            format!("{e:#}"),
        ),
    }
    f.files = files;
}

// --- Processes and ports -------------------------------------------------------------------

/// What else running programs say about the machine.
#[derive(Default)]
struct Running {
    dockerd: bool,
    conmon: bool,
    containerd_shim: bool,
}

fn processes(m: &Machine, f: &mut Facts) -> Running {
    let mut running = Running::default();
    let mut listening: BTreeMap<u64, Listener> = BTreeMap::new();
    let first_ephemeral = m
        .text("/proc/sys/net/ipv4/ip_local_port_range")
        .split_whitespace()
        .next()
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(32_768);
    let mut tables = 0;
    for (file, protocol, name) in [
        ("tcp", Protocol::Tcp, "tcp"),
        ("tcp6", Protocol::Tcp, "tcp"),
        ("udp", Protocol::Udp, "udp"),
        ("udp6", Protocol::Udp, "udp"),
    ] {
        let Ok(text) = fs::read_to_string(m.at(&format!("/proc/net/{file}"))) else {
            continue;
        };
        tables += 1;
        for (s, inode) in parse_proc_net(&text, protocol) {
            if s.listening() || (protocol == Protocol::Udp && s.remote.is_none()) {
                listening.insert(
                    inode,
                    Listener {
                        protocol: name.into(),
                        address: s.local.ip().to_string(),
                        port: s.local.port(),
                        ephemeral: s.local.port() >= first_ephemeral,
                        ..Default::default()
                    },
                );
            }
        }
    }
    if tables == 0 {
        f.unread.insert("port:".into());
        gap(
            f,
            "Listening ports",
            SkipReason::Unreadable,
            "/proc/net could not be read",
        );
    }

    let mut pids: Vec<u32> = fs::read_dir(m.at("/proc"))
        .map(|d| {
            d.flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    // A parent before its children, which inherit its sockets, and the
    // service manager, which holds sockets for others, last.
    pids.sort_by_key(|p| (*p == 1, *p));
    let own_namespace = fs::read_link(m.at("/proc/self/ns/pid")).ok();
    let mut unreadable = 0;
    let mut tools = vec![];
    let mut unowned: BTreeSet<u64> = listening.keys().copied().collect();
    for pid in pids {
        if m.stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let dir = m.at(&format!("/proc/{pid}"));
        let Ok(meta) = fs::metadata(&dir) else {
            continue;
        };
        let name = fs::read(dir.join("comm"))
            .map(|c| String::from_utf8_lossy(&c).trim().to_string())
            .unwrap_or_default();
        running.dockerd |= name == "dockerd";
        running.conmon |= name == "conmon";
        running.containerd_shim |= name.starts_with("containerd-shim");
        let exe = match fs::read_link(dir.join("exe")) {
            Ok(exe) => exe.to_string_lossy().into_owned(),
            Err(e) if denied(&e) => {
                unreadable += 1;
                continue;
            }
            Err(_) => continue, // A kernel thread, or it ended.
        };
        if !unowned.is_empty() {
            for inode in sockets(&dir) {
                if unowned.remove(&inode) {
                    if let Some(l) = listening.get_mut(&inode) {
                        l.activated = pid == 1 && exe.ends_with("/systemd");
                        l.program = Some(exe.clone());
                    }
                }
            }
        }
        if pid == std::process::id() {
            continue; // This program, wherever it was put.
        }
        if exposure::named_like_one(&name, Some(&exe)) {
            tools.push(exposure::gather::program(&m.root, pid, &name, Some(&exe)));
        }
        let deleted = exe.strip_suffix(" (deleted)");
        let path = deleted.unwrap_or(&exe);
        if deleted.is_some() || path.starts_with("/memfd:") || temp_path(path) {
            // Where the process itself sees the file: a container and a service
            // with a private /tmp have folders of their own.
            let inside = dir.join("root").join(path.trim_start_matches('/'));
            f.processes.push(Process {
                pid,
                uid: meta.uid(),
                name,
                replaced: deleted.is_some()
                    && (inside.is_file() || (m.at(path).is_file() && !dir.join("root").exists())),
                package: None,
                container: match (&own_namespace, fs::read_link(dir.join("ns/pid"))) {
                    (Some(own), Ok(its)) => *own != its,
                    _ => false,
                },
                exe,
            });
        }
    }
    f.outside = exposure::gather::gather(&m.root, &tools, &|program, args| {
        m.run(program, args, 5)
            .ok()
            .filter(runner::Output::ok)
            .map(|o| o.stdout)
    });
    for o in f.outside.iter().filter(|o| o.unread.is_some()) {
        // What it published at the last run is not gone.
        f.unread.insert(format!("tunnel:{}:", o.tool));
    }
    if unreadable > 0 {
        gap(
            f,
            "Programs of other accounts",
            SkipReason::PermissionDenied,
            format!("where {unreadable} running programs were started from could not be read"),
        );
    }
    f.listeners = listening.into_values().collect();
    // The same port on IPv4 and IPv6 is listed once: the one whose program is
    // known comes first.
    f.listeners
        .sort_by_key(|l| (l.program.is_none(), l.activated, l.port, l.address.clone()));
    running
}

fn sockets(dir: &Path) -> Vec<u64> {
    let Ok(fds) = fs::read_dir(dir.join("fd")) else {
        return vec![];
    };
    fds.flatten()
        .filter_map(|fd| {
            fs::read_link(fd.path())
                .ok()?
                .to_str()?
                .strip_prefix("socket:[")?
                .strip_suffix(']')?
                .parse()
                .ok()
        })
        .collect()
}

/// The package behind each program whose file was replaced while it runs: an
/// upgrade, when one owns it.
fn own_packages(m: &Machine, f: &mut Facts) {
    let paths: Vec<PathBuf> = f
        .processes
        .iter()
        .filter(|p| p.replaced && !p.container)
        .filter_map(|p| p.exe.strip_suffix(" (deleted)").map(PathBuf::from))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if paths.is_empty() {
        return;
    }
    match packagedb::owners(&paths, m.stop) {
        Ok(owners) => {
            let owners = owners.unwrap_or_default();
            for p in &mut f.processes {
                if let Some(path) = p.exe.strip_suffix(" (deleted)") {
                    p.package = owners.get(Path::new(path)).cloned();
                }
            }
        }
        Err(e) => {
            // Not judged without an answer.
            f.processes.retain(|p| !p.replaced || p.container);
            gap(
                f,
                "Programs replaced on disk while they run",
                SkipReason::Failed,
                format!("{e:#}"),
            );
        }
    }
}

// --- Containers ---------------------------------------------------------------------------

/// The only fields asked for. Never `.Config.Env`, labels or the command line:
/// they hold secrets.
const INSPECT: &str = r#"{"name":{{json .Name}},"image":{{json .Config.Image}},"privileged":{{json .HostConfig.Privileged}},"network":{{json .HostConfig.NetworkMode}},"pid":{{json .HostConfig.PidMode}},"user":{{json .Config.User}},"capabilities":{{json .HostConfig.CapAdd}},"mounts":{{json .Mounts}},"devices":{{json .HostConfig.Devices}}}"#;

#[derive(Deserialize)]
struct Inspected {
    name: String,
    image: String,
    #[serde(default)]
    privileged: bool,
    #[serde(default)]
    network: Option<String>,
    #[serde(default)]
    pid: Option<String>,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    capabilities: Option<Vec<String>>,
    #[serde(default)]
    mounts: Option<Vec<Mount>>,
    #[serde(default)]
    devices: Option<Vec<Device>>,
}

#[derive(Deserialize)]
struct Mount {
    #[serde(rename = "Type", default)]
    kind: String,
    #[serde(rename = "Source", default)]
    source: String,
    #[serde(rename = "RW", default)]
    writable: bool,
}

#[derive(Deserialize)]
struct Device {
    #[serde(rename = "PathOnHost", default)]
    path: String,
}

/// One JSON object a line, as `INSPECT` asks for them.
pub fn parse_inspect(text: &str) -> Result<Vec<Container>> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let c: Inspected = serde_json::from_str(line)?;
            Ok(Container {
                name: c.name.trim_start_matches('/').into(),
                image: c.image,
                privileged: c.privileged,
                network: c.network.unwrap_or_default(),
                pid: c.pid.unwrap_or_default(),
                user: c.user.unwrap_or_default(),
                capabilities: c.capabilities.unwrap_or_default(),
                mounts: c
                    .mounts
                    .unwrap_or_default()
                    .into_iter()
                    // A volume the engine manages lives under its own folder.
                    .filter(|m| m.kind != "volume")
                    .map(|m| (m.source, m.writable))
                    .collect(),
                devices: c
                    .devices
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| d.path)
                    .collect(),
            })
        })
        .collect()
}

fn list_containers(m: &Machine, program: &str, host: &[&str]) -> Result<Vec<Container>> {
    let mut args = host.to_vec();
    args.extend(["ps", "--quiet", "--no-trunc"]);
    let out = m.run(program, &args, 10)?;
    if !out.ok() {
        bail!("{program} ps failed: {}", out.stderr.trim());
    }
    let ids: Vec<&str> = out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    let mut found = vec![];
    for chunk in ids.chunks(50) {
        let mut args = host.to_vec();
        args.extend(["inspect", "--type", "container", "--format", INSPECT]);
        args.extend(chunk);
        let out = m.run(program, &args, 10)?;
        found.extend(parse_inspect(&out.stdout)?);
        // A container that ended between the two calls is an error message for
        // that one; the others are still printed.
        if !out.ok() && out.stdout.trim().is_empty() && chunk.len() > 1 {
            bail!("{program} inspect failed: {}", out.stderr.trim());
        }
    }
    Ok(found)
}

fn containers(m: &Machine, running: &Running, f: &mut Facts) {
    let failed = |f: &mut Facts, why: SkipReason, detail: String| {
        f.unread.extend(["image:", "container:"].map(String::from));
        gap(f, "Containers", why, detail);
    };
    if running.dockerd {
        // Asked only when the daemon runs: its socket would start it.
        if !runner::available("docker") {
            failed(
                f,
                SkipReason::ToolMissing,
                "dockerd runs, and the docker command is not installed".into(),
            );
        } else {
            match list_containers(m, "docker", &["--host", "unix:///run/docker.sock"]) {
                Ok(list) => f.containers.extend(list),
                Err(e) if m.uid != 0 => failed(f, SkipReason::PermissionDenied, format!("{e:#}")),
                Err(e) => failed(f, SkipReason::Failed, format!("{e:#}")),
            }
        }
    } else if running.containerd_shim {
        failed(
            f,
            SkipReason::NotApplicable,
            "containers run under containerd without Docker, which brief cannot list".into(),
        );
    }
    if running.conmon {
        if m.uid != 0 {
            // Asking podman as an ordinary user starts a process that stays.
            failed(
                f,
                SkipReason::PermissionDenied,
                "podman containers are listed only as root".into(),
            );
        } else if runner::available("podman") {
            match list_containers(m, "podman", &[]) {
                Ok(list) => f.containers.extend(list),
                Err(e) => failed(f, SkipReason::Failed, format!("{e:#}")),
            }
            f.limits
                .push("podman containers that ordinary accounts run".into());
        } else {
            failed(
                f,
                SkipReason::ToolMissing,
                "podman containers run, and the podman command is not installed".into(),
            );
        }
    }
}

// --- Logins -------------------------------------------------------------------------------

/// The address and port at the end of one of sshd's lines, which name one
/// connection: "… from 203.0.113.7 port 50122 ssh2", "… by invalid user x
/// 203.0.113.7 port 50122 [preauth]". Read from the end, because the account
/// name before it is whatever the other side sent.
fn connection(line: &str) -> Option<(String, String)> {
    let (before, after) = line.rsplit_once(" port ")?;
    let ip = before.rsplit(' ').next()?;
    let port = after.split_whitespace().next()?;
    ip.parse::<std::net::IpAddr>().ok()?;
    Some((ip.into(), port.into()))
}

/// Accepted logins, and how many other connections tried an account.
pub fn parse_sshd(text: &str) -> (Vec<Accepted>, u32) {
    let mut accepted = vec![];
    let mut inside = BTreeSet::new();
    let mut tried = BTreeSet::new();
    for line in text.lines() {
        if let Some((account, from)) = parse_accepted(line) {
            let method = line.split(' ').nth(1).unwrap_or_default();
            accepted.push(Accepted {
                account,
                method: method.into(),
                from,
            });
            inside.extend(connection(line));
        } else if [
            "Failed ",
            "Invalid user ",
            "Connection closed by ",
            "Connection reset by ",
            "Disconnected from ",
        ]
        .iter()
        .any(|p| line.starts_with(p))
            && (!line.starts_with(['C', 'D'])
                || line.contains(" authenticating user ")
                || line.contains(" invalid user "))
        {
            tried.extend(connection(line));
        }
    }
    let failed = tried.difference(&inside).count() as u32;
    (accepted, failed)
}

fn logins(m: &Machine, state: Option<&State>, f: &mut Facts) {
    let unread = |f: &mut Facts, why, detail: String| {
        f.unread.insert("login:".into());
        gap(f, "SSH logins", why, detail);
    };
    if !runner::available("journalctl") {
        return unread(
            f,
            SkipReason::ToolMissing,
            "there is no journalctl here".into(),
        );
    }
    if m.uid != 0 && !journal_readable() {
        return unread(
            f,
            SkipReason::PermissionDenied,
            "the system journal is readable to root and the adm and systemd-journal groups".into(),
        );
    }
    let from = State::logins_from(state, f.now);
    // The second it is now belongs to this run: the login that started it over
    // SSH is often in it, and after a first run would come up as a new one.
    // Waiting for its end means no later login falls between two runs.
    let to = f.now + 1;
    let end = std::time::UNIX_EPOCH + Duration::from_secs(to);
    if let Ok(left) = end.duration_since(std::time::SystemTime::now()) {
        std::thread::sleep(left.min(Duration::from_secs(1)));
    }
    let (since, until) = (format!("--since=@{from}"), format!("--until=@{to}"));
    // Two reads, so a flood of failures cannot push an accepted login out of
    // the bounded output. Only what sshd logged as root counts: any account
    // can write to the journal, and name its program sshd.
    let read = |pattern: &str| {
        m.run(
            "journalctl",
            &[
                "--no-pager",
                "--quiet",
                "--output=cat",
                &since,
                &until,
                "--grep",
                pattern,
                "--case-sensitive=yes",
                "_UID=0",
                "_COMM=sshd",
                "_COMM=sshd-session",
            ],
            15,
        )
    };
    let accepted = read("^Accepted ");
    let failed = read("^(Failed |Invalid user |Connection (closed|reset) by (authenticating|invalid) |Disconnected from (authenticating|invalid) )");
    match (accepted, failed) {
        (Ok(a), Ok(b)) => {
            // No match is exit status 1 with nothing said.
            for out in [&a, &b] {
                if out.code != Some(0) && !out.stderr.trim().is_empty() {
                    return unread(
                        f,
                        SkipReason::Failed,
                        format!("journalctl failed: {}", out.stderr.trim()),
                    );
                }
            }
            if a.truncated {
                gap(
                    f,
                    "SSH logins",
                    SkipReason::LimitReached,
                    "more accepted logins than are read in one run",
                );
            }
            let (accepted, failed) = parse_sshd(&format!("{}\n{}", a.stdout, b.stdout));
            f.logins = Some(Logins {
                from,
                to,
                accepted,
                failed,
                at_least: b.truncated,
            });
        }
        (Err(e), _) | (_, Err(e)) => unread(f, SkipReason::Failed, format!("{e:#}")),
    }
}

// --- Updates ------------------------------------------------------------------------------

/// `apt-get --simulate upgrade`: "Inst NAME [OLD] (NEW Ubuntu:24.04/noble-security [amd64])".
/// Returns how many updates are pending and which are security updates.
pub fn parse_apt_simulation(text: &str) -> (u32, Vec<String>) {
    let mut pending = 0;
    let mut security = vec![];
    for line in text.lines().filter_map(|l| l.strip_prefix("Inst ")) {
        let (package, origins) = line.split_once('(').unwrap_or((line, ""));
        // A package that is only being added has no old version.
        if !package.contains(" [") {
            continue;
        }
        pending += 1;
        if origins.contains("-security") || origins.contains("Debian-Security") {
            security.push(line.split(' ').next().unwrap_or_default().to_string());
        }
    }
    (pending, security)
}

fn automatic_updates(m: &Machine) -> bool {
    let Ok(dir) = fs::read_dir(m.at("/etc/apt/apt.conf.d")) else {
        return false;
    };
    let mut files: Vec<PathBuf> = dir.flatten().map(|e| e.path()).collect();
    files.sort();
    let mut on = false;
    for file in files {
        let text =
            String::from_utf8_lossy(&read_file(&file, HASHED).unwrap_or_default()).into_owned();
        for line in text.lines().map(str::trim) {
            if let Some(v) = line.strip_prefix("APT::Periodic::Unattended-Upgrade ") {
                on = !v.contains("\"0\"");
            }
        }
    }
    on
}

/// The times of everything `apt-get --simulate` works from, as one digest.
fn updates_basis(m: &Machine) -> String {
    let mut text = String::new();
    for path in [
        "/var/lib/dpkg/status",
        "/var/lib/apt/lists",
        "/var/lib/apt/extended_states",
        "/etc/apt/sources.list",
        "/etc/apt/sources.list.d",
        "/etc/apt/preferences",
        "/etc/apt/preferences.d",
        "/etc/apt/apt.conf.d",
    ] {
        let path = m.at(path);
        let inside = fs::read_dir(&path)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        let mut all: Vec<PathBuf> = inside;
        all.push(path);
        all.sort();
        for p in all {
            if let Ok(meta) = fs::metadata(&p) {
                text.push_str(&format!(
                    "{} {} {}.{}\n",
                    p.display(),
                    meta.len(),
                    meta.mtime(),
                    meta.mtime_nsec()
                ));
            }
        }
    }
    digest(text.as_bytes())[..16].to_string()
}

fn updates(m: &Machine, state: Option<&State>, f: &mut Facts) {
    if m.at("/run/reboot-required").exists() {
        let packages: BTreeSet<String> = m
            .text("/run/reboot-required.pkgs")
            .split_whitespace()
            .map(String::from)
            .collect();
        f.reboot = Some(packages.into_iter().collect());
    }
    let what = "Security updates";
    if !runner::available("apt-get") || !m.at("/var/lib/dpkg/status").exists() {
        let name = super::text::distribution(&m.text("/etc/os-release"));
        gap(
            f,
            what,
            SkipReason::NotApplicable,
            format!("brief reads apt's own package lists, which {name} does not have; `bigman advisories` covers Fedora and Arch"),
        );
        return;
    }
    let lists: Vec<u64> = fs::read_dir(m.at("/var/lib/apt/lists"))
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name().to_string_lossy().contains("Packages"))
                .filter_map(|e| Some(e.metadata().ok()?.mtime().max(0) as u64))
                .collect()
        })
        .unwrap_or_default();
    if lists.is_empty() {
        return gap(
            f,
            what,
            SkipReason::Unreadable,
            "this server has no package lists; `apt update` downloads them",
        );
    }
    // The lists keep the time the archive made them; apt's own stamp says when
    // they were last asked for.
    let checked = [
        "/var/lib/apt/periodic/update-success-stamp",
        "/var/lib/apt/lists/partial",
        "/var/lib/apt/lists",
    ]
    .iter()
    .filter_map(|p| Some(fs::metadata(m.at(p)).ok()?.mtime().max(0) as u64))
    .chain(lists)
    .max()
    .unwrap_or(0);
    if f.now.saturating_sub(checked) > 7 * 86_400 {
        gap(
            f,
            what,
            SkipReason::Unreadable,
            format!(
                "the package lists are {} old, so newer updates are not known",
                crate::model::age(f.now - checked)
            ),
        );
    }
    let automatic = automatic_updates(m);
    let basis = updates_basis(m);
    if let Some(known) = state.and_then(|s| s.updates(&basis, f.now)) {
        f.updates = Some(Updates {
            lists: checked,
            automatic,
            ..known.clone()
        });
        return;
    }
    // A simulation reads the lists already here and takes no lock. apt's own
    // cache makes it quick; where that is out of date apt would write a new
    // one, so it is told to keep it in memory instead.
    let cache = |name: &str| {
        let time = |p: &str| fs::metadata(m.at(p)).and_then(|m| m.modified()).ok();
        time(&format!("/var/cache/apt/{name}")).is_some_and(|c| {
            ["/var/lib/dpkg/status", "/var/lib/apt/lists"]
                .iter()
                .all(|p| time(p).is_some_and(|t| t < c))
        })
    };
    let mut args = vec!["--simulate", "-o", "Debug::NoLocking=true"];
    if !(cache("pkgcache.bin") && cache("srcpkgcache.bin")) {
        args.extend([
            "-o",
            "Dir::Cache::pkgcache=",
            "-o",
            "Dir::Cache::srcpkgcache=",
        ]);
    }
    args.extend(["--with-new-pkgs", "upgrade"]);
    let out = m.run("apt-get", &args, 20);
    match out {
        Ok(out) if out.ok() => {
            let (pending, security) = parse_apt_simulation(&out.stdout);
            f.updates = Some(Updates {
                pending,
                security,
                lists: checked,
                automatic,
                basis,
                at: f.now,
            });
        }
        Ok(out) => gap(
            f,
            what,
            SkipReason::Failed,
            format!("apt-get --simulate failed: {}", out.stderr.trim()),
        ),
        Err(e) => gap(f, what, SkipReason::Failed, format!("{e:#}")),
    }
}

/// Lowers this process's claim on the processor and disk, and with it that of
/// every command it runs: a brief can wait, the site cannot.
pub fn step_aside() {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS as _, 0, 10);
        // Best effort, lowest priority within it.
        libc::syscall(libc::SYS_ioprio_set, 1, 0, (2 << 13) | 7);
    }
}

#[cfg(test)]
mod tests;
