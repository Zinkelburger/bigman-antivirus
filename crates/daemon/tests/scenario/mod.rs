//! Shared by the scenario tests: the table of break-ins (`table`), a daemon on
//! a clock of its own (`world`) and the built bigmand (`bigmand`). See
//! docs/scenarios.md for what the suite shows.
#![allow(dead_code)] // each test file uses its own part
pub mod bigmand;
pub mod files;
pub mod table;
pub mod world;

use bigman_core::model::{Finding, Severity};
use table::{Scenario, SCENARIOS};

/// How you hear about it with the settings Bigman comes with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// A desktop notification, once entries have gathered for half a minute.
    PopsUp,
    /// A desktop notification from the decoy monitor itself, without the wait.
    PopsUpAtOnce,
    /// An entry to review in Overview, and no notification.
    Waits,
    /// Found only when you check the file or folder.
    WhenChecked,
    /// A line in Activity with nothing to review.
    Activity,
    Missed,
}

/// What a test saw Bigman do.
#[derive(Debug)]
pub struct Seen {
    pub told: Told,
    pub finds: Option<(String, Severity)>,
    /// Seconds until the entry.
    pub after: Option<u64>,
    /// The entry's sentence, and the finding's when it has one of its own.
    pub text: String,
}

impl Seen {
    pub fn nothing() -> Seen {
        Seen {
            told: Told::Missed,
            finds: None,
            after: None,
            text: String::new(),
        }
    }
    /// A check the person asked for, about something Bigman had not mentioned.
    pub fn checked(findings: &[Finding], rule: &str) -> Seen {
        let f = findings
            .iter()
            .filter(|f| f.rule == rule)
            .max_by_key(|f| f.severity);
        Seen {
            told: if f.is_some() {
                Told::WhenChecked
            } else {
                Told::Missed
            },
            finds: f.map(|f| (f.rule.clone(), f.severity)),
            after: None,
            text: f.map(|f| f.summary.clone()).unwrap_or_else(|| {
                let all: Vec<_> = findings.iter().map(|f| (&f.rule, f.severity)).collect();
                format!("the check found {all:?}")
            }),
        }
    }
}

pub fn scenario(id: &str) -> &'static Scenario {
    SCENARIOS
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no scenario {id} in tests/scenario/table.rs"))
}

/// Compares what happened with the table. `slack` is what a busy computer may
/// add to the time: 0 on a clock of the test's own, more for a real process.
pub fn compare(id: &str, seen: &Seen, slack: u64) -> Result<(), String> {
    let s = scenario(id);
    // Shown by `cargo test -- --nocapture`: the result behind each row.
    eprintln!("{id}: {seen:?}");
    let finds = s.finds.map(|(rule, severity)| (rule.to_string(), severity));
    let mut wrong = vec![];
    if seen.told != s.told {
        wrong.push(format!(
            "told: {:?}, the table says {:?}",
            seen.told, s.told
        ));
    }
    if seen.finds != finds {
        wrong.push(format!("finds: {:?}, the table says {finds:?}", seen.finds));
    }
    match (seen.after, s.within) {
        (None, None) => {}
        (Some(after), Some(within)) if after <= within + slack => {}
        (after, within) => wrong.push(format!(
            "after {after:?} s, the table says within {within:?} s"
        )),
    }
    if !seen.text.contains(s.says) {
        wrong.push(format!("does not say {:?}", s.says));
    }
    if wrong.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{id}: {}\n  Bigman said: {:?}",
        wrong.join("; "),
        seen.text
    ))
}

/// `compare`, failing the test.
pub fn check(id: &str, seen: &Seen) {
    if let Err(e) = compare(id, seen, 0) {
        panic!("{e}");
    }
}
