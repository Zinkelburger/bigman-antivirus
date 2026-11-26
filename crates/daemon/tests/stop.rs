//! Stopping is prompt: every collector checks the stop flag in its long loops,
//! and the daemon waits for them at most `STOP_WAIT` before it records the stop.
use bigman_daemon::{join_within, STOP_WAIT};
use std::{
    os::unix::{fs::DirBuilderExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

#[test]
fn a_collector_that_cannot_stop_is_left_behind_by_name() {
    let (release, wait) = mpsc::channel::<()>();
    let stuck = std::thread::Builder::new()
        .name("source stuck".into())
        .spawn(move || {
            let _ = wait.recv();
        })
        .unwrap();
    let done = std::thread::Builder::new()
        .name("source done".into())
        .spawn(|| {})
        .unwrap();
    let left = join_within(vec![done, stuck], Duration::from_millis(200));
    assert_eq!(left, ["source stuck"]);
    release.send(()).unwrap();
}

/// A cargo test binary runs bigman_core in its own process without core's
/// cfg(test), as these daemon tests do: it is still under test, so nothing
/// that changes this computer or shows something on its desktop runs from it,
/// and nothing that was running before it is signalled. Only resolved and
/// checked here; nothing is run or sent.
#[test]
fn a_test_binary_running_bigman_in_process_reaches_no_real_program() {
    use bigman_core::acting;
    assert!(acting::under_test());
    if std::env::var_os("BIGMAN_TEST_STAND_INS").is_none() {
        for program in [
            "notify-send",
            "loginctl",
            "/usr/bin/systemctl",
            "/usr/bin/pkexec",
        ] {
            let e = acting::resolve(program).unwrap_err().to_string();
            assert!(e.contains("Nothing was run"), "{e}");
        }
    }
    let e = acting::may_signal(std::os::unix::process::parent_id())
        .unwrap_err()
        .to_string();
    assert!(e.contains("was running before the test began"), "{e}");
}

/// The real bigmand, with every Linux source it runs, stops within the bound
/// after SIGTERM, a couple of seconds in, when the first runs of the slow
/// sources (the running-system check reads every process's descriptors and
/// inotify tables) are under way. Hermetic: private HOME and state, an empty
/// PATH (no tools, no notify-send), its sockets under $XDG_RUNTIME_DIR, its own
/// process group, never the real journal.
#[test]
fn bigmand_stops_promptly_while_its_sources_are_running() {
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = tempfile::Builder::new()
        .prefix("bm-stop")
        .tempdir_in(runtime)
        .unwrap();
    let root = dir.path();
    let home = root.join("home");
    std::fs::create_dir_all(home.join("Downloads")).unwrap();
    let tools = root.join("tools");
    std::fs::create_dir(&tools).unwrap();
    let state = root.join("state");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&state)
        .unwrap();
    let run = root.join("run");
    std::fs::DirBuilder::new().mode(0o700).create(&run).unwrap();
    let socket = run.join("bigmand.sock");
    let mut child = Command::new(env!("CARGO_BIN_EXE_bigmand"))
        .arg("--state")
        .arg(&state)
        .env_clear()
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("XDG_STATE_HOME", home.join(".local/state"))
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .env("XDG_RUNTIME_DIR", &run)
        .env("PATH", &tools)
        // Anything that would change this computer or show something on its
        // desktop runs only from here (bigman_core::acting).
        .env("BIGMAN_TEST_STAND_INS", &tools)
        .env("BIGMAN_SOCKET", &socket)
        .env("BIGMAN_JOURNAL_SOCKET", root.join("journal.sock"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let pid = child.id() as libc::pid_t;
    let kill_all = || unsafe {
        libc::killpg(pid, libc::SIGKILL);
    };
    let started = Instant::now();
    while !socket.exists() {
        if child.try_wait().unwrap().is_some() || started.elapsed() > Duration::from_secs(60) {
            kill_all();
            panic!("bigmand did not start: {:?}", child.wait_with_output());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_secs(2));
    let asked = Instant::now();
    unsafe { libc::kill(pid, libc::SIGTERM) };
    // STOP_WAIT for collectors, then up to 3 s for the export (off here) and
    // the stop record: the bound holds however busy the machine is.
    let bound = STOP_WAIT + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if asked.elapsed() > bound {
            kill_all();
            let _ = child.wait();
            panic!("bigmand took more than {bound:?} to stop");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status:?}");
    let mut err = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut err).unwrap();
    assert!(!err.contains("panicked"), "{err}");
    // Each collector ended on its own; none had to be left to the process exit.
    assert!(!err.contains("without waiting longer"), "{err}");
}
