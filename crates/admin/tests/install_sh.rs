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

/// A root-owned prefix its group can change, as Debian computers installed
/// long ago keep /usr/local (root:staff 2775): allowed only while no account
/// but root can use that group. Stand-ins answer for `id`, `stat` (this
/// folder root's with GROUP and MODE, every other root:root 755) and
/// `getent`, and `install` marks that the checks were passed and stops there.
#[test]
fn as_root_a_group_writable_prefix_passes_only_when_no_other_account_uses_the_group() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let d = tempfile::tempdir().unwrap();
    let prefix = d.path().join("usr-local");
    std::fs::create_dir(&prefix).unwrap();
    let p = prefix.to_str().unwrap();
    let reached = d.path().join("reached-install");
    let run = |gid: u32, mode: &str, group: &str, passwd: &str| {
        let stand_ins = tempfile::tempdir_in(d.path()).unwrap();
        let script = |name: &str, body: String| {
            let path = stand_ins.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        script("id", "echo 0\n".into());
        script(
            "stat",
            format!("for a; do last=$a; done\nif [ \"$last\" = '{p}' ]; then echo '0 {gid} {mode}'; else echo '0 0 755'; fi\n"),
        );
        script(
            "getent",
            format!("case $1 in\ngroup) [ \"$2\" = {gid} ] && printf '%s\\n' '{group}' ;;\npasswd) printf '%s\\n' {passwd} ;;\nesac\n"),
        );
        script(
            "install",
            format!("touch '{}'\nexit 1\n", reached.display()),
        );
        let _ = std::fs::remove_file(&reached);
        let (code, stderr) = as_root(stand_ins.path(), &[p]);
        let refused = code == Some(2) && stderr.contains("only root can change");
        assert_ne!(refused, reached.exists(), "{stderr}");
        refused
    };
    let accounts = "'root:x:0:0::/root:/bin/sh' 'alice:x:1000:1000::/home/alice:/bin/sh'";
    // Debian's staff, with no members and no account's primary group.
    assert!(!run(50, "2775", "staff:x:50:", accounts));
    assert!(!run(0, "775", "root:x:0:root", accounts));
    // alice is a member, or it is her own group: she could replace the files root writes.
    assert!(run(50, "2775", "staff:x:50:alice", accounts));
    assert!(run(50, "2775", "staff:x:50:root,alice", accounts));
    assert!(run(1000, "775", "alice:x:1000:", accounts));
    // A group with no name, and a folder anyone can change, whatever its group.
    assert!(run(4242, "775", "", accounts));
    assert!(run(50, "2777", "staff:x:50:", accounts));
    assert!(!run(0, "755", "root:x:0:", accounts));
}
