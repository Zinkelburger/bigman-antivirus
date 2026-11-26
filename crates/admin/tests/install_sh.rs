//! The release tarball's `install.sh`, as root, into a folder another account
//! can change. Run as yourself with a stand-in `id` that answers 0: the
//! script must stop before it touches anything, since root would otherwise
//! follow that account's links (`sed > FILE`, `chmod`, `install -D`, `rm`).
use std::{os::unix::fs::PermissionsExt, path::Path, process::Command};

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../packaging/tarball/install.sh"
);

/// install.sh with these arguments, believing it runs as root.
fn as_root(stand_ins: &Path, args: &[&str]) -> (Option<i32>, String) {
    let path = format!(
        "{}:{}",
        stand_ins.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = Command::new("bash")
        .arg(SCRIPT)
        .args(args)
        .env("PATH", path)
        .output()
        .unwrap();
    (
        o.status.code(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn as_root_it_refuses_a_prefix_another_account_can_change() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let stand_ins = d.path().join("stand-ins");
    std::fs::create_dir(&stand_ins).unwrap();
    let id = stand_ins.join("id");
    std::fs::write(&id, "#!/bin/sh\necho 0\n").unwrap();
    std::fs::set_permissions(&id, std::fs::Permissions::from_mode(0o755)).unwrap();
    // This account's prefix, with the desktop entry's path linked to a file
    // root must not write or chmod, and its bin folder linked elsewhere.
    let prefix = d.path().join("home/.local");
    let target = d.path().join("not-yours");
    std::fs::create_dir_all(prefix.join("share/applications")).unwrap();
    std::fs::write(&target, "keep").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::os::unix::fs::symlink(
        &target,
        prefix.join("share/applications/bigman-app.desktop"),
    )
    .unwrap();
    let elsewhere = d.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("bigman"), "keep").unwrap();
    std::os::unix::fs::symlink(&elsewhere, prefix.join("bin")).unwrap();
    let p = prefix.to_str().unwrap();
    let fresh = d.path().join("new/prefix");
    for args in [
        vec![p],
        vec!["--uninstall", p],
        vec![fresh.to_str().unwrap()],
    ] {
        let (code, stderr) = as_root(&stand_ins, &args);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert!(
            stderr.contains("only root can change"),
            "{args:?}: {stderr}"
        );
    }
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
    let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("bigman")).unwrap(),
        "keep"
    );
    assert!(!fresh.exists());
}
