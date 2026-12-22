//! What an install command is about to fetch, read from its words. Nothing is
//! run here. A word that is not understood asks for nothing: the guard is there
//! to notice a package on a list, not to get in the way of a command.
use crate::checks::inventory::{python_name, CRATES, NPM, PYPI};

/// The commands the shell hands to Bigman first.
pub const TOOLS: [&str; 13] = [
    "npm", "npx", "pnpm", "pnpx", "yarn", "bun", "bunx", "pip", "pip3", "pipx", "uv", "uvx",
    "cargo",
];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Named {
    pub ecosystem: &'static str,
    pub name: String,
    /// Exact, or empty when the command leaves the choice to the tool.
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Nothing is installed, or not from a public registry.
    Nothing,
    /// npm can say itself what it would install: its dry run, with these words.
    Npm {
        dry_run: Vec<String>,
        named: Vec<Named>,
    },
    /// These packages, and whatever they need, which only the tool knows.
    Named(Vec<Named>),
    /// What the project's lockfile names.
    Lockfile,
    /// What a requirements file pins, and these.
    Requirements(Vec<String>, Vec<Named>),
}

const NPM_INSTALL: [&str; 14] = [
    "install",
    "i",
    "in",
    "ins",
    "inst",
    "insta",
    "instal",
    "isnt",
    "isnta",
    "isntal",
    "isntall",
    "add",
    "install-test",
    "it",
];
const NPM_CI: [&str; 9] = [
    "ci",
    "clean-install",
    "ic",
    "install-clean",
    "isntall-clean",
    "install-ci-test",
    "cit",
    "clean-install-test",
    "sit",
];
const NPM_UPDATE: [&str; 4] = ["update", "up", "upgrade", "udpate"];

/// Options followed by a value, which is not a package. One written with `=`
/// needs no entry.
const VALUED: [&str; 48] = [
    "--prefix",
    "-C",
    "--dir",
    "--cwd",
    "-w",
    "--workspace",
    "--registry",
    "--userconfig",
    "--globalconfig",
    "--cache",
    "--loglevel",
    "--tag",
    "--omit",
    "--include",
    "--before",
    "--save-prefix",
    "--install-strategy",
    "--script-shell",
    "--otp",
    "--cpu",
    "--os",
    "--libc",
    "--filter",
    "-F",
    "--min-release-age",
    "--config",
    "--store-dir",
    "-c",
    "--constraint",
    "-t",
    "--target",
    "--root",
    "--python",
    "-p",
    "--platform",
    "--python-version",
    "--implementation",
    "--abi",
    "--progress-bar",
    "--proxy",
    "--timeout",
    "--retries",
    "--features",
    "-F",
    "--profile",
    "--jobs",
    "-j",
    "--group",
];

/// The words that are not options, with where they stand.
fn plain<'a>(args: &'a [String], valued: &[&str]) -> Vec<(usize, &'a str)> {
    let mut out = vec![];
    let mut n = 0;
    while n < args.len() {
        let a = args[n].as_str();
        if a == "--" {
            out.extend((n + 1..args.len()).map(|i| (i, args[i].as_str())));
            break;
        }
        if !a.starts_with('-') || a == "-" {
            out.push((n, a));
        } else if valued.contains(&a) {
            n += 1;
        }
        n += 1;
    }
    out
}

/// The value of an option, as `--name value` or `--name=value`.
fn values<'a>(args: &'a [String], names: &[&str]) -> Vec<&'a str> {
    let mut out = vec![];
    for (n, a) in args.iter().enumerate() {
        if a == "--" {
            break;
        }
        for name in names {
            if a == name {
                out.extend(args.get(n + 1).map(String::as_str));
            } else if let Some(v) = a.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
                out.push(v);
            }
        }
    }
    out
}

fn has(args: &[String], names: &[&str]) -> bool {
    args.iter().take_while(|a| *a != "--").any(|a| {
        names
            .iter()
            .any(|n| a == n || a.strip_prefix(n).is_some_and(|r| r.starts_with('=')))
    })
}

fn exact(version: &str) -> String {
    let v = version.trim_start_matches(['v', '=']);
    let core = v.split(['-', '+']).next().unwrap_or("");
    let whole = core.split('.').count() == 3
        && core
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if whole {
        v.into()
    } else {
        String::new()
    }
}

/// `name`, `@scope/name`, either with `@version`, or `alias@npm:name@version`.
/// Files, addresses and repositories are not from the registry.
pub fn npm_spec(spec: &str) -> Option<Named> {
    let spec = match spec.split_once("@npm:") {
        Some((_, real)) => real,
        None => spec.strip_prefix("npm:").unwrap_or(spec),
    };
    let (name, version) = match spec.get(1..).and_then(|s| s.find('@')) {
        Some(at) => (&spec[..at + 1], &spec[at + 2..]),
        None => (spec, ""),
    };
    let own = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
    };
    let named = match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(s, n)| own(s) && own(n)),
        None => own(name),
    };
    let archive = [".tgz", ".tar", ".tar.gz"]
        .iter()
        .any(|e| name.ends_with(e));
    (named && !archive && !version.contains([':', '/'])).then(|| Named {
        ecosystem: NPM,
        name: name.into(),
        version: exact(version),
    })
}

/// `name`, `name[extra]`, `name==1.2`, `name>=1`, and uv's `name@1.2`.
pub fn python_spec(spec: &str) -> Option<Named> {
    let end = spec
        .find(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
        .unwrap_or(spec.len());
    let (name, rest) = spec.split_at(end);
    let file = [".whl", ".zip", ".gz", ".txt", ".toml"];
    if name.is_empty()
        || name.starts_with(['.', '-'])
        || rest.contains(['/', ':'])
        || rest.is_empty() && file.iter().any(|e| name.ends_with(e))
    {
        return None;
    }
    let rest = rest.split_once(']').map_or(rest, |(_, r)| r);
    let version = rest
        .trim()
        .strip_prefix("==")
        .or(rest.strip_prefix('@'))
        .map(|v| v.trim_start_matches('=').trim())
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()) && !v.contains(['*', ',', ' ']))
        .unwrap_or("");
    Some(Named {
        ecosystem: PYPI,
        name: python_name(name),
        version: version.into(),
    })
}

fn cargo_spec(spec: &str) -> Option<Named> {
    let (name, version) = spec.split_once('@').unwrap_or((spec, ""));
    (!name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
    .then(|| Named {
        ecosystem: CRATES,
        name: name.into(),
        version: exact(version),
    })
}

fn named(words: &[&str], one: fn(&str) -> Option<Named>) -> Ask {
    let list: Vec<Named> = words.iter().filter_map(|w| one(w)).collect();
    if list.is_empty() {
        Ask::Nothing
    } else {
        Ask::Named(list)
    }
}

/// Appended to npm's own words, after which the last one written counts: no
/// change, no script, and one line for each package whatever else was asked.
const DRY_RUN: [&str; 8] = [
    "--dry-run",
    "--ignore-scripts",
    "--no-audit",
    "--no-fund",
    "--loglevel=error",
    "--json=false",
    "--parseable=false",
    "--long=false",
];

fn dry_run(args: &[String]) -> Vec<String> {
    let end = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let mut out = args[..end].to_vec();
    out.extend(DRY_RUN.map(String::from));
    out.extend_from_slice(&args[end..]);
    out
}

/// npx and `npm exec`: the package named with -p, or the command itself.
fn exec(args: &[String]) -> Ask {
    let mut specs = values(args, &["-p", "--package"]);
    let words = plain(
        args,
        &[
            "-p",
            "--package",
            "-c",
            "--call",
            "-w",
            "--workspace",
            "--registry",
            "--userconfig",
            "--cache",
        ],
    );
    // `npx -c "..."` alone runs a line in the project's own environment.
    if specs.is_empty() && !has(args, &["-c", "--call"]) {
        specs.extend(words.first().map(|(_, w)| *w));
    }
    let list: Vec<Named> = specs.iter().filter_map(|s| npm_spec(s)).collect();
    if list.is_empty() {
        return Ask::Nothing;
    }
    let mut line: Vec<String> = ["install", "--no-save", "--legacy-peer-deps"]
        .map(String::from)
        .into();
    line.extend(
        values(args, &["--registry"])
            .iter()
            .map(|r| format!("--registry={r}")),
    );
    line.push("--".into());
    line.extend(specs.iter().map(|s| s.to_string()));
    Ask::Npm {
        dry_run: dry_run(&line),
        named: list,
    }
}

fn npm(args: &[String]) -> Ask {
    let words = plain(args, &VALUED);
    let Some((at, verb)) = words.first().copied() else {
        return Ask::Nothing;
    };
    // Asked for only to be shown something.
    if has(args, &["--dry-run", "--help", "-h"]) {
        return Ask::Nothing;
    }
    let rest: Vec<&str> = words[1..].iter().map(|(_, w)| *w).collect();
    if NPM_CI.contains(&verb) {
        return Ask::Lockfile;
    }
    let audit_fix = verb == "audit" && rest.first() == Some(&"fix");
    if NPM_INSTALL.contains(&verb) || NPM_UPDATE.contains(&verb) || audit_fix {
        // install-test would go on to run the project's tests.
        let mut line = args.to_vec();
        if ["install-test", "it"].contains(&verb) {
            line[at] = "install".into();
        }
        return Ask::Npm {
            dry_run: dry_run(&line),
            named: rest.iter().filter_map(|w| npm_spec(w)).collect(),
        };
    }
    match verb {
        "exec" | "x" => {
            let mut line = args.to_vec();
            line.remove(at);
            exec(&line)
        }
        // `npm init foo` runs the package create-foo.
        "init" | "create" | "innit" => match rest.first().and_then(|w| npm_spec(w)) {
            Some(n) => {
                let name = match n.name.strip_prefix('@').and_then(|s| s.split_once('/')) {
                    Some((scope, name)) => format!("@{scope}/create-{name}"),
                    None => format!("create-{}", n.name),
                };
                Ask::Named(vec![Named { name, ..n }])
            }
            None => Ask::Nothing,
        },
        _ => Ask::Nothing,
    }
}

/// pnpm, Yarn and Bun, which cannot say what they would install.
fn others(tool: &str, args: &[String]) -> Ask {
    let mut words: Vec<&str> = plain(args, &VALUED).iter().map(|(_, w)| *w).collect();
    if words.first() == Some(&"global") && tool == "yarn" {
        words.remove(0);
    }
    if has(args, &["--help", "-h", "--version", "-v", "--dry-run"]) {
        return Ask::Nothing;
    }
    let Some(verb) = words.first().copied() else {
        // Bare `yarn` installs.
        return if tool == "yarn" {
            Ask::Lockfile
        } else {
            Ask::Nothing
        };
    };
    let rest = &words[1..];
    match verb {
        "add" | "install" | "i" | "a" if rest.is_empty() => Ask::Lockfile,
        "ci" => Ask::Lockfile,
        "add" | "install" | "i" | "a" | "update" | "up" | "upgrade" => named(rest, npm_spec),
        "dlx" | "x" => named(&rest[..rest.len().min(1)], npm_spec),
        _ => Ask::Nothing,
    }
}

/// Packages from an index you name are not the public ones of that name.
const OWN_INDEX: [&str; 6] = [
    "-i",
    "--index-url",
    "--index",
    "--default-index",
    "--no-index",
    "--extra-index-url",
];

fn pip(args: &[String]) -> Ask {
    let valued: Vec<&str> = VALUED
        .iter()
        .copied()
        .chain([
            "-r",
            "--requirement",
            "-e",
            "--editable",
            "-f",
            "--find-links",
        ])
        .collect();
    let words = plain(args, &valued);
    if !matches!(words.first(), Some((_, "install" | "download" | "wheel")))
        || has(args, &OWN_INDEX)
    {
        return Ask::Nothing;
    }
    let list: Vec<Named> = words[1..]
        .iter()
        .filter_map(|(_, w)| python_spec(w))
        .collect();
    let files: Vec<String> = values(args, &["-r", "--requirement"])
        .iter()
        .filter(|f| !f.contains("://"))
        .map(|f| f.to_string())
        .collect();
    match (files.is_empty(), list) {
        (true, l) if l.is_empty() => Ask::Nothing,
        (true, l) => Ask::Named(l),
        (false, l) => Ask::Requirements(files, l),
    }
}

fn pipx(args: &[String]) -> Ask {
    let words = plain(
        args,
        &[
            "--spec",
            "--python",
            "--suffix",
            "--pip-args",
            "-i",
            "--index-url",
        ],
    );
    if has(args, &OWN_INDEX) {
        return Ask::Nothing;
    }
    let rest: Vec<&str> = words.iter().skip(1).map(|(_, w)| *w).collect();
    match words.first().map(|(_, w)| *w) {
        Some("install" | "upgrade") => named(&rest, python_spec),
        Some("run") => match values(args, &["--spec"]) {
            s if !s.is_empty() => named(&s, python_spec),
            _ => named(&rest[..rest.len().min(1)], python_spec),
        },
        Some("inject") => named(rest.get(1..).unwrap_or(&[]), python_spec),
        _ => Ask::Nothing,
    }
}

fn uvx(args: &[String]) -> Ask {
    let from = values(args, &["--from", "--with"]);
    if has(args, &OWN_INDEX) {
        return Ask::Nothing;
    }
    let words = plain(
        args,
        &["--from", "--with", "-p", "--python", "--with-requirements"],
    );
    let mut specs = from;
    if !has(args, &["--from"]) {
        specs.extend(words.first().map(|(_, w)| *w));
    }
    named(&specs, python_spec)
}

fn uv(args: &[String]) -> Ask {
    let words = plain(args, &VALUED);
    let after = |n: usize| args.get(words[n].0 + 1..).unwrap_or(&[]);
    match (
        words.first().map(|(_, w)| *w),
        words.get(1).map(|(_, w)| *w),
    ) {
        (Some("pip"), Some("install")) => pip(&args[words[1].0..]),
        (Some("tool"), Some("run")) => uvx(after(1)),
        (Some("tool"), Some("install")) if !has(args, &OWN_INDEX) => {
            let rest: Vec<&str> = plain(after(1), &["--with", "-p", "--python"])
                .iter()
                .map(|(_, w)| *w)
                .collect();
            named(&rest[..rest.len().min(1)], python_spec)
        }
        (Some("add"), Some(_)) if !has(args, &OWN_INDEX) => {
            let rest: Vec<&str> = words[1..].iter().map(|(_, w)| *w).collect();
            named(&rest, python_spec)
        }
        (Some("sync"), _) => Ask::Lockfile,
        _ => Ask::Nothing,
    }
}

fn cargo(args: &[String]) -> Ask {
    // `cargo +nightly add x`
    let args = match args.first() {
        Some(a) if a.starts_with('+') => &args[1..],
        _ => args,
    };
    if has(
        args,
        &["--git", "--path", "--registry", "--index", "--dry-run"],
    ) {
        return Ask::Nothing;
    }
    let words = plain(
        args,
        &[&VALUED[..], &["--version", "--vers", "--rename"]].concat(),
    );
    let rest: Vec<&str> = words.iter().skip(1).map(|(_, w)| *w).collect();
    match words.first().map(|(_, w)| *w) {
        Some("add" | "install") => {
            let mut ask = named(&rest, cargo_spec);
            if let (Ask::Named(list), [v]) = (&mut ask, &values(args, &["--version", "--vers"])[..])
            {
                list.iter_mut().for_each(|n| n.version = exact(v));
            }
            ask
        }
        _ => Ask::Nothing,
    }
}

pub fn read(tool: &str, args: &[String]) -> Ask {
    match tool {
        "npm" => npm(args),
        "npx" => exec(args),
        "pnpm" | "yarn" | "bun" => others(tool, args),
        "pnpx" | "bunx" => {
            let words = plain(args, &["-p", "--package"]);
            let mut specs = values(args, &["-p", "--package"]);
            if specs.is_empty() {
                specs.extend(words.first().map(|(_, w)| *w));
            }
            named(&specs, npm_spec)
        }
        "pip" | "pip3" => pip(args),
        "pipx" => pipx(args),
        "uv" => uv(args),
        "uvx" => uvx(args),
        "cargo" => cargo(args),
        _ => Ask::Nothing,
    }
}

/// The packages an npm dry run lists: "add NAME VERSION" and "change NAME OLD
/// => NEW", as npm prints them since version 9.
pub fn dry_run_lines(out: &str) -> Vec<Named> {
    out.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            let (name, version) = match w[..] {
                ["add", name, version] => (name, version),
                ["change", name, _, "=>", version] => (name, version),
                _ => return None,
            };
            Some(Named {
                ecosystem: NPM,
                name: name.into(),
                version: version.into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(line: &str) -> Ask {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        read(&words[0], &words[1..])
    }
    /// "name@version" of the packages a command names.
    fn names(line: &str) -> Vec<String> {
        match ask(line) {
            Ask::Named(l) | Ask::Npm { named: l, .. } | Ask::Requirements(_, l) => l
                .iter()
                .map(|n| format!("{}@{}", n.name, n.version))
                .collect(),
            _ => vec![],
        }
    }

    #[test]
    fn npm_commands_that_install_are_told_from_the_rest() {
        assert_eq!(
            names("npm install chalk@5.6.1 @types/node"),
            ["chalk@5.6.1", "@types/node@"]
        );
        assert_eq!(
            names("npm --prefix web i -D left-pad@^1.0.0"),
            ["left-pad@"]
        );
        assert_eq!(
            names("npm i ./local ../up file:x github:a/b a/b https://x.example/y.tgz z.tgz"),
            Vec::<String>::new()
        );
        assert_eq!(names("npm i mine@npm:real@1.2.3"), ["real@1.2.3"]);
        assert_eq!(ask("npm ci"), Ask::Lockfile);
        for quiet in [
            "npm",
            "npm run install",
            "npm test",
            "npm view chalk",
            "npm install --help",
            "npm i x --dry-run",
            "npm publish",
            "npm uninstall x",
        ] {
            assert_eq!(ask(quiet), Ask::Nothing, "{quiet}");
        }
        assert_eq!(names("npm init vite@latest"), ["create-vite@"]);
        assert_eq!(names("npm create @scope/app"), ["@scope/create-app@"]);
    }

    #[test]
    fn the_dry_run_changes_nothing_whatever_was_asked() {
        let Ask::Npm { dry_run, .. } = ask("npm it --foreground-scripts --json x -- y") else {
            panic!()
        };
        assert_eq!(dry_run[0], "install", "tests are not run");
        let end = dry_run.iter().position(|a| a == "--").unwrap();
        let last = |name: &str| {
            dry_run[..end]
                .iter()
                .rfind(|a| a.starts_with(name))
                .unwrap()
                .clone()
        };
        assert_eq!(last("--json"), "--json=false");
        assert_eq!(last("--dry-run"), "--dry-run");
        assert_eq!(last("--ignore-scripts"), "--ignore-scripts");
        assert_eq!(dry_run[end + 1..], ["y"]);
        let Ask::Npm { dry_run, .. } = ask("npx -p cowsay@1.6.0 cowthink hi") else {
            panic!()
        };
        let end = dry_run.iter().position(|a| a == "--").unwrap();
        assert!(dry_run[..end].contains(&"--dry-run".to_string()));
        assert_eq!(dry_run[end + 1..], ["cowsay@1.6.0"]);
    }

    #[test]
    fn other_tools_are_read_by_name() {
        assert_eq!(
            names("npx -y create-thing@2.0.0 app --flag"),
            ["create-thing@2.0.0"]
        );
        assert_eq!(names("npm exec -- eslint ."), ["eslint@"]);
        assert_eq!(names("pnpm add -D --filter web vite@7.1.0"), ["vite@7.1.0"]);
        assert_eq!(names("yarn global add x"), ["x@"]);
        assert_eq!(names("pnpm dlx degit a/b dest"), ["degit@"]);
        for lock in [
            "pnpm install",
            "yarn",
            "yarn install --immutable",
            "bun i",
            "uv sync",
        ] {
            assert_eq!(ask(lock), Ask::Lockfile, "{lock}");
        }
        assert_eq!(
            names("pip install -U Requests[socks]==2.32.0 numpy>=2 ./pkg x.whl"),
            ["requests@2.32.0", "numpy@"]
        );
        assert_eq!(
            ask("pip install --index-url https://pypi.example.org/simple corp"),
            Ask::Nothing
        );
        assert_eq!(
            ask("pip install -r requirements.txt flask"),
            Ask::Requirements(
                vec!["requirements.txt".into()],
                vec![python_spec("flask").unwrap()]
            )
        );
        assert_eq!(
            names("pipx run --spec black==24.1.0 black ."),
            ["black@24.1.0"]
        );
        assert_eq!(names("pipx inject tool extra"), ["extra@"]);
        assert_eq!(
            names("uvx --from mcp-server==1.0 serve"),
            ["mcp-server@1.0"]
        );
        assert_eq!(names("uvx ruff@0.5.0 check"), ["ruff@0.5.0"]);
        assert_eq!(names("uv pip install torch"), ["torch@"]);
        assert_eq!(names("uv tool install ty"), ["ty@"]);
        assert_eq!(names("uv add httpx"), ["httpx@"]);
        assert_eq!(
            names("cargo +nightly install ripgrep --version 14.1.0"),
            ["ripgrep@14.1.0"]
        );
        assert_eq!(
            names("cargo add serde@1.0.200 --features derive"),
            ["serde@1.0.200"]
        );
        for quiet in [
            "cargo build",
            "cargo install --path .",
            "pip list",
            "uv run x.py",
            "pnpm run add",
            "bun x.ts",
            "yarn build",
        ] {
            assert_eq!(ask(quiet), Ask::Nothing, "{quiet}");
        }
    }

    #[test]
    fn npm_output_is_read() {
        let out = "add is-number 6.0.0\nchange chalk 5.6.0 => 5.6.1\nremove x 1.0.0\n\nadded 2 packages in 1s\n";
        let l = dry_run_lines(out);
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[1].name.as_str(), l[1].version.as_str()),
            ("chalk", "5.6.1")
        );
    }
}
