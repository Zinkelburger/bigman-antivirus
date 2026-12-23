//! Passwords and tokens left in plain files: what git, package managers, cloud
//! and container tools store, the start-up files and history of your shell,
//! the settings of AI tools, and your projects' `.env` files. Whatever runs as
//! you can read all of them, and that is what malicious packages look for first.
//!
//! Only where a secret is and what kind it is leaves this module: never the
//! value, a part of it or its hash. Nothing is sent anywhere to see whether a
//! token still works, and Bigman's own decoys are not opened.
use crate::{
    checks::{canary, inventory},
    model::{assigned_secrets, known_tokens, Report, Severity, SkipReason, Spot},
    runner::Cancel,
    store::{home, Store},
};
use anyhow::{Context, Result};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

pub const KIND: &str = "Passwords and tokens in plain files";
pub const SUBJECT: &str = "Your home folder and projects";

const FILE: u64 = 32 * 1024 * 1024;
const ENV_FILE: u64 = 1024 * 1024;
/// Folders looked into in one project. High enough for a kernel tree: this runs
/// when asked, not in the background.
const MAX_FOLDERS: usize = 100_000;
const DEPTH: usize = 6;
/// Lines and files named in one finding; the rest are counted.
const NAMED: usize = 8;

/// Where to look. Tests give folders of their own.
pub struct Where {
    pub home: PathBuf,
    pub projects: Vec<PathBuf>,
    /// Bigman's decoys: reading one would set off its alarm.
    pub decoys: Vec<PathBuf>,
}

impl Where {
    pub fn current(store: &Store) -> Result<Where> {
        Ok(Where {
            home: home(),
            projects: crate::sources::projects::roots(),
            decoys: canary::list(store)
                .context("The list of decoy files could not be read, and opening one would set off its alarm")?
                .into_iter()
                .map(|c| c.path)
                .collect(),
        })
    }
}

/// How a tool's file holds its secret.
enum Holds {
    /// The value of one of these names: `name=value`, `name: value`,
    /// `name = "value"` or `name value`.
    Named(&'static [&'static str]),
    /// Every line that is not empty or a comment.
    EachLine,
    /// `scheme://user:password@host` on a line.
    Addresses,
    /// `.aws/credentials`: keys that do not expire, by profile.
    AwsProfiles,
    /// The whole file, when it is not empty.
    Whole,
}

struct Kept {
    file: &'static str,
    what: &'static str,
    holds: Holds,
    instead: &'static str,
    /// Info: a sign-in the tool renews and offers no other place for.
    severity: Severity,
}

const fn kept(file: &'static str, what: &'static str, holds: Holds, instead: &'static str) -> Kept {
    Kept {
        file,
        what,
        holds,
        instead,
        severity: Severity::Review,
    }
}

const fn sign_in(file: &'static str, what: &'static str, holds: Holds) -> Kept {
    Kept {
        file,
        what,
        holds,
        instead: "The tool keeps its sign-in here and renews it. Sign out of it when you stop using it; after something bad has run on this computer, sign out everywhere from the account's own page.",
        severity: Severity::Info,
    }
}

const GIT: &str = "Sign in to GitHub with gh auth login, or keep the password in the desktop's keyring: git config --global credential.helper libsecret (on Fedora, install git-credential-libsecret). Then delete this file and revoke the old token.";
const NPM: &str = "Publish from CI with trusted publishing, which needs no stored token. Otherwise use a token that expires and is limited to one package. Then remove the line and revoke the old token.";
const CONTAINERS: &str = "Set up a credential helper (credsStore: secretservice or pass), log in again, and revoke the old token.";

const KEPT: &[Kept] = &[
    kept(
        ".git-credentials",
        "Git password or token",
        Holds::Addresses,
        GIT,
    ),
    kept(
        ".config/git/credentials",
        "Git password or token",
        Holds::Addresses,
        GIT,
    ),
    kept(
        ".config/gh/hosts.yml",
        "GitHub token",
        Holds::Named(&["oauth_token"]),
        "With the desktop's keyring running, sign in again with gh auth login; it uses the keyring unless told --insecure-storage.",
    ),
    kept(
        ".config/glab-cli/config.yml",
        "GitLab token",
        Holds::Named(&["token"]),
        "Sign in again with glab auth login --use-keyring, and revoke the old token.",
    ),
    kept(
        ".netrc",
        "password",
        Holds::Named(&["password"]),
        "Use the login command of the tool that needs it, or a keyring. Remove entries you no longer use.",
    ),
    kept(
        ".npmrc",
        "npm token",
        Holds::Named(&["_authToken", "_password", "_auth"]),
        NPM,
    ),
    kept(
        ".yarnrc.yml",
        "npm token",
        Holds::Named(&["npmAuthToken", "npmAuthIdent"]),
        NPM,
    ),
    kept(
        ".pypirc",
        "PyPI token",
        Holds::Named(&["password"]),
        "Publish from CI with trusted publishing, or let twine read the token from the keyring. Then remove the line and revoke the old token.",
    ),
    kept(
        ".cargo/credentials.toml",
        "crates.io token",
        Holds::Named(&["token"]),
        "Set global-credential-providers = [\"cargo:libsecret\"] under [registry] in ~/.cargo/config.toml, run cargo login again, delete this file and revoke the old token.",
    ),
    kept(
        ".cargo/credentials",
        "crates.io token",
        Holds::Named(&["token"]),
        "An old copy of cargo's token file. Delete it and revoke the token.",
    ),
    kept(
        ".gem/credentials",
        "RubyGems key",
        Holds::Named(&[":rubygems_api_key", "rubygems_api_key"]),
        "Publish from CI with trusted publishing, and revoke this key.",
    ),
    kept(
        ".aws/credentials",
        "AWS key that does not expire",
        Holds::AwsProfiles,
        "Use aws sso login, which gives keys that expire, or aws-vault, which keeps them in the keyring. Then delete the old key in the AWS console.",
    ),
    kept(
        ".docker/config.json",
        "container registry password",
        Holds::Named(&["auth", "identitytoken"]),
        CONTAINERS,
    ),
    kept(
        ".config/containers/auth.json",
        "container registry password",
        Holds::Named(&["auth", "identitytoken"]),
        CONTAINERS,
    ),
    kept(
        ".kube/config",
        "Kubernetes key or token",
        Holds::Named(&["client-key-data", "token", "password"]),
        "Use the cluster's sign-in plugin (exec), which fetches a token that expires. Remove clusters you no longer use.",
    ),
    kept(
        ".terraform.d/credentials.tfrc.json",
        "Terraform token",
        Holds::Named(&["token"]),
        "Use a credentials helper, or a token that expires.",
    ),
    kept(
        ".pgpass",
        "PostgreSQL password",
        Holds::EachLine,
        "Remove servers you no longer use, and give this account only the rights it needs.",
    ),
    kept(
        ".my.cnf",
        "MySQL password",
        Holds::Named(&["password"]),
        "Let the client ask, or give this account only the rights it needs.",
    ),
    kept(
        ".s3cfg",
        "S3 secret key",
        Holds::Named(&["secret_key"]),
        "Use a key limited to the buckets you need, and delete old ones.",
    ),
    kept(
        ".databrickscfg",
        "Databricks token",
        Holds::Named(&["token"]),
        "Sign in with databricks auth login instead of a personal token, and revoke the old one.",
    ),
    sign_in(".vault-token", "Vault token", Holds::Whole),
    sign_in(
        ".config/gcloud/application_default_credentials.json",
        "Google Cloud sign-in",
        Holds::Named(&["refresh_token", "private_key"]),
    ),
    sign_in(
        ".config/gcloud/credentials.db",
        "Google Cloud sign-in",
        Holds::Whole,
    ),
    sign_in(
        ".azure/msal_token_cache.json",
        "Azure sign-in",
        Holds::Whole,
    ),
    sign_in(
        ".cache/huggingface/token",
        "Hugging Face token",
        Holds::Whole,
    ),
    sign_in(
        ".claude/.credentials.json",
        "Claude Code sign-in",
        Holds::Named(&["refreshToken", "accessToken"]),
    ),
    sign_in(
        ".codex/auth.json",
        "Codex sign-in",
        Holds::Named(&["OPENAI_API_KEY", "refresh_token"]),
    ),
    sign_in(
        ".gemini/oauth_creds.json",
        "Gemini sign-in",
        Holds::Named(&["refresh_token"]),
    ),
    sign_in(
        ".local/share/opencode/auth.json",
        "OpenCode sign-in",
        Holds::Named(&["refresh", "key"]),
    ),
];

const HISTORY: [&str; 8] = [
    ".bash_history",
    ".zsh_history",
    ".local/share/fish/fish_history",
    ".python_history",
    ".node_repl_history",
    ".psql_history",
    ".mysql_history",
    ".sqlite_history",
];

const STARTUP: [&str; 10] = [
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".config/fish/config.fish",
    ".pam_environment",
];

/// Files read so far, and what kept others from being read.
struct Look<'a> {
    places: &'a Where,
    read: usize,
    unread: Vec<(String, SkipReason, String)>,
}

impl Look<'_> {
    fn decoy(&self, path: &Path) -> bool {
        // By the file itself too: a link to a decoy opens the decoy.
        let real = path.canonicalize();
        self.places.decoys.iter().any(|d| {
            d == path
                || real
                    .as_ref()
                    .is_ok_and(|r| d == r || d.canonicalize().is_ok_and(|d| d == *r))
        })
    }

    /// A file's text; nothing when it is not there or is a decoy.
    fn text(&mut self, path: &Path, limit: u64) -> Option<String> {
        let m = fs::metadata(path).ok()?;
        if !m.is_file() || self.decoy(path) {
            return None;
        }
        if m.len() > limit {
            self.unread.push((
                self.name(path),
                SkipReason::LimitReached,
                format!("It is larger than {} MB.", limit / 1024 / 1024),
            ));
            return None;
        }
        let mut bytes = vec![];
        match fs::File::open(path).and_then(|f| f.take(limit).read_to_end(&mut bytes)) {
            Ok(_) => {
                self.read += 1;
                Some(String::from_utf8_lossy(&bytes).into_owned())
            }
            Err(e) => {
                self.unread
                    .push((self.name(path), SkipReason::Unreadable, e.to_string()));
                None
            }
        }
    }

    /// `~/…` for a file in the home folder.
    fn name(&self, path: &Path) -> String {
        match path.strip_prefix(&self.places.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }
}

/// "line 3 (npm token)\nline 9 (npm token)", the first few.
fn lines(spots: &[Spot]) -> String {
    let mut out: Vec<String> = spots
        .iter()
        .take(NAMED)
        .map(|s| format!("line {} ({})", s.line, s.what))
        .collect();
    if spots.len() > NAMED {
        out.push(format!("and {} more", spots.len() - NAMED));
    }
    out.join("\n")
}

/// One entry a line, a token of a known form before a name that only says so.
fn both(text: &str) -> Vec<Spot> {
    let mut by_line: BTreeMap<usize, Spot> = BTreeMap::new();
    for s in known_tokens(text).into_iter().chain(assigned_secrets(text)) {
        by_line.entry(s.line).or_insert(s);
    }
    by_line.into_values().collect()
}

fn line_of(text: &str, at: usize) -> usize {
    text.as_bytes()[..at]
        .iter()
        .filter(|b| **b == b'\n')
        .count()
        + 1
}

fn held(text: &str, kept: &Kept) -> Vec<Spot> {
    let spot = |line| Spot {
        line,
        what: kept.what.into(),
    };
    let written = |l: &str| {
        let l = l.trim();
        !l.is_empty() && !l.starts_with(['#', ';'])
    };
    match &kept.holds {
        Holds::Whole => (!text.trim().is_empty())
            .then(|| spot(1))
            .into_iter()
            .collect(),
        Holds::EachLine => (1..)
            .zip(text.lines())
            .filter(|(_, l)| written(l))
            .map(|(n, _)| spot(n))
            .collect(),
        Holds::Addresses => (1..)
            .zip(text.lines())
            .filter(|(_, l)| {
                let user = l.split_once("://").and_then(|(_, r)| r.split_once('@'));
                written(l)
                    && user
                        .is_some_and(|(u, _)| u.split_once(':').is_some_and(|(_, p)| !p.is_empty()))
            })
            .map(|(n, _)| spot(n))
            .collect(),
        Holds::Named(names) => {
            let names: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
            let value = Regex::new(&format!(
                r#"(?m)(?:^|[\s"'{{,:/])(?:{})["']?(?:[ \t]*[:=][ \t]*|[ \t]+)["']?(?P<value>[^\s"',}}]+)"#,
                names.join("|")
            ))
            .expect("valid names");
            let mut found: Vec<usize> = value
                .captures_iter(text)
                .filter_map(|c| c.name("value"))
                // Read from the environment, or nothing at all.
                .filter(|v| !v.as_str().starts_with(['$', '{', '[', '|']) && v.as_str() != "null")
                .map(|v| line_of(text, v.start()))
                .filter(|n| text.lines().nth(n - 1).is_some_and(written))
                .collect();
            found.dedup();
            found.into_iter().map(spot).collect()
        }
        Holds::AwsProfiles => {
            let (mut out, mut key, mut expires) = (vec![], None, false);
            for (n, line) in (1..).zip(text.lines()).chain([(0, "[end]")]) {
                if line.trim_start().starts_with('[') {
                    out.extend(key.take().filter(|_| !expires).map(spot));
                    expires = false;
                } else if let Some((name, value)) = line.split_once('=').filter(|_| written(line)) {
                    let there = !value.trim().is_empty();
                    match name.trim().to_ascii_lowercase().as_str() {
                        "aws_secret_access_key" if there => key = Some(n),
                        "aws_session_token" => expires = there,
                        _ => {}
                    }
                }
            }
            out
        }
    }
}

fn stores(r: &mut Report, look: &mut Look) {
    for k in KEPT {
        let path = look.places.home.join(k.file);
        let Some(text) = look.text(&path, FILE) else {
            continue;
        };
        let spots = held(&text, k);
        if spots.is_empty() {
            continue;
        }
        let holds = match (&k.holds, spots.len()) {
            (Holds::Whole, _) => format!("the whole file ({})", k.what),
            _ => lines(&spots),
        };
        let age = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|d| format!("\nLast changed {} ago", crate::model::age(d.as_secs())))
            .unwrap_or_default();
        r.add(
            "secret.store",
            k.severity,
            &format!("{} holds a plain-text {}", look.name(&path), k.what),
            format!("{}\n{holds}{age}", look.name(&path)),
            k.instead,
        );
    }
}

fn shell(r: &mut Report, look: &mut Look) {
    let mut startup: Vec<PathBuf> = STARTUP.iter().map(|f| look.places.home.join(f)).collect();
    let mut own: Vec<PathBuf> = fs::read_dir(look.places.home.join(".config/environment.d"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "conf"))
        .collect();
    own.sort();
    startup.extend(own);
    for path in startup {
        let spots = look.text(&path, FILE).map(|t| both(&t)).unwrap_or_default();
        if !spots.is_empty() {
            r.add(
                "secret.startup",
                Severity::Review,
                &format!("{} gives a secret to every program you start", look.name(&path)),
                format!("{}\n{}", look.name(&path), lines(&spots)),
                "Take it out, and load it only where it is needed, for example with secret-tool lookup in the one command that uses it. Then replace the token: it has been readable by everything you ran.",
            );
        }
    }
    for path in HISTORY.map(|f| look.places.home.join(f)) {
        // Only forms that are certainly a secret: a history is long, and a
        // guess for every line with "token" in it would bury the real ones.
        let spots = look
            .text(&path, FILE)
            .map(|t| known_tokens(&t))
            .unwrap_or_default();
        if !spots.is_empty() {
            r.add(
                "secret.history",
                Severity::Review,
                &format!(
                    "{} has {} in it",
                    look.name(&path),
                    match spots.len() {
                        1 => "a secret you typed".into(),
                        n => format!("{n} secrets you typed"),
                    }
                ),
                format!("{}\n{}", look.name(&path), lines(&spots)),
                "Replace each token first, then delete its line. With HISTCONTROL=ignoreboth in ~/.bashrc, a command that starts with a space is not kept.",
            );
        }
    }
}

/// Settings of AI tools: tokens given to MCP servers in `env` and `headers`,
/// and tokens of a known form anywhere else in the server's entry.
fn ai_tools(r: &mut Report, look: &mut Look) {
    let home = &look.places.home;
    for (path, servers) in inventory::mcp_settings(home, |p| look.text(p, FILE)) {
        let mut found = BTreeSet::new();
        for (name, server) in &servers {
            for key in ["env", "environment", "headers", "http_headers"] {
                for (setting, value) in server
                    .get(key)
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                {
                    let line = format!("{setting}={}", value.as_str().unwrap_or(""));
                    let header = setting.eq_ignore_ascii_case("authorization")
                        && !value
                            .as_str()
                            .is_none_or(|v| v.contains('$') || v.len() < 12);
                    if header || !both(&line).is_empty() {
                        found.insert(format!("server {name}: {setting}"));
                    }
                }
            }
            for spot in known_tokens(&serde_json::to_string_pretty(server).unwrap_or_default()) {
                if !found
                    .iter()
                    .any(|f| f.starts_with(&format!("server {name}: ")))
                {
                    found.insert(format!("server {name}: {}", spot.what));
                }
            }
        }
        if !found.is_empty() {
            let more = found.len().saturating_sub(NAMED);
            let mut named: Vec<String> = found.into_iter().take(NAMED).collect();
            if more > 0 {
                named.push(format!("and {more} more"));
            }
            r.add(
                "secret.ai-config",
                Severity::Review,
                &format!("{} holds tokens for MCP servers in plain text", look.name(&path)),
                format!("{}\n{}", look.name(&path), named.join("\n")),
                "Prefer servers you sign in to over ones that take a token. Where the tool allows it, write ${NAME} and set the variable only when you start it. Give the token only the rights the server needs.",
            );
        }
    }
}

// --- Projects ---------------------------------------------------------------------------

/// `.env`, `.env.local`, `production.env`; not the example that goes with it.
fn is_env(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    (name == ".env" || name.starts_with(".env.") || name.ends_with(".env") || name == ".envrc")
        && ![
            "example", "sample", "template", "dist", "defaults", "schema",
        ]
        .iter()
        .any(|w| name.contains(w))
}

/// The files git tracks in the repository `folder` is the top of, from its
/// index. Read here rather than asked of git, which would run what a
/// repository's own settings name. None when the index has another form.
fn tracked(folder: &Path) -> Option<BTreeSet<Vec<u8>>> {
    let git = folder.join(".git");
    let git = if git.is_file() {
        // A worktree or submodule: `gitdir: PATH`.
        let to = fs::read_to_string(&git).ok()?;
        folder.join(to.strip_prefix("gitdir:")?.trim())
    } else {
        git
    };
    let path = git.join("index");
    if !path.exists() {
        return Some(BTreeSet::new());
    }
    let mut b = vec![];
    fs::File::open(path)
        .ok()?
        .take(256 * 1024 * 1024)
        .read_to_end(&mut b)
        .ok()?;
    index_paths(&b)
}

/// The paths in a git index of version 2 or 3 with SHA-1 names.
fn index_paths(b: &[u8]) -> Option<BTreeSet<Vec<u8>>> {
    let word = |at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    if b.get(..4)? != b"DIRC" || !matches!(word(4)?, 2 | 3) {
        return None;
    }
    let mut out = BTreeSet::new();
    let mut at = 12;
    for _ in 0..word(8)? {
        let flags = u16::from_be_bytes(b.get(at + 60..at + 62)?.try_into().ok()?);
        let name = at + if flags & 0x4000 != 0 { 64 } else { 62 };
        let len = b.get(name..)?.iter().position(|c| *c == 0)?;
        // The length git wrote; another one means names are not SHA-1 here.
        if usize::from(flags & 0xfff) != len.min(0xfff) {
            return None;
        }
        out.insert(b[name..name + len].to_vec());
        // Padded with one to eight zeros to a multiple of eight.
        at += (name - at + len + 8) & !7;
    }
    Some(out)
}

/// Whether git tracks the file. None when that could not be told.
fn in_git(
    file: &Path,
    root: &Path,
    indexes: &mut BTreeMap<PathBuf, Option<BTreeSet<Vec<u8>>>>,
) -> Option<bool> {
    use std::os::unix::ffi::OsStrExt;
    let top = file
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root))
        .find(|d| d.join(".git").exists());
    let Some(top) = top else { return Some(false) };
    let paths = indexes
        .entry(top.to_path_buf())
        .or_insert_with(|| tracked(top))
        .as_ref()?;
    Some(paths.contains(file.strip_prefix(top).ok()?.as_os_str().as_bytes()))
}

fn projects(r: &mut Report, look: &mut Look, stop: &Cancel) {
    let mut indexes = BTreeMap::new();
    let mut quiet = vec![];
    let roots = &look.places.projects;
    let each = roots.iter().flat_map(|root| {
        std::iter::once((root, root.clone(), 1)).chain(
            inventory::folders(root)
                .into_iter()
                .map(move |p| (root, p, DEPTH)),
        )
    });
    for (root, project, depth) in each {
        let hidden = |n: &std::ffi::OsStr| n.to_string_lossy().starts_with('.');
        if depth > 1 && project.file_name().is_some_and(hidden) {
            continue;
        }
        let mut looked = 0;
        let mut walk = walkdir::WalkDir::new(&project)
            .max_depth(depth)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter();
        while let Some(next) = walk.next() {
            if stop.load(Ordering::Relaxed) {
                look.unread.push((
                    "Project folders".into(),
                    SkipReason::Cancelled,
                    "Stopped before all were read.".into(),
                ));
                return;
            }
            let Ok(e) = next else { continue };
            let name = e.file_name().to_string_lossy();
            if e.file_type().is_dir() {
                looked += 1;
                if e.depth() > 0
                    && (name.starts_with('.') || inventory::PRUNED.contains(&name.as_ref()))
                {
                    walk.skip_current_dir();
                }
                if looked > MAX_FOLDERS {
                    look.unread.push((
                        look.name(&project),
                        SkipReason::LimitReached,
                        format!("It has more than {MAX_FOLDERS} folders; the rest were not read."),
                    ));
                    break;
                }
                continue;
            }
            let (npmrc, mcp) = (name == ".npmrc", name == ".mcp.json");
            if !e.file_type().is_file() || !(npmrc || mcp || is_env(&name)) {
                continue;
            }
            let path = e.path();
            let Some(text) = look.text(path, ENV_FILE) else {
                continue;
            };
            let spots = if npmrc {
                let k = KEPT.iter().find(|k| k.file == ".npmrc").expect("listed");
                held(&text, k)
            } else if mcp {
                known_tokens(&text)
            } else {
                both(&text)
            };
            if spots.is_empty() {
                continue;
            }
            match in_git(path, root, &mut indexes) {
                Some(true) => r.add(
                    "secret.env-tracked",
                    Severity::High,
                    &format!("{} has secrets in it and is in git", look.name(path)),
                    format!("{}\n{}", look.name(path), lines(&spots)),
                    "Everyone who can read the repository has them, in its history too. Replace each secret first. Then run git rm --cached on the file and add it to .gitignore.",
                ),
                known => {
                    let n = spots.len();
                    let unsure = if known.is_none() { "; whether it is in git could not be told" } else { "" };
                    quiet.push(format!(
                        "{} ({n} line{}{unsure})",
                        look.name(path),
                        if n == 1 { "" } else { "s" }
                    ));
                }
            }
        }
    }
    if !quiet.is_empty() {
        let n = quiet.len();
        let more = n.saturating_sub(4 * NAMED);
        quiet.truncate(4 * NAMED);
        if more > 0 {
            quiet.push(format!("and {more} more"));
        }
        r.add(
            "secret.env-file",
            Severity::Info,
            &match n {
                1 => "1 project file has secrets in it".to_string(),
                n => format!("{n} project files have secrets in them"),
            },
            quiet.join("\n"),
            "Usual while developing. Use keys made for development, never the live ones, and delete the files of projects you no longer work on.",
        );
    }
}

/// Looks everywhere and reports; nothing is saved.
pub fn look(places: &Where, stop: &Cancel) -> Report {
    let mut r = Report::new(KIND, SUBJECT);
    let mut look = Look {
        places,
        read: 0,
        unread: vec![],
    };
    stores(&mut r, &mut look);
    shell(&mut r, &mut look);
    ai_tools(&mut r, &mut look);
    projects(&mut r, &mut look, stop);
    r.findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
    r.coverage.checked(format!(
        "{} files: what git, package managers, cloud and container tools store, shell start-up files and history, AI tools' settings, and .env files in your project folders",
        look.read
    ));
    r.coverage.push(
        "Values are not shown, saved or sent, and Bigman does not try whether a token still works."
            .into(),
    );
    r.coverage.push("Not looked at: documents, notes, browsers' saved passwords, source code, and secrets that were in git before and are now only in its history. Secrets in a form Bigman does not know are found only where the name before them says what they are.".into());
    for (what, why, detail) in look.unread {
        r.coverage.skip(what, why, detail);
    }
    r
}

pub fn secrets(store: &Store, stop: &Cancel) -> Result<Report> {
    let r = look(&Where::current(store)?, stop);
    store.save(&r)?;
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner;
    use std::process::Command;

    /// A token of GitHub's form, put together here so that no scanner takes this
    /// file for a leak.
    fn github() -> String {
        format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8")
    }

    struct Home {
        dir: tempfile::TempDir,
        decoys: Vec<PathBuf>,
    }

    impl Home {
        fn new() -> Home {
            Home {
                dir: tempfile::tempdir().unwrap(),
                decoys: vec![],
            }
        }
        fn put(&self, file: &str, text: &str) -> PathBuf {
            let path = self.dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
        fn look(&self) -> Report {
            let places = Where {
                home: self.dir.path().into(),
                projects: vec![self.dir.path().join("Projects")],
                decoys: self.decoys.clone(),
            };
            look(&places, &runner::cancel())
        }
        fn found(&self) -> Vec<(String, Severity, String)> {
            self.look()
                .findings
                .into_iter()
                .map(|f| (f.rule, f.severity, f.evidence))
                .collect()
        }
    }

    #[test]
    fn an_empty_home_and_tools_that_use_a_keyring_have_no_findings() {
        let h = Home::new();
        assert!(h.found().is_empty());
        h.put(
            ".npmrc",
            "fund=false\n//registry.npmjs.org/:_authToken=${NPM_TOKEN}\n",
        );
        h.put(
            ".docker/config.json",
            r#"{"auths":{"ghcr.io":{}},"credsStore":"secretservice"}"#,
        );
        h.put(
            ".config/gh/hosts.yml",
            "github.com:\n    user: sam\n    git_protocol: https\n",
        );
        h.put(
            ".kube/config",
            "users:\n- user:\n    exec:\n      command: kubelogin\n    tokenFile: /run/t\n",
        );
        h.put(
            ".bashrc",
            "export EDITOR=vim\nexport PATH=$HOME/bin:$PATH\n",
        );
        h.put(
            ".bash_history",
            "git status\nexport TOKEN=$(secret-tool lookup a b)\n",
        );
        h.put("Projects/app/.env.example", "DB_PASSWORD=h7Gq2LpZ\n");
        h.put("Projects/app/.env", "PORT=3000\nDB_PASSWORD=\n");
        assert_eq!(h.found(), []);
    }

    #[test]
    fn stored_tokens_are_named_by_file_and_line_and_never_shown() {
        let h = Home::new();
        let t = github();
        h.put(".git-credentials", &format!("https://sam:{t}@github.com\n"));
        h.put(
            ".npmrc",
            "fund=false\n//registry.npmjs.org/:_authToken=abcdef123456\n",
        );
        h.put(
            ".docker/config.json",
            "{\n \"auths\": {\n  \"ghcr.io\": {\n   \"auth\": \"c2FtOmg3R3EyTHBa\"\n  }\n }\n}\n",
        );
        h.put(
            ".netrc",
            "machine example.org login sam password h7Gq2LpZ\n",
        );
        h.put(".bashrc", &format!("alias l=ls\nexport GITHUB_TOKEN={t}\n"));
        h.put(
            ".bash_history",
            &format!("ls\ngit clone https://sam:{t}@github.com/a/b\n"),
        );
        h.put(
            ".claude.json",
            &format!(
                r#"{{"mcpServers":{{"gh":{{"command":"npx","env":{{"GITHUB_TOKEN":"{t}","LOG":"info"}}}},"web":{{"url":"https://mcp.example.net","headers":{{"Authorization":"Bearer h7Gq2LpZh7Gq2LpZ"}}}}}}}}"#
            ),
        );
        let r = h.look();
        let all = serde_json::to_string(&r).unwrap();
        for secret in [
            t.as_str(),
            &t[4..12],
            "abcdef123456",
            "c2FtOmg3",
            "h7Gq2LpZ",
        ] {
            assert!(!all.contains(secret), "{secret} is in the report");
        }
        assert!(
            !all.contains("redacted"),
            "nothing was there to redact: {all}"
        );
        let has = |rule: &str, text: &str| {
            assert!(
                r.findings
                    .iter()
                    .any(|f| f.rule == rule && f.evidence.contains(text)),
                "{rule} {text}: {:#?}",
                r.findings
            );
        };
        has(
            "secret.store",
            "~/.git-credentials\nline 1 (Git password or token)",
        );
        has("secret.store", "~/.npmrc\nline 2 (npm token)");
        has("secret.store", "~/.docker/config.json\nline 4");
        has("secret.store", "~/.netrc\nline 1 (password)");
        has("secret.startup", "~/.bashrc\nline 2 (GitHub token)");
        has("secret.history", "~/.bash_history\nline 2 (GitHub token)");
        has(
            "secret.ai-config",
            "server gh: GITHUB_TOKEN\nserver web: Authorization",
        );
        assert_eq!(r.findings.len(), 7);
    }

    #[test]
    fn aws_keys_count_only_when_they_do_not_expire() {
        let k = KEPT.iter().find(|k| k.file == ".aws/credentials").unwrap();
        let text = "[sso]\naws_access_key_id = A\naws_secret_access_key = b\naws_session_token = c\n[old]\naws_secret_access_key = d\n";
        let lines: Vec<usize> = held(text, k).iter().map(|s| s.line).collect();
        assert_eq!(lines, [6]);
    }

    #[test]
    fn an_env_file_is_high_only_when_git_tracks_it() {
        let h = Home::new();
        let git = |dir: &Path, args: &[&str]| {
            let ok = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
                .args(["-c", "init.defaultBranch=main"])
                .args(args)
                .current_dir(dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_SYSTEM", "/dev/null")
                .output()
                .is_ok_and(|o| o.status.success());
            assert!(ok, "git {args:?}");
        };
        let secret = "PORT=3000\nDB_PASSWORD=h7Gq2LpZ\n";
        h.put("Projects/app/api/.env", secret);
        h.put("Projects/app/.env", secret);
        h.put("Projects/app/node_modules/x/.env", secret);
        h.put("Projects/loose/.env", secret);
        let app = h.dir.path().join("Projects/app");
        git(&app, &["init", "-q"]);
        // Of the two, only the deeper one: `.env` is also the end of its path.
        git(&app, &["add", "api/.env"]);
        let found = h.found();
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[0].0, "secret.env-tracked");
        assert_eq!(found[0].1, Severity::High);
        assert_eq!(found[0].2, "~/Projects/app/api/.env\nline 2 (DB_PASSWORD)");
        assert_eq!(found[1].0, "secret.env-file");
        assert_eq!(found[1].1, Severity::Info);
        assert_eq!(
            found[1].2,
            "~/Projects/app/.env (1 line)\n~/Projects/loose/.env (1 line)"
        );
        // In a worktree of it, `.git` is a file.
        git(&app, &["commit", "-qm", "x"]);
        git(&app, &["worktree", "add", "-q", "../other"]);
        assert!(h
            .found()
            .iter()
            .any(|f| f.2.starts_with("~/Projects/other/api/.env")));
    }

    #[test]
    fn an_index_that_is_cut_or_of_another_form_is_not_an_answer() {
        assert_eq!(index_paths(b"DIRC\0\0\0\x04\0\0\0\0"), None);
        assert_eq!(index_paths(b"DIRC\0\0\0\x02\0\0\0\x01short"), None);
        assert_eq!(
            index_paths(b"DIRC\0\0\0\x02\0\0\0\0"),
            Some(BTreeSet::new())
        );
    }

    /// Opening a decoy sets off its alarm, so none is opened, under its own name
    /// or through a link.
    #[test]
    fn decoys_are_not_opened() {
        let mut h = Home::new();
        let decoy = h.put("Projects/app/.env", "DB_PASSWORD=h7Gq2LpZ\n");
        std::os::unix::fs::symlink(&decoy, h.dir.path().join(".netrc")).unwrap();
        h.put(".pgpass", "db:5432:x:sam:h7Gq2LpZ\n");
        h.decoys = vec![decoy.clone(), h.dir.path().join(".pgpass")];
        let mut watch = crate::checks::canary::Watcher::new().unwrap();
        for f in &h.decoys {
            watch
                .add_dir(f.parent().unwrap(), libc::IN_OPEN | libc::IN_ACCESS)
                .unwrap();
        }
        assert_eq!(h.found(), []);
        let opened: Vec<_> = watch
            .events()
            .unwrap()
            .into_iter()
            .filter_map(|(p, _)| p)
            .filter(|p| h.decoys.contains(p))
            .collect();
        assert!(opened.is_empty(), "{opened:?}");
    }
}
