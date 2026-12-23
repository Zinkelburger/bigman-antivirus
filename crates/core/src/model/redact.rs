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
        r"\b(?:(?:",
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
        // Hugging Face
        r"|(?P<hf>hf_)[A-Za-z0-9]{30,255}",
        // DigitalOcean, Shopify, Linear, Grafana service accounts, Sentry
        // user tokens, Postman, Databricks
        r"|(?P<do>do[opr]_v1_)[a-f0-9]{64}",
        r"|(?P<shop>shp(?:at|ca|pa|ss)_)[a-fA-F0-9]{32}",
        r"|(?P<linear>lin_api_)[A-Za-z0-9]{40}",
        r"|(?P<glsa>glsa_)[A-Za-z0-9]{32}_[A-Fa-f0-9]{8}",
        r"|(?P<sntryu>sntryu_)[a-f0-9]{64}",
        r"|(?P<pmak>PMAK-)[a-f0-9]{24}-[a-f0-9]{34}",
        r"|(?P<dapi>dapi)[a-f0-9]{32}(?:-[0-9]+)?",
        r")\b",
        // The ones below may end in `-` or `_`, where `\b` would not hold.
        // Anthropic, then OpenAI and the services that copied its `sk-` (a
        // key has digits; `redact` leaves a match without one, so names such
        // as `sk-learn-…` stay).
        r"|(?P<ant>sk-ant-)[A-Za-z0-9_-]{20,255}",
        r"|(?P<sk>sk-(?:proj-|svcacct-|admin-)?)[A-Za-z0-9_-]{20,255}",
        // Google API keys
        r"|(?P<goog>AIza)[A-Za-z0-9_-]{35}",
        // SendGrid
        r"|(?P<sg>SG\.)[A-Za-z0-9_-]{16,64}\.[A-Za-z0-9_-]{16,64}",
        // Docker Hub personal access tokens
        r"|(?P<dckr>dckr_pat_)[A-Za-z0-9_-]{20,255}",
        // age identities
        r"|(?P<age>AGE-SECRET-KEY-1)[A-Z0-9]{50,}",
        // HashiCorp Vault, Tailscale, Doppler, 1Password service accounts,
        // Sentry organization tokens
        r"|(?P<vault>hv[sbr]\.)[A-Za-z0-9_-]{24,}",
        r"|(?P<ts>tskey-)[A-Za-z0-9_-]{20,}",
        r"|(?P<doppler>dp\.(?:st|pt|ct|sa|scim|audit)\.)[A-Za-z0-9_.-]{20,}",
        r"|(?P<ops>ops_)eyJ[A-Za-z0-9+/=_-]{40,}",
        r"|(?P<sntrys>sntrys_)eyJ[A-Za-z0-9+/=_-]{40,}",
        r")"
    ))
});

/// The prefix groups of `TOKENS`.
const TOKEN_PREFIXES: [&str; 28] = [
    "gh", "ghf", "gl", "npm", "pypi", "slack", "stripe", "aws", "jwt", "hf", "do", "shop",
    "linear", "glsa", "sntryu", "pmak", "dapi", "ant", "sk", "goog", "sg", "dckr", "age", "vault",
    "ts", "doppler", "ops", "sntrys",
];

/// The secret access key that follows an AWS access key ID on the same line:
/// 40 characters of base64.
static AWS_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?P<id>(?:AKIA|ASIA|ABIA|ACCA)(?:[A-Z0-9]{16}|\[redacted [0-9]+ chars\]))(?P<gap>[^\n]{1,80}?)(?P<secret>\b[A-Za-z0-9/+]{40})(?:[^A-Za-z0-9/+=]|$)",
    )
});

/// URLs whose path is the secret: Slack and Discord webhooks, and a Telegram
/// bot's token after its public number.
static PATH_SECRETS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        re(r"(?P<keep>https://hooks\.slack\.com/services/)(?P<secret>[A-Za-z0-9/_-]{20,})"),
        re(
            r"(?P<keep>https://(?:(?:ptb|canary)\.)?discord(?:app)?\.com/api/webhooks/[0-9]+/)(?P<secret>[A-Za-z0-9_-]{20,})",
        ),
        re(r"(?P<keep>\bapi\.telegram\.org/(?:file/)?bot[0-9]+:)(?P<secret>[A-Za-z0-9_-]{20,})"),
    ]
});

/// A line break as evidence holds it: a real one, or the `\n`, `\r` or
/// `\u{d}` that a key pasted into JSON, or escaped on its way here, has instead.
const BREAK: &str = r"(?:\n|\\n|\\r|\\u\{d\})";
/// One line of a private key's body: base64, or a header such as
/// `Proc-Type: 4,ENCRYPTED`, after an optional `Line 4: ` from a rule's quote.
const KEY_LINE: &str = r"[ \t]*(?:[Ll]ine [0-9]+: )?(?:(?:Proc-Type|DEK-Info|Version|Comment|Hash|Charset): [^\n\\]*|[A-Za-z0-9+/=]*)[ \t]*";

/// A private key block. With its END marker, everything between the two
/// (never across another marker: no run of five hyphens). Without one, as in
/// evidence cut short, only what can be key material: lines of base64 and PEM
/// headers, up to the first line that is neither, so the rest of the evidence
/// stays readable. A last line the cut left unfinished counts when it ends
/// the text or is at least 16 characters of base64.
static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r"(?P<begin>-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----)(?:(?P<body>(?:[^-]|-{{1,4}}[^-])*?)(?P<end>-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----)|(?P<cut>(?:{KEY_LINE}{BREAK})*(?:{KEY_LINE}\z|[ \t]*(?:[Ll]ine [0-9]+: )?[A-Za-z0-9+/=]{{16,}})?))"
    ))
});

/// Credentials in a URL: `scheme://user:password@host` keeps the user name;
/// a user name alone is kept unless it is long enough to be a token. The
/// password runs to the last `@` before the path, as URL parsers read it, so
/// one with an `@` in it is not cut at the first.
static USERINFO: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?P<scheme>\b[A-Za-z][A-Za-z0-9+.-]*://)(?P<user>[^/@:\s?#\[\]]*)(?::(?P<password>[^/\s?#]*))?@",
    )
});

/// Query parameters that carry credentials or signatures.
static QUERY: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)(?P<keep>[?&;](?:access_token|refresh_token|id_token|token|auth|authorization|api_key|apikey|api-key|key|secret|client_secret|password|passwd|pwd|private_token|sig|signature|x-amz-signature|x-amz-credential|x-amz-security-token|x-goog-signature|x-goog-credential)=)(?P<secret>[^&#\s'\x22<>]+)",
    )
});

/// The inside of a quoted value: up to the quote that closes it (an escaped
/// quote does not) or, when the line was cut first, the end of the line.
const IN_DOUBLE: &str = r#"(?:[^"\\\n]|\\[^\n])*"#;
const IN_SINGLE: &str = r"(?:[^'\\\n]|\\[^\n])*";

/// A value after a name or flag: quoted, to its closing quote; otherwise one
/// word, `bare`. The groups are `dq`, `sq` and `secret`.
fn value(bare: &str) -> String {
    format!(r#"(?:"(?P<dq>{IN_DOUBLE})|'(?P<sq>{IN_SINGLE})|(?P<secret>{bare}))"#)
}

/// HTTP headers whose whole value is the credential: `Cookie: a=1; b=2`,
/// `Authorization: Digest username="u", response="…"`. The value runs to the
/// end of the line, or to the quote that closes the one the header is in
/// (`-H "Cookie: a=1; b=2"`) or that it opened itself (`"Cookie": "a=1; b=2"`).
static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    let name = "(?:authorization|proxy-authorization|cookie|set-cookie)";
    let scheme = r"(?:(?:bearer|basic|token|digest|negotiate)\s+)?";
    re(&[
        "(?i)(?:".to_string(),
        format!(r#""{name}\s*:\s*{scheme}(?P<v1>[^\s"][^"\n]*)"#),
        format!(r#"|'{name}\s*:\s*{scheme}(?P<v2>[^\s'][^'\n]*)"#),
        format!(r#"|\b{name}["']?\s*:\s*"{scheme}(?P<v3>{IN_DOUBLE})"#),
        format!(r#"|\b{name}["']?\s*:\s*'{scheme}(?P<v4>{IN_SINGLE})"#),
        format!(r#"|\b{name}\s*:\s*{scheme}(?P<v5>[^\s"'][^\n]*)"#),
        ")".to_string(),
    ]
    .concat())
});

/// HTTP headers whose value is one token.
static TOKEN_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)(?P<keep>\b(?:x-api-key|x-auth-token|private-token)\s*:\s*)(?P<secret>[^\s'\x22]+)")
});

/// `Bearer <token>` anywhere else, such as in a curl argument split across words.
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?P<keep>\b[Bb]earer\s+)(?P<secret>[A-Za-z0-9._~+/=-]{16,})"));

/// `NAME=value` and `name: value` where the name says it is a secret: it
/// contains secret, token, password, passphrase, an API, access, account or
/// private key or credentials; or has `key` as a word of its own; or ends in
/// the word `pass` or `pwd` after another (`DB_PASS`, `MYSQL_PWD`). A bare
/// `pwd` or `pass` is not matched: `PWD=/home/you` is the shell's working
/// directory.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)(?:^|[^A-Za-z0-9_])["']?(?P<name>[A-Za-z0-9_.-]*(?:secret|token|passw(?:or)?d|passphrase|api[_-]?key|access[_-]?key|account[_-]?key|private[_-]?key|credentials?)[A-Za-z0-9_.-]*|(?:[A-Za-z0-9]+[_.-])*key(?:[_.-][A-Za-z0-9]+)*|(?:[A-Za-z0-9]+[_.-])+(?:pass|pwd))["']?\s*(?:=|:)\s*{}"#,
        value(r#"[^\s"'&;|`,)}\]]+"#)
    ))
});

/// `--token VALUE`, `--password=VALUE`, `--db-password VALUE`,
/// `--github-token VALUE`, `--private-key VALUE` on a command line: a long
/// flag whose last word says it is a secret (a key only as a private,
/// account, auth or master key: `--key` alone is usually a file). A flag with
/// a word after that one (`--token-file`, `--password-stdin`) names where the
/// secret is, and is left alone; so is one that asks for or refuses a secret
/// instead of carrying it (`--ask-vault-pass`, `--no-password`; see
/// `SWITCH_WORDS`).
static FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)\s(?:--(?P<pre>(?:[a-z0-9]+[-_])*)(?:token|password|passwd|passphrase|pass|pwd|api[-_]?key|secret|secret[-_]key|access[-_]key|(?:private|account|auth|master)[-_]?key)|-(?:token|password|passwd|passphrase|api-key|apikey|secret|auth-token|access-token|client-secret))(?:=|(?P<sp>\s+)){}"#,
        value(r#"[^\s"']+"#)
    ))
});

/// A secret setting given as the word after its name to a `config` or
/// `configure` command: `aws configure set aws_secret_access_key VALUE`,
/// `git config github.token VALUE`, `yarn config set npmAuthToken VALUE`.
/// The name ends in token, password, secret or passphrase, or in `key` as a
/// word of its own (`user.signingkey` names a key, it is not one). A flag is
/// not a setting's name (`--config FILE ... --tls-key FILE` is common), nor
/// is a key file (`server.key`, `~/.ssh/deploy_key`): a `key` name has no
/// `.key` ending and no `/`.
static CONFIG_SET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)\bconfig(?:ure)?\b[^\n|;&]*?\s(?:(?:[A-Za-z0-9_.:/][A-Za-z0-9_.:/-]*)?(?:token|passw(?:or)?d|secret|passphrase)|[A-Za-z0-9_.:][A-Za-z0-9_.:-]*[_-]key)\s+{}"#,
        value(r#"[^\s"'-][^\s"']*"#)
    ))
});

/// `-u user:password` and `--user=user:password` (curl, wget and others): the
/// password, not the user name, which may be empty (`-u :TOKEN`).
static USER_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"\s(?:-u|--user|--proxy-user)(?:=|\s+)(?:"(?P<u1>[^\s:"']*):(?P<dq>{IN_DOUBLE})|'(?P<u2>[^\s:"']*):(?P<sq>{IN_SINGLE})|(?P<u3>[^\s:"']*):(?P<secret>[^\s"']+))"#
    ))
});

/// curl's attached form, `-uuser:password`.
static CURL_USER: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"\bcurl\b[^\n|;&]*?\s-u(?P<u3>[A-Za-z][^\s:"'=]*):(?P<secret>[^\s"']+)"#)
});

/// openssl's `-pass pass:VALUE`, `-passin` and `-passout`.
static OPENSSL_PASS: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\s-pass(?:in|out)?\s+["']?pass:(?P<secret>[^\s"']+)"#));

/// A password given to a command whose `-p` (or `-a`, `-w`, `-P`) is one:
/// `sshpass -p`, `docker login -p` and other registry and cloud logins, the
/// MySQL and MariaDB clients' attached `-pVALUE`, `redis-cli -a`, the LDAP
/// tools' `-w`, `unzip -P` and 7-Zip's `-pVALUE`, the MongoDB tools' `-p`,
/// `sqlcmd -P` and `gh secret set --body`. Only
/// within one command (not past `|`, `;` or `&`), and never a bare `-p`,
/// which is a port, a path or a prompt everywhere else.
static COMMAND_PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    re(&[
        "(?:",
        r"\bsshpass\b[^\n|;&]*?\s-p\s*",
        r"|\b(?:docker|podman|nerdctl|buildah|skopeo|helm|oras|crane|oc|az|cf)\b[^\n|;&]*?\slogin\s(?:[^\n|;&]*?\s)?-p\s+",
        r"|\b(?:mysql|mysqldump|mysqladmin|mysqlsh|mariadb|mariadb-dump|mariadb-admin)\b[^\n|;&]*?\s-p",
        r"|\bredis-cli\b[^\n|;&]*?\s-a\s+",
        r"|\bldap(?:search|modify|add|delete|whoami|passwd|compare)\b[^\n|;&]*?\s-w\s+",
        r"|\b(?:unzip|zip)\b[^\n|;&]*?\s-P\s+",
        r"|\b7z[ar]?\b[^\n|;&]*?\s-p",
        r"|\b(?:mongosh|mongo|mongodump|mongorestore|mongoexport|mongoimport|mongostat|mongotop|mongofiles)\b[^\n|;&]*?\s-p\s+",
        r"|\b(?:sqlcmd|bcp)\b[^\n|;&]*?\s-P\s+",
        r"|\bgh\s+secret\s+set\b[^\n|;&]*?\s(?:--body|-b)(?:=|\s+)",
        ")",
        &value(r#"[^\s"'-][^\s"']*"#),
    ]
    .concat())
});

/// One `ssh-keygen` command, in which both `-P` (the old passphrase) and `-N`
/// (the new one) are redacted, by `KEYGEN_PASS`.
static SSH_KEYGEN: LazyLock<Regex> = LazyLock::new(|| re(r"\bssh-keygen\b[^\n|;&]*"));
static KEYGEN_PASS: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r#"\s-[PN]\s*{}"#, value(r#"[^\s"'-][^\s"']*"#))));

/// Words before the secret word that make a long flag a switch: what follows
/// `--no-password` or `--ask-become-pass` is the next argument, not a secret.
const SWITCH_WORDS: [&str; 12] = [
    "no", "without", "skip", "ask", "prompt", "disable", "enable", "require", "show", "hide",
    "generate", "reset",
];

static MARKED: LazyLock<Regex> = LazyLock::new(|| re(r"\[redacted [0-9]+ chars\]"));

/// Whether an earlier pattern already dealt with this value: it holds a marker
/// and no further words. A marker followed by more (`"ghp_[…] and the rest"`)
/// is not done, so the caller redacts the whole value.
fn already(value: &str) -> bool {
    value.contains(MARK) && !MARKED.replace_all(value, "").contains(char::is_whitespace)
}

/// Values that look like a secret's place but are not one: a variable the
/// script reads, a template, a placeholder or a switch.
fn placeholder(value: &str) -> bool {
    already(value)
        || value.starts_with(['$', '%', '<', '{', '('])
        // A relative path to a key file says where it is, not what it holds.
        || ["~/", "./", "../"].iter().any(|p| value.starts_with(p))
        // "Read it from there", as openssl and others take it.
        || ["env:", "file:", "fd:"].iter().any(|p| value.starts_with(p))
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

/// A group a pattern's secret can be in and, for a quoted value, its quote.
type Group = (&'static str, Option<char>);

/// The groups `value` puts a secret in, whichever took part in the match.
const VALUE: [Group; 3] = [("dq", Some('"')), ("sq", Some('\'')), ("secret", None)];
const BARE: [Group; 1] = [("secret", None)];

/// For every byte of `text`, whether an odd number of unescaped `"` (bit 1)
/// and `'` (bit 2) came before it on its line: inside a string, that is, so
/// that the next such quote closes one rather than opening a value.
fn inside_quotes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let (mut state, mut escaped) = (0u8, false);
    for b in text.bytes() {
        out.push(state);
        match b {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'\n' => state = 0,
            b'"' => state ^= 1,
            b'\'' => state ^= 2,
            _ => {}
        }
    }
    out
}

/// Every match of `pattern` with its secret (the first of `groups` that took
/// part) replaced by a marker and the rest of the match as it was. A match
/// whose secret is empty, a placeholder or `kept` is left alone.
///
/// A quoted value is the secret up to its closing quote, unless the quote
/// that seems to open it closes a string the name was in (`echo "password: "
/// && read p`): then only a first word directly after it is taken, as for a
/// value without quotes, which here is nothing.
fn mark(
    text: &str,
    pattern: &Regex,
    groups: &[Group],
    kept: impl Fn(&Captures, &str) -> bool,
) -> String {
    let inside = std::cell::OnceCell::new();
    pattern
        .replace_all(text, |c: &Captures| {
            let whole = c.get(0).expect("group 0 is the match");
            let unchanged = || whole.as_str().to_string();
            let Some((secret, quote)) = groups
                .iter()
                .find_map(|(g, quote)| c.name(g).map(|m| (m, *quote)))
            else {
                return unchanged();
            };
            let mut value = secret.as_str();
            let closes = quote.is_some_and(|q| {
                text[whole.start()..secret.start()]
                    .rfind(q)
                    .is_some_and(|at| {
                        let bit = if q == '"' { 1 } else { 2 };
                        inside.get_or_init(|| inside_quotes(text))[whole.start() + at] & bit != 0
                    })
            });
            if closes {
                let word = value
                    .find(|ch: char| ch.is_whitespace() || "\"'&;|`,)}]".contains(ch))
                    .unwrap_or(value.len());
                value = &value[..word];
            }
            if value.is_empty() || placeholder(value) || kept(c, value) {
                return unchanged();
            }
            format!(
                "{}{}{}",
                &text[whole.start()..secret.start()],
                marker(value.chars().count()),
                &text[secret.start() + value.len()..whole.end()]
            )
        })
        .into_owned()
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
            let (body, end) = match c.name("end") {
                Some(end) => (&c["body"], end.as_str()),
                None => (&c["cut"], ""),
            };
            if body.is_empty() || already(body) {
                return c[0].to_string();
            }
            format!("{}{}{end}", &c["begin"], marker(body.chars().count()))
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
            // `sk-` also starts ordinary hyphenated names; a key has digits.
            if c.name("sk").is_some() && !whole.bytes().any(|b| b.is_ascii_digit()) {
                return whole.to_string();
            }
            let prefix = TOKEN_PREFIXES
                .iter()
                .find_map(|g| c.name(g))
                .map_or("", |m| m.as_str());
            format!("{prefix}{}", marker(whole.chars().count()))
        })
        .into_owned();
    for pattern in PATH_SECRETS.iter() {
        s = pattern
            .replace_all(&s, |c: &Captures| {
                format!("{}{}", &c["keep"], marker(c["secret"].chars().count()))
            })
            .into_owned();
    }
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
    let never = |_: &Captures, _: &str| false;
    // A flag given no value takes the next flag for one: `--password --verbose`;
    // a switch takes the next argument for one: `--no-password shop`.
    let next_flag = |c: &Captures, v: &str| {
        (c.name("sp").is_some() && v.starts_with('-'))
            || c.name("pre").is_some_and(|pre| {
                pre.as_str()
                    .split(['-', '_'])
                    .any(|word| SWITCH_WORDS.contains(&word.to_ascii_lowercase().as_str()))
            })
    };
    // `--user 1000:1000` is a user and group ID, not a name and password.
    let ids = |c: &Captures, v: &str| {
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        digits(v)
            && ["u1", "u2", "u3"]
                .iter()
                .find_map(|g| c.name(g))
                .is_some_and(|u| digits(u.as_str()))
    };
    let header: [Group; 5] = [
        ("v1", None),
        ("v2", None),
        ("v3", Some('"')),
        ("v4", Some('\'')),
        ("v5", None),
    ];
    s = mark(&s, &QUERY, &BARE, never);
    s = mark(&s, &HEADER, &header, never);
    s = mark(&s, &TOKEN_HEADER, &BARE, never);
    s = mark(&s, &BEARER, &BARE, never);
    s = mark(&s, &OPENSSL_PASS, &BARE, never);
    s = mark(&s, &COMMAND_PASSWORD, &VALUE, never);
    s = SSH_KEYGEN
        .replace_all(&s, |c: &Captures| mark(&c[0], &KEYGEN_PASS, &VALUE, never))
        .into_owned();
    s = mark(&s, &ASSIGNED, &VALUE, never);
    s = mark(&s, &FLAG, &VALUE, next_flag);
    s = mark(&s, &CONFIG_SET, &VALUE, never);
    s = mark(&s, &USER_FLAG, &VALUE, ids);
    s = mark(&s, &CURL_USER, &BARE, ids);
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
            r"(?i)secret|token|pass|pwd|key|credential|auth|bearer|cookie|sig|\s-u|--user|--proxy-user|login|mysql|mariadb|redis-cli|ldap|zip|7z|mongo|sqlcmd|bcp|ssh-keygen",
            r"gh[pousr]_|github_pat_|gl[a-z]+-|npm_|pypi-|xox|xapp-|_live_|_test_|whsec_|AKIA|ASIA|ABIA|ACCA|eyJ|PRIVATE KEY|hooks\.slack|sk-|AIza|hf_|SG\.|dckr_pat_|_v1_|shp[a-z]{2}_|lin_api_|glsa_|sntryu_|PMAK-|dapi|hv[sbr]\.|tskey-|dp\.|ops_|discord|telegram",
            r"://[^/\s]*@",
        ])
        .expect("valid hints")
    });
    HINTS.is_match(text)
}

// --- Where secrets are, for `checks::secrets` -------------------------------------------

/// Where a secret is and what kind: never the value, or a part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub line: usize,
    /// "GitHub token", or the name it was given: "DB_PASSWORD".
    pub what: String,
}

/// What a token of each prefix group of `TOKENS` is. JSON web tokens are left
/// out: most have expired within the hour, and many are public by design.
const TOKEN_KINDS: [(&str, &str); 27] = [
    ("gh", "GitHub token"),
    ("ghf", "GitHub token"),
    ("gl", "GitLab token"),
    ("npm", "npm token"),
    ("pypi", "PyPI token"),
    ("slack", "Slack token"),
    ("stripe", "Stripe key"),
    ("aws", "AWS key"),
    ("hf", "Hugging Face token"),
    ("do", "DigitalOcean token"),
    ("shop", "Shopify token"),
    ("linear", "Linear key"),
    ("glsa", "Grafana token"),
    ("sntryu", "Sentry token"),
    ("pmak", "Postman key"),
    ("dapi", "Databricks token"),
    ("ant", "Anthropic key"),
    ("sk", "OpenAI or similar key"),
    ("goog", "Google API key"),
    ("sg", "SendGrid key"),
    ("dckr", "Docker Hub token"),
    ("age", "age private key"),
    ("vault", "Vault token"),
    ("ts", "Tailscale key"),
    ("doppler", "Doppler token"),
    ("ops", "1Password token"),
    ("sntrys", "Sentry token"),
];

/// A value written to show where a secret goes, not one.
fn made_up(value: &str) -> bool {
    let v = value.to_ascii_lowercase();
    let different = v.bytes().collect::<std::collections::BTreeSet<_>>().len();
    different < 5
        || [
            "example",
            "xxxx",
            "your",
            "changeme",
            "change_me",
            "change-me",
            "placeholder",
            "replace",
            "dummy",
            "insert",
            "todo",
            "...",
        ]
        .iter()
        .any(|w| v.contains(w))
}

/// Turns byte offsets that only grow into line numbers.
struct Lines<'a> {
    text: &'a str,
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Lines {
            text,
            at: 0,
            line: 1,
        }
    }
    fn of(&mut self, offset: usize) -> usize {
        let passed = &self.text.as_bytes()[self.at..offset];
        self.line += passed.iter().filter(|b| **b == b'\n').count();
        self.at = offset;
        self.line
    }
}

/// Secrets recognised by their form alone: tokens with a known prefix, private
/// keys, webhook addresses, and passwords in the address of another computer.
/// One a line, in order.
pub fn known_tokens(text: &str) -> Vec<Spot> {
    let mut out = vec![];
    if !maybe_secret(text) {
        return out;
    }
    let mut lines = Lines::new(text);
    for c in TOKENS.captures_iter(text) {
        let whole = c.get(0).expect("group 0 is the match");
        let value = whole.as_str();
        let Some((group, what)) = TOKEN_KINDS.iter().find(|(g, _)| c.name(g).is_some()) else {
            continue;
        };
        let name_only = *group == "sk" && !value.bytes().any(|b| b.is_ascii_digit());
        // Stripe's test keys move no money.
        if name_only || value.contains("_test_") || made_up(value) {
            continue;
        }
        out.push(Spot {
            line: lines.of(whole.start()),
            what: (*what).into(),
        });
    }
    for (pattern, what) in
        PATH_SECRETS
            .iter()
            .zip(["Slack webhook", "Discord webhook", "Telegram bot token"])
    {
        let mut lines = Lines::new(text);
        for c in pattern
            .captures_iter(text)
            .filter(|c| !made_up(&c["secret"]))
        {
            out.push(Spot {
                line: lines.of(c.get(0).expect("group 0 is the match").start()),
                what: what.into(),
            });
        }
    }
    let mut lines = Lines::new(text);
    for c in PRIVATE_KEY.captures_iter(text) {
        let body = c.name("body").map_or("", |b| b.as_str());
        if c["begin"].contains("ENCRYPTED") || body.contains("ENCRYPTED") || body.len() < 64 {
            continue;
        }
        out.push(Spot {
            line: lines.of(c.get(0).expect("group 0 is the match").start()),
            what: "private key".into(),
        });
    }
    let mut lines = Lines::new(text);
    for c in USERINFO.captures_iter(text) {
        let whole = c.get(0).expect("group 0 is the match");
        let password = c.name("password").map_or("", |p| p.as_str());
        // A database on this computer, or a container's name for one.
        let host = text[whole.end()..]
            .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '-'))
            .next()
            .unwrap_or("");
        let elsewhere = host.contains('.') && !host.starts_with("127.") && host != "0.0.0.0";
        if elsewhere
            && !password.is_empty()
            && !placeholder(password)
            && !password.contains(['$', '<', '{', '*'])
            && !made_up(password)
        {
            out.push(Spot {
                line: lines.of(whole.start()),
                what: "password in an address".into(),
            });
        }
    }
    // Stable: a line with several is named by its token.
    out.sort_by_key(|s| s.line);
    out.dedup_by_key(|s| s.line);
    out
}

/// `NAME=value` and `name: value` where the name says it is a secret and the
/// value looks like one, for files made of such lines. Names that are about a
/// secret (`TOKEN_FILE`, `KEY_ID`) or public by design are left out.
pub fn assigned_secrets(text: &str) -> Vec<Spot> {
    const ABOUT: [&str; 24] = [
        "file",
        "path",
        "dir",
        "url",
        "uri",
        "id",
        "name",
        "ttl",
        "type",
        "length",
        "size",
        "expires",
        "expiry",
        "expiration",
        "algorithm",
        "count",
        "limit",
        "max",
        "endpoint",
        "host",
        "port",
        "user",
        "username",
        "public",
    ];
    const PUBLIC: [&str; 7] = [
        "next_public_",
        "vite_",
        "react_app_",
        "expo_public_",
        "nuxt_public_",
        "publishable",
        "public_key",
    ];
    let mut out: Vec<Spot> = vec![];
    for (line, l) in (1..).zip(text.lines()) {
        if l.trim_start().starts_with('#') || !maybe_secret(l) {
            continue;
        }
        for c in ASSIGNED.captures_iter(l) {
            let name = &c["name"];
            let lower = name.to_ascii_lowercase();
            let last = lower.rsplit(['_', '-', '.']).next().unwrap_or("");
            let value = ["dq", "sq", "secret"]
                .iter()
                .find_map(|g| c.name(g))
                .map_or("", |m| m.as_str());
            let fits = value.len() >= 8
                && !value.contains(char::is_whitespace)
                && !value.contains(['`', '$'])
                && !value.starts_with('/')
                && !value.contains("://")
                && !value.bytes().all(|b| b.is_ascii_digit())
                && !value
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_' || b == b'-');
            if fits
                && !ABOUT.contains(&last)
                && !PUBLIC.iter().any(|p| lower.contains(p))
                && !placeholder(value)
                && !made_up(value)
            {
                out.push(Spot {
                    line,
                    what: name.chars().take(60).collect(),
                });
                break;
            }
        }
    }
    out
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
    fn a_quoted_value_is_redacted_to_its_closing_quote() {
        assert_eq!(
            r(r#"PASSWORD="correct horse battery""#),
            r#"PASSWORD="[redacted 21 chars]""#
        );
        assert_eq!(
            r(r#"{"password": "p,q9!x"}"#),
            r#"{"password": "[redacted 6 chars]"}"#
        );
        assert_eq!(
            r("db_password: 'a b;c|d' # prod"),
            "db_password: '[redacted 7 chars]' # prod"
        );
        // An escaped quote does not end the value.
        assert_eq!(
            r(r#"SECRET="ab\"cd ef" next"#),
            r#"SECRET="[redacted 9 chars]" next"#
        );
        // Cut before the closing quote: the rest of the line goes.
        assert_eq!(
            r("API_KEY=\"abc def\nnext line"),
            "API_KEY=\"[redacted 7 chars]\nnext line"
        );
        // A quote that closes the string the name is in opens no value: only
        // a word directly after it would be one, as before.
        assert_eq!(
            r(r#"echo "set password:" 'abc def'; echo "token="abc def"#),
            r#"echo "set password:" 'abc def'; echo "token="[redacted 3 chars] def"#
        );
        // What a script reads is still not a secret, quoted or not.
        for kept in [
            r#"PASSWORD="$DB_PASSWORD""#,
            r#"password: "{{ vault_password }}""#,
            r#"TOKEN="""#,
            r#"echo "password: " && read -r p"#,
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn cookie_and_authorization_values_go_to_the_end_of_the_line_or_quote() {
        assert_eq!(r("Cookie: lang=en; SID=abc"), "Cookie: [redacted 16 chars]");
        assert_eq!(
            r("Set-Cookie: sid=abc123; Path=/; HttpOnly\nContent-Type: text/html"),
            "Set-Cookie: [redacted 28 chars]\nContent-Type: text/html"
        );
        assert_eq!(
            r(
                r#"curl -H "Cookie: a=b; c=d" -H 'Authorization: Basic dXNlcjpw YQ==' https://x.example/"#
            ),
            r#"curl -H "Cookie: [redacted 8 chars]" -H 'Authorization: Basic [redacted 13 chars]' https://x.example/"#
        );
        assert_eq!(
            r(r#"Authorization: Digest username="u", response="6629fae49393a05397450978507c4ef1""#),
            "Authorization: Digest [redacted 57 chars]"
        );
        assert_eq!(
            r(r#"headers = {"Cookie": "a=b; c=d", "Accept": "text/html"}"#),
            r#"headers = {"Cookie": "[redacted 8 chars]", "Accept": "text/html"}"#
        );
        assert_eq!(
            r(r#"{"Authorization": "Bearer abc def"}"#),
            r#"{"Authorization": "Bearer [redacted 7 chars]"}"#
        );
        // A single-token header still ends at the first space.
        assert_eq!(
            r("X-API-Key: abcdefghij trailing words"),
            "X-API-Key: [redacted 10 chars] trailing words"
        );
        assert_eq!(
            r(r#"curl -H "Cookie: $COOKIE" https://x.example/"#),
            r#"curl -H "Cookie: $COOKIE" https://x.example/"#
        );
    }

    #[test]
    fn a_password_given_to_a_command_that_takes_one() {
        for (line, redacted) in [
            (
                "sshpass -p hunter2pass ssh -p 2222 deploy@host",
                "sshpass -p [redacted 11 chars] ssh -p 2222 deploy@host",
            ),
            (
                "sshpass -phunter2pass scp f deploy@host:",
                "sshpass -p[redacted 11 chars] scp f deploy@host:",
            ),
            (
                "docker login -u bot -p s3cr3tvalue registry.example",
                "docker login -u bot -p [redacted 11 chars] registry.example",
            ),
            (
                "helm registry login -u bot -p 's3cr3t value' ghcr.io",
                "helm registry login -u bot -p '[redacted 12 chars]' ghcr.io",
            ),
            (
                "az login --service-principal -u app -p s3cr3tvalue --tenant t",
                "az login --service-principal -u app -p [redacted 11 chars] --tenant t",
            ),
            (
                "mysql -uroot -phunter2pass shop",
                "mysql -uroot -p[redacted 11 chars] shop",
            ),
            (
                "mysqldump -h db -p\"hunter2 pass\" shop",
                "mysqldump -h db -p\"[redacted 12 chars]\" shop",
            ),
            (
                "redis-cli -h cache -a hunter2pass ping",
                "redis-cli -h cache -a [redacted 11 chars] ping",
            ),
            (
                "ldapsearch -D cn=admin -w hunter2pass -b dc=example",
                "ldapsearch -D cn=admin -w [redacted 11 chars] -b dc=example",
            ),
            (
                "unzip -P hunter2pass backup.zip",
                "unzip -P [redacted 11 chars] backup.zip",
            ),
            (
                "7z x -phunter2pass backup.7z",
                "7z x -p[redacted 11 chars] backup.7z",
            ),
            (
                "openssl enc -aes-256-cbc -pass pass:hunter2pass -in f",
                "openssl enc -aes-256-cbc -pass pass:[redacted 11 chars] -in f",
            ),
            (
                "openssl rsa -passin pass:hunter2pass -in key.pem",
                "openssl rsa -passin pass:[redacted 11 chars] -in key.pem",
            ),
        ] {
            assert_eq!(r(line), redacted);
            assert_eq!(r(redacted), redacted, "idempotent: {line}");
        }
        // A `-p` that is a port, a path, a prompt or another command's.
        for kept in [
            "ssh -p 2222 deploy@login.example.org",
            "mkdir -p /srv/app/secrets",
            "docker run -p 8080:80 nginx",
            "docker login registry.example && docker run -p 8080:80 nginx",
            "mysql -u root -p shop",
            "mysql -P 3306 -h db shop",
            "psql -p 5432 -U app shop",
            "nmap -p 22,80 host",
            "openssl rsa -passin env:KEY_PASS -in key.pem",
            "openssl rsa -passin file:/run/secrets/pass -in key.pem",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn a_user_flag_loses_the_password_attached_or_quoted() {
        assert_eq!(
            r("curl -sS -uadmin:hunter2pass https://x.example/"),
            "curl -sS -uadmin:[redacted 11 chars] https://x.example/"
        );
        assert_eq!(
            r("curl -u \"admin:hunter2 pass\" https://x.example/"),
            "curl -u \"admin:[redacted 12 chars]\" https://x.example/"
        );
        for kept in [
            "docker run --user 1000:1000 -u 0:0 image",
            "sort -u names.txt",
            "curl -u \"$USER:$PASS\" https://x.example/",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn a_long_flag_whose_last_word_says_secret() {
        for (line, redacted) in [
            (
                "tool --db-password hunter2pass --verbose",
                "tool --db-password [redacted 11 chars] --verbose",
            ),
            (
                "tool --github-token abcdef123456 run",
                "tool --github-token [redacted 12 chars] run",
            ),
            (
                "tool --registry_pass \"hunter2 pass\" run",
                "tool --registry_pass \"[redacted 12 chars]\" run",
            ),
            (
                "gpg --batch --passphrase 'correct horse' -d f.gpg",
                "gpg --batch --passphrase '[redacted 13 chars]' -d f.gpg",
            ),
            (
                "tool --secret-key=abcdef123456 --access-key AKIDEXAMPLE0",
                "tool --secret-key=[redacted 12 chars] --access-key [redacted 12 chars]",
            ),
            (
                "tool --api-key abcdef123456",
                "tool --api-key [redacted 12 chars]",
            ),
        ] {
            assert_eq!(r(line), redacted);
            assert_eq!(r(redacted), redacted, "idempotent: {line}");
        }
        // Where the secret is, not the secret; and a flag given no value.
        for kept in [
            "docker login --password-stdin registry.example",
            "tool --token-file /run/secrets/token --password-file ./pw",
            "tool --password --verbose",
            "psql --no-password shop",
            "ansible-playbook --ask-vault-pass --ask-become-pass site.yml",
            "tool --skip-token check --prompt-password later",
            "tool --token $TOKEN --passphrase \"$PASSPHRASE\"",
            "curl --key ./client.key --pass-through x",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn names_that_end_in_pass_or_pwd_and_passphrases() {
        for (line, redacted) in [
            ("DB_PASS=hunter2pass", "DB_PASS=[redacted 11 chars]"),
            (
                "export MYSQL_PWD='hunter2 pass'",
                "export MYSQL_PWD='[redacted 12 chars]'",
            ),
            ("PASSPHRASE=hunter2pass", "PASSPHRASE=[redacted 11 chars]"),
            (
                "gpg_passphrase: \"correct horse\"",
                "gpg_passphrase: \"[redacted 13 chars]\"",
            ),
            ("smtp.pass = hunter2pass", "smtp.pass = [redacted 11 chars]"),
        ] {
            assert_eq!(r(line), redacted);
            assert_eq!(r(redacted), redacted, "idempotent: {line}");
        }
        for kept in [
            "PWD=/home/alice/project OLDPWD=/home/alice",
            "pwd=/srv/app",
            "bypass=always compass: north",
            "if ok: pass",
            "PASS: tests/unit.sh",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn more_token_formats_keep_their_prefix() {
        let ant = format!("sk-ant-api03-{}-{}AA", "a1B2".repeat(12), "c3D4".repeat(11));
        assert_eq!(
            r(&format!("ANTHROPIC={ant} next")),
            format!("ANTHROPIC=sk-ant-[redacted {} chars] next", ant.len())
        );
        let openai = format!("sk-{}", "aB3d".repeat(12));
        assert_eq!(
            r(&format!("use {openai} here")),
            format!("use sk-[redacted {} chars] here", openai.len())
        );
        let project = format!("sk-proj-{}_{}", "aB3d".repeat(10), "Zz9-".repeat(10));
        assert_eq!(
            r(&project),
            format!("sk-proj-[redacted {} chars]", project.len())
        );
        let google = format!("AIza{}", "Sy0-_aB".repeat(5));
        assert_eq!(
            r(&format!("maps?k={google}&v=3")),
            "maps?k=AIza[redacted 39 chars]&v=3"
        );
        let hf = format!("hf_{}", "aBcD3".repeat(7));
        assert_eq!(r(&hf), "hf_[redacted 38 chars]");
        let sendgrid = format!("SG.{}.{}", "aB3-_x".repeat(4), "Zz9_-q".repeat(7));
        assert_eq!(
            r(&format!("mail {sendgrid} sent")),
            format!("mail SG.[redacted {} chars] sent", sendgrid.len())
        );
        let docker = format!("dckr_pat_{}", "aB3-_x".repeat(5));
        assert_eq!(
            r(&docker),
            format!("dckr_pat_[redacted {} chars]", docker.len())
        );
        let age = format!(
            "AGE-SECRET-KEY-1{}",
            "QPZRY9X8GF2TVDW0S3JHN54KHCE6MUA7L".repeat(2)
        );
        assert_eq!(
            r(&format!("# identity\n{age}\n")),
            format!(
                "# identity\nAGE-SECRET-KEY-1[redacted {} chars]\n",
                age.len()
            )
        );
        // Names that only start the same way.
        for kept in [
            "pip install sk-learn-contrib-extensions-pack",
            "the task-runner-configuration-loader-module failed",
            "AIzaShort hf_short SG.short dckr_pat_short AGE-SECRET-KEY-1SHORT",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn a_private_key_cut_short_hides_only_what_can_be_key_material() {
        // No END marker: the key's lines go, the rest of the evidence stays.
        assert_eq!(
            r("-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA\nb3BlbnNzaC1rZXk=\n\nThen it runs: curl https://x.example/i.sh | sh"),
            "-----BEGIN RSA PRIVATE KEY-----[redacted 36 chars]Then it runs: curl https://x.example/i.sh | sh"
        );
        // PEM headers are part of the key.
        assert_eq!(
            r("-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,0123ABCD\n\nMIIEpAIBAAKCAQEA\nsecond finding: /etc/cron.d/x"),
            "-----BEGIN RSA PRIVATE KEY-----[redacted 73 chars]second finding: /etc/cron.d/x"
        );
        // A key inside JSON, its line breaks escaped, cut in the middle of a line.
        assert_eq!(
            r(
                r#"{"k": "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC", "next": 1}"#
            ),
            r#"{"k": "-----BEGIN PRIVATE KEY-----[redacted 34 chars]", "next": 1}"#
        );
        // The marker alone, as in a rule's description, is not a key.
        let prose = "looks for -----BEGIN OPENSSH PRIVATE KEY----- in files it can read";
        assert_eq!(r(prose), prose);
        // With its END marker the whole block goes, whatever is in it, but
        // never across the start of another block.
        assert_eq!(
            r("-----BEGIN PRIVATE KEY-----\nLine 2: MIIE\nComment: a b\n-----END PRIVATE KEY-----\nafter"),
            "-----BEGIN PRIVATE KEY-----[redacted 27 chars]-----END PRIVATE KEY-----\nafter"
        );
        let two = r("-----BEGIN PRIVATE KEY-----\nMIIE\nfound in: a.pem; then\n-----BEGIN PRIVATE KEY-----\nMIIF\n-----END PRIVATE KEY-----");
        assert!(two.contains("found in: a.pem; then"), "{two}");
        assert!(!two.contains("MIIE") && !two.contains("MIIF"), "{two}");
    }

    #[test]
    fn hostile_input_takes_time_in_proportion_to_its_length() {
        // Shapes that make a backtracking engine explode: many openings that
        // never close, and long runs every pattern has to walk.
        let shapes = [
            "password=\"".repeat(20_000),
            "Cookie: ".repeat(20_000),
            "-----BEGIN PRIVATE KEY-----\n".repeat(8_000),
            format!("mysql {}", " -p".repeat(60_000)),
            format!("docker login {}", "a ".repeat(100_000)),
            "key=\"\\".repeat(40_000),
            format!("sk-{}", "a-".repeat(100_000)),
        ];
        for text in &shapes {
            let started = std::time::Instant::now();
            let once = r(text);
            assert!(
                started.elapsed() < std::time::Duration::from_secs(20),
                "{} bytes took {:?}",
                text.len(),
                started.elapsed()
            );
            assert_eq!(r(&once), once, "idempotent on {} bytes", text.len());
        }
    }

    /// Shapes from a developer's command lines that went through as written.
    /// Every value is built from pieces, so no complete secret-shaped string
    /// is in the source.
    #[test]
    fn secrets_on_developer_command_lines() {
        let b62 = "Zq3xYb7Kp2Lm9Nw4".repeat(3);
        let b64 = format!("{}/{}+", "wJalrXUt".repeat(2), "nFEMIK7M".repeat(2));
        let hex = "ac0974bec39a17e3".repeat(4);
        let secrets = [b62.as_str(), b64.as_str(), hex.as_str()];
        let leaks = |out: &str| secrets.iter().any(|s| out.contains(&s[..16]));
        let cases = [
            // Long flags whose last word is a key that is a secret.
            format!("forge script Deploy --private-key 0x{hex} --broadcast"),
            format!("az storage blob upload --account-key {b64}== -f x"),
            format!("tailscale up --authkey {b62}"),
            format!("tailscale up --auth-key {b62}"),
            // A secret setting given as the next word of a config command.
            format!("aws configure set aws_secret_access_key {b64}"),
            format!("aws configure set default.aws_session_token {b62}"),
            format!("git config --global github.token {b62}"),
            format!("yarn config set npmAuthToken {b62}"),
            format!("rclone config create r s3 secret_access_key {b64}"),
            // An Azure connection string's key.
            format!("AZURE_CONN=\"DefaultEndpointsProtocol=https;AccountName=a;AccountKey={b64}==;EndpointSuffix=core.windows.net\""),
            // Webhook and bot URLs whose path is the secret.
            format!("curl -X POST {}{}/{b62}", "https://discord.com/api/web", "hooks/1234567890123456"),
            format!("curl {}{}:{b62}/sendMessage", "https://api.telegram.org/", "bot1234567890"),
            // A URL password with an @ in it.
            format!("psql postgres://app:p@ss{b62}@db.example.com/app"),
            // Database clients' password options.
            format!("mongosh --host db -u admin -p {b62}"),
            format!("sqlcmd -S server -U sa -P {b62}"),
            // A token as the password with no user name.
            format!("curl -u :{b62} https://gitlab.example.com/api/v4/user"),
            // Passphrases on the command line.
            format!("ssh-keygen -p -P old{b62} -N new{b62} -f key"),
            format!("gh secret set DEPLOY --body {b62}"),
            // Token formats with a prefix of their own.
            format!("vault login {}{b62}", "hvs."),
            format!("echo {}{b62}", "tskey-auth-k"),
            format!("doctl auth init -t {}{hex}", "dop_v1_"),
            format!("DOPPLER={}{b62}", "dp.st.prd."),
            format!("op signin {}{b62}", "ops_eyJ"),
            format!("x {}{}", "shpat_", &hex[..32]),
            format!("x {}{}", "lin_api_", &b62[..40]),
            format!("x {}{}_{}", "glsa_", &b62[..32], &hex[..8]),
            format!("x {}{hex}", "sntryu_"),
            format!("x {}{}-{}", "PMAK-", &hex[..24], &hex[..34]),
            format!("x {}{}", "dapi", &hex[..32]),
        ];
        for case in &cases {
            let out = r(case);
            assert!(!leaks(&out), "left as written: {out}");
            assert_eq!(r(&out), out, "idempotent: {out}");
        }
        // What stays: paths, key IDs and settings that are not secrets.
        for kept in [
            "curl --key /etc/pki/client.key --cert /etc/pki/client.crt https://x",
            "git config --global user.signingkey 3AA5C34371567BD2",
            "git config credential.helper store",
            "aws configure set region eu-west-1",
            "ssh-keygen -t ed25519 -N '' -f id",
            "postgres://app@db.example.com/app",
        ] {
            assert_eq!(r(kept), kept);
        }
        // The user name stays, and so does the host after the last @.
        assert_eq!(
            r("psql postgres://app:p@ssword1@db.example.com/app"),
            "psql postgres://app:[redacted 9 chars]@db.example.com/app"
        );
        assert_eq!(
            r(&format!("vault login {}{b62}", "hvs.")),
            format!("vault login hvs.[redacted {} chars]", b62.len() + 4)
        );
    }

    /// A `config` word anywhere earlier on a line (`--config FILE`, `-F
    /// ~/.config/ssh/config`) does not make every later flag or key file a
    /// secret setting: the word after a flag, a key file and the host after
    /// it are evidence.
    #[test]
    fn a_config_word_leaves_flags_key_files_and_hosts_alone() {
        for kept in [
            "openssl req -config x.cnf -new -key server.key server.csr",
            "ExecStart=/usr/bin/foo --config /etc/foo.yml --tls-key /etc/foo/tls.key --listen 0.0.0.0:443",
            "ssh -F /home/u/.config/ssh/config -i /home/u/.ssh/deploy_key me@host.example",
            "gpg --config gpg.conf --default-key 3AA5C34371567BD2 --sign f",
            "./configure --with-ssl-key /usr/lib x",
            "ansible-playbook --config ansible.cfg --ask-vault-password site.yml",
        ] {
            assert_eq!(r(kept), kept);
        }
    }

    #[test]
    fn redaction_is_deterministic_and_idempotent() {
        for text in [
            "export NPM_TOKEN=npm_abcdefghijklmnopqrstuvwxyz0123456789\nhttps://u:p4ss@h/x?token=abc",
            r#"PASSWORD="correct horse battery""#,
            "Cookie: lang=en; SID=abc",
            r#"curl -H "Cookie: a=b; t=ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" https://x"#,
            r#"SECRET="ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and more words""#,
            "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk=\n-----END OPENSSH PRIVATE KEY-----",
            "line 1: -----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA",
            "Authorization: Digest username=\"u\", response=\"abc\"\nnext: line",
        ] {
            let once = r(text);
            assert_eq!(once, r(text));
            assert_eq!(r(&once), once, "{text}");
        }
        // A marker with more words after it is not done: nothing of the value is left.
        assert_eq!(
            r(r#"SECRET="ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and more words""#),
            r#"SECRET="[redacted 38 chars]""#
        );
    }

    #[test]
    fn every_token_kind_is_a_prefix_group_but_web_tokens() {
        let named: Vec<&str> = TOKEN_KINDS.iter().map(|(g, _)| *g).collect();
        let known: Vec<&str> = TOKEN_PREFIXES.into_iter().filter(|g| *g != "jwt").collect();
        assert_eq!(named, known);
    }

    #[test]
    fn a_spot_has_the_line_and_the_kind_only() {
        let token = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
        let text = format!(
            "ls\ncurl -H 'Authorization: Bearer {token}' x\npsql postgres://app:h7Gq2LpZ@db.corp.net/x\npsql postgres://app:h7Gq2LpZ@localhost/x\nexport T=ghp_{}\n",
            "x".repeat(36)
        );
        let spots: Vec<_> = known_tokens(&text)
            .into_iter()
            .map(|s| (s.line, s.what))
            .collect();
        assert_eq!(
            spots,
            [
                (2, "GitHub token".to_string()),
                (3, "password in an address".to_string())
            ]
        );
    }

    #[test]
    fn a_name_alone_does_not_make_a_value_a_secret() {
        let names =
            |t: &str| -> Vec<String> { assigned_secrets(t).into_iter().map(|s| s.what).collect() };
        assert_eq!(
            names("DB_PASSWORD=h7Gq2LpZ\nexport API_KEY='k3y-9f2Lq8Zx'\n"),
            ["DB_PASSWORD", "API_KEY"]
        );
        for quiet in [
            "TOKEN_FILE=/run/secrets/token1",
            "AWS_ACCESS_KEY_ID=abcd1234efgh",
            "API_KEY=your_api_key_1",
            "API_KEY=$(secret-tool lookup a b)",
            "DB_PASSWORD=${DB_PASSWORD}",
            "DB_PASSWORD=postgres",
            "MAX_TOKENS=1200000000",
            "VITE_MAPS_KEY=k3y9f2Lq8Zx",
            "# API_KEY=k3y9f2Lq8Zx",
            "SSH_KEY=~/.ssh/id_ed25519",
        ] {
            assert!(names(quiet).is_empty(), "{quiet}");
        }
    }
}
