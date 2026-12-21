//! `--alert-command PATH`: hands new findings to the owner's own program, which
//! knows how to reach them. It gets the subject as its one argument and the
//! body on standard input, and exit status 0 means it was sent. Bigman holds no
//! mail settings and no password, and no shell is involved.
use super::{due, render, text::utc_short, Brief};
use crate::{
    acting,
    model::Severity,
    privileged,
    runner::{self, Cancel},
};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

const TIMEOUT: u64 = 30;
/// Findings written out in one alert; the rest are counted.
const WRITTEN: usize = 10;

/// The alert command, checked before anything is read: a full path to a
/// program that no other account could have replaced.
pub fn checked(path: &Path) -> Result<PathBuf> {
    let root = unsafe { libc::geteuid() } == 0;
    if !path.is_absolute() {
        bail!("--alert-command needs a full path, such as /usr/local/sbin/send-alert");
    }
    if root {
        privileged::root_only(path).map_err(|e| {
            anyhow::anyhow!("The alert command was refused, because Bigman runs it as root: {e}")
        })?;
    }
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path)
        .with_context(|| format!("The alert command {} cannot be read", path.display()))?;
    if !meta.is_file() || meta.mode() & 0o111 == 0 {
        bail!("The alert command {} is not a program", path.display());
    }
    if !root {
        let own = unsafe { libc::geteuid() };
        if ![0, own].contains(&meta.uid()) || meta.mode() & 0o022 != 0 {
            bail!(
                "The alert command {} was refused: another account can change it",
                path.display()
            );
        }
    }
    Ok(path.to_path_buf())
}

/// The subject and body for the findings an alert is due for, with their keys.
/// None when there is nothing to send.
pub fn message(brief: &Brief) -> Option<(String, String, Vec<String>)> {
    let due = due(brief);
    let first = due.first()?;
    let subject = if due.len() == 1 {
        format!("Bigman on {}: {}", brief.hostname, first.summary)
    } else {
        let high = due.iter().filter(|f| f.severity == Severity::High).count();
        format!(
            "Bigman on {}: {} new findings to review ({high} High)",
            brief.hostname,
            due.len()
        )
    };
    let mut body = format!(
        "{} on {}, {}. Each finding is sent once.\nText in \"quotes\" is copied from the server.\n",
        if due.len() == 1 {
            "1 new finding".to_string()
        } else {
            format!("{} new findings", due.len())
        },
        brief.hostname,
        utc_short(&brief.time)
    );
    for f in due.iter().take(WRITTEN) {
        body.push_str(&format!("\n{}", render::finding(f)));
    }
    if due.len() > WRITTEN {
        body.push_str(&format!("\n… and {} more.\n", due.len() - WRITTEN));
    }
    body.push_str("\nRun `bigman brief` on the server for the whole page. If you made these changes, the line it prints with --recognise records that.\n");
    let keys = due.iter().map(|f| f.key()).collect();
    Some((subject, body, keys))
}

/// Runs the command with one message. Err when it was not sent, for whatever
/// reason: the next run tries again.
pub fn send(command: &Path, subject: &str, body: &str, stop: &Cancel) -> Result<()> {
    let mut cmd = acting::command(command)?;
    cmd.arg(subject).current_dir("/");
    let out = runner::run_with_input(&mut cmd, body.as_bytes(), TIMEOUT, stop)?;
    if out.interrupted {
        bail!("it did not finish within {TIMEOUT} seconds");
    }
    match out.code {
        Some(0) => Ok(()),
        Some(code) => bail!("it ended with status {code}"),
        None => bail!("it was ended by a signal"),
    }
}
