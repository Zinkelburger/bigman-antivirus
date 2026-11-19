//! A hardening change made as you, as a short list of steps. The same steps
//! render the preview and run, so what the preview prints is exactly what
//! runs. Changes made as root are operations of Bigman's administrator entry
//! point instead ([`crate::privileged`]); this shape with `admin: true` is only
//! read from records older Bigman wrote, and never run.
use crate::runner::{self, Cancel};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, process::Command};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum Step {
    /// A program with fixed arguments.
    Run { argv: Vec<String> },
    /// Replace a file's contents.
    Write { path: PathBuf, content: String },
    /// Delete a file Bigman wrote earlier; nothing happens when it is already gone.
    Remove { path: PathBuf },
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
        "These commands run as you; no password is needed."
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
                other => {
                    out.push_str(&sh_line(other));
                    out.push('\n');
                }
            }
        }
        out.trim_end().into()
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
                    let o = runner::run(Command::new(&argv[0]).args(&argv[1..]), 60, stop)?;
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
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("x");
        let c = Change::user(vec![
            Step::Write {
                path: file.clone(),
                content: "a".into(),
            },
            run(&["true"]),
        ]);
        c.apply(&runner::cancel()).unwrap();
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
