//! What a caller hands bigman-admin besides its arguments. pkexec clears the
//! environment but passes on resource limits and ignored signals, and the
//! programs root runs would inherit them: `prlimit --fsize=16 pkexec
//! bigman-admin tool-install.clamav` makes every file dnf writes fail past 16
//! bytes, after the approver saw "install ClamAV". The program puts them back
//! before anything runs. Run here as yourself with a stand-in systemctl.
use std::{os::unix::fs::PermissionsExt, os::unix::process::CommandExt, process::Command};

#[test]
fn a_callers_lowered_limits_and_ignored_signals_do_not_reach_the_steps() {
    if unsafe { libc::geteuid() } == 0 || !cfg!(debug_assertions) {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let written = d.path().join("written");
    // systemctl: sshd.service is on; turning it off writes 4 KiB, as any
    // program root runs writes its files.
    let systemctl = d.path().join("systemctl");
    std::fs::write(
        &systemctl,
        format!(
            "#!/bin/sh\ncase \"$1\" in\nshow) printf 'Id=sshd.service\\nLoadState=loaded\\nUnitFileState=enabled\\nActiveState=active\\n\\n' ;;\ndisable) head -c 4096 /dev/zero > {} || exit 1 ;;\nesac\n",
            written.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&systemctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_bigman-admin"));
    c.arg("service-off.sshd")
        .env("BIGMAN_TEST_STAND_INS", d.path());
    unsafe {
        c.pre_exec(|| {
            // The caller: files of at most 16 bytes, and a write past that
            // fails instead of killing the writer.
            let mut lim = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            libc::getrlimit(libc::RLIMIT_FSIZE, &mut lim);
            lim.rlim_cur = 16;
            libc::setrlimit(libc::RLIMIT_FSIZE, &lim);
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            Ok(())
        });
    }
    let o = c.output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(report["outcome"], "done", "{report}");
    assert_eq!(std::fs::metadata(&written).unwrap().len(), 4096);
}

/// A stack of a few pages: the programs root runs (dnf is Python, usermod,
/// systemctl) crash part way, after the approver saw a change that would
/// complete. The steps get at least the usual 8 MiB.
#[test]
fn a_callers_small_stack_does_not_reach_the_steps() {
    if unsafe { libc::geteuid() } == 0 || !cfg!(debug_assertions) {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let written = d.path().join("stack");
    let systemctl = d.path().join("systemctl");
    std::fs::write(
        &systemctl,
        format!(
            "#!/bin/sh\ncase \"$1\" in\nshow) printf 'Id=sshd.service\\nLoadState=loaded\\nUnitFileState=enabled\\nActiveState=active\\n\\n' ;;\ndisable) ulimit -s > {} ;;\nesac\n",
            written.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&systemctl, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_bigman-admin"));
    c.arg("service-off.sshd")
        .env("BIGMAN_TEST_STAND_INS", d.path());
    unsafe {
        c.pre_exec(|| {
            let mut lim = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            libc::getrlimit(libc::RLIMIT_STACK, &mut lim);
            lim.rlim_cur = 512 * 1024;
            libc::setrlimit(libc::RLIMIT_STACK, &lim);
            Ok(())
        });
    }
    let o = c.output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(report["outcome"], "done", "{report}");
    let stack = std::fs::read_to_string(&written).unwrap();
    let stack = stack.trim();
    assert!(
        stack == "unlimited" || stack.parse::<u64>().unwrap() >= 8192,
        "the steps ran with a stack of {stack} KiB"
    );
}
