//! `bigman brief`: the command around `bigman_core::checks::brief`.
use anyhow::{Context, Result};
use bigman_core::{
    checks::brief::{alert, assess, gather, mark_alerted, recognise, render, State},
    model,
    runner::{self, Cancel},
    store::Store,
};
use std::{
    path::PathBuf,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

/// Where root's record is, so the timer and a person over SSH share one.
const ROOT_STATE: &str = "/var/lib/bigman";
/// How long to wait for another brief, such as the timer's, to finish.
const WAIT: Duration = Duration::from_secs(30);

#[derive(clap::Args)]
pub struct Args {
    /// A program of yours that sends a message: it gets the subject as its one
    /// argument and the body on standard input. Run only for new findings on
    /// the list in docs/servers.md, once each; a send that fails is tried again
    /// by the next brief. As root it must belong to root and be writable by
    /// nobody else.
    #[arg(long, value_name = "PATH", conflicts_with_all = ["no_save", "recognise"])]
    alert_command: Option<PathBuf>,
    /// Leave Bigman's own record as it is: the next brief compares with the
    /// same earlier one, and counts the same findings as new.
    #[arg(long, conflicts_with = "recognise")]
    no_save: bool,
    /// Say you recognise the findings of a brief you read, by the ID it
    /// printed. Refused if they are not the same any more. For the server's
    /// owner; an AI agent should ask first.
    #[arg(long, value_name = "ID")]
    recognise: Option<String>,
}

/// The machine to read: this one. A debug build takes a folder made to look
/// like one instead, for tests.
fn machine_root() -> PathBuf {
    if cfg!(debug_assertions) {
        if let Some(root) = std::env::var_os("BIGMAN_TEST_BRIEF_ROOT") {
            return root.into();
        }
    }
    "/".into()
}

/// Sets `stop` when whoever reads the output is gone. An SSH connection that
/// drops without a terminal sends no signal; only the pipe closes.
fn stop_when_unread(stop: &Cancel) {
    let stop = stop.clone();
    std::thread::spawn(move || loop {
        let mut out = libc::pollfd {
            fd: 1,
            events: 0,
            revents: 0,
        };
        unsafe { libc::poll(&mut out, 1, 250) };
        if out.revents & (libc::POLLERR | libc::POLLHUP) != 0 {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        if out.revents != 0 {
            return; // Not something that can be watched.
        }
    });
}

pub fn run(args: &Args, state: Option<PathBuf>, json: bool) -> Result<i32> {
    let root = unsafe { libc::geteuid() } == 0;
    if root {
        // The programs a brief runs come from the system's own folders first,
        // whatever the caller's PATH says.
        std::env::set_var(
            "PATH",
            "/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/sbin:/usr/local/bin:/snap/bin",
        );
    }
    runner::leave_nothing_running()?;
    gather::step_aside();
    let stop = runner::cancel();
    let signal = stop.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    stop_when_unread(&stop);

    let command = args
        .alert_command
        .as_deref()
        .map(alert::checked)
        .transpose()?;
    let state = state.or_else(|| {
        (root && std::env::var_os("XDG_DATA_HOME").is_none()).then(|| ROOT_STATE.into())
    });
    let store = Store::open(state)?;
    let started = Instant::now();
    let _lock = loop {
        if let Some(lock) = store.try_lock("brief.lock")? {
            break lock;
        }
        if started.elapsed() > WAIT || stop.load(Ordering::Relaxed) {
            anyhow::bail!("Another brief is still running; try again in a minute.");
        }
        std::thread::sleep(Duration::from_millis(200));
    };

    let mut lost = None;
    let before = match State::load(&store) {
        Ok(state) => state,
        Err(e) => {
            lost = Some(format!("{e:#}"));
            None
        }
    };
    let mut facts = gather::gather(
        &gather::Machine::new(machine_root(), &stop),
        before.as_ref(),
    );
    if stop.load(Ordering::Relaxed) {
        eprintln!("Bigman: stopped before the brief was finished; nothing was recorded or sent.");
        return Ok(2);
    }
    if let Some(why) = &lost {
        facts.gaps.push(model::Skipped {
            what: "What changed since the last brief".into(),
            why: model::SkipReason::Unreadable,
            detail: format!("the earlier record could not be read ({why}); it was put aside, and what is here now is a new starting point"),
        });
    }
    let (mut brief, mut state) = assess(before.as_ref(), &facts);

    if let Some(id) = &args.recognise {
        let n = recognise(&mut state, &brief, id)?;
        state.save(&store)?;
        crate::write_stdout(format_args!(
            "Recorded: you recognise {n} finding{}. Later briefs list {} again only if something differs.\n",
            if n == 1 { "" } else { "s" },
            if n == 1 { "it" } else { "them" }
        ));
        return Ok(0);
    }
    if !args.no_save {
        if lost.is_some() {
            State::set_aside(&store)?;
        }
        state
            .save(&store)
            .context("Cannot save the record of this brief")?;
    }
    let mut unsent = false;
    if let Some(command) = &command {
        let new = |n: usize| format!("{n} new finding{}", if n == 1 { "" } else { "s" });
        brief.alerts = Some(match alert::message(&brief) {
            None => "nothing new to send".into(),
            Some((subject, body, keys)) => match alert::send(command, &subject, &body, &stop) {
                Ok(()) => {
                    mark_alerted(&mut state, &keys);
                    state.save(&store)?;
                    format!("sent for {}", new(keys.len()))
                }
                Err(e) => {
                    unsent = true;
                    format!(
                        "NOT sent for {}: {}; the next brief tries again",
                        new(keys.len()),
                        model::clean(&format!("{e:#}"))
                    )
                }
            },
        });
    }
    let out = if json {
        render::json(&brief) + "\n"
    } else {
        render::text(&brief)
    };
    crate::write_stdout(format_args!("{out}"));
    Ok(if unsent { 2 } else { brief.exit_code() })
}
