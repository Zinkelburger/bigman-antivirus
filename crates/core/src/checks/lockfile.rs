//! Lockfile linter: what a lockfile pins, and with diff mode what a change adds.
//! npm (package-lock.json v2/v3), Yarn v1 (yarn.lock), pnpm (pnpm-lock.yaml),
//! Bun (bun.lock) and Cargo (Cargo.lock), read as text; nothing is installed.
use crate::{
    model::{Report, Severity},
    store::{read_file, MAX_INPUT},
};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::LazyLock,
};

/// Packages checked from one lockfile, as entries from one archive.
const MAX_PACKAGES: usize = 100_000;
/// Findings listed from one lockfile, as from one installer.
const MAX_FINDINGS: usize = 2_000;

/// One locked package, in a shape every format fits.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Locked {
    pub name: String,
    pub version: String,
    /// Where the package manager downloads it from.
    pub resolved: Option<String>,
    pub integrity: Option<String>,
    /// The lockfile records that it runs an install script.
    pub install_script: bool,
}

/// Registries whose packages need no remark; anything else is named.
const REGISTRIES: [&str; 6] = [
    "https://registry.npmjs.org/",
    "https://registry.yarnpkg.com/",
    "https://registry.npmmirror.com/",
    "registry+https://github.com/rust-lang/crates.io-index",
    "sparse+https://index.crates.io/",
    // Yarn Berry writes registry packages as `name@npm:1.2.3`.
    "npm:",
];

/// A source that is not a package registry: git, a plain URL, a local path.
fn non_registry(resolved: &str) -> bool {
    !REGISTRIES.iter().any(|r| resolved.starts_with(r))
}

/// Whether a package comes from its public registry, as far as the lockfile
/// says: a mirror or a private registry may serve the same name otherwise. npm
/// writes no address for the project's own workspaces; the other formats have
/// none for ordinary packages either.
pub(super) fn from_registry(format: Format, p: &Locked) -> bool {
    p.resolved
        .as_deref()
        .map_or(format != Format::Npm, |r| !non_registry(r))
}

/// The part of a registry address after the registry itself, so a move between
/// npmjs.org and its yarnpkg.com mirror is not a change of source.
fn registry_path(resolved: &str) -> &str {
    REGISTRIES
        .iter()
        .find_map(|r| resolved.strip_prefix(r))
        .unwrap_or(resolved)
}

/// Splits `name@spec` at the `@` after the name; a scope's leading `@` is part of the name.
fn split_spec(spec: &str) -> Option<(&str, &str)> {
    let at = spec.get(1..)?.find('@')? + 1;
    Some((&spec[..at], &spec[at + 1..]))
}

/// SRI hashes (`sha512-…`) as opposed to other strings that happen to start with "sha".
static SRI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sha(1|256|384|512)-[A-Za-z0-9+/=]+$").expect("valid regex"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Npm,
    Yarn,
    Pnpm,
    Bun,
    Cargo,
}

pub fn format_of(path: &Path) -> Option<Format> {
    match path.file_name()?.to_str()? {
        "package-lock.json" | "npm-shrinkwrap.json" => Some(Format::Npm),
        "yarn.lock" => Some(Format::Yarn),
        "pnpm-lock.yaml" => Some(Format::Pnpm),
        "bun.lock" => Some(Format::Bun),
        "Cargo.lock" => Some(Format::Cargo),
        _ => None,
    }
}

fn npm(text: &str) -> Result<Vec<Locked>> {
    let v: serde_json::Value =
        serde_json::from_str(text).context("package-lock.json is not JSON")?;
    let packages = v.get("packages").and_then(|p| p.as_object()).context(
        "Only lockfileVersion 2 and 3 are read; regenerate older lockfiles with a current npm",
    )?;
    Ok(packages
        .iter()
        .filter(|(path, entry)| {
            !path.is_empty() && entry.get("link").and_then(|l| l.as_bool()) != Some(true)
        })
        .map(|(path, entry)| {
            let s = |k: &str| entry.get(k).and_then(|x| x.as_str()).map(str::to_string);
            Locked {
                name: s("name").unwrap_or_else(|| {
                    path.rsplit("node_modules/")
                        .next()
                        .unwrap_or(path)
                        .to_string()
                }),
                version: s("version").unwrap_or_default(),
                resolved: s("resolved"),
                integrity: s("integrity"),
                install_script: entry.get("hasInstallScript").and_then(|x| x.as_bool())
                    == Some(true),
            }
        })
        .collect())
}

/// Yarn: `"name@^1", name@~1:` headers, then indented fields. v1 writes
/// `version "1.2.0"`, `resolved "url"` and `integrity sha512-…`; Berry (v2+,
/// marked by `__metadata:`) writes `version: 1.2.0`, `resolution: "name@npm:1.2.0"`
/// and `checksum: …`.
fn yarn(text: &str) -> Vec<Locked> {
    let berry = text.lines().any(|l| l == "__metadata:");
    let mut out = vec![];
    let mut current: Option<Locked> = None;
    for line in text.lines() {
        if !line.starts_with(' ') && line.ends_with(':') && !line.starts_with('#') {
            out.extend(current.take());
            let spec = line
                .trim_end_matches(':')
                .split(", ")
                .next()
                .unwrap_or("")
                .trim_matches('"');
            if spec == "__metadata" {
                continue;
            }
            current = Some(Locked {
                name: split_spec(spec).map_or(spec, |(n, _)| n).to_string(),
                version: String::new(),
                resolved: None,
                integrity: None,
                install_script: false,
            });
        } else if let Some(c) = current.as_mut() {
            // The entry's own fields sit two spaces in; deeper lines belong to
            // `dependencies:` and the like, whose keys are package names.
            if line.len() - line.trim_start_matches(' ').len() != 2 {
                continue;
            }
            let Some((key, v)) = yarn_field(line.trim()) else {
                continue;
            };
            match (berry, key) {
                (_, "version") => c.version = v,
                (true, "resolution") => c.resolved = Some(berry_source(&v)),
                (true, "checksum") => c.integrity = Some(v),
                (false, "resolved") => c.resolved = Some(v),
                (false, "integrity") => c.integrity = Some(v),
                _ => {}
            }
        }
    }
    out.extend(current);
    // Workspace packages are the project itself.
    out.retain(|p| {
        !p.resolved
            .as_deref()
            .is_some_and(|r| r.starts_with("workspace:"))
    });
    out
}

/// One `key value` field line of a Yarn lockfile, as both formats accept it:
/// the key bare or quoted, then a colon (always in Berry's YAML, optional in
/// v1), then the value, bare or quoted.
fn yarn_field(t: &str) -> Option<(&str, String)> {
    let (key, rest) = match t.strip_prefix(['"', '\'']) {
        Some(q) => {
            let end = q.find(['"', '\''])?;
            (&q[..end], &q[end + 1..])
        }
        None => {
            let end = t
                .find(|c: char| c == ':' || c.is_whitespace())
                .unwrap_or(t.len());
            (&t[..end], &t[end..])
        }
    };
    let rest = rest.strip_prefix(':').unwrap_or(rest);
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some((key, rest.trim().trim_matches(['"', '\'']).to_string()))
}

/// Where a Berry `resolution` downloads from: `npm:1.2.0`, `https://…`,
/// `git+ssh://…`, `file:…`. A `patch:` wraps the package it patches, whose
/// source is what counts; the patch itself is a file in the project.
fn berry_source(resolution: &str) -> String {
    let spec = split_spec(resolution).map_or(resolution, |(_, s)| s);
    match spec.strip_prefix("patch:") {
        Some(inner) => {
            let inner = inner
                .split('#')
                .next()
                .unwrap_or(inner)
                .replace("%3A", ":")
                .replace("%40", "@");
            split_spec(&inner).map_or(inner.clone(), |(_, s)| s.to_string())
        }
        None => spec.to_string(),
    }
}

/// pnpm: package keys under `packages:`. v5 writes `/name/1.0.0_peer:`, v6
/// `/name@1.0.0(peer):` and v9 `name@1.0.0:`; non-registry packages may be keyed
/// by their source (`github.com/o/r/sha:`) and carry `name:` and `version:`
/// fields. Each has a `resolution: {integrity: …}`, `{tarball: …}`,
/// `{repo: …}` or `{directory: …}`, and `requiresBuild: true` for install scripts.
fn pnpm(text: &str) -> Vec<Locked> {
    let v5 = text
        .lines()
        .find_map(|l| l.strip_prefix("lockfileVersion:"))
        .is_some_and(|v| v.trim().trim_matches('\'').starts_with('5'));
    let mut out = vec![];
    let mut in_packages = false;
    let mut current: Option<Locked> = None;
    // Inside a `resolution:` written as a block rather than `{...}`.
    let mut block = false;
    let indent = |l: &str| l.len() - l.trim_start_matches(' ').len();
    let resolution = |c: &mut Locked, part: &str| match part
        .split_once(": ")
        .map(|(k, v)| (k.trim(), v.trim().trim_matches(['\'', '"'])))
    {
        Some(("integrity", v)) => c.integrity = Some(v.into()),
        Some(("tarball", v)) => c.resolved = Some(v.into()),
        Some(("repo", v)) => c.resolved = Some(format!("git+{v}")),
        Some(("directory", v)) => c.resolved = Some(format!("file:{v}")),
        _ => {}
    };
    for line in text.lines() {
        let line = yaml_uncommented(line);
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            out.extend(current.take());
            in_packages = line == "packages:";
            continue;
        }
        if !in_packages {
            continue;
        }
        let t = line.trim();
        if block && indent(line) > 4 {
            if let Some(c) = current.as_mut() {
                resolution(c, t);
            }
            continue;
        }
        block = false;
        if indent(line) == 2 && t.ends_with(':') {
            out.extend(current.take());
            let key = t.trim_end_matches(':').trim_matches(['\'', '"']);
            let (name, version) = pnpm_key(key, v5);
            current = Some(Locked {
                name: name.into(),
                version: version.into(),
                resolved: None,
                integrity: None,
                install_script: false,
            });
        } else if let Some(c) = current.as_mut().filter(|_| indent(line) == 4) {
            if t == "resolution:" {
                block = true;
            } else if let Some(rest) = t.strip_prefix("resolution: {") {
                for part in rest.trim_end_matches('}').split(", ") {
                    resolution(c, part);
                }
            } else if let Some(v) = t.strip_prefix("name: ") {
                c.name = v.trim_matches(['\'', '"']).into();
            } else if let Some(v) = t.strip_prefix("version: ") {
                c.version = v.trim_matches(['\'', '"']).into();
            } else if t == "requiresBuild: true" {
                c.install_script = true;
            }
        }
    }
    out.extend(current);
    out
}

/// A YAML line without its comment: from a `#` that starts the line or
/// follows a space, outside quotes.
pub(super) fn yaml_uncommented(line: &str) -> &str {
    let mut quote = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '#') if prev == ' ' => return line[..i].trim_end(),
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
        prev = c;
    }
    line
}

/// Why the `packages:` map of a pnpm lockfile was not read in full: written
/// inline, or with its entries indented other than the two spaces pnpm writes.
fn pnpm_layout(text: &str) -> Option<String> {
    let mut lines = text.lines().map(yaml_uncommented);
    let header = lines.find(|l| l.starts_with("packages:"))?;
    let inline = header["packages:".len()..].trim();
    if !inline.is_empty() && inline != "{}" {
        return Some("Its packages are written inline, which Bigman does not read".into());
    }
    let first = lines.find(|l| !l.trim().is_empty())?;
    let indent = first.len() - first.trim_start_matches(' ').len();
    (indent != 0 && indent != 2).then(|| {
        format!(
            "Its packages are indented by {indent} spaces; Bigman reads the two that pnpm writes"
        )
    })
}

/// Name and version from a pnpm package key, leaving both empty when the key is
/// a source address (the entry's `name:` and `version:` fields fill them in).
fn pnpm_key(key: &str, v5: bool) -> (&str, &str) {
    let key = key.split('(').next().unwrap_or(key);
    if v5 {
        // `/name/1.0.0_peer@2.0.0` or `/@scope/name/1.0.0`.
        return match key.strip_prefix('/').and_then(|k| k.rsplit_once('/')) {
            Some((name, version)) => (name, version.split('_').next().unwrap_or(version)),
            None => ("", ""),
        };
    }
    split_spec(key.strip_prefix('/').unwrap_or(key)).unwrap_or(("", ""))
}

/// Bun: JSONC with `"packages": { "key": [spec, …] }`. Registry packages are
/// `["name@1.0.0", "registry-or-empty", {…}, "sha512-…"]`; git, GitHub, tarball
/// and path packages put the source in the spec (`name@github:o/r#sha`).
fn bun(text: &str) -> Result<Vec<Locked>> {
    let v: serde_json::Value =
        serde_json::from_str(&super::repo::strip_jsonc(text)).context("bun.lock is not JSON")?;
    let packages = v
        .get("packages")
        .and_then(|p| p.as_object())
        .context("bun.lock has no packages")?;
    Ok(packages
        .values()
        .filter_map(|entry| {
            let a = entry.as_array()?;
            let (name, spec) = split_spec(a.first()?.as_str()?)?;
            if spec.starts_with("workspace:") {
                return None;
            }
            // A spec with a protocol is its own source; a plain version is
            // from the registry named in the second element, or the default.
            let resolved = if spec.contains(':') {
                Some(spec.to_string())
            } else {
                a.get(1)
                    .and_then(|x| x.as_str())
                    .filter(|r| !r.is_empty())
                    .map(str::to_string)
            };
            Some(Locked {
                name: name.into(),
                version: spec.into(),
                resolved,
                integrity: a
                    .iter()
                    .filter_map(|x| x.as_str())
                    .find(|s| SRI.is_match(s))
                    .map(str::to_string),
                install_script: false,
            })
        })
        .collect())
}

/// Cargo: `[[package]]` tables with `name`, `version`, `source`, `checksum`,
/// read as TOML. A file that is not TOML, which Cargo would refuse, is read
/// line by line as Cargo writes it.
fn cargo(text: &str) -> Vec<Locked> {
    if let Ok(t) = text.parse::<toml::Table>() {
        let s = |p: &toml::Value, k: &str| p.get(k).and_then(|v| v.as_str()).map(str::to_string);
        return t
            .get("package")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
            .filter_map(|p| {
                Some(Locked {
                    name: s(p, "name").unwrap_or_default(),
                    version: s(p, "version").unwrap_or_default(),
                    // Workspace members have no source; they are the project itself.
                    resolved: Some(s(p, "source")?),
                    integrity: s(p, "checksum"),
                    install_script: false,
                })
            })
            .collect();
    }
    let mut out = vec![];
    let mut current: Option<Locked> = None;
    for line in text.lines() {
        if line.trim() == "[[package]]" {
            out.extend(current.take());
            current = Some(Locked {
                name: String::new(),
                version: String::new(),
                resolved: None,
                integrity: None,
                install_script: false,
            });
        } else if let Some(c) = current.as_mut() {
            let Some((k, v)) = line.split_once(" = ") else {
                continue;
            };
            let v = v.trim().trim_matches('"').to_string();
            match k.trim() {
                "name" => c.name = v,
                "version" => c.version = v,
                "source" => c.resolved = Some(v),
                "checksum" => c.integrity = Some(v),
                _ => {}
            }
        }
    }
    out.extend(current);
    // Workspace members have no source; they are the project itself.
    out.retain(|p| p.resolved.is_some());
    out
}

pub fn parse(format: Format, text: &str) -> Result<Vec<Locked>> {
    Ok(match format {
        Format::Npm => npm(text)?,
        Format::Yarn => yarn(text),
        Format::Pnpm => pnpm(text),
        Format::Bun => bun(text)?,
        Format::Cargo => cargo(text),
    })
}

/// Why a lockfile Bigman can open would still be misread, so the report says
/// Incomplete instead of passing a file it did not understand.
pub fn unsupported(format: Format, text: &str, parsed: &[Locked]) -> Option<String> {
    if format == Format::Pnpm {
        let version = text
            .lines()
            .find_map(|l| l.strip_prefix("lockfileVersion:"))
            .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
            .unwrap_or_default();
        if !["5", "6", "9"].iter().any(|v| version.starts_with(v)) {
            return Some(format!(
                "pnpm lockfileVersion {version:?} is not one Bigman reads (5, 6 and 9 are)"
            ));
        }
        if let Some(why) = pnpm_layout(text) {
            return Some(why);
        }
    }
    let unnamed = parsed
        .iter()
        .filter(|p| p.name.is_empty() || p.version.is_empty())
        .count();
    // Yarn headers at the left margin, without Berry's metadata and workspaces.
    let yarn_entries = || {
        text.lines()
            .filter(|l| !l.starts_with([' ', '#']) && l.ends_with(':'))
            .filter(|l| *l != "__metadata:" && !l.contains("@workspace:"))
            .count()
    };
    match format {
        Format::Yarn if parsed.is_empty() && yarn_entries() > 0 => Some(format!(
            "None of its {} entries were recognised; the file may use a newer format than Bigman reads",
            yarn_entries()
        )),
        Format::Yarn | Format::Pnpm if unnamed > 0 => Some(format!(
            "{unnamed} of {} entries had no recognisable name and version",
            parsed.len()
        )),
        _ => None,
    }
}

/// A change of download source or hash at the same version, ignoring a move
/// between registry mirrors and an upgrade of the hash algorithm.
fn source_changed(old: &Locked, new: &Locked) -> bool {
    let place = |p: &Locked| p.resolved.as_deref().map(registry_path).map(str::to_string);
    let algorithm = |i: &str| i.split(['-', '/']).next().unwrap_or("").to_string();
    let hash_changed = match (&old.integrity, &new.integrity) {
        (Some(a), Some(b)) => a != b && algorithm(a) == algorithm(b),
        _ => false,
    };
    place(old) != place(new) || hash_changed
}

/// The rules over one lockfile, or with `before`, over what changed since it.
pub fn assess(r: &mut Report, file: &str, now: &[Locked], before: Option<&[Locked]>) {
    let mut old: BTreeMap<&str, Vec<&Locked>> = BTreeMap::new();
    for p in before.unwrap_or(&[]) {
        old.entry(p.name.as_str()).or_default().push(p);
    }
    // Looked up, not searched: many entries of one name would make a search
    // of each name's earlier entries quadratic.
    let unchanged: HashSet<&Locked> = before.unwrap_or(&[]).iter().collect();
    let start = r.findings.len();
    let mut cut = false;
    for p in now {
        if r.findings.len() - start >= MAX_FINDINGS {
            cut = true;
            break;
        }
        let prior = old.get(p.name.as_str()).map(Vec::as_slice).unwrap_or(&[]);
        if before.is_some() && unchanged.contains(p) {
            continue;
        }
        let at = format!(
            "{file}: {}@{}{}",
            p.name,
            p.version,
            p.resolved
                .as_ref()
                .map(|r| format!("\nresolved {r}"))
                .unwrap_or_default()
        );
        if let Some(o) = prior
            .iter()
            .find(|o| o.version == p.version && source_changed(o, p))
        {
            let show = |l: &Locked| {
                format!(
                    "resolved {}\nintegrity {}",
                    l.resolved.as_deref().unwrap_or("(none)"),
                    l.integrity.as_deref().unwrap_or("(none)")
                )
            };
            r.add(
                "lockfile.source-changed",
                Severity::High,
                &format!("{}@{} changed where it downloads from without a new version", p.name, p.version),
                format!("{file}: {}@{}\nbefore:\n{}\nnow:\n{}", p.name, p.version, show(o), show(p)),
                "A published version never changes, so a new address or hash for the same version means the lockfile was edited by hand or by a tool. Find out who changed it before installing.",
            );
        }
        if let Some(resolved) = p.resolved.as_deref().filter(|r| non_registry(r)) {
            r.add(
                "lockfile.non-registry",
                Severity::Review,
                &format!("{} comes from outside the package registry", p.name),
                &at,
                &format!(
                    "Dependencies from git, a plain URL or a local path skip the registry's checks and can change without a version bump. Make sure {} is meant to come from {}.",
                    p.name,
                    resolved.split(['#', '?']).next().unwrap_or(resolved)
                ),
            );
        }
        let registry = p.resolved.as_deref().is_some_and(|r| !non_registry(r));
        if registry && p.integrity.is_none() {
            r.add(
                "lockfile.missing-integrity",
                Severity::Review,
                &format!("{} has no integrity hash", p.name),
                &at,
                "Without a hash the package manager cannot tell if the download changed. Regenerate the lockfile with a current package manager.",
            );
        }
        if p.install_script {
            let title = match (
                before.is_some(),
                prior.is_empty(),
                prior.iter().any(|o| o.install_script),
            ) {
                (false, _, _) => format!("{} runs an install script", p.name),
                (true, true, _) => format!("New dependency {} runs an install script", p.name),
                (true, false, false) => format!("{} now runs an install script", p.name),
                (true, false, true) => format!("{} changed and runs an install script", p.name),
            };
            let new = before.is_some();
            r.add(
                if new { "lockfile.new-install-hook" } else { "lockfile.install-hook" },
                if new { Severity::Review } else { Severity::Info },
                &title,
                &at,
                "Install scripts run with your permissions during npm install. Read the package's scripts, or install with --ignore-scripts.",
            );
        }
    }
    if cut || r.findings.len() - start > MAX_FINDINGS {
        r.findings.truncate(start + MAX_FINDINGS);
        r.coverage.skip(
            format!("Findings in {file} past the first {MAX_FINDINGS}"),
            crate::model::SkipReason::LimitReached,
            "Later packages were not checked.",
        );
    }
}

/// Lockfiles are read up to this size.
pub const MAX_LOCKFILE: u64 = 4 * MAX_INPUT;

/// Lints `path`, or with `against` reports what changed since that older copy.
pub fn lockfile(path: &Path, against: Option<&Path>) -> Result<Report> {
    let format = format_of(path).with_context(|| format!("{} is not a lockfile Bigman reads (package-lock.json, yarn.lock, pnpm-lock.yaml, bun.lock, Cargo.lock)", path.display()))?;
    // The packages, what the format could not show, and how many were past
    // the package limit.
    let read = |p: &Path| -> Result<(Vec<Locked>, Option<String>, usize)> {
        let text = String::from_utf8_lossy(&read_file(p, MAX_LOCKFILE)?).into_owned();
        let mut parsed = parse(format, &text)?;
        let problem = unsupported(format, &text, &parsed);
        let past = parsed.len().saturating_sub(MAX_PACKAGES);
        parsed.truncate(MAX_PACKAGES);
        Ok((parsed, problem, past))
    };
    let (now, problem, past) = read(path)?;
    let (before, before_problem, before_past) = match against {
        Some(p) if format_of(p).is_some_and(|f| f != format) => {
            bail!("Compare lockfiles of the same kind")
        }
        Some(p) => {
            let (b, problem, past) = read(p)?;
            (Some(b), problem, past)
        }
        None => (None, None, 0),
    };
    let mut r = Report::new("Lockfile check", path.display());
    r.coverage
        .checked
        .push(format!("{} locked packages", now.len()));
    r.coverage.push(if before.is_some() {
        "Only packages that are new or changed since the older lockfile are checked.".into()
    } else {
        "Reads the lockfile as text; nothing is installed. Install hooks are listed where the lockfile records them (npm and pnpm).".into()
    });
    let older = against.unwrap_or(path);
    for (which, problem, past) in [(path, problem, past), (older, before_problem, before_past)] {
        if let Some(detail) = problem {
            r.coverage.skip(
                format!("Part of {}", which.display()),
                crate::model::SkipReason::Unreadable,
                detail,
            );
        }
        if past > 0 {
            r.coverage.skip(
                format!("{past} packages in {}", which.display()),
                crate::model::SkipReason::LimitReached,
                format!("Packages past the first {MAX_PACKAGES} were not checked."),
            );
        }
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    assess(&mut r, &name, &now, before.as_deref());
    r.findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_and_finding_counts_stop_at_their_limits() {
        // Every package and every finding was kept: a 32 MiB lockfile of tiny
        // git dependencies made one finding each, with no end but the file.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("yarn.lock");
        let mut text = String::from("# yarn lockfile v1\n\n");
        for i in 0..(MAX_PACKAGES + 10) {
            text.push_str(&format!(
                "p{i}@x:\n  version \"1.0.0\"\n  resolved \"git+https://example.invalid/p{i}.git\"\n\n"
            ));
        }
        std::fs::write(&path, text).unwrap();
        let r = lockfile(&path, None).unwrap();
        assert!(r.is_incomplete());
        assert_eq!(r.findings.len(), MAX_FINDINGS);
        assert_eq!(
            r.coverage.checked[0],
            format!("{MAX_PACKAGES} locked packages")
        );
        let skipped: Vec<&str> = r.coverage.skipped.iter().map(|s| s.what.as_str()).collect();
        assert!(
            skipped.iter().any(|s| s.starts_with("10 packages in")),
            "{skipped:?}"
        );
        assert!(
            skipped
                .iter()
                .any(|s| s.starts_with("Findings in yarn.lock")),
            "{skipped:?}"
        );
        // Comparing against itself finds nothing, without a search per entry.
        let r = lockfile(&path, Some(&path)).unwrap();
        assert!(r.findings.is_empty());
    }

    #[test]
    fn reads_each_format() {
        let yarn = yarn("# yarn lockfile v1\n\n\"@scope/a@^1.0.0\", \"@scope/a@^1.1.0\":\n  version \"1.2.0\"\n  resolved \"https://registry.yarnpkg.com/@scope/a/-/a-1.2.0.tgz#abc\"\n  integrity sha512-xyz\n");
        assert_eq!(
            (
                yarn[0].name.as_str(),
                yarn[0].version.as_str(),
                yarn[0].integrity.as_deref()
            ),
            ("@scope/a", "1.2.0", Some("sha512-xyz"))
        );
        let pnpm = pnpm("lockfileVersion: '9.0'\n\npackages:\n\n  esbuild@0.21.5:\n    resolution: {integrity: sha512-abc}\n    requiresBuild: true\n\n  /left-pad@1.3.0:\n    resolution: {tarball: https://example.org/left-pad.tgz}\n");
        assert_eq!(pnpm.len(), 2);
        assert!(pnpm[0].install_script);
        assert_eq!(
            pnpm[1].resolved.as_deref(),
            Some("https://example.org/left-pad.tgz")
        );
        let cargo = cargo("[[package]]\nname = \"bigman\"\nversion = \"0.2.0\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"abc\"\n");
        assert_eq!(cargo.len(), 1, "workspace members are the project itself");
    }

    fn pkg(name: &str, version: &str, resolved: &str, integrity: &str) -> Locked {
        Locked {
            name: name.into(),
            version: version.into(),
            resolved: Some(resolved.into()),
            integrity: (!integrity.is_empty()).then(|| integrity.into()),
            install_script: false,
        }
    }

    fn rules(now: &[Locked], before: &[Locked]) -> Vec<String> {
        let mut r = Report::new("Lockfile check", "test");
        assess(&mut r, "package-lock.json", now, Some(before));
        r.findings.into_iter().map(|f| f.rule).collect()
    }

    #[test]
    fn diff_sees_a_new_source_at_the_same_version() {
        let old = pkg(
            "lodash",
            "4.17.21",
            "https://registry.npmjs.org/lodash/-/lodash-4.17.21.tgz",
            "sha512-A",
        );
        let swapped = pkg("lodash", "4.17.21", "https://evil.example/lodash.tgz", "");
        assert_eq!(
            rules(std::slice::from_ref(&swapped), std::slice::from_ref(&old)),
            ["lockfile.source-changed", "lockfile.non-registry"]
        );
        assert!(
            rules(std::slice::from_ref(&old), std::slice::from_ref(&old)).is_empty(),
            "unchanged entries are skipped"
        );
        // A move to the yarnpkg.com mirror and an upgrade of the hash algorithm are not changes of source.
        let mirror = pkg(
            "lodash",
            "4.17.21",
            "https://registry.yarnpkg.com/lodash/-/lodash-4.17.21.tgz",
            "sha1-B",
        );
        assert!(rules(&[mirror], &[old]).is_empty());
    }

    #[test]
    fn diff_names_an_install_script_on_an_existing_package() {
        let old = pkg(
            "esbuild",
            "0.21.0",
            "https://registry.npmjs.org/esbuild/-/esbuild-0.21.0.tgz",
            "sha512-A",
        );
        let mut new = old.clone();
        new.install_script = true;
        let mut r = Report::new("Lockfile check", "test");
        assess(&mut r, "f", &[new], Some(&[old]));
        assert_eq!(r.findings[0].summary, "esbuild now runs an install script");
    }

    #[test]
    fn reads_yarn_berry() {
        let text = "__metadata:\n  version: 8\n  cacheKey: 10c0\n\n\"app@workspace:.\":\n  version: 0.0.0-use.local\n  resolution: \"app@workspace:.\"\n\n\"lodash@npm:^4.17.21\":\n  version: 4.17.21\n  resolution: \"lodash@npm:4.17.21\"\n  checksum: 10c0/abc\n\n\"x@git+ssh://git@github.com/o/x.git\":\n  version: 1.0.0\n  resolution: \"x@git+ssh://git@github.com/o/x.git#commit=abc\"\n\n\"left-pad@patch:left-pad@npm%3A1.3.0#~/.yarn/patches/l.patch\":\n  version: 1.3.0\n  resolution: \"left-pad@patch:left-pad@npm%3A1.3.0#~/.yarn/patches/l.patch::version=1.3.0\"\n  checksum: 10c0/def\n";
        let got = yarn(text);
        assert_eq!(got.len(), 3, "the workspace is the project itself");
        assert_eq!(
            (
                got[0].name.as_str(),
                got[0].version.as_str(),
                got[0].resolved.as_deref()
            ),
            ("lodash", "4.17.21", Some("npm:4.17.21"))
        );
        assert!(!non_registry(got[0].resolved.as_deref().unwrap()));
        assert!(non_registry(got[1].resolved.as_deref().unwrap()));
        assert_eq!(
            got[2].resolved.as_deref(),
            Some("npm:1.3.0"),
            "a patch is judged by what it patches"
        );
        assert_eq!(unsupported(Format::Yarn, text, &got), None);
    }

    #[test]
    fn reads_pnpm_v5_and_source_keyed_entries() {
        let text = "lockfileVersion: 5.4\n\npackages:\n\n  /@scope/a/1.2.0_react@18.0.0:\n    resolution: {integrity: sha512-abc}\n    dependencies:\n      name: 1.0.0\n\n  github.com/o/r/abc123:\n    resolution: {tarball: https://codeload.github.com/o/r/tar.gz/abc123}\n    name: r\n    version: 2.0.0\n";
        let got = pnpm(text);
        assert_eq!(
            (got[0].name.as_str(), got[0].version.as_str()),
            ("@scope/a", "1.2.0")
        );
        assert_eq!(
            (got[1].name.as_str(), got[1].version.as_str()),
            ("r", "2.0.0")
        );
        assert_eq!(unsupported(Format::Pnpm, text, &got), None);
        let v9 = pnpm("lockfileVersion: '9.0'\n\npackages:\n\n  '@scope/b@1.0.0(peer@2.0.0)':\n    resolution: {integrity: sha512-abc}\n");
        assert_eq!(
            (v9[0].name.as_str(), v9[0].version.as_str()),
            ("@scope/b", "1.0.0")
        );
        assert!(unsupported(Format::Pnpm, "lockfileVersion: '10.0'\n", &[]).is_some());
    }

    #[test]
    fn reads_bun_sources_from_the_spec() {
        let got = bun(r#"{"lockfileVersion": 1, "packages": {
            "app": ["app@workspace:."],
            "a": ["a@1.0.0", "", {}, "sha512-abc"],
            "x": ["x@github:attacker/x#abc123", {}, "shadcn-x-abc123"]
        }}"#)
        .unwrap();
        assert_eq!(got.len(), 2);
        let x = got.iter().find(|p| p.name == "x").unwrap();
        assert_eq!(x.resolved.as_deref(), Some("github:attacker/x#abc123"));
        assert_eq!(
            x.integrity, None,
            "an owner name starting with sha is not a hash"
        );
    }

    /// The rules that fire on one lockfile, and whether it was read in full.
    fn lint(format: Format, text: &str) -> (Vec<String>, bool) {
        let parsed = parse(format, text).unwrap();
        let mut r = Report::new("Lockfile check", "test");
        assess(&mut r, "lock", &parsed, None);
        let complete = unsupported(format, text, &parsed).is_none();
        (r.findings.into_iter().map(|f| f.rule).collect(), complete)
    }

    #[test]
    fn a_git_source_is_seen_however_the_lockfile_spells_it() {
        let git = "lockfile.non-registry".to_string();
        // Yarn v1 accepts a quoted key and a colon after a key; a field under
        // `dependencies:` is a dependency's name, not the entry's own field.
        for text in [
            "x@^1:\n  version \"1.0.0\"\n  \"resolved\" \"git+ssh://git@example.invalid/x.git#abc\"\n  integrity sha512-abc\n",
            "x@^1:\n  version \"1.0.0\"\n  resolved: \"git+ssh://git@example.invalid/x.git#abc\"\n  integrity sha512-abc\n",
            "x@^1:\n  version \"1.0.0\"\n  resolved \"git+ssh://git@example.invalid/x.git#abc\"\n  integrity sha512-abc\n  dependencies:\n    resolved \"https://registry.yarnpkg.com/resolved/-/resolved-1.0.0.tgz\"\n",
        ] {
            let (fired, complete) = lint(Format::Yarn, text);
            assert_eq!((fired, complete), (vec![git.clone()], true), "{text}");
        }
        // Yarn Berry is YAML: a quoted key is the same key.
        let berry = "__metadata:\n  version: 8\n\n\"x@npm:^1\":\n  version: 1.0.0\n  \"resolution\": \"x@git+ssh://git@example.invalid/x.git#commit=abc\"\n  checksum: 10c0/abc\n";
        assert_eq!(lint(Format::Yarn, berry), (vec![git.clone()], true));
        // Cargo.lock is TOML: spacing around `=` is free.
        let cargo = "version = 4\n\n[[package]]\nname=\"x\"\nversion=\"1.0.0\"\nsource=\"git+https://example.invalid/x.git#abc\"\n";
        assert_eq!(lint(Format::Cargo, cargo), (vec![git.clone()], true));
        // pnpm is YAML too. A block-style resolution, entries indented by four
        // and a flow mapping were read as nothing, silently.
        let block = "lockfileVersion: '9.0'\n\npackages:\n\n  x@1.0.0:\n    resolution:\n      tarball: https://example.invalid/x.tgz\n";
        let indented = "lockfileVersion: '9.0'\n\npackages:\n\n    x@1.0.0:\n        resolution: {tarball: https://example.invalid/x.tgz}\n";
        let flow = "lockfileVersion: '9.0'\npackages: {x@1.0.0: {resolution: {tarball: https://example.invalid/x.tgz}}}\n";
        for text in [block, indented, flow] {
            let (fired, complete) = lint(Format::Pnpm, text);
            assert!(fired.contains(&git) || !complete, "{text}: {fired:?}");
        }
        // A comment after a key is still that key.
        let comment = "lockfileVersion: '9.0'\n\npackages:\n\n  x@1.0.0: # pinned\n    resolution: {tarball: https://example.invalid/x.tgz}\n";
        assert_eq!(lint(Format::Pnpm, comment), (vec![git], true));
        // pnpm's own empty map is complete.
        assert_eq!(
            lint(Format::Pnpm, "lockfileVersion: '9.0'\npackages: {}\n"),
            (vec![], true)
        );
    }

    #[test]
    fn unreadable_yarn_is_incomplete() {
        let text = "pkg@^1:\n  something: else\n";
        assert!(unsupported(Format::Yarn, text, &yarn(text)).is_some());
    }
}
