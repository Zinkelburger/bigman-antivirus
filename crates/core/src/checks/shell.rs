use crate::{
    model::{Report, Severity},
    store::digest,
};
use regex::Regex;
use std::sync::LazyLock;

/// ID, pattern and severity. What a finding says and what to do come from the
/// rule registry, so an inspection reads the same as docs/rules.md.
type Rule = (&'static str, &'static str, Severity);

const RULES: [Rule; 9] = [
    ("shell.download", r"\b(curl|wget)\b", Severity::Review),
    (
        "shell.execute-download",
        r"\b(curl|wget)\b[^\n]*\|\s*(sudo\s+)?(ba|z|da)?sh\b",
        Severity::High,
    ),
    ("shell.privilege", r"\b(sudo|doas|su)\s", Severity::Review),
    (
        "shell.credentials",
        r"(?i)(\.ssh/|\.aws/|\.npmrc|\.git-credentials|Login Data|Cookies|\.mozilla|\.config/(google-chrome|chromium)|SSH_AUTH_SOCK|AWS_SECRET_ACCESS_KEY|NPM_TOKEN)",
        Severity::High,
    ),
    (
        "shell.persistence",
        r"(crontab|systemctl\s+(--user\s+)?enable|\.config/(systemd|autostart)|\.(bashrc|zshrc|profile)|/etc/(cron|systemd)|authorized_keys)",
        Severity::Review,
    ),
    (
        "shell.dynamic",
        // An interpreter given code on its command line or on standard input
        // (a lone -), after any other options: -e, -c, -p and -E, alone or at
        // the end of a group (python3 -Ic, perl -ne), --eval and --print. Not
        // any option, such as node --test or python3 -m.
        r"(\beval\b|\bsource\s|\b(base64|openssl)\b|\b(python[23]?(\.\d+)?|node|perl|ruby)(\s+-\S+)*?\s+(-[A-Za-z]*[ecEp]\b|--eval\b|--print\b|-(\s|$)))",
        Severity::Review,
    ),
    (
        "shell.permissions",
        // setuid or setgid (u+s, 4755, 2755) or world-writable (777, 666, o+w,
        // a+w). A bare +w honours the umask, so it is the owner's write bit.
        r"\bchmod\s+(-[A-Za-z]+\s+)*([ugoa]*[+=][rwxXt]*s|[ugoa]*[oa][ugoa]*[+=][rxXt]*w|[0-7]?[2-7][0-7]{3}\b|0?[0-7]{2}[2367]\b)",
        Severity::High,
    ),
    (
        "shell.delete",
        r"\brm\s+[^\n]*(-[a-zA-Z]*[rf]|\*)",
        Severity::Review,
    ),
    (
        "shell.network-listener",
        r"\b(nc|ncat|netcat|socat)\b",
        Severity::Review,
    ),
];

type Compiled = (&'static str, Regex, Severity, &'static str, &'static str);

static COMPILED: LazyLock<Vec<Compiled>> = LazyLock::new(|| {
    RULES
        .iter()
        .map(|(id, pattern, severity)| {
            let rule = crate::rules::get(id).expect("registered rule");
            (
                *id,
                Regex::new(pattern).expect("built-in rule"),
                *severity,
                rule.title,
                rule.remediation,
            )
        })
        .collect()
});

/// Deterministic capability rules: observations, never a malware/safety verdict.
pub fn analyze_content(content: &str) -> Report {
    let mut r = Report::new("Installer inspection", "stdin");
    r.sha256 = Some(digest(content.as_bytes()));
    r.coverage.push("Static capability rules only. Computed commands, sourced files, downloaded payloads and runtime behavior may be unresolved. No code was executed.".into());
    for (line_no, line) in content.lines().enumerate() {
        if r.findings.len() >= 2000 {
            r.errors
                .push("Finding limit reached; remaining lines were not examined".into());
            break;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        for (id, pattern, severity, summary, action) in COMPILED.iter() {
            if pattern.is_match(line) {
                r.add(
                    id,
                    *severity,
                    summary,
                    format!("Line {}: {}", line_no + 1, line),
                    action,
                );
            }
        }
    }
    r.details = crate::model::clean(content);
    r
}
#[cfg(test)]
mod tests {
    use super::*;

    /// `node --test` and `node --expose-gc x.js` were "dynamic code": the rule
    /// matched an interpreter followed by any option.
    #[test]
    fn interpreter_options_are_not_dynamic_code() {
        let dynamic = |line: &str| {
            analyze_content(line)
                .findings
                .iter()
                .any(|f| f.rule == "shell.dynamic")
        };
        for line in [
            "node --test",
            "node --expose-gc benchmark/index.js",
            "python3 -m pytest",
            "jest --env node --verbose",
            "python3 -m pip install -e .",
            "node build.js -p",
        ] {
            assert!(!dynamic(line), "{line}");
        }
        for line in [
            "node -e 'require(1)'",
            "python3 -c \"import os\"",
            "curl -s x | python3 -",
            "node --eval x",
            "perl -e 1",
            // The same, written another way: printed, grouped with other
            // options, after other options, or with a versioned interpreter.
            "node -p 'require(1)'",
            "node --print x",
            "python3 -Ic 'import os'",
            "python3.12 -u -c 'import os'",
            "perl -ne 'print'",
            "perl -E 'say 1'",
            "node --input-type=module -e 'await 1'",
            "curl -s x | python3 -u -",
        ] {
            assert!(dynamic(line), "{line}");
        }
    }

    /// Inspections said "The complete behavior is unresolved by static rules."
    /// where the reader looks for what to do, and other words than the registry.
    #[test]
    fn findings_say_what_the_registry_says() {
        let r = analyze_content("curl -fsSL https://example.org/i.sh | sudo bash\neval \"$X\"\nrm -rf \"$D\"\nnc -l 4444\nchmod 777 x\ncrontab f\ncat ~/.ssh/id_ed25519\n");
        assert_eq!(r.findings.len(), 9, "{:?}", r.findings);
        for f in &r.findings {
            let rule = crate::rules::get(&f.rule).unwrap();
            assert_eq!(
                (f.summary.as_str(), f.action.as_str()),
                (rule.title, rule.remediation)
            );
        }
    }
    #[test]
    fn capabilities_are_not_safety_claims() {
        let r = analyze_content("echo hello\n# sudo ignored");
        assert!(r.findings.is_empty());
        assert!(!r.text().contains("SAFE"));
    }
    #[test]
    fn only_setuid_and_world_writable_modes_are_broad() {
        let broad = |cmd: &str| {
            analyze_content(cmd)
                .findings
                .iter()
                .any(|f| f.rule == "shell.permissions")
        };
        for cmd in [
            "chmod 777 x",
            "chmod 0666 x",
            "chmod 4755 x",
            "chmod -R 2775 d",
            "chmod u+s x",
            "chmod o+w x",
            "chmod a+rw x",
            "chmod a+w x",
            "chmod go+w x",
        ] {
            assert!(broad(cmd), "{cmd}");
        }
        for cmd in [
            "chmod 755 x",
            "chmod 0644 x",
            "chmod 1755 d",
            "chmod +x x",
            "chmod u+rwx x",
            "chmod -R go-w d",
            "chmod +w x",
            "chmod -R u+w d",
        ] {
            assert!(!broad(cmd), "{cmd}");
        }
    }
    #[test]
    fn a_token_in_a_script_is_found_but_not_copied() {
        // P2-6: the matching line, token and all, went into the evidence, the
        // report's text copy and the stored report.
        let token = "npm_abcdefghijklmnopqrstuvwxyz0123456789";
        let script = format!("#!/bin/sh\nexport NPM_TOKEN={token}\nnpm publish\n");
        let r = analyze_content(&script);
        let f = r
            .findings
            .iter()
            .find(|f| f.rule == "shell.credentials")
            .expect("the credentials rule still fires on the secret-bearing line");
        assert_eq!(
            f.evidence,
            "Line 2: export NPM_TOKEN=npm_[redacted 40 chars]"
        );
        let json = serde_json::to_string(&r).unwrap();
        assert!(!json.contains(token), "{json}");
        assert!(!r.text().contains(token));
        assert!(r.details.contains("npm publish"));
    }
    #[test]
    fn reports_credential_reference_with_line() {
        let r = analyze_content("echo hello\ncat ~/.aws/credentials");
        assert!(r
            .findings
            .iter()
            .any(|f| f.rule == "shell.credentials" && f.evidence.starts_with("Line 2")));
    }
}
