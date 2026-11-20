//! Inspection in a child process. The daemon also runs the canary monitor and
//! every watch, so a file whose parsing fails badly (memory, time, a panic)
//! must stop only that one check. When the daemon names its own program with
//! `isolate_with`, `route::inspect_any` and `route::project` run each local
//! inspection as `<program> --inspect-child ...` under an address-space, CPU
//! and wall-clock limit; the child saves its report in the store and prints its
//! id. If the child dies or runs out of time, the result is a `Stopped` error
//! that callers turn into a saved "Incomplete" report saying so (the Downloads
//! watch scans the file with ClamAV as well), never a crash of the daemon. Without
//! `isolate_with` (the CLI, tests) inspections run in-process as before.
use crate::{
    model::{Report, SkipReason},
    runner::{self, Cancel},
    store::Store,
};
use anyhow::{bail, Context, Result};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::Ordering, OnceLock},
};

/// The first argument that makes a Bigman program run one inspection and exit.
pub const CHILD_ARG: &str = "--inspect-child";
/// Exit status of a child whose inspection returned an error (printed on
/// stderr), as opposed to one that was killed.
const FAILED: i32 = 3;

/// Limits for one isolated inspection.
#[derive(Debug, Clone)]
pub struct Limits {
    pub program: PathBuf,
    /// Address space, which bounds the heap: an allocation past it fails and the
    /// child stops.
    pub address_space: u64,
    pub cpu_seconds: u64,
    pub wall_seconds: u64,
}

impl Limits {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            address_space: 2 * 1024 * 1024 * 1024,
            cpu_seconds: 300,
            wall_seconds: 600,
        }
    }
}

static LIMITS: OnceLock<Limits> = OnceLock::new();

/// Runs every later local inspection in this process through `limits.program`.
pub fn isolate_with(limits: Limits) {
    let _ = LIMITS.set(limits);
}

/// What the child runs.
#[derive(Debug, Clone, Copy)]
pub enum Job {
    /// `route::inspect_any`
    Any,
    /// `route::project`
    Project,
}

impl Job {
    fn arg(self) -> &'static str {
        match self {
            Job::Any => "any",
            Job::Project => "project",
        }
    }
}

/// Runs `job` on `target` in a child when isolation is on; `None` when it is
/// off, so the caller runs it in-process.
pub(crate) fn run(
    store: &Store,
    job: Job,
    target: &str,
    label: &str,
    stop: &Cancel,
) -> Option<Result<Report>> {
    let limits = LIMITS.get()?;
    Some(run_with(limits, store, job, target, label, stop))
}

fn run_with(
    limits: &Limits,
    store: &Store,
    job: Job,
    target: &str,
    label: &str,
    stop: &Cancel,
) -> Result<Report> {
    let mut cmd = Command::new(&limits.program);
    cmd.arg(CHILD_ARG)
        .arg(job.arg())
        .arg("--state")
        .arg(&store.root)
        .arg("--")
        .arg(target)
        // Fewer malloc arenas, so the address-space limit is mostly heap.
        .env("MALLOC_ARENA_MAX", "2");
    let (address_space, cpu) = (limits.address_space, limits.cpu_seconds);
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(move || {
            for (resource, value) in [
                (libc::RLIMIT_AS, address_space),
                (libc::RLIMIT_CPU, cpu),
                (libc::RLIMIT_CORE, 0),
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
    let o = runner::run(&mut cmd, limits.wall_seconds, stop)?;
    if o.code == Some(0) {
        let id = o.stdout.trim();
        return store
            .report(id)
            .with_context(|| format!("The isolated check gave no report: {id}"));
    }
    if o.interrupted && stop.load(Ordering::Relaxed) {
        bail!("Cancelled");
    }
    if o.code == Some(FAILED) {
        bail!("{}", o.stderr.trim());
    }
    let why = if o.interrupted {
        let within = match limits.wall_seconds {
            s if s >= 120 && s % 60 == 0 => format!("{} minutes", s / 60),
            s => format!("{s} seconds"),
        };
        format!(
            "The check did not finish within {within} and was stopped. Nothing it found was kept."
        )
    } else {
        let tail: String = o
            .stderr
            .trim()
            .chars()
            .rev()
            .take(500)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let how = match o.code {
            Some(code) => format!("exit status {code}"),
            None => "stopped by a signal".into(),
        };
        format!(
            "The check stopped before it finished ({how}): it reached its limit of {} of memory or {} seconds of processor time, or failed. Nothing it found was kept.{}",
            crate::limits::size(limits.address_space),
            limits.cpu_seconds,
            if tail.is_empty() {
                String::new()
            } else {
                format!("\n{tail}")
            }
        )
    };
    Err(Stopped {
        label: label.to_string(),
        why,
    }
    .into())
}

/// An isolated inspection that a limit stopped (memory, processor time, wall
/// time) or that died. Callers that have something else to offer, such as the
/// Downloads watch's ClamAV scan, use it; `report` is the plain result.
#[derive(Debug)]
pub struct Stopped {
    /// The inspector's name, as reports show it.
    pub label: String,
    /// Which limit it reached, for the report's coverage.
    pub why: String,
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Stopped {}

impl Stopped {
    /// The saved "Incomplete" report that says which limit was reached.
    pub fn report(&self, store: &Store, target: &str) -> Result<Report> {
        let mut r = Report::new(&self.label, target);
        if Path::new(target).is_file() {
            r.sha256 = crate::checks::archive::file_digest(Path::new(target)).ok();
        }
        r.coverage
            .skip(&self.label, SkipReason::LimitReached, &self.why);
        store.save(&r)?;
        Ok(r)
    }
}

/// `result`, with a stopped inspection turned into its saved report.
pub(crate) fn settle(result: Result<Report>, store: &Store, target: &str) -> Result<Report> {
    match result {
        Err(e) => match e.downcast::<Stopped>() {
            Ok(stopped) => stopped.report(store, target),
            Err(e) => Err(e),
        },
        ok => ok,
    }
}

/// The child's side: `args` are what follows `CHILD_ARG`. Returns the exit status.
pub fn child_main(args: impl Iterator<Item = String>) -> i32 {
    let args: Vec<String> = args.collect();
    // Not an inspection: a test suite asking, before it starts, whether this
    // program honours stand-ins for pkexec and the programs root runs.
    if args == [crate::privileged::STAND_INS_PROBE] {
        return crate::privileged::answer_stand_ins_probe();
    }
    let result = (|| -> Result<String> {
        let [job, state_flag, state, dashes, target] = args.as_slice() else {
            bail!("usage: {CHILD_ARG} any|project --state DIR -- TARGET");
        };
        if state_flag != "--state" || dashes != "--" {
            bail!("usage: {CHILD_ARG} any|project --state DIR -- TARGET");
        }
        let store = Store::open(Some(PathBuf::from(state)))?;
        let stop = runner::cancel();
        #[cfg(debug_assertions)]
        test_hooks();
        let r = match job.as_str() {
            "any" => crate::checks::route::inspect_any(&store, target, &stop)?,
            "project" => crate::checks::route::project(&store, Path::new(target))?,
            other => bail!("unknown job {other}"),
        };
        Ok(r.id)
    })();
    match result {
        Ok(id) => {
            println!("{id}");
            0
        }
        Err(e) => {
            eprintln!("{}", crate::model::clean(&format!("{e:#}")));
            FAILED
        }
    }
}

/// Debug builds only: lets the daemon's tests make the child behave like a
/// parser that runs away, without a hostile file the parsers still mishandle.
#[cfg(debug_assertions)]
fn test_hooks() {
    match std::env::var("BIGMAN_TEST_INSPECT_CHILD").as_deref() {
        Ok("allocate") => {
            let mut hold: Vec<Vec<u8>> = vec![];
            loop {
                // Zeroed pages are reserved, not touched: the address-space
                // limit is reached without the memory being used.
                hold.push(vec![0u8; 64 << 20]);
            }
        }
        Ok("hang") => loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
        },
        _ => {}
    }
}
