//! `bigman policy check FILE --skip-ownership` leaves out only the ownership
//! test: a symbolic link, or a file larger than bigmand reads, is refused
//! as bigmand refuses it, so exit 0 still means bigmand would use the file
//! once root owns it. Hermetic: private HOME, an empty PATH, and anything
//! that would change this computer runs only from an empty stand-in folder
//! (bigman_core::acting).
use std::process::{Command, Stdio};

/// A scratch folder, removed when dropped.
struct Folder(std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn check(dir: &std::path::Path, file: &std::path::Path) -> (Option<i32>, String) {
    let tools = dir.join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_bigman"))
        .arg("policy")
        .arg("check")
        .arg(file)
        .arg("--skip-ownership")
        .env_clear()
        .env("HOME", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("PATH", &tools)
        .env("BIGMAN_TEST_STAND_INS", &tools)
        .env("BIGMAN_SOCKET", dir.join("none.sock"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        o.status.code(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
    )
}

#[test]
fn skipping_ownership_still_refuses_what_bigmand_refuses() {
    let d = Folder(std::env::temp_dir().join(format!("bigman-policy-{}", std::process::id())));
    std::fs::create_dir_all(&d.0).unwrap();
    let dir = d.0.as_path();
    let good = dir.join("policy.toml");
    std::fs::write(&good, "[contact]\nname = \"IT\"\n").unwrap();
    let (code, out) = check(dir, &good);
    assert_eq!(code, Some(0), "{out}");

    // A link in a folder above is where the file sits now, like its owner,
    // not where it is installed (/home is a link on some systems).
    let real = dir.join("real");
    std::fs::create_dir(&real).unwrap();
    std::fs::copy(&good, real.join("policy.toml")).unwrap();
    std::os::unix::fs::symlink(&real, dir.join("checkout")).unwrap();
    let (code, out) = check(dir, &dir.join("checkout/policy.toml"));
    assert_eq!(code, Some(0), "{out}");

    let link = dir.join("link.toml");
    std::os::unix::fs::symlink(&good, &link).unwrap();
    let (code, out) = check(dir, &link);
    assert_eq!(code, Some(2), "a symbolic link: {out}");
    assert!(out.contains("symbolic link"), "{out}");

    let large = dir.join("large.toml");
    let mut text = String::from("[contact]\nname = \"IT\"\n");
    while text.len() <= 64 * 1024 {
        text.push_str("# padding padding padding padding padding padding\n");
    }
    std::fs::write(&large, text).unwrap();
    let (code, out) = check(dir, &large);
    assert_eq!(code, Some(2), "larger than bigmand reads: {out}");
    assert!(out.contains("at most"), "{out}");
}
