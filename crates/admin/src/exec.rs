//! Performing the steps as root. Files are written by this program, never by
//! a shell: a new file is created next to the old one with O_EXCL and
//! O_NOFOLLOW, filled, made root's with mode 0644 and renamed into place, in a
//! folder only root can change.
use crate::{plan::Step, system::command};
use std::{
    ffi::CString,
    fs,
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

/// How the steps run: as root, folders and files must be root's alone; the
/// debug-only test mode (stand-ins, not root) skips that one check, since
/// nothing it writes is root's.
pub struct Exec {
    pub check: fn(&Path) -> Result<(), String>,
    pub chown_root: bool,
}

impl Exec {
    pub fn as_root() -> Self {
        Self {
            check: |p| bigman_canary_helper::trust::root_only(p),
            chown_root: true,
        }
    }
}

/// Puts back what a caller can hand this program besides its arguments and
/// environment, before anything runs. pkexec passes on the caller's resource
/// limits and ignored signals, and every program root runs inherits them: a
/// file-size limit of a few bytes, with SIGXFSZ ignored, makes dnf, usermod
/// or a file this program writes fail part way, after the approver saw a
/// change that would complete. File size, CPU time, memory and data size go
/// back to unlimited (as root; as anyone else up to the hard limit), open
/// files to at least 1024, the stack to at least 8 MiB, and every ignored
/// signal but SIGPIPE (which Rust ignores itself and resets for each child) to
/// its default.
///
/// Raising a hard limit needs CAP_SYS_RESOURCE, which root lacks in most
/// containers and some sandboxes. As root, a limit still lowered afterwards is
/// the error: the caller refuses to change anything rather than run the steps
/// under it.
pub fn reset_inherited(root: bool) -> Result<(), String> {
    let get = |resource| {
        let mut lim = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        (unsafe { libc::getrlimit(resource, &mut lim) } == 0).then_some(lim)
    };
    for resource in UNLIMITED {
        if let Some(mut lim) = get(resource) {
            if root {
                lim.rlim_max = libc::RLIM_INFINITY;
            }
            lim.rlim_cur = lim.rlim_max;
            unsafe { libc::setrlimit(resource, &lim) };
        }
    }
    if let Some(mut lim) = get(libc::RLIMIT_NOFILE) {
        if root {
            // The kernel's own default hard limit.
            lim.rlim_max = lim.rlim_max.max(4096);
        }
        lim.rlim_cur = lim.rlim_cur.max(lim.rlim_max.min(1024));
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lim) };
    }
    // The stack: at least the usual 8 MiB, never unlimited (which changes
    // where programs map memory). This program's own stack is already set;
    // the programs it runs get this one.
    if let Some(mut lim) = get(libc::RLIMIT_STACK) {
        if root {
            lim.rlim_max = lim.rlim_max.max(STACK);
        }
        lim.rlim_cur = lim.rlim_cur.max(lim.rlim_max.min(STACK));
        unsafe { libc::setrlimit(libc::RLIMIT_STACK, &lim) };
    }
    for signal in 1..=libc::SIGRTMAX() {
        if [libc::SIGKILL, libc::SIGSTOP, libc::SIGPIPE].contains(&signal) {
            continue;
        }
        let mut now: libc::sigaction = unsafe { std::mem::zeroed() };
        let ok = unsafe { libc::sigaction(signal, std::ptr::null(), &mut now) } == 0;
        if ok && now.sa_sigaction == libc::SIG_IGN {
            unsafe { libc::signal(signal, libc::SIG_DFL) };
        }
    }
    match root {
        true => still_lowered(get),
        false => Ok(()),
    }
}

/// The stack root's programs get at least: the usual default.
const STACK: libc::rlim_t = 8 * 1024 * 1024;

/// The limits root runs its steps without.
const UNLIMITED: [libc::__rlimit_resource_t; 4] = [
    libc::RLIMIT_FSIZE,
    libc::RLIMIT_CPU,
    libc::RLIMIT_AS,
    libc::RLIMIT_DATA,
];

/// As root after [`reset_inherited`]: an error naming every limit that is
/// still below what root runs its steps with.
fn still_lowered(
    get: impl Fn(libc::__rlimit_resource_t) -> Option<libc::rlimit>,
) -> Result<(), String> {
    let mut low = vec![];
    for (resource, name) in
        UNLIMITED
            .into_iter()
            .zip(["file size", "CPU time", "memory", "data size"])
    {
        if get(resource).is_some_and(|l| l.rlim_cur != libc::RLIM_INFINITY) {
            low.push(name);
        }
    }
    if get(libc::RLIMIT_NOFILE).is_some_and(|l| l.rlim_cur < 1024) {
        low.push("open files");
    }
    if get(libc::RLIMIT_STACK).is_some_and(|l| l.rlim_cur < STACK) {
        low.push("stack size");
    }
    match low.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "bigman-admin was started with a lower limit on {} than root runs with, and cannot raise it here, so it changed nothing: a step could have stopped part way. Run it again from a session without that limit.",
            low.join(", ")
        )),
    }
}

fn short(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    if text.len() > 2000 {
        let mut end = 2000;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &text[..end])
    } else {
        text.to_string()
    }
}

fn parent(path: &Path) -> Result<&Path, String> {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| format!("{} has no folder", path.display()))
}

fn chown_root(path: &Path) -> Result<(), String> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    if unsafe { libc::lchown(c.as_ptr(), 0, 0) } != 0 {
        return Err(format!(
            "Cannot make {} root's: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

impl Exec {
    fn write(&self, path: &Path, content: &str) -> Result<(), String> {
        let dir = parent(path)?;
        (self.check)(dir)?;
        let name = path
            .file_name()
            .ok_or_else(|| format!("{} has no file name", path.display()))?;
        let temp: PathBuf = dir.join(format!(".{}.bigman-new", name.to_string_lossy()));
        let _ = fs::remove_file(&temp);
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o644)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)
            .map_err(|e| format!("Cannot create {}: {e}", temp.display()))?;
        let done = (|| {
            f.write_all(content.as_bytes())
                .and_then(|_| f.sync_all())
                .map_err(|e| format!("Cannot write {}: {e}", temp.display()))?;
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o644))
                .map_err(|e| e.to_string())?;
            if self.chown_root {
                chown_root(&temp)?;
            }
            fs::rename(&temp, path).map_err(|e| format!("Cannot replace {}: {e}", path.display()))
        })();
        if done.is_err() {
            let _ = fs::remove_file(&temp);
        }
        done
    }

    fn make_dir(&self, path: &Path) -> Result<(), String> {
        let mut at = PathBuf::new();
        for part in path.components() {
            at.push(part);
            match at.symlink_metadata() {
                Ok(m) if m.is_dir() => (self.check)(&at)?,
                Ok(_) => return Err(format!("{} is not a folder", at.display())),
                Err(_) => {
                    fs::DirBuilder::new()
                        .mode(0o755)
                        .create(&at)
                        .map_err(|e| format!("Cannot create {}: {e}", at.display()))?;
                    if self.chown_root {
                        chown_root(&at)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), String> {
        (self.check)(parent(path)?)?;
        match path.symlink_metadata() {
            Err(_) => Ok(()),
            Ok(m) if m.is_dir() => Err(format!("{} is a folder", path.display())),
            Ok(_) => {
                fs::remove_file(path).map_err(|e| format!("Cannot delete {}: {e}", path.display()))
            }
        }
    }

    fn remove_dir(&self, path: &Path) -> Result<(), String> {
        (self.check)(parent(path)?)?;
        match fs::remove_dir(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) if e.raw_os_error() == Some(libc::ENOTEMPTY) => Ok(()),
            Err(e) => Err(format!("Cannot delete {}: {e}", path.display())),
        }
    }

    fn run(&self, argv: &[String]) -> Result<(), String> {
        let (program, args) = argv.split_first().ok_or("A step with no program")?;
        let o = command(Path::new(program))
            .args(args)
            .output()
            .map_err(|e| format!("Cannot run {program}: {e}"))?;
        if !o.status.success() {
            let mut why = format!("{} exited with {}", argv.join(" "), o.status);
            for part in [short(&o.stderr), short(&o.stdout)] {
                if !part.is_empty() {
                    why.push('\n');
                    why.push_str(&part);
                }
            }
            return Err(why);
        }
        Ok(())
    }

    /// Performs the steps in order and stops at the first that fails: Ok with
    /// how many ran, or how many ran before the one that failed, and why.
    pub fn steps(&self, steps: &[Step]) -> Result<usize, (usize, String)> {
        for (n, step) in steps.iter().enumerate() {
            // Unit tests never change this computer: a step that would run a
            // real program (firewall-cmd asks polkit even as the person) or
            // touch a file outside the temporary folder is refused instead.
            #[cfg(test)]
            if let Err(why) = test_may_perform(step) {
                return Err((n, why));
            }
            let done = match step {
                Step::Run(argv) => self.run(argv),
                Step::Write { path, content } => self.write(path, content),
                Step::Remove(p) => self.remove(p),
                Step::MakeDir(p) => self.make_dir(p),
                Step::RemoveDir(p) => self.remove_dir(p),
            };
            done.map_err(|e| (n, e))?;
        }
        Ok(steps.len())
    }
}

/// What a unit test may perform: `false`/`true` and files under the
/// temporary folder; nothing else on this computer.
#[cfg(test)]
fn test_may_perform(step: &Step) -> Result<(), String> {
    let temp = std::env::temp_dir();
    let ok = match step {
        Step::Run(argv) => argv.first().is_some_and(|p| {
            ["/usr/bin/false", "/bin/false", "/usr/bin/true", "/bin/true"].contains(&p.as_str())
                || Path::new(p).starts_with(&temp)
        }),
        Step::Write { path, .. } => path.starts_with(&temp),
        Step::Remove(p) | Step::MakeDir(p) | Step::RemoveDir(p) => p.starts_with(&temp),
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "unit tests never perform {step:?} on this computer"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    #[test]
    fn unit_tests_cannot_change_this_computer() {
        let (n, why) = Exec {
            check: |_| Ok(()),
            chown_root: false,
        }
        .steps(&[Step::Run(vec![
            "/usr/bin/firewall-cmd".into(),
            "--permanent".into(),
            "--zone=public".into(),
            "--remove-port=1025-65535/tcp".into(),
        ])])
        .unwrap_err();
        assert_eq!(n, 0);
        assert!(why.contains("never perform"), "{why}");
        assert!(test_may_perform(&Step::Remove("/etc/sysctl.d/90-bigman.conf".into())).is_err());
    }

    fn mine() -> Exec {
        Exec {
            check: |_| Ok(()),
            chown_root: false,
        }
    }

    #[test]
    fn files_are_replaced_whole_and_links_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("etc/sysctl.d/90-x.conf");
        let steps = vec![
            Step::MakeDir(d.path().join("etc/sysctl.d")),
            Step::Write {
                path: file.clone(),
                content: "a = 1\n".into(),
            },
        ];
        assert_eq!(mine().steps(&steps), Ok(2));
        assert_eq!(fs::read_to_string(&file).unwrap(), "a = 1\n");
        assert_eq!(file.metadata().unwrap().mode() & 0o7777, 0o644);
        assert_eq!(
            d.path().join("etc").metadata().unwrap().mode() & 0o777,
            0o755
        );
        // A link at the path is replaced, and what it pointed at is untouched.
        let target = d.path().join("target");
        fs::write(&target, "keep").unwrap();
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        mine().steps(&steps[1..]).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        assert!(!file.symlink_metadata().unwrap().file_type().is_symlink());
        // Removing it, a missing file, and an empty and a full folder.
        let dir = d.path().join("etc/sysctl.d");
        let rm = vec![
            Step::Remove(file.clone()),
            Step::Remove(file.clone()),
            Step::RemoveDir(d.path().join("etc")),
            Step::RemoveDir(dir.clone()),
        ];
        assert_eq!(mine().steps(&rm), Ok(4));
        assert!(!file.exists() && !dir.exists() && d.path().join("etc").exists());
    }

    #[test]
    fn a_failing_step_stops_the_rest_and_says_why() {
        let d = tempfile::tempdir().unwrap();
        let after = d.path().join("after");
        let fail = if Path::new("/usr/bin/false").exists() {
            "/usr/bin/false"
        } else {
            "/bin/false"
        };
        let steps = vec![
            Step::Run(vec![fail.into()]),
            Step::Write {
                path: after.clone(),
                content: String::new(),
            },
        ];
        let (n, why) = mine().steps(&steps).unwrap_err();
        assert_eq!(n, 0);
        assert!(why.contains("exited with"), "{why}");
        assert!(!after.exists());
        // A folder anyone can change is refused before anything is written there.
        let open = d.path().join("open");
        fs::create_dir(&open).unwrap();
        fs::set_permissions(&open, fs::Permissions::from_mode(0o777)).unwrap();
        let strict = Exec {
            check: |p| bigman_canary_helper::trust::root_only(p),
            chown_root: false,
        };
        let w = vec![Step::Write {
            path: open.join("x"),
            content: String::new(),
        }];
        assert!(strict.steps(&w).is_err());
        assert!(!open.join("x").exists());
    }

    #[test]
    fn root_refuses_when_a_lowered_limit_could_not_be_raised() {
        // Root without CAP_SYS_RESOURCE (a container, a sandbox) cannot raise
        // a hard limit its caller lowered: run under prlimit --fsize=16:16
        // through pkexec, dnf died of SIGXFSZ half way through hook-install.
        let unlimited = libc::rlimit {
            rlim_cur: libc::RLIM_INFINITY,
            rlim_max: libc::RLIM_INFINITY,
        };
        let files = libc::rlimit {
            rlim_cur: 1024,
            rlim_max: 4096,
        };
        let ok = |r| {
            Some(if r == libc::RLIMIT_NOFILE {
                files
            } else {
                unlimited
            })
        };
        assert_eq!(still_lowered(ok), Ok(()));
        // A stack below the usual 8 MiB that could not be raised either.
        let small_stack = |r| {
            Some(if r == libc::RLIMIT_STACK {
                libc::rlimit {
                    rlim_cur: 512 * 1024,
                    rlim_max: 512 * 1024,
                }
            } else {
                ok(r).unwrap()
            })
        };
        let why = still_lowered(small_stack).unwrap_err();
        assert!(why.contains("limit on stack size than"), "{why}");
        let sixteen = |r| {
            Some(match r {
                libc::RLIMIT_FSIZE => libc::rlimit {
                    rlim_cur: 16,
                    rlim_max: 16,
                },
                libc::RLIMIT_NOFILE => libc::rlimit {
                    rlim_cur: 3,
                    rlim_max: 3,
                },
                _ => unlimited,
            })
        };
        let why = still_lowered(sixteen).unwrap_err();
        assert!(
            why.contains("file size, open files") && why.contains("changed nothing"),
            "{why}"
        );
        // Not root: nothing to refuse, the steps here are a test's stand-ins.
        assert_eq!(reset_inherited(false), Ok(()));
    }
}
