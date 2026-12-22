//! Projects you already have, checked again after git brought in someone else's
//! changes: a pull, merge, checkout, reset or rebase. What a project already had
//! is remembered, so only what the update added is said. Git itself is not run;
//! the end of its own log of what moved the branch is read.
use super::{cursor, set_cursor, Ctx};
use crate::{
    checks::route,
    model::{Finding, Link, Observation, Report, Severity, SourceId},
    store::{digest, home, Store},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::OpenOptions,
    io::{Read, Seek, SeekFrom},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::LazyLock,
};

const NAME: &str = "project-updates";
/// Seconds between looks at the logs, which is one stat per project.
const EVERY: u64 = 10;
/// Seconds between first checks of projects that were there before, so that
/// a folder full of them is not read in one go.
const FIRST_EVERY: u64 = 30;
/// Longest part of a log that is read, from its end.
const TAIL: u64 = 64 * 1024;
/// Findings remembered per project.
const REMEMBERED: usize = 2_000;
/// What git writes in its log when changes came from elsewhere. Your own
/// commits, and the clone itself, are not among them.
const ARRIVED: [&str; 7] = [
    "pull",
    "merge",
    "checkout",
    "reset",
    "rebase",
    "am",
    "cherry-pick",
];

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Known {
    /// The log's size and time when it was last read.
    stamp: String,
    /// Its last line then.
    line: String,
    /// What the project has had, as digests.
    had: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Pulls {
    known: Option<BTreeMap<PathBuf, Known>>,
    next_look: u64,
    next_first: u64,
    /// Without pauses, for tests.
    pub(super) eager: bool,
}

/// The folder git keeps for this project: `.git`, or where a worktree's points.
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let git = dir.join(".git");
    let meta = std::fs::symlink_metadata(&git).ok()?;
    if meta.is_dir() {
        return Some(git);
    }
    let text = String::from_utf8(crate::store::read_file(&git, 4096).ok()?).ok()?;
    Some(dir.join(text.strip_prefix("gitdir:")?.trim()))
}

fn stamp(log: &Path) -> Option<(String, u64)> {
    let m = std::fs::symlink_metadata(log).ok()?;
    m.is_file().then(|| {
        (
            format!("{}:{}:{}", m.len(), m.mtime(), m.mtime_nsec()),
            m.mtime().max(0) as u64,
        )
    })
}

/// The last lines of the log. The first can be cut off.
fn tail(log: &Path) -> Option<Vec<String>> {
    let mut f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(log)
        .ok()?;
    let len = f.metadata().ok().filter(|m| m.is_file())?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = vec![];
    f.take(TAIL).read_to_end(&mut bytes).ok()?;
    Some(
        String::from_utf8_lossy(&bytes)
            .lines()
            .map(String::from)
            .collect(),
    )
}

/// What git did, from a log line: "pull: Fast-forward".
fn action(line: &str) -> &str {
    line.split_once('\t').map_or("", |(_, what)| what)
}

/// The last change from elsewhere after the line that was last when the log was
/// read before. Without that line (git trims its log), all of them count.
fn arrived<'a>(lines: &'a [String], before: &str) -> Option<&'a str> {
    let new = lines
        .iter()
        .rposition(|l| l == before)
        .map_or(0, |at| at + 1);
    lines[new..].iter().map(|l| action(l)).rfind(|what| {
        let verb = what.split([' ', ':']).next().unwrap_or("");
        ARRIVED.contains(&verb)
    })
}

/// A finding without its line numbers, which any edit above it moves.
fn mark(f: &Finding) -> String {
    static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bline \d+").unwrap());
    let evidence = LINE.replace_all(&f.evidence, "line");
    let text = format!("{}\n{:?}\n{}\n{evidence}", f.rule, f.severity, f.summary);
    digest(text.as_bytes())[..16].to_string()
}

impl Known {
    fn remember(&mut self, r: &Report) {
        for f in &r.findings {
            if self.had.len() < REMEMBERED {
                self.had.insert(mark(f));
            }
        }
    }
}

impl Pulls {
    fn known(&mut self, ctx: &Ctx) -> &mut BTreeMap<PathBuf, Known> {
        self.known.get_or_insert_with(|| {
            cursor(ctx.db, NAME)
                .and_then(|c| serde_json::from_str(&c).ok())
                .unwrap_or_default()
        })
    }

    fn save(&mut self, ctx: &Ctx) {
        if let Ok(text) = serde_json::to_string(self.known(ctx)) {
            set_cursor(ctx.db, NAME, &text);
        }
    }

    /// Remembers what a project had when it was first checked.
    pub(super) fn first(&mut self, ctx: &Ctx, dir: &Path, r: &Report) {
        let Some(log) = git_dir(dir).map(|g| g.join("logs/HEAD")) else {
            return;
        };
        let mut known = Known {
            stamp: stamp(&log).map(|s| s.0).unwrap_or_default(),
            line: tail(&log)
                .and_then(|l| l.last().cloned())
                .unwrap_or_default(),
            had: BTreeSet::new(),
        };
        known.remember(r);
        self.known(ctx).insert(dir.to_path_buf(), known);
        self.save(ctx);
    }

    /// Looks at the logs of the projects in `roots`, and checks at most one
    /// project: one that was updated, else one not seen before.
    pub(super) fn look(
        &mut self,
        ctx: &Ctx,
        roots: &[PathBuf],
        skip: &[PathBuf],
        settle: u64,
    ) -> Option<Observation> {
        if ctx.now < self.next_look {
            return None;
        }
        let eager = self.eager;
        self.next_look = ctx.now + if eager { 0 } else { EVERY };
        let mut unseen: Vec<(u64, PathBuf)> = vec![];
        let mut updated = None;
        let mut changed = false;
        for dir in roots
            .iter()
            .filter_map(|r| std::fs::read_dir(r).ok())
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|d| !skip.contains(d))
        {
            let Some(git) = git_dir(&dir) else { continue };
            let log = git.join("logs/HEAD");
            let Some((now_stamp, at)) = stamp(&log) else {
                continue;
            };
            let Some(known) = self.known(ctx).get_mut(&dir) else {
                unseen.push((at, dir));
                continue;
            };
            // Git may still be writing the files.
            if known.stamp == now_stamp || at + settle > ctx.now || git.join("index.lock").exists()
            {
                continue;
            }
            let Some(lines) = tail(&log) else { continue };
            match arrived(&lines, &known.line) {
                // One at a time; the others still differ at the next look.
                Some(_) if updated.is_some() => {}
                Some(what) => updated = Some((dir, what.to_string())),
                None => {
                    known.stamp = now_stamp;
                    known.line = lines.last().cloned().unwrap_or_default();
                    changed = true;
                }
            }
        }
        if changed {
            self.save(ctx);
        }
        if let Some((dir, what)) = updated {
            return self.again(ctx, &dir, &what);
        }
        if let Some((_, dir)) = unseen
            .into_iter()
            .max()
            .filter(|_| ctx.now >= self.next_first)
        {
            self.next_first = ctx.now + if eager { 0 } else { FIRST_EVERY };
            // What it has now is where it starts from; nothing is said about it.
            let r = quietly(ctx, &dir).unwrap_or_else(|_| Report::new("", ""));
            self.first(ctx, &dir, &r);
        }
        None
    }

    fn again(&mut self, ctx: &Ctx, dir: &Path, what: &str) -> Option<Observation> {
        let had = self
            .known(ctx)
            .get(dir)
            .map(|k| k.had.clone())
            .unwrap_or_default();
        let checked = quietly(ctx, dir);
        let empty = Report::new("", "");
        self.first(ctx, dir, checked.as_ref().unwrap_or(&empty));
        // Another branch may still have what this one lost, and going back to
        // it is not news.
        let known = self.known(ctx).get_mut(dir)?;
        known.had.extend(had.iter().cloned());
        let line = known.line.clone();
        self.save(ctx);
        let mut r = checked.ok()?;
        r.findings
            .retain(|f| f.severity != Severity::Info && !had.contains(&mark(f)));
        if r.findings.is_empty() {
            return None;
        }
        r.coverage.push(format!("Checked again after git recorded \"{what}\". Only what was not there at an earlier check is listed."));
        let subject = dir.display().to_string();
        super::downloads::IN_FLIGHT
            .lock()
            .unwrap()
            .insert(subject.clone());
        let saved = ctx.store.save(&r);
        let _ = ctx
            .db
            .touch(&format!("report-id:{}", r.id), SourceId::Scan, r.created);
        super::downloads::IN_FLIGHT.lock().unwrap().remove(&subject);
        Some(observation(ctx.now, dir, what, &line, &r, saved.is_ok()))
    }
}

/// The project check, with its report kept out of History.
fn quietly(ctx: &Ctx, dir: &Path) -> anyhow::Result<Report> {
    let root = ctx.store.root.join(NAME);
    let store = Store::open(Some(root.clone()))?;
    let r = route::project(&store, dir);
    let _ = std::fs::remove_dir_all(root);
    r
}

fn observation(
    at: u64,
    dir: &Path,
    what: &str,
    line: &str,
    r: &Report,
    saved: bool,
) -> Observation {
    let place = dir.strip_prefix(home()).map_or_else(
        |_| dir.display().to_string(),
        |p| format!("~/{}", p.display()),
    );
    let high = r
        .findings
        .iter()
        .filter(|f| f.severity == Severity::High)
        .count();
    let lead = crate::notify::lead(&r.findings).filter(|_| high > 0);
    let more = |n: usize| {
        if n > 1 {
            format!(" and {} more", n - 1)
        } else {
            String::new()
        }
    };
    Observation {
        at,
        source: SourceId::Project,
        key: format!(
            "project-update:{}:{}",
            dir.display(),
            &digest(line.as_bytes())[..16]
        ),
        rule: lead.map(|f| f.rule.clone()),
        // Workflows and the like change with most pulls. That is in Activity,
        // and does not ask for a decision each time.
        severity: if high > 0 {
            Severity::High
        } else {
            Severity::Info
        },
        summary: match lead {
            Some(f) => format!(
                "An update to {place} added: {}{}",
                f.summary,
                more(r.findings.len())
            ),
            None => match r.findings.len() {
                1 => format!("An update to {place} added one thing worth a look"),
                n => format!("An update to {place} added {n} things worth a look"),
            },
        },
        evidence: format!(
            "{}\nGit recorded: {what}{}",
            dir.display(),
            if high > 0 {
                "\nDo not open it in an editor or run it until you have read the findings."
            } else {
                ""
            }
        ),
        link: saved.then(|| Link::Report { id: r.id.clone() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_from_elsewhere_count_and_only_new_ones() {
        let line = |n: u32, what: &str| {
            format!(
                "{n:040x} {:040x} Sam <sam@example.org> 1766000000 +0000\t{what}",
                n + 1
            )
        };
        let log = [
            line(1, "clone: from https://example.org/x.git"),
            line(2, "pull --rebase origin main: Fast-forward"),
            line(3, "commit: pull the lever"),
        ];
        assert_eq!(
            arrived(&log, &log[0]),
            Some("pull --rebase origin main: Fast-forward")
        );
        assert_eq!(arrived(&log, &log[1]), None);
        assert_eq!(arrived(&log[2..], "trimmed away"), None);
        assert_eq!(
            arrived(&log, "trimmed away"),
            Some("pull --rebase origin main: Fast-forward")
        );
        assert_eq!(
            arrived(&[line(4, "commit (amend): x"), line(5, "amend")], ""),
            None
        );
        for what in [
            "merge origin/main: Merge made by the 'ort' strategy.",
            "checkout: moving from main to pr-7",
            "reset: moving to origin/main",
            "rebase (finish): returning to refs/heads/main",
        ] {
            assert!(arrived(&[line(1, what)], "").is_some(), "{what}");
        }
    }

    #[test]
    fn a_moved_line_is_the_same_finding() {
        let finding = |evidence: &str| {
            let mut r = Report::new("", "");
            r.add("repo.envrc", Severity::Review, "x", evidence, "");
            mark(&r.findings[0])
        };
        assert_eq!(
            finding("a.yml, line 3: run"),
            finding("a.yml, line 14: run")
        );
        assert_ne!(finding("a.yml, line 3: run"), finding("b.yml, line 3: run"));
    }
}
