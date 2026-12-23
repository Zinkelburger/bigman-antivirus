//! The lines in your shell's startup files that hand install commands to
//! Bigman first. One line in the file you keep, which reads a file Bigman
//! keeps; the programs themselves are left alone, so `command npm …`, scripts
//! and other programs run them as before, and removing Bigman leaves a line
//! that does nothing.
use super::command::TOOLS;
use anyhow::{bail, Context, Result};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// Ends Bigman's line in a startup file, and is how it is found again.
const MARK: &str =
    "# Bigman checks packages before they are installed; `bigman guard off` removes this line";
const FISH: &str = "conf.d/bigman-guard.fish";

/// The home folder and the settings that move shell files, so that a test can
/// use its own.
#[derive(Debug, Clone)]
pub struct Shells {
    pub home: PathBuf,
    pub zdotdir: Option<PathBuf>,
    pub config: PathBuf,
    /// The login shell's name.
    pub shell: String,
}

impl Shells {
    pub fn current() -> Shells {
        let home = crate::store::home();
        let dir = |k: &str| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        Shells {
            zdotdir: dir("ZDOTDIR"),
            config: dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            shell: std::env::var("SHELL")
                .ok()
                .and_then(|s| Some(Path::new(&s).file_name()?.to_string_lossy().into_owned()))
                .unwrap_or_default(),
            home,
        }
    }

    /// The startup files of the shells you use: those that exist, and your
    /// login shell's whether it does or not.
    fn files(&self) -> Vec<PathBuf> {
        [
            (self.home.join(".bashrc"), "bash"),
            (
                self.zdotdir.as_ref().unwrap_or(&self.home).join(".zshrc"),
                "zsh",
            ),
        ]
        .into_iter()
        .filter(|(p, shell)| p.exists() || self.shell == *shell)
        .map(|(p, _)| p)
        .collect()
    }

    fn fish(&self) -> Option<PathBuf> {
        let dir = self.config.join("fish");
        (dir.is_dir() || self.shell == "fish").then(|| dir.join(FISH))
    }
}

/// A path that can stand in double quotes in every one of these shells.
fn quotable(p: &Path) -> Result<&str> {
    p.to_str()
        .filter(|s| p.is_absolute() && !s.contains(['"', '\'', '\\', '$', '`', '\n', '\r', '!']))
        .with_context(|| format!("{} cannot be written into a shell file", p.display()))
}

/// 75 and 130 (Ctrl+C) stop the command. Anything else, a missing or broken
/// Bigman included, lets it run.
///
/// Claude Code copies the functions of your shell into the ones it starts, but
/// not those named with one leading `_`. So the shared function has no such
/// name, and each command works without it.
pub fn posix(exe: &Path) -> Result<String> {
    let exe = quotable(exe)?;
    let mut out = format!(
        r#"# Written by Bigman for bash and zsh; `bigman guard off` removes it.
# Before a package manager installs something, Bigman looks up what would be
# installed in public lists of malicious packages. To leave Bigman out once,
# put `command` in front: command npm install NAME
function bigman_guard {{
  local _bigman_before='' _bigman_code=0
  if [ -x "{exe}" ]; then
    _bigman_before="$("{exe}" guard check -- "$@")" || _bigman_code=$?
    case $_bigman_code in
      0) ;;
      75 | 130) return 1 ;;
      *) _bigman_before='' ;;
    esac
  fi
  if [ -n "$_bigman_before" ]; then
    npm_config_before="$_bigman_before" command "$@"
  else
    command "$@"
  fi
}}
# A function of the same name that you already have is left as it is.
"#
    );
    for t in TOOLS {
        out.push_str(&format!(
            "typeset -f {t} >/dev/null 2>&1 || function {t} {{ if typeset -f bigman_guard >/dev/null 2>&1; then bigman_guard {t} \"$@\"; else command {t} \"$@\"; fi; }}\n"
        ));
    }
    Ok(out)
}

pub fn fish(exe: &Path) -> Result<String> {
    let exe = quotable(exe)?;
    let mut out = format!(
        r#"# Written by Bigman for fish; `bigman guard off` removes it.
# Before a package manager installs something, Bigman looks up what would be
# installed in public lists of malicious packages. To leave Bigman out once,
# put `command` in front: command npm install NAME
function bigman_guard
    if test -x "{exe}"
        set -l before ("{exe}" guard check -- $argv)
        set -l code $status
        if contains -- $code 75 130
            return 1
        end
        if test $code -eq 0; and test -n "$before"
            set -lx npm_config_before $before
            command $argv
            return $status
        end
    end
    command $argv
end
"#
    );
    for t in TOOLS {
        out.push_str(&format!(
            "functions -q {t}; or function {t} --wraps {t}; bigman_guard {t} $argv; end\n"
        ));
    }
    Ok(out)
}

fn line(snippet: &Path) -> Result<String> {
    let s = quotable(snippet)?;
    Ok(format!("[ -r \"{s}\" ] && . \"{s}\" {MARK}\n"))
}

/// Writes `text` to a file that may be a link into a dotfiles folder: beside
/// what it leads to and then in its place, with the mode it had.
fn replace(path: &Path, text: &str) -> Result<()> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mode = fs::metadata(&real).map_or(0o644, |m| m.mode() & 0o777);
    let dir = real.parent().context("The file has no folder")?;
    let made = dir.join(format!(".bigman-{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&made)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::set_permissions(&made, fs::Permissions::from_mode(mode))?;
        Ok(fs::rename(&made, &real)?)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&made);
    }
    result.with_context(|| format!("Cannot write {}", path.display()))
}

fn read(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("Cannot read {}", path.display())),
    }
}

/// One file that turning the guard on or off writes.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub path: PathBuf,
    /// None removes the file.
    pub text: Option<String>,
    /// For the preview: what is added or taken out.
    pub what: String,
}

/// What turning it on writes, `snippet` being the file Bigman keeps.
pub fn on(s: &Shells, snippet: &Path, exe: &Path) -> Result<Vec<Edit>> {
    let body = posix(exe)?;
    let files = s.files();
    let mut out = vec![];
    if !files.is_empty() {
        out.push(Edit {
            path: snippet.into(),
            what: body.clone(),
            text: Some(body),
        });
    }
    for path in files {
        let mut text = without(&read(&path)?);
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        let line = line(snippet)?;
        text.push_str(&line);
        out.push(Edit {
            path,
            text: Some(text),
            what: format!("+ {line}"),
        });
    }
    if let Some(path) = s.fish() {
        let body = fish(exe)?;
        out.push(Edit {
            path,
            what: body.clone(),
            text: Some(body),
        });
    }
    if out.is_empty() {
        bail!("Bigman knows how to do this for bash, zsh and fish, and found none of their files in your home folder.");
    }
    Ok(out)
}

fn without(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|l| !l.trim_end().ends_with(MARK))
        .collect()
}

/// What turning it off writes: only what is there.
pub fn off(s: &Shells, snippet: &Path) -> Result<Vec<Edit>> {
    let mut out = vec![];
    let zsh = s.zdotdir.as_ref().unwrap_or(&s.home).join(".zshrc");
    for path in [s.home.join(".bashrc"), zsh] {
        let text = read(&path)?;
        let kept = without(&text);
        if kept != text {
            out.push(Edit {
                path,
                text: Some(kept),
                what: format!("- {}", line(snippet)?),
            });
        }
    }
    for path in [snippet.to_path_buf(), s.config.join("fish").join(FISH)] {
        if path.exists() {
            out.push(Edit {
                path,
                text: None,
                what: "The file is removed.\n".into(),
            });
        }
    }
    Ok(out)
}

/// The startup files that hand commands to Bigman now.
pub fn wired(s: &Shells) -> Vec<PathBuf> {
    let zsh = s.zdotdir.as_ref().unwrap_or(&s.home).join(".zshrc");
    let mut out: Vec<PathBuf> = [s.home.join(".bashrc"), zsh]
        .into_iter()
        .filter(|p| read(p).is_ok_and(|t| without(&t) != t))
        .collect();
    out.extend(Some(s.config.join("fish").join(FISH)).filter(|p| p.exists()));
    out
}

pub fn write(edits: &[Edit]) -> Result<()> {
    for e in edits {
        match &e.text {
            Some(text) => {
                if let Some(dir) = e.path.parent() {
                    fs::create_dir_all(dir)?;
                }
                replace(&e.path, text)?;
            }
            None => fs::remove_file(&e.path)
                .with_context(|| format!("Cannot remove {}", e.path.display()))?,
        }
    }
    Ok(())
}
