//! Settings an organization fixes: `/etc/bigman/policy.toml`. A key present in
//! the file is locked to its value; a key left out stays the user's choice.
//!
//! The file is honoured only when it, and every folder above it, belongs to root
//! and cannot be written by group or others, and none of them is a symbolic
//! link. The daemon that reads it runs as the user, who can stop it, run a
//! modified copy or edit its store, so a policy prevents accidental and casual
//! changes and makes deliberate ones visible (settings_changed, policy_changed,
//! stopped and missing heartbeats); it is not a control against a determined
//! insider. Nothing in a policy runs a command, changes the system or hides
//! anything from the person at the keyboard. See docs/organizations.md.
//!
//! What happens to a file that is not right:
//! - unknown section or key: the rest applies; the key is listed as unknown;
//! - a value of the wrong type or out of range: the rest applies; that setting
//!   stays the user's choice and the key is listed as invalid. Two settings
//!   exist to send less, and a mistyped value for one must not send more than
//!   was meant (`evidence = "None"` beside `journald = true` would otherwise
//!   send full evidence): an unusable `export.evidence` is held at "none" and
//!   an unusable `export.min_severity` at "high" until the file is corrected,
//!   and the key is still listed as invalid;
//! - TOML that does not parse, a file that cannot be read, a symbolic link, or
//!   an owner or mode that lets someone other than root change it: nothing
//!   applies, and the error is shown in Setup, in `bigman policy status` and
//!   in every heartbeat (`policy_error`);
//! - a file that disappears: nothing applies; the change is recorded.
use crate::{
    export::{self, Change, CHECKS, EXPORT, NOTIFICATIONS},
    store::db::Db,
};
use anyhow::{bail, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Read as _,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use ts_rs::TS;

/// Where an administrator puts the policy.
pub const DEFAULT_PATH: &str = "/etc/bigman/policy.toml";
/// A policy is a few hundred bytes; anything past this is not one.
const MAX_BYTES: u64 = 64 * 1024;
/// The settings-table key of the policy last applied.
pub const KEY: &str = "policy";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    Bool,
    Severity,
    Evidence,
    Seconds,
    File,
}

/// Every setting a policy can lock: its dotted name (as `settings_changed`
/// records name it), the TOML type it takes, and its name in Setup.
const SETTINGS: &[(&str, Want, &str)] = &[
    (
        "checks.check_updates",
        Want::Bool,
        "Check for security updates",
    ),
    ("checks.watch_downloads", Want::Bool, "Check new downloads"),
    (
        "checks.watch_projects",
        Want::Bool,
        "Check new project folders",
    ),
    (
        "checks.update_signatures",
        Want::Bool,
        "Update malware signatures",
    ),
    (
        "checks.check_installs",
        Want::Bool,
        "Check packages after an install",
    ),
    (
        "notifications.findings",
        Want::Bool,
        "Notifications for findings to look at first",
    ),
    (
        "notifications.minor_findings",
        Want::Bool,
        "Notifications for findings that can wait",
    ),
    (
        "notifications.new_connections",
        Want::Bool,
        "Notifications for new connections",
    ),
    (
        "notifications.new_listeners",
        Want::Bool,
        "Notifications for new listening programs",
    ),
    (
        "notifications.packages",
        Want::Bool,
        "Notifications for package changes",
    ),
    (
        "notifications.denials",
        Want::Bool,
        "Notifications for denials",
    ),
    (
        "export.journald",
        Want::Bool,
        "Sending records to the system journal",
    ),
    ("export.file", Want::File, "Writing records to a file"),
    (
        "export.min_severity",
        Want::Severity,
        "Which Activity entries are sent",
    ),
    (
        "export.evidence",
        Want::Evidence,
        "Whether records include evidence",
    ),
    (
        "export.heartbeat_secs",
        Want::Seconds,
        "How often a heartbeat is sent",
    ),
];

/// The keys of `[contact]`, shown to the user in Setup.
const CONTACT: &[&str] = &["name", "email", "url"];
const CONTACT_MAX: usize = 200;

/// The plain name of a lockable setting, for messages and Setup.
pub fn label(key: &str) -> Option<&'static str> {
    SETTINGS.iter().find(|(k, ..)| *k == key).map(|(.., l)| *l)
}

/// Every lockable setting's dotted name, in the order Setup lists them.
pub fn keys() -> impl Iterator<Item = &'static str> {
    SETTINGS.iter().map(|(k, ..)| *k)
}

/// Who to ask about the policy, from `[contact]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Contact {
    pub name: Option<String>,
    pub email: Option<String>,
    pub url: Option<String>,
}

impl Contact {
    pub fn is_empty(&self) -> bool {
        self.name.is_none() && self.email.is_none() && self.url.is_none()
    }
}

/// A key whose value was not used, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Problem {
    pub key: String,
    pub message: String,
}

/// What a policy file says, once parsed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    /// Locked settings by dotted name, each with the value as the settings
    /// store holds it (`export.file` already expanded; null for no file).
    pub locks: BTreeMap<String, serde_json::Value>,
    pub contact: Contact,
    /// Sections and keys this version of Bigman does not know, dotted.
    pub unknown: Vec<String>,
    /// Known keys whose value was refused. Those settings stay the user's
    /// choice, except the two `held_when_invalid` names, which are locked to
    /// the value that sends least.
    pub invalid: Vec<Problem>,
}

/// The settings that reduce what is sent, with the value each is held at
/// while the policy's own value for it cannot be used, and what that means
/// in words: a typo in a value meant to send less never sends more.
fn held_when_invalid(key: &str) -> Option<(&'static str, &'static str)> {
    match key {
        "export.evidence" => Some(("none", "no evidence is sent")),
        "export.min_severity" => Some(("high", "only entries rated High are sent")),
        _ => None,
    }
}

/// The account a policy is read for: `%u` and `%h` in `export.file`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub user: String,
    pub home: PathBuf,
}

impl Account {
    /// The account this process runs as, with `$HOME` as its home, as the
    /// export's default file uses.
    pub fn current() -> Account {
        let uid = unsafe { libc::geteuid() };
        Account {
            user: export::record::user_name(uid).unwrap_or_default(),
            home: crate::store::home(),
        }
    }
}

/// `%u` is the user name, `%h` the home folder, `%%` a percent sign.
fn expand(template: &str, account: &Account) -> std::result::Result<String, String> {
    let mut out = String::new();
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('u') if !account.user.is_empty() => out.push_str(&account.user),
            Some('u') => return Err("%u is used but this account's name cannot be looked up".into()),
            Some('h') if account.home.is_absolute() => out.push_str(&account.home.to_string_lossy()),
            Some('h') => return Err("%h is used but this account has no home folder set".into()),
            Some('%') => out.push('%'),
            other => {
                return Err(format!(
                    "%{} is not known; use %u for the user name, %h for the home folder or %% for a percent sign",
                    other.map(String::from).unwrap_or_default()
                ))
            }
        }
    }
    Ok(out)
}

fn type_name(v: &toml::Value) -> &'static str {
    match v {
        toml::Value::String(_) => "text",
        toml::Value::Integer(_) => "a number",
        toml::Value::Float(_) => "a decimal number",
        toml::Value::Boolean(_) => "true or false",
        toml::Value::Datetime(_) => "a date",
        toml::Value::Array(_) => "a list",
        toml::Value::Table(_) => "a section",
    }
}

/// One value as the settings store holds it, or why it cannot be used.
fn convert(
    want: Want,
    v: &toml::Value,
    account: &Account,
) -> std::result::Result<serde_json::Value, String> {
    use serde_json::Value as J;
    let wrong = |expected: &str| format!("must be {expected}, not {}", type_name(v));
    match (want, v) {
        (Want::Bool, toml::Value::Boolean(b)) => Ok(J::Bool(*b)),
        (Want::Bool, _) => Err(wrong("true or false")),
        (Want::Severity, toml::Value::String(s))
            if ["info", "review", "high"].contains(&s.as_str()) =>
        {
            Ok(J::String(s.clone()))
        }
        (Want::Severity, toml::Value::String(s)) => Err(format!(
            "must be \"info\", \"review\" or \"high\", not \"{s}\""
        )),
        (Want::Severity, _) => Err(wrong("\"info\", \"review\" or \"high\"")),
        (Want::Evidence, toml::Value::String(s)) if ["full", "none"].contains(&s.as_str()) => {
            Ok(J::String(s.clone()))
        }
        (Want::Evidence, toml::Value::String(s)) => {
            Err(format!("must be \"full\" or \"none\", not \"{s}\""))
        }
        (Want::Evidence, _) => Err(wrong("\"full\" or \"none\"")),
        (Want::Seconds, toml::Value::Integer(n))
            if (export::MIN_HEARTBEAT_SECS as i64..=export::MAX_HEARTBEAT_SECS as i64)
                .contains(n) =>
        {
            Ok(J::from(*n))
        }
        (Want::Seconds, toml::Value::Integer(n)) => Err(format!(
            "must be from {} to {} seconds, not {n}",
            export::MIN_HEARTBEAT_SECS,
            export::MAX_HEARTBEAT_SECS
        )),
        (Want::Seconds, _) => Err(wrong("a whole number of seconds")),
        (Want::File, toml::Value::Boolean(false)) => Ok(J::Null),
        (Want::File, toml::Value::String(s)) => {
            let path = expand(s, account)?;
            export::file::check_path(Path::new(&path)).map_err(|e| e.to_string())?;
            Ok(J::String(path))
        }
        (Want::File, _) => Err(wrong("a file path, or false for no file")),
    }
}

fn contact_value(v: &toml::Value) -> std::result::Result<String, String> {
    let toml::Value::String(s) = v else {
        return Err(format!("must be text, not {}", type_name(v)));
    };
    let s = s.trim();
    if s.is_empty() {
        return Err("is empty".into());
    }
    if s.chars().count() > CONTACT_MAX || s.chars().any(char::is_control) {
        return Err(format!(
            "must be one line of at most {CONTACT_MAX} characters"
        ));
    }
    Ok(s.to_string())
}

/// Parses a policy. Unknown keys and refused values are listed in the result
/// and do not stop the rest from applying; only TOML that does not parse is an
/// error.
pub fn parse(text: &str, account: &Account) -> std::result::Result<Policy, String> {
    let table: toml::Table = text
        .parse()
        .map_err(|e: toml::de::Error| format!("{}", e).trim_end().to_string())?;
    let mut policy = Policy::default();
    for (section, value) in &table {
        let known = matches!(
            section.as_str(),
            CHECKS | NOTIFICATIONS | EXPORT | "contact"
        );
        if !known {
            policy.unknown.push(section.clone());
            continue;
        }
        let Some(entries) = value.as_table() else {
            policy.invalid.push(Problem {
                key: section.clone(),
                message: format!("must be a section, [{section}], not {}", type_name(value)),
            });
            continue;
        };
        for (name, v) in entries {
            let key = format!("{section}.{name}");
            if section == "contact" {
                if !CONTACT.contains(&name.as_str()) {
                    policy.unknown.push(key);
                    continue;
                }
                match contact_value(v) {
                    Ok(s) => match name.as_str() {
                        "name" => policy.contact.name = Some(s),
                        "email" => policy.contact.email = Some(s),
                        _ => policy.contact.url = Some(s),
                    },
                    Err(message) => policy.invalid.push(Problem { key, message }),
                }
                continue;
            }
            match SETTINGS.iter().find(|(k, ..)| *k == key) {
                None => policy.unknown.push(key),
                Some((_, want, _)) => match convert(*want, v, account) {
                    Ok(value) => {
                        policy.locks.insert(key, value);
                    }
                    Err(message) => {
                        let message = match held_when_invalid(&key) {
                            Some((value, effect)) => {
                                policy.locks.insert(key.clone(), value.into());
                                format!("{message}; until this is corrected, {effect}")
                            }
                            None => message,
                        };
                        policy.invalid.push(Problem { key, message })
                    }
                },
            }
        }
    }
    policy.unknown.sort();
    policy.invalid.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(policy)
}

/// Why a policy file is not in force. The names are stable: they are
/// `policy_error` in heartbeats and policy_changed records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum PolicyError {
    /// The file or a folder above it is a symbolic link.
    Symlink,
    /// The file or a folder above it is not owned by root, or can be written
    /// by group or others.
    Untrusted,
    /// It exists but cannot be read: permissions, not a regular file, too
    /// large, or not UTF-8.
    Unreadable,
    /// It is not valid TOML.
    Invalid,
}

impl PolicyError {
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyError::Symlink => "symlink",
            PolicyError::Untrusted => "untrusted",
            PolicyError::Unreadable => "unreadable",
            PolicyError::Invalid => "invalid",
        }
    }

    /// The reason in a few words, to follow "not used because".
    pub fn reason(self) -> &'static str {
        match self {
            PolicyError::Symlink => "it is a symbolic link",
            PolicyError::Untrusted => "someone other than root could change it",
            PolicyError::Unreadable => "it cannot be read",
            PolicyError::Invalid => "it is not valid TOML",
        }
    }
}

/// Which owners make a policy file trustworthy. Root only, except for a file
/// named with `bigmand --policy-path`, which may also be the user's own and is
/// then never reported as managed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trust {
    owners: Vec<u32>,
}

impl Trust {
    pub fn root() -> Trust {
        Trust { owners: vec![0] }
    }

    /// Root or this account: for testing a policy without root.
    pub fn root_or(uid: u32) -> Trust {
        Trust {
            owners: vec![0, uid],
        }
    }

    /// Any owner and mode, and the folders above the file are not looked at:
    /// `bigman policy check --skip-ownership`, for a file still in a
    /// repository, where those folders are not the ones it is installed in.
    /// Every test of the file itself still applies: not a link, a regular
    /// file, at most `MAX_BYTES`, UTF-8.
    pub fn ownership_unchecked() -> Trust {
        Trust { owners: vec![] }
    }

    /// Sec-1's one rule for files root relies on, with these owners.
    fn check(&self, path: &Path, meta: &std::fs::Metadata) -> std::result::Result<(), String> {
        if self.owners.is_empty() {
            return Ok(());
        }
        bigman_canary_helper::trust::closed_to_others(path, meta, &self.owners)
    }
}

/// The file's bytes as read, or why it was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Missing,
    Refused(PolicyError, String),
    Text { sha256: String, text: String },
}

/// Reads a policy file the way the daemon honours it: every folder above it
/// and the file itself must pass `trust`, none may be a symbolic link, and the
/// file is checked through the same descriptor it is read from.
pub fn read(path: &Path, trust: &Trust) -> Read {
    let refuse = |e, detail: String| Read::Refused(e, detail);
    if !path.is_absolute() {
        return refuse(
            PolicyError::Unreadable,
            format!("{} is not an absolute path", path.display()),
        );
    }
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(e) if e.raw_os_error() == Some(libc::ENOTDIR) => return Read::Missing,
        _ => {}
    }
    let mut folders: Vec<&Path> = path.ancestors().skip(1).collect();
    folders.reverse();
    if trust.owners.is_empty() {
        folders.clear();
    }
    for folder in folders {
        let meta = match std::fs::symlink_metadata(folder) {
            Ok(m) => m,
            Err(e) => {
                return refuse(
                    PolicyError::Unreadable,
                    format!("{} cannot be read: {e}", folder.display()),
                )
            }
        };
        if meta.file_type().is_symlink() {
            return refuse(
                PolicyError::Symlink,
                format!("{} is a symbolic link", folder.display()),
            );
        }
        if !meta.is_dir() {
            return refuse(
                PolicyError::Unreadable,
                format!("{} is not a folder", folder.display()),
            );
        }
        if let Err(why) = trust.check(folder, &meta) {
            return refuse(PolicyError::Untrusted, why);
        }
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(path);
    let mut file = match file {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return refuse(
                PolicyError::Symlink,
                format!("{} is a symbolic link", path.display()),
            )
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read::Missing,
        Err(e) => {
            return refuse(
                PolicyError::Unreadable,
                format!(
                    "{} cannot be read by this account: {e}. It needs to be readable by everyone (mode 0644).",
                    path.display()
                ),
            )
        }
    };
    let meta = match file.metadata() {
        Ok(m) => m,
        Err(e) => {
            return refuse(
                PolicyError::Unreadable,
                format!("{} cannot be read: {e}", path.display()),
            )
        }
    };
    if !meta.is_file() {
        return refuse(
            PolicyError::Unreadable,
            format!("{} is not a regular file", path.display()),
        );
    }
    if let Err(why) = trust.check(path, &meta) {
        return refuse(PolicyError::Untrusted, why);
    }
    if meta.len() > MAX_BYTES {
        return refuse(
            PolicyError::Unreadable,
            format!(
                "{} is {} bytes; a policy is at most {MAX_BYTES}",
                path.display(),
                meta.len()
            ),
        );
    }
    let mut bytes = vec![];
    if let Err(e) = file.by_ref().take(MAX_BYTES + 1).read_to_end(&mut bytes) {
        return refuse(
            PolicyError::Unreadable,
            format!("{} cannot be read: {e}", path.display()),
        );
    }
    let sha256 = crate::store::digest(&bytes);
    match String::from_utf8(bytes) {
        Ok(text) => Read::Text { sha256, text },
        Err(_) => refuse(
            PolicyError::Unreadable,
            format!("{} is not UTF-8 text", path.display()),
        ),
    }
}

/// Where the daemon reads its policy from, and whom it trusts to own it.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    pub trust: Trust,
    pub account: Account,
    /// The policy counts as the administrator's (`managed`). Only
    /// `Source::admin` sets it, and bigmand has no way to set it for another
    /// file; the daemon's tests set it to check what a managed computer sends.
    pub admin: bool,
}

impl Source {
    /// The administrator's file, owned by root.
    pub fn admin() -> Source {
        Source {
            path: DEFAULT_PATH.into(),
            trust: Trust::root(),
            account: Account::current(),
            admin: true,
        }
    }

    /// Another file, which root or this account may own: `bigmand
    /// --policy-path`. It is enforced like the administrator's, but records
    /// name its path and never report the computer as managed.
    pub fn other(path: PathBuf) -> Source {
        Source {
            path,
            trust: Trust::root_or(unsafe { libc::geteuid() }),
            account: Account::current(),
            admin: false,
        }
    }

    /// The administrator's file read with the root-only test: the one case
    /// that counts as managed.
    pub fn is_admin(&self) -> bool {
        self.admin
    }

    /// Reads and parses the file now.
    pub fn read(&self) -> Applied {
        Applied::from_read(
            &self.path,
            self.is_admin(),
            read(&self.path, &self.trust),
            &self.account,
        )
    }
}

/// The policy as applied: what the daemon enforces, kept in the settings table
/// so every reader of settings sees the same thing and a restart can tell what
/// changed while it was stopped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Applied {
    pub path: PathBuf,
    /// Read from /etc/bigman/policy.toml with the root-only test.
    pub admin: bool,
    /// The file's SHA-256 while it is in force.
    pub sha256: Option<String>,
    pub error: Option<PolicyError>,
    /// The error in a sentence, or the TOML parser's message verbatim.
    pub detail: Option<String>,
    pub policy: Policy,
}

impl Default for Applied {
    /// No policy: the administrator's path, nothing there.
    fn default() -> Self {
        Applied {
            path: DEFAULT_PATH.into(),
            admin: true,
            sha256: None,
            error: None,
            detail: None,
            policy: Policy::default(),
        }
    }
}

impl Applied {
    pub fn from_read(path: &Path, admin: bool, read: Read, account: &Account) -> Applied {
        let base = Applied {
            path: path.to_path_buf(),
            admin,
            ..Applied::default()
        };
        match read {
            Read::Missing => base,
            Read::Refused(error, detail) => Applied {
                error: Some(error),
                detail: Some(detail),
                ..base
            },
            Read::Text { sha256, text } => match parse(&text, account) {
                Ok(policy) => Applied {
                    sha256: Some(sha256),
                    policy,
                    ..base
                },
                Err(detail) => Applied {
                    error: Some(PolicyError::Invalid),
                    detail: Some(detail),
                    ..base
                },
            },
        }
    }

    /// The file is in force (some of it may still have been ignored).
    pub fn in_force(&self) -> bool {
        self.sha256.is_some()
    }

    /// An administrator's policy is in force: what heartbeats call `managed`.
    pub fn managed(&self) -> bool {
        self.admin && self.in_force()
    }

    /// Neither in force nor refused: there is no file.
    pub fn absent(&self) -> bool {
        self.sha256.is_none() && self.error.is_none()
    }

    /// Whether going from `other` to this is worth a record. Two states with
    /// no file are the same wherever the daemon looked (heartbeats still name
    /// a path that is not the administrator's).
    pub fn same_as(&self, other: &Applied) -> bool {
        (self.absent() && other.absent()) || self == other
    }

    pub fn locks(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.policy.locks
    }

    pub fn locked(&self) -> Vec<String> {
        self.policy.locks.keys().cloned().collect()
    }

    /// The path, when it is not the administrator's: `policy_path` in records.
    pub fn other_path(&self) -> Option<String> {
        (self.path != Path::new(DEFAULT_PATH)).then(|| self.path.display().to_string())
    }

    pub fn load(db: &Db) -> Applied {
        db.setting(KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        db.set_setting(KEY, &serde_json::to_string(self)?)
    }

    pub fn status(&self) -> PolicyStatus {
        PolicyStatus {
            path: self.path.clone(),
            admin: self.admin,
            managed: self.managed(),
            in_force: self.in_force(),
            sha256: self.sha256.clone(),
            error: self.error,
            detail: self.detail.clone(),
            locks: self.policy.locks.clone(),
            contact: self.policy.contact.clone(),
            unknown: self.policy.unknown.clone(),
            invalid: self.policy.invalid.clone(),
        }
    }
}

/// The policy in force on this computer, for Setup and `bigman policy status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PolicyStatus {
    /// The file bigmand reads.
    pub path: PathBuf,
    /// It is /etc/bigman/policy.toml, read with the root-only test. False only
    /// when bigmand was started with --policy-path to try a file.
    pub admin: bool,
    /// An administrator's policy is in force.
    pub managed: bool,
    /// The file is in force, whether or not it is the administrator's.
    pub in_force: bool,
    pub sha256: Option<String>,
    /// Why a file that is there is not in force.
    pub error: Option<PolicyError>,
    pub detail: Option<String>,
    /// Locked settings by dotted name, with their locked values.
    #[ts(type = "Record<string, unknown>")]
    pub locks: BTreeMap<String, serde_json::Value>,
    pub contact: Contact,
    /// Keys this version does not know; they are ignored.
    pub unknown: Vec<String>,
    /// Keys whose value was refused. Those settings stay the user's choice,
    /// except `export.evidence` and `export.min_severity`, which are then
    /// locked to `none` and `high` (they are in `locks` too) so that a
    /// mistyped value never sends more than was meant.
    pub invalid: Vec<Problem>,
}

/// Rewrites the named fields of a settings struct through its serialized form,
/// so a field added later is lockable without touching this.
fn with_fields<T: Serialize + DeserializeOwned + Clone>(
    value: &T,
    fields: impl Iterator<Item = (String, serde_json::Value)>,
) -> T {
    let Ok(serde_json::Value::Object(mut map)) = serde_json::to_value(value) else {
        return value.clone();
    };
    for (field, v) in fields {
        if map.contains_key(&field) {
            map.insert(field, v);
        }
    }
    serde_json::from_value(serde_json::Value::Object(map)).unwrap_or_else(|_| value.clone())
}

fn in_group<'a>(
    group: &'a str,
    locks: &'a BTreeMap<String, serde_json::Value>,
) -> impl Iterator<Item = (&'a str, &'a serde_json::Value)> + 'a {
    locks.iter().filter_map(move |(k, v)| {
        k.strip_prefix(group)
            .and_then(|rest| rest.strip_prefix('.'))
            .map(|field| (field, v))
    })
}

/// The settings in effect: the user's stored choice with every locked field of
/// `group` set to the policy's value.
pub fn overlay<T: Serialize + DeserializeOwned + Clone>(
    group: &str,
    stored: &T,
    locks: &BTreeMap<String, serde_json::Value>,
) -> T {
    with_fields(
        stored,
        in_group(group, locks).map(|(f, v)| (f.to_string(), v.clone())),
    )
}

/// What to store for a request that changed only unlocked fields: the request,
/// with each locked field keeping the user's own stored value, so removing the
/// policy gives the user's choice back.
pub fn keep_stored<T: Serialize + DeserializeOwned + Clone>(
    group: &str,
    requested: &T,
    stored: &T,
    locks: &BTreeMap<String, serde_json::Value>,
) -> T {
    let Ok(serde_json::Value::Object(old)) = serde_json::to_value(stored) else {
        return requested.clone();
    };
    with_fields(
        requested,
        in_group(group, locks)
            .filter_map(|(f, _)| old.get(f).map(|v| (f.to_string(), v.clone())))
            .collect::<Vec<_>>()
            .into_iter(),
    )
}

/// Refuses a request that would change a locked setting. The whole request is
/// refused, so nothing changes when the answer is an error.
pub fn refuse(changes: &[Change], applied: &Applied) -> Result<()> {
    let hit: Vec<&str> = changes
        .iter()
        .map(|c| c.setting.as_str())
        .filter(|s| applied.locks().contains_key(*s))
        .collect();
    if hit.is_empty() {
        return Ok(());
    }
    let names: Vec<String> = hit
        .iter()
        .map(|k| format!("“{}”", label(k).unwrap_or(k)))
        .collect();
    let (names, verb) = match names.as_slice() {
        [one] => (one.clone(), "is"),
        [rest @ .., last] => (format!("{} and {last}", rest.join(", ")), "are"),
        [] => unreachable!(),
    };
    bail!(
        "{names} {verb} set by your organization and cannot be changed here ({} in {}). Nothing was changed.",
        hit.join(", "),
        applied.path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export::ExportSettings, notify::NotificationSettings, sources::Preferences};
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    fn alice() -> Account {
        Account {
            user: "alice".into(),
            home: "/home/alice".into(),
        }
    }

    const FULL: &str = r#"
[checks]
check_updates = true
watch_downloads = true
watch_projects = false

[notifications]
findings = true

[export]
journald = true
file = "/home/%u/.local/state/bigman/export/events.jsonl"
min_severity = "review"
evidence = "none"
heartbeat_secs = 600

[contact]
name = "IT Security"
email = "security@example.com"
url = "https://intranet.example/security"
"#;

    #[test]
    fn every_key_present_is_locked_to_its_value() {
        let p = parse(FULL, &alice()).unwrap();
        assert_eq!(
            p.locks,
            BTreeMap::from([
                ("checks.check_updates".into(), json!(true)),
                ("checks.watch_downloads".into(), json!(true)),
                ("checks.watch_projects".into(), json!(false)),
                ("notifications.findings".into(), json!(true)),
                ("export.journald".into(), json!(true)),
                (
                    "export.file".into(),
                    json!("/home/alice/.local/state/bigman/export/events.jsonl")
                ),
                ("export.min_severity".into(), json!("review")),
                ("export.evidence".into(), json!("none")),
                ("export.heartbeat_secs".into(), json!(600)),
            ])
        );
        assert_eq!(p.contact.name.as_deref(), Some("IT Security"));
        assert_eq!(p.contact.email.as_deref(), Some("security@example.com"));
        assert_eq!(
            p.contact.url.as_deref(),
            Some("https://intranet.example/security")
        );
        assert!(p.unknown.is_empty() && p.invalid.is_empty(), "{p:?}");
        // An empty file is a policy that locks nothing.
        assert_eq!(parse("", &alice()).unwrap(), Policy::default());
    }

    #[test]
    fn the_lockable_keys_are_exactly_the_settings_fields() {
        let fields = |v: serde_json::Value, group: &str| -> Vec<String> {
            v.as_object()
                .unwrap()
                .keys()
                .filter(|k| *k != "paused_until")
                .map(|k| format!("{group}.{k}"))
                .collect()
        };
        let mut all = fields(
            serde_json::to_value(Preferences::default()).unwrap(),
            CHECKS,
        );
        all.extend(fields(
            serde_json::to_value(NotificationSettings::default()).unwrap(),
            NOTIFICATIONS,
        ));
        all.extend(fields(
            serde_json::to_value(ExportSettings::default()).unwrap(),
            EXPORT,
        ));
        let mut known: Vec<String> = keys().map(String::from).collect();
        all.sort();
        known.sort();
        assert_eq!(all, known, "a new setting needs a policy key and a label");
    }

    /// The packaged example names every lockable key: with each commented
    /// key uncommented it parses with nothing unknown or refused and locks
    /// exactly `keys()`.
    #[test]
    fn the_packaged_example_names_every_key() {
        let example = include_str!("../../../packaging/policy.example.toml");
        let text: String = example
            .lines()
            .map(|l| match l.strip_prefix("# ") {
                Some(rest)
                    if rest.split_once(" = ").is_some_and(|(k, _)| {
                        !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                    }) =>
                {
                    rest
                }
                _ => l,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let p = parse(&text, &alice()).unwrap();
        assert!(p.unknown.is_empty(), "{:?}", p.unknown);
        assert!(p.invalid.is_empty(), "{:?}", p.invalid);
        let mut locked: Vec<&str> = p.locks.keys().map(String::as_str).collect();
        let mut all: Vec<&str> = keys().collect();
        locked.sort();
        all.sort();
        assert_eq!(
            locked, all,
            "packaging/policy.example.toml must name every key"
        );
    }

    #[test]
    fn unknown_sections_and_keys_are_listed_and_the_rest_applies() {
        let p = parse(
            "[checks]\nwatch_downloads = false\nwatch_everything = true\n[telemetry]\nsend = true\n[contact]\nphone = \"1234\"\n",
            &alice(),
        )
        .unwrap();
        assert_eq!(
            p.locks,
            BTreeMap::from([("checks.watch_downloads".into(), json!(false))])
        );
        assert_eq!(
            p.unknown,
            ["checks.watch_everything", "contact.phone", "telemetry"]
        );
        assert!(p.invalid.is_empty());
    }

    #[test]
    fn a_value_of_the_wrong_type_is_refused_and_that_setting_stays_the_users() {
        let p = parse(
            r#"
checks = true
[notifications]
findings = "yes"
[export]
journald = true
heartbeat_secs = 30
min_severity = "loud"
evidence = 1
file = "relative/events.jsonl"
[contact]
name = ""
url = 5
"#,
            &alice(),
        )
        .unwrap();
        // The two settings that send less are held at their strictest value;
        // every other refused setting stays the user's choice.
        assert_eq!(
            p.locks,
            BTreeMap::from([
                ("export.journald".into(), json!(true)),
                ("export.evidence".into(), json!("none")),
                ("export.min_severity".into(), json!("high")),
            ])
        );
        let got: Vec<(&str, &str)> = p
            .invalid
            .iter()
            .map(|i| (i.key.as_str(), i.message.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("checks", "must be a section, [checks], not true or false"),
                ("contact.name", "is empty"),
                ("contact.url", "must be text, not a number"),
                (
                    "export.evidence",
                    "must be \"full\" or \"none\", not a number; until this is corrected, no evidence is sent"
                ),
                (
                    "export.file",
                    "The export file must be an absolute path: relative/events.jsonl"
                ),
                (
                    "export.heartbeat_secs",
                    "must be from 60 to 86400 seconds, not 30"
                ),
                (
                    "export.min_severity",
                    "must be \"info\", \"review\" or \"high\", not \"loud\"; until this is corrected, only entries rated High are sent"
                ),
                ("notifications.findings", "must be true or false, not text"),
            ]
        );
    }

    #[test]
    fn a_mistyped_value_that_was_meant_to_send_less_does_not_send_more() {
        // The capital N is not a value; without the hold this policy would
        // turn the journal on and send full evidence.
        let p = parse(
            "[export]\njournald = true\nevidence = \"None\"\nmin_severity = \"High\"\n",
            &alice(),
        )
        .unwrap();
        let keys: Vec<&str> = p.invalid.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(
            keys,
            ["export.evidence", "export.min_severity"],
            "still reported as invalid"
        );
        // The employee had chosen to send everything, with evidence.
        let own = ExportSettings {
            evidence: crate::export::EvidenceMode::Full,
            min_severity: crate::model::Severity::Info,
            ..Default::default()
        };
        let effective = overlay(EXPORT, &own, &p.locks);
        assert!(effective.journald, "the valid key applies");
        assert_eq!(effective.evidence, crate::export::EvidenceMode::None);
        assert_eq!(effective.min_severity, crate::model::Severity::High);
        // A request to widen it again is refused like any locked setting.
        let applied = Applied {
            sha256: Some("ab".repeat(32)),
            policy: p,
            ..Applied::default()
        };
        let wider = ExportSettings {
            evidence: crate::export::EvidenceMode::Full,
            ..effective.clone()
        };
        assert!(refuse(
            &crate::export::changes(EXPORT, &effective, &wider),
            &applied
        )
        .is_err());
        // Corrected, the policy's own values apply and nothing is invalid.
        let fixed = parse(
            "[export]\njournald = true\nevidence = \"full\"\nmin_severity = \"review\"\n",
            &alice(),
        )
        .unwrap();
        assert!(fixed.invalid.is_empty());
        let effective = overlay(EXPORT, &own, &fixed.locks);
        assert_eq!(effective.evidence, crate::export::EvidenceMode::Full);
        assert_eq!(effective.min_severity, crate::model::Severity::Review);
        // The other export keys do not widen anything by being left to the
        // employee, so a refused value for one locks nothing.
        let p = parse(
            "[export]\njournald = \"yes\"\nfile = \"relative\"\nheartbeat_secs = 5\n",
            &alice(),
        )
        .unwrap();
        assert!(p.locks.is_empty(), "{:?}", p.locks);
        assert_eq!(p.invalid.len(), 3);
    }

    #[test]
    fn toml_that_does_not_parse_is_an_error_with_the_parsers_words() {
        let e = parse("[checks\nwatch_downloads = true\n", &alice()).unwrap_err();
        assert!(e.contains("line 1"), "{e}");
        // A key given twice is not TOML either.
        assert!(parse(
            "[checks]\nwatch_downloads = true\nwatch_downloads = false\n",
            &alice()
        )
        .is_err());
    }

    #[test]
    fn the_export_file_expands_user_and_home_and_false_means_none() {
        let p = parse("[export]\nfile = \"%h/logs/%u-100%%.jsonl\"\n", &alice()).unwrap();
        assert_eq!(
            p.locks["export.file"],
            json!("/home/alice/logs/alice-100%.jsonl")
        );
        let p = parse("[export]\nfile = false\n", &alice()).unwrap();
        assert_eq!(p.locks["export.file"], serde_json::Value::Null);
        let p = parse("[export]\nfile = \"/var/log/%x\"\n", &alice()).unwrap();
        assert!(p.invalid[0].message.starts_with("%x is not known"), "{p:?}");
        let homeless = Account {
            user: String::new(),
            home: ".".into(),
        };
        let p = parse("[export]\nfile = \"%h/x/%u\"\n", &homeless).unwrap();
        assert!(p.invalid[0].message.contains("%h"), "{p:?}");
        assert!(
            parse("[export]\nfile = true\n", &alice()).unwrap().invalid[0]
                .message
                .contains("false for no file")
        );
    }

    #[test]
    fn overlay_locks_fields_and_keep_stored_keeps_the_users_choice() {
        let locks = BTreeMap::from([
            ("checks.watch_downloads".to_string(), json!(true)),
            ("export.file".to_string(), serde_json::Value::Null),
            ("export.journald".to_string(), json!(true)),
        ]);
        let mine = Preferences {
            watch_downloads: false,
            check_updates: false,
            ..Preferences::default()
        };
        let effective = overlay(CHECKS, &mine, &locks);
        assert!(effective.watch_downloads && !effective.check_updates);
        // A request from the UI carries the locked value; storing it keeps mine.
        let requested = Preferences {
            check_updates: true,
            ..effective.clone()
        };
        let stored = keep_stored(CHECKS, &requested, &mine, &locks);
        assert!(!stored.watch_downloads && stored.check_updates);
        let export = ExportSettings {
            file: Some("/home/alice/mine.jsonl".into()),
            ..ExportSettings::default()
        };
        let e = overlay(EXPORT, &export, &locks);
        assert!(e.journald && e.file.is_none());
        // Notifications are untouched by locks of other groups.
        let n = NotificationSettings::default();
        assert_eq!(overlay(NOTIFICATIONS, &n, &locks), n);
    }

    #[test]
    fn a_change_to_a_locked_setting_is_refused_whole_with_its_name() {
        let applied = Applied {
            sha256: Some("ab".into()),
            policy: Policy {
                locks: BTreeMap::from([
                    ("export.journald".to_string(), json!(true)),
                    ("checks.watch_downloads".to_string(), json!(true)),
                ]),
                ..Policy::default()
            },
            ..Applied::default()
        };
        let on = ExportSettings {
            journald: true,
            ..ExportSettings::default()
        };
        let less = ExportSettings {
            evidence: export::EvidenceMode::None,
            ..ExportSettings::default()
        };
        let c = export::changes(EXPORT, &on, &less);
        assert_eq!(
            refuse(&c, &applied).unwrap_err().to_string(),
            "“Sending records to the system journal” is set by your organization and cannot be changed here (export.journald in /etc/bigman/policy.toml). Nothing was changed."
        );
        let unlocked = export::changes(
            EXPORT,
            &on,
            &ExportSettings {
                evidence: export::EvidenceMode::None,
                ..on.clone()
            },
        );
        assert!(refuse(&unlocked, &applied).is_ok());
        let mut both = c.clone();
        both.extend(export::changes(
            CHECKS,
            &Preferences::default(),
            &Preferences {
                watch_downloads: false,
                ..Preferences::default()
            },
        ));
        assert!(refuse(&both, &applied)
            .unwrap_err()
            .to_string()
            .starts_with("“Sending records to the system journal” and “Check new downloads” are set by your organization"));
    }

    /// A folder tree in a temporary directory, trusted as this account. It
    /// sits in $XDG_RUNTIME_DIR or $HOME, whose folders belong to root or to
    /// us and are closed to others, because /tmp (mode 1777) would fail the
    /// check on the way up, as it should.
    fn tree() -> (tempfile::TempDir, PathBuf, Trust) {
        let d = ["XDG_RUNTIME_DIR", "HOME"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .find(|p| readable_above(&p.join("x")))
            .map_or_else(
                || tempfile::tempdir().unwrap(),
                |p| tempfile::tempdir_in(p).unwrap(),
            );
        let etc = d.path().join("etc/bigman");
        std::fs::create_dir_all(&etc).unwrap();
        for p in [d.path().to_path_buf(), d.path().join("etc"), etc.clone()] {
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let file = etc.join("policy.toml");
        let me = unsafe { libc::geteuid() };
        (d, file, Trust::root_or(me))
    }

    fn write(path: &Path, text: &str, mode: u32) {
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Whether every folder above `d` passes the check with this account
    /// trusted; the tests below need that to say anything.
    fn readable_above(d: &Path) -> bool {
        let trust = Trust::root_or(unsafe { libc::geteuid() });
        d.ancestors().skip(1).all(|a| {
            std::fs::symlink_metadata(a)
                .map(|m| !m.file_type().is_symlink() && trust.check(a, &m).is_ok())
                .unwrap_or(false)
        })
    }

    #[test]
    fn a_file_owned_by_a_trusted_account_and_not_writable_by_others_is_read() {
        let (d, file, trust) = tree();
        if !readable_above(d.path()) {
            eprintln!("skipped: the temporary folder sits under a folder others can write");
            return;
        }
        assert_eq!(read(&file, &trust), Read::Missing);
        write(&file, FULL, 0o644);
        let Read::Text { sha256, text } = read(&file, &trust) else {
            panic!("{:?}", read(&file, &trust))
        };
        assert_eq!(text, FULL);
        assert_eq!(sha256, crate::store::digest(FULL.as_bytes()));
        // Root-only trust refuses the same file, naming the owner.
        let Read::Refused(PolicyError::Untrusted, why) = read(&file, &Trust::root()) else {
            panic!()
        };
        assert!(why.contains("not owned by root"), "{why}");
    }

    #[test]
    fn group_or_world_writable_files_and_folders_are_refused() {
        let (d, file, trust) = tree();
        if !readable_above(d.path()) {
            return;
        }
        write(&file, FULL, 0o664);
        let Read::Refused(PolicyError::Untrusted, why) = read(&file, &trust) else {
            panic!("{:?}", read(&file, &trust))
        };
        assert!(why.contains("its group") && why.contains("0664"), "{why}");
        write(&file, FULL, 0o644);
        let folder = file.parent().unwrap();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o757)).unwrap();
        let Read::Refused(PolicyError::Untrusted, why) = read(&file, &trust) else {
            panic!()
        };
        assert!(
            why.contains("anyone") && why.contains(&folder.display().to_string()),
            "{why}"
        );
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(read(&file, &trust), Read::Text { .. }));
    }

    #[test]
    fn symlinks_are_refused_for_the_file_and_any_folder() {
        let (d, file, trust) = tree();
        if !readable_above(d.path()) {
            return;
        }
        let real = d.path().join("real.toml");
        write(&real, FULL, 0o644);
        std::os::unix::fs::symlink(&real, &file).unwrap();
        assert!(matches!(
            read(&file, &trust),
            Read::Refused(PolicyError::Symlink, _)
        ));
        std::fs::remove_file(&file).unwrap();
        let linked = d.path().join("linked");
        std::os::unix::fs::symlink(file.parent().unwrap(), &linked).unwrap();
        write(&file, FULL, 0o644);
        let Read::Refused(PolicyError::Symlink, why) = read(&linked.join("policy.toml"), &trust)
        else {
            panic!()
        };
        assert!(why.contains("linked"), "{why}");
    }

    #[test]
    fn unreadable_odd_and_oversized_files_are_refused() {
        let (d, file, trust) = tree();
        if !readable_above(d.path()) {
            return;
        }
        std::fs::create_dir(&file).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            read(&file, &trust),
            Read::Refused(PolicyError::Unreadable, _)
        ));
        std::fs::remove_dir(&file).unwrap();
        write(&file, &"#".repeat(MAX_BYTES as usize + 1), 0o644);
        assert!(matches!(
            read(&file, &trust),
            Read::Refused(PolicyError::Unreadable, _)
        ));
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(matches!(
            read(&file, &trust),
            Read::Refused(PolicyError::Unreadable, _)
        ));
        assert!(matches!(
            read(Path::new("relative.toml"), &trust),
            Read::Refused(PolicyError::Unreadable, _)
        ));
        // Mode 0000 cannot be opened by its owner (unless the tests run as root).
        if unsafe { libc::geteuid() } != 0 {
            write(&file, FULL, 0o000);
            let Read::Refused(PolicyError::Unreadable, why) = read(&file, &trust) else {
                panic!()
            };
            assert!(why.contains("0644"), "{why}");
        }
    }

    #[test]
    fn applied_states_cover_missing_refused_invalid_and_in_force() {
        let path = Path::new(DEFAULT_PATH);
        let a = Applied::from_read(path, true, Read::Missing, &alice());
        assert!(a.absent() && !a.managed() && a.same_as(&Applied::default()));
        let refused = Applied::from_read(
            path,
            true,
            Read::Refused(PolicyError::Untrusted, "x".into()),
            &alice(),
        );
        assert!(!refused.managed() && !refused.absent() && !refused.same_as(&a));
        let bad = Applied::from_read(
            path,
            true,
            Read::Text {
                sha256: "s".into(),
                text: "[[".into(),
            },
            &alice(),
        );
        assert_eq!(bad.error, Some(PolicyError::Invalid));
        assert!(bad.sha256.is_none() && bad.locks().is_empty());
        let good = Applied::from_read(
            path,
            true,
            Read::Text {
                sha256: "s".into(),
                text: FULL.into(),
            },
            &alice(),
        );
        assert!(good.managed() && good.other_path().is_none());
        let tried = Applied::from_read(
            Path::new("/run/user/1000/p.toml"),
            false,
            Read::Text {
                sha256: "s".into(),
                text: FULL.into(),
            },
            &alice(),
        );
        assert!(
            tried.in_force() && !tried.managed(),
            "a tried file is never managed"
        );
        assert_eq!(tried.other_path().as_deref(), Some("/run/user/1000/p.toml"));
        // Nothing at another path is not a change worth a record, though it
        // is saved so heartbeats name the path.
        let elsewhere = Applied::from_read(Path::new("/x.toml"), false, Read::Missing, &alice());
        assert!(elsewhere.same_as(&a) && elsewhere != a);
    }

    #[test]
    fn the_admin_source_is_the_only_managed_one() {
        assert!(Source::admin().is_admin());
        assert!(
            !Source::other(DEFAULT_PATH.into()).is_admin(),
            "non-root owners are not the administrator"
        );
        assert!(!Source::other("/tmp/p.toml".into()).is_admin());
    }

    #[test]
    fn applied_round_trips_through_the_store_and_defaults_to_no_policy() {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(&d.path().join("bigman.db")).unwrap();
        assert_eq!(Applied::load(&db), Applied::default());
        let a = Applied::from_read(
            Path::new(DEFAULT_PATH),
            true,
            Read::Text {
                sha256: "s".into(),
                text: FULL.into(),
            },
            &alice(),
        );
        a.save(&db).unwrap();
        assert_eq!(Applied::load(&db), a);
        db.set_setting(KEY, "not json").unwrap();
        assert_eq!(Applied::load(&db), Applied::default());
    }
}
