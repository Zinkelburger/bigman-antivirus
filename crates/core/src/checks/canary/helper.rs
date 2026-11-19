//! Turning the optional root helper on and off. It names the process behind a
//! canary access, so it is opt-in and removable. Root only ever runs a helper
//! program no other account could have replaced ([`privileged::root_only`]):
//! the one the Bigman package installs, with the unit the package ships, or
//! for a system-wide install that is not a package, the copy next to `bigman`
//! when it passes the same rule. Nothing is copied, so upgrading Bigman
//! upgrades the helper, and a helper in a folder you own (`~/.local/bin`,
//! where install.sh puts it by default) is refused.
use crate::{privileged, runner, runner::Cancel};
use anyhow::{anyhow, bail, Result};
use bigman_canary_helper::{
    ENABLED_LINK, LEGACY_BINARY, LOCK_ALLOWED, PACKAGED_BINARY, PACKAGED_UNIT, UNIT_NAME, UNIT_PATH,
};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The helper's unit, as the packages install it.
///
/// - No PrivateTmp: the helper uses no temporary files, and with a private
///   /tmp it could not see, and so could not watch, a decoy under /tmp or
///   /var/tmp.
/// - CapabilityBoundingSet: CAP_SYS_ADMIN for fanotify with reader PIDs;
///   CAP_DAC_READ_SEARCH to reach decoys inside home directories closed to
///   others; CAP_SYS_PTRACE for /proc/PID/exe of other users' processes (and
///   all of /proc under hidepid); the rest is what usermod needs to rewrite
///   /etc/passwd and /etc/shadow (mode 000 on Fedora, group shadow on Debian)
///   and write its audit record.
/// - RestrictAddressFamilies: AF_NETLINK is usermod's audit socket.
/// - TasksMax: 64 connections of two threads each, the listener, and one
///   usermod per locking account. MemoryMax: a connection holds well under
///   3 MB at worst (a 256 KiB request, its parsed form, a full kernel event
///   queue), so no one user's four connections come near it.
pub const UNIT: &str = include_str!("../../../../../packaging/linux/bigman-canary-helper.service");

const PACKAGED_EXEC: &str = "ExecStart=/usr/bin/bigman-canary-helper\n";

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn quote_path(p: &Path) -> String {
    quote(&p.to_string_lossy())
}

/// Whether reader identification is turned on: the unit is enabled.
pub fn installed() -> bool {
    Path::new(ENABLED_LINK).symlink_metadata().is_ok()
}

/// The helper program root would run, and the unit Bigman must write for it
/// (None when the package installed one).
#[derive(Debug, PartialEq, Eq)]
struct Source {
    program: PathBuf,
    unit: Option<String>,
}

/// Why a helper program cannot be used, as a sentence that says what to do.
fn refuse(why: &str) -> anyhow::Error {
    anyhow!("Reader identification runs as root, so it needs Bigman installed system-wide: install the Bigman package for your distribution (.deb, .rpm or the Arch package). {why}, so a program running as you could replace it.")
}

/// The packaged helper when its program and unit are there, else `beside`
/// (the helper next to the running program). Either must pass the root-only
/// rule; `check` is that rule, so tests can stand in for root's files.
fn find_source(
    packaged: (&Path, &Path),
    beside: &Path,
    check: impl Fn(&Path) -> Result<()>,
) -> Result<Source> {
    let (unit, program) = packaged;
    if unit.exists() && program.exists() {
        check(unit).map_err(|e| refuse(&e.to_string()))?;
        check(program).map_err(|e| refuse(&e.to_string()))?;
        return Ok(Source {
            program: program.into(),
            unit: None,
        });
    }
    if !beside.is_file() {
        bail!(
            "Cannot find {}. Reader identification needs Bigman installed system-wide: install the Bigman package for your distribution (.deb, .rpm or the Arch package).",
            beside.display()
        );
    }
    check(beside).map_err(|e| refuse(&e.to_string()))?;
    // The path goes into the unit's ExecStart line as it is.
    let text = beside.to_string_lossy();
    if !text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._+-".contains(c))
    {
        bail!(
            "{} has characters a systemd unit cannot take unquoted; install the Bigman package instead.",
            beside.display()
        );
    }
    Ok(Source {
        program: beside.into(),
        unit: Some(UNIT.replace(PACKAGED_EXEC, &format!("ExecStart={text}\n"))),
    })
}

fn source() -> Result<Source> {
    let beside = std::env::current_exe()?.with_file_name("bigman-canary-helper");
    find_source(
        (Path::new(PACKAGED_UNIT), Path::new(PACKAGED_BINARY)),
        &beside,
        privileged::root_only,
    )
}

/// What turning the helper on (or off) runs: the pkexec command, the program
/// root will run, and the unit Bigman writes (None for the package's own).
pub struct Plan {
    pub command: Vec<String>,
    pub program: Option<PathBuf>,
    pub unit: Option<String>,
}

/// The root commands that turn the helper on for `source`. With the package's
/// unit this is one command, unless a unit Bigman wrote earlier would
/// override it.
fn install_command(source: &Source, override_exists: bool) -> RootCommand {
    let enable = format!("systemctl enable --now {UNIT_NAME}");
    match &source.unit {
        None if !override_exists => RootCommand::Direct(vec![
            "systemctl".into(),
            "enable".into(),
            "--now".into(),
            UNIT_NAME.into(),
        ]),
        None => RootCommand::Script(format!(
            "set -eu\nrm -f {unit_path}\nsystemctl daemon-reload\n{enable}\nsystemctl restart {UNIT_NAME}",
            unit_path = quote(UNIT_PATH),
        )),
        Some(unit) => RootCommand::Script(format!(
            "set -eu\numask 022\nprintf '%s' {unit} > {unit_path}\nchmod 0644 {unit_path}\nsystemctl daemon-reload\n{enable}\nsystemctl restart {UNIT_NAME}",
            unit = quote(unit),
            unit_path = quote(UNIT_PATH),
        )),
    }
}

/// A root command: one program with its arguments, or a script for `sh -c`.
#[derive(Debug, PartialEq, Eq)]
enum RootCommand {
    Direct(Vec<String>),
    Script(String),
}

impl RootCommand {
    fn pkexec(&self) -> Result<Vec<String>> {
        match self {
            RootCommand::Direct(argv) => {
                privileged::pkexec(&argv.iter().map(String::as_str).collect::<Vec<_>>())
            }
            RootCommand::Script(script) => privileged::pkexec_script(script),
        }
    }
}

/// Turning the helper off removes the unit Bigman wrote, a copy older Bigman
/// versions made, and root's account-locking opt-in, so a later reinstall
/// starts with nobody opted in. The package's own unit stays, disabled.
fn removal_script() -> String {
    let dir = |p: &str| {
        quote(
            &Path::new(p)
                .parent()
                .unwrap_or(Path::new("/"))
                .to_string_lossy(),
        )
    };
    format!(
        "systemctl disable --now {UNIT_NAME}; rm -f {} {} {} && {{ rmdir {} {} 2> /dev/null || true; }} && systemctl daemon-reload",
        quote(UNIT_PATH),
        quote(LEGACY_BINARY),
        quote(LOCK_ALLOWED),
        dir(LEGACY_BINARY),
        dir(LOCK_ALLOWED),
    )
}

/// The plan a preview shows and `apply` runs.
pub fn plan(remove: bool) -> Result<Plan> {
    if remove {
        return Ok(Plan {
            command: privileged::pkexec_script(&removal_script())?,
            program: None,
            unit: None,
        });
    }
    if !runner::available("systemctl") {
        bail!("The helper runs as a systemd service, and systemctl was not found");
    }
    let source = source()?;
    let command = install_command(&source, Path::new(UNIT_PATH).exists()).pkexec()?;
    Ok(Plan {
        command,
        program: Some(source.program),
        unit: source.unit,
    })
}

pub fn apply(remove: bool, stop: &Cancel) -> Result<String> {
    let p = plan(remove)?;
    let mut cmd = Command::new(&p.command[0]);
    cmd.args(&p.command[1..]);
    let out = runner::run(&mut cmd, 300, stop)?;
    if !out.ok() {
        bail!(
            "The helper was not {}: {}",
            if remove { "turned off" } else { "turned on" },
            out.stderr.trim()
        );
    }
    Ok(if remove {
        "Reader identification is off. Accesses are still logged, without the process that made them.".into()
    } else {
        format!(
            "Reader identification is on ({}). The monitor connects within ten seconds; later accesses name the process and user.",
            p.program.map(|p| p.display().to_string()).unwrap_or_default()
        )
    })
}

/// Whether root turned on account locking for the current account: the helper
/// refuses to lock an account that is not in its opt-in file.
pub fn lock_allowed() -> bool {
    bigman_canary_helper::lock_allowed(Path::new(LOCK_ALLOWED), unsafe { libc::getuid() })
}

fn allow_lock_script_in(file: &Path, uid: u32, user: &str, group: &str) -> String {
    let dir = file.parent().unwrap_or(Path::new("/"));
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    // The list is rebuilt in a new file and renamed into place, so the helper
    // never reads half of it, and whatever was at the path before (other
    // owner, other mode, lines that are not UIDs) does not carry over.
    format!(
        "set -eu
umask 022
install -d -m 0755 -o {user} -g {group} {dir}
new=$(mktemp {template})
trap 'rm -f \"$new\"' EXIT
if [ -f {file} ]; then grep -Ex '[0-9]+' {file} | grep -vx {uid} > \"$new\" || true; fi
echo {uid} >> \"$new\"
chown {user}:{group} \"$new\"
chmod 0644 \"$new\"
mv -f \"$new\" {file}",
        dir = quote_path(dir),
        template = quote_path(&dir.join(format!(".{name}.XXXXXX"))),
        file = quote_path(file),
    )
}

/// The exact root commands that turn on account locking for `uid`: they add it
/// to the helper's opt-in file, once, keeping the accounts already there.
pub fn allow_lock_script(uid: u32) -> String {
    allow_lock_script_in(Path::new(LOCK_ALLOWED), uid, "root", "root")
}

/// Turns on account locking for the current account, with administrator
/// approval through polkit.
pub fn allow_lock() -> Result<()> {
    let argv = crate::privileged::pkexec_script(&allow_lock_script(unsafe { libc::getuid() }))?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    let out = runner::run(&mut cmd, 300, &runner::cancel())?;
    if !out.ok() {
        bail!("Account locking was not turned on: {}", out.stderr.trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    /// This account, as the scripts' owner where the real ones say root.
    fn me() -> (u32, String, String) {
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        (uid, uid.to_string(), gid.to_string())
    }

    fn sh(script: &str, input: &[u8]) -> runner::Output {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        runner::run_with_input(&mut cmd, input, 30, &runner::cancel()).unwrap()
    }

    #[test]
    fn a_helper_in_a_folder_you_own_is_never_given_to_root() {
        let d = tempfile::tempdir().unwrap();
        let beside = d.path().join("bigman-canary-helper");
        std::fs::write(&beside, "the helper").unwrap();
        let none = d.path().join("none");
        // The real rule: a file you own, in a folder you own, is refused, and
        // the refusal says what to do instead.
        if me().0 != 0 {
            let e = find_source((&none, &none), &beside, privileged::root_only)
                .unwrap_err()
                .to_string();
            assert!(e.contains("install the Bigman package"), "{e}");
            assert!(e.contains("is not owned by root"), "{e}");
            assert!(
                e.contains("a program running as you could replace it"),
                "{e}"
            );
        }
        let missing = find_source((&none, &none), &none, |_| Ok(())).unwrap_err();
        assert!(missing.to_string().contains("Cannot find"), "{missing}");
    }

    #[test]
    fn the_packaged_helper_comes_first_and_is_never_copied() {
        let d = tempfile::tempdir().unwrap();
        let (unit, program) = (d.path().join("unit"), d.path().join("program"));
        let beside = d.path().join("bigman-canary-helper");
        std::fs::write(&beside, "").unwrap();
        let ok = |_: &Path| Ok(());
        // No package: the helper beside bigman, with a unit Bigman writes.
        let s = find_source((&unit, &program), &beside, ok).unwrap();
        assert_eq!(s.program, beside);
        let written = s.unit.clone().unwrap();
        assert!(written.contains(&format!("ExecStart={}\n", beside.display())));
        assert!(!written.contains(PACKAGED_EXEC));
        // With the package's program and unit: those, and no unit to write.
        std::fs::write(&unit, UNIT).unwrap();
        std::fs::write(&program, "").unwrap();
        let s = find_source((&unit, &program), &beside, ok).unwrap();
        assert_eq!((s.program.as_path(), s.unit), (program.as_path(), None));
        // Each is held to the rule.
        let strict = |p: &Path| -> Result<()> {
            if p == program {
                bail!("{} is not owned by root", p.display())
            }
            Ok(())
        };
        assert!(find_source((&unit, &program), &beside, strict).is_err());
        // A path a unit file cannot take as it is.
        let odd = d.path().join("odd name");
        std::fs::write(&odd, "").unwrap();
        assert!(find_source((&d.path().join("x"), &program), &odd, ok).is_err());
    }

    #[test]
    fn turning_on_the_packaged_helper_is_one_plain_command() {
        let packaged = Source {
            program: PACKAGED_BINARY.into(),
            unit: None,
        };
        assert_eq!(
            install_command(&packaged, false),
            RootCommand::Direct(
                ["systemctl", "enable", "--now", UNIT_NAME]
                    .map(String::from)
                    .to_vec()
            )
        );
        // A unit Bigman wrote earlier would override the package's: removed first.
        let RootCommand::Script(script) = install_command(&packaged, true) else {
            panic!("not a script")
        };
        assert!(script.contains(&format!("rm -f {}", quote(UNIT_PATH))));
        assert!(script.contains(&format!("systemctl enable --now {UNIT_NAME}")));
        // Without the package: the unit is written, then enabled.
        let beside = Source {
            program: "/usr/local/bin/bigman-canary-helper".into(),
            unit: Some(UNIT.replace(
                PACKAGED_EXEC,
                "ExecStart=/usr/local/bin/bigman-canary-helper\n",
            )),
        };
        let RootCommand::Script(script) = install_command(&beside, false) else {
            panic!("not a script")
        };
        assert!(script.contains("ExecStart=/usr/local/bin/bigman-canary-helper"));
        let syntax = Command::new("sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap();
        assert!(syntax.success());
    }

    #[test]
    fn the_unit_runs_the_packaged_program() {
        assert!(UNIT.contains(&format!("ExecStart={PACKAGED_BINARY}\n")));
        assert!(UNIT.contains(PACKAGED_EXEC));
    }

    #[test]
    fn the_unit_bounds_what_the_helper_may_do_and_use() {
        let line = |key: &str| {
            UNIT.lines()
                .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
                .unwrap_or_else(|| panic!("no {key}"))
                .split_whitespace()
                .collect::<Vec<_>>()
        };
        assert_eq!(line("RestrictAddressFamilies"), ["AF_UNIX", "AF_NETLINK"]);
        let caps = line("CapabilityBoundingSet");
        for needed in [
            "CAP_SYS_ADMIN",
            "CAP_DAC_READ_SEARCH",
            "CAP_SYS_PTRACE",
            "CAP_DAC_OVERRIDE",
            "CAP_CHOWN",
            "CAP_FOWNER",
            "CAP_FSETID",
            "CAP_AUDIT_WRITE",
        ] {
            assert!(caps.contains(&needed), "{needed}");
        }
        for never in [
            "CAP_SYS_MODULE",
            "CAP_NET_ADMIN",
            "CAP_SYS_RAWIO",
            "CAP_SYS_BOOT",
            "CAP_MKNOD",
        ] {
            assert!(!caps.contains(&never), "{never}");
        }
        assert_eq!(line("MemoryMax"), ["64M"]);
        assert_eq!(line("TasksMax"), ["256"]);
        // A private /tmp would hide decoys under /tmp from the helper.
        assert!(!UNIT.contains("PrivateTmp"));
    }

    #[test]
    fn removal_also_turns_account_locking_off_and_clears_old_copies() {
        let script = removal_script();
        assert!(script.contains(&format!("systemctl disable --now {UNIT_NAME}")));
        for path in [UNIT_PATH, LEGACY_BINARY, LOCK_ALLOWED] {
            assert!(script.contains(&quote(path)), "{path}");
        }
        assert!(script.contains("rmdir '/usr/local/libexec/bigman' '/etc/bigman-canary'"));
        let syntax = Command::new("sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap();
        assert!(syntax.success());
    }

    #[test]
    fn turning_locking_on_lists_the_account_once_and_keeps_the_others() {
        let d = tempfile::tempdir().unwrap();
        let (uid, user, group) = me();
        let file = d.path().join("bigman-canary/lock-uids");
        let allowed = |who: u32| bigman_canary_helper::lock_allowed_owned_by(&file, who, uid);
        assert!(!allowed(1234));
        for _ in 0..3 {
            let out = sh(&allow_lock_script_in(&file, 1234, &user, &group), b"");
            assert!(out.ok(), "{}", out.stderr);
        }
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1234\n");
        assert_eq!(file.metadata().unwrap().mode() & 0o7777, 0o644);
        assert!(allowed(1234) && !allowed(123) && !allowed(12345));
        let out = sh(&allow_lock_script_in(&file, 123, &user, &group), b"");
        assert!(out.ok(), "{}", out.stderr);
        let out = sh(&allow_lock_script_in(&file, 1234, &user, &group), b"");
        assert!(out.ok(), "{}", out.stderr);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "123\n1234\n");
        assert!(allowed(1234) && allowed(123));
        // A file left writable by others with other text in it is replaced by
        // a clean one; the UIDs it listed stay.
        std::fs::write(&file, "junk\n1234 x\n55\n\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
        let out = sh(&allow_lock_script_in(&file, 77, &user, &group), b"");
        assert!(out.ok(), "{}", out.stderr);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "55\n77\n");
        assert_eq!(file.metadata().unwrap().mode() & 0o7777, 0o644);
        let left: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["lock-uids"]);
    }

    #[test]
    fn the_real_opt_in_commands_write_roots_file() {
        let script = allow_lock_script(1000);
        assert!(script.contains("install -d -m 0755 -o root -g root '/etc/bigman-canary'"));
        assert!(script.contains("mktemp '/etc/bigman-canary/.lock-uids.XXXXXX'"));
        assert!(script.contains("echo 1000 >> \"$new\""));
        assert!(script.contains("chown root:root \"$new\""));
        assert!(script.contains("chmod 0644 \"$new\""));
        assert!(script.ends_with(&format!("mv -f \"$new\" '{LOCK_ALLOWED}'")));
        // Without the file there is nothing turned on.
        if !Path::new(LOCK_ALLOWED).exists() {
            assert!(!lock_allowed());
        }
    }
}
