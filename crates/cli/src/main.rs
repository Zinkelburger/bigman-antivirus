use anyhow::{bail, Context, Result};
use bigman_core::{
    checks::{
        self, canary, changes, disposable, doctor, hardening, inspect, integrations, inventory,
        packages, pdf, route, scan, setup, shell,
    },
    ipc::{self, client::Client},
    model::{self, Report},
    platform, runner, store, usage,
};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use std::{
    io::{IsTerminal, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use store::Store;

mod brief;

// Every print in this file goes through `write_stdout`: `bigman stop-watch | head`
// closes the pipe early, and std's own macros panic then.
macro_rules! print {
    ($($arg:tt)*) => { write_stdout(format_args!($($arg)*)) };
}
macro_rules! println {
    () => { write_stdout(format_args!("\n")) };
    ($($arg:tt)*) => { write_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}

/// Writes to standard output. A reader that stopped early ends bigman the way
/// it ends other command-line tools, by SIGPIPE; any other failure to write is
/// an error, exit 2.
fn write_stdout(text: std::fmt::Arguments) {
    if let Err(e) = std::io::stdout().write_fmt(text) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            unsafe {
                libc::signal(libc::SIGPIPE, libc::SIG_DFL);
                libc::raise(libc::SIGPIPE);
            }
        }
        eprintln!("Bigman: cannot write the output: {e}");
        std::process::exit(2);
    }
}

#[derive(Parser)]
#[command(
    version,
    about = "Deterministic Linux security companion. No AI, no automatic malware verdicts."
)]
struct Cli {
    #[arg(long, global = true)]
    state: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Commands>,
}
#[derive(Subcommand)]
enum Commands {
    /// Open the desktop app.
    Gui,
    Doctor,
    /// A server's state on one short page, for you or an AI agent over SSH: new
    /// findings, what changed, logins, containers and updates (docs/servers.md).
    Brief(brief::Args),
    /// Editor and browser extensions, AI skills, MCP servers, tools installed
    /// with npm, pip, pipx, uv or cargo, and the packages your projects lock:
    /// what a package list does not have. Reads files only.
    Inventory {
        /// Say whether this is here, and where: NAME or NAME@VERSION. Exits 1
        /// when it is, 0 when not, 2 when not in what could be read.
        #[arg(long, value_name = "NAME[@VERSION]")]
        find: Option<String>,
        /// Compare all of it with public lists of malicious packages and
        /// extensions. Downloads the lists (about 55 MB, at most once a day);
        /// nothing about this computer is sent.
        #[arg(long, conflicts_with_all = ["find", "cyclonedx"])]
        check: bool,
        /// With --check: use the lists already downloaded.
        #[arg(long, requires = "check")]
        offline: bool,
        /// Print a CycloneDX 1.6 document, for a scanner or an asset list.
        #[arg(long, conflicts_with = "find")]
        cyclonedx: bool,
    },
    /// Passwords and tokens in plain files: git, package and cloud tools, shell
    /// history and start-up files, AI tools and projects' .env files. Says where
    /// and what kind, never the value; nothing is sent anywhere.
    Secrets,
    /// Settings you could change to harden this computer. With an id, shows
    /// exactly what would change; nothing changes without --apply.
    Harden {
        /// A suggestion id from the list.
        id: Option<String>,
        /// Make the change (polkit asks for an administrator password when needed).
        #[arg(long, requires = "id", conflicts_with_all = ["undo", "keep", "suggest_again"])]
        apply: bool,
        /// Put back a change Bigman made.
        #[arg(long, requires = "id", conflicts_with_all = ["keep", "suggest_again"])]
        undo: bool,
        /// Stop suggesting this change; nothing on the computer changes.
        #[arg(long, requires = "id", conflicts_with = "suggest_again")]
        keep: bool,
        /// Suggest a kept change again.
        #[arg(long, requires = "id")]
        suggest_again: bool,
        /// With --apply (or --undo): the fingerprint the preview printed. A
        /// change made as root is made only as that preview showed it.
        #[arg(long, value_name = "FINGERPRINT")]
        expect: Option<String>,
    },
    Inspect {
        target: String,
    },
    /// Inspect a file, folder or HTTPS URL with the inspector that fits it.
    Check {
        target: String,
    },
    Packages {
        path: PathBuf,
    },
    PackagePolicy {
        path: PathBuf,
        #[arg(long)]
        apply: bool,
    },
    Scan {
        path: Option<PathBuf>,
        #[arg(long)]
        notify: bool,
    },
    Pdf {
        path: PathBuf,
    },
    /// Download ClamAV signatures into Bigman's private folder now.
    Update {
        /// As the daily timer runs it: only when signature updates are on
        /// (Setup, or the organization's policy) and none ran in the last day,
        /// so bigmand's own daily download and the timer never both download.
        #[arg(long)]
        scheduled: bool,
    },
    Sandbox {
        report: String,
        #[arg(long)]
        approve_sha256: String,
    },
    /// The files that start programs or decide how you log in, compared with
    /// the list you said you recognise.
    Changes {
        /// Say you recognise the startup files a report listed: the report ID.
        /// Refused if anything changed since that list was made.
        #[arg(long, value_name = "REPORT_ID")]
        accept_baseline: Option<String>,
    },
    /// Installed skills and plugins for Claude Code, OpenCode and Codex: what each
    /// runs without asking, what it pre-approves, and whether you recognise it.
    Skills {
        /// Say you recognise the version a report listed: the report ID and the
        /// item's number (from the list) or key.
        #[arg(long, num_args = 2, value_names = ["REPORT_ID", "ITEM"])]
        approve: Option<Vec<String>>,
        /// Take back that you recognise a skill or plugin, by its key. The
        /// version you recognised before comes back if there was one.
        #[arg(long, value_name = "KEY")]
        revoke: Option<String>,
    },
    /// The running system looked at more than one way: processes, kernel modules
    /// and sockets that one view shows and another does not, programs running from
    /// memory or deleted files, packet access, BPF programs, and who watches your
    /// credential folders.
    Running {
        /// Say you recognise a row, pinned to what it is now: the report ID and
        /// the row's number (from the list) or key.
        #[arg(long, num_args = 2, value_names = ["REPORT_ID", "ROW"])]
        known: Option<Vec<String>>,
        /// Take back that you recognise a row, by its key. What you recognised
        /// before comes back if there was something.
        #[arg(long, value_name = "KEY")]
        forget: Option<String>,
        /// List every row with its number, key and pinned details.
        #[arg(long)]
        rows: bool,
    },
    /// Stop one of your programs and watch for a minute for anything that starts
    /// it again. Without a process ID, lists your programs. Bigman never stops a
    /// program unless you ask, and shows what it will do first.
    StopWatch {
        /// The process ID from the list.
        pid: Option<u32>,
        /// Stop it and watch (asks it to stop with SIGTERM; never forces it).
        #[arg(long)]
        apply: bool,
        /// Start a program stopped earlier again: the Stop and watch report's ID.
        #[arg(long, value_name = "REPORT_ID", conflicts_with = "pid")]
        again: Option<String>,
        /// With --apply: the fingerprint the preview printed. A
        /// change made as root is made only as that preview showed it.
        #[arg(long, value_name = "FINGERPRINT")]
        expect: Option<String>,
    },
    /// Open a shell in a disposable Podman container that holds a copy of a folder
    /// or file and nothing else from this computer. The container and the copy are
    /// deleted when the shell exits.
    Try {
        path: PathBuf,
        /// No network inside the container.
        #[arg(long)]
        offline: bool,
        /// A port inside the container to reach at 127.0.0.1 on this computer.
        #[arg(long = "port")]
        ports: Vec<u16>,
        /// The image's full name, instead of the one picked from the project files.
        #[arg(long)]
        image: Option<String>,
        /// Root inside the container, to install system packages. An escape would
        /// then act as your account.
        #[arg(long)]
        root: bool,
        /// Start without asking.
        #[arg(long, short)]
        yes: bool,
        /// Wait for Enter before exiting, so a window the app opened stays readable.
        #[arg(long, hide = true)]
        pause: bool,
        /// What to run instead of a shell, after --.
        #[arg(last = true)]
        command: Vec<String>,
    },
    /// What a project folder could run on open (IDE tasks, direnv, devcontainers,
    /// git hooks and filters, AI-tool settings, instruction files, CI workflows) and
    /// whether its own code runs fetched or decoded text. Give a GitHub, GitLab,
    /// Codeberg or Bitbucket repository URL to read it before cloning.
    RepoCheck {
        /// A project folder, or a repository URL such as https://github.com/OWNER/REPO.
        path: String,
    },
    /// Non-registry sources, missing integrity hashes and install hooks in a
    /// lockfile (npm, Yarn, pnpm, Bun, Cargo).
    Lockfile {
        path: PathBuf,
        /// An older copy: report only what the change adds.
        #[arg(long)]
        against: Option<PathBuf>,
    },
    /// Where packages come from: apt, dnf, zypper, pacman, Flatpak and Nix sources,
    /// judged on signatures, HTTPS, key scope and priority over the distribution.
    PackageSources,
    /// Check packages before npm, pip, cargo and the like install them, by a
    /// line in your shell's startup file: on, off, status.
    Guard {
        #[command(subcommand)]
        command: Option<GuardCommands>,
    },
    /// Pending security updates for installed packages, from your distribution's
    /// own security data (Fedora, Debian, Arch). Shows the update command; never runs it.
    Advisories {
        /// Download the security data again even if it is less than a day old.
        #[arg(long)]
        refresh: bool,
        /// Use cached data only; report incomplete if it is too old.
        #[arg(long)]
        offline: bool,
    },
    History {
        report: Option<String>,
    },
    Canary {
        #[command(subcommand)]
        command: CanaryCommands,
    },
    Watch,
    Quarantine {
        report: String,
        index: usize,
    },
    Restore {
        id: String,
    },
    Quarantined,
    Audit {
        tool: String,
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    Yara {
        rules: PathBuf,
        target: PathBuf,
    },
    Setup {
        tool: String,
        #[arg(long)]
        apply: bool,
        /// With --apply: the fingerprint the preview printed. A
        /// change made as root is made only as that preview showed it.
        #[arg(long, value_name = "FINGERPRINT")]
        expect: Option<String>,
    },
    Services {
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        remove: bool,
    },
    NativeHost,
    /// Let the browser extension use Bigman: always in Firefox, and in Chrome and
    /// Chromium too when given the extension's ID from chrome://extensions.
    NativeInstall {
        extension_id: Option<String>,
    },
    /// Called by the opt-in package-manager hooks (as root): preview a transaction's
    /// receipt in Bigman before it runs. Every failure lets the transaction continue.
    #[command(hide = true)]
    Receipt {
        /// dnf only: record one incoming package (full NEVRA, repo id, location, action).
        #[arg(long, num_args = 4, value_names = ["NEVRA", "REPO", "LOCATION", "ACTION"])]
        stage: Option<Vec<String>>,
        /// Build the preview and wait for Continue or Abort.
        #[arg(long)]
        preview: bool,
        /// dnf, apt or pacman.
        #[arg(long)]
        manager: Option<String>,
    },
    /// What gets used: views and buttons in the app, commands you and AI agents
    /// ran, and which findings interrupted. Kept only on this computer, and only
    /// after --on. With --json, a summary to hand to a model.
    Usage {
        /// Start keeping the log.
        #[arg(long, conflicts_with = "off")]
        on: bool,
        /// Stop adding to it. What is there stays until you delete the file.
        #[arg(long)]
        off: bool,
        /// How many days back to add up.
        #[arg(long, default_value_t = 30)]
        days: u64,
    },
    /// Query the bigmand collector daemon.
    Daemon {
        #[command(subcommand)]
        command: DaemonCommands,
    },
    /// Send Bigman's records to the system journal or a file, for a log
    /// collector such as a Wazuh agent (docs/export.md).
    Export {
        #[command(subcommand)]
        command: ExportCommands,
    },
    /// Settings an organization fixes in /etc/bigman/policy.toml
    /// (docs/organizations.md).
    Policy {
        #[command(subcommand)]
        command: PolicyCommands,
    },
}
#[derive(Subcommand)]
enum GuardCommands {
    /// Show (or with --apply, make) the change to your shell's startup files.
    On {
        #[arg(long)]
        apply: bool,
        /// Days a release has to be out before npm may install it, with an npm
        /// that cannot wait itself (before 11.10). 0 for no wait [default: 3].
        #[arg(long, value_name = "DAYS")]
        wait: Option<u32>,
    },
    /// Show (or with --apply, make) the change that takes it out again.
    Off {
        #[arg(long)]
        apply: bool,
    },
    /// Whether it is on, where, and how old the list is.
    Status,
    /// Download the list of malicious packages again if it is a day old.
    Refresh,
    /// A package of yours has the name of a listed one: npm:NAME, pypi:NAME.
    Allow { package: String },
    /// Take that back.
    Disallow { package: String },
    /// What the shell line runs before an install.
    #[command(hide = true)]
    Check {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        words: Vec<String>,
    },
}

#[derive(Subcommand)]
enum PolicyCommands {
    /// Validate a policy file exactly as bigmand would, and print what it
    /// would lock. Exits 0 when it would be in force with nothing ignored, 2
    /// otherwise.
    Check {
        file: PathBuf,
        /// Skip the test that the file and every folder above it belong to
        /// root and cannot be written by group or others: for a file still in
        /// a repository. bigmand never skips it.
        #[arg(long)]
        skip_ownership: bool,
    },
    /// The policy in force on this computer, and why a file that is there is
    /// not used. Exits 1 when a policy file is there but not (wholly) in force.
    Status,
}
#[derive(Subcommand)]
enum ExportCommands {
    /// What is sent and where, and each sink's position and last error.
    Status,
    /// Sample records, one per kind, exactly as the sinks write them.
    Sample,
    /// Send one record marked as a test through every sink that is on.
    Test,
    /// Show the change to what is sent and where; nothing changes without --apply.
    Set {
        /// The system journal (recommended for organizations).
        #[arg(long, value_parser = ["on", "off"])]
        journald: Option<String>,
        /// A JSON-lines file: a path, `default` (~/.local/state/bigman/export/events.jsonl) or `off`.
        #[arg(long, value_name = "PATH|default|off")]
        file: Option<String>,
        /// Leave out timeline entries below this severity.
        #[arg(long, value_parser = ["info", "review", "high"])]
        min_severity: Option<String>,
        /// `none` leaves each entry's evidence out of its record.
        #[arg(long, value_parser = ["full", "none"])]
        evidence: Option<String>,
        /// Seconds between heartbeats (60 to 86400).
        #[arg(long)]
        heartbeat_secs: Option<u64>,
        /// Make the change.
        #[arg(long)]
        apply: bool,
    },
}
#[derive(Subcommand)]
enum DaemonCommands {
    /// Show whether bigmand answers on its socket.
    Status,
    /// Stop bigmand: the Downloads and project watches, Activity and Network
    /// collection and the daily updates check, until it is started again.
    Stop,
    /// Timeline entries, newest first.
    Events {
        /// Only the last N hours.
        #[arg(long, default_value_t = 24)]
        hours: u64,
        /// Only these sources (network, listener, receipt, denial, scan, canary, ...).
        #[arg(long = "source")]
        sources: Vec<String>,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Print entries as the daemon records them, until interrupted.
    Follow,
    /// Current connections of your programs, and every listening program.
    Network,
    /// Bytes each program moved over TCP, most first.
    Traffic {
        /// Only the last N minutes.
        #[arg(long, default_value_t = 60)]
        minutes: u64,
    },
    /// What each live source can and cannot read.
    Sources,
    /// One install receipt: what a package transaction installed and ran.
    Receipt { id: String },
}
#[derive(Subcommand)]
enum CanaryCommands {
    /// Generate a local decoy, start monitoring and verify an actual read event.
    Arm {
        path: Option<PathBuf>,
        /// Skip login service setup; monitor until logout/reboot or an explicit stop.
        #[arg(long)]
        session_only: bool,
        #[command(flatten)]
        responses: ResponseArgs,
    },
    /// Replace what happens when a decoy is touched (all flags off: log and notify only).
    Respond {
        id: String,
        #[command(flatten)]
        responses: ResponseArgs,
    },
    /// A decoy's access log, newest first: when, what, which process, what ran.
    Log {
        id: String,
    },
    /// Show (or with --apply, make) the change that installs the optional root
    /// helper naming the process behind each access.
    Helper {
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        remove: bool,
        /// With --apply: the fingerprint the preview printed. A
        /// change made as root is made only as that preview showed it.
        #[arg(long, value_name = "FINGERPRINT")]
        expect: Option<String>,
    },
    /// Start monitoring existing tokens without creating another file.
    Start {
        #[arg(long)]
        session_only: bool,
    },
    /// Stop the monitor and remove its login service, preserving decoys and history.
    Stop {
        #[arg(long)]
        session_only: bool,
    },
    Create {
        path: PathBuf,
        #[arg(long)]
        hosted_url: Option<String>,
    },
    List,
    Test {
        id: String,
    },
    Disarm {
        id: String,
    },
}
/// "2026-11-10 14:03:22" in local time.
fn local_time(seconds: u64) -> String {
    let t = seconds as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return seconds.to_string();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}
/// What happens when a decoy is touched, beyond logging and a notification.
#[derive(clap::Args)]
struct ResponseArgs {
    /// Lock every session of yours.
    #[arg(long)]
    lock_screen: bool,
    /// End every session and program of yours, the monitor included (needs the helper).
    #[arg(long)]
    log_out: bool,
    /// Turn NetworkManager networking off.
    #[arg(long)]
    network_off: bool,
    /// Kill the process that touched the decoy (needs the helper).
    #[arg(long)]
    kill_reader: bool,
    /// Lock your local account when your account touched it (needs the helper).
    #[arg(long)]
    lock_account: bool,
    /// Run this executable with the event in BIGMAN_* environment variables.
    #[arg(long)]
    script: Option<PathBuf>,
}
impl From<ResponseArgs> for canary::Responses {
    fn from(a: ResponseArgs) -> Self {
        Self {
            lock_screen: a.lock_screen,
            log_out: a.log_out,
            network_off: a.network_off,
            kill_reader: a.kill_reader,
            lock_account: a.lock_account,
            script: a.script,
        }
    }
}
fn output(r: &Report, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(r)?);
    } else {
        println!("{}", r.text());
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Bigman: {}", model::clean(&e.to_string()));
        std::process::exit(2);
    }
}
/// `bigman stop-watch` with no process ID: your programs, and why any is refused.
fn programs_text(list: &[bigman_core::checks::respawn::Program]) -> String {
    let mut out = String::from("Your programs. Stop one and watch with: bigman stop-watch PID\n\n");
    for p in list {
        let unit = p
            .unit
            .as_deref()
            .map(|u| format!("  [{u}]"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{:>8}  {}{unit}\n          {}\n",
            p.pid, p.name, p.command
        ));
        if let Some(why) = &p.refused {
            out.push_str(&format!("          Not offered: {why}\n"));
        }
    }
    out
}

/// After a preview of a change made as root: how to make exactly that change.
fn print_expect(p: &bigman_core::actions::ActionPlan) {
    if let Some(f) = &p.fingerprint {
        println!("\nThis is made as root, only as shown here: run the same command with --apply --expect={f}");
    }
}

/// Applies `action` as the preview whose fingerprint `expect` is. A change made
/// as root and asked for without one is not made: its preview is printed with
/// the fingerprint to pass, so what runs is always what was read.
fn apply_as_previewed(
    action: &bigman_core::actions::Action,
    store: &Store,
    stop: &bigman_core::runner::Cancel,
    expect: Option<&str>,
) -> Result<bigman_core::actions::ActionOutcome> {
    use bigman_core::{actions, privileged::PREVIEW_FIRST};
    match actions::apply_previewed(action, store, stop, expect) {
        Err(e) if expect.is_none() && e.to_string() == PREVIEW_FIRST => {
            let p = actions::preview(action, store)?;
            println!("{}\n\n{}", p.title, p.summary);
            if !p.facts.is_empty() {
                println!();
            }
            for f in &p.facts {
                println!("{}: {}", f.label, f.value);
            }
            println!(
                "\n{}:\n{}",
                p.details_label.as_deref().unwrap_or("Exactly what changes"),
                p.details
            );
            bail!(
                "{PREVIEW_FIRST}\nTo make exactly the change above, run the same command again with --expect={}",
                p.fingerprint.unwrap_or_default()
            )
        }
        other => other,
    }
}

/// The command as typed, without its arguments: "harden", "canary list".
fn command_name(matches: &clap::ArgMatches) -> String {
    let mut names = vec![];
    let mut at = matches;
    while let Some((name, inner)) = at.subcommand() {
        names.push(name);
        at = inner;
    }
    names.join(" ")
}

/// Enters a command someone ran in the usage log, if it is kept: its name and
/// whether an AI agent ran it, never its arguments. Commands that programs run
/// (the browser, timers, services) are left out.
fn note_command(store: &Store, command: &Option<Commands>, name: String) {
    if name.is_empty()
        || matches!(
            command,
            Some(
                Commands::NativeHost
                    | Commands::Watch
                    | Commands::Usage { .. }
                    | Commands::Update { scheduled: true }
            )
        )
    {
        return;
    }
    let by = usage::agent(|v| std::env::var(v).ok()).unwrap_or("you");
    // The log is a convenience: failing to write it never fails the command.
    let _ = usage::add(
        store,
        &[usage::UsageEntry {
            at: model::now(),
            by: by.into(),
            kind: usage::UsageKind::Command,
            name,
        }],
    );
}

/// `note_command` for `bigman brief`, whose record is elsewhere for root: the
/// usage log is the one `bigman usage` reads, and no folder is made for one
/// that was never turned on. The timer's own runs are left out.
fn note_brief(state: Option<PathBuf>, command: &Option<Commands>, name: String) {
    // systemd sets this to the pid of the program it started itself.
    let by_timer =
        std::env::var("SYSTEMD_EXEC_PID").is_ok_and(|p| p == std::process::id().to_string());
    let root = state.unwrap_or_else(store::default_root);
    if by_timer || !usage::kept_in(&root) {
        return;
    }
    if let Ok(store) = Store::open(Some(root)) {
        note_command(&store, command, name);
    }
}

fn usage_report(store: &Store, on: bool, off: bool, days: u64, json: bool) -> Result<()> {
    let log = if on || off {
        usage::turn(store, on)?
    } else {
        usage::log(store)
    };
    let since = model::now().saturating_sub(days.saturating_mul(86_400));
    let s = usage::summarize(&usage::read(store, since)?, since);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "log": log, "days": days, "summary": s })
            )?
        );
        return Ok(());
    }
    println!(
        "Usage log: {} ({})",
        if log.on {
            "on"
        } else {
            "off; start it with bigman usage --on"
        },
        log.path.display()
    );
    if s.entries == 0 {
        println!("Nothing in the last {days} days.");
        return Ok(());
    }
    let counted = |title: &str, counts: &std::collections::BTreeMap<String, u32>| {
        let mut rows: Vec<_> = counts.iter().collect();
        rows.sort_by_key(|(name, n)| (std::cmp::Reverse(**n), (*name).clone()));
        if !rows.is_empty() {
            println!("\n{title}");
        }
        for (name, n) in rows.into_iter().take(15) {
            println!("  {n:>5}  {name}");
        }
    };
    println!(
        "\nLast {days} days: the window was opened {} times, {} of them for under a minute.",
        s.visits.len(),
        s.short_visits
    );
    let mut views: Vec<_> = s.views.iter().collect();
    views.sort_by_key(|(_, v)| std::cmp::Reverse(v.seconds));
    if !views.is_empty() {
        println!("\nViews (minutes in front, times opened)");
    }
    for (name, v) in views {
        println!("  {:>5}  {:>4}  {name}", v.seconds.div_ceil(60), v.times);
    }
    counted("Pressed", &s.presses);
    counted("Notifications shown, by rule", &s.notifications);
    for (who, commands) in &s.commands {
        counted(&format!("Commands run by {who}"), commands);
    }
    Ok(())
}

fn run() -> Result<()> {
    // A browser starting the native host passes its own arguments, not a CLI subcommand.
    let native = setup::started_as_native_host(&std::env::args().skip(1).collect::<Vec<_>>());
    let mut name = String::new();
    let cli = if native {
        Cli {
            state: None,
            json: false,
            command: Some(Commands::NativeHost),
        }
    } else {
        let matches = Cli::command().get_matches();
        name = command_name(&matches);
        Cli::from_arg_matches(&matches).unwrap_or_else(|e| e.exit())
    };
    // The package manager runs the receipt hook as root, often with no HOME
    // (systemd timers) or with your HOME (sudo -E). It needs no store, and an
    // error here would stop the transaction, so it is handled first.
    if let Some(Commands::Receipt {
        stage,
        preview,
        manager,
    }) = &cli.command
    {
        std::process::exit(receipt_hook(stage.as_deref(), *preview, manager.as_deref()));
    }
    // Runs before every npm command you type: no log, and nothing it meets may
    // keep the command from running.
    if let Some(Commands::Guard {
        command: Some(GuardCommands::Check { words }),
    }) = &cli.command
    {
        std::process::exit(guard_check(cli.state.clone(), words));
    }
    // Has a state folder of its own as root, and must start before any thread.
    if let Some(Commands::Brief(args)) = &cli.command {
        note_brief(cli.state.clone(), &cli.command, name);
        std::process::exit(brief::run(args, cli.state, cli.json)?);
    }
    let store = Store::open(cli.state)?;
    note_command(&store, &cli.command, name);
    let stop = runner::cancel();
    let signal = stop.clone();
    ctrlc::set_handler(move || {
        signal.store(true, Ordering::Relaxed);
    })?;
    let report = match cli.command {
        Some(Commands::Usage { on, off, days }) => {
            usage_report(&store, on, off, days, cli.json)?;
            None
        }
        Some(Commands::Gui) => {
            open_app()?;
            None
        }
        None if std::io::stdin().is_terminal() => {
            open_app()?;
            None
        }
        None => {
            let mut bytes = vec![];
            std::io::stdin()
                .take(store::MAX_INPUT + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > store::MAX_INPUT {
                bail!("Input limit exceeded");
            }
            let text = std::str::from_utf8(&bytes)?;
            let r = shell::analyze_content(text);
            store.bytes(&format!("artifacts/{}.sh", r.id), &bytes)?;
            store.save(&r)?;
            Some(r)
        }
        Some(Commands::Doctor) => Some(doctor::doctor(&store, &stop)?),
        Some(Commands::Secrets) => Some(checks::secrets::secrets(&store, &stop)?),
        Some(Commands::Inventory {
            check: true,
            offline,
            ..
        }) => {
            let all = inventory::take(&inventory::Where::current(), &stop);
            let opts = checks::advisories::Options {
                offline,
                ..Default::default()
            };
            Some(checks::known_bad::check(&store, &all, opts, &stop)?)
        }
        Some(Commands::Inventory {
            find, cyclonedx, ..
        }) => {
            let all = inventory::take(&inventory::Where::current(), &stop);
            if cyclonedx {
                println!("{}", serde_json::to_string_pretty(&all.cyclonedx())?);
                return Ok(());
            }
            let found = find.as_deref().map(|q| all.find(q));
            if cli.json {
                let shown = serde_json::json!({
                    "schema": "bigman.inventory/1",
                    "find": find,
                    "items": found.clone().unwrap_or_else(|| all.items.iter().collect()),
                    "not_read": all.not_read,
                });
                println!("{}", serde_json::to_string_pretty(&shown)?);
            } else {
                print!("{}", all.text(find.as_deref()));
            }
            let status = match found {
                // Found is an answer, whatever else could not be read.
                Some(f) if !f.is_empty() => 1,
                _ if !all.not_read.is_empty() => 2,
                _ => 0,
            };
            std::process::exit(status);
        }
        Some(Commands::Harden {
            id,
            apply,
            undo,
            keep,
            suggest_again,
            expect,
        }) => {
            let action = id.map(|id| {
                if undo {
                    bigman_core::actions::Action::UndoHardening { id }
                } else if keep || suggest_again {
                    bigman_core::actions::Action::KeepSetting { id, keep }
                } else {
                    bigman_core::actions::Action::Harden { id }
                }
            });
            match action {
                None => {
                    let review = hardening::review(&store, &stop)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&review)?);
                    } else {
                        print!("{}", harden_text(&review));
                    }
                    exit_for(&review.report);
                    None
                }
                Some(action) if apply || undo || keep || suggest_again => {
                    let done = apply_as_previewed(&action, &store, &stop, expect.as_deref())?;
                    println!("{}", done.message);
                    tell_daemon();
                    None
                }
                Some(action) => {
                    let p = bigman_core::actions::preview(&action, &store)?;
                    println!("{}\n\n{}", p.title, p.summary);
                    if let Some(n) = &p.note {
                        println!("\n{n}");
                    }
                    if !p.facts.is_empty() {
                        println!();
                        for f in &p.facts {
                            println!("{}: {}", f.label, f.value);
                        }
                    }
                    println!(
                        "\n{}:\n{}",
                        p.details_label.as_deref().unwrap_or("Exactly what changes"),
                        p.details
                    );
                    if let Some(u) = &p.undo {
                        println!("\nTo undo: {u}");
                    }
                    println!("\nNothing has changed. Run again with --apply to make this change.");
                    print_expect(&p);
                    None
                }
            }
        }
        Some(Commands::Inspect { target }) => Some(inspect::inspect(&store, &target, &stop)?),
        Some(Commands::Check { target }) => Some(route::inspect_any(&store, &target, &stop)?),
        Some(Commands::Packages { path }) => Some(packages::packages(&store, &path)?),
        Some(Commands::PackagePolicy { path, apply }) => {
            println!("{}", packages::policy(&path, apply)?);
            None
        }
        Some(Commands::Scan { path, notify }) => {
            let result = scan::scan(&store, &path.unwrap_or_else(setup::downloads), &stop);
            if notify {
                match &result {
                    Ok(r) if !r.findings.is_empty() || !r.errors.is_empty() => {
                        canary::notify("Bigman scan needs attention", r.status())
                    }
                    Err(e) => canary::notify("Bigman scan failed", &e.to_string()),
                    _ => {}
                }
            }
            Some(result?)
        }
        Some(Commands::Pdf { path }) => Some(pdf::scan_pdf(&store, &path, &stop)?),
        Some(Commands::Update { scheduled: false }) => Some(scan::update(&store, &stop)?),
        Some(Commands::Update { scheduled: true }) => scheduled_update(&store, &stop)?,
        Some(Commands::Sandbox {
            report,
            approve_sha256,
        }) => Some(inspect::sandbox(&store, &report, &approve_sha256, &stop)?),
        Some(Commands::Changes { accept_baseline }) => {
            let accepting = accept_baseline.is_some();
            let r = match accept_baseline {
                Some(id) => changes::accept_reviewed_baseline(&store, &id)?,
                None => changes::changes(&store, &runner::cancel())?,
            };
            store.save(&r)?;
            if accepting {
                tell_daemon();
            }
            Some(r)
        }
        Some(Commands::Try {
            path,
            offline,
            ports,
            image,
            root,
            yes,
            pause,
            command,
        }) => {
            let options = disposable::Options {
                offline,
                ports,
                image,
                root,
                command,
            };
            let result = try_container(&store, &path, options, yes, &stop);
            if pause {
                let mut err = std::io::stderr();
                if let Err(e) = &result {
                    let _ = writeln!(err, "Bigman: {}", model::clean(&e.to_string()));
                }
                let _ = writeln!(err, "\nPress Enter to close this window.");
                let _ = std::io::stdin().read_line(&mut String::new());
                if result.is_err() {
                    std::process::exit(2);
                }
            }
            match result? {
                Some(0) | None => None,
                Some(code) => std::process::exit(code),
            }
        }
        Some(Commands::Lockfile { path, against }) => {
            let r = checks::lockfile::lockfile(&path, against.as_deref())?;
            store.save(&r)?;
            Some(r)
        }
        Some(Commands::Guard { command }) => {
            guard_command(command, &store, &stop, cli.json)?;
            None
        }
        Some(Commands::PackageSources) => {
            let r = checks::channels::channels();
            store.save(&r)?;
            Some(r)
        }
        Some(Commands::RepoCheck { path }) if checks::gitremote::repo_url(&path).is_some() => {
            Some(checks::gitremote::check(&store, &path, &stop)?)
        }
        Some(Commands::Skills { approve, revoke }) => match (approve, revoke) {
            (Some(args), _) => {
                let key = checks::skills::key_for(&store, &args[0], &args[1])?;
                println!("{}", checks::skills::approve(&store, &args[0], &key)?);
                tell_daemon();
                None
            }
            (None, Some(key)) => {
                println!("{}", checks::skills::revoke(&store, &key)?);
                tell_daemon();
                None
            }
            (None, None) => Some(checks::skills::inventory(&store)?),
        },
        Some(Commands::Running {
            known,
            forget,
            rows,
        }) => match (known, forget) {
            (Some(args), _) => {
                let key = checks::running::key_for(&store, &args[0], &args[1])?;
                println!("{}", checks::running::mark(&store, &args[0], &key, &stop)?);
                tell_daemon();
                None
            }
            (None, Some(key)) => {
                println!("{}", checks::running::forget(&store, &key)?);
                tell_daemon();
                None
            }
            (None, None) => {
                let (r, items) = checks::running::check(&store, &stop)?;
                if rows && !cli.json {
                    print!("{}", checks::running::rows_text(&items));
                }
                Some(r)
            }
        },
        Some(Commands::StopWatch {
            pid,
            apply,
            again,
            expect,
        }) => {
            use bigman_core::{actions::Action, checks::respawn};
            let action = match (pid, again) {
                (Some(pid), _) => {
                    let start = respawn::programs()
                        .into_iter()
                        .find(|p| p.pid == pid)
                        .map(|p| p.start)
                        .with_context(|| format!("No program of yours has process ID {pid}"))?;
                    Some(Action::StopAndWatch { pid, start })
                }
                (None, Some(report)) => Some(Action::StartAgain { report }),
                (None, None) => None,
            };
            match action {
                None => {
                    let list = respawn::programs();
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&list)?);
                    } else {
                        print!("{}", programs_text(&list));
                    }
                    None
                }
                Some(action) if apply => {
                    if matches!(action, Action::StopAndWatch { .. }) && !cli.json {
                        eprintln!(
                            "Watching for {} seconds; Ctrl+C ends the watch early.",
                            respawn::WATCH_SECONDS
                        );
                    }
                    // The CLI watches in the foreground; the daemon's watch runs
                    // in a thread that would end with this process.
                    if let Action::StopAndWatch { pid, start } = action {
                        let (report, watch) = respawn::stop_and_watch(&store, pid, start, &stop)?;
                        eprintln!("{}", respawn::outcome(&watch));
                        if respawn::can_start_again(&watch) {
                            eprintln!(
                                "To start it again: bigman stop-watch --again {} --apply",
                                report.id
                            );
                        }
                        Some(report)
                    } else {
                        let done = apply_as_previewed(&action, &store, &stop, expect.as_deref())?;
                        eprintln!("{}", done.message);
                        None
                    }
                }
                Some(action) => {
                    let p = bigman_core::actions::preview(&action, &store)?;
                    println!("{}\n\n{}", p.title, p.summary);
                    if let Some(n) = &p.note {
                        println!("{n}");
                    }
                    if !p.facts.is_empty() {
                        println!();
                    }
                    for f in &p.facts {
                        println!("{}: {}", f.label, f.value);
                    }
                    println!(
                        "\n{}:\n{}",
                        p.details_label.as_deref().unwrap_or("Exactly what changes"),
                        p.details
                    );
                    println!("\nNothing has happened yet. Run again with --apply to do this.");
                    print_expect(&p);
                    None
                }
            }
        }
        Some(Commands::RepoCheck { path }) => {
            let r = checks::repo::repo_check(Path::new(&path))?;
            store.save(&r)?;
            Some(r)
        }
        Some(Commands::Advisories { refresh, offline }) => Some(checks::advisories::advisories(
            &store,
            checks::advisories::Options { refresh, offline },
            &runner::cancel(),
        )?),
        Some(Commands::History { report: Some(id) }) => Some(store.report(&id)?),
        Some(Commands::History { report: None }) => {
            let rs = store.history()?;
            if cli.json {
                println!("{}", serde_json::to_string_pretty(&rs)?);
            } else {
                for r in rs {
                    println!(
                        "{} | {} | {} | {}",
                        r.id,
                        r.kind,
                        r.status(),
                        model::clean(&r.subject)
                    );
                }
            }
            None
        }
        Some(Commands::Canary { command }) => match command {
            CanaryCommands::Arm {
                path,
                session_only,
                responses,
            } => Some(canary::setup::arm(
                &store,
                &path.unwrap_or_else(canary::setup::default_path),
                session_only,
                responses.into(),
                &stop,
            )?),
            CanaryCommands::Respond { id, responses } => {
                let c = canary::set_responses(&store, &id, responses.into())?;
                let chosen = c.responses.describe();
                println!(
                    "Saved. When {} is touched: log and notify{}",
                    c.path.display(),
                    chosen
                        .iter()
                        .map(|r| format!(", then {}", r.to_lowercase()))
                        .collect::<String>()
                );
                None
            }
            CanaryCommands::Log { id } => {
                let log = canary::respond::log(&store, &id)?;
                if cli.json {
                    println!("{}", serde_json::to_string_pretty(&log)?);
                } else if log.is_empty() {
                    println!("No accesses recorded.");
                } else {
                    for a in &log {
                        println!("{}  {}", local_time(a.time), a.kinds.join(", "));
                        for r in &a.readers {
                            println!("  by {}: {}", r.label(), r.cmdline);
                        }
                        if a.self_test {
                            println!("  Bigman's own test read");
                        }
                        if let Some(why) = &a.skipped {
                            println!("  responses skipped: {why}");
                        }
                        for o in &a.outcomes {
                            println!(
                                "  {} {}: {}",
                                if o.ok { "ok  " } else { "FAIL" },
                                o.action,
                                o.detail.replace('\n', "\n       ")
                            );
                        }
                    }
                }
                None
            }
            CanaryCommands::Helper {
                apply,
                remove,
                expect,
            } => {
                let action = bigman_core::actions::Action::CanaryHelper { remove };
                if apply {
                    println!(
                        "{}",
                        apply_as_previewed(&action, &store, &stop, expect.as_deref())?.message
                    );
                } else {
                    let p = bigman_core::actions::preview(&action, &store)?;
                    println!("{}\n\n{}\n", p.title, p.summary);
                    for f in &p.facts {
                        println!("{}: {}", f.label, f.value);
                    }
                    println!(
                        "\n{}:\n{}",
                        p.details_label
                            .as_deref()
                            .unwrap_or("The commands run as root"),
                        p.details
                    );
                    println!("\nNothing has changed. Run again with --apply to make this change.");
                    print_expect(&p);
                }
                None
            }
            CanaryCommands::Start { session_only } => {
                Some(canary::setup::start_monitor(&store, session_only, &stop)?)
            }
            CanaryCommands::Stop { session_only } => {
                Some(canary::setup::stop_monitor(&store, session_only, &stop)?)
            }
            CanaryCommands::Test { id } => Some(canary::setup::verify(&store, &id, &stop)?),
            CanaryCommands::Create { path, hosted_url } => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&canary::create(
                        &store,
                        &path,
                        hosted_url.as_deref()
                    )?)?
                );
                None
            }
            CanaryCommands::List => {
                println!("{}", serde_json::to_string_pretty(&canary::list(&store)?)?);
                None
            }
            CanaryCommands::Disarm { id } => {
                canary::disarm(&store, &id)?;
                println!("Disarmed. Decoy file preserved.");
                None
            }
        },
        Some(Commands::Watch) => {
            canary::watch(&store, &stop)?;
            None
        }
        Some(Commands::Quarantine { report, index }) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&scan::quarantine(&store, &report, index)?)?
            );
            tell_daemon();
            None
        }
        Some(Commands::Restore { id }) => {
            println!(
                "Restored without executable permissions: {}",
                scan::restore(&store, &id)?.display()
            );
            tell_daemon();
            None
        }
        Some(Commands::Quarantined) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&scan::quarantined(&store)?)?
            );
            None
        }
        Some(Commands::Audit { tool, path }) => {
            Some(integrations::integration(&store, &tool, &path, &stop)?)
        }
        Some(Commands::Yara { rules, target }) => {
            Some(integrations::yara(&store, &rules, &target, &stop)?)
        }
        Some(Commands::Setup {
            tool,
            apply,
            expect,
        }) => {
            let action = bigman_core::actions::Action::InstallTool { tool };
            if apply {
                let done = apply_as_previewed(&action, &store, &stop, expect.as_deref())?;
                println!("{}", done.message);
            } else {
                let p = bigman_core::actions::preview(&action, &store)?;
                println!("{}\n\n{}\n", p.title, p.summary);
                for f in &p.facts {
                    println!("{}: {}", f.label, f.value);
                }
                println!(
                    "\n{}:\n{}",
                    p.details_label.as_deref().unwrap_or("Exactly what changes"),
                    p.details
                );
                print_expect(&p);
            }
            None
        }
        Some(Commands::Services { apply, remove }) => {
            println!("{}", setup::services(&store, apply, remove, &stop)?);
            None
        }
        Some(Commands::NativeHost) => {
            bigman_native_host::host(&store, &stop)?;
            None
        }
        Some(Commands::Daemon {
            command: DaemonCommands::Status,
        }) => {
            daemon_status(cli.json)?;
            None
        }
        Some(Commands::Daemon { command }) => {
            daemon_live(command, cli.json)?;
            None
        }
        Some(Commands::Export { command }) => {
            export_command(command, cli.json)?;
            None
        }
        Some(Commands::Policy { command }) => {
            policy_command(command, cli.json)?;
            None
        }
        // Handled before the store is opened.
        Some(Commands::Receipt { .. } | Commands::Brief(_)) => None,
        Some(Commands::NativeInstall { extension_id }) => {
            for p in setup::register_native_hosts(extension_id.as_deref())? {
                println!("Registered {}", p.display());
            }
            None
        }
    };
    if let Some(r) = report {
        output(&r, cli.json)?;
        exit_for(&r);
    }
    Ok(())
}
/// Shows the plan, asks unless `yes`, then runs the container in this terminal.
/// Returns the exit code of the shell or command, or None when nothing started.
fn try_container(
    store: &Store,
    path: &std::path::Path,
    options: disposable::Options,
    yes: bool,
    stop: &runner::Cancel,
) -> Result<Option<i32>> {
    let plan = disposable::plan(path, options)?;
    println!(
        "Open in a disposable container\n\n{}\n",
        plan.text(std::io::stdin().is_terminal())
    );
    if !yes {
        if !std::io::stdin().is_terminal() {
            bail!("Add --yes to start without a terminal to answer in");
        }
        eprint!("Open the container? [y/N] ");
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("y") {
            println!("Nothing was started.");
            return Ok(None);
        }
    }
    let code = disposable::run(store, &plan, stop)?;
    // The window may be gone already; printing must not fail then.
    let _ = writeln!(
        std::io::stdout(),
        "\nThe container and its copy of {} are deleted, with anything downloaded into it. The image {} stays for next time (podman rmi {} removes it).",
        plan.target.display(),
        plan.image,
        plan.image
    );
    Ok(code)
}
/// Exit 2 when incomplete, 1 when something is worth reviewing, otherwise return.
fn exit_for(r: &Report) {
    let code = if r.is_incomplete() {
        2
    } else if r
        .findings
        .iter()
        .any(|f| f.severity != model::Severity::Info)
    {
        1
    } else {
        0
    };
    if code != 0 {
        std::process::exit(code);
    }
}
/// The hardening review as text: suggestions first, then what is in place.
fn harden_text(review: &hardening::HardeningReview) -> String {
    let status = match review.report.status() {
        "Findings to review" => "Suggestions to review",
        "No findings from these checks" => "No suggestions from these checks",
        other => other,
    };
    let mut out = format!("Hardening review\n{status}\n");
    let indent = |text: &str| {
        text.lines()
            .map(|l| format!("  {}", model::clean(l)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    for s in review.suggestions.iter().filter(|s| !s.kept) {
        out.push_str(&format!(
            "\n[{:?}] {} ({})\n{}\n",
            s.severity, s.title, s.id, s.summary
        ));
        if !s.evidence.is_empty() {
            out.push_str(&format!("{}\n", indent(&s.evidence)));
        }
        out.push_str(&format!("Why: {}\nCost: {}\n", s.why, s.tradeoff));
        out.push_str(&match &s.fix {
            hardening::Fix::Bigman { .. } => {
                format!("Next: bigman harden {} (shows the change)\n", s.id)
            }
            hardening::Fix::Manual { steps } => format!("Next, by hand: {steps}\n"),
            hardening::Fix::Blocked { reason } => format!("Not now: {reason}\n"),
        });
    }
    let kept: Vec<_> = review.suggestions.iter().filter(|s| s.kept).collect();
    if !kept.is_empty() {
        out.push_str("\nLeft as they are (bigman harden ID --suggest-again):\n");
        for s in kept {
            out.push_str(&format!("  {} ({})\n", s.title, s.id));
        }
    }
    if !review.applied.is_empty() {
        out.push_str("\nChanged by Bigman (bigman harden ID --undo):\n");
        for a in &review.applied {
            out.push_str(&format!("  {} ({})\n", a.title, a.id));
        }
    }
    if !review.in_place.is_empty() {
        out.push_str("\nAlready set:\n");
        for c in &review.in_place {
            out.push_str(&format!("  {}: {}\n", c.check, c.detail));
        }
    }
    for s in &review.report.coverage.skipped {
        out.push_str(&format!(
            "\nNot checked: {} ({:?}) {}",
            s.what,
            s.why,
            model::clean(&s.detail)
        ));
    }
    for n in &review.report.coverage.notes {
        out.push_str(&format!("\nCoverage: {n}"));
    }
    out.push('\n');
    out
}
/// The desktop app is a separate binary installed next to this one.
fn open_app() -> Result<()> {
    let app = runner::sibling_executable("bigman-app").map_err(|_| {
        anyhow::anyhow!(
            "The Bigman desktop app is not installed next to this binary. Install it with ./install.sh, or use the CLI commands (bigman --help)."
        )
    })?;
    runner::spawn_detached(&mut bigman_core::acting::command(app)?)
}
fn daemon_status(json: bool) -> Result<()> {
    let mut client = Client::connect()?;
    client.set_timeout(Some(std::time::Duration::from_secs(5)))?;
    match client.request(ipc::Request::Health)? {
        ipc::Response::Health(h) if json => println!("{}", serde_json::to_string_pretty(&h)?),
        ipc::Response::Health(h) => println!(
            "bigmand {} is running (pid {}) at {}\nState: {}",
            h.version,
            h.pid,
            ipc::client::describe_socket(),
            h.state_dir.display()
        ),
        ipc::Response::Error(e) => bail!("Daemon error: {}", e.message),
        other => bail!("Unexpected daemon response: {other:?}"),
    }
    Ok(())
}

/// After a decision made here rather than through bigmand: asks bigmand, if it
/// is running, to close or reopen the entries Bigman's records now decide. It
/// checks its own records, so a daemon for another state directory changes
/// nothing. Not running is fine: it reconciles when it starts.
fn tell_daemon() {
    if let Ok(mut client) = Client::connect() {
        let _ = client.set_timeout(Some(std::time::Duration::from_secs(10)));
        let _ = client.request(ipc::Request::Reconcile);
    }
}

fn daemon_stop() -> Result<()> {
    let Ok(mut client) = Client::connect() else {
        println!("bigmand is not running.");
        return Ok(());
    };
    client.set_timeout(Some(std::time::Duration::from_secs(5)))?;
    let pid = match client.request(ipc::Request::Health) {
        Ok(ipc::Response::Health(h)) => Some(h.pid),
        _ => None,
    };
    // The daemon may close the connection before its answer arrives; whether it
    // stopped is told by its process (or, without a pid, its socket), below.
    let _ = client.request(ipc::Request::Shutdown);
    let running = || match pid {
        // A zombie has exited; only its parent's reaping is left.
        Some(pid) => std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
            stat.rsplit_once(") ")
                .is_some_and(|(_, rest)| !rest.starts_with('Z'))
        }),
        None => Client::connect().is_ok(),
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while running() {
        if std::time::Instant::now() > deadline {
            bail!("bigmand was asked to stop but is still running after 30 seconds.");
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    println!("bigmand stopped. The desktop app starts it again whenever it is open, and so does your next login if the background services are installed.");
    Ok(())
}

/// The packaged timer's run: bigmand owns the signature schedule, and this
/// only fills in a day it did not, under the same rules (update_signatures,
/// a policy locking it, once a day at most).
fn scheduled_update(
    store: &Store,
    stop: &bigman_core::runner::Cancel,
) -> Result<Option<bigman_core::model::Report>> {
    use bigman_core::{policy, sources::Preferences};
    // In effect: bigmand's answer when it runs; otherwise the stored choice
    // under the policy file as it is now.
    let allowed = match daemon_request(ipc::Request::Preferences) {
        Ok(ipc::Response::Preferences(p)) => p.update_signatures,
        _ => {
            let db = bigman_core::store::db::Db::open(&store.path("bigman.db")?)?;
            policy::overlay(
                bigman_core::export::CHECKS,
                &Preferences::stored(&db),
                policy::Source::admin().read().locks(),
            )
            .update_signatures
        }
    };
    if !allowed {
        println!("Signature updates are off (Setup › Checks that run on their own, or your organization's policy); nothing was downloaded.");
        return Ok(None);
    }
    if !bigman_core::runner::available("freshclam") {
        println!("ClamAV is not installed; nothing was downloaded.");
        return Ok(None);
    }
    let report = scan::update_if_due(store, stop)?;
    if report.is_none() {
        println!("Signatures were brought up to date less than a day ago; nothing was downloaded.");
    }
    Ok(report)
}

fn daemon_request(request: ipc::Request) -> Result<ipc::Response> {
    let mut client = Client::connect()?;
    client.set_timeout(Some(std::time::Duration::from_secs(30)))?;
    match client.request(request)? {
        ipc::Response::Error(e) => bail!("Daemon error: {}", e.message),
        response => Ok(response),
    }
}

/// `bigman export …`: thin over the daemon, except `sample`, which needs nothing.
fn export_command(command: ExportCommands, json: bool) -> Result<()> {
    use bigman_core::export::{self, EvidenceMode, ExportSettings};
    let status = || -> Result<export::ExportStatus> {
        match daemon_request(ipc::Request::Export)? {
            ipc::Response::Export(s) => Ok(*s),
            other => bail!("Unexpected daemon response: {other:?}"),
        }
    };
    match command {
        ExportCommands::Sample => {
            // Usually piped into another tool; a reader that stops early is fine.
            let mut out = std::io::stdout().lock();
            for r in export::record::samples() {
                if writeln!(out, "{}", r.to_line()).is_err() {
                    break;
                }
            }
        }
        ExportCommands::Status => {
            let s = status()?;
            let failing = s.sinks.iter().any(|k| !k.ok);
            if json {
                println!("{}", serde_json::to_string_pretty(&s)?);
            } else {
                print!("{}", export_status_text(&s, model::now()));
            }
            if failing {
                std::process::exit(1);
            }
        }
        ExportCommands::Test => {
            let ipc::Response::ExportTest(results) = daemon_request(ipc::Request::ExportTest)?
            else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&results)?);
            } else {
                for r in &results {
                    let place = match r.name.as_str() {
                        "journald" => "System journal",
                        _ => "File",
                    };
                    if r.ok {
                        println!("{place} ({}): sent test record {}", r.target, r.detail);
                    } else {
                        println!(
                            "{place} ({}): not sent: {}",
                            r.target,
                            model::clean(&r.detail)
                        );
                    }
                }
                if results.iter().any(|r| r.ok && r.name == "journald") {
                    println!("\nFind it with: journalctl -t bigman -n 5 -o cat");
                }
            }
            if results.iter().any(|r| !r.ok) {
                std::process::exit(1);
            }
        }
        ExportCommands::Set {
            journald,
            file,
            min_severity,
            evidence,
            heartbeat_secs,
            apply,
        } => {
            let current = status()?;
            let mut s: ExportSettings = current.settings.clone();
            if let Some(v) = journald {
                s.journald = v == "on";
            }
            if let Some(f) = file {
                s.file = match f.as_str() {
                    "off" => None,
                    "default" => Some(current.default_file.clone()),
                    path => Some(PathBuf::from(path)),
                };
            }
            if let Some(m) = min_severity {
                s.min_severity = match m.as_str() {
                    "high" => model::Severity::High,
                    "review" => model::Severity::Review,
                    _ => model::Severity::Info,
                };
            }
            if let Some(e) = evidence {
                s.evidence = if e == "none" {
                    EvidenceMode::None
                } else {
                    EvidenceMode::Full
                };
            }
            if let Some(secs) = heartbeat_secs {
                s.heartbeat_secs = secs;
            }
            let action = bigman_core::actions::Action::Export { settings: s };
            if apply {
                let ipc::Response::Done(done) = daemon_request(ipc::Request::Apply {
                    action,
                    fingerprint: None,
                })?
                else {
                    bail!("Unexpected daemon response");
                };
                println!("{}", done.message);
            } else {
                let ipc::Response::Plan(p) = daemon_request(ipc::Request::Preview { action })?
                else {
                    bail!("Unexpected daemon response");
                };
                println!("{}\n\n{}", p.title, p.summary);
                if let Some(note) = &p.note {
                    println!("\n{note}");
                }
                if !p.facts.is_empty() {
                    println!();
                    for f in &p.facts {
                        println!("{}: {}", f.label, f.value);
                    }
                }
                if !p.details.is_empty() {
                    println!(
                        "\n{}:\n{}",
                        p.details_label.as_deref().unwrap_or("Exactly what changes"),
                        p.details
                    );
                }
                if let Some(u) = &p.undo {
                    println!("\nTo undo: {u}");
                }
                println!("\nNothing has changed. Run again with --apply to make this change.");
                print_expect(&p);
            }
        }
    }
    Ok(())
}

/// `bigman policy …`. `check` reads the file itself, exactly as bigmand
/// does; `status` asks bigmand what it applies.
fn policy_command(command: PolicyCommands, json: bool) -> Result<()> {
    use bigman_core::policy::{self, Applied, Source};
    match command {
        PolicyCommands::Check {
            file,
            skip_ownership,
        } => {
            let path = std::path::absolute(&file)?;
            let account = policy::Account::current();
            // Without the ownership test, every other test bigmand makes
            // still applies: a link or an oversized file is refused.
            let trust = if skip_ownership {
                policy::Trust::ownership_unchecked()
            } else {
                policy::Trust::root()
            };
            let read = policy::read(&path, &trust);
            let applied = Applied::from_read(&path, true, read, &account);
            let clean = applied.in_force()
                && applied.policy.unknown.is_empty()
                && applied.policy.invalid.is_empty();
            // Worth saying only when the file lock was built from a template.
            let templated = applied.locks().contains_key("export.file")
                && std::fs::read_to_string(&path)
                    .is_ok_and(|t| t.contains("%u") || t.contains("%h"));
            if json {
                let mut v = serde_json::to_value(applied.status())?;
                v["ownership_checked"] = (!skip_ownership).into();
                v["would_apply"] = applied.in_force().into();
                v["missing"] = applied.absent().into();
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print!(
                    "{}",
                    policy_check_text(&applied, skip_ownership, templated.then_some(&account))
                );
            }
            if !clean {
                std::process::exit(2);
            }
        }
        PolicyCommands::Status => {
            let (status, running) = match daemon_request(ipc::Request::Policy) {
                Ok(ipc::Response::Policy(s)) => (*s, true),
                Ok(other) => bail!("Unexpected daemon response: {other:?}"),
                // Without bigmand nothing is in force; say what it would apply.
                Err(_) => (Source::admin().read().status(), false),
            };
            if json {
                let mut v = serde_json::to_value(&status)?;
                v["daemon_running"] = running.into();
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                if !running {
                    println!("bigmand is not running, so nothing is in force now. When it starts, it applies this:\n");
                }
                print!("{}", policy_status_text(&status));
            }
            if status.error.is_some() || !status.unknown.is_empty() || !status.invalid.is_empty() {
                std::process::exit(1);
            }
        }
    }
    Ok(())
}

/// The locked settings, the contact and the ignored keys, shared by `policy
/// check` and `policy status`.
fn policy_body(s: &bigman_core::policy::PolicyStatus) -> String {
    let mut out = String::new();
    if s.locks.is_empty() {
        out.push_str("It locks no settings: every setting stays the user's choice.\n");
    } else {
        out.push_str(&format!(
            "It locks {}:\n",
            match s.locks.len() {
                1 => "1 setting".to_string(),
                n => format!("{n} settings"),
            }
        ));
        let width = s.locks.keys().map(String::len).max().unwrap_or(0);
        for key in bigman_core::policy::keys().filter(|k| s.locks.contains_key(*k)) {
            let value = match &s.locks[key] {
                serde_json::Value::Null => "false (no file)".to_string(),
                serde_json::Value::String(v) => format!("\"{v}\""),
                v => v.to_string(),
            };
            let label = bigman_core::policy::label(key).unwrap_or_default();
            out.push_str(&format!("  {key:width$} = {value}   ({label})\n"));
        }
    }
    let c = &s.contact;
    if !c.is_empty() {
        let parts: Vec<&str> = [&c.name, &c.email, &c.url]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        out.push_str(&format!("Contact shown in Setup: {}\n", parts.join(" · ")));
    }
    if !s.unknown.is_empty() {
        out.push_str(&format!(
            "Ignored, not something this version of Bigman knows: {}\n",
            s.unknown.join(", ")
        ));
    }
    if !s.invalid.is_empty() {
        out.push_str("Ignored, the value cannot be used (the setting stays the user's choice, unless its line says what applies instead):\n");
        for p in &s.invalid {
            out.push_str(&format!("  {}: {}\n", p.key, p.message));
        }
    }
    out
}

fn policy_check_text(
    a: &bigman_core::policy::Applied,
    skipped: bool,
    templated: Option<&bigman_core::policy::Account>,
) -> String {
    let path = a.path.display();
    let mut out = format!("{path}\n");
    if a.absent() {
        out.push_str("Not found.\n");
        return out;
    }
    out.push_str(if skipped {
        "Ownership: not checked (--skip-ownership). bigmand uses the file only if it and every folder above it belong to root and cannot be written by group or others.\n"
    } else if a.error.is_some_and(|e| {
        matches!(e, bigman_core::policy::PolicyError::Untrusted | bigman_core::policy::PolicyError::Symlink)
    }) {
        ""
    } else {
        "Ownership: the file and every folder above it belong to root and cannot be written by group or others.\n"
    });
    if let (Some(e), Some(detail)) = (a.error, &a.detail) {
        out.push_str(&format!(
            "\nNot used: {}.\n{}\n",
            e.reason(),
            model::clean(detail)
        ));
        out.push_str("\nResult: bigmand would not use this file; every setting would stay the user's choice, and heartbeats would carry policy_error.\n");
        return out;
    }
    if let Some(sha) = &a.sha256 {
        out.push_str(&format!("SHA-256: {sha}\n"));
    }
    out.push('\n');
    out.push_str(&policy_body(&a.status()));
    if let Some(account) = templated {
        out.push_str(&format!(
            "\n%u and %h are shown for the account running this check ({}, {}); each user's bigmand expands them for that user.\n",
            account.user,
            account.home.display()
        ));
    }
    let ignored = a.policy.unknown.len() + a.policy.invalid.len();
    out.push_str(&if ignored == 0 {
        "\nResult: bigmand would put this policy in force.\n".to_string()
    } else {
        format!(
            "\nResult: bigmand would put this policy in force but ignore {}; heartbeats would list {}.\n",
            if ignored == 1 { "1 key".to_string() } else { format!("{ignored} keys") },
            if ignored == 1 { "it" } else { "them" }
        )
    });
    out
}

fn policy_status_text(s: &bigman_core::policy::PolicyStatus) -> String {
    let path = s.path.display();
    let mut out = String::new();
    if !s.admin {
        out.push_str(&format!(
            "bigmand reads {path} (started with --policy-path) instead of {}. It is enforced the same way, but heartbeats name this path and report the computer as not managed.\n\n",
            bigman_core::policy::DEFAULT_PATH
        ));
    }
    if let (Some(e), Some(detail)) = (s.error, &s.detail) {
        out.push_str(&format!(
            "Not managed: {path} is there but not used, because {}.\n{}\nEvery setting is the user's choice until it is fixed; heartbeats carry policy_error \"{}\".\n",
            e.reason(),
            model::clean(detail),
            e.as_str()
        ));
        return out;
    }
    if !s.in_force {
        out.push_str(&format!(
            "Not managed: there is no {path}, so every setting is the user's choice.\n"
        ));
        return out;
    }
    out.push_str(&format!(
        "{}: {path} is in force.\nSHA-256: {}\n\n",
        if s.managed { "Managed" } else { "Not managed" },
        s.sha256.as_deref().unwrap_or_default()
    ));
    out.push_str(&policy_body(s));
    out
}

/// `bigman export status` as text.
fn export_status_text(s: &bigman_core::export::ExportStatus, now: u64) -> String {
    use bigman_core::export::EvidenceMode;
    let settings = &s.settings;
    // Said first, on or off: these settings are an organization's, not yours.
    let fixed = s.fixed_by.as_ref().map_or(String::new(), |f| {
        let mut out = format!(
            "\n{} fixes these export settings; they cannot be changed here:\n",
            if f.managed {
                format!("Your organization's settings file ({})", f.path.display())
            } else {
                format!(
                    "The settings file {} (bigmand was started with --policy-path)",
                    f.path.display()
                )
            }
        );
        for key in bigman_core::policy::keys().filter(|k| f.settings.contains_key(*k)) {
            let value = match &f.settings[key] {
                serde_json::Value::Null => "false (no file)".to_string(),
                serde_json::Value::String(v) => format!("\"{v}\""),
                v => v.to_string(),
            };
            let label = bigman_core::policy::label(key).unwrap_or_default();
            out.push_str(&format!("  {key} = {value}   ({label})\n"));
        }
        let c = &f.contact;
        let contact: Vec<&str> = [&c.name, &c.email, &c.url]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        if !contact.is_empty() {
            out.push_str(&format!("  Who to ask: {}\n", contact.join(" · ")));
        }
        out.push_str("  bigman policy status shows the whole file.\n");
        out
    });
    if s.sinks.is_empty() {
        return format!(
            "Export is off: Bigman writes no records for a log collector.\n{}{fixed}",
            if s.fixed_by.as_ref().is_some_and(|f| {
                ["export.journald", "export.file"]
                    .iter()
                    .all(|k| f.settings.contains_key(*k))
            }) {
                String::new()
            } else {
                format!(
                    "Turn it on with: bigman export set --journald on   (or --file default for {})\n",
                    s.default_file.display()
                )
            }
        );
    }
    let mut out = String::from("Export is on.\n");
    out.push_str(&fixed);
    for k in &s.sinks {
        let place = match k.name.as_str() {
            "journald" => "System journal",
            _ => "File",
        };
        out.push_str(&format!("\n{place}: {}\n", k.target));
        let last = k.last_sent.map_or("no record yet".to_string(), |t| {
            format!("last record {}", local_time(t))
        });
        if k.ok {
            out.push_str(&format!("  Working; {last}.\n"));
        } else {
            out.push_str(&format!(
                "  Not sending: {}\n  {last}; next try {}.\n",
                model::clean(k.last_error.as_deref().unwrap_or("unknown error")),
                k.retry_at.map_or("soon".to_string(), |t| if t <= now {
                    "now".into()
                } else {
                    format!("at {}", local_time(t))
                })
            ));
        }
        out.push_str(&format!(
            "  Position: entry {}, {} waiting.\n",
            k.cursor.map_or("none".to_string(), |c| c.to_string()),
            k.pending
        ));
    }
    out.push_str(&format!(
        "\nEntries sent: {}. Evidence: {}. Heartbeat: every {} seconds.\n",
        match settings.min_severity {
            model::Severity::Info => "all",
            model::Severity::Review => "Review and High",
            model::Severity::High => "High only",
        },
        match settings.evidence {
            EvidenceMode::Full => "included, up to 8 KiB per entry",
            EvidenceMode::None => "left out",
        },
        settings.heartbeat_secs
    ));
    out
}

fn print_event(e: &model::Event) {
    let repeat = if e.seen_before == 0 {
        "first seen".to_string()
    } else {
        format!("seen {} times", e.seen_before + 1)
    };
    let severity = match e.severity {
        model::Severity::Info => String::new(),
        s => format!(" [{s:?}]"),
    };
    println!(
        "{}  {:<9} {}{severity} ({repeat})",
        e.at,
        e.source.as_str(),
        e.summary
    );
}

/// The timeline and live collection, read through the daemon that owns them.
fn daemon_live(command: DaemonCommands, json: bool) -> Result<()> {
    match command {
        DaemonCommands::Status => daemon_status(json),
        DaemonCommands::Stop => daemon_stop(),
        DaemonCommands::Events {
            hours,
            sources,
            limit,
        } => {
            let sources = sources
                .iter()
                .map(|s| {
                    model::SourceId::parse(s).ok_or_else(|| anyhow::anyhow!("Unknown source {s}"))
                })
                .collect::<Result<Vec<_>>>()?;
            let since = model::now().saturating_sub(hours * 3600);
            let ipc::Response::Events(events) = daemon_request(ipc::Request::Events {
                since,
                until: None,
                sources,
                limit,
            })?
            else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&events)?);
            } else if events.is_empty() {
                println!("No entries in the last {hours} hours.");
            } else {
                events.iter().for_each(print_event);
            }
            Ok(())
        }
        DaemonCommands::Follow => {
            let mut client = Client::connect()?;
            client.subscribe(true, false, |live| {
                if let ipc::Live::Event(e) = live {
                    if json {
                        println!("{}", serde_json::to_string(&e).unwrap_or_default());
                    } else {
                        print_event(&e);
                    }
                }
                true
            })
        }
        DaemonCommands::Network => {
            let ipc::Response::Network(net) = daemon_request(ipc::Request::Network)? else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&net)?);
                return Ok(());
            }
            let name = |s: &platform::Socket| {
                s.process
                    .as_ref()
                    .map_or("(another user)".to_string(), |p| p.name.clone())
            };
            println!("Listening programs");
            for l in &net.listeners {
                let worst = l.findings.iter().map(|f| f.severity).max();
                println!(
                    "  {:<22} {:<16} {:<24} {}",
                    l.socket.local.to_string(),
                    name(&l.socket),
                    l.reach,
                    worst.map_or(String::new(), |s| format!(
                        "[{s:?}] {}",
                        l.findings[0].summary
                    ))
                );
            }
            println!("Your programs' connections");
            for c in &net.connections {
                println!(
                    "  {:<16} {}",
                    name(&c.socket),
                    c.socket.remote.map_or(String::new(), |r| r.to_string())
                );
            }
            for note in &net.coverage.notes {
                println!("{note}");
            }
            Ok(())
        }
        DaemonCommands::Traffic { minutes } => {
            let until = model::now();
            let ipc::Response::Traffic(t) = daemon_request(ipc::Request::Traffic {
                since: until.saturating_sub(minutes * 60),
                until,
                points: 60,
            })?
            else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&t)?);
                return Ok(());
            }
            if t.programs.is_empty() {
                println!("No TCP traffic was recorded in the last {minutes} minutes.");
            } else {
                println!("{:<28} {:>12} {:>12}", "Program", "Received", "Sent");
            }
            for p in &t.programs {
                let name = p.program.clone().unwrap_or_else(|| {
                    if p.uid == t.own_uid {
                        "(your programs, not named)".into()
                    } else if p.uid == 0 {
                        "(system programs, root)".into()
                    } else {
                        format!("(another account, uid {})", p.uid)
                    }
                });
                println!(
                    "{name:<28} {:>12} {:>12}",
                    human_bytes(p.rx),
                    human_bytes(p.tx)
                );
            }
            for skipped in &t.coverage.skipped {
                println!("Not counted: {} ({})", skipped.what, skipped.detail);
            }
            for note in &t.coverage.notes {
                println!("{note}");
            }
            Ok(())
        }
        DaemonCommands::Receipt { id } => {
            let ipc::Response::Receipt(r) = daemon_request(ipc::Request::Receipt { id })? else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
                return Ok(());
            }
            println!(
                "{} transaction {} · {}",
                r.manager, r.transaction, r.command
            );
            for p in &r.packages {
                println!("  {:?} {} {}", p.kind, p.name, p.version);
            }
            println!(
                "{} files, {} install scripts, {} services or autostart entries, {} suspicious lines",
                r.files.len(),
                r.scripts.len(),
                r.services.len(),
                r.hits.len()
            );
            for f in &r.findings {
                println!(
                    "[{:?}] {} ({})
  {}",
                    f.severity,
                    f.summary,
                    f.rule,
                    f.evidence.replace('\n', "\n  ")
                );
            }
            if !r.after.checked {
                println!("What started afterwards is checked a minute after the transaction.");
            }
            Ok(())
        }
        DaemonCommands::Sources => {
            let ipc::Response::Sources(sources) = daemon_request(ipc::Request::Sources)? else {
                bail!("Unexpected daemon response");
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&sources)?);
            } else {
                for s in &sources {
                    let state = if s.ok {
                        "reading".to_string()
                    } else {
                        format!("not collected: {}", s.detail)
                    };
                    println!("{:<34} {state}", s.label);
                }
            }
            Ok(())
        }
    }
}

/// Where dnf's incoming packages are staged: root-only, or `BIGMAN_PREVIEW_DIR`
/// in tests. As root the variable is not read (`preview::test_override`).
fn stage_dir() -> std::path::PathBuf {
    bigman_core::checks::preview::test_override("BIGMAN_PREVIEW_DIR")
        .map_or_else(|| "/run/bigman-preview".into(), Into::into)
}

/// dnf stages incoming packages per transaction, keyed by the dnf process.
fn stage_file() -> std::path::PathBuf {
    stage_dir().join(format!("{}.list", std::os::unix::process::parent_id()))
}

fn preview_stage(fields: &[String]) -> Result<()> {
    use std::{
        io::Write,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(stage_dir())?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(stage_file())?;
    writeln!(f, "{}", fields.join(" "))?;
    Ok(())
}

/// What the shell line asks before an install. Prints what to say on standard
/// error, and on standard output only the date npm gets. Returns 0 to go on,
/// `guard::STOP` to leave the command unrun, 130 after Ctrl+C.
fn guard_check(state: Option<PathBuf>, words: &[String]) -> i32 {
    use bigman_core::checks::guard;
    let answer = std::panic::catch_unwind(|| -> Result<guard::Answer> {
        let stop = runner::cancel();
        let signal = stop.clone();
        ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
        let terminal = std::io::stderr().is_terminal();
        let npm = matches!(words.first().map(String::as_str), Some("npm" | "npx"))
            && !matches!(
                guard::command::read(&words[0], &words[1..]),
                guard::command::Ask::Nothing
            );
        if terminal && npm {
            eprint!("Bigman: asking npm what it would install…");
        }
        let answer = guard::check(
            &Store::open(state)?,
            words,
            &std::env::current_dir()?,
            &stop,
        );
        if terminal && npm {
            eprint!("\r\x1b[K");
        }
        if stop.load(Ordering::Relaxed) {
            std::process::exit(130);
        }
        Ok(answer)
    });
    let Ok(Ok(answer)) = answer else {
        eprintln!("Bigman could not look this up; the command runs as always.");
        return 0;
    };
    if !answer.says.is_empty() {
        eprintln!("{}", answer.says);
    }
    if answer.stop {
        return guard::STOP;
    }
    if let Some(before) = answer.before {
        println!("{before}");
    }
    0
}

fn guard_command(
    command: Option<GuardCommands>,
    store: &Store,
    stop: &runner::Cancel,
    json: bool,
) -> Result<()> {
    use bigman_core::{actions, checks::guard};
    match command.unwrap_or(GuardCommands::Status) {
        GuardCommands::Status if json => {
            println!("{}", serde_json::to_string_pretty(&guard::status(store))?)
        }
        GuardCommands::Status => print!("{}", guard::status(store).text()),
        GuardCommands::On { apply: false, .. } => guard_plan(store, false)?,
        GuardCommands::Off { apply: false } => guard_plan(store, true)?,
        GuardCommands::On { wait, .. } => {
            println!("{}", guard::apply(store, false, wait)?);
            println!("Downloading the list of malicious packages (about 50 MB)…");
            match checks::known_bad::refresh(store, stop) {
                Ok(_) => println!("Done."),
                Err(e) => println!("{e:#}\nUntil there is one nothing is looked up. Try again with: bigman guard refresh"),
            }
        }
        GuardCommands::Off { .. } => {
            let action = actions::Action::PackageGuard { remove: true };
            println!("{}", actions::apply(&action, store, stop)?.message);
        }
        GuardCommands::Refresh => {
            checks::known_bad::refresh(store, stop)?;
            print!("{}", guard::status(store).text());
        }
        GuardCommands::Allow { package } => println!("{}", guard::allow(store, &package, true)?),
        GuardCommands::Disallow { package } => {
            println!("{}", guard::allow(store, &package, false)?)
        }
        GuardCommands::Check { .. } => unreachable!("handled before the store is opened"),
    }
    Ok(())
}

fn guard_plan(store: &Store, remove: bool) -> Result<()> {
    let p = bigman_core::actions::preview(
        &bigman_core::actions::Action::PackageGuard { remove },
        store,
    )?;
    println!("{}\n\n{}", p.title, p.summary);
    if let Some(note) = &p.note {
        println!("\n{note}");
    }
    println!("\nExactly what changes:\n{}", p.details);
    if let Some(u) = &p.undo {
        println!("To undo: {u}");
    }
    println!("\nNothing has changed. Run again with --apply to make this change.");
    Ok(())
}

/// The receipt hook's exit code: 0 continues the transaction, and only an
/// Abort chosen in Bigman gives 1. Anything that goes wrong continues.
fn receipt_hook(stage: Option<&[String]>, preview: bool, manager: Option<&str>) -> i32 {
    // Not a package manager: a test suite asking, before it starts, whether
    // this program honours stand-ins for pkexec and the programs root runs.
    // No hook file names this manager, and as root the answer is always no.
    if manager == Some(bigman_core::privileged::STAND_INS_PROBE) && stage.is_none() && !preview {
        return bigman_core::privileged::answer_stand_ins_probe();
    }
    if let Some(stage) = stage {
        if let Err(e) = preview_stage(stage) {
            eprintln!("Bigman: this package is left out of the receipt preview ({e:#}); the transaction continues.");
        }
        return 0;
    }
    if !preview {
        return 0;
    }
    match manager.and_then(bigman_core::checks::preview::Manager::parse) {
        // A panic would exit non-zero and stop the transaction too.
        Some(manager) => std::panic::catch_unwind(|| receipt_preview(manager)).unwrap_or(0),
        None => {
            eprintln!("Bigman: --manager must be dnf, apt or pacman; the transaction continues.");
            0
        }
    }
}

/// 0 to continue, 1 to stop the transaction. Anything that goes wrong continues.
fn receipt_preview(manager: bigman_core::checks::preview::Manager) -> i32 {
    match receipt_preview_inner(manager) {
        Ok(true) => 0,
        Ok(false) => {
            // dnf5's actions plugin reads `stop=` from the action's output.
            println!("stop=Stopped in Bigman's receipt preview");
            eprintln!("Bigman: the transaction was stopped from the receipt preview.");
            1
        }
        Err(e) => {
            eprintln!("Bigman: no receipt preview this time ({e:#}); the transaction continues.");
            0
        }
    }
}

fn incoming(
    manager: bigman_core::checks::preview::Manager,
) -> Result<Vec<bigman_core::checks::preview::Pending>> {
    use bigman_core::checks::preview::{pacman_cached, parse_dnf_stage, Manager, Pending};
    use bigman_core::platform::{ChangeKind, PackageChange};
    use std::io::Read;
    let stop = runner::cancel();
    // As root, the system's own copy of each program by full path, never PATH's.
    let ran = |program: &str, args: &[&str]| {
        let program = bigman_core::checks::preview::tool(program).ok()?;
        runner::run(std::process::Command::new(program).args(args), 30, &stop).ok()
    };
    Ok(match manager {
        Manager::Dnf => {
            let path = stage_file();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let _ = std::fs::remove_file(&path);
            text.lines()
                .filter_map(|l| parse_dnf_stage(l, std::path::Path::new("/var/cache/libdnf5")))
                .collect()
        }
        Manager::Apt => {
            let mut stdin = String::new();
            std::io::stdin().read_to_string(&mut stdin)?;
            stdin
                .lines()
                .map(str::trim)
                .filter(|l| l.ends_with(".deb"))
                .filter_map(|path| {
                    let fields = ran("dpkg-deb", &["-f", path, "Package", "Version"])?.stdout;
                    let field = |name: &str| {
                        fields
                            .lines()
                            .find_map(|l| l.strip_prefix(&format!("{name}: ")).map(str::to_string))
                    };
                    let name = field("Package")?;
                    let installed = ran("dpkg-query", &["-W", "-f", "${Status}", &name])
                        .is_some_and(|o| o.stdout.contains("installed"));
                    Some(Pending {
                        change: PackageChange {
                            name,
                            version: field("Version")?,
                            kind: if installed {
                                ChangeKind::Upgrade
                            } else {
                                ChangeKind::Install
                            },
                        },
                        archive: Some(path.into()),
                        repository: None,
                    })
                })
                .collect()
        }
        Manager::Pacman => {
            let mut stdin = String::new();
            std::io::stdin().read_to_string(&mut stdin)?;
            stdin
                .split_whitespace()
                .map(|name| {
                    let archive =
                        pacman_cached(std::path::Path::new("/var/cache/pacman/pkg"), name);
                    let version = archive
                        .as_ref()
                        .and_then(|a| {
                            a.file_name()?
                                .to_string_lossy()
                                .split(".pkg.tar")
                                .next()
                                .map(str::to_string)
                        })
                        .and_then(|stem| stem.strip_prefix(&format!("{name}-")).map(str::to_string))
                        .unwrap_or_default();
                    let installed = ran("pacman", &["-Q", name]).is_some_and(|o| o.ok());
                    Pending {
                        change: PackageChange {
                            name: name.into(),
                            version,
                            kind: if installed {
                                ChangeKind::Upgrade
                            } else {
                                ChangeKind::Install
                            },
                        },
                        archive,
                        repository: None,
                    }
                })
                .collect()
        }
    })
}

fn receipt_preview_inner(manager: bigman_core::checks::preview::Manager) -> Result<bool> {
    let pending = incoming(manager)?;
    if pending.is_empty() {
        return Ok(true);
    }
    let command = std::fs::read(format!(
        "/proc/{}/cmdline",
        std::os::unix::process::parent_id()
    ))
    .map(|b| {
        String::from_utf8_lossy(&b)
            .replace('\0', " ")
            .trim()
            .to_string()
    })
    .unwrap_or_default();
    use bigman_core::checks::hooks;
    // Only the account that started the transaction is asked; with none
    // (root's own timers and logins) nobody is, and it continues.
    let Some(uid) = hooks::asking_uid() else {
        return Ok(true);
    };
    // As root the daemon asked is that account's own, whatever BIGMAN_SOCKET says.
    let socket = match bigman_core::checks::preview::test_override("BIGMAN_SOCKET") {
        Some(socket) => socket.into(),
        None => hooks::daemon_socket(std::path::Path::new("/run/user"), uid)?,
    };
    let receipt =
        bigman_core::checks::preview::build(manager, &pending, &command, &runner::cancel());
    hooks::ask(&socket, uid, &receipt, hooks::ASK_LIMIT, || {
        // In the terminal where the package manager is waiting.
        eprintln!(
            "Bigman: showing this transaction's receipt; it continues in {} s unless you stop it in Bigman.",
            bigman_core::checks::preview::DECISION_SECS
        );
    })
}

/// 1536 → "1.50 KiB": the unit that keeps the number under four digits.
fn human_bytes(bytes: f64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let (mut value, mut unit) = (bytes, 0);
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let digits = if unit == 0 || value >= 100.0 {
        0
    } else if value >= 10.0 {
        1
    } else {
        2
    };
    format!("{value:.digits$} {}", units[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `--flag` an option's help names is an option of that command
    /// (or a global one): `--expect` on stop-watch, setup and canary helper
    /// said "With --apply (or --undo)", and none of them has --undo.
    #[test]
    fn help_names_only_options_the_command_has() {
        use clap::CommandFactory;
        fn walk(cmd: &clap::Command, path: &str, wrong: &mut Vec<String>) {
            let has: Vec<&str> = cmd
                .get_arguments()
                .filter_map(|a| a.get_long())
                .chain(["state", "json", "help", "version"])
                .collect();
            for arg in cmd.get_arguments() {
                let help = arg
                    .get_long_help()
                    .or(arg.get_help())
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                for word in help.split("--").skip(1) {
                    let flag: String = word
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                        .collect();
                    if !flag.is_empty() && !has.contains(&flag.as_str()) {
                        wrong.push(format!(
                            "{path} --{}: names --{flag}",
                            arg.get_long().unwrap_or("?")
                        ));
                    }
                }
            }
            for sub in cmd.get_subcommands() {
                walk(sub, &format!("{path} {}", sub.get_name()), wrong);
            }
        }
        let mut wrong = vec![];
        walk(&Cli::command(), "bigman", &mut wrong);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
