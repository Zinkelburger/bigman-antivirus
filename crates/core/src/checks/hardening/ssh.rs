//! Your own SSH settings: `~/.ssh/config` lines that apply to every server,
//! and private keys without a passphrase. A key file is read only as far as
//! its header, which says whether it is locked; the key itself is not decoded.
use super::{
    edit::{self, Cut, Edit, Found, PutBack},
    Before, Builder, Change, Fix, Step, Work,
};
use crate::model::{Severity, SkipReason};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

pub const FORWARD: &str = "harden.ssh.forward_agent";
pub const HOST_KEYS: &str = "harden.ssh.host_keys";
pub const PASSPHRASE: &str = "harden.ssh.key_passphrase";

/// A line Bigman turned off starts with this, so its undo finds it again.
const MARK: &str = "# Turned off by Bigman: ";

/// A setting that is only worth changing when it covers every server.
struct Setting {
    rule: &'static str,
    keyword: &'static str,
    values: &'static [&'static str],
    check: &'static str,
    fine: &'static str,
    title: &'static str,
    found: &'static str,
    why: &'static str,
    tradeoff: &'static str,
}

const SETTINGS: &[Setting] = &[
    Setting {
        rule: FORWARD,
        keyword: "forwardagent",
        values: &["yes", "true"],
        check: "SSH agent forwarding",
        fine: "~/.ssh/config does not lend your SSH agent to every server.",
        title: "Stop lending your SSH keys to every server",
        found: "Your SSH settings turn on agent forwarding for every server you connect to (ForwardAgent yes).",
        why: "While you are connected, anyone who runs that server can use the keys in your SSH agent to log in elsewhere as you. They cannot copy the keys, but they do not need to.",
        tradeoff: "From a server you logged in to, you can no longer hop on to another one, or use git over SSH, with the keys on this computer. To reach a server through another, use ssh -J FIRST SECOND. To forward to one server you run yourself, add ForwardAgent yes under a Host entry for it.",
    },
    Setting {
        rule: HOST_KEYS,
        keyword: "stricthostkeychecking",
        values: &["no", "off", "false"],
        check: "SSH server identity checks",
        fine: "~/.ssh/config does not turn off the check that a server is the same one as before.",
        title: "Let SSH check that a server is the one you know",
        found: "Your SSH settings turn off the check of a server's identity for every server (StrictHostKeyChecking no).",
        why: "SSH remembers each server's key and refuses to connect when it changes. With the check off it connects anyway, so another computer on the network can pose as your server.",
        tradeoff: "SSH asks once before it connects to a new server, and refuses one whose key changed, such as a server you reinstalled, until you run ssh-keygen -R NAME. Scripts that connect to new servers need StrictHostKeyChecking accept-new, which you can set under a Host entry for them.",
    },
];

/// The `~/.ssh/config` lines that apply to every server, by rule.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Client {
    pub path: PathBuf,
    pub forward_agent: Option<Edit>,
    pub host_keys: Option<Edit>,
    /// False when Bigman cannot write the file, so it gives steps.
    pub can_change: bool,
}

/// A private key in `~/.ssh` that anyone who copies it can use.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenKey {
    pub path: PathBuf,
}

/// A line's keyword and its first argument, as ssh reads them.
fn directive(line: &str) -> Option<(String, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let rest = line[end..].trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    Some((line[..end].to_ascii_lowercase(), rest))
}

fn sets(setting: &Setting, line: &str) -> Option<bool> {
    let (keyword, rest) = directive(line)?;
    (keyword == setting.keyword).then(|| {
        let value = rest.split_whitespace().next().unwrap_or_default();
        let value = value.trim_matches('"').to_ascii_lowercase();
        setting.values.contains(&value.as_str())
    })
}

/// The lines that turn the setting on for every server: before the first
/// `Host`, or under `Host *` or `Match all`. ssh uses the first value it
/// finds, so nothing is reported when an earlier line already decides.
fn everywhere(setting: &Setting, text: &str) -> Vec<Cut> {
    let (mut all, mut at, mut out) = (true, 0, vec![]);
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        let line = raw.trim_end_matches(['\n', '\r']);
        match directive(line) {
            Some((k, rest)) if k == "host" => {
                all = rest.split_whitespace().any(|p| p.trim_matches('"') == "*")
            }
            Some((k, rest)) if k == "match" => all = rest.trim().eq_ignore_ascii_case("all"),
            _ if all => match sets(setting, line) {
                Some(true) => out.push(Cut {
                    at,
                    old: line.into(),
                    new: format!("{MARK}{line}"),
                    line: n + 1,
                }),
                Some(false) => break,
                None => {}
            },
            _ => {}
        }
        at += raw.len();
    }
    out
}

fn client(path: &Path, found: &Found) -> Client {
    let edit = |s: &Setting| match found {
        Found::Text(t) => Edit::new(path, found, everywhere(s, t)),
        _ => None,
    };
    Client {
        path: path.into(),
        forward_agent: edit(&SETTINGS[0]),
        host_keys: edit(&SETTINGS[1]),
        can_change: true,
    }
}

const KEYS_CHECK: &str = "SSH key passphrases";

pub fn gather_client(
    home: &Path,
    unread: &mut Vec<(String, SkipReason, String)>,
) -> Option<Client> {
    let path = home.join(".ssh/config");
    match edit::find(&path) {
        Found::Unreadable(why) => {
            for s in SETTINGS {
                unread.push((s.check.into(), SkipReason::Unreadable, why.clone()));
            }
            None
        }
        found => Some(Client {
            can_change: edit::can_change(&path),
            ..client(&path, &found)
        }),
    }
}

fn base64(text: &str) -> Vec<u8> {
    let (mut out, mut acc, mut bits) = (vec![], 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\n' | b'\r' => continue,
            _ => break,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// What the start of a file says about the key in it.
#[derive(Debug, PartialEq, Eq)]
enum Lock {
    NotAKey,
    Locked,
    /// No passphrase, and the file is all someone needs.
    Open,
    /// No passphrase, but the key is in a security key you touch.
    Hardware,
    Unclear,
}

/// Reads the header only. The OpenSSH format names the cipher ("none" when
/// there is no passphrase) and the public key before the private part.
fn lock(head: &str) -> Lock {
    let Some(start) = head.trim_start().strip_prefix("-----BEGIN ") else {
        return Lock::NotAKey;
    };
    let Some((kind, body)) = start.split_once("-----") else {
        return Lock::NotAKey;
    };
    match kind {
        "OPENSSH PRIVATE KEY" => {}
        "ENCRYPTED PRIVATE KEY" => return Lock::Locked,
        "PRIVATE KEY" => return Lock::Open,
        "RSA PRIVATE KEY" | "EC PRIVATE KEY" | "DSA PRIVATE KEY" => {
            return if body.trim_start().starts_with("Proc-Type: 4,ENCRYPTED") {
                Lock::Locked
            } else {
                Lock::Open
            }
        }
        _ => return Lock::NotAKey,
    }
    let bytes = base64(body.trim_start());
    let Some(mut rest) = bytes.strip_prefix(b"openssh-key-v1\0") else {
        return Lock::Unclear;
    };
    fn field<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (len, after) = rest.split_at_checked(4)?;
        let len = u32::from_be_bytes(len.try_into().ok()?) as usize;
        let (value, after) = after.split_at_checked(len)?;
        *rest = after;
        Some(value)
    }
    match field(&mut rest) {
        None => return Lock::Unclear,
        Some(b"none") => {}
        Some(_) => return Lock::Locked,
    }
    // The key derivation's name and options, how many keys, then the public
    // key: its length and its type.
    let kind = (|| {
        field(&mut rest)?;
        field(&mut rest)?;
        rest = rest.get(8..)?;
        field(&mut rest)
    })();
    match kind {
        Some(k) if k.starts_with(b"sk-") => Lock::Hardware,
        Some(_) => Lock::Open,
        None => Lock::Unclear,
    }
}

/// Enough for any header, and for an OpenSSH key up to its type, which comes
/// before the public key; the private part starts after both.
const HEAD: u64 = 150;

fn head(path: &Path) -> std::io::Result<String> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    let mut bytes = vec![];
    file.take(HEAD).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The files directly in `~/.ssh` that hold a private key.
pub(super) fn private_keys(home: &Path) -> std::io::Result<Vec<(PathBuf, u32, bool)>> {
    let entries = match fs::read_dir(home.join(".ssh")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        r => r?,
    };
    let mut out = vec![];
    for e in entries.flatten().take(500) {
        let path = e.path();
        // A FIFO or a device is never opened.
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > 64 * 1024 {
            continue;
        }
        match head(&path).map(|h| lock(&h)) {
            Ok(Lock::NotAKey) | Err(_) => {}
            Ok(l) => out.push((path, meta.mode() & 0o7777, l == Lock::Open)),
        }
    }
    out.sort();
    Ok(out)
}

pub fn gather_keys(
    home: &Path,
    unread: &mut Vec<(String, SkipReason, String)>,
) -> Option<Vec<OpenKey>> {
    match private_keys(home) {
        Ok(keys) => Some(
            keys.into_iter()
                .filter(|(_, _, open)| *open)
                .map(|(path, ..)| OpenKey { path })
                .collect(),
        ),
        Err(e) => {
            unread.push((
                KEYS_CHECK.into(),
                SkipReason::Unreadable,
                format!("{}: {e}", home.join(".ssh").display()),
            ));
            None
        }
    }
}

pub(super) fn assess(b: &mut Builder) {
    if let Some(c) = &b.inputs.ssh_client {
        for s in SETTINGS {
            let edit = if s.rule == FORWARD {
                &c.forward_agent
            } else {
                &c.host_keys
            };
            let Some(edit) = edit else {
                b.ok(s.check, s.fine);
                continue;
            };
            let lines: Vec<String> = edit
                .cuts
                .iter()
                .map(|c| format!("line {}: {}", c.line, c.old.trim()))
                .collect();
            let fix = if c.can_change {
                Fix::Bigman {
                    admin: false,
                    verb: "Turn off the line".into(),
                }
            } else {
                Fix::Manual {
                    steps: format!(
                        "Bigman cannot write {}. Put a # in front of {} there, or where that file is made from.",
                        c.path.display(),
                        lines.join(" and ")
                    ),
                }
            };
            let change = c.can_change.then(|| {
                (
                    Work::User(Change::user(vec![Step::Edit(edit.clone())])),
                    Before::Lines {
                        lines: edit.cuts.iter().map(|c| c.old.clone()).collect(),
                    },
                )
            });
            b.suggest(
                s.rule.into(),
                s.rule,
                Severity::Info,
                s.title,
                s.found.into(),
                format!("{}\n{}", c.path.display(), lines.join("\n")),
                s.why,
                s.tradeoff.into(),
                fix,
                change,
            );
            b.checked(s.check);
        }
    }
    if let Some(keys) = &b.inputs.ssh_open_keys {
        if keys.is_empty() {
            b.ok(
                KEYS_CHECK,
                "No private key in ~/.ssh is stored without a passphrase.",
            );
            return;
        }
        let many = keys.len() > 1;
        let commands: Vec<String> = keys
            .iter()
            .map(|k| {
                format!(
                    "ssh-keygen -p -f {}",
                    super::change::quote(&k.path.to_string_lossy())
                )
            })
            .collect();
        b.suggest(
            PASSPHRASE.into(),
            PASSPHRASE,
            Severity::Info,
            "Put a passphrase on your SSH keys",
            format!(
                "{} in ~/.ssh {} no passphrase, so a copy of the file is enough to log in as you.",
                if many { format!("{} private keys", keys.len()) } else { "A private key".into() },
                if many { "have" } else { "has" }
            ),
            keys.iter()
                .map(|k| k.path.display().to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            "Bad packages and editor extensions look for these files and send them away. With a passphrase, a copied key is of little use to anyone else.",
            "You type the passphrase when a key is first used; ssh-add keeps it ready until you log out. A backup job or script that uses the key with nobody there stops working, so leave such a key as it is, and let it do only that one job.".into(),
            Fix::Manual {
                steps: format!(
                    "In a terminal, and choose the passphrase when asked: {}. The key stays the same, so servers keep accepting it.",
                    commands.join(", then ")
                ),
            },
            None,
        );
        b.checked(KEYS_CHECK);
    }
}

/// The undo of a line that was turned off. Each recorded line must be one the
/// change for this rule could have turned off.
pub fn undo(rule: &str, lines: &[String], home: &Path) -> Option<Change> {
    let s = SETTINGS.iter().find(|s| s.rule == rule)?;
    let fits = |l: &String| !l.contains(['\n', '\r']) && sets(s, l) == Some(true);
    if lines.is_empty() || !lines.iter().all(fits) {
        return None;
    }
    let mut swaps: Vec<(String, String)> = lines
        .iter()
        .map(|l| (format!("{MARK}{l}"), l.clone()))
        .collect();
    swaps.sort();
    swaps.dedup();
    Some(Change::user(vec![Step::PutBack(PutBack {
        path: home.join(".ssh/config"),
        swaps,
        ..Default::default()
    })]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::hardening::{assess as review, undo_change, Inputs, Suggestion};
    use std::os::unix::fs::PermissionsExt;

    fn suggestions(text: &str) -> Vec<Suggestion> {
        let i = Inputs {
            ssh_client: Some(client(
                &crate::store::home().join(".ssh/config"),
                &Found::Text(text.into()),
            )),
            ..Default::default()
        };
        review(&i, &Default::default())
            .0
            .into_iter()
            .filter(|s| s.rule.starts_with("harden.ssh."))
            .collect()
    }

    #[test]
    fn only_lines_for_every_server_are_reported() {
        let rules = |t: &str| {
            suggestions(t)
                .into_iter()
                .map(|s| s.rule)
                .collect::<Vec<_>>()
        };
        assert_eq!(rules("ForwardAgent yes\n"), [FORWARD]);
        assert_eq!(rules("Host *\n  forwardagent=yes\n"), [FORWARD]);
        assert_eq!(rules("Host a *\n\tStrictHostKeyChecking off"), [HOST_KEYS]);
        assert_eq!(
            rules("Match all\nStrictHostKeyChecking \"no\"\nForwardAgent yes # x\n"),
            [FORWARD, HOST_KEYS]
        );
        for fine in [
            "",
            "# ForwardAgent yes\n",
            "Host bastion\n  ForwardAgent yes\n",
            "Host *.example.org\n  StrictHostKeyChecking no\n",
            "Match host a exec true\n  ForwardAgent yes\n",
            "Host *\n  StrictHostKeyChecking accept-new\n  ForwardAgent no\n",
            // ssh uses the first value it finds.
            "ForwardAgent no\nHost *\n  ForwardAgent yes\n",
        ] {
            assert!(rules(fine).is_empty(), "{fine}");
        }
    }

    #[test]
    fn the_line_is_turned_off_and_put_back_exactly() {
        let was = "Host bastion\n  ForwardAgent yes\n\nHost *\r\n  ForwardAgent yes\r\n\tForwardAgent   yes\n  User a";
        let s = suggestions(was).remove(0);
        assert_eq!(
            s.evidence.lines().skip(1).collect::<Vec<_>>(),
            ["line 5: ForwardAgent yes", "line 6: ForwardAgent   yes"]
        );
        let (Work::User(c), before) = s.change.unwrap() else {
            panic!("made as you")
        };
        let [Step::Edit(edit)] = c.steps.as_slice() else {
            panic!("{c:?}")
        };
        let now = edit.on(was).unwrap();
        // The one for a single server is left as it is.
        assert!(now.starts_with("Host bastion\n  ForwardAgent yes\n"));
        assert!(now.contains("\n# Turned off by Bigman:   ForwardAgent yes\r\n"));
        assert!(suggestions(&now).is_empty());
        let Work::User(u) = undo_change(FORWARD, &before).unwrap() else {
            panic!("made as you")
        };
        let [Step::PutBack(back)] = u.steps.as_slice() else {
            panic!("{u:?}")
        };
        assert_eq!(back.on(&now).unwrap(), was);
        assert!(back.on(was).is_err(), "nothing to put back");
    }

    #[test]
    fn an_edited_record_cannot_put_other_lines_in_the_config() {
        let lines = |l: &[&str]| Before::Lines {
            lines: l.iter().map(|s| s.to_string()).collect(),
        };
        assert!(undo_change(FORWARD, &lines(&["ForwardAgent yes"])).is_ok());
        for bad in [
            &["ProxyCommand curl example.org"][..],
            &["ForwardAgent yes\nProxyCommand x"],
            &["StrictHostKeyChecking no"],
            &["ForwardAgent no"],
            &[],
        ] {
            assert!(undo_change(FORWARD, &lines(bad)).is_err(), "{bad:?}");
        }
        assert!(undo_change(HOST_KEYS, &lines(&["StrictHostKeyChecking no"])).is_ok());
    }

    /// The start of an OpenSSH key file: cipher, key type, no key material.
    fn openssh(cipher: &str, kind: &str) -> String {
        let mut b = b"openssh-key-v1\0".to_vec();
        let mut put = |f: &[u8]| {
            b.extend((f.len() as u32).to_be_bytes());
            b.extend(f);
        };
        put(cipher.as_bytes());
        put(if cipher == "none" { b"none" } else { b"bcrypt" });
        put(b"");
        b.extend(1u32.to_be_bytes());
        b.extend(51u32.to_be_bytes());
        b.extend((kind.len() as u32).to_be_bytes());
        b.extend(kind.as_bytes());
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for c in b.chunks(3) {
            let n = c.iter().fold(0u32, |n, x| n << 8 | u32::from(*x)) << (8 * (3 - c.len()));
            for i in 0..=c.len() {
                text.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
        }
        format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{text}\n")
    }

    #[test]
    fn the_header_says_whether_a_key_has_a_passphrase() {
        assert_eq!(lock(&openssh("none", "ssh-ed25519")), Lock::Open);
        assert_eq!(lock(&openssh("aes256-ctr", "ssh-ed25519")), Lock::Locked);
        assert_eq!(
            lock(&openssh("none", "sk-ssh-ed25519@openssh.com")),
            Lock::Hardware
        );
        assert_eq!(
            lock("-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\n"),
            Lock::Locked
        );
        assert_eq!(lock("-----BEGIN RSA PRIVATE KEY-----\nMIIE"), Lock::Open);
        assert_eq!(
            lock("-----BEGIN ENCRYPTED PRIVATE KEY-----\nMIIE"),
            Lock::Locked
        );
        assert_eq!(
            lock("-----BEGIN OPENSSH PRIVATE KEY-----\n!!"),
            Lock::Unclear
        );
        assert_eq!(lock("-----BEGIN CERTIFICATE-----\nMIIE"), Lock::NotAKey);
        assert_eq!(lock("ssh-ed25519 AAAA alice"), Lock::NotAKey);
    }

    #[test]
    fn keys_without_a_passphrase_are_listed_by_name_only() {
        let d = tempfile::tempdir().unwrap();
        let mut unread = vec![];
        assert_eq!(gather_keys(d.path(), &mut unread), Some(vec![]));
        let ssh = d.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        fs::write(ssh.join("id_ed25519"), openssh("none", "ssh-ed25519")).unwrap();
        fs::write(ssh.join("id_work"), openssh("aes256-ctr", "ssh-ed25519")).unwrap();
        fs::write(ssh.join("known_hosts"), "example.org ssh-ed25519 AAAA\n").unwrap();
        let keys = gather_keys(d.path(), &mut unread).unwrap();
        assert_eq!(
            keys,
            [OpenKey {
                path: ssh.join("id_ed25519")
            }]
        );
        let i = Inputs {
            ssh_open_keys: Some(keys),
            ..Default::default()
        };
        let (s, _, _) = review(&i, &Default::default());
        let s = s.iter().find(|s| s.rule == PASSPHRASE).unwrap();
        assert!(s.change.is_none() && s.severity == Severity::Info);
        assert!(matches!(&s.fix, Fix::Manual { steps } if steps.contains("ssh-keygen -p -f")));
        assert!(!format!("{s:?}").contains("b3BlbnNza"), "{s:?}");
        // All locked: said so, and nothing suggested.
        let i = Inputs {
            ssh_open_keys: Some(vec![]),
            ..Default::default()
        };
        let (s, in_place, _) = review(&i, &Default::default());
        assert!(s.iter().all(|s| s.rule != PASSPHRASE));
        assert!(in_place.iter().any(|p| p.check == KEYS_CHECK));
        // A folder that cannot be read is not reported as fine.
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o000)).unwrap();
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(gather_keys(d.path(), &mut unread), None);
            assert_eq!(unread.len(), 1);
        }
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    }
}
