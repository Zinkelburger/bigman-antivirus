//! How Bigman hands work to root.
//!
//! Every root change is an operation of Bigman's administrator entry point
//! (bigman_admin): a root-owned program the packages install at
//! [`bigman_admin::PACKAGED_PATH`], with one polkit action per operation, so
//! the password dialog says what will change and an organization can allow or
//! forbid each one. The daemon uses it when it is installed there with its
//! polkit policy and both pass the root-only rule ([`root_only`]). The preview
//! comes from that program's own `--explain`, and the real run is given the
//! explanation's digest and refuses if its steps differ, so what the preview
//! shows is what runs.
//!
//! Without the entry point (a build from source under ~/.local), an operation
//! that is one command still runs as that command through pkexec, every
//! program by full path: polkit's own dialog then shows the command line. An
//! operation of several steps is refused with the commands to run yourself,
//! because polkit would show only `sh -c` and part of a script.
//!
//! Everything root runs is a file only root could have replaced: pkexec
//! itself, and every program named to it, by its full path in a system
//! directory. pkexec looks a bare program name up in the caller's PATH
//! (polkit's pkexec.c, `g_find_program_in_path`, before it clears the
//! environment), and a program running as you can set that PATH.
use crate::runner::{self, Cancel};
use anyhow::{bail, Context, Result};
use bigman_admin::{
    ops::Op,
    plan::{render, render_for_sudo, Step},
    system::{stand_in, stand_ins_from_env, RealSystem},
    Outcome, Report, PACKAGED_PATH, POLICY_PATH,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

/// Tests only, and only in debug builds that do not run as root: a folder of
/// stand-ins for pkexec, bigman-admin and the programs they run. See
/// [`bigman_admin::system::STAND_INS`].
pub const STAND_INS: &str = bigman_admin::system::STAND_INS;

/// The word the test suites ask each program with before they start; see
/// [`bigman_admin::system::STAND_INS_PROBE`].
pub const STAND_INS_PROBE: &str = bigman_admin::system::STAND_INS_PROBE;

/// This process's answer to [`STAND_INS_PROBE`], as its exit status: 0 when it
/// takes pkexec and the programs root runs from the stand-in folder, 1 when it
/// would run the system's own.
pub fn answer_stand_ins_probe() -> i32 {
    bigman_admin::system::answer_stand_ins_probe(stand_ins_from_env().as_deref())
}

/// Ok when nobody but root could have replaced `path`; otherwise why not.
pub fn root_only(path: &Path) -> Result<()> {
    bigman_canary_helper::trust::root_only(path).map_err(anyhow::Error::msg)
}

/// The system's own copy of the program `name`, by full path: the first system
/// directory that has it, and only when root alone could have put it there.
pub fn system_program(name: &str) -> Result<PathBuf> {
    bigman_admin::system::system_program(name, stand_ins_from_env().as_deref()).map_err(|e| {
        if e.contains("is not installed") {
            anyhow::anyhow!("{name} is not installed in /usr/bin or /usr/sbin, so Bigman cannot ask for administrator approval to run it")
        } else {
            anyhow::Error::msg(e)
        }
    })
}

/// What reaches root, keyed by what is run (an entry-point operation's
/// arguments, or a command started as root another way, such as a system
/// service through systemctl), each with the fingerprint of its steps.
pub type Intents = BTreeMap<Vec<String>, String>;

thread_local! {
    /// While a preview is being worked out: what it showed would reach root.
    static RECORDING: RefCell<Option<Intents>> = const { RefCell::new(None) };
    /// While an Apply runs: what the preview the person saw would run as root.
    static PREVIEWED: RefCell<Option<Intents>> = const { RefCell::new(None) };
}

/// Refused when what would run as root now differs from the preview.
pub const CHANGED: &str =
    "The system changed since the change was previewed, so nothing was changed. Preview it again.";
/// Refused when a change would reach root without a preview behind it.
pub const PREVIEW_FIRST: &str = "This change is made as root, so Bigman makes it only as it was previewed. Preview it first, then apply that preview.";

/// Runs `f` (working out a preview) and returns what it showed would reach
/// root: each operation whose preview was rendered (`Explained::shown`) and
/// each command noted with `note_command`. Explanations used only to decide
/// what to offer are not counted.
pub fn recording<T>(f: impl FnOnce() -> T) -> (T, Intents) {
    let outer = RECORDING.with(|r| r.replace(Some(Intents::new())));
    let out = f();
    let got = RECORDING.with(|r| r.replace(outer)).unwrap_or_default();
    // A preview worked out inside another still counts for the outer one.
    RECORDING.with(|r| {
        if let Some(o) = r.borrow_mut().as_mut() {
            o.extend(got.clone());
        }
    });
    (out, got)
}

/// Runs `f` (applying a change) allowing root to run only what `intents`, the
/// preview the person saw, said it would: anything else, or the same with
/// other steps, is refused (`authorize`).
pub fn previewed<T>(intents: Intents, f: impl FnOnce() -> T) -> T {
    let outer = PREVIEWED.with(|p| p.replace(Some(intents)));
    let out = f();
    PREVIEWED.with(|p| p.replace(outer));
    out
}

fn note(key: Vec<String>, digest: &str) {
    RECORDING.with(|r| {
        if let Some(map) = r.borrow_mut().as_mut() {
            map.insert(key, digest.to_string());
        }
    });
}

/// Whether `key` may reach root now with steps whose fingerprint is `digest`:
/// only inside `previewed`, and only as the preview showed it.
fn authorize(key: &[String], digest: &str) -> Result<()> {
    PREVIEWED.with(|p| match p.borrow().as_ref() {
        None => bail!(PREVIEW_FIRST),
        Some(map) => match map.get(key) {
            Some(d) if d == digest => Ok(()),
            Some(_) => bail!(CHANGED),
            None => bail!("{CHANGED} (The preview did not include {}.)", show(key)),
        },
    })
}

/// A command started as root by another route than the entry point (a system
/// service through systemctl): noted while a preview is worked out, and
/// checked against it before it runs.
pub fn note_command(command: &[String]) {
    note(
        command.to_vec(),
        &crate::store::digest(show(command).as_bytes()),
    );
}

pub fn authorize_command(command: &[String]) -> Result<()> {
    authorize(command, &crate::store::digest(show(command).as_bytes()))
}

/// The administrator entry point, when it can be used: the packaged program
/// and its polkit policy, both root's alone. Debug builds given a stand-in
/// folder use a `bigman-admin` stand-in from it, if there is one.
pub fn entry_point() -> Option<PathBuf> {
    if let Some(dir) = stand_ins_from_env() {
        return stand_in(&dir, "bigman-admin").ok();
    }
    let (program, policy) = (Path::new(PACKAGED_PATH), Path::new(POLICY_PATH));
    (root_only(program).is_ok() && root_only(policy).is_ok()).then(|| program.into())
}

/// How an explained operation reaches root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Via {
    /// pkexec runs the entry point; `command` is the whole command line.
    EntryPoint { command: Vec<String> },
    /// No entry point, one command: pkexec runs it directly.
    Command { command: Vec<String> },
    /// No entry point and several steps: Bigman does not run it.
    Refused { why: String },
}

/// An operation as it would run now: the entry point's report (or the same
/// report worked out here, without it) and how it reaches root.
#[derive(Debug, Clone)]
pub struct Explained {
    pub op: Op,
    pub report: Report,
    pub via: Via,
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The report bigman-admin printed, or why there is none.
fn parse_report(stdout: &str, stderr: &str) -> Result<Report> {
    serde_json::from_str(stdout.trim()).with_context(|| {
        format!(
            "Bigman's administrator helper did not report what it did.\n{}",
            stderr.trim()
        )
    })
}

/// What `op` would do now and how it would reach root. Nothing changes.
pub fn explain(op: &Op) -> Result<Explained> {
    let entry = entry_point();
    let report = match &entry {
        Some(program) => {
            let mut cmd = Command::new(program);
            cmd.arg("--explain").args(op.argv());
            let o = runner::run(&mut cmd, 60, &runner::cancel())?;
            parse_report(&o.stdout, &o.stderr)?
        }
        None => bigman_admin::explain(op, &RealSystem::for_you()),
    };
    if report.outcome != Outcome::Explained {
        bail!(
            "{}",
            report
                .error
                .clone()
                .unwrap_or_else(|| "This change does not apply now.".into())
        );
    }
    let pkexec = || system_program("pkexec").map(|p| text(&p));
    let via = match (&entry, report.steps.as_slice()) {
        (Some(program), _) => {
            let mut command = vec![pkexec()?, text(program)];
            command.extend(op.argv());
            command.push(format!("--expect={}", report.digest));
            Via::EntryPoint { command }
        }
        (None, [Step::Run(argv)]) => {
            let mut command = vec![pkexec()?];
            command.extend(argv.iter().cloned());
            Via::Command { command }
        }
        (None, steps) => Via::Refused {
            why: format!(
                "This change takes {} steps as root. Bigman makes a change of more than one step only through its administrator helper, so that the password dialog says what will change; the helper comes with the Bigman package for your distribution (.deb, .rpm or the Arch package). Without it, you can make the change yourself with these commands:\n\n{}",
                steps.len(),
                render_for_sudo(steps)
            ),
        },
    };
    Ok(Explained {
        op: op.clone(),
        report,
        via,
    })
}

/// Why `op` cannot be made on this computer as it is installed, when it
/// cannot: the operation's own reason (the Bigman package is missing, no
/// package manager it knows), or that it takes several steps as root and there
/// is no administrator helper. None when a preview would offer it, or when
/// there is simply nothing to change. Worked out here, without asking the
/// helper, so views can say why instead of offering a button that fails.
pub fn unavailable(op: &Op) -> Option<String> {
    let report = bigman_admin::explain(op, &RealSystem::for_you());
    if report.outcome != Outcome::Explained {
        let why = report.error.unwrap_or_default();
        return (!why.is_empty() && !why.starts_with("Nothing to change")).then_some(why);
    }
    (entry_point().is_none() && report.steps.len() > 1).then(|| {
        "It takes several steps as root, which Bigman makes only through its administrator helper; the helper comes with the Bigman package for your distribution (.deb, .rpm or the Arch package).".to_string()
    })
}

/// What polkit puts in its dialog for pkexec's default action: the command
/// line, cut to its first 38 and last 37 characters when it is longer than
/// 80 (polkit's pkexec.c, `cmdline_short`).
pub fn default_prompt(command_line: &str) -> String {
    let short = if command_line.len() > 80 && command_line.is_ascii() {
        format!(
            "{} ... {}",
            &command_line[..38],
            &command_line[command_line.len() - 37..]
        )
    } else {
        command_line.to_string()
    };
    format!("Authentication is needed to run `{short}' as the super user")
}

/// What a preview shows about an explained operation.
pub struct Shown {
    /// One sentence: who asks for what, then who runs the commands below.
    pub who: String,
    pub facts: Vec<(String, String)>,
    /// The steps, one command per line.
    pub details: String,
    pub details_label: String,
}

impl Explained {
    /// What a preview shows. Working it out inside `recording` notes the
    /// operation and its steps as shown, which is all an Apply may then run.
    pub fn shown(&self) -> Result<Shown> {
        if !matches!(self.via, Via::Refused { .. }) {
            note(self.op.argv(), &self.report.digest);
        }
        let details = render(&self.report.steps);
        Ok(match &self.via {
            Via::EntryPoint { command } => {
                // pkexec's command_line: the program as given and its arguments.
                let command_line = command[1..].join(" ");
                Shown {
                    who: "Polkit asks for an administrator password with the message below, then Bigman's administrator helper makes the change as root.".into(),
                    facts: vec![
                        ("Password prompt".into(), self.report.message.replace("$(command_line)", &command_line)),
                        ("Polkit action".into(), self.report.action.clone()),
                        ("Command line".into(), show(command)),
                    ],
                    details,
                    details_label: "What the helper runs as root".into(),
                }
            }
            Via::Command { command } => Shown {
                who: "Polkit asks for your password, then this command runs as administrator."
                    .into(),
                facts: vec![
                    (
                        "Password prompt".into(),
                        default_prompt(&command[1..].join(" ")),
                    ),
                    (
                        "Polkit action".into(),
                        "org.freedesktop.policykit.exec".into(),
                    ),
                    ("Command line".into(), show(command)),
                ],
                details,
                details_label: "The command run as administrator".into(),
            },
            Via::Refused { why } => bail!("{why}"),
        })
    }
}

/// Runs `op` as root, as explained a moment before, and returns the report.
/// An error when approval was not given or the change did not complete; the
/// error says what, if anything, changed.
pub fn run(op: &Op, stop: &Cancel) -> Result<Report> {
    // Unit tests never put a password dialog on the desktop: without stand-ins
    // nothing here runs.
    if cfg!(test) && stand_ins_from_env().is_none() {
        bail!("Unit tests make root changes only with stand-in programs");
    }
    let explained = explain(op)?;
    // What runs now must be what the person was shown: the same operation
    // with the same steps. The entry point then refuses on its own if they
    // change again before it runs (--expect).
    authorize(&op.argv(), &explained.report.digest)?;
    let command = match &explained.via {
        Via::EntryPoint { command } | Via::Command { command } => command.clone(),
        Via::Refused { why } => bail!("{why}"),
    };
    // Under test pkexec is a stand-in or nothing runs (crate::acting).
    let mut cmd = crate::acting::command(&command[0])?;
    cmd.args(&command[1..]);
    let o = runner::run_in_terminal(&mut cmd, 900, stop)?;
    // pkexec exits 126 when the dialog is dismissed and 127 when approval is
    // refused or cannot be asked for; bigman-admin never uses either.
    if matches!(o.code, Some(126) | Some(127)) && o.stdout.trim().is_empty() {
        bail!(
            "Administrator approval was not given, so nothing changed.\n{}",
            o.stderr.trim()
        );
    }
    let report = match &explained.via {
        Via::EntryPoint { .. } => parse_report(&o.stdout, &o.stderr)?,
        _ => {
            let mut r = explained.report.clone();
            if o.ok() {
                r.outcome = Outcome::Done;
                r.ran = r.steps.len();
            } else {
                r.outcome = Outcome::Failed;
                r.error = Some(format!(
                    "exit {:?}\n{}\n{}",
                    o.code,
                    o.stdout.trim(),
                    o.stderr.trim()
                ));
            }
            r
        }
    };
    match report.outcome {
        Outcome::Done => Ok(report),
        Outcome::Refused => bail!("Nothing changed: {}", report.error.unwrap_or_default()),
        _ => Err(Incomplete::of(report).into()),
    }
}

/// A change made as root that stopped at a step that failed. The error says
/// which steps had run; a caller that keeps undo records reads `ran` and
/// `before` from it, since some of the change is in place.
#[derive(Debug)]
pub struct Incomplete {
    /// How many of the steps ran before the one that failed.
    pub ran: usize,
    /// How many steps the change has.
    pub steps: usize,
    /// What the change replaces, as the entry point reported it.
    pub before: Option<serde_json::Value>,
    message: String,
}

impl Incomplete {
    fn of(report: Report) -> Self {
        let ran = report.ran.min(report.steps.len());
        let done = render(&report.steps[..ran]);
        Self {
            ran,
            steps: report.steps.len(),
            before: report.before,
            message: format!(
                "The change did not complete. {}\n{}",
                if done.is_empty() {
                    "Nothing had changed yet.".to_string()
                } else {
                    format!("These steps had run:\n{done}\n")
                },
                report.error.unwrap_or_default()
            ),
        }
    }
}

impl std::fmt::Display for Incomplete {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Incomplete {}

/// A command as one line a reader can check, quoted for /bin/sh.
pub fn show(argv: &[String]) -> String {
    argv.iter()
        .map(|w| bigman_admin::plan::quote(w))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_that_stopped_part_way_says_what_ran_and_carries_it() {
        // The entry point's report of a failed run: two steps, one ran.
        let report: Report = serde_json::from_value(serde_json::json!({
            "version": 1,
            "operation": ["zone-close", "public", "1025-65535/tcp"],
            "action": "org.bigman.admin.zone-close",
            "message": "",
            "outcome": "failed",
            "steps": [
                {"run": ["/usr/bin/firewall-cmd", "--permanent", "--zone=public", "--remove-port=1025-65535/tcp"]},
                {"run": ["/usr/bin/firewall-cmd", "--reload"]}
            ],
            "ran": 1,
            "before": {"ports": ["1025-65535/tcp"]},
            "error": "firewall-cmd --reload failed"
        }))
        .unwrap();
        let e: anyhow::Error = Incomplete::of(report.clone()).into();
        let text = e.to_string();
        assert!(text.starts_with("The change did not complete. These steps had run:\n/usr/bin/firewall-cmd --permanent --zone=public --remove-port=1025-65535/tcp\n"), "{text}");
        assert!(text.ends_with("firewall-cmd --reload failed"), "{text}");
        assert!(
            !text.contains("--reload\n"),
            "the step that failed had not run"
        );
        let partial = e.downcast_ref::<Incomplete>().unwrap();
        assert_eq!((partial.ran, partial.steps), (1, 2));
        assert_eq!(
            partial.before,
            Some(serde_json::json!({"ports": ["1025-65535/tcp"]}))
        );
        // Nothing ran: there is nothing to undo, and the message says so.
        let none = Incomplete::of(Report { ran: 0, ..report });
        assert_eq!(none.ran, 0);
        assert!(none.to_string().contains("Nothing had changed yet."));
    }

    #[test]
    fn root_runs_only_what_a_preview_showed_with_the_same_steps() {
        let op = vec!["service-off.sshd".to_string()];
        let e = authorize(&op, "aa").unwrap_err().to_string();
        assert_eq!(
            e, PREVIEW_FIRST,
            "nothing reaches root outside an Apply of a preview"
        );
        let ((), shown) = recording(|| note(op.clone(), "aa"));
        assert_eq!(shown.get(&op).map(String::as_str), Some("aa"));
        previewed(shown.clone(), || {
            authorize(&op, "aa").unwrap();
            assert_eq!(
                authorize(&op, "bb").unwrap_err().to_string(),
                CHANGED,
                "same operation, other steps"
            );
            let other = vec!["firewall-off.firewalld".to_string()];
            assert!(
                authorize(&other, "aa")
                    .unwrap_err()
                    .to_string()
                    .starts_with(CHANGED),
                "not in the preview"
            );
        });
        assert_eq!(
            authorize(&op, "aa").unwrap_err().to_string(),
            PREVIEW_FIRST,
            "only while that Apply runs"
        );
        // Explaining without rendering a preview records nothing.
        let ((), none) = recording(|| ());
        assert!(none.is_empty());
        // A system service started as root is checked the same way.
        let start = vec![
            "/usr/bin/systemctl".to_string(),
            "start".into(),
            "--".into(),
            "x.service".into(),
        ];
        let ((), noted) = recording(|| note_command(&start));
        previewed(noted, || authorize_command(&start).unwrap());
        assert!(authorize_command(&start).is_err());
    }

    #[test]
    fn programs_for_root_come_from_system_directories_by_full_path() {
        if Path::new("/usr/bin/sh").exists() || Path::new("/bin/sh").exists() {
            let sh = system_program("sh").unwrap();
            assert!(sh.is_absolute() && sh.ends_with("sh"), "{}", sh.display());
        }
        for bad in [
            "",
            "./sh",
            "/home/ana/sh",
            "../sh",
            "/usr/bin/",
            "/usr/local/bin/sh",
        ] {
            assert!(system_program(bad).is_err(), "{bad}");
        }
        let e = system_program("bigman-no-such-program").unwrap_err();
        assert!(e.to_string().contains("not installed in /usr/bin"), "{e}");
        assert_eq!(
            show(&["/usr/bin/sh".into(), "-c".into(), "echo 'a b'".into()]),
            r"/usr/bin/sh -c 'echo '\''a b'\'''"
        );
    }

    /// Every Rust file of the workspace's programs.
    fn sources() -> Vec<(PathBuf, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut out = vec![];
        for dir in [
            "crates/core/src",
            "crates/cli/src",
            "crates/daemon/src",
            "crates/native-host/src",
            "crates/app/src-tauri/src",
            "crates/canary-helper/src",
        ] {
            for e in walkdir::WalkDir::new(root.join(dir)).into_iter().flatten() {
                if e.path().extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(e.path()).unwrap();
                    out.push((e.path().to_path_buf(), text));
                }
            }
        }
        out
    }

    #[test]
    fn only_this_module_hands_anything_to_root() {
        // pkexec is named here and nowhere else, and what this module runs
        // through it is an entry-point operation (Via::EntryPoint) or the
        // single command that operation is (Via::Command): a new action
        // cannot reach root with a script of its own.
        let files = sources();
        assert!(files.len() > 50, "found the sources");
        for (path, text) in &files {
            if path.ends_with("privileged.rs") {
                continue;
            }
            for needle in [
                "\"pkexec\"",
                "pkexec_script",
                "Command::new(\"sudo\")",
                "Command::new(\"su\")",
                "Command::new(\"doas\")",
            ] {
                assert!(!text.contains(needle), "{} names {needle}", path.display());
            }
        }
        let this = include_str!("privileged.rs");
        let code = &this[..this.find("#[cfg(test)]").unwrap()];
        assert_eq!(code.matches("system_program(\"pkexec\")").count(), 1);
        assert!(!code.contains("\"sh\"") && !code.contains("\"-c\""));
        assert_eq!(code.matches("Command::new(").count(), 1, "the explanation");
        assert_eq!(
            code.matches("crate::acting::command(&command[0])").count(),
            1,
            "the run"
        );
    }

    #[test]
    fn a_preview_renders_exactly_the_reported_steps() {
        let op = Op::parse(&[
            "zone-close".into(),
            "public".into(),
            "1025-65535/tcp".into(),
        ])
        .unwrap();
        // Built here, not explained on this computer: an explanation reads
        // firewalld, and a test must never reach the real system's services.
        let mut report = Report::refused(op.argv(), Some(&op), "");
        report.error = None;
        report.steps = vec![
            Step::Run(vec![
                "/usr/bin/firewall-cmd".into(),
                "--permanent".into(),
                "--zone=public".into(),
                "--remove-port=1025-65535/tcp".into(),
            ]),
            Step::Run(vec!["/usr/bin/firewall-cmd".into(), "--reload".into()]),
        ];
        report.outcome = Outcome::Explained;
        report.digest = bigman_admin::plan::digest(&report.steps);
        let command = vec![
            "/usr/bin/pkexec".to_string(),
            PACKAGED_PATH.into(),
            "zone-close".into(),
            "public".into(),
            "1025-65535/tcp".into(),
            format!("--expect={}", report.digest),
        ];
        let e = Explained {
            op: op.clone(),
            report: report.clone(),
            via: Via::EntryPoint {
                command: command.clone(),
            },
        };
        let s = e.shown().unwrap();
        assert_eq!(s.details, render(&report.steps));
        let fact = |label: &str| s.facts.iter().find(|(l, _)| l == label).unwrap().1.clone();
        assert_eq!(fact("Polkit action"), "org.bigman.admin.zone-close");
        assert_eq!(fact("Command line"), show(&command));
        // The message as polkit expands it from pkexec's command_line.
        assert!(fact("Password prompt").ends_with(&format!(
            "{PACKAGED_PATH} zone-close public 1025-65535/tcp --expect={}",
            report.digest
        )));
        assert!(!fact("Password prompt").contains("$("));
        let one = Explained {
            op,
            report: Report {
                steps: report.steps[..1].to_vec(),
                ..report
            },
            via: Via::Command {
                command: vec![
                    "/usr/bin/pkexec".into(),
                    "/usr/bin/firewall-cmd".into(),
                    "--reload".into(),
                ],
            },
        };
        let s = one.shown().unwrap();
        assert!(s.who.contains("Polkit asks for your password"));
        assert_eq!(
            s.facts[0].1,
            "Authentication is needed to run `/usr/bin/firewall-cmd --reload' as the super user"
        );
        assert_eq!(s.facts[1].1, "org.freedesktop.policykit.exec");
    }

    #[test]
    fn the_default_prompt_is_cut_as_polkit_cuts_it() {
        assert_eq!(
            default_prompt("/usr/bin/systemctl disable --now sshd.service"),
            "Authentication is needed to run `/usr/bin/systemctl disable --now sshd.service' as the super user"
        );
        let long = format!(
            "/usr/bin/firewall-cmd --permanent --zone=FedoraWorkstation {}",
            "x".repeat(60)
        );
        let p = default_prompt(&long);
        assert!(
            p.contains(&format!("{} ... {}", &long[..38], &long[long.len() - 37..])),
            "{p}"
        );
    }

    #[test]
    fn without_the_entry_point_several_steps_are_refused_with_the_commands() {
        if stand_ins_from_env().is_some() || entry_point().is_some() {
            return;
        }
        // Explaining changes nothing and needs nothing installed beyond what
        // it reads; a sysctl change is a file and a command.
        let op = Op::parse(&["sysctl-set.kptr-restrict".to_string()]).unwrap();
        if let Ok(e) = explain(&op) {
            let Via::Refused { why } = &e.via else {
                panic!("{:?}", e.via)
            };
            assert!(why.contains("Bigman package"), "{why}");
            assert!(
                why.contains("| sudo tee /etc/sysctl.d/90-bigman-kptr-restrict.conf"),
                "{why}"
            );
            assert!(e.shown().is_err());
            // And it never reaches pkexec.
            assert!(run(&op, &runner::cancel()).is_err());
        }
    }
}
