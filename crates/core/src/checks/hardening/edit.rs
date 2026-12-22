//! A small change to one of your own settings files. Only the lines Bigman
//! adds or turns off are ever held, shown or recorded: the rest of the file
//! may hold passwords, so it is read, kept byte for byte and never printed.
use crate::store::digest;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

/// Settings files are small; anything larger is left alone.
const LARGEST: u64 = 1024 * 1024;

/// One place in a file: at byte `at`, `old` becomes `new`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cut {
    pub at: usize,
    /// Empty when lines are only added.
    #[serde(default)]
    pub old: String,
    pub new: String,
    /// The line it starts on, counted from 1, for the preview.
    #[serde(default)]
    pub line: usize,
}

/// A change to one file, worked out from the content whose SHA-256 is `seen`.
/// None: the file does not exist yet and is made, readable only by you.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Edit {
    pub path: PathBuf,
    pub seen: Option<String>,
    /// The folder the file goes in does not exist yet either.
    pub folder: bool,
    pub cuts: Vec<Cut>,
}

/// The undo of an [`Edit`]: each text Bigman wrote, and what was there before.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PutBack {
    pub path: PathBuf,
    /// (what Bigman wrote, what it replaced)
    pub swaps: Vec<(String, String)>,
    /// Bigman made the file, so it goes again when nothing else is in it.
    pub created: bool,
    pub folder: bool,
}

/// One of your settings files as Bigman found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Missing,
    Text(String),
    /// Why it could not be read.
    Unreadable(String),
}

pub fn find(path: &Path) -> Found {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        // A link to nowhere is not a missing file: writing would follow it.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && path.symlink_metadata().is_err() => {
            return Found::Missing
        }
        Err(e) => return Found::Unreadable(format!("{}: {e}", path.display())),
    };
    if !meta.is_file() || meta.len() > LARGEST {
        return Found::Unreadable(format!(
            "{} is not an ordinary settings file",
            path.display()
        ));
    }
    match fs::read(path).map(String::from_utf8) {
        Ok(Ok(text)) => Found::Text(text),
        Ok(Err(_)) => Found::Unreadable(format!("{} is not plain text", path.display())),
        Err(e) => Found::Unreadable(format!("{}: {e}", path.display())),
    }
}

fn may_write(path: &Path) -> bool {
    std::ffi::CString::new(path.as_os_str().as_bytes())
        .is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
}

/// Whether Bigman can change the file as you: it is yours, or it does not
/// exist and its folder is yours. A file a tool such as home-manager keeps in
/// a read-only folder is not.
pub fn can_change(path: &Path) -> bool {
    match fs::canonicalize(path) {
        Ok(real) => {
            fs::metadata(&real).is_ok_and(|m| m.uid() == unsafe { libc::geteuid() })
                && may_write(&real)
                && real.parent().is_some_and(may_write)
        }
        Err(_) => path
            .ancestors()
            .skip(1)
            .find(|p| p.exists())
            .is_some_and(may_write),
    }
}

fn indented(out: &mut String, text: &str) {
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        out.push_str(&format!("    {}\n", line.trim_end()));
    }
}

/// The whole content of the file as it should be now, or None when it does
/// not exist.
fn current(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && path.symlink_metadata().is_err() => {
            Ok(None)
        }
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Replaces the file's content in one step, keeping its permissions. A link is
/// followed, so a file kept in a dotfiles folder is changed there.
fn replace(path: &Path, was: &[u8], content: &[u8]) -> Result<()> {
    let real = fs::canonicalize(path).with_context(|| format!("finding {}", path.display()))?;
    let folder = real.parent().context("a file is in a folder")?;
    let mode = fs::metadata(&real)?.permissions().mode() & 0o7777;
    let mut new = tempfile::Builder::new()
        .prefix(".bigman-")
        .tempfile_in(folder)
        .with_context(|| format!("writing in {}", folder.display()))?;
    new.write_all(content)?;
    new.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    new.as_file().sync_all()?;
    if fs::read(&real)? != was {
        bail!(
            "{} changed while Bigman was changing it; nothing was written. Try again.",
            path.display()
        );
    }
    new.persist(&real)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

impl Edit {
    /// An edit of `path` as found, or None when nothing would change.
    pub fn new(path: &Path, found: &Found, cuts: Vec<Cut>) -> Option<Self> {
        let seen = match found {
            Found::Missing => None,
            Found::Text(t) => Some(digest(t.as_bytes())),
            Found::Unreadable(_) => return None,
        };
        (!cuts.is_empty()).then(|| Self {
            folder: seen.is_none() && path.parent().is_some_and(|p| !p.exists()),
            path: path.into(),
            seen,
            cuts,
        })
    }

    /// The text with the edit made, or None when it is not the text it was
    /// worked out from.
    pub fn on(&self, text: &str) -> Option<String> {
        let mut out = text.to_string();
        let mut cuts: Vec<&Cut> = self.cuts.iter().collect();
        cuts.sort_by_key(|c| std::cmp::Reverse(c.at));
        for c in cuts {
            let end = c.at.checked_add(c.old.len())?;
            if out.get(c.at..end)? != c.old {
                return None;
            }
            out.replace_range(c.at..end, &c.new);
        }
        Some(out)
    }

    pub fn describe(&self) -> String {
        let path = self.path.display();
        let mut out = String::new();
        for c in &self.cuts {
            if self.seen.is_none() {
                out.push_str(&format!("create {path} with:\n"));
                indented(&mut out, &c.new);
            } else if c.old.is_empty() {
                out.push_str(&format!("in {path}, add:\n"));
                indented(&mut out, &c.new);
            } else {
                out.push_str(&format!("in {path}, line {}, change:\n", c.line));
                indented(&mut out, &c.old);
                out.push_str("to:\n");
                indented(&mut out, &c.new);
            }
        }
        if self.seen.is_some() {
            out.push_str("The rest of the file stays exactly as it is.\n");
        }
        out
    }

    pub fn apply(&self) -> Result<()> {
        let now = current(&self.path)?;
        if now.as_deref().map(digest) != self.seen {
            bail!(
                "{} changed since Bigman read it; nothing was written. Look at the change again.",
                self.path.display()
            );
        }
        let was = now.unwrap_or_default();
        let new = std::str::from_utf8(&was)
            .ok()
            .and_then(|t| self.on(t))
            .with_context(|| {
                format!(
                    "{} is not as Bigman read it; nothing was written",
                    self.path.display()
                )
            })?;
        if self.seen.is_some() {
            return replace(&self.path, &was, new.as_bytes());
        }
        if let Some(folder) = self.path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)
                .with_context(|| format!("making {}", folder.display()))?;
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&self.path)
            .and_then(|mut f| f.write_all(new.as_bytes()))
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

/// Where `text`, whole lines Bigman wrote, is in the file: every place it
/// starts a line (or, for text that starts with a line break, follows one).
fn places(file: &str, text: &str) -> Vec<usize> {
    file.match_indices(text)
        .map(|(at, _)| at)
        .filter(|at| {
            let starts = *at == 0 || text.starts_with('\n') || file[..*at].ends_with('\n');
            let end = at + text.len();
            let ends = text.ends_with(['\n', ','])
                || end == file.len()
                || file[end..].starts_with(['\n', '\r']);
            starts && ends
        })
        .collect()
}

impl PutBack {
    pub fn on(&self, text: &str) -> Result<String> {
        let mut out = text.to_string();
        for (new, old) in &self.swaps {
            let at = places(&out, new);
            // Lines that were turned off may be there more than once; lines
            // that were added are there once.
            if at.is_empty() || (old.is_empty() && at.len() > 1) {
                bail!(
                    "The lines Bigman wrote in {} are no longer there as it wrote them, so it leaves the file alone. Change it yourself: {}",
                    self.path.display(),
                    new.trim()
                );
            }
            for at in at.into_iter().rev() {
                out.replace_range(at..at + new.len(), old);
            }
        }
        Ok(out)
    }

    pub fn describe(&self) -> String {
        let path = self.path.display();
        let mut out = String::new();
        for (new, old) in &self.swaps {
            if old.is_empty() {
                out.push_str(&format!("in {path}, remove:\n"));
                indented(&mut out, new);
            } else {
                out.push_str(&format!("in {path}, change:\n"));
                indented(&mut out, new);
                out.push_str("back to:\n");
                indented(&mut out, old);
            }
        }
        out.push_str(if self.created {
            "Bigman made this file, so it is deleted if nothing else is in it by then.\n"
        } else {
            "The rest of the file stays exactly as it is.\n"
        });
        out
    }

    pub fn apply(&self) -> Result<()> {
        let was = current(&self.path)?.with_context(|| {
            format!(
                "{} is gone, so there is nothing to put back",
                self.path.display()
            )
        })?;
        let text = std::str::from_utf8(&was)
            .with_context(|| format!("{} is not plain text", self.path.display()))?;
        let new = self.on(text)?;
        let link = self.path.symlink_metadata()?.file_type().is_symlink();
        if self.created && new.is_empty() && !link {
            fs::remove_file(&self.path)
                .with_context(|| format!("removing {}", self.path.display()))?;
            if let Some(folder) = self.path.parent().filter(|_| self.folder) {
                // Only when it is empty; anything in it keeps it.
                let _ = fs::remove_dir(folder);
            }
            return Ok(());
        }
        replace(&self.path, &was, new.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(at: usize, new: &str) -> Vec<Cut> {
        vec![Cut {
            at,
            new: new.into(),
            ..Default::default()
        }]
    }

    #[test]
    fn an_edit_and_its_undo_keep_every_other_byte_and_the_mode() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("dotfiles-npmrc");
        let path = d.path().join(".npmrc");
        std::os::unix::fs::symlink(&real, &path).unwrap();
        let was = "; mine\r\n//registry.example.org/:_authToken=not-a-real-token\nfund=false";
        fs::write(&real, was).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let edit = Edit::new(&path, &find(&path), add(0, "min-release-age=3\n")).unwrap();
        // The preview shows the added line and nothing else of the file.
        let shown = edit.describe();
        assert!(shown.contains("    min-release-age=3\n"), "{shown}");
        assert!(!shown.contains("not-a-real-token"), "{shown}");
        edit.apply().unwrap();
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            format!("min-release-age=3\n{was}")
        );
        assert!(path.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        // Made twice, it is refused: the file is no longer what was read.
        assert!(edit.apply().unwrap_err().to_string().contains("changed"));
        let undo = PutBack {
            path: path.clone(),
            swaps: vec![("min-release-age=3\n".into(), String::new())],
            ..Default::default()
        };
        undo.apply().unwrap();
        assert_eq!(fs::read_to_string(&real).unwrap(), was);
        let e = undo.apply().unwrap_err().to_string();
        assert!(
            e.contains("no longer there") && !e.contains("not-a-real-token"),
            "{e}"
        );
    }

    #[test]
    fn a_file_bigman_made_goes_again_unless_something_was_added_to_it() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("uv/uv.toml");
        let edit = Edit::new(&path, &find(&path), add(0, "a = 1\n")).unwrap();
        assert!(edit.folder && edit.seen.is_none());
        let undo = PutBack {
            path: path.clone(),
            swaps: vec![("a = 1\n".into(), String::new())],
            created: true,
            folder: true,
        };
        edit.apply().unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        undo.apply().unwrap();
        assert!(!path.parent().unwrap().exists());
        edit.apply().unwrap();
        fs::write(&path, "a = 1\nb = 2\n").unwrap();
        undo.apply().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "b = 2\n");
    }

    #[test]
    fn what_cannot_be_read_or_changed_is_said_so() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(find(d.path()), Found::Unreadable(_)));
        let path = d.path().join("x");
        assert_eq!(find(&path), Found::Missing);
        assert!(can_change(&path));
        std::os::unix::fs::symlink(d.path().join("nowhere"), &path).unwrap();
        assert!(matches!(find(&path), Found::Unreadable(_)));
        let bytes = d.path().join("bytes");
        fs::write(&bytes, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(find(&bytes), Found::Unreadable(_)));
        assert!(can_change(&bytes));
        fs::set_permissions(&bytes, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(!can_change(&bytes) || unsafe { libc::geteuid() } == 0);
    }

    #[test]
    fn only_whole_lines_bigman_wrote_are_put_back() {
        let back = |file: &str, new: &str, old: &str| {
            PutBack {
                path: "f".into(),
                swaps: vec![(new.into(), old.into())],
                ..Default::default()
            }
            .on(file)
            .ok()
        };
        assert_eq!(back("xa=1\na=1\n", "a=1\n", "").as_deref(), Some("xa=1\n"));
        assert_eq!(back("a=1\na=1\n", "a=1\n", ""), None);
        assert_eq!(back("a=10\n", "a=1", "b"), None);
        assert_eq!(
            back("# off: x\ny\n# off: x", "# off: x", "x").as_deref(),
            Some("x\ny\nx")
        );
    }
}
