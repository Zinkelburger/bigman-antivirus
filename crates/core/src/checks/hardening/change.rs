//! A hardening change made as you, as a short list of steps. The same steps
//! render the preview and run, so what the preview prints is exactly what
//! runs. Changes made as root are operations of Bigman's administrator entry
//! point instead ([`crate::privileged`]); this shape with `admin: true` is only
//! read from records older Bigman wrote, and never run.
use super::edit::{Edit, PutBack};
use crate::{
    checks::changes,
    runner::{self, Cancel},
    store::Store,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    /// A program with fixed arguments.
    Run { argv: Vec<String> },
    /// Replace a file's contents.
    Write { path: PathBuf, content: String },
    /// Delete a file Bigman wrote earlier; nothing happens when it is already gone.
    Remove { path: PathBuf },
    /// Add or turn off lines in one of your settings files.
    Edit(Edit),
    /// Take those lines out again, or put the old ones back.
    PutBack(PutBack),
}

/// What one fix (or its undo) does as you. `admin` is true only in records
/// from older Bigman versions, which are read, never run.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Change {
    #[serde(default)]
    pub admin: bool,
    pub steps: Vec<Step>,
}

pub fn run(argv: &[&str]) -> Step {
    Step::Run {
        argv: argv.iter().map(|a| a.to_string()).collect(),
    }
}

/// Single-quoted for /bin/sh.
pub fn quote(s: &str) -> String {
    bigman_admin::plan::quote(s)
}

fn sh_line(step: &Step) -> String {
    match step {
        Step::Run { argv } => argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "),
        Step::Write { path, content } => format!(
            "printf '%s' {} > {}",
            quote(content),
            quote(&path.to_string_lossy())
        ),
        Step::Remove { path } => format!("rm -f -- {}", quote(&path.to_string_lossy())),
        Step::Edit(e) => e.describe(),
        Step::PutBack(p) => p.describe(),
    }
}

impl Change {
    pub fn user(steps: Vec<Step>) -> Self {
        Self {
            admin: false,
            steps,
        }
    }

    /// Who runs the steps, in one sentence for the preview's prose.
    pub fn who(&self) -> &'static str {
        if self.steps.iter().any(|s| matches!(s, Step::Run { .. })) {
            "These commands run as you; no password is needed."
        } else {
            "Bigman changes this file as you; no password is needed."
        }
    }

    /// The steps as a reader sees them: one command per line, file contents indented.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        for step in &self.steps {
            match step {
                Step::Write { path, content } => {
                    out.push_str(&format!("write {}:\n", path.display()));
                    for line in content.lines() {
                        out.push_str(&format!("    {line}\n"));
                    }
                }
                Step::Edit(e) => out.push_str(&e.describe()),
                Step::PutBack(p) => out.push_str(&p.describe()),
                other => {
                    out.push_str(&sh_line(other));
                    out.push('\n');
                }
            }
        }
        out.trim_end().into()
    }

    /// The files the steps write, or remove, themselves.
    fn files(&self) -> Vec<PathBuf> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                Step::Run { .. } => None,
                Step::Write { path, .. } | Step::Remove { path } => Some(path.clone()),
                Step::Edit(e) => Some(e.path.clone()),
                Step::PutBack(p) => Some(p.path.clone()),
            })
            .collect()
    }

    /// [`Change::apply`] for a change you saw and confirmed, so a startup file
    /// it edits (`~/.ssh/config` is one) is not a change to look at.
    pub fn confirmed(&self, store: &Store, stop: &Cancel) -> Result<()> {
        let before = changes::as_they_are(self.files());
        self.apply(stop)?;
        if before.is_empty() {
            return Ok(());
        }
        changes::own_edits(store, &before)
    }

    pub fn apply(&self, stop: &Cancel) -> Result<()> {
        if self.admin {
            bail!(
                "Bigman makes changes as administrator only through its administrator entry point"
            );
        }
        if self.steps.is_empty() {
            bail!("Nothing to change");
        }
        for step in &self.steps {
            match step {
                Step::Run { argv } => {
                    // Your desktop's settings: under test only a stand-in
                    // runs (crate::acting).
                    let o =
                        runner::run(crate::acting::command(&argv[0])?.args(&argv[1..]), 60, stop)?;
                    if !o.ok() {
                        bail!(
                            "{} did not complete (exit {:?}).\n{}\n{}",
                            argv.join(" "),
                            o.code,
                            o.stdout.trim(),
                            o.stderr.trim()
                        );
                    }
                }
                Step::Write { path, content } => fs::write(path, content)
                    .with_context(|| format!("writing {}", path.display()))?,
                Step::Remove { path } => match fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        return Err(e).with_context(|| format!("removing {}", path.display()))
                    }
                    _ => {}
                },
                Step::Edit(e) => e.apply()?,
                Step::PutBack(p) => p.apply()?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn your_own_changes_run_without_a_shell() {
        let d = crate::acting::stand_in_folder().unwrap();
        let file = d.path().join("x");
        // Under test a step's program is a stand-in: the real gsettings or
        // kwriteconfig6 would change the desktop of whoever runs the tests.
        let gsettings = d.path().join("gsettings");
        fs::write(
            &gsettings,
            format!("#!/bin/sh\necho \"$@\" > {}\n", file.display()),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&gsettings, fs::Permissions::from_mode(0o700)).unwrap();
        let set = [
            "set",
            "org.gnome.desktop.screensaver",
            "lock-enabled",
            "true",
        ];
        // A recorder outside a stand-in folder is refused, not run; the real
        // one is only resolved (run, it would change this desktop).
        let plain = tempfile::tempdir().unwrap();
        let outside = plain.path().join("gsettings");
        fs::copy(&gsettings, &outside).unwrap();
        let outside = outside.to_string_lossy();
        let e = Change::user(vec![run(&[&[&*outside][..], &set].concat())])
            .apply(&runner::cancel())
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("A test reached /"), "{e}");
        assert!(!file.exists(), "the recorder ran");
        assert!(crate::acting::resolve("gsettings").is_err());
        let stand_in = gsettings.to_string_lossy();
        Change::user(vec![run(&[&[&*stand_in][..], &set].concat())])
            .apply(&runner::cancel())
            .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "set org.gnome.desktop.screensaver lock-enabled true\n"
        );
        let c = Change::user(vec![
            Step::Write {
                path: file.clone(),
                content: "a".into(),
            },
            run(&[&stand_in, "x"]),
        ]);
        c.apply(&runner::cancel()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "x\n");
        fs::write(&file, "a").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "a");
        Change::user(vec![Step::Remove { path: file.clone() }])
            .apply(&runner::cancel())
            .unwrap();
        assert!(!file.exists());
        Change::user(vec![Step::Remove { path: file }])
            .apply(&runner::cancel())
            .unwrap();
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(quote("kernel.x=1"), "kernel.x=1");
    }

    #[test]
    fn an_old_administrator_record_is_never_run() {
        let old = Change {
            admin: true,
            steps: vec![run(&["true"])],
        };
        assert!(old
            .apply(&runner::cancel())
            .unwrap_err()
            .to_string()
            .contains("administrator entry point"));
    }
}
