//! Whether something in the inventory is on a public list of known-bad ones:
//! packages (OpenSSF malicious-packages), editor extensions (Microsoft's list of
//! what it removed, Open VSX's control file) and browser extensions (Malicious
//! Extension Sentry). The lists are downloaded whole and compared here, so no
//! name of anything on this computer is sent anywhere.
//!
//! A list knows only what someone reported: no match says nothing about the
//! rest. A name alone can also be somebody's own private package, so a match on
//! an exact version, or on a package a public registry served, counts for more.
use crate::{
    checks::{
        advisories::gather::{age, cached, DataFile, Options},
        inventory::{self, Inventory, Item, Kind},
    },
    model::{Report, Severity},
    runner::Cancel,
    store::{read_file, Store},
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub const KIND: &str = "Known-bad check";
pub const SUBJECT: &str = "Extensions, AI tools and packages on this computer";
const LIST: u64 = 32 * 1024 * 1024;

const PACKAGES: DataFile = DataFile {
    name: "malicious-packages.tsv",
    label: "OpenSSF malicious-packages",
    url: "https://codeload.github.com/ossf/malicious-packages/tar.gz/refs/heads/main",
    bytes: 200 * 1024 * 1024,
    convert: Some(index),
};
const VSCODE: DataFile = DataFile {
    name: "vsmarketplace-removed.md",
    label: "Extensions removed from the VS Code Marketplace",
    url: "https://raw.githubusercontent.com/microsoft/vsmarketplace/HEAD/RemovedPackages.md",
    bytes: 8 * 1024 * 1024,
    convert: None,
};
const OPEN_VSX: DataFile = DataFile {
    name: "open-vsx-control.json",
    label: "Open VSX extension control file",
    url: "https://raw.githubusercontent.com/open-vsx/publish-extensions/HEAD/extension-control/extensions.json",
    bytes: 8 * 1024 * 1024,
    convert: None,
};
const BROWSER: DataFile = DataFile {
    name: "malicious-browser-extensions.csv",
    label: "Malicious Extension Sentry (toborrm9, CC BY 4.0)",
    url: "https://raw.githubusercontent.com/toborrm9/malicious_extension_sentry/HEAD/malicious_extensions_detailed.csv",
    bytes: 16 * 1024 * 1024,
    convert: None,
};

/// One record about a package.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Record {
    pub id: String,
    /// Empty: every version. Otherwise versions and ranges: "2..3" is from 2 to
    /// before 3, "2..=3" includes 3, "2.." has no end. "?": the record names none.
    pub versions: Vec<String>,
    /// Published in bulk to earn tokens, not to steal.
    pub spam: bool,
}

/// The parts of the lists that name something in the inventory.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Lists {
    /// By "ecosystem name".
    pub packages: BTreeMap<String, Vec<Record>>,
    /// Editor extensions, lower case: what the Marketplace removed them as.
    pub vscode: BTreeMap<String, String>,
    pub open_vsx: Vec<String>,
    /// Browser extension: reason.
    pub browser: BTreeMap<String, String>,
}

// --- Reading the lists ----------------------------------------------------------------

/// Folders of the archive, and the registry each is about.
fn ecosystem(folder: &str) -> Option<&'static str> {
    Some(match folder {
        "npm" => inventory::NPM,
        "pypi" => inventory::PYPI,
        "crates.io" => inventory::CRATES,
        "vscode" | "vscode:open-vsx.org" => inventory::VSCODE,
        _ => return None,
    })
}

/// "ecosystem name versions id spam" for one record, separated by tabs.
fn row(eco: &str, json: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else {
        return vec![];
    };
    if v.get("withdrawn").is_some_and(|w| !w.is_null()) {
        return vec![];
    }
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let details = text("details").to_ascii_lowercase();
    let spam = details.contains("tea.xyz") || details.contains("token farming");
    let mut out = vec![];
    for a in v
        .get("affected")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
    {
        let Some(name) = a.pointer("/package/name").and_then(|n| n.as_str()) else {
            continue;
        };
        let list = |k: &str| a.get(k).and_then(|x| x.as_array()).into_iter().flatten();
        let mut versions: Vec<String> = list("versions")
            .filter_map(|x| Some(x.as_str()?.to_string()))
            .collect();
        for range in list("ranges") {
            let mut from: Option<&str> = None;
            for e in range
                .get("events")
                .and_then(|e| e.as_array())
                .into_iter()
                .flatten()
            {
                let at = |k: &str| e.get(k).and_then(|x| x.as_str());
                if let Some(v) = at("introduced") {
                    from = Some(v);
                } else if let Some((end, v)) = at("fixed")
                    .map(|v| ("..", v))
                    .or(at("last_affected").map(|v| ("..=", v)))
                {
                    if let Some(start) = from.take() {
                        versions.push(format!("{start}{end}{v}"));
                    }
                }
            }
            if let Some(start) = from {
                versions.push(format!("{start}.."));
            }
        }
        // From the first version with no end is all of them, whatever is listed.
        if versions.iter().any(|v| v == "0..") {
            versions.clear();
        } else if versions.is_empty() {
            versions.push("?".into());
        }
        let fields = [name, &versions.join(","), text("id")];
        if fields.iter().any(|f| f.contains(['\t', '\n'])) {
            continue;
        }
        let name = if eco == inventory::PYPI {
            inventory::python_name(name)
        } else {
            name.to_string()
        };
        out.push(format!(
            "{eco}\t{name}\t{}\t{}\t{}",
            fields[1],
            fields[2],
            u8::from(spam)
        ));
    }
    out
}

/// Turns the archive into one line per package, a fiftieth of its size unpacked.
fn index(archive: &Path, out: &Path) -> Result<()> {
    build(archive, out, 100_000)
}

fn build(archive: &Path, out: &Path, at_least: usize) -> Result<()> {
    // Bounds what a damaged or hostile archive can unpack to.
    let unpacked = flate2::read::GzDecoder::new(BufReader::new(File::open(archive)?)).take(8 << 30);
    let mut tar = tar::Archive::new(unpacked);
    let mut to = BufWriter::new(
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(out)?,
    );
    let mut rows = 0;
    for entry in tar.entries()? {
        let entry = entry.context("The archive ends early or is damaged")?;
        if !entry.header().entry_type().is_file() || entry.size() > 4 * 1024 * 1024 {
            continue;
        }
        let path = entry.path()?.to_string_lossy().into_owned();
        // REPOSITORY/osv/malicious/npm/NAME/MAL-….json
        let mut parts = path.split('/').skip(1);
        if (parts.next(), parts.next()) != (Some("osv"), Some("malicious"))
            || !path.ends_with(".json")
        {
            continue;
        }
        let Some(eco) = parts.next().and_then(ecosystem) else {
            continue;
        };
        let mut json = vec![];
        entry.take(4 * 1024 * 1024).read_to_end(&mut json)?;
        for line in row(eco, &json) {
            writeln!(to, "{line}")?;
            rows += 1;
        }
    }
    to.flush()?;
    // The real list had 243,000 in December 2026 and only grows.
    if rows < at_least {
        bail!("It names only {rows} packages, far fewer than it should, so it was not used");
    }
    Ok(())
}

/// The rows of the index about packages in `wanted` ("ecosystem name").
fn packages(
    index: impl BufRead,
    wanted: &HashSet<String>,
) -> Result<BTreeMap<String, Vec<Record>>> {
    let mut out: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    for line in index.lines() {
        let line = line?;
        let f: Vec<&str> = line.split('\t').collect();
        let [eco, name, versions, id, spam] = f[..] else {
            continue;
        };
        let key = format!("{eco} {}", name.to_lowercase());
        if wanted.contains(&key) {
            out.entry(key).or_default().push(Record {
                id: id.into(),
                versions: versions
                    .split(',')
                    .filter(|v| !v.is_empty())
                    .map(String::from)
                    .collect(),
                spam: spam == "1",
            });
        }
    }
    Ok(out)
}

/// `| publisher.name | 12/20/2026 | Malware |`
pub fn parse_removed(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l
                .trim()
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .collect();
            let [id, date, reason] = f[..] else {
                return None;
            };
            (id.contains('.') && !id.contains(' ') && date.contains('/'))
                .then(|| (id.to_lowercase(), reason.to_string()))
        })
        .collect()
}

pub fn parse_open_vsx(text: &str) -> Vec<String> {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| {
            Some(
                v.get("malicious")?
                    .as_array()?
                    .iter()
                    .filter_map(|x| Some(x.as_str()?.to_lowercase()))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// `id,name,reason,…`; a name in quotes can hold commas, line breaks and "".
pub fn parse_browser(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut fields = vec![String::new()];
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                fields.last_mut().expect("never empty").push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(String::new()),
            '\n' if !quoted => {
                if fields.len() > 2 && !fields[0].contains(char::is_whitespace) {
                    out.insert(fields[0].clone(), fields[2].trim().to_string());
                }
                fields = vec![String::new()];
            }
            c => fields.last_mut().expect("never empty").push(c),
        }
    }
    out
}

// --- Comparing ----------------------------------------------------------------------------

fn places(i: &Item) -> String {
    let mut out = i.places.join("\n");
    if i.found_in > i.places.len() {
        out.push_str(&format!(
            "\nand {} more places",
            i.found_in - i.places.len()
        ));
    }
    out
}

fn named(i: &Item) -> String {
    let mut out = i.name.clone();
    if !i.version.is_empty() {
        out.push_str(&format!(" {}", i.version));
    }
    if i.kind == Kind::BrowserExtension && !i.about.is_empty() {
        out = format!("{} ({out})", i.about);
    }
    out
}

/// The numbers of "1.2.10", and whether it is a release rather than "1.2.10-rc.1".
fn numbers(v: &str) -> Option<([u64; 3], bool)> {
    let v = v.trim_start_matches('v').split('+').next()?;
    let (core, release) = match v.split_once('-') {
        Some((core, _)) => (core, false),
        None => (v, true),
    };
    let mut out = [0; 3];
    for (n, part) in core.split('.').enumerate() {
        *out.get_mut(n)? = part.parse().ok()?;
    }
    Some((out, release))
}

/// Whether one entry of a record covers a version; None when that is not known.
fn covers(entry: &str, version: &str) -> Option<bool> {
    if entry == "?" || version.is_empty() {
        return None;
    }
    let Some((from, to)) = entry.split_once("..") else {
        return Some(entry == version);
    };
    let v = numbers(version)?;
    // Two pre-releases of one version are not put in order here.
    let order = |other: &str| {
        let o = numbers(other)?;
        (o != v || v.1 || other == version).then(|| v.cmp(&o))
    };
    let after = from == "0" || order(from)?.is_ge();
    let before = match (to.strip_prefix('='), to) {
        (Some(last), _) => order(last)?.is_le(),
        (None, "") => true,
        (None, fixed) => order(fixed)?.is_lt(),
    };
    Some(after && before)
}

/// How a record is about a package.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Match {
    /// It covers the version.
    Version,
    /// It covers every version there is.
    Every,
    /// The version is not known, on either side: worth a look and no more.
    Unknown,
}

/// The record that says most about this version, if one covers it.
pub fn matching<'a>(records: &'a [Record], version: &str) -> Option<(&'a Record, Match)> {
    let covered = |x: &Record| {
        let known: Vec<_> = x.versions.iter().map(|v| covers(v, version)).collect();
        if known.contains(&Some(true)) {
            Some(true)
        } else if known.contains(&None) {
            None
        } else {
            Some(false)
        }
    };
    let any = |x: &&Record| x.versions.is_empty();
    let exact = |x: &&Record| covered(x) == Some(true);
    let open = |x: &&Record| covered(x).is_none();
    records
        .iter()
        .find(exact)
        .map(|x| (x, Match::Version))
        .or_else(|| records.iter().find(any).map(|x| (x, Match::Every)))
        .or_else(|| records.iter().find(open).map(|x| (x, Match::Unknown)))
}

/// The records about the packages in `items`, from the list last downloaded,
/// and its age in seconds. None when there is none.
pub fn kept(store: &Store, items: &[Item]) -> Option<(BTreeMap<String, Vec<Record>>, u64)> {
    let path = store.path(&format!("advisories/{}", PACKAGES.name)).ok()?;
    let file = File::open(path).ok()?;
    let age = age(store, &PACKAGES).unwrap_or(0);
    if items.is_empty() {
        return Some((BTreeMap::new(), age));
    }
    let wanted = items.iter().filter_map(list_key).collect();
    Some((packages(BufReader::new(file), &wanted).ok()?, age))
}

/// Downloads the list of packages again when it is a day old.
pub fn refresh(store: &Store, stop: &Cancel) -> Result<Report> {
    let mut r = Report::new(KIND, "The list of malicious packages");
    if cached(store, &mut r, &PACKAGES, Options::default(), stop).is_none() {
        let why = r.coverage.skipped.first().map(|s| s.detail.clone());
        bail!(
            "The list could not be downloaded: {}",
            why.unwrap_or_default()
        );
    }
    Ok(r)
}

/// "ecosystem name", as the list is looked up.
pub fn list_key(i: &Item) -> Option<String> {
    Some(format!("{} {}", i.ecosystem?, i.name.to_lowercase()))
}

fn package(r: &mut Report, i: &Item, records: &[Record]) {
    let Some((record, how)) = matching(records, &i.version) else {
        return;
    };
    let served = matches!(
        i.kind,
        Kind::ProjectPackage | Kind::McpServer | Kind::AiSkill
    );
    let severity = match (record.spam, how) {
        (false, Match::Version) => Severity::High,
        (false, Match::Every) if served => Severity::High,
        _ => Severity::Review,
    };
    let why = match (record.spam, how) {
        (true, _) => "The record describes it as published in bulk to earn tokens, not to steal.",
        (_, Match::Version) => "The record covers this version.",
        (_, Match::Every) if served => "The record covers every version.",
        (_, Match::Every) => "The record covers every version of the public package with this name. If yours is a private package with the same name, it is not the one meant.",
        _ => "The record covers some versions, and Bigman could not tell whether yours is one.",
    };
    r.add(
        "package.known-malicious",
        severity,
        &format!("{} is on a public list of malicious packages", named(i)),
        format!(
            "{} ({}), record {}: https://osv.dev/vulnerability/{}\n{why}\n{}:\n{}",
            named(i),
            i.ecosystem.unwrap_or_default(),
            record.id,
            record.id,
            i.kind.label(),
            places(i)
        ),
        if i.kind == Kind::ProjectPackage {
            "A lockfile names it; it ran only if the project was installed. Do not install the project. If you did, treat every key and token your account could read as copied: replace them from another computer, then remove the package."
        } else {
            "Treat every key and token your account could read as copied: replace them from another computer, then remove the package. Removing it does not undo what it already ran."
        },
    );
}

fn extension(r: &mut Report, i: &Item, severity: Severity, list: &str, reason: &str) {
    r.add(
        "extension.known-malicious",
        severity,
        &format!("{} is on a public list of bad extensions", named(i)),
        format!("{list}: {reason}\n{}:\n{}", i.kind.label(), places(i)),
        "Remove it in the editor or browser. A store that takes an extension down does not always remove it from your computer. If it could read your files or pages, replace the passwords and tokens you used there.",
    );
}

/// Adds a finding for each item that is on a list. Pure.
pub fn assess(r: &mut Report, items: &[Item], lists: &Lists) {
    for i in items {
        let id = i.name.to_lowercase();
        match (i.kind, i.ecosystem) {
            (Kind::BrowserExtension, _) => {
                let severity = match lists.browser.get(&i.name).map(String::as_str) {
                    Some("Malware" | "Spyware") => Severity::High,
                    Some(
                        "Adware"
                        | "Search Hijacking"
                        | "Bundling Unwanted Software"
                        | "Potentially Unwanted Software",
                    ) => Severity::Review,
                    _ => continue,
                };
                extension(
                    r,
                    i,
                    severity,
                    "Malicious Extension Sentry",
                    &lists.browser[&i.name],
                );
            }
            (_, Some(eco)) => {
                if let Some(records) = lists.packages.get(&format!("{eco} {id}")) {
                    package(r, i, records);
                } else if i.kind == Kind::EditorExtension {
                    let severity = match lists.vscode.get(&id).map(String::as_str) {
                        Some("Malware") => Some(Severity::High),
                        Some("Impersonation" | "Untrustworthy") => Some(Severity::Review),
                        _ => None,
                    };
                    if let Some(severity) = severity {
                        extension(
                            r,
                            i,
                            severity,
                            "Removed from the VS Code Marketplace as",
                            &lists.vscode[&id],
                        );
                    } else if lists.open_vsx.contains(&id) {
                        // The same ID can be an honest one in the other store.
                        extension(r, i, Severity::Review, "Open VSX", "listed as malicious there. If you installed it from the VS Code Marketplace, it can be another publisher's extension with the same ID.");
                    }
                }
            }
            _ => {}
        }
    }
}

/// Compares the inventory with the lists, downloading those older than a day.
pub fn check(store: &Store, all: &Inventory, opts: Options, stop: &Cancel) -> Result<Report> {
    let mut r = Report::new(KIND, SUBJECT);
    let mut lists = Lists::default();
    let read = |file: &DataFile, r: &mut Report| {
        cached(store, r, file, opts, stop)
            .and_then(|p| Some(String::from_utf8_lossy(&read_file(&p, LIST).ok()?).into_owned()))
    };
    if let Some(t) = read(&VSCODE, &mut r) {
        lists.vscode = parse_removed(&t);
    }
    if let Some(t) = read(&OPEN_VSX, &mut r) {
        lists.open_vsx = parse_open_vsx(&t);
    }
    if let Some(t) = read(&BROWSER, &mut r) {
        lists.browser = parse_browser(&t);
    }
    if let Some(p) = cached(store, &mut r, &PACKAGES, opts, stop) {
        let wanted: HashSet<String> = all.items.iter().filter_map(list_key).collect();
        lists.packages = packages(BufReader::new(File::open(p)?), &wanted)?;
    }
    // A list that changed its form reads as empty, which is not "nothing found".
    for (empty, file) in [
        (lists.vscode.is_empty(), &VSCODE),
        (lists.open_vsx.is_empty(), &OPEN_VSX),
        (lists.browser.is_empty(), &BROWSER),
    ] {
        if empty
            && !r
                .coverage
                .skipped
                .iter()
                .any(|s| s.what.starts_with(file.label))
        {
            r.coverage.skip(
                file.label,
                crate::model::SkipReason::Failed,
                "Nothing in it could be read; its form may have changed.",
            );
        }
    }
    assess(&mut r, &all.items, &lists);
    let mut kinds: HashMap<Kind, usize> = HashMap::new();
    for i in &all.items {
        *kinds.entry(i.kind).or_default() += 1;
    }
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort();
    for (kind, n) in kinds {
        r.coverage.checked(format!("{}: {n}", kind.label()));
    }
    r.coverage.skipped.extend(all.not_read.iter().cloned());
    r.coverage.push("The lists were compared on this computer; no name from it was sent. They hold what someone reported, so an item that is on none of them is not shown to be harmless. The browser list covers the Chrome and Edge stores, not Firefox. AI skills and MCP servers are compared only when they are npm or PyPI packages.".into());
    store.save(&r)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_become_rows() {
        let one = |json: &str| row("npm", json.as_bytes());
        // As the archive has the September 2025 chalk release.
        assert_eq!(
            one(
                r#"{"id":"MAL-2025-46969","summary":"Malicious code in chalk (npm)","details":"compromised","affected":[{"package":{"ecosystem":"npm","name":"chalk"},"versions":["5.6.1"]}]}"#
            ),
            ["npm\tchalk\t5.6.1\tMAL-2025-46969\t0"]
        );
        let all = r#"{"id":"MAL-1","details":"Token farming, tea.xyz","affected":[{"package":{"name":"X"},"ranges":[{"type":"SEMVER","events":[{"introduced":"0"}]}],"versions":["1"]}]}"#;
        assert_eq!(one(all), ["npm\tX\t\tMAL-1\t1"]);
        let some = r#"{"id":"MAL-2","affected":[{"package":{"name":"y"},"ranges":[{"events":[{"introduced":"0"},{"fixed":"2"}]}]}]}"#;
        assert_eq!(one(some), ["npm\ty\t0..2\tMAL-2\t0"]);
        let last = r#"{"id":"MAL-4","affected":[{"package":{"name":"y"},"versions":["9"],"ranges":[{"events":[{"introduced":"1.0.0"},{"last_affected":"1.2.0"},{"introduced":"3.0.0"}]}]}]}"#;
        assert_eq!(one(last), ["npm\ty\t9,1.0.0..=1.2.0,3.0.0..\tMAL-4\t0"]);
        assert_eq!(
            one(r#"{"id":"MAL-5","affected":[{"package":{"name":"y"}}]}"#),
            ["npm\ty\t?\tMAL-5\t0"]
        );
        assert!(one(r#"{"id":"MAL-3","withdrawn":"2026-01-01T00:00:00Z","affected":[{"package":{"name":"z"}}]}"#).is_empty());
        assert!(one("{").is_empty());
    }

    #[test]
    fn the_archive_is_indexed_and_a_short_one_refused() {
        let d = tempfile::tempdir().unwrap();
        let archive = d.path().join("a.tgz");
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            File::create(&archive).unwrap(),
            flate2::Compression::fast(),
        ));
        for (path, json) in [
            (
                "main/osv/malicious/npm/chalk/MAL-1.json",
                r#"{"id":"MAL-1","affected":[{"package":{"name":"chalk"},"versions":["5.6.1"]}]}"#,
            ),
            (
                "main/osv/malicious/pypi/Some.Tool/MAL-2.json",
                r#"{"id":"MAL-2","affected":[{"package":{"name":"Some.Tool"},"ranges":[{"events":[{"introduced":"0"}]}]}]}"#,
            ),
            (
                "main/osv/withdrawn/npm/left/MAL-3.json",
                r#"{"id":"MAL-3","affected":[{"package":{"name":"left"}}]}"#,
            ),
            (
                "main/osv/malicious/rubygems/x/MAL-4.json",
                r#"{"id":"MAL-4","affected":[{"package":{"name":"x"}}]}"#,
            ),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(json.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, path, json.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        let out = d.path().join("out.tsv");
        build(&archive, &out, 1).unwrap();
        let wanted = ["npm chalk", "PyPI some-tool", "npm left"]
            .map(String::from)
            .into();
        let found = packages(BufReader::new(File::open(&out).unwrap()), &wanted).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["PyPI some-tool", "npm chalk"]
        );
        assert_eq!(std::fs::read_to_string(&out).unwrap().lines().count(), 2);
        assert!(index(&archive, &out).is_err());
        std::fs::write(&archive, "not an archive").unwrap();
        assert!(build(&archive, &out, 0).is_err());
    }

    #[test]
    fn the_extension_lists_are_read_as_published() {
        let removed = parse_removed("# History\n\n| Extension Identifier | Removal Date | Type |\n|---|---|---|\n| Bad.Theme | 12/20/2026 | Malware |\n|x.y|1/2/2026|Spam|\n");
        assert_eq!(removed.len(), 2);
        assert_eq!(removed["bad.theme"], "Malware");
        assert_eq!(
            parse_open_vsx(r#"{"malicious":["Adaex.vscode-agents-explorer"],"deprecated":{}}"#),
            ["adaex.vscode-agents-explorer"]
        );
        let browser = parse_browser("\u{feff}extension_id,name,reason,source\nabcd,\"One, \"\"two\"\"\nthree\",Malware,x\nefgh,Plain,Policy Violation,\n");
        assert_eq!(browser["abcd"], "Malware");
        assert_eq!(browser["efgh"], "Policy Violation");
        assert!(parse_open_vsx("<html>").is_empty());
    }

    #[test]
    fn a_range_covers_only_the_versions_in_it() {
        // The fsevents record of 2023: 1.0.0 to before 1.2.11.
        let range = "1.0.0..1.2.11";
        for (version, want) in [
            ("1.0.0", Some(true)),
            ("1.2.9", Some(true)),
            ("1.2.10", Some(true)),
            ("1.2.11-rc.1", Some(true)),
            ("1.2.11", Some(false)),
            ("2.3.3", Some(false)),
            ("0.9.9", Some(false)),
            ("", None),
            ("latest", None),
        ] {
            assert_eq!(covers(range, version), want, "{version}");
        }
        assert_eq!(covers("0..=2.0.0", "2.0.0"), Some(true));
        assert_eq!(covers("3.0.0..", "4.1.0"), Some(true));
        assert_eq!(covers("1.0.0-b..2.0.0", "1.0.0-a"), None);
        assert_eq!(covers("5.6.1", "5.6.1"), Some(true));
        assert_eq!(covers("?", "1.0.0"), None);
    }

    fn item(kind: Kind, eco: Option<&'static str>, name: &str, version: &str) -> Item {
        Item {
            kind,
            ecosystem: eco,
            name: name.into(),
            version: version.into(),
            about: String::new(),
            places: vec!["/home/sam/x".into()],
            found_in: 1,
        }
    }

    #[test]
    fn an_exact_version_counts_for_more_than_a_name() {
        let record = |versions: &[&str], spam| {
            vec![Record {
                id: "MAL-1".into(),
                versions: versions.iter().map(|v| v.to_string()).collect(),
                spam,
            }]
        };
        let lists = Lists {
            packages: [
                ("npm chalk".to_string(), record(&["5.6.1"], false)),
                ("npm all-bad".into(), record(&[], false)),
                ("npm teaish".into(), record(&[], true)),
                ("npm ranged".into(), record(&["?"], false)),
            ]
            .into(),
            ..Default::default()
        };
        let rate = |kind, name: &str, version: &str| {
            let mut r = Report::new("", "");
            assess(
                &mut r,
                &[item(kind, Some(inventory::NPM), name, version)],
                &lists,
            );
            r.findings.first().map(|f| f.severity)
        };
        use Kind::*;
        assert_eq!(rate(ProjectPackage, "chalk", "5.6.1"), Some(Severity::High));
        assert_eq!(rate(ProjectPackage, "chalk", "5.6.2"), None);
        assert_eq!(rate(McpServer, "chalk", ""), Some(Severity::Review));
        assert_eq!(rate(ProjectPackage, "all-bad", "1"), Some(Severity::High));
        assert_eq!(
            rate(InstalledPackage, "all-bad", "1"),
            Some(Severity::Review)
        );
        assert_eq!(rate(ProjectPackage, "teaish", "1"), Some(Severity::Review));
        assert_eq!(rate(ProjectPackage, "ranged", "1"), Some(Severity::Review));
        assert_eq!(rate(ProjectPackage, "fine", "1"), None);
    }
}
