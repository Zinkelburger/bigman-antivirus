//! bigman-admin: Bigman's administrator entry point.
//!
//! Every change to the computer that Bigman asks an administrator to approve
//! goes through this one root-owned program, installed by the Bigman packages
//! at [`PACKAGED_PATH`], with a closed set of named operations ([`ops::Op`]).
//! (Not everything of Bigman's that runs as root does: the canary helper is a
//! root service of its own that runs usermod, the package manager runs
//! `bigman receipt` as root from the hook this program installs, and starting
//! a system service again is authorized by systemd under its own polkit
//! action.) Each operation is its own polkit action
//! (`org.bigman.admin.<name>`, [`policy`]), so the password dialog shows a
//! sentence that says what will change, and an organization can allow or
//! forbid one operation with a polkit rule.
//!
//! What it holds to:
//! - it takes only an operation name from a fixed table and values checked
//!   against what that operation could have replaced: never a path, a command
//!   or free text;
//! - it reads the system's current state itself ([`plan::plan`]) and works out
//!   the steps from it; `--explain` prints exactly those steps without changing
//!   anything, and a real run given the explanation's digest refuses when its
//!   steps differ;
//! - it runs only as root (a real run), clears its environment and puts back
//!   the resource limits and ignored signals pkexec passes on
//!   ([`exec::reset_inherited`]), runs programs
//!   by full path from system directories only root can change, with a fixed
//!   environment, writes files itself rather than through a shell, and relies
//!   on no file another account could have replaced;
//! - the account an operation is for (joining a group, allowing locking) is the
//!   one pkexec names in PKEXEC_UID, never an argument;
//! - it prints one JSON [`Report`] on standard output.
pub mod exec;
pub mod hook;
pub mod ops;
pub mod plan;
pub mod policy;
pub mod system;

use ops::Op;
use plan::{Plan, Step, System};
use serde::{Deserialize, Serialize};

/// Where the packages install this program. pkexec matches actions against
/// the program's real path, so this is also every action's exec.path.
pub const PACKAGED_PATH: &str = "/usr/libexec/bigman/bigman-admin";
/// The polkit policy the packages install: one action per operation.
pub const POLICY_PATH: &str = "/usr/share/polkit-1/actions/org.bigman.admin.policy";
/// Every action ID is this, a period, and the operation's name.
pub const ACTION_PREFIX: &str = "org.bigman.admin";
/// The only environment the programs root runs get.
pub const ENVIRONMENT: &[(&str, &str)] = &[
    ("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"),
    ("LC_ALL", "C"),
    ("HOME", "/root"),
    ("DEBIAN_FRONTEND", "noninteractive"),
];
/// The report format's version.
pub const REPORT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// `--explain`: the steps a run would perform now; nothing changed.
    Explained,
    /// Every step ran.
    Done,
    /// Refused before anything changed.
    Refused,
    /// A step failed; `ran` steps before it had run.
    Failed,
}

/// What bigman-admin prints: the operation, its polkit action and message,
/// the steps, and what happened.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Report {
    pub version: u32,
    /// The operation's name and values, as given.
    pub operation: Vec<String>,
    pub action: String,
    pub message: String,
    pub outcome: Outcome,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The steps' fingerprint ([`plan::digest`]).
    #[serde(default)]
    pub digest: String,
    /// Steps that ran.
    #[serde(default)]
    pub ran: usize,
    /// What the change replaces, for its undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Report {
    fn new(argv: Vec<String>, op: Option<&Op>, outcome: Outcome) -> Self {
        Self {
            version: REPORT_VERSION,
            operation: argv,
            action: op.map(Op::action_id).unwrap_or_default(),
            message: op.map(Op::message).unwrap_or_default(),
            outcome,
            steps: vec![],
            digest: String::new(),
            ran: 0,
            before: None,
            error: None,
        }
    }

    pub fn refused(argv: Vec<String>, op: Option<&Op>, why: impl Into<String>) -> Self {
        Self {
            error: Some(why.into()),
            ..Self::new(argv, op, Outcome::Refused)
        }
    }

    fn with_plan(mut self, plan: Plan) -> Self {
        self.digest = plan::digest(&plan.steps);
        self.steps = plan.steps;
        self.before = plan.before;
        self
    }

    /// The process exit status for this report.
    pub fn exit_code(&self) -> i32 {
        match self.outcome {
            Outcome::Explained | Outcome::Done => 0,
            Outcome::Refused => 1,
            Outcome::Failed => 2,
        }
    }
}

/// The steps `op` would perform now, changing nothing.
pub fn explain(op: &Op, sys: &dyn System) -> Report {
    let argv = op.argv();
    match plan::plan(op, sys) {
        Ok(p) => Report::new(argv, Some(op), Outcome::Explained).with_plan(p),
        Err(why) => Report::refused(argv, Some(op), why),
    }
}

/// Works the steps out again, refuses when they differ from the explanation
/// whose digest is `expect`, checks what only root can check, and performs them.
pub fn perform(op: &Op, sys: &dyn System, expect: Option<&str>, exec: &exec::Exec) -> Report {
    let argv = op.argv();
    let p = match plan::plan(op, sys) {
        Ok(p) => p,
        Err(why) => return Report::refused(argv, Some(op), why),
    };
    let mut report = Report::new(argv.clone(), Some(op), Outcome::Done).with_plan(p);
    if expect.is_some_and(|e| e != report.digest) {
        report.outcome = Outcome::Refused;
        report.error = Some("The system changed since the change was previewed, so nothing was changed. Preview it again.".into());
        return report;
    }
    if let Err(why) = plan::root_checks(op, sys) {
        report.outcome = Outcome::Refused;
        report.error = Some(why);
        return report;
    }
    match exec.steps(&report.steps) {
        Ok(n) => report.ran = n,
        Err((n, why)) => {
            report.ran = n;
            report.outcome = Outcome::Failed;
            report.error = Some(why);
        }
    }
    report
}

/// A digest as `--expect=` takes it.
pub fn valid_digest(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plan::tests::Fake;

    fn record() -> exec::Exec {
        exec::Exec {
            check: |_| Ok(()),
            chown_root: false,
        }
    }

    #[test]
    fn a_run_performs_exactly_what_was_explained_or_nothing() {
        let sys = Fake {
            root: true,
            ..Fake::default()
        };
        // An operation that does not apply is refused by both.
        let op = Op::parse(&["service-off.sshd".to_string()]).unwrap();
        let e = explain(&op, &sys);
        assert_eq!(e.outcome, Outcome::Refused);
        assert_eq!(
            perform(&op, &sys, None, &record()).outcome,
            Outcome::Refused
        );
        // A zone change: the explanation's digest is what the run checks.
        let mut sys = Fake {
            root: true,
            ..Fake::default()
        };
        sys.zones
            .insert("public".into(), vec!["1025-65535/tcp".into()]);
        let op = Op::parse(&[
            "zone-close".into(),
            "public".into(),
            "1025-65535/tcp".into(),
        ])
        .unwrap();
        let e = explain(&op, &sys);
        assert_eq!(e.outcome, Outcome::Explained);
        assert_eq!(e.action, "org.bigman.admin.zone-close");
        assert!(valid_digest(&e.digest));
        assert_eq!(
            e.before,
            Some(serde_json::json!({"ports": ["1025-65535/tcp"]}))
        );
        let stale = perform(&op, &sys, Some("0000000000000000"), &record());
        assert_eq!((stale.outcome, stale.ran), (Outcome::Refused, 0));
        assert!(stale.error.unwrap().contains("changed since"));
        // The fake's firewall-cmd is /usr/bin/firewall-cmd; unit tests never
        // run it (exec::test_may_perform), so the first step fails and the
        // report says so. Run for real, it would change this computer's
        // firewall, and as the person it puts a polkit dialog on the desktop.
        let run = perform(&op, &sys, Some(&e.digest), &record());
        assert_eq!(run.steps, e.steps, "the run's steps are the explanation's");
        assert_eq!((run.outcome, run.ran), (Outcome::Failed, 0));
        // Root-only checks refuse before any step.
        sys.zones.clear();
        let refused = perform(&op, &sys, Some(&e.digest), &record());
        assert_eq!((refused.outcome, refused.ran), (Outcome::Refused, 0));
        let text = serde_json::to_string(&refused).unwrap();
        assert_eq!(serde_json::from_str::<Report>(&text).unwrap(), refused);
        assert!(!valid_digest("ABCDEF0123456789") && !valid_digest("123"));
    }
}
