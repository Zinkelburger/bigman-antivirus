//! How Bigman hands work to root. Everything root is asked to run is a file
//! only root could have replaced ([`bigman_canary_helper::trust::root_only`]):
//! pkexec itself, and every program named to it, by its full path in a system
//! directory. pkexec looks a bare program name up in the caller's PATH (polkit's
//! pkexec.c, `g_find_program_in_path`, before it clears the environment), and a
//! program running as you can set that PATH, so a bare name could have root run
//! a file you own while the preview showed the system's.
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

/// Where system programs live. Directories a user may add to PATH are never searched.
const SYSTEM_DIRS: &[&str] = &["/usr/bin", "/usr/sbin", "/bin", "/sbin"];

/// Ok when nobody but root could have replaced `path`; otherwise why not.
pub fn root_only(path: &Path) -> Result<()> {
    bigman_canary_helper::trust::root_only(path).map_err(anyhow::Error::msg)
}

/// The system's own copy of the program `name`, by full path: the first system
/// directory that has it, and only when root alone could have put it there.
pub fn system_program(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains('/') {
        bail!("{name:?} is not a program name");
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
        for bad in ["", "./sh", "/home/ana/sh", "../sh"] {
            assert!(system_program(bad).is_err(), "{bad}");
        }
        let e = system_program("bigman-no-such-program").unwrap_err();
        assert!(e.to_string().contains("not installed in /usr/bin"), "{e}");
        assert_eq!(
            show(&["/usr/bin/sh".into(), "-c".into(), "echo 'a b'".into()]),
            r"/usr/bin/sh -c 'echo '\''a b'\'''"
        );
    }
}
