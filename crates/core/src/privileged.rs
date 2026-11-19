//! How Bigman hands work to root. Everything root is asked to run is a file
//! only root could have replaced ([`bigman_canary_helper::trust::root_only`]):
//! pkexec itself, and every program named to it, by its full path in a system
//! directory. pkexec looks a bare program name up in the caller's PATH (polkit's
//! pkexec.c, `g_find_program_in_path`, before it clears the environment), and a
//! program running as you can set that PATH, so a bare name could have root run
//! a file you own while the preview showed the system's.
use anyhow::{bail, Context, Result};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Where system programs live. Directories a user may add to PATH are never searched.
const SYSTEM_DIRS: &[&str] = &["/usr/bin", "/usr/sbin", "/bin", "/sbin"];

/// Tests only, and only in debug builds: a folder of stand-ins for pkexec and
/// the programs it runs, so the integration tests exercise administrator
/// changes without root. When it is set every program comes from it and from
/// nowhere else, and a stand-in owned by root, or setuid or setgid (the real
/// pkexec is both), is refused, so it can never put root behind a command.
/// Release builds ignore it.
pub const STAND_INS: &str = "BIGMAN_TEST_STAND_INS";

/// Ok when nobody but root could have replaced `path`; otherwise why not.
pub fn root_only(path: &Path) -> Result<()> {
    bigman_canary_helper::trust::root_only(path).map_err(anyhow::Error::msg)
}

/// The system's own copy of the program `name`, by full path: the first system
/// directory that has it, and only when root alone could have put it there.
pub fn system_program(name: &str) -> Result<PathBuf> {
    // A path this lookup gave earlier is checked again rather than looked up.
    if let Some((dir, file)) = name.rsplit_once('/') {
        let again = system_program(file)?;
        if again.parent() != Some(Path::new(dir)) || file.is_empty() {
            bail!("{name} is not a system program");
        }
        return Ok(again);
    }
    if name.is_empty() {
        bail!("{name:?} is not a program name");
    }
    if let Some(dir) = std::env::var_os(STAND_INS).filter(|_| cfg!(debug_assertions)) {
        return stand_in(Path::new(&dir), name);
    }
    let Some(path) = SYSTEM_DIRS
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
    else {
        bail!("{name} is not installed in /usr/bin or /usr/sbin, so Bigman cannot ask for administrator approval to run it");
    };
    root_only(&path)?;
    Ok(path)
}

fn stand_in(dir: &Path, name: &str) -> Result<PathBuf> {
    let path = dir.join(name);
    let meta = std::fs::metadata(&path)
        .with_context(|| format!("No stand-in for {name} in {}", dir.display()))?;
    if meta.uid() == 0 || meta.mode() & 0o6000 != 0 {
        bail!(
            "{} is root's or setuid, so it is not a stand-in",
            path.display()
        );
    }
    Ok(path)
}

fn text(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// The command that runs `argv` as root through polkit, every program by full path.
pub fn pkexec(argv: &[&str]) -> Result<Vec<String>> {
    let Some((program, args)) = argv.split_first() else {
        bail!("Nothing to run");
    };
    let mut cmd = vec![
        text(system_program("pkexec")?),
        text(system_program(program)?),
    ];
    cmd.extend(args.iter().map(|a| a.to_string()));
    Ok(cmd)
}

/// The command that runs a shell script as root through polkit, for changes
/// that take several steps under one password prompt.
pub fn pkexec_script(script: &str) -> Result<Vec<String>> {
    pkexec(&["sh", "-c", script])
}

/// A command as a reader checks it: a script run by `sh -c` shown as written,
/// anything else as one line quoted for /bin/sh.
pub fn display(argv: &[String]) -> String {
    match argv {
        [pkexec, sh, c, script] if c == "-c" => format!("{pkexec} {sh} -c \"{script}\""),
        _ => show(argv),
    }
}

/// A command as one line a reader can check, quoted for /bin/sh.
pub fn show(argv: &[String]) -> String {
    argv.iter()
        .map(|w| {
            if !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,".contains(c))
            {
                w.clone()
            } else {
                format!("'{}'", w.replace('\'', r"'\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_for_root_come_from_system_directories_by_full_path() {
        if Path::new("/usr/bin/sh").exists() || Path::new("/bin/sh").exists() {
            let sh = system_program("sh").unwrap();
            assert!(sh.is_absolute() && sh.ends_with("sh"), "{}", sh.display());
        }
        for bad in [
            "",
            "./sh",
            "/home/ana/sh",
            "../sh",
            "/usr/bin/",
            "/usr/local/bin/sh",
        ] {
            assert!(system_program(bad).is_err(), "{bad}");
        }
        // A full path it gave is accepted again, as the same file.
        if let Ok(sh) = system_program("sh") {
            assert_eq!(system_program(&sh.to_string_lossy()).unwrap(), sh);
        }
        // Stand-ins: only from their folder, never root's or setuid.
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("systemctl"), "").unwrap();
        assert_eq!(
            stand_in(d.path(), "systemctl").unwrap(),
            d.path().join("systemctl")
        );
        assert!(
            stand_in(d.path(), "pkexec").is_err(),
            "nothing is looked up elsewhere"
        );
        std::os::unix::fs::symlink("/usr/bin/sh", d.path().join("sh")).unwrap();
        if Path::new("/usr/bin/sh")
            .metadata()
            .is_ok_and(|m| m.uid() == 0)
        {
            assert!(
                stand_in(d.path(), "sh").is_err(),
                "a link to root's program"
            );
        }
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            d.path().join("systemctl"),
            std::fs::Permissions::from_mode(0o4755),
        )
        .unwrap();
        assert!(stand_in(d.path(), "systemctl").is_err(), "a setuid file");
        let e = system_program("bigman-no-such-program").unwrap_err();
        assert!(e.to_string().contains("not installed in /usr/bin"), "{e}");
        assert_eq!(
            show(&["/usr/bin/sh".into(), "-c".into(), "echo 'a b'".into()]),
            r"/usr/bin/sh -c 'echo '\''a b'\'''"
        );
    }
}
