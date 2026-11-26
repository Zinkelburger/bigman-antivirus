//! `repo-check URL`: read a hosted repository before cloning it. Fake job
//! interviews send a repository to clone and run; the advice is to read it first,
//! and this does that reading for you. Git fetches the latest commit into a bare
//! repository, which has no working tree, so nothing is checked out, no hook or
//! filter runs, and no editor opens it. The files the repo-check rules read are
//! taken straight from git's object store.
use crate::{
    checks::{archive, packages, repo, source},
    limits::{self, Budget},
    model::{Report, SkipReason},
    runner::{self, Cancel},
    store::{Store, MAX_INPUT},
};
use anyhow::{bail, Context, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
    process::Command,
};

/// Code hosts whose repository URLs are read this way. Other HTTPS URLs are
/// installers or downloads, and go to the installer inspection.
const HOSTS: [&str; 4] = ["github.com", "gitlab.com", "codeberg.org", "bitbucket.org"];
/// Blobs larger than this are not downloaded at all: no rule reads a file that big.
const BLOB_LIMIT: &str = "blob:limit=2m";
/// Bytes of file content read from the object store, in total: as for a
/// cloned folder, 64 MiB of source and 64 MiB of configuration.
const MAX_READ: u64 = 128 * 1024 * 1024;
/// The commit's file list (`ls-tree`) is read up to this size.
const MAX_TREE: u64 = 64 * 1024 * 1024;
/// Files added by following links, in total.
const MAX_EXPANDED: usize = 20_000;
/// Environment variables passed to git. Everything else, including your proxies,
/// credentials and any GIT_* settings, is left out.
const KEEP_ENV: [&str; 4] = ["PATH", "HOME", "SSL_CERT_FILE", "SSL_CERT_DIR"];

/// The repository's clone URL, if `target` is a repository page on a known host:
/// `https://github.com/OWNER/REPO`, optionally ending in `.git` or `/`. GitLab
/// allows groups within groups.
pub fn repo_url(target: &str) -> Option<String> {
    let rest = target.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    if !HOSTS.contains(&host) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let parts: Vec<&str> = path.split('/').collect();
    let ok_part = |p: &&str| {
        !p.is_empty()
            && !p.starts_with(['.', '-'])
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let shape = if host == "gitlab.com" {
        parts.len() >= 2
    } else {
        parts.len() == 2
    };
    (shape && parts.iter().all(ok_part)).then(|| format!("https://{host}/{}.git", parts.join("/")))
}

/// git with only HTTPS allowed, no hooks, no credential helpers, no prompts and no
/// user or system configuration, run against `bare` when given.
fn git(bare: Option<&Path>) -> Command {
    let mut c = Command::new("git");
    c.env_clear();
    for key in KEEP_ENV {
        if let Some(v) = std::env::var_os(key) {
            c.env(key, v);
        }
    }
    c.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        // A blob left out by the size filter stays out; reading it must not fetch it.
        .env("GIT_NO_LAZY_FETCH", "1")
        .args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "credential.helper=",
        ]);
    if let Some(dir) = bare {
        c.arg("--git-dir").arg(dir);
    }
    c
}

/// One entry of the commit's tree.
struct Blob {
    mode: String,
    oid: String,
    path: PathBuf,
}

/// `ls-tree -z` records: `mode kind oid<TAB>path`. A path is any bytes but
/// NUL, not necessarily UTF-8, and is kept as git stores it.
fn tree(raw: &[u8]) -> Vec<Blob> {
    use std::os::unix::ffi::OsStrExt;
    raw.split(|b| *b == 0)
        .filter_map(|rec| {
            let tab = rec.iter().position(|b| *b == b'\t')?;
            let meta = std::str::from_utf8(&rec[..tab]).ok()?;
            let path = std::ffi::OsStr::from_bytes(&rec[tab + 1..]);
            let mut m = meta.split(' ');
            let (mode, kind, oid) = (m.next()?, m.next()?, m.next()?);
            (kind == "blob").then(|| Blob {
                mode: mode.into(),
                oid: oid.into(),
                path: PathBuf::from(path),
            })
        })
        .collect()
}

/// The contents `git cat-file --batch` printed for each requested object.
fn batch(raw: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut rest = raw;
    while let Some(nl) = rest.iter().position(|b| *b == b'\n') {
        let header = String::from_utf8_lossy(&rest[..nl]).into_owned();
        rest = &rest[nl + 1..];
        let mut h = header.split(' ');
        let (Some(oid), Some(kind), Some(size)) = (h.next(), h.next(), h.next()) else {
            // "<oid> missing": left out by the size filter.
            continue;
        };
        let Ok(size) = size.parse::<usize>() else {
            continue;
        };
        if rest.len() < size || kind != "blob" {
            break;
        }
        out.insert(oid.to_string(), rest[..size].to_vec());
        rest = rest.get(size + 1..).unwrap_or_default();
    }
    out
}

/// Object contents by id, and the ids left out for size.
type Objects = (BTreeMap<String, Vec<u8>>, BTreeSet<String>);

/// Reads the named objects in one git process: each only if it is a blob no
/// larger than its limit, and all of them within `total` bytes. Sizes are
/// asked for first (`--batch-check`), so git never writes more than was chosen,
/// and its output is read no further than that. Returns the contents and the
/// objects left out for size.
fn read_objects(
    bare: &Path,
    scratch: &Path,
    wanted: &[(&str, u64)],
    total: u64,
    stop: &Cancel,
) -> Result<Objects> {
    if wanted.is_empty() {
        return Ok((BTreeMap::new(), BTreeSet::new()));
    }
    let names = || {
        let mut list = vec![];
        for (oid, _) in wanted {
            list.extend_from_slice(oid.as_bytes());
            list.push(b'\n');
        }
        list
    };
    let sizes = scratch.join("sizes");
    let o = runner::run_to_file(
        git(Some(bare)).args(["cat-file", "--batch-check"]),
        &names(),
        fs::File::create(&sizes)?,
        120,
        stop,
    )?;
    if !o.ok() {
        bail!(
            "git could not read the repository's files: {}",
            o.stderr.trim()
        );
    }
    // One short line per object asked for.
    let listed = limits::read_to_limit(
        fs::File::open(&sizes)?,
        wanted.len() as u64 * 128 + 4096,
        "object list",
    )?;
    let mut size_of = BTreeMap::new();
    for line in String::from_utf8_lossy(&listed).lines() {
        let mut f = line.split(' ');
        if let (Some(oid), Some("blob"), Some(size)) = (f.next(), f.next(), f.next()) {
            if let Ok(size) = size.parse::<u64>() {
                size_of.insert(oid.to_string(), size);
            }
        }
    }
    let mut budget = Budget::new(total);
    let mut chosen = vec![];
    let mut over = BTreeSet::new();
    for (oid, max) in wanted {
        match size_of.get(*oid) {
            Some(size) if size <= max && budget.take(*size) => chosen.push(*oid),
            Some(_) => {
                over.insert(oid.to_string());
            }
            // Missing: left out by the clone's size filter.
            None => {}
        }
    }
    if chosen.is_empty() {
        return Ok((BTreeMap::new(), over));
    }
    let out = scratch.join("objects");
    let o = runner::run_to_file(
        git(Some(bare)).args(["cat-file", "--batch"]),
        format!("{}\n", chosen.join("\n")).as_bytes(),
        fs::File::create(&out)?,
        120,
        stop,
    )?;
    if !o.ok() {
        bail!(
            "git could not read the repository's files: {}",
            o.stderr.trim()
        );
    }
    let raw = limits::read_to_limit(
        fs::File::open(&out)?,
        budget.spent() + chosen.len() as u64 * 128 + 4096,
        "repository's file contents",
    )?;
    Ok((batch(&raw), over))
}

/// A link's target, as a path inside the repository, if it stays inside.
fn resolve(link: &Path, target: &[u8]) -> Option<PathBuf> {
    let target = Path::new(std::str::from_utf8(target).ok()?);
    if target.is_absolute() {
        return None;
    }
    let mut out = link.parent().unwrap_or(Path::new("")).to_path_buf();
    for c in target.components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

/// What following the repository's links added, and what it left out.
#[derive(Default)]
struct Followed {
    /// Links that point outside the repository.
    outside: Vec<String>,
    /// Links to the folder they are in or one above it, which would list that
    /// folder inside itself.
    loops: Vec<String>,
    /// Files past `MAX_EXPANDED` that links would have added.
    dropped: usize,
}

/// The repository's files, plus each link inside it followed one level: a
/// link to a file is that file again, a link to a folder every file under it,
/// up to `MAX_EXPANDED` added files in all. Files are looked up in path order,
/// so each link costs the files it adds, not a pass over the whole tree.
fn expand<'a>(
    entries: &'a [Blob],
    links: &[&Blob],
    link_targets: &BTreeMap<String, Vec<u8>>,
) -> (Vec<(PathBuf, &'a str)>, Followed) {
    let by_path: BTreeMap<&Path, &str> = entries
        .iter()
        .filter(|e| e.mode.starts_with("100"))
        .map(|e| (e.path.as_path(), e.oid.as_str()))
        .collect();
    let mut files: Vec<(PathBuf, &str)> =
        by_path.iter().map(|(p, o)| (p.to_path_buf(), *o)).collect();
    let mut followed = Followed::default();
    let mut added = 0;
    for link in links {
        let Some(to) = link_targets
            .get(&link.oid)
            .and_then(|t| resolve(&link.path, t))
        else {
            followed.outside.push(link.path.display().to_string());
            continue;
        };
        if link.path.starts_with(&to) {
            followed.loops.push(link.path.display().to_string());
            continue;
        }
        for (path, oid) in by_path
            .range::<Path, _>((
                std::ops::Bound::Included(to.as_path()),
                std::ops::Bound::Unbounded,
            ))
            .take_while(|(p, _)| p.starts_with(&to))
        {
            if added >= MAX_EXPANDED {
                followed.dropped += 1;
                continue;
            }
            added += 1;
            let rest = path.strip_prefix(&to).unwrap_or(path);
            files.push((
                if rest.as_os_str().is_empty() {
                    link.path.clone()
                } else {
                    link.path.join(rest)
                },
                oid,
            ));
        }
    }
    (files, followed)
}

/// How a file is read: in full (configuration, manifests, source) or only its head.
fn want(path: &Path) -> Option<source::Want> {
    let p = path.to_string_lossy();
    if p.split('/')
        .any(|c| repo::SKIP.contains(&c) || c == "site-packages")
        || path.components().count() > 9
    {
        return None;
    }
    if repo::interesting(path) || path.file_name().is_some_and(|n| n == "package.json") {
        return Some(source::Want::Text);
    }
    source::wanted(path)
}

/// Fetches the latest commit of a hosted repository without checking it out, and
/// runs the project rules on its files.
pub fn check(store: &Store, target: &str, stop: &Cancel) -> Result<Report> {
    let url = repo_url(target)
        .context("Give the repository's page address, such as https://github.com/OWNER/REPO")?;
    if !runner::available("git") {
        bail!("git is not installed; it is needed to read a repository before cloning it");
    }
    let scratch = tempfile::tempdir_in(&store.root)?;
    let bare = scratch.path().join("bare.git");
    let o = runner::run(
        git(None)
            .args([
                "clone",
                "--bare",
                "--depth=1",
                "--single-branch",
                "--no-tags",
                "--quiet",
            ])
            .arg(format!("--filter={BLOB_LIMIT}"))
            .arg("--")
            .arg(&url)
            .arg(&bare),
        180,
        stop,
    )?;
    if o.interrupted {
        bail!("Reading the repository was stopped or took longer than 3 minutes");
    }
    if !o.ok() {
        bail!(
            "git could not fetch {url}. It may be private, renamed or deleted; Bigman does not use your credentials. {}",
            o.stderr.trim()
        );
    }
    let commit = runner::run(git(Some(&bare)).args(["rev-parse", "HEAD"]), 30, stop)?
        .stdout
        .trim()
        .to_string();
    let listing = scratch.path().join("tree");
    let o = runner::run_to_file(
        git(Some(&bare)).args(["ls-tree", "-r", "-z", "--full-tree", "HEAD"]),
        &[],
        fs::File::create(&listing)?,
        60,
        stop,
    )?;
    if !o.ok() {
        bail!("git could not list the repository: {}", o.stderr.trim());
    }
    let mut raw = vec![];
    fs::File::open(&listing)?
        .take(MAX_TREE + 1)
        .read_to_end(&mut raw)?;
    let tree_cut = raw.len() as u64 > MAX_TREE;
    if tree_cut {
        // Keep whole records only.
        let end = raw[..MAX_TREE as usize]
            .iter()
            .rposition(|b| *b == 0)
            .map_or(0, |i| i + 1);
        raw.truncate(end);
    }
    let entries = tree(&raw);
    drop(raw);

    let mut r = Report::new("Project inspection", target);
    r.coverage.push(format!(
        "Read before cloning: git fetched the latest commit of the default branch into a bare repository, so nothing was checked out and nothing in the project ran. The owner can push different code at any time, so clone this exact commit ({commit}) if you go ahead, and still not on a computer that holds keys, wallets or work access."
    ));
    r.coverage.push("Reads the project's files as data: IDE tasks, devcontainers, git attributes, AI-tool settings, MCP servers, instruction files, CI workflows, package scripts, and its own source for code that runs fetched or decoded text on start. Lockfiles and Python and Rust build files are read only in a cloned folder.".into());

    if tree_cut {
        r.coverage.skip(
            "Later files in the repository",
            SkipReason::LimitReached,
            format!(
                "The commit's file list was read up to {}.",
                limits::size(MAX_TREE)
            ),
        );
    }
    // Links inside the repository are followed one level, the way an editor would.
    let links: Vec<&Blob> = entries.iter().filter(|e| e.mode == "120000").collect();
    let (link_targets, _) = read_objects(
        &bare,
        scratch.path(),
        &links
            .iter()
            .map(|l| (l.oid.as_str(), 4096))
            .collect::<Vec<_>>(),
        MAX_READ,
        stop,
    )?;
    let (mut files, followed) = expand(&entries, &links, &link_targets);
    let shown = |paths: &[String]| {
        let mut g = archive::Group::default();
        paths.iter().for_each(|p| g.push(p.clone()));
        g.evidence().replace('\n', ", ")
    };
    if !followed.outside.is_empty() {
        r.coverage.skip(
            format!("{} links", followed.outside.len()),
            SkipReason::NotApplicable,
            format!(
                "Point outside the repository; not followed: {}",
                shown(&followed.outside)
            ),
        );
    }
    if !followed.loops.is_empty() {
        r.coverage.skip(
            format!("{} links", followed.loops.len()),
            SkipReason::NotApplicable,
            format!(
                "Point at their own folder or one above it; not followed: {}",
                shown(&followed.loops)
            ),
        );
    }
    if followed.dropped > 0 {
        r.coverage.skip(
            format!("{} files reached through links", followed.dropped),
            SkipReason::LimitReached,
            format!("Links were followed to the first {MAX_EXPANDED} files."),
        );
    }

    // Configuration at the root first, so no number of other files can push it out.
    files.sort_by_key(|(p, _)| (!repo::interesting(p), p.clone()));
    let mut wanted: Vec<(PathBuf, &str, source::Want)> = vec![];
    let (mut sources, mut skipped) = (0, 0);
    for (path, oid) in files {
        let Some(w) = want(&path) else { continue };
        let config = repo::interesting(&path) || path.ends_with("package.json");
        if !config {
            if sources >= repo::MAX_SOURCE_FILES {
                skipped += 1;
                continue;
            }
            sources += 1;
        }
        wanted.push((path, oid, w));
    }
    // Each object once, with the largest size any of its paths may be read at.
    let mut limit_of: BTreeMap<&str, u64> = BTreeMap::new();
    for (path, oid, w) in &wanted {
        let limit = match w {
            source::Want::Text if !repo::interesting(path) && !path.ends_with("package.json") => {
                repo::MAX_SOURCE_FILE
            }
            _ => MAX_INPUT,
        };
        let e = limit_of.entry(oid).or_default();
        *e = (*e).max(limit);
    }
    let oids: Vec<(&str, u64)> = limit_of.into_iter().collect();
    let (blobs, too_large) = read_objects(&bare, scratch.path(), &oids, MAX_READ, stop)?;

    let (mut read, mut missing, mut over) = (0u64, 0, 0);
    let mut project = vec![];
    let mut manifests = 0;
    for (path, oid, w) in wanted {
        let Some(bytes) = blobs.get(oid) else {
            if too_large.contains(oid) {
                over += 1;
            } else {
                missing += 1;
            }
            continue;
        };
        let keep = match w {
            source::Want::Head => &bytes[..bytes.len().min(source::ASSET_HEAD as usize)],
            source::Want::Text
                if bytes.len() as u64 > MAX_INPUT
                    || (!repo::interesting(&path)
                        && bytes.len() as u64 > repo::MAX_SOURCE_FILE) =>
            {
                over += 1;
                continue;
            }
            source::Want::Text => bytes.as_slice(),
        };
        read += keep.len() as u64;
        if read > MAX_READ {
            over += 1;
            continue;
        }
        if path.file_name().is_some_and(|n| n == "package.json") {
            manifests += 1;
            if let Err(e) = packages::manifest(&mut r, &path, keep) {
                r.errors.push(format!("{e:#}"));
            }
        }
        project.push(repo::File {
            path,
            text: String::from_utf8_lossy(keep).into_owned(),
        });
    }
    if missing + over + skipped > 0 {
        r.coverage.skip(
            format!("{} files", missing + over + skipped),
            SkipReason::LimitReached,
            format!("Files over 2 MiB are not downloaded, source files past the first 5,000 are not read, and files past {} in all are not read", limits::size(MAX_READ)),
        );
    }
    r.coverage.checked(format!("Commit {commit}"));
    r.coverage.checked(format!(
        "{} files from {} in the repository",
        project.len(),
        entries.len()
    ));
    if manifests > 0 {
        r.coverage.checked(format!("{manifests} package manifests"));
    }
    repo::assess(&mut r, &project, None);
    r.findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    store.save(&r)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_repository_pages_only() {
        assert_eq!(
            repo_url("https://github.com/owner/take-home").as_deref(),
            Some("https://github.com/owner/take-home.git")
        );
        assert_eq!(
            repo_url("https://GitHub.com/owner/take-home.git/").as_deref(),
            Some("https://github.com/owner/take-home.git")
        );
        assert_eq!(
            repo_url("https://gitlab.com/group/sub/dex-mvp").as_deref(),
            Some("https://gitlab.com/group/sub/dex-mvp.git")
        );
        for not in [
            "https://github.com/owner",
            "https://github.com/owner/repo/blob/main/install.sh",
            "https://raw.githubusercontent.com/owner/repo/main/install.sh",
            "https://example.org/owner/repo",
            "http://github.com/owner/repo",
            "https://github.com/owner/--upload-pack=x",
            "https://github.com/owner/repo?x=1",
            "https://gitlab.com/group/repo/-/raw/main/x",
        ] {
            assert_eq!(repo_url(not), None, "{not}");
        }
    }

    #[test]
    fn parses_tree_and_batch_output() {
        let t = tree(b"100644 blob aaaa\t.vscode/tasks.json\x00120000 blob bbbb\tlink\x00160000 commit cccc\tsub\x00");
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].path, Path::new(".vscode/tasks.json"));
        // A path git stores that is not UTF-8 was dropped from the file list,
        // and with it whatever the rules would have found in the file.
        let t = tree(b"100644 blob aaaa\t.github/workflows/b\xffd.yml\x00");
        assert_eq!(t.len(), 1);
        assert!(t[0].path.starts_with(".github/workflows"));
        let b = batch(b"aaaa blob 3\nabc\ndddd missing\nbbbb blob 2\nxy\n");
        assert_eq!(b["aaaa"], b"abc");
        assert_eq!(b["bbbb"], b"xy");
        assert!(!b.contains_key("dddd"));
    }

    fn blob(mode: &str, oid: &str, path: &str) -> Blob {
        Blob {
            mode: mode.into(),
            oid: oid.into(),
            path: PathBuf::from(path),
        }
    }

    #[test]
    fn links_to_the_root_do_not_copy_the_whole_tree() {
        // P2-10: a link to `.` resolved to the root, so every file was listed again
        // under each such link: links times files entries.
        crate::testing::bounded(
            crate::test_name!("links_to_the_root_do_not_copy_the_whole_tree"),
            128 << 20,
            120,
            || {
                let mut entries: Vec<Blob> = (0..20_000)
                    .map(|i| blob("100644", "f", &format!("src/file{i}.js")))
                    .collect();
                entries.extend((0..5_000).map(|i| blob("120000", "dot", &format!("l{i}"))));
                let links: Vec<&Blob> = entries.iter().filter(|e| e.mode == "120000").collect();
                let targets = BTreeMap::from([("dot".to_string(), b".".to_vec())]);
                let start = crate::testing::cpu_time();
                let (files, followed) = expand(&entries, &links, &targets);
                assert_eq!(followed.loops.len(), 5_000);
                assert!(files.len() <= 20_000 + MAX_EXPANDED, "{}", files.len());
                assert!(crate::testing::cpu_time() - start < std::time::Duration::from_secs(20));
            },
        );
    }

    #[test]
    fn links_to_folders_inside_are_still_followed() {
        let entries = vec![
            blob("100644", "t", "config/tasks.json"),
            blob("100644", "r", "README.md"),
            blob("120000", "l", ".vscode"),
        ];
        let links: Vec<&Blob> = entries.iter().filter(|e| e.mode == "120000").collect();
        let targets = BTreeMap::from([("l".to_string(), b"config".to_vec())]);
        let (files, followed) = expand(&entries, &links, &targets);
        assert!(followed.outside.is_empty() && followed.loops.is_empty());
        assert!(files
            .iter()
            .any(|(p, o)| p == Path::new(".vscode/tasks.json") && *o == "t"));
        assert_eq!(files.len(), 3);
    }

    #[test]
    fn object_reads_stop_at_their_total() {
        // P2-10: `cat-file --batch` output was written and read whole, and the
        // total was applied only after every blob was in memory.
        if !runner::available("git") {
            return;
        }
        crate::testing::bounded(
            crate::test_name!("object_reads_stop_at_their_total"),
            48 << 20,
            120,
            || {
                let d = tempfile::tempdir().unwrap();
                let bare = d.path().join("bare.git");
                assert!(Command::new("git")
                    .args(["init", "-q", "--bare"])
                    .arg(&bare)
                    .status()
                    .unwrap()
                    .success());
                let mut oids = vec![];
                for i in 0..40 {
                    let mut body = format!("{i}\n").into_bytes();
                    body.resize(1 << 20, b'x');
                    let o = runner::run_with_input(
                        git(Some(&bare)).args(["hash-object", "-w", "--stdin"]),
                        &body,
                        30,
                        &runner::cancel(),
                    )
                    .unwrap();
                    assert!(o.ok(), "{}", o.stderr);
                    oids.push(o.stdout.trim().to_string());
                }
                let wanted: Vec<(&str, u64)> =
                    oids.iter().map(|o| (o.as_str(), MAX_INPUT)).collect();
                let (blobs, over) =
                    read_objects(&bare, d.path(), &wanted, 8 << 20, &runner::cancel()).unwrap();
                let read: usize = blobs.values().map(Vec::len).sum();
                assert!(read <= 8 << 20, "{read}");
                assert_eq!(blobs.len() + over.len(), 40);
                assert!(fs::metadata(d.path().join("objects")).unwrap().len() <= 9 << 20);
            },
        );
    }

    #[test]
    fn links_resolve_inside_the_repository_only() {
        assert_eq!(
            resolve(Path::new(".vscode"), b"config/editor"),
            Some(PathBuf::from("config/editor"))
        );
        assert_eq!(resolve(Path::new("a/b"), b"../c"), Some(PathBuf::from("c")));
        assert_eq!(resolve(Path::new("a"), b"../../etc"), None);
        assert_eq!(resolve(Path::new("a"), b"/etc/passwd"), None);
    }

    /// A real bare clone from a local repository, served over file:// only for this
    /// test: proves nothing is checked out and the rules see the files.
    #[test]
    fn reads_a_repository_without_checking_it_out() {
        if !runner::available("git") {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        fs::create_dir_all(src.join(".vscode")).unwrap();
        fs::create_dir_all(src.join("webfonts")).unwrap();
        fs::write(
            src.join(".vscode/tasks.json"),
            r#"{"tasks":[{"label":"x","command":"touch MUST_NOT_EXIST","runOptions":{"runOn":"folderOpen"}}]}"#,
        )
        .unwrap();
        fs::write(src.join("webfonts/fa.woff2"), "6869".repeat(40)).unwrap();
        let sh = |args: &[&str]| {
            assert!(Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "init.defaultBranch=main"
                ])
                .args(args)
                .current_dir(&src)
                .status()
                .unwrap()
                .success());
        };
        sh(&["init", "-q"]);
        sh(&["add", "."]);
        sh(&["commit", "-qm", "x"]);
        let bare = d.path().join("bare.git");
        let o = runner::run(
            Command::new("git")
                .args(["clone", "--bare", "-q"])
                .arg(&src)
                .arg(&bare),
            60,
            &runner::cancel(),
        )
        .unwrap();
        assert!(o.ok(), "{}", o.stderr);
        let mut listing = vec![];
        let o = runner::run_to_file(
            git(Some(&bare)).args(["ls-tree", "-r", "-z", "HEAD"]),
            &[],
            {
                let p = d.path().join("t");
                let f = fs::File::create(&p).unwrap();
                listing.push(p);
                f
            },
            30,
            &runner::cancel(),
        )
        .unwrap();
        assert!(o.ok(), "{}", o.stderr);
        let entries = tree(&fs::read(&listing[0]).unwrap());
        let oids: Vec<(&str, u64)> = entries
            .iter()
            .map(|e| (e.oid.as_str(), MAX_INPUT))
            .collect();
        let (blobs, _) = read_objects(&bare, d.path(), &oids, MAX_READ, &runner::cancel()).unwrap();
        assert_eq!(blobs.len(), 2);
        assert!(!bare.join("MUST_NOT_EXIST").exists() && !d.path().join("MUST_NOT_EXIST").exists());
    }
}
