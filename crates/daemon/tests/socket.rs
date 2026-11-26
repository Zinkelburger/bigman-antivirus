//! What a client can and cannot do to the daemon over its socket: one that
//! stops reading is ended rather than buffered for without limit, running out
//! of descriptors refuses clients for a moment instead of ending the daemon,
//! and a second bigmand on the same data folder does not run beside the first.
use bigman_core::{
    ipc::{
        client::Client, read_frame, write_frame, ClientFrame, Live, Request, Response, ServerFrame,
    },
    model::Sample,
    runner,
    store::Store,
};
use bigman_daemon::{server, Daemon};
use std::{
    io::BufReader,
    os::unix::{fs::DirBuilderExt, net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};

fn runtime_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from),
        )
        .unwrap()
}

/// A daemon serving in this process, with no sources running.
struct Served {
    daemon: Arc<Daemon>,
    path: PathBuf,
    stop: runner::Cancel,
    thread: Option<std::thread::JoinHandle<anyhow::Result<()>>>,
}

impl Served {
    fn new(dir: &Path, write_timeout: Duration) -> Served {
        let store = Store::open(Some(dir.join("state"))).unwrap();
        let socket = server::bind(&dir.join("run/bigmand.sock")).unwrap();
        let path = socket.path.clone();
        let daemon = Arc::new(Daemon::new(store).unwrap());
        let stop = runner::cancel();
        let (served, halt) = (daemon.clone(), stop.clone());
        let thread =
            std::thread::spawn(move || server::serve_with(&socket, served, &halt, write_timeout));
        Served {
            daemon,
            path,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn samples(n: usize, at: u64) -> Vec<Sample> {
    (0..n)
        .map(|i| Sample {
            at: at + i as u64,
            iface: format!("eth{i}"),
            rx: 1234.5,
            tx: 678.9,
        })
        .collect()
}

/// Subscribes on a new connection and reads the first push, the open count,
/// which comes once the subscription is registered.
fn subscribed(path: &Path) -> (UnixStream, BufReader<UnixStream>) {
    let stream = UnixStream::connect(path).unwrap();
    let mut writer = stream.try_clone().unwrap();
    write_frame(
        &mut writer,
        &ClientFrame {
            id: 1,
            request: Request::Subscribe {
                events: true,
                samples: true,
            },
        },
    )
    .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let first: ServerFrame = read_frame(&mut reader).unwrap().unwrap();
    assert!(
        matches!(first.response, Response::Live(Live::Attention(_))),
        "{first:?}"
    );
    (stream, reader)
}

/// Publishes `count` pushes no faster than a subscriber's own forwarding
/// takes them, so the timeline's backlog never fills: what piles up is what
/// waits to be written to a client that does not read.
fn publish(daemon: &Daemon, count: usize) {
    for i in 0..count {
        daemon
            .timeline
            .publish(Live::Samples(samples(50, i as u64 * 100)));
        if i % 50 == 49 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn a_subscriber_that_stops_reading_falls_behind_instead_of_queueing_without_limit() {
    let dir = runtime_dir("bm-sock");
    let served = Served::new(dir.path(), server::WRITE_TIMEOUT);
    let (stream, mut reader) = subscribed(&served.path);
    // The window stops reading (frozen, or its process stopped) while
    // samples keep arriving: more than the backlog a subscriber may have.
    publish(&served.daemon, 9_000);
    // When it reads again it finds the subscription ended as fallen behind,
    // not every push kept for it in the daemon's memory.
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut pushes = 0;
    let ended = loop {
        match read_frame::<ServerFrame>(&mut reader) {
            Ok(Some(ServerFrame {
                response: Response::Live(_),
                ..
            })) => pushes += 1,
            Ok(Some(ServerFrame {
                response: Response::Error(e),
                ..
            })) => break Some(e.message),
            Ok(Some(other)) => panic!("unexpected {other:?}"),
            Ok(None) | Err(_) => break None,
        }
    };
    let ended = ended
        .unwrap_or_else(|| panic!("all {pushes} pushes were kept for a client that did not read"));
    assert!(ended.contains("fell behind"), "{ended}");
    assert!(pushes < 9_000, "{pushes}");
}

#[test]
fn a_client_that_never_reads_is_dropped_after_the_write_timeout() {
    let dir = runtime_dir("bm-sock");
    let served = Served::new(dir.path(), Duration::from_secs(1));
    let (stream, mut reader) = subscribed(&served.path);
    // About 2 MB: more than the socket holds, fewer pushes than the backlog.
    publish(&served.daemon, 600);
    std::thread::sleep(Duration::from_secs(4));
    // The daemon gave up writing and closed the connection: reading now
    // gets what was in the socket, then the end.
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut pushes = 0;
    let end = loop {
        match read_frame::<ServerFrame>(&mut reader) {
            Ok(Some(_)) => pushes += 1,
            Ok(None) => break Ok(()),
            // A frame cut off by the timeout reads as an incomplete line.
            Err(e) if e.to_string().contains("truncated") || e.to_string().contains("EOF") => {
                break Ok(())
            }
            Err(e) => break Err(e),
        }
    };
    assert!(
        end.is_ok(),
        "the connection is still open after {pushes} pushes: {end:?}"
    );
    assert!(pushes < 600, "{pushes}");
    // The daemon still serves others.
    let mut client = Client::connect_to(&served.path).unwrap();
    assert!(matches!(
        client.request(Request::Health).unwrap(),
        Response::Health(_)
    ));
}

/// The real bigmand, hermetic as in stop.rs: private HOME and state, an
/// empty PATH (no tools, no notify-send) that is also its stand-in folder, so
/// a program that acts on the computer is refused rather than found by full
/// path, sockets under $XDG_RUNTIME_DIR, its own process group, never the
/// real journal.
struct Bigmand {
    child: Child,
}

impl Bigmand {
    fn spawn(root: &Path, state: &Path, socket: &Path, nofile: Option<u64>) -> Bigmand {
        let home = root.join("home");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        let tools = root.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(state)
            .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_bigmand"));
        command
            .arg("--state")
            .arg(state)
            .arg("--socket")
            .arg(socket)
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("XDG_RUNTIME_DIR", root)
            .env("PATH", &tools)
            .env("BIGMAN_TEST_STAND_INS", &tools)
            .env("BIGMAN_JOURNAL_SOCKET", root.join("journal.sock"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some(limit) = nofile {
            unsafe {
                command.pre_exec(move || {
                    let l = libc::rlimit {
                        rlim_cur: limit,
                        rlim_max: limit,
                    };
                    if libc::setrlimit(libc::RLIMIT_NOFILE, &l) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        Bigmand {
            child: command.spawn().unwrap(),
        }
    }

    /// Waits for the socket; panics with the daemon's output if it exits first.
    fn wait_for(&mut self, socket: &Path) {
        let started = Instant::now();
        while !socket.exists() {
            if self.child.try_wait().unwrap().is_some()
                || started.elapsed() > Duration::from_secs(60)
            {
                panic!("bigmand did not start: {}", self.output());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Its exit status, waiting up to `within`.
    fn exited_within(&mut self, within: Duration) -> Option<std::process::ExitStatus> {
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return Some(status);
            }
            if started.elapsed() > within {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stops it and returns what it wrote to stderr.
    fn output(&mut self) -> String {
        let pid = self.child.id() as libc::pid_t;
        if self.child.try_wait().unwrap().is_none() {
            unsafe { libc::kill(pid, libc::SIGTERM) };
            if self.exited_within(Duration::from_secs(20)).is_none() {
                unsafe { libc::killpg(pid, libc::SIGKILL) };
            }
        }
        let _ = self.child.wait();
        let mut err = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut err);
        }
        err
    }
}

impl Drop for Bigmand {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            unsafe { libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

#[test]
fn running_out_of_descriptors_refuses_clients_for_a_moment_and_the_daemon_carries_on() {
    let dir = runtime_dir("bm-fd");
    let root = dir.path();
    let socket = root.join("run/bigmand.sock");
    let mut daemon = Bigmand::spawn(root, &root.join("state"), &socket, Some(128));
    daemon.wait_for(&socket);
    // A client that leaks connections (or many at once) takes every
    // descriptor the daemon may have.
    let mut held = vec![];
    for _ in 0..400 {
        match UnixStream::connect(&socket) {
            Ok(s) => held.push(s),
            Err(_) => break,
        }
    }
    std::thread::sleep(Duration::from_secs(2));
    drop(held);
    std::thread::sleep(Duration::from_secs(1));
    if let Some(status) = daemon.exited_within(Duration::ZERO) {
        panic!("bigmand ended ({status:?}): {}", daemon.output());
    }
    let mut client = Client::connect_to(&socket).unwrap();
    assert!(matches!(
        client.request(Request::Health).unwrap(),
        Response::Health(_)
    ));
    let err = daemon.output();
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn a_second_bigmand_on_the_same_data_folder_does_not_run() {
    let dir = runtime_dir("bm-two");
    let root = dir.path();
    let state = root.join("state");
    let (first_socket, second_socket) =
        (root.join("one/bigmand.sock"), root.join("two/bigmand.sock"));
    let mut first = Bigmand::spawn(root, &state, &first_socket, None);
    first.wait_for(&first_socket);
    // Another start with the same data folder and its own socket (another
    // BIGMAN_SOCKET, or --socket): two daemons would write one store and
    // send every record twice.
    let mut second = Bigmand::spawn(root, &state, &second_socket, None);
    let status = second.exited_within(Duration::from_secs(30));
    let err = second.output();
    assert!(status.is_some(), "the second bigmand kept running: {err}");
    assert!(err.contains("already"), "{err}");
    assert!(!second_socket.exists());
    // The first one carries on.
    assert!(first.exited_within(Duration::ZERO).is_none());
    let mut client = Client::connect_to(&first_socket).unwrap();
    assert!(matches!(
        client.request(Request::Health).unwrap(),
        Response::Health(_)
    ));
}
