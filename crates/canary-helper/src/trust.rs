//! The one rule for any file root is asked to run or rely on: no account other
//! than root could have replaced it. That holds when the file and every
//! directory above it are owned by root and not writable by group or others,
//! both along the path as given (so a symbolic link on it is root's, in a
//! directory only root can change) and along the path it resolves to.
//!
//! It lives in this crate because the helper, which runs as root, needs it too,
//! and this crate depends on almost nothing; Bigman's other crates use it from
//! here so there is one rule.
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Ok when nobody but root could have replaced `path`; otherwise one plain
/// clause naming the part that fails, such as "/home/ana/.local/bin is not
/// owned by root".
pub fn root_only(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err(format!("{} is not a full path", path.display()));
    }
    let real: PathBuf = std::fs::canonicalize(path)
        .map_err(|e| format!("{} cannot be inspected: {e}", path.display()))?;
    for start in [path, real.as_path()] {
        let mut part = Some(start);
        while let Some(p) = part {
            let meta = std::fs::symlink_metadata(p)
                .map_err(|e| format!("{} cannot be inspected: {e}", p.display()))?;
            if meta.uid() != 0 {
                return Err(format!("{} is not owned by root", p.display()));
            }
            // A link's own mode means nothing; what it points at is checked
            // along the resolved path.
            if !meta.file_type().is_symlink() && meta.mode() & 0o022 != 0 {
                return Err(format!(
                    "{} can be changed by accounts other than root",
                    p.display()
                ));
            }
            part = p.parent();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_root_alone_controls_pass() {
        // System programs on this machine, when it has them.
        for p in ["/usr/bin/sh", "/bin/sh"] {
            if Path::new(p).exists() {
                assert_eq!(root_only(Path::new(p)), Ok(()), "{p}");
            }
        }
        assert!(root_only(Path::new("usr/bin/sh"))
            .unwrap_err()
            .contains("not a full path"));
        let d = tempfile::tempdir().unwrap();
        let mine = d.path().join("bigman-canary-helper");
        std::fs::write(&mine, "").unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert!(root_only(&mine).unwrap_err().contains("not owned by root"));
            // A link to a system program from a folder you own is yours to
            // point elsewhere, so it fails too.
            let link = d.path().join("sh");
            std::os::unix::fs::symlink("/usr/bin/sh", &link).unwrap();
            assert!(root_only(&link).unwrap_err().contains("not owned by root"));
        }
        // /tmp is root's, but anyone can add to it.
        let tmp = Path::new("/tmp");
        if tmp
            .metadata()
            .is_ok_and(|m| m.uid() == 0 && m.mode() & 0o002 != 0)
        {
            assert!(root_only(tmp)
                .unwrap_err()
                .contains("can be changed by accounts other than root"));
        }
        assert!(root_only(&d.path().join("missing"))
            .unwrap_err()
            .contains("cannot be inspected"));
    }
}
