use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock,
    },
    time::{Duration, Instant},
};
pub type Cancel = Arc<AtomicBool>;
pub fn cancel() -> Cancel {
    Arc::new(AtomicBool::new(false))
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub interrupted: bool,
    pub truncated: bool,
}
impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0) && !self.interrupted && !self.truncated
    }
}
/// The most of a command's output that is kept.
const KEPT: usize = 2 * 1024 * 1024;

/// Reads `input` to its end and keeps the first `KEPT` bytes; `full` is set once more
/// than that has come.
fn drain(mut input: impl Read + AsRawFd, finished: Cancel, full: Cancel) -> (Vec<u8>, bool) {
    // Nonblocking readers cannot hang forever if a descendant keeps a pipe open.
    unsafe {
        let flags = libc::fcntl(input.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(input.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
    let mut buf = [0u8; 8192];
    let mut bytes = vec![];
    let mut truncated = false;
    loop {
        match input.read(&mut buf) {
            Ok(0) => break,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if finished.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => {
                truncated = true;
                break;
            }
            Ok(n) => {
                let retain = n.min(KEPT.saturating_sub(bytes.len()));
                bytes.extend_from_slice(&buf[..retain]);
                if retain < n {
                    truncated = true;
                    full.store(true, Ordering::Relaxed);
                }
            }
        }
    }
    (bytes, truncated)
}
pub fn run(cmd: &mut Command, seconds: u64, cancel: &Cancel) -> Result<Output> {
    run_with_input(cmd, &[], seconds, cancel)
}

/// The pipe to the process `leave_nothing_running` started, once it has.
static GUARD: OnceLock<OwnedFd> = OnceLock::new();

/// From here on, no command this process runs outlives it, however it ends:
/// not when it is killed with SIGKILL, and not when an SSH connection drops.
/// Each command runs in a process group of its own, so nothing would end it
/// then. Two things do: the kernel sends the command itself SIGKILL when this
/// process goes (PR_SET_PDEATHSIG), and a small process forked here, told the
/// group of each command as it starts and ends, sees its pipe close and kills
/// the groups still running, so what a command started goes too. That process
/// is in a session of its own, holds no other file, and ends with this one.
///
/// For a command-line run that ends by itself (`bigman brief`). Call it before
/// starting threads.
pub fn leave_nothing_running() -> Result<()> {
    if GUARD.get().is_some() {
        return Ok(());
    }
    let mut fds = [0; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let (read, write) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    match unsafe { libc::fork() } {
        -1 => return Err(std::io::Error::last_os_error().into()),
        0 => end_groups_at_eof(read.as_raw_fd()),
        _ => {}
    }
    let _ = GUARD.set(write);
    Ok(())
}

/// The forked process: only async-signal-safe calls, and it never returns.
fn end_groups_at_eof(pipe: RawFd) -> ! {
    unsafe {
        libc::setsid();
        // Keep the pipe as descriptor 0 and nothing else: holding standard
        // output would keep an SSH session open.
        libc::dup2(pipe, 0);
        if libc::syscall(libc::SYS_close_range, 1u32, u32::MAX, 0u32) != 0 {
            for fd in 1..1024 {
                libc::close(fd);
            }
        }
        let mut groups = [0i32; 32];
        loop {
            let mut word = [0u8; 4];
            match libc::read(0, word.as_mut_ptr().cast(), 4) {
                4 => {
                    let group = i32::from_ne_bytes(word);
                    let (find, put) = if group > 0 { (0, group) } else { (-group, 0) };
                    if let Some(slot) = groups.iter_mut().find(|g| **g == find) {
                        *slot = put;
                    }
                }
                -1 if *libc::__errno_location() == libc::EINTR => {}
                _ => break,
            }
        }
        for group in groups.iter().filter(|g| **g > 1) {
            libc::kill(-group, libc::SIGKILL);
        }
        libc::_exit(0)
    }
}

/// Tells the guard a command's process group started (`group`) or ended
/// (`-group`).
fn tell_guard(group: i32) {
    if let Some(pipe) = GUARD.get() {
        let word = group.to_ne_bytes();
        unsafe { libc::write(pipe.as_raw_fd(), word.as_ptr().cast(), 4) };
    }
}

/// Like `run`, with `input` written to the command's standard input.
pub fn run_with_input(
    cmd: &mut Command,
    input: &[u8],
    seconds: u64,
    cancel: &Cancel,
) -> Result<Output> {
    run_inner(cmd, input, None, seconds, cancel, Group::Own, false)
}

/// Like `run`, for a listing read a part at a time: once there is more than is kept,
/// the command is stopped instead of left to write what nobody reads. The output is
/// then `truncated`, has no exit code, and may end in the middle of a line.
pub fn run_first_part(cmd: &mut Command, seconds: u64, cancel: &Cancel) -> Result<Output> {
    run_inner(cmd, &[], None, seconds, cancel, Group::Own, true)
}

/// Like `run`, but the command stays in this process's process group, so a
/// program that asks on the terminal can read it: pkexec's own text agent,
/// when `bigman` runs in a terminal with no graphical polkit agent. In a
/// process group of its own it would be stopped (SIGTTIN) on its first read
/// and wait for ever. Only the command itself is stopped on a timeout.
pub fn run_in_terminal(cmd: &mut Command, seconds: u64, cancel: &Cancel) -> Result<Output> {
    run_inner(cmd, &[], None, seconds, cancel, Group::Shared, false)
}

/// Like `run_with_input`, with standard output written to `out` in full instead of
/// returned (and capped), for binary or large output.
pub fn run_to_file(
    cmd: &mut Command,
    input: &[u8],
    out: std::fs::File,
    seconds: u64,
    cancel: &Cancel,
) -> Result<Output> {
    run_inner(cmd, input, Some(out), seconds, cancel, Group::Own, false)
}

/// The process group a command runs in: its own, or this process's.
#[derive(Clone, Copy, PartialEq)]
enum Group {
    Own,
    Shared,
}

fn run_inner(
    cmd: &mut Command,
    input: &[u8],
    out: Option<std::fs::File>,
    seconds: u64,
    cancel: &Cancel,
    group: Group,
    stop_when_full: bool,
) -> Result<Output> {
    let own_group = group == Group::Own;
    if cancel.load(Ordering::Relaxed) {
        return Ok(Output {
            code: None,
            stdout: String::new(),
            stderr: "Cancelled before start".into(),
            interrupted: true,
            truncated: false,
        });
    }
    cmd.stdin(if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    })
    .stdout(out.map_or_else(Stdio::piped, Stdio::from))
    .stderr(Stdio::piped())
    .env("LC_ALL", "C");
    if own_group {
        cmd.process_group(0);
    }
    if GUARD.get().is_some() {
        let parent = std::process::id() as i32;
        unsafe {
            cmd.pre_exec(move || {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                // This process may have gone before the line above.
                if libc::getppid() != parent {
                    libc::_exit(127);
                }
                Ok(())
            });
        }
    }
    let mut child = cmd.spawn().with_context(|| {
        format!(
            "Cannot start {:?}; install the tool or check its configuration",
            cmd.get_program()
        )
    })?;
    let pid = child.id() as i32;
    // The process group to stop, or only the command when it has none of its own.
    let target = if own_group { -pid } else { pid };
    if own_group {
        tell_guard(pid);
    }
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        // A writer thread, so a command that never reads cannot block us.
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = stdin.write_all(&input);
        });
    }
    let stdout = child.stdout.take();
    let stderr = child.stderr.take().unwrap();
    let finished = crate::runner::cancel();
    let fa = finished.clone();
    let fb = finished.clone();
    let full = crate::runner::cancel();
    let out_full = full.clone();
    let a = std::thread::spawn(move || stdout.map(|s| drain(s, fa, out_full)).unwrap_or_default());
    let b = std::thread::spawn(move || drain(stderr, fb, crate::runner::cancel()));
    let start = Instant::now();
    let mut interrupted = false;
    let mut cancellation_note = String::new();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break Some(status);
        }
        let enough = stop_when_full && full.load(Ordering::Relaxed);
        if enough
            || cancel.load(Ordering::Relaxed)
            || start.elapsed() >= Duration::from_secs(seconds)
        {
            interrupted = !enough;
            let killed = unsafe { libc::kill(target, libc::SIGKILL) };
            if killed != 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
                cancellation_note="Cancellation was requested but permission to stop the process was denied. The privileged operation may still be running; check its package-manager/service status.".into();
                break None;
            }
            break Some(child.wait()?);
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    // Reap descendants that kept pipes open or attempted to outlive the job.
    if own_group {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
        tell_guard(-pid);
    }
    if status.is_none() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    finished.store(true, Ordering::Relaxed);
    let (stdout, ta) = a.join().unwrap_or_default();
    let (stderr, tb) = b.join().unwrap_or_default();
    Ok(Output {
        code: status.and_then(|s| s.code()),
        stdout: String::from_utf8_lossy(&stdout).into(),
        stderr: format!("{}{}", String::from_utf8_lossy(&stderr), cancellation_note),
        interrupted,
        truncated: ta || tb,
    })
}
pub fn available(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| {
        std::env::split_paths(&p).any(|d| {
            let p = d.join(name);
            p.is_file() && {
                use std::os::unix::fs::PermissionsExt;
                p.metadata()
                    .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            }
        })
    })
}
/// The `bigman` CLI binary. Service units, native-host manifests and the detached
/// monitor must name it even when the caller is the daemon or the desktop app,
/// which are installed next to it.
pub fn bigman_executable() -> Result<std::path::PathBuf> {
    let current = std::env::current_exe()?;
    if current.file_name().is_some_and(|n| n == "bigman") {
        return Ok(current);
    }
    sibling_executable("bigman")
}
/// A Bigman binary installed next to the running one, or else found on PATH.
pub fn sibling_executable(name: &str) -> Result<std::path::PathBuf> {
    let sibling = std::env::current_exe()?.with_file_name(name);
    if sibling.is_file() {
        return Ok(sibling);
    }
    std::env::var_os("PATH")
        .and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(name))
                .find(|p| p.is_file())
        })
        .with_context(|| format!("Cannot find {name} next to this program or on PATH"))
}
/// Start a long-running process in its own session and reap it in the background.
/// Used for the monitor and for desktop tools; bounded jobs use `run`.
pub fn spawn_detached(cmd: &mut Command) -> Result<()> {
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("Cannot start {:?}", cmd.get_program()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
/// A parser is exposed only to its input and system runtime. No home or network.
pub fn parser_command(tool: &str, args: &[&str], input: &std::path::Path) -> Result<Command> {
    isolated(tool, args, Some(input))
}

/// A parser isolated like `parser_command` that reads its input from stdin, for
/// data that is part of a larger file (a .deb member), so it need not be copied.
pub fn stream_parser_command(tool: &str, args: &[&str]) -> Result<Command> {
    isolated(tool, args, None)
}

fn isolated(tool: &str, args: &[&str], input: Option<&std::path::Path>) -> Result<Command> {
    if !available("bwrap") {
        anyhow::bail!("bwrap is required to isolate {tool}; external parsing skipped");
    }
    let executable = ["/usr/bin", "/usr/local/bin"]
        .iter()
        .map(|d| std::path::Path::new(d).join(tool))
        .find(|p| p.is_file())
        .context(format!(
            "Install {tool} under /usr/bin or /usr/local/bin for isolated parsing"
        ))?;
    let mut c = Command::new("bwrap");
    c.args([
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--setenv",
        "PATH",
        "/usr/bin:/usr/local/bin:/bin",
        "--setenv",
        "HOME",
        "/tmp",
        "--tmpfs",
        "/",
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    for p in ["/bin", "/lib", "/lib64"] {
        if std::path::Path::new(p).exists() {
            c.args(["--ro-bind", p, p]);
        }
    }
    c.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"]);
    if let Some(input) = input {
        c.arg("--ro-bind").arg(input).arg("/input.pdf");
    }
    c.args(["--chdir", "/tmp", "--"]).arg(executable).args(args);
    if input.is_some() {
        c.arg("/input.pdf");
    }
    unsafe {
        c.pre_exec(|| {
            for (resource, value) in [
                (libc::RLIMIT_CPU, 25),
                (libc::RLIMIT_AS, 1024 * 1024 * 1024),
                (libc::RLIMIT_FSIZE, 64 * 1024 * 1024),
                (libc::RLIMIT_NOFILE, 128),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: value,
                    rlim_max: value,
                };
                if libc::setrlimit(resource, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    Ok(c)
}

pub fn process_budget() -> Result<libc::rlim_t> {
    use std::os::unix::fs::MetadataExt;
    let uid = unsafe { libc::getuid() };
    let mut count = 0;
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
            && entry.metadata().is_ok_and(|m| m.uid() == uid)
        {
            if let Ok(tasks) = std::fs::read_dir(entry.path().join("task")) {
                count += tasks.count() as u64;
            }
        }
    }
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe { libc::getrlimit(libc::RLIMIT_NPROC, &mut limit) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok((count + 128).min(limit.rlim_cur))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A command that would write for ever ends as soon as there is enough to read.
    #[test]
    fn the_first_part_of_a_long_listing_does_not_wait_for_the_rest() {
        let start = std::time::Instant::now();
        let out = super::run_first_part(
            std::process::Command::new("yes").arg("an entry"),
            60,
            &super::cancel(),
        )
        .unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(50));
        assert!(out.truncated && !out.interrupted);
        assert_eq!(out.stdout.len(), super::KEPT);
        // One that ends by itself is whole, with its exit code.
        let out = super::run_first_part(
            std::process::Command::new("echo").arg("one"),
            60,
            &super::cancel(),
        )
        .unwrap();
        assert_eq!((out.stdout.as_str(), out.ok()), ("one\n", true));
    }
    #[test]
    fn timeout_kills_job() {
        let r = run(Command::new("sleep").arg("5"), 0, &cancel()).unwrap();
        assert!(r.interrupted);
    }
    #[test]
    fn captures_nonzero_without_claiming_success() {
        let r = run(
            Command::new("sh").args(["-c", "echo evidence; echo problem >&2; exit 2"]),
            2,
            &cancel(),
        )
        .unwrap();
        assert_eq!(r.code, Some(2));
        assert!(r.stdout.contains("evidence"));
        assert!(!r.ok());
    }
}
