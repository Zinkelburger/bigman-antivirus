//! The one way product code starts a program that changes this computer or
//! shows something on its desktop (a notification, a password dialog, a
//! window, a locked screen, a service started or stopped), and the check before
//! it signals a process it did not start.
//!
//! Outside tests [`command`] is `Command::new` and [`may_signal`] allows
//! everything, exactly as before. Under test they fail closed: a program comes
//! only from a stand-in folder, and a signal goes only to a process younger
//! than the test. "Under test" is a debug build given a stand-in folder
//! ([`bigman_admin::system::STAND_INS`], never honoured by a release build or
//! as root), this crate's unit tests, and a debug cargo test binary running
//! other crates' tests in its own process. A release build ignores all of it.
//!
//! The test at the end of this file keeps every other `Command::new` and every
//! signal in product code on a reviewed list, so a new one cannot bypass this.
use anyhow::{anyhow, bail, Result};
use bigman_admin::system::{stand_in, stand_ins_from_env};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

/// The file that marks a folder a unit test made for stand-ins
/// ([`stand_in_folder`]). Honoured only by a test binary, never by a program.
pub const MARKER: &str = ".bigman-stand-ins";

/// Whether this process is a test binary: this crate's unit tests, or a debug
/// build of cargo's test harness (`target/debug/deps/NAME-HASH`), which runs
/// other crates' unit and integration tests with this library in process.
pub fn under_test() -> bool {
    cfg!(test) || (cfg!(debug_assertions) && cargo_test_binary())
}

fn cargo_test_binary() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.parent().and_then(Path::file_name) == Some(OsStr::new("deps"))
            && exe
                .file_name()
                .and_then(OsStr::to_str)
                .and_then(|n| n.rsplit_once('-'))
                .is_some_and(|(_, hash)| {
                    hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                })
    })
}

/// Where programs come from under test: None outside tests; Some(folder)
/// under test, the folder being BIGMAN_TEST_STAND_INS's when it is set.
fn test_mode() -> Option<Option<PathBuf>> {
    let stand_ins = stand_ins_from_env();
    (stand_ins.is_some() || under_test()).then_some(stand_ins)
}

/// The command for `program`, a name or a full path, when running it changes
/// this computer or shows something on its desktop. Outside tests it is
/// `Command::new(program)`. Under test it is the stand-in of that name from
/// the stand-in folder and nowhere else; a program given by full path must be
/// in that folder (or, in a test binary, a folder marked by [`MARKER`]), and
/// one owned by root or setuid is refused. Anything else is an error that
/// names the test's mistake, and nothing runs.
pub fn command(program: impl AsRef<OsStr>) -> Result<Command> {
    let program = Path::new(program.as_ref());
    match test_mode() {
        None => Ok(Command::new(program)),
        Some(stand_ins) => Ok(Command::new(stand_in_for(program, stand_ins.as_deref())?)),
    }
}

/// The full path [`command`] runs under test, without running it: a dry run.
pub fn resolve(program: impl AsRef<OsStr>) -> Result<PathBuf> {
    let program = Path::new(program.as_ref());
    match test_mode() {
        None => Ok(program.to_path_buf()),
        Some(stand_ins) => stand_in_for(program, stand_ins.as_deref()),
    }
}

fn stand_in_for(program: &Path, stand_ins: Option<&Path>) -> Result<PathBuf> {
    let refused = |why: String| {
        anyhow!(
            "A test reached {}, which changes this computer or shows something on its desktop, and tests run it only as a stand-in: {why}. Nothing was run. Put a stand-in of that name in the folder BIGMAN_TEST_STAND_INS names (tests/hardening_fakes.py), or in a unit test in a folder from bigman_core::acting::stand_in_folder().",
            program.display()
        )
    };
    let name = program
        .file_name()
        .and_then(OsStr::to_str)
        .filter(|n| !n.starts_with('.'))
        .ok_or_else(|| refused("that is not a program's name".into()))?;
    let folder = match program.parent().filter(|p| !p.as_os_str().is_empty()) {
        None => stand_ins
            .ok_or_else(|| refused("no stand-in folder is set (BIGMAN_TEST_STAND_INS)".into()))?,
        Some(dir) if Some(dir) == stand_ins => dir,
        Some(dir) if under_test() && dir.join(MARKER).is_file() => dir,
        Some(_) => {
            return Err(refused(match stand_ins {
                Some(d) => format!("it is not in the stand-in folder {}", d.display()),
                None => "it is not in a stand-in folder".into(),
            }))
        }
    };
    stand_in(folder, name).map_err(refused)
}

/// A new folder for a test's stand-ins, marked so [`command`] runs programs
/// from it in a test binary. Removed when dropped.
pub fn stand_in_folder() -> Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new()
        .prefix("bigman-stand-ins-")
        .tempdir()?;
    std::fs::write(dir.path().join(MARKER), "")?;
    Ok(dir)
}

/// Whether product code may send `pid` a signal. Outside tests, yes: the
/// caller's own checks decide. Under test only a process that started after
/// the test did (after the stand-in folder was made, or in a test binary
/// after it started), so nothing that was running before the test, such as
/// the desktop session, its service manager or the program running the tests,
/// is ever signalled.
pub fn may_signal(pid: u32) -> Result<()> {
    let Some(stand_ins) = test_mode() else {
        return Ok(());
    };
    let refused = |why: &str| {
        anyhow!("A test asked Bigman to signal process {pid}, which {why}; under test Bigman signals only a process the test started. Nothing was sent.")
    };
    if pid <= 1 {
        return Err(refused("is not a process a test starts"));
    }
    let started = start_ticks(pid).ok_or_else(|| refused("is not running"))?;
    let after = match (under_test(), stand_ins) {
        (false, Some(dir)) => folder_ticks(&dir)?,
        _ => start_ticks(std::process::id())
            .ok_or_else(|| anyhow!("Cannot read this process's start time"))?,
    };
    // Start times are counted in whole ticks, rounded down.
    if started + 1.0 < after {
        return Err(refused("was running before the test began"));
    }
    Ok(())
}

fn ticks_per_second() -> f64 {
    (unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).max(1) as f64
}

/// When `pid` started, in clock ticks since boot (/proc/PID/stat, field 22).
fn start_ticks(pid: u32) -> Option<f64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse::<u64>()
        .ok()
        .map(|t| t as f64)
}

/// When `dir` was made, in the same ticks since boot.
fn folder_ticks(dir: &Path) -> Result<f64> {
    let meta = std::fs::metadata(dir)?;
    let born = meta.created().or_else(|_| meta.modified())?;
    let age = SystemTime::now().duration_since(born).unwrap_or_default();
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) } != 0 {
        bail!("Cannot read the time since boot");
    }
    let since_boot = Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.max(0) as u32);
    Ok(since_boot.saturating_sub(age).as_secs_f64() * ticks_per_second())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn executable(path: &Path, body: &str) {
        std::fs::write(path, body).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn under_test_every_acting_program_is_a_stand_in_or_refused() {
        assert!(under_test());
        // Unit tests set no stand-in folder (the Python suites set one for the
        // programs they run, which are not test binaries).
        if stand_ins_from_env().is_some() {
            return;
        }
        for program in [
            "notify-send",
            "systemctl",
            "loginctl",
            "nmcli",
            "systemd-run",
            "firewall-cmd",
            "/usr/bin/notify-send",
            "/usr/bin/pkexec",
            "/usr/bin/systemctl",
            "/usr/bin/true",
        ] {
            let e = command(program).unwrap_err().to_string();
            assert!(
                e.starts_with(&format!("A test reached {program},"))
                    && e.contains("Nothing was run"),
                "{e}"
            );
            assert!(resolve(program).is_err());
        }
        let d = stand_in_folder().unwrap();
        let fake = d.path().join("notify-send");
        executable(&fake, "#!/bin/sh\nexit 0\n");
        assert_eq!(resolve(&fake).unwrap(), fake);
        assert!(command(&fake).unwrap().status().unwrap().success());
        // The marker is what makes a folder one: a plain temporary folder is not.
        let plain = tempfile::tempdir().unwrap();
        let other = plain.path().join("notify-send");
        executable(&other, "#!/bin/sh\nexit 0\n");
        assert!(command(&other).is_err());
        // Not a program's name; a setuid stand-in.
        assert!(command(d.path().join(MARKER)).is_err());
        assert!(command(d.path().join("missing")).is_err());
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o4700)).unwrap();
        assert!(command(&fake).is_err(), "a setuid file is not a stand-in");
    }

    #[test]
    fn a_stand_in_folder_by_name_takes_its_programs_from_there_alone() {
        let d = tempfile::tempdir().unwrap();
        executable(&d.path().join("loginctl"), "#!/bin/sh\nexit 0\n");
        let dir = Some(d.path());
        assert_eq!(
            stand_in_for(Path::new("loginctl"), dir).unwrap(),
            d.path().join("loginctl")
        );
        assert_eq!(
            stand_in_for(&d.path().join("loginctl"), dir).unwrap(),
            d.path().join("loginctl")
        );
        let e = stand_in_for(Path::new("nmcli"), dir)
            .unwrap_err()
            .to_string();
        assert!(e.contains("No stand-in for nmcli"), "{e}");
        let e = stand_in_for(Path::new("/usr/bin/loginctl"), dir)
            .unwrap_err()
            .to_string();
        assert!(e.contains("not in the stand-in folder"), "{e}");
        assert!(stand_in_for(Path::new("../loginctl"), dir).is_err());
        let e = stand_in_for(Path::new("loginctl"), None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("no stand-in folder is set"), "{e}");
    }

    #[test]
    fn under_test_only_a_process_the_test_started_is_signalled() {
        assert!(may_signal(1).is_err());
        let parent = std::os::unix::process::parent_id();
        let e = may_signal(parent).unwrap_err().to_string();
        assert!(e.contains("was running before the test began"), "{e}");
        assert!(may_signal(std::process::id()).is_ok(), "itself");
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(may_signal(child.id()).is_ok());
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(may_signal(child.id()).is_err(), "gone");
        // A folder made now: this test binary started before it.
        let d = tempfile::tempdir().unwrap();
        let born = folder_ticks(d.path()).unwrap();
        let me = start_ticks(std::process::id()).unwrap();
        assert!(born >= me, "{born} {me}");
    }

    /// Product code: the source of every crate's programs and libraries, test
    /// modules left out.
    fn product_sources() -> Vec<(String, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut out = vec![];
        for dir in [
            "crates/core/src",
            "crates/cli/src",
            "crates/daemon/src",
            "crates/native-host/src",
            "crates/app/src-tauri/src",
            "crates/admin/src",
            "crates/canary-helper/src",
        ] {
            for e in walkdir::WalkDir::new(root.join(dir)).into_iter().flatten() {
                if e.path().extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(e.path()).unwrap();
                    // A test module may be shared with other tests
                    // (`pub(crate) mod tests`); it is still not product code.
                    let end = [
                        "#[cfg(test)]\nmod tests",
                        "#[cfg(test)]\npub(crate) mod tests",
                        "#[cfg(test)]\npub mod tests",
                    ]
                    .iter()
                    .filter_map(|start| text.find(start))
                    .min();
                    let code = match end {
                        Some(end) => text[..end].to_string(),
                        None => text,
                    };
                    let name = e.path().strip_prefix(&root).unwrap();
                    out.push((name.to_string_lossy().into_owned(), code));
                }
            }
        }
        out
    }

    /// Every `Command::new` in product code outside this module, by file, with
    /// what each starts. These only read, start Bigman's own programs or run
    /// isolated parsers; none changes the computer or shows anything on its
    /// desktop. A program that does goes through `acting::command` instead.
    const STARTS: &[(&str, usize, &str)] = &[
        ("crates/admin/src/system.rs", 1, "command(): the programs root runs, by full path from system_program, which takes them from the stand-in folder when one is set; a step runs only as root or with stand-ins (main.rs), never in unit tests (exec::test_may_perform)"),
        ("crates/app/src-tauri/src/daemon.rs", 1, "bigmand, Bigman's own daemon"),
        ("crates/app/src-tauri/src/tray.rs", 1, "gdbus NameHasOwner, a read"),
        ("crates/canary-helper/src/server.rs", 1, "usermod, run only by the root helper, with the path its configuration gives (a stand-in in its tests)"),
        ("crates/cli/src/main.rs", 1, "the receipt hook's package readers (rpm, dpkg-deb, dpkg-query, bsdtar, pacman)"),
        ("crates/core/src/checks/advisories/gather.rs", 1, "package and advisory reads"),
        ("crates/core/src/checks/brief/gather.rs", 1, "journalctl, docker and podman ps and inspect, apt-get --simulate, tailscale serve status and debug prefs: reads"),
        ("crates/core/src/checks/canary/setup.rs", 1, "bigmand, Bigman's own daemon"),
        ("crates/core/src/checks/changes.rs", 1, "crontab -l"),
        ("crates/core/src/checks/channels.rs", 1, "flatpak remotes"),
        ("crates/core/src/checks/doctor.rs", 2, "git config --get-all; getenforce, ss -lntup, systemctl is-active"),
        ("crates/core/src/checks/gitremote.rs", 1, "git, reads"),
        ("crates/core/src/checks/guard/mod.rs", 1, "npm --dry-run --ignore-scripts, which installs and runs nothing"),
        ("crates/core/src/checks/hardening/gather.rs", 13, "systemctl show, systemctl --user show-environment, busctl without interactive authorization, firewall-cmd runtime reads, journalctl, last, gsettings get and writable, resolvectl status, npm config get, lsblk"),
        ("crates/core/src/checks/hardening/packages.rs", 1, "ask(): npm config get, and --version of pnpm, Yarn, Bun, uv and pip, never through Corepack, which would download one"),
        ("crates/core/src/checks/inspect.rs", 2, "shellcheck; the bwrap rehearsal of a saved artifact, isolated"),
        ("crates/core/src/checks/integrations.rs", 4, "lynis, osv-scanner, osqueryi, yr: read-only scanners"),
        ("crates/core/src/checks/isolated.rs", 1, "this program again, as the isolated parser"),
        ("crates/core/src/checks/langpkg.rs", 0, "(names Command::new only inside a pattern)"),
        ("crates/core/src/checks/pkgfile.rs", 0, ""),
        ("crates/core/src/checks/preview.rs", 1, "rpm, dpkg-deb, bsdtar: package reads"),
        ("crates/core/src/checks/running/gather.rs", 2, "busctl; tailscale serve status and debug prefs: reads"),
        ("crates/core/src/checks/scan.rs", 2, "clamscan; freshclam into Bigman's own signature folder"),
        ("crates/core/src/fetch.rs", 1, "curl into Bigman's own folder"),
        ("crates/core/src/platform/linux.rs", 3, "journalctl, loginctl list-sessions and show-session: reads"),
        ("crates/core/src/platform/packagedb.rs", 2, "rpm, dpkg-query: reads"),
        ("crates/core/src/privileged.rs", 1, "bigman-admin --explain, which changes nothing; the run goes through acting"),
        ("crates/core/src/runner.rs", 1, "bwrap around an isolated parser"),
        ("crates/core/src/testing.rs", 1, "test support only (cfg(test)): this test binary again, under limits"),
    ];

    #[test]
    fn every_program_product_code_starts_is_reviewed() {
        let files = product_sources();
        assert!(files.len() > 60, "found the sources");
        let mut wrong = vec![];
        for (path, code) in &files {
            if path.ends_with("acting.rs") {
                continue;
            }
            let found = code.matches("Command::new(").count();
            let listed = STARTS
                .iter()
                .find(|(p, ..)| p == path)
                .map_or(0, |(_, n, _)| *n);
            if found != listed {
                wrong.push(format!("{path}: {found} Command::new, {listed} reviewed"));
            }
        }
        assert!(
            wrong.is_empty(),
            "A program product code starts is not on the reviewed list:\n{}\n\nIf it changes this computer or shows something on its desktop (a notification, a dialog, a window, a service, a setting, a session), start it with acting::command, which runs only stand-ins under test. If it only reads, add it to STARTS in crates/core/src/acting.rs with what it runs.",
            wrong.join("\n")
        );
    }

    /// Programs that act whatever their arguments: never started any other way.
    /// (pkexec, sudo, su and doas: privileged.rs's own test.)
    #[test]
    fn programs_that_act_are_started_only_through_acting() {
        for (path, code) in product_sources() {
            for name in [
                "notify-send",
                "nmcli",
                "usermod",
                "systemd-run",
                "opensnitch-ui",
                "podman",
                "kwriteconfig6",
                "dbus-send",
                "zenity",
                "xdg-open",
            ] {
                let needle = format!("Command::new(\"{name}\")");
                assert!(
                    !code.contains(&needle),
                    "{path} starts {name} with {needle}; use acting::command"
                );
            }
        }
    }

    /// A Rust integration test that starts a built program (not a test
    /// binary, so not under test by itself) says which stand-in folder it
    /// gets, or removes the variable only to ask what it would do.
    #[test]
    fn integration_tests_give_the_programs_they_start_a_stand_in_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut seen = 0;
        let crates = std::fs::read_dir(root.join("crates")).unwrap().flatten();
        for e in crates.flat_map(|c| {
            std::fs::read_dir(c.path().join("tests"))
                .into_iter()
                .flatten()
                .flatten()
        }) {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "rs") {
                let p = p.as_path();
                let text = std::fs::read_to_string(p).unwrap();
                if text.contains("Command::new(env!(\"CARGO_BIN_EXE_") {
                    seen += 1;
                    assert!(
                        text.contains("BIGMAN_TEST_STAND_INS"),
                        "{} starts a built program without saying which stand-in folder it gets (BIGMAN_TEST_STAND_INS)",
                        p.display()
                    );
                }
            }
        }
        assert!(seen >= 2, "found the integration tests");
    }

    /// Every signal product code sends, by file. Its own children are
    /// signalled freely (runner.rs); any other process only after may_signal.
    #[test]
    fn every_signal_to_another_process_is_checked_first() {
        const SIGNALS: &[(&str, usize, usize)] = &[
            // (file, signals sent, may_signal checks)
            ("crates/core/src/runner.rs", 3, 0),
            ("crates/core/src/checks/canary/respond.rs", 1, 1),
            ("crates/core/src/checks/canary/setup.rs", 1, 1),
            ("crates/core/src/checks/respawn.rs", 1, 1),
            // kill(pid, 0) only asks whether the process is alive.
            ("crates/core/src/checks/disposable.rs", 1, 0),
        ];
        for (path, code) in product_sources() {
            if path.ends_with("acting.rs") {
                continue;
            }
            let sent = [
                "libc::kill(",
                "libc::killpg(",
                "SYS_pidfd_send_signal",
                "libc::tgkill(",
            ]
            .iter()
            .map(|n| code.matches(n).count())
            .sum::<usize>();
            let checked = code.matches("may_signal(").count();
            let listed = SIGNALS
                .iter()
                .find(|(p, ..)| *p == path)
                .map_or((0, 0), |(_, s, c)| (*s, *c));
            assert_eq!(
                (sent, checked),
                listed,
                "{path} signals another process: check it with acting::may_signal first, and list it here"
            );
        }
    }
}
