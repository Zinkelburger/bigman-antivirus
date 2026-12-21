//! The usage log: what you, and AI agents running `bigman`, open and press, so
//! someone (or a model you ask) can read later what gets used, what is ignored
//! and what interrupts. It is off until you turn it on, stays in Bigman's
//! private folder, and nothing sends it anywhere.
//!
//! It holds names of Bigman's own views, buttons, commands and rules, never what
//! they were about: no paths, arguments, addresses or finding text.
use crate::store::Store;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::{BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
};
use ts_rs::TS;

const LOG: &str = "usage.jsonl";
const OLDER: &str = "usage.older.jsonl";
const SWITCH: &str = "usage.json";
/// At this size the log becomes the older log, replacing the one before it.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Longest name kept, and most entries taken from one request.
const MAX_NAME: usize = 80;
const MAX_ENTRIES: usize = 500;
/// Time with no entry after which the window counts as left alone, so a night
/// with Bigman open is not eight hours of reading Overview.
const IDLE_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum UsageKind {
    /// The window was opened or came back.
    Open,
    /// A view was shown: "overview", "protect/running".
    View,
    /// A control was pressed, by its own label.
    Press,
    /// The window was hidden or closed.
    Close,
    /// A `bigman` command ran.
    Command,
    /// A desktop notification was shown, by the rule behind it.
    Notification,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct UsageEntry {
    /// Unix seconds.
    pub at: u64,
    /// "you", "bigman", or the agent's name.
    pub by: String,
    pub kind: UsageKind,
    pub name: String,
}

/// Whether the log is kept, and where.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct UsageLog {
    pub on: bool,
    pub path: PathBuf,
}

/// Whether a usage log was ever turned on in this state folder, without making
/// the folder.
pub fn kept_in(root: &std::path::Path) -> bool {
    root.join(SWITCH).is_file()
}

pub fn log(store: &Store) -> UsageLog {
    UsageLog {
        on: store.read::<bool>(SWITCH).unwrap_or(false),
        path: store.root.join(LOG),
    }
}

/// Turning it off stops adding to the log; what is there stays until you delete it.
pub fn turn(store: &Store, on: bool) -> Result<UsageLog> {
    store.write(SWITCH, &on)?;
    Ok(log(store))
}

/// A name as kept: one line, short, and nothing that looks like a path or an
/// address, whatever the caller sent.
fn tidy(name: &str) -> String {
    let word = |w: &str| {
        let digits = w.chars().filter(char::is_ascii_digit).count();
        if w.starts_with(['/', '~']) || w.contains("://") || w.contains('@') || digits > 4 {
            "…".to_string()
        } else {
            w.to_string()
        }
    };
    let joined = crate::model::clean(name)
        .split_whitespace()
        .map(word)
        .collect::<Vec<_>>()
        .join(" ");
    joined.chars().take(MAX_NAME).collect()
}

/// Adds entries, if the log is on. Whole lines in one write, so the app's and a
/// command's entries never mix.
pub fn add(store: &Store, entries: &[UsageEntry]) -> Result<()> {
    if entries.is_empty() || !log(store).on {
        return Ok(());
    }
    let mut text = String::new();
    for e in entries.iter().take(MAX_ENTRIES) {
        let kept = UsageEntry {
            by: tidy(&e.by),
            name: tidy(&e.name),
            ..e.clone()
        };
        text.push_str(&serde_json::to_string(&kept)?);
        text.push('\n');
    }
    let _one = store.lock("usage.lock")?;
    let path = store.path(LOG)?;
    if std::fs::symlink_metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        std::fs::rename(&path, store.path(OLDER)?)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&path)
        .with_context(|| format!("Cannot open {}", path.display()))?
        .write_all(text.as_bytes())?;
    Ok(())
}

/// The AI coding agent whose shell this is, from the variables those tools set
/// for the commands they run. A hint for the log, not proof of anything.
pub fn agent(var: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    [
        ("CLAUDECODE", "Claude Code"),
        ("CODEX_SANDBOX", "Codex"),
        ("CODEX_THREAD_ID", "Codex"),
        ("CURSOR_AGENT", "Cursor"),
        ("GEMINI_CLI", "Gemini CLI"),
        ("OPENCODE", "OpenCode"),
    ]
    .into_iter()
    .find(|(name, _)| var(name).is_some_and(|v| !v.is_empty()))
    .map(|(_, agent)| agent)
}

/// Every entry since `since`, oldest first. Lines that do not parse are skipped.
pub fn read(store: &Store, since: u64) -> Result<Vec<UsageEntry>> {
    let mut out = vec![];
    for name in [OLDER, LOG] {
        let Ok(file) = std::fs::File::open(store.path(name)?) else {
            continue;
        };
        out.extend(
            BufReader::new(file)
                .lines()
                .map_while(|l| l.ok())
                .filter_map(|l| serde_json::from_str::<UsageEntry>(&l).ok())
                .filter(|e| e.at >= since),
        );
    }
    out.sort_by_key(|e| e.at);
    Ok(out)
}

/// The log, added up: small enough to read, or to hand to a model.
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Summary {
    pub since: u64,
    pub entries: usize,
    /// Times the window was opened, and how long each stay lasted, in seconds.
    pub visits: Vec<u64>,
    /// Seconds each view was in front, and how often it was opened.
    pub views: BTreeMap<String, Seen>,
    pub presses: BTreeMap<String, u32>,
    pub notifications: BTreeMap<String, u32>,
    /// Windows closed within a minute of opening.
    pub short_visits: usize,
    /// `bigman` commands, by who ran them.
    pub commands: BTreeMap<String, BTreeMap<String, u32>>,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Seen {
    pub times: u32,
    pub seconds: u64,
}

pub fn summarize(entries: &[UsageEntry], since: u64) -> Summary {
    let mut s = Summary {
        since,
        entries: entries.len(),
        ..Default::default()
    };
    let mut opened: Option<u64> = None;
    let mut view: Option<String> = None;
    let mut last = 0;
    for e in entries {
        match e.kind {
            UsageKind::Command => {
                *s.commands
                    .entry(e.by.clone())
                    .or_default()
                    .entry(e.name.clone())
                    .or_default() += 1;
                continue;
            }
            UsageKind::Notification => {
                *s.notifications.entry(e.name.clone()).or_default() += 1;
                continue;
            }
            _ => {}
        }
        if let Some(v) = &view {
            s.views.entry(v.clone()).or_default().seconds +=
                e.at.saturating_sub(last).min(IDLE_SECS);
        }
        // An app that was killed never said it closed: its visit ended at the
        // last thing it wrote.
        let mut end = |from: Option<u64>, at: u64| {
            if let Some(from) = from {
                s.visits.push(at.saturating_sub(from));
            }
        };
        match e.kind {
            UsageKind::Open => {
                end(opened, last);
                opened = Some(e.at);
                view = None;
            }
            UsageKind::Close => {
                end(opened.take(), e.at);
                view = None;
            }
            UsageKind::View => {
                s.views.entry(e.name.clone()).or_default().times += 1;
                view = Some(e.name.clone());
            }
            _ => *s.presses.entry(e.name.clone()).or_default() += 1,
        }
        last = e.at;
    }
    if let Some(from) = opened {
        s.visits.push(last.saturating_sub(from));
    }
    s.short_visits = s.visits.iter().filter(|v| **v < 60).count();
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn entry(at: u64, by: &str, kind: UsageKind, name: &str) -> UsageEntry {
        UsageEntry {
            at,
            by: by.into(),
            kind,
            name: name.into(),
        }
    }

    #[test]
    fn nothing_is_written_until_it_is_turned_on() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let e = [entry(10, "you", UsageKind::View, "overview")];
        add(&store, &e).unwrap();
        assert!(!log(&store).path.exists());
        assert!(turn(&store, true).unwrap().on);
        add(&store, &e).unwrap();
        let mode = std::fs::metadata(log(&store).path).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o600);
        assert_eq!(read(&store, 0).unwrap(), e);
        assert!(read(&store, 11).unwrap().is_empty());
        turn(&store, false).unwrap();
        add(&store, &e).unwrap();
        assert_eq!(read(&store, 0).unwrap().len(), 1);
    }

    #[test]
    fn names_never_carry_paths_addresses_or_numbers_that_identify() {
        assert_eq!(tidy("Mark as reviewed"), "Mark as reviewed");
        assert_eq!(
            tidy("Open /home/sam/tax.pdf for sam@example.org at 10.20.30.40 https://x.example/a"),
            "Open … for … at … …"
        );
        assert_eq!(tidy("a\nb"), "a b");
        assert_eq!(tidy(&"x".repeat(500)).len(), MAX_NAME);
    }

    #[test]
    fn a_full_log_moves_aside_and_both_are_read() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        turn(&store, true).unwrap();
        let line = serde_json::to_string(&entry(1, "you", UsageKind::Press, "old")).unwrap() + "\n";
        let many = line.repeat(MAX_BYTES as usize / line.len() + 2);
        std::fs::write(log(&store).path, &many).unwrap();
        add(&store, &[entry(2, "you", UsageKind::Press, "new")]).unwrap();
        assert!(std::fs::metadata(log(&store).path).unwrap().len() < 200);
        let all = read(&store, 0).unwrap();
        assert_eq!(all.last().unwrap().name, "new");
        assert!(all.len() > 1_000);
    }

    #[test]
    fn adds_up_visits_views_and_who_ran_what() {
        use UsageKind::*;
        let s = summarize(
            &[
                entry(100, "you", Open, "window"),
                entry(100, "you", View, "overview"),
                entry(110, "bigman", Notification, "clamav.match"),
                entry(120, "you", Press, "Show more"),
                entry(130, "you", View, "protect/files"),
                entry(140, "you", Close, "window"),
                entry(200, "Claude Code", Command, "running"),
                // Killed without a word: the visit ends at its last entry.
                entry(1_000, "you", Open, "window"),
                entry(1_000, "you", View, "overview"),
                // Left open overnight: counted as five minutes, not eight hours.
                entry(30_000, "you", Press, "Show more"),
                entry(40_000, "you", Open, "window"),
            ],
            0,
        );
        assert_eq!(s.visits, [40, 29_000, 0]);
        assert_eq!(s.short_visits, 2);
        assert_eq!(s.views["overview"].times, 2);
        assert_eq!(s.views["overview"].seconds, 30 + 300 + 300);
        assert_eq!(s.views["protect/files"].seconds, 10);
        assert_eq!(s.presses["Show more"], 2);
        assert_eq!(s.notifications["clamav.match"], 1);
        assert_eq!(s.commands["Claude Code"]["running"], 1);
    }

    #[test]
    fn names_the_agent_whose_shell_it_is() {
        assert_eq!(
            agent(|v| (v == "CLAUDECODE").then(|| "1".into())),
            Some("Claude Code")
        );
        assert_eq!(agent(|v| (v == "CLAUDECODE").then(String::new)), None);
        assert_eq!(agent(|_| None), None);
    }
}
