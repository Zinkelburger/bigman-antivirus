use anyhow::Result;
use bigman_core::{
    checks::{canary, isolated, setup},
    ipc, model,
    platform::linux::NotifySend,
    policy, sources,
    store::Store,
};
use bigman_daemon::{export, server, timeline, Daemon};
use clap::Parser;
use std::{path::PathBuf, sync::Arc};

#[derive(Parser)]
#[command(version, about = "Bigman's per-user collector daemon")]
struct Args {
    /// Private state directory (defaults to $XDG_DATA_HOME/bigman).
    #[arg(long)]
    state: Option<PathBuf>,
    /// Socket path (defaults to $BIGMAN_SOCKET or $XDG_RUNTIME_DIR/bigman/bigmand.sock).
    #[arg(long)]
    socket: Option<PathBuf>,
    /// Read the policy from this file instead of /etc/bigman/policy.toml, to
    /// try one without root: it may belong to root or to you. It is enforced
    /// the same way, but every heartbeat names this path and reports the
    /// computer as not managed.
    #[arg(long, value_name = "FILE")]
    policy_path: Option<PathBuf>,
}

fn main() {
    // One inspection in a child process, started by this daemon (see run below).
    if std::env::args().nth(1).as_deref() == Some(isolated::CHILD_ARG) {
        std::process::exit(isolated::child_main(std::env::args().skip(2)));
    }
    if let Err(e) = run() {
        if let Some(running) = e.downcast_ref::<server::AlreadyRunning>() {
            eprintln!("bigmand: {running}; nothing to do.");
            return;
        }
        if let Some(running) = e.downcast_ref::<bigman_daemon::StateInUse>() {
            eprintln!("bigmand: {running}; nothing to do.");
            return;
        }
        eprintln!("bigmand: {}", model::clean(&format!("{e:#}")));
        std::process::exit(2);
    }
}

/// Keeps what this process holds close to what it uses. glibc gives busy threads
/// heaps of their own and keeps what they free: with a thread for each source and
/// request that came to 380 MB held for nothing. Two heaps are plenty here, and
/// once a minute what is free goes back to the system.
#[cfg(target_env = "gnu")]
fn give_memory_back() {
    unsafe { libc::mallopt(libc::M_ARENA_MAX, 2) };
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
        unsafe { libc::malloc_trim(0) };
    });
}
#[cfg(not(target_env = "gnu"))]
fn give_memory_back() {}

fn run() -> Result<()> {
    let args = Args::parse();
    give_memory_back();
    let store = Store::open(args.state)?;
    // One bigmand per data folder, whatever socket each was given: two would
    // collect into one store and send every export record twice. Held until
    // the process ends, so it is never left behind by a crash.
    let _one = store
        .try_lock(bigman_daemon::INSTANCE_LOCK)?
        .ok_or_else(|| bigman_daemon::StateInUse(store.root.clone()))?;
    // Files from Downloads and new projects are parsed in a child with memory
    // and time limits, so one that defeats a parser cannot stop this process
    // and the canary monitor in it.
    isolated::isolate_with(isolated::Limits::new(std::env::current_exe()?));
    let socket = server::bind(&match args.socket {
        Some(p) => p,
        None => ipc::socket_path()?,
    })?;
    let source = match args.policy_path {
        Some(p) if p.is_absolute() => policy::Source::other(p),
        Some(p) => anyhow::bail!("--policy-path needs an absolute path, not {}", p.display()),
        None => policy::Source::admin(),
    };
    let daemon = Arc::new(Daemon::with_policy(store, source)?);
    // In force before the first source runs; a change while bigmand was
    // stopped is recorded now.
    daemon.refresh_policy();
    let stop = daemon.stop.clone();
    let (signal, signalled) = (stop.clone(), daemon.clone());
    ctrlc::set_handler(move || {
        signalled
            .stop_reason
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get_or_insert("signal");
        signal.store(true, std::sync::atomic::Ordering::Relaxed)
    })?;
    if let Err(e) = setup::adopt_monitor_service(&daemon.store, &stop) {
        eprintln!("bigmand: {}", model::clean(&format!("{e:#}")));
    }
    // Read before the heartbeat source runs and records this start.
    let previous = export::previous_stop(&daemon.timeline.db);
    // `started` is queued before any source runs, so it is the first record of
    // this run in every export sink (entries left from before go out ahead of it).
    let sources = sources::linux_sources(stop.clone());
    timeline::register(&daemon, &sources);
    daemon
        .exporter
        .started(&daemon.timeline, daemon.started, previous);
    let mut collectors = timeline::start(&daemon, sources, Box::new(NotifySend), &stop);
    let (store, halt) = (daemon.store.clone(), stop.clone());
    collectors.push(
        std::thread::Builder::new()
            .name("canary monitor".into())
            .spawn(move || canary::supervise(&store, &halt))?,
    );
    collectors.push(export::start(&daemon, &stop));
    eprintln!("bigmand: listening on {}", socket.path.display());
    let served = server::serve(&socket, daemon.clone(), &stop);
    // Removing the socket first tells clients at once that the daemon is gone,
    // while a source finishes its current run.
    drop(socket);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let left = bigman_daemon::join_within(collectors, bigman_daemon::STOP_WAIT);
    if !left.is_empty() {
        eprintln!(
            "bigmand: stopping without waiting longer for {}",
            left.join(", ")
        );
    }
    // The stop is itself a record, and the sinks get one last chance at what is left.
    let reason = match &served {
        Err(_) => "error",
        Ok(()) => daemon
            .stop_reason
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .unwrap_or("signal"),
    };
    daemon
        .exporter
        .stopped(&daemon.timeline, daemon.started, reason);
    // Lets the next start tell a normal stop from a crash or kill (monitor.gap).
    let _ = daemon
        .timeline
        .db
        .set_setting(sources::DAEMON_STOPPED, &model::now().to_string());
    served
}
