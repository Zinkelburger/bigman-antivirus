//! `harden.packages.wait`: a waiting period, so a package release made in the
//! last few days is not installed yet. Each manager has its own setting, file
//! and unit; docs/research/hardening.md has the source for every one.
use super::{
    edit::{self, Cut, Edit, Found, PutBack},
    Before, Builder, Change, Fix, Step, Work,
};
use crate::{
    model::{Severity, SkipReason},
    runner::{self, Cancel},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const RULE: &str = "harden.packages.wait";

type Version = (u32, u32, u32);

/// A package manager you use, and its waiting period.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Wait {
    /// "npm", "pnpm", "yarn", "bun", "uv" or "pip".
    pub manager: String,
    pub version: String,
    /// Your own value for the setting, whatever it is.
    pub set: Option<String>,
    /// Your settings file for this manager.
    pub file: PathBuf,
    /// How the setting would be added there; None when Bigman cannot do it.
    pub edit: Option<Edit>,
}

/// How a manager's settings file is written.
enum Format {
    /// `key=value` lines before any section.
    Ini,
    /// The same with every key inside a section, as Python reads it.
    Sections(&'static str),
    Toml(Option<&'static str>),
    Yaml,
}

struct Manager {
    key: &'static str,
    name: &'static str,
    /// The first version with the setting.
    since: Version,
    /// The first version that waits a day when nothing is set.
    waits_since: Option<Version>,
    setting: &'static str,
    /// The line Bigman adds: three days, in this manager's unit.
    line: &'static str,
    format: Format,
    /// How to take one release without waiting.
    once: &'static str,
    /// What else it costs here.
    also: &'static str,
    /// Whether to say so when the installed version is too old. Not for one
    /// your distribution chooses, or that you would have to replace.
    say_old: bool,
}

const MANAGERS: &[Manager] = &[
    Manager {
        key: "npm",
        name: "npm",
        since: (11, 10, 0),
        waits_since: None,
        setting: "min-release-age",
        line: "min-release-age=3",
        format: Format::Ini,
        once: "npm install NAME --min-release-age=0",
        also: " When npm audit fix is held back by the wait, npm says so and keeps the version you have.",
        say_old: true,
    },
    Manager {
        key: "pnpm",
        name: "pnpm",
        since: (10, 16, 0),
        waits_since: Some((11, 0, 0)),
        setting: "minimum-release-age",
        line: "minimum-release-age=4320",
        format: Format::Ini,
        once: "list the package under minimumReleaseAgeExclude in the project's pnpm-workspace.yaml",
        also: "",
        say_old: true,
    },
    Manager {
        key: "yarn",
        name: "Yarn",
        since: (4, 10, 0),
        waits_since: Some((4, 15, 0)),
        setting: "npmMinimalAgeGate",
        line: "npmMinimalAgeGate: 4320",
        format: Format::Yaml,
        once: "YARN_NPM_MINIMAL_AGE_GATE=0 yarn add NAME",
        also: " Projects that use a Yarn older than 4.10 ignore the setting.",
        say_old: false,
    },
    Manager {
        key: "bun",
        name: "Bun",
        since: (1, 3, 0),
        waits_since: None,
        setting: "minimumReleaseAge",
        line: "minimumReleaseAge = 259200",
        format: Format::Toml(Some("install")),
        once: "bun add NAME --minimum-release-age 0",
        also: "",
        say_old: true,
    },
    Manager {
        key: "uv",
        name: "uv",
        since: (0, 9, 17),
        waits_since: None,
        setting: "exclude-newer",
        line: "exclude-newer = \"3 days\"",
        format: Format::Toml(None),
        once: "uv add NAME --exclude-newer-package NAME=false (uv 0.9.25 or later)",
        also: " uv also writes the cut-off time into uv.lock, so people you share a project with see it there.",
        say_old: true,
    },
    Manager {
        key: "pip",
        name: "pip",
        since: (26, 1, 0),
        waits_since: None,
        setting: "uploaded-prior-to",
        line: "uploaded-prior-to = P3D",
        format: Format::Sections("global"),
        once: "pip install --uploaded-prior-to=P0D NAME",
        also: " Virtual environments have a pip of their own: pip 26.0 stops with an error at this setting until you update it there, and older ones ignore it.",
        say_old: false,
    },
];

fn manager(key: &str) -> Option<&'static Manager> {
    MANAGERS.iter().find(|m| m.key == key)
}

/// "uv 0.9.17 (abc 2025-12-09)", "10.16.0-beta.1" → the first version number.
fn version(text: &str) -> Option<Version> {
    let word = text
        .split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.'))?;
    let mut parts = word.split(['.', '-', '+']).map(str::parse::<u32>);
    let mut next = || parts.next().and_then(Result::ok);
    Some((next()?, next()?, next().unwrap_or(0)))
}

fn dotted(v: Version) -> String {
    match v {
        (a, b, 0) => format!("{a}.{b}"),
        (a, b, c) => format!("{a}.{b}.{c}"),
    }
}

fn unquoted(s: &str) -> &str {
    s.trim().trim_matches(['"', '\''])
}

/// `key = value` lines of an INI file with the section each is in.
fn ini_lines(text: &str) -> impl Iterator<Item = (String, &str, &str)> {
    let mut section = String::new();
    text.lines().filter_map(move |l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with(['#', ';']) {
            return None;
        }
        if let Some(name) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            return None;
        }
        let (k, v) = l.split_once('=').unwrap_or((l, "true"));
        Some((section.clone(), unquoted(k), unquoted(v)))
    })
}

fn yaml_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (!l.starts_with([' ', '\t', '#']) && unquoted(k) == key).then(|| unquoted(v))
    })
}

/// Your own value for the setting in a settings file, if it has one.
fn own_value(m: &Manager, text: &str) -> Option<String> {
    let found = match &m.format {
        Format::Ini => ini_lines(text)
            // npm's `before` is a fixed date in place of a number of days.
            .find(|(s, k, _)| {
                s.is_empty() && (*k == m.setting || (m.key == "npm" && *k == "before"))
            })
            .map(|(_, _, v)| v.to_string()),
        Format::Sections(_) => ini_lines(text)
            .find(|(_, k, _)| {
                k.to_ascii_lowercase()
                    .trim_start_matches('-')
                    .replace('_', "-")
                    == m.setting
            })
            .map(|(_, _, v)| v.to_string()),
        Format::Yaml => yaml_value(text, m.setting).map(String::from),
        Format::Toml(table) => {
            let all: toml::Table = text.parse().ok()?;
            let table = match table {
                Some(t) => all.get(*t)?.as_table()?,
                None => &all,
            };
            table.get(m.setting).map(|v| match v {
                toml::Value::String(s) => s.clone(),
                toml::Value::Integer(n) => n.to_string(),
                toml::Value::Boolean(b) => b.to_string(),
                _ => "your own value".into(),
            })
        }
    }?;
    // Shown on one line, and never long: it is a duration.
    Some(
        found
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect::<String>(),
    )
}

/// The header line `[name]`: the byte after it, and whether the file ends there.
fn after_header(text: &str, name: &str) -> Option<(usize, bool)> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        at += line.len();
        let code = line.split('#').next().unwrap_or_default().trim();
        if code
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .is_some_and(|n| n.trim() == name)
        {
            return Some((at, !line.ends_with('\n')));
        }
    }
    None
}

/// The one insertion that adds `line` to `table` (or a new one at the end).
fn into_table(text: &str, table: &str, line: &str) -> (usize, String) {
    match after_header(text, table) {
        Some((at, true)) => (at, format!("\n{line}")),
        Some((at, false)) => (at, format!("{line}\n")),
        None if text.is_empty() => (0, format!("[{table}]\n{line}\n")),
        None => (text.len(), format!("\n[{table}]\n{line}\n")),
    }
}

/// The insertion that adds the setting to the file's text, or None when this
/// file is written in a way Bigman does not change.
fn insertion(m: &Manager, text: &str) -> Option<(usize, String)> {
    if text.starts_with('\u{feff}') {
        return None;
    }
    let top = (0, format!("{}\n", m.line));
    let (at, new) = match &m.format {
        Format::Ini => top,
        Format::Yaml => {
            // Only a plain list of settings: no document markers or braces.
            let plain = text
                .lines()
                .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
                .is_none_or(|l| {
                    l.starts_with(|c: char| c.is_ascii_alphabetic() || c == '"' || c == '\'')
                        && l.contains(':')
                });
            let markers = text
                .lines()
                .any(|l| l.starts_with(['%', '{', '}']) || l.starts_with("---"));
            if !plain || markers {
                return None;
            }
            top
        }
        Format::Sections(section) => {
            let place = into_table(text, section, m.line);
            // An indented line after the new one would become part of its value.
            if text[place.0..]
                .lines()
                .find(|l| !l.trim().is_empty())
                .is_some_and(|l| l.starts_with([' ', '\t']))
            {
                return None;
            }
            place
        }
        Format::Toml(None) => top,
        Format::Toml(Some(table)) => into_table(text, table, m.line),
    };
    let mut changed = text.to_string();
    changed.insert_str(at, &new);
    // Read back: the setting is there, and for TOML nothing else is different.
    own_value(m, &changed)?;
    if let Format::Toml(table) = &m.format {
        let was: toml::Table = text.parse().ok()?;
        let mut now: toml::Table = changed.parse().ok()?;
        match table {
            None => {
                now.remove(m.setting);
            }
            Some(t) => {
                let inner = now.get_mut(*t)?.as_table_mut()?;
                inner.remove(m.setting);
                if inner.is_empty() && !was.contains_key(*t) {
                    now.remove(*t);
                }
            }
        }
        if was != now {
            return None;
        }
    }
    Some((at, new))
}

/// Every text [`insertion`] can write for this manager: what an undo may remove.
fn written(m: &Manager) -> Vec<String> {
    let line = m.line;
    match &m.format {
        Format::Ini | Format::Yaml | Format::Toml(None) => vec![format!("{line}\n")],
        Format::Sections(t) | Format::Toml(Some(t)) => vec![
            format!("{line}\n"),
            format!("\n{line}"),
            format!("[{t}]\n{line}\n"),
            format!("\n[{t}]\n{line}\n"),
        ],
    }
}

/// `$XDG_CONFIG_HOME` when it is a full path, else ~/.config.
fn config(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

/// Your settings file for a manager.
fn settings_file(key: &str, home: &Path) -> PathBuf {
    let from = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    match key {
        "npm" => from("NPM_CONFIG_USERCONFIG")
            .or_else(|| from("npm_config_userconfig"))
            .unwrap_or_else(|| home.join(".npmrc")),
        "pnpm" => config(home).join("pnpm/rc"),
        "yarn" => home.join(".yarnrc.yml"),
        "bun" => from("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home.into())
            .join(".bunfig.toml"),
        "uv" => config(home).join("uv/uv.toml"),
        _ => config(home).join("pip/pip.conf"),
    }
}

/// The wait for one manager from its version and settings file. `other` is a
/// value found elsewhere, such as what npm itself reports.
fn state(key: &str, version: &str, file: PathBuf, found: &Found, other: Option<String>) -> Wait {
    let m = manager(key).expect("only known managers are asked about");
    let empty = String::new();
    let text = match found {
        Found::Text(t) => Some(t),
        Found::Missing => Some(&empty),
        Found::Unreadable(_) => None,
    };
    let set = text.and_then(|t| own_value(m, t)).or(other);
    let edit = text
        .filter(|_| set.is_none())
        .and_then(|t| insertion(m, t))
        .and_then(|(at, new)| {
            Edit::new(
                &file,
                found,
                vec![Cut {
                    at,
                    new,
                    ..Default::default()
                }],
            )
        });
    Wait {
        manager: key.into(),
        version: version.into(),
        set,
        file,
        edit,
    }
}

/// Several Yarns can be in use, one per project: the one the setting would
/// help, or else the newest.
fn yarn_that_matters(versions: &[String]) -> Option<String> {
    let m = manager("yarn")?;
    let mut all: Vec<(Version, &String)> = versions
        .iter()
        .filter_map(|v| Some((version(v)?, v)))
        .collect();
    all.sort();
    all.iter()
        .find(|(v, _)| *v >= m.since && m.waits_since.is_none_or(|w| *v < w))
        .or(all.last())
        .map(|(_, v)| v.to_string())
}

/// The program, from PATH or where its installer puts it.
fn program(name: &str, home: &Path) -> Option<PathBuf> {
    let on_path = std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .collect::<Vec<_>>();
    let own = [
        ".local/bin",
        ".bun/bin",
        ".cargo/bin",
        ".local/share/pnpm",
        ".local/share/pnpm/bin",
    ]
    .iter()
    .map(|d| home.join(d).join(name));
    use std::os::unix::fs::PermissionsExt;
    on_path
        .into_iter()
        .chain(own)
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

fn ask(program: &Path, args: &[&str], home: &Path, stop: &Cancel) -> Option<String> {
    runner::run(Command::new(program).args(args).current_dir(home), 20, stop)
        .ok()
        .filter(|o| o.ok())
        .map(|o| o.stdout.trim().to_string())
}

/// The versions of a manager, without letting Corepack download one: its
/// stand-in for pnpm or Yarn fetches a release when it is run, so the ones it
/// already has are listed instead.
fn versions(key: &str, home: &Path, stop: &Cancel) -> Vec<String> {
    let mut out = vec![];
    if matches!(key, "pnpm" | "yarn") {
        let kept = std::env::var_os("COREPACK_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache/node/corepack"));
        for dir in [kept.join("v1").join(key), kept.join(key)] {
            out.extend(
                fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|v| version(v).is_some()),
            );
        }
    }
    if let Some(p) = program(key, home) {
        let corepack =
            fs::canonicalize(&p).is_ok_and(|r| r.components().any(|c| c.as_os_str() == "corepack"));
        if !corepack {
            out.extend(ask(&p, &["--version"], home, stop).filter(|v| version(v).is_some()));
        }
    }
    out
}

/// Whether you use the manager: it has kept something in your home folder.
fn in_use(key: &str, home: &Path) -> bool {
    let places: &[&str] = match key {
        "npm" => &[".npm"],
        "pnpm" => &[
            ".local/share/pnpm/store",
            ".cache/pnpm",
            ".local/state/pnpm",
        ],
        "yarn" => &[".yarn/berry"],
        "bun" => &[".bun/install"],
        "uv" => &[".cache/uv", ".local/share/uv"],
        _ => &[".cache/pip"],
    };
    places.iter().any(|p| home.join(p).is_dir())
}

/// Every manager you use with its waiting period. `npm` is its version when
/// it is already known.
pub fn gather(
    home: &Path,
    npm: Option<&str>,
    unread: &mut Vec<(String, SkipReason, String)>,
    stop: &Cancel,
) -> Vec<Wait> {
    let mut out = vec![];
    for m in MANAGERS {
        if !in_use(m.key, home) {
            continue;
        }
        let version_text = match (m.key, npm) {
            ("npm", Some(v)) => Some(v.to_string()),
            ("npm", None) => None,
            ("yarn", _) => yarn_that_matters(&versions(m.key, home, stop)),
            _ => versions(m.key, home, stop)
                .into_iter()
                .max_by_key(|v| version(v)),
        };
        // Not installed any more, or (npm) already reported as not answering.
        let Some(version_text) = version_text else {
            continue;
        };
        // pnpm 11 keeps its settings in config.yaml and no longer reads rc or .npmrc.
        let yaml = m.key == "pnpm" && version(&version_text) >= m.waits_since;
        let file = if yaml {
            config(home).join("pnpm/config.yaml")
        } else {
            settings_file(m.key, home)
        };
        let found = edit::find(&file);
        if let Found::Unreadable(why) = &found {
            unread.push((check(m), SkipReason::Unreadable, why.clone()));
            continue;
        }
        let recent = version(&version_text).is_some_and(|v| v >= m.since);
        let other = match m.key {
            // npm's own answer covers its other files and the environment.
            "npm" if recent => program("npm", home)
                .and_then(|p| ask(&p, &["config", "get", m.setting], home, stop))
                .filter(|v| !matches!(v.as_str(), "" | "null" | "undefined")),
            "pnpm" => match (&found, yaml) {
                (Found::Text(t), true) => yaml_value(t, "minimumReleaseAge").map(String::from),
                (_, true) => None,
                // pnpm 10 reads your npm settings too.
                _ => match edit::find(&home.join(".npmrc")) {
                    Found::Text(t) => own_value(m, &t),
                    _ => None,
                },
            },
            _ => None,
        };
        let mut wait = state(m.key, &version_text, file, &found, other);
        if !edit::can_change(&wait.file) {
            wait.edit = None;
        }
        out.push(wait);
    }
    out
}

fn check(m: &Manager) -> String {
    format!("Waiting period for new {} packages", m.name)
}

fn is_off(value: &str) -> bool {
    matches!(value, "false" | "null" | "~" | "")
        || value
            .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == ' ')
            .trim_start_matches('P')
            == "0"
}

pub(super) fn assess(b: &mut Builder) {
    for w in &b.inputs.waits {
        let Some(m) = manager(&w.manager) else {
            continue;
        };
        let check = check(m);
        let Some(v) = version(&w.version) else {
            b.skip(
                &check,
                SkipReason::Failed,
                format!("{} did not say which version it is", m.name),
            );
            continue;
        };
        let name = m.name;
        let file = w.file.display();
        let old = v < m.since;
        if old && !m.say_old {
            b.checked(&check);
            continue;
        }
        if let Some(set) = w.set.as_ref().filter(|_| !old) {
            if is_off(set) {
                // You turned it off yourself; that is an answer.
                b.checked(&check);
            } else {
                b.ok(&check, format!("{} is set to {set}.", m.setting));
            }
            continue;
        }
        if m.waits_since.is_some_and(|since| v >= since) {
            b.ok(
                &check,
                format!("{name} {} waits one day by itself.", w.version),
            );
            continue;
        }
        let once = if m.key == "pnpm" {
            format!("To take one release at once, {}.", m.once)
        } else {
            format!("To take one release at once: {}.", m.once)
        };
        let (fix, change) = match (&w.edit, old) {
            (_, true) => (
                Fix::Manual {
                    steps: format!(
                        "This {name} is {}; {} or later has the setting ({}). Update {name} the way you installed it, then look here again: Bigman can add the setting for you.{}",
                        w.version,
                        dotted(m.since),
                        m.setting,
                        if m.key == "npm" {
                            " Until then, bigman guard on leaves out new releases when you type an npm command in a terminal."
                        } else {
                            ""
                        }
                    ),
                },
                None,
            ),
            (Some(edit), false) => (
                Fix::Bigman {
                    admin: false,
                    verb: "Add the wait".into(),
                },
                Some((
                    Work::User(Change::user(vec![Step::Edit(edit.clone())])),
                    Before::Added {
                        text: edit.cuts.iter().map(|c| c.new.as_str()).collect(),
                        created: edit.seen.is_none(),
                        folder: edit.folder,
                    },
                )),
            ),
            (None, false) => (
                Fix::Manual {
                    steps: format!(
                        "Bigman cannot add the setting to {file} without risking the rest of it. Add this line yourself: {}",
                        in_words(m)
                    ),
                },
                None,
            ),
        };
        b.suggest(
            format!("{RULE}:{}", m.key),
            RULE,
            Severity::Info,
            &format!("Let new {name} releases wait three days"),
            format!("{name} installs a release the moment it is published."),
            format!("{name} {}\n{}: not set", w.version, m.setting),
            "When someone takes over a package, the bad release looks like any other. Most are found and removed within hours or days, so a computer that waits three days skips them.",
            format!(
                "Every new release reaches you three days later, urgent security fixes too. {once} A project's own setting still wins.{}",
                m.also
            ),
            fix,
            change,
        );
        b.checked(&check);
    }
}

fn in_words(m: &Manager) -> String {
    match &m.format {
        Format::Sections(t) | Format::Toml(Some(t)) => format!("{} (under [{t}])", m.line),
        Format::Ini | Format::Yaml | Format::Toml(None) => m.line.into(),
    }
}

/// The undo for one manager: the lines Bigman added, and nothing else.
pub fn undo(key: &str, text: &str, created: bool, folder: bool, home: &Path) -> Option<Change> {
    let m = manager(key)?;
    written(m).iter().any(|t| t == text).then(|| {
        Change::user(vec![Step::PutBack(PutBack {
            path: settings_file(key, home),
            swaps: vec![(text.into(), String::new())],
            created,
            folder,
        })])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::hardening::{assess as review, undo_change, Inputs, Suggestion};

    fn text(s: &str) -> Found {
        Found::Text(s.into())
    }

    fn suggestion(w: Wait) -> Option<Suggestion> {
        let i = Inputs {
            waits: vec![w],
            ..Default::default()
        };
        review(&i, &Default::default())
            .0
            .into_iter()
            .find(|s| s.rule == RULE)
    }

    /// The setting in the unit each manager documents: three days.
    #[test]
    fn three_days_is_three_days_in_every_unit() {
        let line = |k: &str| manager(k).unwrap().line;
        assert!(line("npm").ends_with("=3"), "days");
        let minutes = (3 * 24 * 60).to_string();
        assert!(line("pnpm").ends_with(&minutes) && line("yarn").ends_with(&minutes));
        assert!(line("bun").ends_with(&(3 * 24 * 60 * 60).to_string()));
        assert!(line("uv").contains("3 days") && line("pip").contains("P3D"));
    }

    #[test]
    fn every_file_gets_one_line_and_the_undo_gives_back_every_byte() {
        // (manager, version, file as it was, file after)
        let cases = [
            ("npm", "11.10.0", "", "min-release-age=3\n"),
            (
                "npm",
                "11.12.1",
                "# mine\nfund=false\n[x]\ny=1",
                "min-release-age=3\n# mine\nfund=false\n[x]\ny=1",
            ),
            (
                "pnpm",
                "10.16.0",
                "store-dir=/x\n",
                "minimum-release-age=4320\nstore-dir=/x\n",
            ),
            (
                "yarn",
                "4.12.0",
                "# team\nnodeLinker: node-modules\n",
                "npmMinimalAgeGate: 4320\n# team\nnodeLinker: node-modules\n",
            ),
            (
                "bun",
                "1.3.0",
                "",
                "[install]\nminimumReleaseAge = 259200\n",
            ),
            (
                "bun",
                "1.3.4",
                "telemetry = false\n\n[install] # speed\noptional = true\n",
                "telemetry = false\n\n[install] # speed\nminimumReleaseAge = 259200\noptional = true\n",
            ),
            (
                "bun",
                "1.3.4",
                "[install.scopes]\nmine = \"https://registry.example.org\"",
                "[install.scopes]\nmine = \"https://registry.example.org\"\n[install]\nminimumReleaseAge = 259200\n",
            ),
            (
                "bun",
                "1.3.4",
                "[install]",
                "[install]\nminimumReleaseAge = 259200",
            ),
            (
                "uv",
                "uv 0.9.17 (0000000 2025-12-09)",
                "[pip]\nstrict = true\n",
                "exclude-newer = \"3 days\"\n[pip]\nstrict = true\n",
            ),
            (
                "pip",
                "26.1",
                "[global]\r\ntimeout = 60\r\n",
                "[global]\r\nuploaded-prior-to = P3D\ntimeout = 60\r\n",
            ),
            (
                "pip",
                "26.3.1",
                "[install]\nuser = true\n",
                "[install]\nuser = true\n\n[global]\nuploaded-prior-to = P3D\n",
            ),
        ];
        for (key, version, was, now) in cases {
            let found = if was.is_empty() {
                Found::Missing
            } else {
                text(was)
            };
            let home = crate::store::home();
            let w = state(key, version, settings_file(key, &home), &found, None);
            let s = suggestion(w.clone()).unwrap_or_else(|| panic!("{key}: {w:?}"));
            assert_eq!(s.id, format!("{RULE}:{key}"));
            assert_eq!(s.severity, Severity::Info);
            assert!(matches!(s.fix, Fix::Bigman { admin: false, .. }), "{s:?}");
            let edit = w.edit.unwrap();
            assert_eq!(edit.on(was).as_deref(), Some(now), "{key}");
            // The undo, from the record alone.
            let (_, before) = s.change.unwrap();
            let Work::User(c) = undo_change(&s.id, &before).unwrap() else {
                panic!("made as you")
            };
            let [Step::PutBack(back)] = c.steps.as_slice() else {
                panic!("{c:?}")
            };
            assert_eq!(back.path, w.file);
            assert_eq!(back.created, was.is_empty());
            assert_eq!(back.on(now).unwrap(), was, "{key}");
            // The setting it added is found again, so it is not suggested twice.
            let again = state(key, version, w.file, &text(now), None);
            assert!(again.set.is_some() && again.edit.is_none());
            assert!(suggestion(again).is_none(), "{key}");
        }
    }

    #[test]
    fn your_own_value_is_never_replaced() {
        for (key, version, file) in [
            ("npm", "11.10.0", "min-release-age = 1\n"),
            ("npm", "11.10.0", "before=2026-01-01\n"),
            ("pnpm", "10.20.0", "minimum-release-age=0\n"),
            ("yarn", "4.10.0", "\"npmMinimalAgeGate\": 7d\n"),
            ("bun", "1.3.0", "[install]\nminimumReleaseAge = 0\n"),
            ("bun", "1.3.0", "install = { minimumReleaseAge = 5 }\n"),
            ("uv", "0.10.0", "exclude-newer = false\n"),
            ("pip", "26.1", "[install]\nuploaded_prior_to = P1D\n"),
        ] {
            let w = state(key, version, "/home/alice/x".into(), &text(file), None);
            assert!(w.set.is_some() && w.edit.is_none(), "{key} {file}");
            assert!(suggestion(w).is_none(), "{key} {file}");
        }
        // Set somewhere else, such as npm's global file.
        let w = state(
            "npm",
            "11.11.0",
            "/home/alice/.npmrc".into(),
            &Found::Missing,
            Some("7".into()),
        );
        assert!(suggestion(w).is_none());
        assert!(is_off("0") && is_off("0s") && is_off("P0D") && is_off("0 days"));
        assert!(!is_off("10") && !is_off("3 days") && !is_off("P3D"));
    }

    #[test]
    fn versions_decide_what_is_offered() {
        let wait = |key: &str, version: &str| {
            state(key, version, "/home/alice/x".into(), &Found::Missing, None)
        };
        // Too old: steps that name the version, and no change.
        let s = suggestion(wait("npm", "10.9.8")).unwrap();
        assert!(s.change.is_none());
        assert!(
            matches!(&s.fix, Fix::Manual { steps } if steps.contains("11.10 or later") && steps.contains("min-release-age")),
            "{:?}",
            s.fix
        );
        assert!(suggestion(wait("npm", "11.9.0")).unwrap().change.is_none());
        assert!(suggestion(wait("uv", "0.9.16")).unwrap().change.is_none());
        // Your distribution's pip, and the Yarn a project chose, are left alone.
        assert!(suggestion(wait("pip", "pip 26.0.1 from /usr/lib (python 3.14)")).is_none());
        assert!(suggestion(wait("yarn", "1.22.22")).is_none());
        // These wait a day by themselves.
        assert!(suggestion(wait("pnpm", "11.0.0")).is_none());
        assert!(suggestion(wait("yarn", "4.15.0")).is_none());
        let i = Inputs {
            waits: vec![wait("pnpm", "11.2.0"), wait("npm", "?")],
            ..Default::default()
        };
        let (_, in_place, coverage) = review(&i, &Default::default());
        assert!(in_place
            .iter()
            .any(|p| p.detail == "pnpm 11.2.0 waits one day by itself."));
        assert!(coverage
            .skipped
            .iter()
            .any(|s| s.what == "Waiting period for new npm packages"));
        let v =
            |l: &[&str]| yarn_that_matters(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(v(&["4.17.0", "4.12.0", "3.8.7"]).as_deref(), Some("4.12.0"));
        assert_eq!(v(&["1.22.22", "4.17.0"]).as_deref(), Some("4.17.0"));
        assert_eq!(v(&[]), None);
    }

    #[test]
    fn a_file_written_another_way_gets_steps_instead() {
        for (key, version, file) in [
            ("yarn", "4.10.0", "---\nnodeLinker: pnp\n"),
            ("yarn", "4.10.0", "{ nodeLinker: pnp }\n"),
            ("bun", "1.3.0", "install = { optional = true }\n"),
            ("bun", "1.3.0", "not toml at all [\n"),
            ("uv", "0.10.0", "\u{feff}native-tls = true\n"),
            // An indented line would become part of the new value.
            ("pip", "26.1", "[global]\n  timeout = 60\n"),
        ] {
            let w = state(key, version, "/home/alice/x".into(), &text(file), None);
            assert!(w.edit.is_none(), "{key} {file}");
            let s = suggestion(w).unwrap();
            assert!(matches!(s.fix, Fix::Manual { .. }) && s.change.is_none());
        }
    }

    #[test]
    fn an_edited_record_removes_only_what_bigman_adds() {
        let added = |text: &str| Before::Added {
            text: text.into(),
            created: false,
            folder: false,
        };
        let id = "harden.packages.wait:npm";
        assert!(undo_change(id, &added("min-release-age=3\n")).is_ok());
        for text in ["", "\n", "fund=false\n", "min-release-age=3"] {
            assert!(undo_change(id, &added(text)).is_err(), "{text:?}");
        }
        assert!(undo_change("harden.packages.wait:cargo", &added("x\n")).is_err());
        assert!(undo_change(id, &Before::Fixed).is_err());
    }
}
