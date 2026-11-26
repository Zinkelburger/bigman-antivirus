//! What /proc says about the process behind an access. Read as soon as the
//! event arrives; a process that already exited leaves only its PID.
use crate::{trust, Reader};
use std::{collections::HashSet, fs, io::Read, os::unix::fs::MetadataExt, path::Path};

const CMDLINE_MAX: u64 = 4096;
const PARENTS_MAX: usize = 6;
/// How much of /proc/PID/maps is read, and how many executable mappings are
/// looked at, before the rest counts as not checked.
const MAPS_MAX: u64 = 1024 * 1024;
const MAPPINGS_MAX: usize = 4096;
/// How many reasons are listed; one is enough to decide.
const PROBLEMS_MAX: usize = 4;

/// The file behind a mapping or a path: which inode, and who may change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inode {
    pub dev: u64,
    pub ino: u64,
    pub uid: u32,
    pub mode: u32,
}

impl From<fs::Metadata> for Inode {
    fn from(m: fs::Metadata) -> Self {
        Self {
            dev: m.dev(),
            ino: m.ino(),
            uid: m.uid(),
            mode: m.mode(),
        }
    }
}

/// Why some code the process runs may not be root's, from /proc: a debugger
/// attached, or an executable mapping (its program, a library, anything
/// loaded with LD_PRELOAD, LD_LIBRARY_PATH or a module path, or code run from
/// a mount namespace of its own) that is not the root-only file at its path on
/// this computer. Empty when all of it is. Code written into the process's
/// memory without a file, or a script an interpreter reads, is not seen.
pub fn user_code(proc: &Path, pid: u32) -> Vec<String> {
    let dir = proc.join(pid.to_string());
    let text = |name: &str, max| {
        read_small(&dir.join(name), max)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    };
    let (status, maps) = (text("status", 16 * 1024), text("maps", MAPS_MAX));
    if maps.is_empty() {
        return vec!["its memory map could not be read".into()];
    }
    // map_files gives the file actually mapped, whatever its path says or
    // whichever mount namespace the process sees; reading it needs CAP_SYS_ADMIN.
    code_problems(
        &status,
        &maps,
        |range| {
            fs::metadata(dir.join("map_files").join(range))
                .ok()
                .map(Inode::from)
        },
        |path| {
            let at = fs::metadata(path).ok().map(Inode::from)?;
            Some((at, trust::root_only(path)))
        },
    )
}

/// [`user_code`] over the text of /proc/PID/status and maps. `mapped` gives
/// the file a mapping (named by its address range) really is; `host` gives
/// the file at a path on this computer, if any, and the root-only rule's
/// verdict on it.
///
/// The path is the one the process sees, which a process in a mount namespace
/// of its own chooses, and root looks it up here. So why the file at it fails
/// is said only when it is the file mapped, which the process already has;
/// any other file, or none, gets one sentence, and the watcher learns nothing
/// about places it cannot look into itself.
fn code_problems(
    status: &str,
    maps: &str,
    mapped: impl Fn(&str) -> Option<Inode>,
    host: impl Fn(&Path) -> Option<(Inode, Result<(), String>)>,
) -> Vec<String> {
    let mut problems = vec![];
    if let Some(tracer) = status_field(status, "TracerPid").filter(|t| *t != "0") {
        problems.push(format!("a debugger (process {tracer}) is attached to it"));
    }
    let mut seen = HashSet::new();
    let mut looked = 0;
    for line in maps.lines() {
        if problems.len() >= PROBLEMS_MAX {
            break;
        }
        // "start-end perms offset dev inode   path": the path is the rest.
        let mut rest = line;
        let mut fields = [""; 5];
        for f in &mut fields {
            rest = rest.trim_start();
            let end = rest.find(' ').unwrap_or(rest.len());
            *f = &rest[..end];
            rest = &rest[end..];
        }
        let path = rest.trim_start();
        let [range, perms, ..] = fields;
        if !perms.contains('x') || !path.starts_with('/') || !seen.insert(path) {
            continue;
        }
        looked += 1;
        if looked > MAPPINGS_MAX {
            problems.push("it maps too much code to check".into());
            break;
        }
        let (name, deleted) = match path.strip_suffix(" (deleted)") {
            Some(name) => (name, true),
            None => (path, false),
        };
        let problem = match mapped(range) {
            None => Some(format!("{name} could not be checked")),
            // Replaced since it started, as a package update does: the old
            // file must still have been root's alone.
            Some(m) if deleted => (m.uid != 0 || m.mode & 0o022 != 0)
                .then(|| format!("it runs a deleted file, {name}, that was not root's")),
            Some(m) => match host(Path::new(name)) {
                Some((h, verdict)) if (h.dev, h.ino) == (m.dev, m.ino) => {
                    verdict.err().map(|why| format!("it runs {name}: {why}"))
                }
                _ => Some(format!(
                    "it runs a file that is not the one at {name} on this computer"
                )),
            },
        };
        problems.extend(problem);
    }
    problems
}

fn read_small(path: &Path, max: u64) -> Option<Vec<u8>> {
    let mut out = vec![];
    fs::File::open(path)
        .ok()?
        .take(max)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

fn status_field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
        .map(str::trim)
}

/// The start time (field 22) from /proc/PID/stat. The name field may hold
/// spaces and parentheses, so fields are counted after its last ')'.
pub fn start_time(proc: &Path, pid: u32) -> Option<u64> {
    let stat = read_small(&proc.join(pid.to_string()).join("stat"), 4096)?;
    let stat = String::from_utf8_lossy(&stat);
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// The user name for a UID from /etc/passwd, else from the name service.
pub fn user_name(uid: u32) -> Option<String> {
    let mut buf = vec![0 as libc::c_char; 16 * 1024];
    let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out = std::ptr::null_mut();
    let r = unsafe { libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut out) };
    if r != 0 || out.is_null() {
        return None;
    }
    Some(
        unsafe { std::ffi::CStr::from_ptr(pwd.pw_name) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Describes `pid`. `show_exe_for` is the watching user: the executable path,
/// command line, parents and code check are only included for that user's
/// own processes. For another account's, the name, user and login user are,
/// which is what /proc shows anyone when it hides other users' processes.
pub fn describe(proc: &Path, pid: u32, show_exe_for: u32) -> Reader {
    let dir = proc.join(pid.to_string());
    let status = read_small(&dir.join("status"), 16 * 1024)
        .map(|s| String::from_utf8_lossy(&s).into_owned())
        .unwrap_or_default();
    let uid = status_field(&status, "Uid")
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok());
    let login_uid = read_small(&dir.join("loginuid"), 32)
        .and_then(|s| String::from_utf8_lossy(&s).trim().parse::<u32>().ok())
        .filter(|u| *u != u32::MAX);
    let own = uid == Some(show_exe_for);
    let cmdline = own
        .then(|| read_small(&dir.join("cmdline"), CMDLINE_MAX))
        .flatten()
        .map(|c| {
            c.split(|b| *b == 0)
                .filter(|a| !a.is_empty())
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let exe = own
        .then(|| fs::read_link(dir.join("exe")).ok())
        .flatten()
        .map(|p| p.to_string_lossy().into_owned());
    let mut parents = vec![];
    let mut parent: Option<u32> = status_field(&status, "PPid")
        .and_then(|p| p.parse().ok())
        .filter(|_| own);
    while let Some(ppid) = parent.filter(|p| *p > 0 && parents.len() < PARENTS_MAX) {
        let s = read_small(&proc.join(ppid.to_string()).join("status"), 16 * 1024)
            .map(|s| String::from_utf8_lossy(&s).into_owned())
            .unwrap_or_default();
        let name = status_field(&s, "Name").unwrap_or("?");
        parents.push(format!("{name} ({ppid})"));
        parent = status_field(&s, "PPid").and_then(|p| p.parse().ok());
    }
    Reader {
        pid,
        uid,
        user: uid.and_then(user_name),
        login_uid,
        name: status_field(&status, "Name")
            .unwrap_or_default()
            .to_string(),
        exe,
        cmdline,
        start_time: start_time(proc, pid),
        parents,
        user_code: own.then(|| user_code(proc, pid)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_this_process() {
        let me = unsafe { libc::getuid() };
        let r = describe(Path::new("/proc"), std::process::id(), me);
        assert_eq!(r.uid, Some(me));
        assert!(r.exe.is_some());
        assert!(!r.cmdline.is_empty());
        assert!(r.start_time.is_some());
        assert!(!r.parents.is_empty());
        let hidden = describe(Path::new("/proc"), std::process::id(), me + 1);
        assert!(
            hidden.exe.is_none() && hidden.cmdline.is_empty() && hidden.parents.is_empty(),
            "another user's view must not show the exe, command line or parents: {hidden:?}"
        );
        assert_eq!((hidden.uid, hidden.user_code), (Some(me), None));
        // Without CAP_SYS_ADMIN the mapped files cannot be checked, which
        // never counts as clean.
        let code = r.user_code.unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert!(
                !code.is_empty() && code[0].ends_with("could not be checked"),
                "{code:?}"
            );
        }
    }

    fn inode(ino: u64, uid: u32, mode: u32) -> Inode {
        Inode {
            dev: 41,
            ino,
            uid,
            mode,
        }
    }

    const MAPS: &str = "\
55d0c0000000-55d0c0001000 r--p 00000000 00:27 100 /usr/bin/nautilus
55d0c0001000-55d0c0100000 r-xp 00001000 00:27 100 /usr/bin/nautilus
7f0000000000-7f0000100000 r-xp 00000000 00:27 200 /usr/lib64/libgtk-4.so.1
7f0000200000-7f0000300000 rw-p 00000000 00:00 0
7f0000300000-7f0000301000 r-xp 00000000 00:00 0 [vdso]
";

    #[test]
    fn code_from_root_only_files_is_clean() {
        let host = |p: &Path| {
            let at = match p.to_str().unwrap() {
                "/usr/bin/nautilus" => inode(100, 0, 0o755),
                _ => inode(200, 0, 0o755),
            };
            Some((at, Ok(())))
        };
        let mapped = |range: &str| {
            Some(if range.starts_with("55d0") {
                inode(100, 0, 0o755)
            } else {
                inode(200, 0, 0o755)
            })
        };
        assert!(code_problems("TracerPid:\t0\n", MAPS, mapped, host).is_empty());
    }

    #[test]
    fn code_a_user_could_have_supplied_is_named() {
        let root_only = |_: &Path| Some((inode(100, 0, 0o755), Ok(())));
        let same = |_: &str| Some(inode(100, 0, 0o755));
        // A debugger attached.
        let p = code_problems("TracerPid:\t4242\n", "", same, root_only);
        assert_eq!(p, ["a debugger (process 4242) is attached to it"]);
        // A library from a folder you own (LD_PRELOAD, LD_LIBRARY_PATH, a module).
        let preload =
            format!("{MAPS}7f1000000000-7f1000001000 r-xp 00000000 00:27 9 /home/u/.cache/x.so\n");
        let host = |p: &Path| {
            let verdict = if p.starts_with("/home") {
                Err(format!("{} is not owned by root", p.display()))
            } else {
                Ok(())
            };
            Some((inode(100, 0, 0o755), verdict))
        };
        let p = code_problems("", &preload, same, host);
        assert_eq!(
            p,
            ["it runs /home/u/.cache/x.so: /home/u/.cache/x.so is not owned by root"]
        );
        // The path is a system file, but what is mapped is another file: one
        // bound over it in a mount namespace of the process's own.
        let p = code_problems("", MAPS, |_| Some(inode(999, 1000, 0o755)), root_only);
        assert_eq!(
            p[0],
            "it runs a file that is not the one at /usr/bin/nautilus on this computer"
        );
        // Deleted since it started: fine when root owned it, not otherwise.
        let deleted = "7f0000000000-7f0000100000 r-xp 00000000 00:27 200 /usr/lib64/libglib-2.0.so.0 (deleted)\n";
        assert!(code_problems("", deleted, |_| Some(inode(5, 0, 0o755)), root_only).is_empty());
        assert_eq!(
            code_problems("", deleted, |_| Some(inode(5, 1000, 0o755)), root_only),
            ["it runs a deleted file, /usr/lib64/libglib-2.0.so.0, that was not root's"]
        );
        // Not readable: not clean.
        assert_eq!(
            code_problems("", deleted, |_| None, root_only),
            ["/usr/lib64/libglib-2.0.so.0 could not be checked"]
        );
    }

    /// The path in /proc/PID/maps is the one the process sees: a process in a
    /// mount namespace of its own (`unshare -Urm`, then a tmpfs over
    /// /home/bob) can map its own file at any path it likes. The helper looks
    /// that path up as root on this computer, so saying why the file there
    /// fails would tell the watcher whether a file exists in a folder it
    /// cannot open, and who owns it. Every file other than the one mapped
    /// gets the same sentence.
    #[test]
    fn what_is_at_a_path_the_process_named_is_not_told() {
        let mine = |_: &str| Some(inode(100, 1000, 0o755));
        let maps = "7f0000000000-7f0000100000 r-xp 00000000 00:27 100 /home/bob/.ssh/id_ed25519\n";
        let same =
            "it runs a file that is not the one at /home/bob/.ssh/id_ed25519 on this computer";
        // Bob's file, in his folder closed to others: not the file mapped.
        let bobs = |p: &Path| {
            Some((
                inode(7, 1001, 0o600),
                Err(format!(
                    "{} is not owned by root (it belongs to uid 1001)",
                    p.display()
                )),
            ))
        };
        assert_eq!(code_problems("", maps, mine, bobs), [same]);
        // A file of root's there, and no file at all.
        let roots = |_: &Path| Some((inode(8, 0, 0o644), Ok(())));
        assert_eq!(code_problems("", maps, mine, roots), [same]);
        assert_eq!(code_problems("", maps, mine, |_| None), [same]);
    }

    #[test]
    fn reads_the_start_time_past_a_name_with_parentheses() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("7")).unwrap();
        let fields: Vec<String> = (3..=22).map(|n| n.to_string()).collect();
        std::fs::write(
            d.path().join("7/stat"),
            format!("7 (a) b) (c) {}\n", fields.join(" ")),
        )
        .unwrap();
        assert_eq!(start_time(d.path(), 7), Some(22));
    }

    #[test]
    fn a_vanished_process_leaves_only_its_pid() {
        let d = tempfile::tempdir().unwrap();
        let r = describe(d.path(), 99, 0);
        assert_eq!(
            r,
            Reader {
                pid: 99,
                ..Reader::default()
            }
        );
    }
}
