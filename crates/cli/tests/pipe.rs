//! `bigman stop-watch | head`: a reader that stops early closes the pipe, and
//! bigman ends the way other command-line tools do then, by SIGPIPE, rather
//! than panicking with "failed printing to stdout". Hermetic: private HOME and
//! state, an empty PATH, and anything that would change this computer runs
//! only from an empty stand-in folder (bigman_core::acting).
use std::{
    os::{
        fd::{FromRawFd, OwnedFd},
        unix::process::ExitStatusExt,
    },
    process::{Command, Stdio},
};

/// A pipe whose reading end is already closed, as `head` leaves it.
fn closed_pipe() -> Stdio {
    let mut fds = [0; 2];
    assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
    drop(unsafe { OwnedFd::from_raw_fd(fds[0]) });
    Stdio::from(unsafe { OwnedFd::from_raw_fd(fds[1]) })
}

/// A scratch folder, removed when dropped.
struct Folder(std::path::PathBuf);
impl Folder {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn output_into_a_closed_pipe_ends_quietly() {
    let dir = std::env::temp_dir().join(format!("bigman-pipe-{}", std::process::id()));
    let d = Folder(dir);
    let home = d.path().join("home");
    let tools = d.path().join("tools");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&tools).unwrap();
    let script = d.path().join("install.sh");
    std::fs::write(&script, "#!/bin/sh\necho hello\n").unwrap();
    let script = script.to_str().unwrap();
    for args in [
        &["stop-watch"][..],
        &["--json", "stop-watch"],
        &["inspect", script],
        &["--json", "inspect", script],
    ] {
        let o = Command::new(env!("CARGO_BIN_EXE_bigman"))
            .args(args)
            .arg("--state")
            .arg(d.path().join("state"))
            .env_clear()
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", d.path())
            .env("PATH", &tools)
            .env("BIGMAN_TEST_STAND_INS", &tools)
            .env("BIGMAN_SOCKET", d.path().join("none.sock"))
            .stdin(Stdio::null())
            .stdout(closed_pipe())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(!err.contains("panicked"), "{args:?}: {err}");
        assert_eq!(
            o.status.signal(),
            Some(libc::SIGPIPE),
            "{args:?}: {:?} {err}",
            o.status
        );
    }
}
