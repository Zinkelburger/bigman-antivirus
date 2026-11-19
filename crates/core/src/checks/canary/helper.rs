//! Turning the optional root helper on and off. It names the process behind a
//! canary access, so it is opt-in and removable. Turning it on, off, and
//! letting it lock your account are operations of Bigman's administrator entry
//! point (`helper-on`, `helper-off`, `lock-allow`): it runs only the helper the
//! Bigman package installs, with the unit the package ships, so upgrading the
//! package upgrades the helper and nothing is ever copied from a folder you own.
use crate::{privileged, runner::Cancel};
use anyhow::Result;
use bigman_admin::ops::Op;
use bigman_canary_helper::{ENABLED_LINK, LOCK_ALLOWED};
use std::path::Path;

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

/// Whether reader identification is turned on: the unit is enabled.
pub fn installed() -> bool {
    Path::new(ENABLED_LINK).symlink_metadata().is_ok()
}

/// The entry point's operation that turns the helper on or off.
pub fn operation(remove: bool) -> Op {
    if remove {
        Op::HelperOff
    } else {
        Op::HelperOn
    }
}

pub fn apply(remove: bool, stop: &Cancel) -> Result<String> {
    privileged::run(&operation(remove), stop)?;
    Ok(if remove {
        "Reader identification is off. Accesses are still logged, without the process that made them.".into()
    } else {
        format!(
            "Reader identification is on ({}). The monitor connects within ten seconds; later accesses name the process and user.",
            bigman_canary_helper::PACKAGED_BINARY
        )
    })
}

/// Whether root turned on account locking for the current account: the helper
/// refuses to lock an account that is not in its opt-in file.
pub fn lock_allowed() -> bool {
    bigman_canary_helper::lock_allowed(Path::new(LOCK_ALLOWED), unsafe { libc::getuid() })
}

/// Turns on account locking for the account that asks, with administrator
/// approval, through the entry point.
pub fn allow_lock() -> Result<()> {
    privileged::run(&Op::LockAllow, &crate::runner::cancel())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_runs_the_packaged_program() {
        assert!(UNIT.contains(&format!(
            "ExecStart={}\n",
            bigman_canary_helper::PACKAGED_BINARY
        )));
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
}
