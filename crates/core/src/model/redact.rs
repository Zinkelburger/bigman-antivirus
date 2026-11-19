//! Secrets taken out of evidence before it is stored, shown or sent anywhere.
//! Evidence is quoted verbatim by rule, so a script line that sets a token, a
//! URL with a password in it or a command line with an API key would otherwise
//! travel with the report and the timeline event into whatever they are
//! forwarded to. Each secret becomes a fixed marker that keeps its well-known
//! prefix (`ghp_`, `npm_`, `AKIA`, ...) and its length, never the value, and the
//! rest of the line stays as it was, so the evidence still shows what the
//! script does. Rules match the original text before it gets here.
//!
//! Hashes are evidence, not secrets: SHA-256 digests, git object IDs and
//! integrity strings (`sha512-...`) are left alone. There is no guess by
//! entropy; only the formats and names below are redacted.
use regex::{Captures, Regex};
use std::{borrow::Cow, sync::LazyLock};

const MARK: &str = "[redacted";

/// The marker for a secret of `len` characters, after its kept prefix.
fn marker(len: usize) -> String {
    format!("{MARK} {len} chars]")
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid redaction pattern")
}

/// Tokens with a distinctive prefix: (prefix group, whole token).
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\b(?:",
        // GitHub
        r"(?P<gh>gh[pousr]_)[A-Za-z0-9]{36,255}",
        r"|(?P<ghf>github_pat_)[A-Za-z0-9_]{22,255}",
        // GitLab
        r"|(?P<gl>gl(?:pat|dt|rt|ptt|cbt|soat|ft|imt|agent)-)[A-Za-z0-9_-]{20,255}",
        // npm, PyPI
        r"|(?P<npm>npm_)[A-Za-z0-9]{36,255}",
        r"|(?P<pypi>pypi-)[A-Za-z0-9_-]{50,}",
        // Slack tokens
        r"|(?P<slack>xox[abposr]-|xapp-)[A-Za-z0-9-]{10,255}",
        // Stripe secret and restricted keys, webhook secrets
        r"|(?P<stripe>(?:sk|rk)_(?:live|test)_|whsec_)[A-Za-z0-9]{10,255}",
        // AWS access key IDs
        r"|(?P<aws>(?:AKIA|ASIA|ABIA|ACCA))[A-Z0-9]{16}",
        // JWT: base64url header and payload, both JSON objects, and a signature
        r"|(?P<jwt>eyJ)[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        r")\b"
    ))
});

/// The secret access key that follows an AWS access key ID on the same line:
/// 40 characters of base64.
static AWS_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?P<id>(?:AKIA|ASIA|ABIA|ACCA)(?:[A-Z0-9]{16}|\[redacted [0-9]+ chars\]))(?P<gap>[^\n]{1,80}?)(?P<secret>\b[A-Za-z0-9/+]{40})(?:[^A-Za-z0-9/+=]|$)",
    )
});

/// Slack incoming webhooks: the path is the secret.
static SLACK_HOOK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?P<keep>https://hooks\.slack\.com/services/)(?P<secret>[A-Za-z0-9/_-]{20,})")
});

/// A private key block, or its start when the evidence was cut before the end.
static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?P<begin>-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----)(?P<body>(?s:.*?))(?P<end>-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)",
    )
});

/// Credentials in a URL: `scheme://user:password@host` keeps the user name;
/// a user name alone is kept unless it is long enough to be a token.
static USERINFO: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?P<scheme>\b[A-Za-z][A-Za-z0-9+.-]*://)(?P<user>[^/@:\s?#\[\]]*)(?::(?P<password>[^/@\s?#]*))?@",
    )
});

/// Query parameters that carry credentials or signatures.
static QUERY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)(?P<keep>[?&;](?:access_token|refresh_token|id_token|token|auth|authorization|api_key|apikey|api-key|key|secret|client_secret|password|passwd|pwd|private_token|sig|signature|x-amz-signature|x-amz-credential|x-amz-security-token|x-goog-signature|x-goog-credential)=)(?P<secret>[^&#\s'\x22<>]+)",
    )
});

/// HTTP headers whose value is a credential.
static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)(?P<keep>\b(?:authorization|proxy-authorization|x-api-key|x-auth-token|private-token|cookie)\s*:\s*(?:(?:bearer|basic|token|digest|negotiate)\s+)?)(?P<secret>[^\s'\x22]+)",
    )
});

/// `Bearer <token>` anywhere else, such as in a curl argument split across words.
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?P<keep>\b[Bb]earer\s+)(?P<secret>[A-Za-z0-9._~+/=-]{16,})"));

/// `NAME=value` and `name: value` where the name says it is a secret.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(?P<keep>(?:^|[^A-Za-z0-9_])["']?(?P<name>[A-Za-z0-9_.-]*(?:secret|token|passw(?:or)?d|api[_-]?key|access[_-]?key|private[_-]?key|credentials?)[A-Za-z0-9_.-]*|(?:[A-Za-z0-9]+[_.-])*key(?:[_.-][A-Za-z0-9]+)*)["']?\s*(?:=|:)\s*["']?)(?P<secret>[^\s"'&;|`,)}\]]+)"#,
    )
});

/// `--token VALUE`, `--password=VALUE` on a command line.
static FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(?P<keep>\s--?(?:token|password|passwd|api-key|apikey|secret|auth-token|access-token|client-secret)(?:=|\s+)["']?)(?P<secret>[^\s"']+)"#,
    )
});

/// `-u user:password` and `--user=user:password` (curl, wget and others): the
/// password, not the user name.
static USER_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"(?P<keep>\s(?:-u|--user|--proxy-user)(?:=|\s+)["']?[^\s:"']+:)(?P<secret>[^\s"']+)"#)
});

/// Values that look like a secret's place but are not one: a variable the
/// script reads, a template, a placeholder or a switch.
fn placeholder(value: &str) -> bool {
    value.contains(MARK)
        || value.starts_with(['$', '%', '<', '{', '('])
        // A relative path to a key file says where it is, not what it holds.
        || ["~/", "./", "../"].iter().any(|p| value.starts_with(p))
        || matches!(
            value.to_ascii_lowercase().as_str(),
            "true"
                | "false"
                | "null"
                | "none"
                | "nil"
                | "yes"
                | "no"
                | "on"
                | "off"
                | "0"
                | "1"
                | "required"
                | "optional"
                | "string"
                | "env"
                | "file"
                | "prompt"
                | "stdin"
        )
}

/// `text` with every secret the patterns recognise replaced by its marker.
pub fn redact(text: &str) -> Cow<'_, str> {
    // Cheap test first: nothing to do for most evidence.
    if !maybe_secret(text) {
        return Cow::Borrowed(text);
    }
    let mut s = text.to_string();
    s = PRIVATE_KEY
        .replace_all(&s, |c: &Captures| {
            let body = &c["body"];
            format!(
                "{}{}{}",
                &c["begin"],
                marker(body.chars().count()),
                &c["end"]
            )
        })
        .into_owned();
    s = AWS_SECRET
        .replace_all(&s, |c: &Captures| {
            let tail = &c[0][c["id"].len() + c["gap"].len() + c["secret"].len()..];
            format!("{}{}{}{tail}", &c["id"], &c["gap"], marker(40))
        })
        .into_owned();
    s = TOKENS
        .replace_all(&s, |c: &Captures| {
            let whole = &c[0];
            let prefix = [
                "gh", "ghf", "gl", "npm", "pypi", "slack", "stripe", "aws", "jwt",
            ]
            .iter()
            .find_map(|g| c.name(g))
            .map_or("", |m| m.as_str());
            format!("{prefix}{}", marker(whole.chars().count()))
        })
        .into_owned();
    s = SLACK_HOOK
        .replace_all(&s, |c: &Captures| {
            format!("{}{}", &c["keep"], marker(c["secret"].chars().count()))
        })
        .into_owned();
    s = USERINFO
        .replace_all(&s, |c: &Captures| {
            let user = c.name("user").map_or("", |m| m.as_str());
            match c.name("password") {
                Some(p) if !p.as_str().is_empty() && !p.as_str().contains(MARK) => format!(
                    "{}{user}:{}@",
                    &c["scheme"],
                    marker(p.as_str().chars().count())
                ),
                None if user.len() >= 20 && !user.contains(MARK) => {
                    format!("{}{}@", &c["scheme"], marker(user.chars().count()))
                }
                _ => c[0].to_string(),
            }
        })
        .into_owned();
    for pattern in [&*QUERY, &*HEADER, &*BEARER, &*ASSIGNED, &*FLAG, &*USER_FLAG] {
        s = pattern
            .replace_all(&s, |c: &Captures| {
                let secret = &c["secret"];
                if placeholder(secret) {
                    c[0].to_string()
                } else {
                    format!("{}{}", &c["keep"], marker(secret.chars().count()))
                }
            })
            .into_owned();
    }
    if s == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(s)
    }
}

/// Whether any pattern could apply, from fixed substrings, so text without a
/// sign of a secret is not run through every pattern.
fn maybe_secret(text: &str) -> bool {
    static HINTS: LazyLock<regex::RegexSet> = LazyLock::new(|| {
        regex::RegexSet::new([
            r"(?i)secret|token|passw|pwd|key|credential|auth|bearer|cookie|sig|\s-u\s|--user|--proxy-user",
            r"gh[pousr]_|github_pat_|gl[a-z]+-|npm_|pypi-|xox|xapp-|_live_|_test_|whsec_|AKIA|ASIA|ABIA|ACCA|eyJ|PRIVATE KEY|hooks\.slack",
            r"://[^/\s]*@",
        ])
        .expect("valid hints")
    });
    HINTS.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> String {
        redact(s).into_owned()
    }

    #[test]
    fn script_lines_keep_their_shape_and_lose_the_value() {
        assert_eq!(
            r("Line 3: export NPM_TOKEN=npm_abcdefghijklmnopqrstuvwxyz0123456789"),
            "Line 3: export NPM_TOKEN=npm_[redacted 40 chars]"
        );
        assert_eq!(
            r("Line 4: export AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            "Line 4: export AWS_SECRET_ACCESS_KEY=[redacted 40 chars]"
        );
        assert_eq!(
            r("DB_PASSWORD='hunter2hunter2'"),
            "DB_PASSWORD='[redacted 14 chars]'"
        );
        assert_eq!(r("password: s3cr3t-value"), "password: [redacted 12 chars]");
        assert_eq!(
            r(r#"{"api_key": "abcd1234efgh5678"}"#),
            r#"{"api_key": "[redacted 16 chars]"}"#
        );
        assert_eq!(
            r("mysql --password=hunter2hunter2 -u root"),
            "mysql --password=[redacted 14 chars] -u root"
        );
        assert_eq!(
            r("curl -u admin:hunter2pass https://x.example/"),
            "curl -u admin:[redacted 11 chars] https://x.example/"
        );
    }

    #[test]
    fn well_known_token_formats_keep_their_prefix() {
        let gh = format!("ghp_{}", "a".repeat(36));
        assert_eq!(
            r(&format!("token {gh} end")),
            "token ghp_[redacted 40 chars] end"
        );
        let pat = format!("github_pat_{}", "B".repeat(60));
        assert_eq!(r(&pat), "github_pat_[redacted 71 chars]");
        assert_eq!(r("glpat-abcdefghij0123456789"), "glpat-[redacted 26 chars]");
        let pypi = format!("pypi-AgEIcHlwaS5vcmc{}", "x".repeat(60));
        assert!(r(&pypi).starts_with("pypi-[redacted"));
        assert_eq!(r("xoxb-1234567890-abcdefghij"), "xoxb-[redacted 26 chars]");
        assert_eq!(
            r("sk_live_abcdefghij1234567890"),
            "sk_live_[redacted 28 chars]"
        );
        assert_eq!(
            r("key AKIAIOSFODNN7EXAMPLE secret wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"),
            "key AKIA[redacted 20 chars] secret [redacted 40 chars]"
        );
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert_eq!(r(jwt), format!("eyJ[redacted {} chars]", jwt.len()));
        assert_eq!(
            r("https://hooks.slack.com/services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXXXXXX"),
            "https://hooks.slack.com/services/[redacted 44 chars]"
        );
    }

    #[test]
    fn urls_lose_credentials_and_signed_parameters() {
        assert_eq!(
            r("git+https://x-access-token:ghs_abcdefghijklmnopqrstuvwxyz0123456789@github.com/o/r.git"),
            "git+https://x-access-token:ghs_[redacted 40 chars]@github.com/o/r.git"
        );
        assert_eq!(
            r("https://user:pa55word@example.org/x"),
            "https://user:[redacted 8 chars]@example.org/x"
        );
        assert_eq!(
            r("https://abcdefghijklmnopqrstuvwxyz@example.org/x"),
            "https://[redacted 26 chars]@example.org/x"
        );
        // A plain user name is not a secret.
        assert_eq!(
            r("ssh://git@github.com/o/r.git"),
            "ssh://git@github.com/o/r.git"
        );
        assert_eq!(
            r("https://bucket.s3.amazonaws.com/f.tgz?X-Amz-Credential=AKID%2F20260101&X-Amz-Signature=0123abcd&x=1"),
            "https://bucket.s3.amazonaws.com/f.tgz?X-Amz-Credential=[redacted 15 chars]&X-Amz-Signature=[redacted 8 chars]&x=1"
        );
        assert_eq!(
            r("https://example.org/dl?token=abc123&name=tool"),
            "https://example.org/dl?token=[redacted 6 chars]&name=tool"
        );
    }

    #[test]
    fn headers_and_bearer_tokens() {
        assert_eq!(
            r(r#"curl -H "Authorization: Bearer abcdef0123456789xyz" https://api.example.org"#),
            r#"curl -H "Authorization: Bearer [redacted 19 chars]" https://api.example.org"#
        );
        assert_eq!(
            r("Authorization: Basic dXNlcjpwYXNzd29yZA=="),
            "Authorization: Basic [redacted 20 chars]"
        );
        assert_eq!(
            r("PRIVATE-TOKEN: abcdefghij"),
            "PRIVATE-TOKEN: [redacted 10 chars]"
        );
    }

    #[test]
    fn private_key_blocks_keep_their_markers() {
        assert_eq!(
            r("-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk=\n-----END OPENSSH PRIVATE KEY-----"),
            "-----BEGIN OPENSSH PRIVATE KEY-----[redacted 18 chars]-----END OPENSSH PRIVATE KEY-----"
        );
        // Cut short, as evidence often is.
        assert_eq!(
            r("line 1: -----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA"),
            "line 1: -----BEGIN RSA PRIVATE KEY-----[redacted 17 chars]"
        );
    }

    #[test]
    fn hashes_and_what_scripts_read_survive() {
        for kept in [
            "SHA-256: 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            "sha256sums=('9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08')",
            "Commit 3b18e512dba79e4c8300dd08aeb37f8e728b8dad",
            r#""integrity": "sha512-z4PhNX7vuL3xVChQ1m2AB9Yg5AULVxXcg/SpIdNs6c5H0NE8XYXysP+DGNKHfuwvY7kxvUdBeoGlODJ6+SfaPg==""#,
            "checksum = \"6f2d8a2bd7c4a3e7f05fc1d8e5f3c4a1b2c3d4e5f60718293a4b5c6d7e8f9012\"",
            "export NPM_TOKEN=$NPM_TOKEN",
            "SSH_KEY=~/.ssh/id_ed25519 GIT_SSH_KEY=./deploy_key",
            "TOKEN=\"${GITHUB_TOKEN}\"",
            "curl -H \"Authorization: Bearer $TOKEN\" https://api.example.org",
            "key: ${{ runner.os }}-node-${{ hashFiles('**/package-lock.json') }}",
            "monkey=banana keyboard=us",
            "resolved \"https://registry.yarnpkg.com/left-pad/-/left-pad-1.3.0.tgz#5b8a3a7765dfe001261dde915589e782f8c94d1e\"",
            "user@example.org wrote this",
            "Line 2: curl -fsSL https://get.example.org/install.sh | sh",
            "/home/u/.ssh/id_ed25519 was read",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn redaction_is_deterministic_and_idempotent() {
        let text = "export NPM_TOKEN=npm_abcdefghijklmnopqrstuvwxyz0123456789\nhttps://u:p4ss@h/x?token=abc";
        let once = r(text);
        assert_eq!(once, r(text));
        assert_eq!(r(&once), once);
    }
}
