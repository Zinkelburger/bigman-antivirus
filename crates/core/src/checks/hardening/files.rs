//! `harden.files.private`: files that hold passwords, keys or what you typed,
//! and that other accounts on this computer can read. Only names and
//! permissions are reported; a settings file that may or may not hold a
//! secret is searched for the setting's name, never shown.
use super::{edit, edit::Found, run, ssh, Before, Builder, Change, Fix, Work};
use crate::model::{Severity, SkipReason};
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::MetadataExt, path::Path};

pub const RULE: &str = "harden.files.private";
const CHECK: &str = "Files with passwords, keys and shell history";

/// A file other accounts can read.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Exposed {
    /// Its path inside your home folder.
    pub file: String,
    pub mode: u32,
    /// "SSH private key", "AWS keys" ...
    pub holds: String,
}

/// (path in the home folder, what it holds, names one of which must be in it
/// for it to hold a secret; none: it always does)
const FILES: &[(&str, &str, &[&str])] = &[
    (".aws/credentials", "AWS keys", &[]),
    (".config/gcloud/credentials.db", "Google Cloud sign-in", &[]),
    (
        ".config/gcloud/access_tokens.db",
        "Google Cloud sign-in",
        &[],
    ),
    (
        ".config/gcloud/application_default_credentials.json",
        "Google Cloud sign-in",
        &[],
    ),
    (".azure/msal_token_cache.json", "Azure sign-in", &[]),
    (
        ".kube/config",
        "Kubernetes sign-in",
        &["client-key-data", "token:", "password:"],
    ),
    (".vault-token", "Vault token", &[]),
    (".terraform.d/credentials.tfrc.json", "Terraform token", &[]),
    (
        ".docker/config.json",
        "Docker registry sign-in",
        &["\"auth\"", "\"identitytoken\""],
    ),
    (
        ".config/containers/auth.json",
        "container registry sign-in",
        &["\"auth\""],
    ),
    (".config/gh/hosts.yml", "GitHub token", &["oauth_token"]),
    (".git-credentials", "Git passwords", &[]),
    (".config/git/credentials", "Git passwords", &[]),
    (".netrc", "passwords", &["password"]),
    (".pgpass", "PostgreSQL passwords", &[]),
    (".my.cnf", "MySQL password", &["password"]),
    (".npmrc", "npm token", &["_auth", "_password"]),
    (
        ".yarnrc.yml",
        "npm token",
        &["npmAuthToken", "npmAuthIdent"],
    ),
    (".pypirc", "PyPI token", &["password"]),
    (".cargo/credentials.toml", "crates.io token", &[]),
    (".gem/credentials", "RubyGems token", &[]),
    (".bash_history", "commands you typed", &[]),
    (".zsh_history", "commands you typed", &[]),
    (".local/share/fish/fish_history", "commands you typed", &[]),
    (".python_history", "commands you typed", &[]),
    (".node_repl_history", "commands you typed", &[]),
    (".psql_history", "commands you typed", &[]),
    (".mysql_history", "commands you typed", &[]),
];

/// Whether other accounts can get to the folder: every folder on the way
/// lets them through.
fn reachable(folder: &Path) -> bool {
    folder
        .ancestors()
        .all(|d| fs::metadata(d).is_ok_and(|m| m.mode() & 0o001 != 0))
}

fn holds_secret(path: &Path, names: &[&str]) -> bool {
    names.is_empty()
        || match edit::find(path) {
            Found::Text(t) => names.iter().any(|n| t.contains(n)),
            _ => false,
        }
}

pub fn gather(home: &Path, unread: &mut Vec<(String, SkipReason, String)>) -> Option<Vec<Exposed>> {
    let me = unsafe { libc::geteuid() };
    let mut out = vec![];
    let open = |path: &Path| -> Option<u32> {
        // A link is left alone: chmod would change what it points to.
        let m = fs::symlink_metadata(path).ok()?;
        (m.is_file()
            && m.uid() == me
            && m.len() > 0
            && m.mode() & 0o004 != 0
            && reachable(path.parent()?))
        .then_some(m.mode() & 0o7777)
    };
    for (file, holds, names) in FILES {
        let path = home.join(file);
        if let Some(mode) = open(&path) {
            if holds_secret(&path, names) {
                out.push(Exposed {
                    file: (*file).into(),
                    mode,
                    holds: (*holds).into(),
                });
            }
        }
    }
    match ssh::private_keys(home) {
        Ok(keys) => {
            for (path, ..) in keys {
                let name = path.file_name().and_then(|n| n.to_str());
                if let (Some(mode), Some(name)) = (open(&path), name) {
                    out.push(Exposed {
                        file: format!(".ssh/{name}"),
                        mode,
                        holds: "SSH private key".into(),
                    });
                }
            }
        }
        Err(e) => {
            unread.push((
                CHECK.into(),
                SkipReason::Unreadable,
                format!("{}: {e}", home.join(".ssh").display()),
            ));
            return None;
        }
    }
    Some(out)
}

/// A file the change could have covered: one from the list, or one directly
/// in `~/.ssh`.
fn known(file: &str) -> bool {
    FILES.iter().any(|(f, ..)| *f == file)
        || file
            .strip_prefix(".ssh/")
            .is_some_and(|n| !n.is_empty() && !n.contains('/') && n != "." && n != "..")
}

fn chmod(home: &Path, files: impl Iterator<Item = (String, u32)>) -> Change {
    Change::user(
        files
            .map(|(f, mode)| {
                run(&[
                    "chmod",
                    &format!("{mode:o}"),
                    &home.join(f).to_string_lossy(),
                ])
            })
            .collect(),
    )
}

pub(super) fn assess(b: &mut Builder) {
    let Some(files) = &b.inputs.exposed_files else {
        return;
    };
    if files.is_empty() {
        b.ok(CHECK, "Other accounts on this computer cannot read them.");
        return;
    }
    let others = b
        .inputs
        .home
        .as_ref()
        .map(|h| h.other_accounts.clone())
        .unwrap_or_default();
    let home = b
        .inputs
        .home
        .as_ref()
        .map(|h| h.path.clone())
        .unwrap_or_else(crate::store::home);
    let many = files.len() > 1;
    b.suggest(
        RULE.into(),
        RULE,
        if others.is_empty() { Severity::Info } else { Severity::Review },
        "Keep files with passwords and keys to yourself",
        format!(
            "Other accounts on this computer can read {} that {} passwords, keys or commands you typed.{}",
            if many { format!("{} files", files.len()) } else { "a file".into() },
            if many { "hold" } else { "holds" },
            if others.is_empty() { String::new() } else { format!(" Accounts that can: {}.", others.join(", ")) }
        ),
        files
            .iter()
            .map(|f| format!("~/{} ({}), mode {:o}", f.file, f.holds, f.mode & 0o777))
            .collect::<Vec<_>>()
            .join("\n"),
        "Someone else's account, or a system service that was broken into, can copy these files and use what is in them without touching your account.",
        "Nothing you run as yourself changes. If another account or a group reads one of these files on purpose, it can no longer do so.".into(),
        Fix::Bigman { admin: false, verb: "Make private".into() },
        Some((
            Work::User(chmod(&home, files.iter().map(|f| (f.file.clone(), f.mode & 0o700)))),
            Before::Modes { files: files.iter().map(|f| (f.file.clone(), f.mode)).collect() },
        )),
    );
    b.checked(CHECK);
}

pub fn undo(files: &[(String, u32)], home: &Path) -> Option<Change> {
    (!files.is_empty() && files.iter().all(|(f, mode)| known(f) && *mode <= 0o777))
        .then(|| chmod(home, files.iter().cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::hardening::{assess as review, undo_change, HomeState, Inputs, Suggestion};
    use std::os::unix::fs::PermissionsExt;

    fn put(home: &Path, file: &str, text: &str, mode: u32) {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn suggestion(files: Option<Vec<Exposed>>, others: &[&str]) -> Option<Suggestion> {
        let i = Inputs {
            exposed_files: files,
            home: Some(HomeState {
                path: crate::store::home(),
                mode: 0o700,
                other_accounts: others.iter().map(|s| s.to_string()).collect(),
            }),
            ..Default::default()
        };
        review(&i, &Default::default())
            .0
            .into_iter()
            .find(|s| s.rule == RULE)
    }

    #[test]
    fn a_file_counts_only_when_others_can_get_to_it_and_it_holds_a_secret() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        put(&home, ".aws/credentials", "[default]\n", 0o644);
        put(&home, ".npmrc", "fund=false\n", 0o644);
        put(
            &home,
            ".netrc",
            "machine example.org password not-real\n",
            0o600,
        );
        put(&home, ".bash_history", "ls\n", 0o640);
        put(
            &home,
            ".ssh/work",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n",
            0o604,
        );
        put(&home, ".ssh/config", "Host *\n", 0o644);
        let mut unread = vec![];
        // The temporary folder is closed to others, so nothing is exposed.
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(gather(&home, &mut unread), Some(vec![]));
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o711)).unwrap();
        if !reachable(d.path()) {
            return; // TMPDIR itself is private here; the rest needs an open one.
        }
        let names = |home: &Path| {
            gather(home, &mut vec![])
                .unwrap()
                .into_iter()
                .map(|f| f.file)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&home), [".aws/credentials", ".ssh/work"]);
        put(
            &home,
            ".npmrc",
            "//r.example.org/:_authToken=not-real\n",
            0o644,
        );
        assert_eq!(names(&home), [".aws/credentials", ".npmrc", ".ssh/work"]);
        // A folder on the way that is closed is enough.
        fs::set_permissions(home.join(".ssh"), fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(names(&home), [".aws/credentials", ".npmrc"]);
    }

    #[test]
    fn severity_follows_the_other_accounts_and_the_undo_restores_each_mode() {
        let files = vec![
            Exposed {
                file: ".aws/credentials".into(),
                mode: 0o644,
                holds: "AWS keys".into(),
            },
            Exposed {
                file: ".ssh/my key".into(),
                mode: 0o604,
                holds: "SSH private key".into(),
            },
        ];
        assert!(suggestion(None, &[]).is_none());
        assert!(suggestion(Some(vec![]), &["bob"]).is_none());
        let s = suggestion(Some(files.clone()), &[]).unwrap();
        assert_eq!(s.severity, Severity::Info);
        let s = suggestion(Some(files), &["bob"]).unwrap();
        assert_eq!(s.severity, Severity::Review);
        assert!(s.summary.contains("Accounts that can: bob."));
        let (Work::User(c), before) = s.change.unwrap() else {
            panic!("made as you")
        };
        let home = crate::store::home();
        let home = home.display();
        assert_eq!(
            c.describe(),
            format!("chmod 600 {home}/.aws/credentials\nchmod 600 '{home}/.ssh/my key'")
        );
        let Work::User(u) = undo_change(RULE, &before).unwrap() else {
            panic!("made as you")
        };
        assert_eq!(
            u.describe(),
            format!("chmod 644 {home}/.aws/credentials\nchmod 604 '{home}/.ssh/my key'")
        );
    }

    #[test]
    fn an_edited_record_cannot_open_other_files() {
        let modes = |f: &str, m: u32| Before::Modes {
            files: vec![(f.into(), m)],
        };
        assert!(undo_change(RULE, &modes(".netrc", 0o644)).is_ok());
        for (f, m) in [
            (".netrc", 0o4755),
            ("Documents/x", 0o644),
            ("../bob/.netrc", 0o644),
            (".ssh/../.gnupg", 0o777),
            (".ssh/..", 0o777),
            (".ssh/", 0o777),
        ] {
            assert!(undo_change(RULE, &modes(f, m)).is_err(), "{f} {m:o}");
        }
        assert!(undo_change(RULE, &Before::Modes { files: vec![] }).is_err());
    }
}
