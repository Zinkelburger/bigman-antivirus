//! Looks at packages before npm and its like install them, when you turned it
//! on: `bigman guard on` puts one line in your shell's startup file, and from
//! then on typing `npm install NAME` asks Bigman first.
//!
//! For npm the whole list is known beforehand, from npm's own dry run, so what
//! a package brings along is looked up too. The other tools cannot say, so
//! what you name is looked up, or the project's lockfile; the check that
//! bigmand makes after an install covers the rest.
//!
//! Only a record that covers the version, or every version, stops a command.
//! Everything that goes wrong lets it run: no list yet, a slow registry, a
//! broken Bigman. Nothing is downloaded here but what npm asks its registry.
pub mod command;
pub mod shell;

use crate::{
    checks::{
        inventory::{self, Item, Kind},
        known_bad::{self, Match, Record},
    },
    export::record::rfc3339,
    model::now,
    runner::{self, Cancel},
    store::{read_file, Store},
};
use anyhow::{bail, Result};
use command::{Ask, Named};
use serde::{Deserialize, Serialize};
use shell::{Edit, Shells};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

/// The exit status that tells the shell to leave the command unrun.
pub const STOP: i32 = 75;
/// npm answers from its cache in a second or two, a large project in ten.
const DRY_RUN: u64 = 45;
/// How many days a release has to be out, unless you choose otherwise.
pub const WAIT: u32 = 3;
const DAY: u64 = 86_400;
/// Older than this, the lists are said to be old.
const OLD: u64 = 7 * DAY;
const SETTINGS: &str = "guard.json";
const SNIPPET: &str = "guard.sh";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Leave out npm releases younger than this many days, where npm is too
    /// old to do it itself. 0 for no wait.
    pub wait_days: u32,
    /// "npm:NAME": packages of yours that share a name with a listed one.
    pub allowed: BTreeSet<String>,
}

pub fn settings(store: &Store) -> Settings {
    store.read(SETTINGS).unwrap_or_default()
}

/// What the check says, and whether the command is left unrun.
#[derive(Debug, Default, PartialEq)]
pub struct Answer {
    pub stop: bool,
    /// Said on the terminal; empty when the command installs nothing.
    pub says: String,
    /// For npm: leave out releases after this time.
    pub before: Option<String>,
}

fn key(eco: &str, name: &str) -> String {
    format!("{}:{}", eco.to_lowercase(), name.to_lowercase())
}

fn count(n: usize) -> String {
    match n {
        1 => "1 package".into(),
        n => format!("{n} packages"),
    }
}

/// npm's version, read from its own files: starting it takes longer than
/// looking. None when it is started through a version manager's wrapper.
fn npm_version(path: &std::ffi::OsStr) -> Option<(u32, u32)> {
    let npm = std::env::split_paths(path)
        .map(|d| d.join("npm"))
        .find(|p| p.is_file())?;
    let cli = std::fs::canonicalize(npm).ok()?;
    let file = cli.parent()?.parent()?.join("package.json");
    let v: serde_json::Value = serde_json::from_slice(&read_file(&file, 1 << 20).ok()?).ok()?;
    (v.get("name")?.as_str()? == "npm").then_some(())?;
    let mut parts = v.get("version")?.as_str()?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Whether you already told npm which releases to leave out.
fn own_wait(args: &[String], files: &[PathBuf]) -> bool {
    let named = |k: &str| k == "before" || k == "min-release-age";
    args.iter().any(|a| {
        a.strip_prefix("--")
            .is_some_and(|a| named(a.split('=').next().unwrap_or("")))
    }) || files.iter().any(|f| {
        read_file(f, 1 << 20).is_ok_and(|t| {
            String::from_utf8_lossy(&t)
                .lines()
                .any(|l| l.split_once('=').is_some_and(|(k, _)| named(k.trim())))
        })
    })
}

/// npm has `min-release-age` from 11.10; before that a date does the same.
fn before(days: u32, version: Option<(u32, u32)>, own: bool, now: u64) -> Option<String> {
    (days > 0 && !own && version.is_some_and(|v| v < (11, 10)))
        .then(|| rfc3339(now.saturating_sub(u64::from(days) * DAY)))
}

fn items(list: Vec<Named>) -> Vec<Item> {
    let list: BTreeSet<Named> = list.into_iter().collect();
    list.into_iter()
        .map(|n| Item {
            kind: Kind::ProjectPackage,
            ecosystem: Some(n.ecosystem),
            name: n.name,
            version: n.version,
            about: String::new(),
            places: vec![],
            found_in: 0,
        })
        .collect()
}

/// The folder of the project that `dir` is in: the nearest one up that has
/// one of the tool's files, not above the repository or your home.
fn project(dir: &Path) -> PathBuf {
    for d in dir.ancestors() {
        if d.join("package.json").is_file()
            || d.join("pyproject.toml").is_file()
            || inventory::lockfiles_in(d).next().is_some()
        {
            return d.into();
        }
        if d.join(".git").exists() || d == crate::store::home() {
            break;
        }
    }
    dir.into()
}

/// The lockfiles a bare install in `dir` reads: its project's, or that of the
/// workspace it belongs to.
fn locked(dir: &Path) -> Vec<Item> {
    let own = project(dir);
    let found: Vec<PathBuf> = own
        .ancestors()
        .take(6)
        .map(|d| inventory::lockfiles_in(d).collect::<Vec<_>>())
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    found.iter().flat_map(|f| inventory::named_in(f)).collect()
}

/// Looks up what `words` ("npm", "install", …) would install from `dir`.
pub fn check(store: &Store, words: &[String], dir: &Path, stop: &Cancel) -> Answer {
    let Some((tool, args)) = words.split_first() else {
        return Answer::default();
    };
    let ask = command::read(tool, args);
    let set = settings(store);
    let mut out = Answer::default();
    // Said when not everything that comes with it is known.
    let mut partly = "";
    let list = match ask {
        Ask::Nothing => return out,
        Ask::Named(l) => {
            partly = " What they bring along is looked up after the install.";
            items(l)
        }
        Ask::Lockfile => locked(dir),
        Ask::Requirements(files, mut l) => {
            partly = " What they bring along is looked up after the install.";
            for f in files {
                l.extend(
                    inventory::named_in(&dir.join(f))
                        .into_iter()
                        .filter_map(|i| {
                            Some(Named {
                                ecosystem: i.ecosystem?,
                                name: i.name,
                                version: i.version,
                            })
                        }),
                );
            }
            items(l)
        }
        Ask::Npm { dry_run, named } => {
            let rc = [
                crate::store::home().join(".npmrc"),
                project(dir).join(".npmrc"),
            ];
            let path = std::env::var_os("PATH").unwrap_or_default();
            out.before = before(
                set.wait_days,
                npm_version(&path),
                own_wait(args, &rc),
                now(),
            );
            let mut cmd = Command::new("npm");
            cmd.args(&dry_run).current_dir(dir);
            if let Some(b) = &out.before {
                cmd.env("npm_config_before", b);
            }
            let found = match runner::run(&mut cmd, DRY_RUN, stop) {
                Ok(o) if o.code == Some(0) => command::dry_run_lines(&o.stdout),
                _ => vec![],
            };
            if found.is_empty() && !named.is_empty() {
                partly =
                    " npm did not say what they bring along; that is looked up after the install.";
                items(named)
            } else {
                items(found)
            }
        }
    };
    let waits = out.before.as_ref().map_or(String::new(), |_| {
        format!(
            " Releases from the last {} are left out.",
            if set.wait_days == 1 {
                "day".into()
            } else {
                format!("{} days", set.wait_days)
            }
        )
    });
    if list.is_empty() {
        // npm installs nothing new, or there is no lockfile to read.
        return out;
    }
    let Some((records, age)) = known_bad::kept(store, &list) else {
        out.says = format!("Bigman has no list of malicious packages yet, so nothing was looked up. Get it with: bigman guard refresh{}", if waits.is_empty() { String::new() } else { format!("\n{}", waits.trim()) });
        return out;
    };
    let hits: Vec<(&Item, &Record)> = list
        .iter()
        .filter(|i| {
            !set.allowed
                .contains(&key(i.ecosystem.unwrap_or(""), &i.name))
        })
        .filter_map(|i| {
            let of = records.get(&known_bad::list_key(i)?)?;
            match known_bad::matching(of, &i.version)? {
                (_, Match::Unknown) => None,
                (r, _) => Some((i, r)),
            }
        })
        .collect();
    if hits.is_empty() {
        out.says = format!(
            "Bigman: {} looked up, none on the list of malicious ones.{partly}{waits}",
            count(list.len())
        );
        if age > OLD {
            out.says.push_str(&format!(
                " The list is {} days old; get a new one with: bigman guard refresh",
                age / DAY
            ));
        }
        return out;
    }
    out.stop = true;
    out.before = None;
    out.says = refusal(words, &hits);
    out
}

fn refusal(words: &[String], hits: &[(&Item, &Record)]) -> String {
    let mut s = String::from("Bigman stopped this before anything was installed.\n");
    for (i, r) in hits.iter().take(10) {
        let version = if i.version.is_empty() {
            String::new()
        } else {
            format!(" {}", i.version)
        };
        s.push_str(&format!(
            "\n  {}{version} is on the public list of malicious packages{}\n  https://osv.dev/vulnerability/{}\n",
            crate::model::clean(&i.name),
            if r.spam { ", as one published in bulk to earn tokens" } else { "" },
            r.id
        ));
    }
    if hits.len() > 10 {
        s.push_str(&format!("\n  and {} more\n", hits.len() - 10));
    }
    let (first, _) = hits[0];
    s.push_str(&format!(
        "\nCheck the name for a typing mistake. If something you use brings it along, wait for a fixed release or go back to an older one.\nYour own private package with the same name? bigman guard allow {}\nTo run it anyway, once: command {}",
        key(first.ecosystem.unwrap_or(""), &first.name),
        crate::model::clean(&words.join(" "))
    ));
    s
}

// --- On and off -------------------------------------------------------------------------

/// "npm:NAME" as `allow` and `disallow` take it.
fn allow_key(what: &str) -> Result<String> {
    let known = [inventory::NPM, inventory::PYPI, inventory::CRATES];
    match what.split_once(':') {
        Some((eco, name))
            if !name.is_empty() && known.iter().any(|k| k.eq_ignore_ascii_case(eco)) =>
        {
            Ok(key(eco, name))
        }
        _ => bail!("Write it as npm:NAME, pypi:NAME or crates.io:NAME"),
    }
}

pub fn allow(store: &Store, what: &str, yes: bool) -> Result<String> {
    let key = allow_key(what)?;
    let mut set = settings(store);
    let done = if yes {
        set.allowed.insert(key.clone());
        format!("{key} no longer stops an install. To take it back: bigman guard disallow {key}")
    } else if set.allowed.remove(&key) {
        format!("{key} stops an install again when it is on the list.")
    } else {
        bail!("{key} was not among the ones you allowed");
    };
    store.write(SETTINGS, &set)?;
    Ok(done)
}

/// The program the shell line calls: this one, or the `bigman` beside bigmand.
fn program() -> Result<PathBuf> {
    let me = std::env::current_exe()?;
    let bigman = me.with_file_name("bigman");
    if bigman.is_file() {
        return Ok(bigman);
    }
    bail!("The bigman program is not beside {}", me.display())
}

fn snippet(store: &Store) -> PathBuf {
    store.root.join(SNIPPET)
}

fn edits(store: &Store, shells: &Shells, remove: bool) -> Result<Vec<Edit>> {
    if remove {
        shell::off(shells, &snippet(store))
    } else {
        shell::on(shells, &snippet(store), &program()?)
    }
}

/// Exactly what turning it on or off writes.
pub fn preview(store: &Store, remove: bool) -> Result<String> {
    let list = edits(store, &Shells::current(), remove)?;
    if list.is_empty() {
        bail!("It is not on, so there is nothing to turn off");
    }
    Ok(list
        .iter()
        .map(|e| format!("{}\n{}", e.path.display(), e.what))
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn apply(store: &Store, remove: bool, wait: Option<u32>) -> Result<String> {
    apply_to(store, &Shells::current(), remove, wait)
}

fn apply_to(store: &Store, shells: &Shells, remove: bool, wait: Option<u32>) -> Result<String> {
    let list = edits(store, shells, remove)?;
    if remove && list.is_empty() {
        bail!("It is not on, so there is nothing to turn off");
    }
    let before = crate::checks::changes::as_they_are(list.iter().map(|e| e.path.clone()));
    if !remove {
        let mut set = settings(store);
        let first = !store.root.join(SETTINGS).exists();
        set.wait_days = wait.unwrap_or(if first { WAIT } else { set.wait_days });
        store.write(SETTINGS, &set)?;
    }
    shell::write(&list)?;
    // You saw and confirmed these edits, so they are not a change to look at.
    crate::checks::changes::own_edits(store, &before)?;
    Ok(if remove {
        "Removed. Terminals that are open keep it until you close them.".into()
    } else {
        "On, in every terminal you open from now on.".into()
    })
}

#[derive(Debug, Serialize)]
pub struct Status {
    /// The shell files that hand commands to Bigman.
    pub on_in: Vec<PathBuf>,
    pub wait_days: u32,
    pub allowed: BTreeSet<String>,
    /// Seconds since the list was downloaded.
    pub list_age: Option<u64>,
}

pub fn is_on() -> bool {
    !shell::wired(&Shells::current()).is_empty()
}

pub fn status(store: &Store) -> Status {
    let set = settings(store);
    Status {
        on_in: shell::wired(&Shells::current()),
        wait_days: set.wait_days,
        allowed: set.allowed,
        list_age: known_bad::kept(store, &[]).map(|(_, age)| age),
    }
}

impl Status {
    pub fn text(&self) -> String {
        let mut s = match &self.on_in[..] {
            [] => "Off. `bigman guard on` shows what turning it on would write.\n".to_string(),
            files => format!(
                "On, in {}.\n",
                files
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        };
        s.push_str(&match self.list_age {
            None => "No list of malicious packages yet: bigman guard refresh\n".into(),
            Some(a) if a < DAY => "The list of malicious packages is from today.\n".into(),
            Some(a) => format!(
                "The list of malicious packages is {} old.\n",
                if a < 2 * DAY {
                    "a day".into()
                } else {
                    format!("{} days", a / DAY)
                }
            ),
        });
        if !self.on_in.is_empty() && self.wait_days > 0 {
            s.push_str(&format!("With npm before 11.10, releases from the last {} days are left out. Newer npm has its own setting, min-release-age.\n", self.wait_days));
        }
        for a in &self.allowed {
            s.push_str(&format!("Allowed by you: {a}\n"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn world() -> (tempfile::TempDir, Store, Shells) {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let home = d.path().join("home");
        fs::create_dir(&home).unwrap();
        let shells = Shells {
            config: home.join(".config"),
            zdotdir: None,
            shell: "bash".into(),
            home,
        };
        (d, store, shells)
    }

    fn list(store: &Store) {
        store
            .bytes(
                "advisories/malicious-packages.tsv",
                b"npm\tchalk\t5.6.1\tMAL-1\t0\nnpm\tchalkk\t\tMAL-2\t0\nPyPI\treqests\t\tMAL-3\t0\nnpm\tours\t\tMAL-4\t1\n",
            )
            .unwrap();
    }

    fn ask(store: &Store, line: &str, dir: &Path) -> Answer {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        check(store, &words, dir, &runner::cancel())
    }

    #[test]
    fn a_listed_package_stops_the_command_and_nothing_else_does() {
        let (d, store, _) = world();
        let a = ask(&store, "pnpm add chalkk", d.path());
        assert!(!a.stop && a.says.contains("no list"), "{a:?}");
        list(&store);
        let a = ask(&store, "pnpm add chalkk", d.path());
        assert!(a.stop);
        assert!(
            a.says.contains("chalkk is on the public list"),
            "{}",
            a.says
        );
        assert!(a.says.contains("MAL-2") && a.says.ends_with("command pnpm add chalkk"));
        assert!(ask(&store, "pip install reqests", d.path()).stop);
        assert!(ask(&store, "yarn add chalk@5.6.1", d.path()).stop);
        // Some version of chalk was bad; which one comes is not known here.
        for fine in [
            "pnpm add chalk",
            "yarn add chalk@5.6.2",
            "pip install requests",
        ] {
            let a = ask(&store, fine, d.path());
            assert!(
                !a.stop && a.says.contains("1 package looked up"),
                "{fine}: {a:?}"
            );
        }
        assert_eq!(ask(&store, "pnpm run build", d.path()), Answer::default());
    }

    #[test]
    fn a_lockfile_is_looked_up_from_a_folder_inside_the_project() {
        let (d, store, _) = world();
        list(&store);
        let app = d.path().join("app");
        fs::create_dir_all(app.join("src")).unwrap();
        fs::write(app.join("package-lock.json"), r#"{"lockfileVersion":3,"packages":{"":{},"node_modules/chalk":{"version":"5.6.1","resolved":"https://registry.npmjs.org/chalk/-/chalk-5.6.1.tgz"}}}"#).unwrap();
        assert!(ask(&store, "npm ci", &app.join("src")).stop);
        fs::write(app.join("requirements.txt"), "reqests==1.0\n").unwrap();
        assert!(ask(&store, "pip install -r requirements.txt", &app).stop);
    }

    #[test]
    fn a_package_of_yours_can_be_allowed() {
        let (d, store, _) = world();
        list(&store);
        assert!(ask(&store, "pnpm add ours", d.path()).stop);
        assert!(allow(&store, "ours", true).is_err());
        allow(&store, "npm:Ours", true).unwrap();
        assert!(!ask(&store, "pnpm add ours", d.path()).stop);
        allow(&store, "npm:ours", false).unwrap();
        assert!(ask(&store, "pnpm add ours", d.path()).stop);
        assert!(allow(&store, "npm:ours", false).is_err());
    }

    #[test]
    fn the_wait_is_for_an_npm_without_one_and_yields_to_yours() {
        let at = 1_766_400_000;
        assert_eq!(
            before(3, Some((10, 9)), false, at).unwrap(),
            rfc3339(at - 3 * DAY)
        );
        assert_eq!(before(3, Some((11, 10)), false, at), None);
        assert_eq!(before(3, None, false, at), None);
        assert_eq!(before(0, Some((10, 9)), false, at), None);
        assert_eq!(before(3, Some((10, 9)), true, at), None);
        let d = tempfile::tempdir().unwrap();
        let rc = d.path().join(".npmrc");
        fs::write(&rc, "ignore-scripts=true\nbefore = 2026-01-01\n").unwrap();
        assert!(own_wait(&[], std::slice::from_ref(&rc)));
        fs::write(&rc, "ignore-scripts=true\n").unwrap();
        assert!(!own_wait(&["install".into()], &[rc]));
        assert!(own_wait(&["--before=2020-01-01".into()], &[]));
    }

    #[test]
    fn on_and_off_leave_the_shell_files_as_they_were() {
        let (_d, store, shells) = world();
        let rc = shells.home.join(".bashrc");
        // Kept in a dotfiles folder, and with no line break at the end.
        let real = shells.home.join("dotfiles-bashrc");
        fs::write(&real, "alias ll='ls -l'\n").unwrap();
        std::os::unix::fs::symlink(&real, &rc).unwrap();
        fs::create_dir_all(shells.config.join("fish")).unwrap();
        let exe = Path::new("/opt/bigman/bin/bigman");
        let snip = snippet(&store);
        for _ in 0..2 {
            shell::write(&shell::on(&shells, &snip, exe).unwrap()).unwrap();
            let t = fs::read_to_string(&real).unwrap();
            assert_eq!(
                t.matches("guard.sh").count(),
                2,
                "one line, twice or not: {t}"
            );
            assert!(t.starts_with("alias ll='ls -l'\n["));
        }
        assert!(rc.is_symlink());
        assert_eq!(shell::wired(&shells).len(), 2);
        assert!(fs::read_to_string(&snip)
            .unwrap()
            .contains("function npm {"));
        shell::write(&shell::off(&shells, &snip).unwrap()).unwrap();
        assert_eq!(fs::read_to_string(&real).unwrap(), "alias ll='ls -l'\n");
        assert!(!snip.exists() && shell::wired(&shells).is_empty());
        assert!(shell::off(&shells, &snip).unwrap().is_empty());
        let odd = Path::new("/home/$(id)/bigman");
        assert!(shell::on(&shells, &snip, odd).is_err());
    }

    /// The written file, run by a real bash with a stand-in for Bigman and npm.
    #[test]
    fn the_shell_stops_only_when_told_to() {
        let (d, store, shells) = world();
        let bin = d.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let program = |name: &str, text: &str| {
            use std::os::unix::fs::PermissionsExt;
            let p = bin.join(name);
            fs::write(&p, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let exe = program(
            "bigman",
            "[ \"$1 $2 $3\" = 'guard check --' ] || exit 9; echo \"$BEFORE\"; exit $CODE",
        );
        program("npm", "echo \"ran:$*:$npm_config_before\"; exit 4");
        fs::write(shells.home.join(".bashrc"), "").unwrap();
        shell::write(&shell::on(&shells, &snippet(&store), &exe).unwrap()).unwrap();
        let after = |setup: &str, code: &str, before: &str| {
            let mut c = Command::new("bash");
            c.args(["--norc", "--noprofile", "-c"])
                .arg(format!(
                    ". \"$HOME/.bashrc\"; {setup} npm install 'a b'; echo \"code:$?\""
                ))
                .env_clear()
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("HOME", &shells.home)
                .env("CODE", code)
                .env("BEFORE", before);
            runner::run(&mut c, 20, &runner::cancel()).unwrap().stdout
        };
        let run = |code: &str, before: &str| after("", code, before);
        assert_eq!(run("0", ""), "ran:install a b:\ncode:4\n");
        assert_eq!(
            run("0", "2026-01-01"),
            "ran:install a b:2026-01-01\ncode:4\n"
        );
        assert_eq!(run("75", ""), "code:1\n");
        assert_eq!(run("130", ""), "code:1\n");
        assert_eq!(
            run("101", "2026-01-01"),
            "ran:install a b:\ncode:4\n",
            "a crash"
        );
        // As Claude Code copies them: none named with one leading underscore.
        let copied = "for f in $(compgen -A function); do case $f in __*) ;; _*) unset -f \"$f\" ;; esac; done;";
        assert_eq!(after(copied, "75", ""), "code:1\n");
        assert_eq!(
            after("unset -f bigman_guard;", "75", ""),
            "ran:install a b:\ncode:4\n",
            "the shared function did not come along"
        );
        fs::remove_file(&exe).unwrap();
        assert_eq!(
            run("75", ""),
            "ran:install a b:\ncode:4\n",
            "Bigman is gone"
        );
    }
}
