use anyhow::Result;
use bigman_core::{
    checks::{canary, isolated, setup},
    ipc, model,
    platform::linux::NotifySend,
    sources,
    store::Store,
};
use bigman_daemon::{server, timeline, Daemon};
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
        eprintln!("bigmand: {}", model::clean(&format!("{e:#}")));
        std::process::exit(2);
    }
}

fn run() -> Result<()> {
    let args = Args::parse();
    let store = Store::open(args.state)?;
    // Files from Downloads and new projects are parsed in a child with memory
    // and time limits, so one that defeats a parser cannot stop this process
    // and the canary monitor in it.
    isolated::isolate_with(isolated::Limits::new(std::env::current_exe()?));
    let socket = server::bind(&match args.socket {
        Some(p) => p,
        None => ipc::socket_path()?,
    })?;
    let daemon = Arc::new(Daemon::new(store)?);
    let stop = daemon.stop.clone();
    let signal = stop.clone();
    ctrlc::set_handler(move || signal.store(true, std::sync::atomic::Ordering::Relaxed))?;
    if let Err(e) = setup::adopt_monitor_service(&daemon.store, &stop) {
        eprintln!("bigmand: {}", model::clean(&format!("{e:#}")));
    }
    let mut collectors = timeline::start(
        &daemon,
        sources::linux_sources(stop.clone()),
        Box::new(NotifySend),
        &stop,
    );
    let (store, halt) = (daemon.store.clone(), stop.clone());
    collectors.push(std::thread::spawn(move || canary::supervise(&store, &halt)));
    eprintln!("bigmand: listening on {}", socket.path.display());
    let served = server::serve(&socket, daemon.clone(), &stop);
    // Removing the socket first tells clients at once that the daemon is gone,
    // while a source finishes its current run.
    drop(socket);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for thread in collectors {
        let _ = thread.join();
    }
    // Lets the next start tell a normal stop from a crash or kill (monitor.gap).
    let _ = daemon
        .timeline
        .db
        .set_setting(sources::DAEMON_STOPPED, &model::now().to_string());
    served
}
