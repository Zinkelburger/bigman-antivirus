use crate::{
    model::{Report, Severity},
    store::digest,
};
use regex::Regex;
use std::sync::LazyLock;

/// ID, pattern and severity. What a finding says and what to do come from the
/// rule registry, so an inspection reads the same as docs/rules.md.
type Rule = (&'static str, &'static str, Severity);

/// A download handed straight to a shell, on one line: piped into one (by
/// any path, through sudo, doas or env), given to one as process
/// substitution, or run with `sh -c "$(...)"` or eval. The skill rules use it
/// too.
pub(crate) const EXECUTE_DOWNLOAD: &str = concat!(
    r"\b(curl|wget)\b[^\n]*\|\s*((sudo|doas)(\s+-[-\w=]*)*\s+)?((/usr(/local)?)?/s?bin/)?(env\s+)?((/usr(/local)?)?/s?bin/)?(ba|z|da|k)?sh\b",
    r"|\b((ba|z|da|k)?sh|source)\s+(-[-\w]+\s+)*<\(\s*(curl|wget)\b",
    r"|\b(ba|z|da|k)?sh\s+(-[-\w]+\s+)*-\w*c\w*\s+[\x22']?(\$\(|`)\s*(curl|wget)\b",
    r"|\beval\s+[\x22']?(\$\(|`)\s*(curl|wget)\b",
    r"|(^|[;&|(]\s*)\.\s+<\(\s*(curl|wget)\b",
);

const RULES: [Rule; 9] = [
    ("shell.download", r"\b(curl|wget)\b", Severity::Review),
    ("shell.execute-download", EXECUTE_DOWNLOAD, Severity::High),
    (
        "shell.privilege",
        r"\b(sudo|doas|su|pkexec|run0)\s",
        Severity::Review,
    ),
    (
        "shell.credentials",
        r"(?i)(\.ssh/|\.aws/|\.npmrc|\.git-credentials|Login Data|Cookies|\.mozilla|\.config/(google-chrome|chromium)|SSH_AUTH_SOCK|AWS_SECRET_ACCESS_KEY|NPM_TOKEN)",
        Severity::High,
    ),
    (
        "shell.persistence",
        r"(crontab|systemctl\s+(-[-\w]+\s+)*enable|\.config/(systemd|autostart)|\.(bashrc|zshrc|profile)|/etc/(cron|systemd)|authorized_keys)",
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
        // a+w, and 1777 with the sticky bit). A bare +w honours the umask, so
        // it is the owner's write bit. Set by chmod, or by install's -m
        // (--mode) after any other options, with install as the command (after
        // sudo or doas, by any path), not another tool's install subcommand
        // (`pip install`, `go install`).
        r"(\bchmod\s+(-[A-Za-z]+\s+)*|(^|[;&|(\x60]|\b(then|do|else)\s)\s*((sudo|doas)(\s+-[ugCDhprtUT]\s+\S+|\s+-[-\w=]*)*\s+)?((/usr(/local)?)?/s?bin/)?install\s+([^\n;&|]*\s)?(-[A-Za-z]*m\s*|--mode[=\s]\s*))([ugoa]*[+=][rwxXt]*s|[ugoa]*[oa][ugoa]*[+=][rxXt]*w|[0-7]?[2-7][0-7]{3}\b|0?[01]?[0-7]{2}[2367]\b)",
        Severity::High,
    ),
    (
        "shell.delete",
        // rm as a command, not an option of another program (`docker run --rm`).
        r"(^|[^\w-])rm\s+[^\n]*(-[a-zA-Z]*[rf]|\*)",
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

/// The script's lines as the shell reads them, each with the index of the
/// line it starts on: a backslash at the end of a line joins the next one to
/// it (the backslash and newline are removed), except on a comment line.
fn commands(content: &str) -> Vec<(usize, String)> {
    let mut out = vec![];
    let mut pending: Option<(usize, String)> = None;
    for (n, line) in content.lines().enumerate() {
        let (start, mut text) = pending.take().unwrap_or((n, String::new()));
        let comment = text.is_empty() && line.trim_start().starts_with('#');
        let slashes = line.len() - line.trim_end_matches('\\').len();
        if !comment && slashes % 2 == 1 {
            text.push_str(&line[..line.len() - 1]);
            pending = Some((start, text));
            continue;
        }
        text.push_str(line);
        out.push((start, text));
    }
    out.extend(pending);
    out
}

/// `line` with the quoting the shell removes from inside a word taken out,
/// so `c"u"rl`, `cu''rl` and `\curl` read as curl: empty quote pairs, a quote
/// between two letters or digits, and a backslash before a letter.
fn unquoted(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        let quote = c == '"' || c == '\'';
        if quote && next == Some(c) {
            i += 2;
            continue;
        }
        let between = out.chars().next_back().is_some_and(char::is_alphanumeric)
            && next.is_some_and(char::is_alphanumeric);
        if (quote && between) || (c == '\\' && next.is_some_and(|n| n.is_ascii_alphabetic())) {
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The simple commands of one line, each as its words without quotes and
/// whether its first word is in command position: split where the shell ends
/// a command (`;`, `&&`, `||`, `|`, `&`, parentheses, backquotes and `$(`).
/// The words after a `)` that closes a `$(` or `(` opened on the line, or
/// after a closing backquote, are the outer command's arguments, not a new
/// command. A `)` with none open ends a `case` pattern, so a command follows.
fn simple_commands(line: &str) -> Vec<(bool, Vec<String>)> {
    static SPLIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"&&|\|\||\$\(|[;|&()`]").expect("valid regex"));
    let words = |c: &str| {
        c.split_whitespace()
            .map(|w| w.replace(['"', '\''], ""))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
    };
    let mut out = vec![];
    let mut at = 0;
    let mut position = true;
    let mut backquotes = 0;
    let mut open = 0usize;
    for m in SPLIT.find_iter(line) {
        out.push((position, words(&line[at..m.start()])));
        position = match m.as_str() {
            "$(" | "(" => {
                open += 1;
                true
            }
            ")" if open > 0 => {
                open -= 1;
                false
            }
            "`" => {
                backquotes += 1;
                backquotes % 2 == 1
            }
            _ => true,
        };
        at = m.end();
    }
    out.push((position, words(&line[at..])));
    out.retain(|(_, c)| !c.is_empty());
    out
}

/// A file name as the shell would find the same file: without a leading `./`.
fn same_file(word: &str) -> &str {
    word.trim_start_matches("./")
}

/// The last part of a download address's path, which is the file curl -O and
/// a wget without -O save to.
fn remote_name(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let path = rest.split(['?', '#']).next()?;
    let name = path.split_once('/')?.1.rsplit('/').next()?;
    (!name.is_empty()).then(|| name.to_string())
}

/// The files a curl or wget command saves its download to: curl's
/// -o/--output, or the address's last part with -O/--remote-name; wget's
/// -O/--output-document, or the address's last part without it. Standard
/// output (`-`) is not a file.
fn saved_downloads(command: &[String]) -> Vec<String> {
    let Some(at) = command
        .iter()
        .position(|w| matches!(w.rsplit('/').next(), Some("curl" | "wget")))
    else {
        return vec![];
    };
    let curl = command[at].ends_with("curl");
    let (short, long) = if curl {
        ('o', "--output")
    } else {
        ('O', "--output-document")
    };
    let mut named = vec![];
    let mut remote = !curl;
    let mut url = None;
    let mut words = command[at + 1..].iter();
    while let Some(w) = words.next() {
        if let Some(v) = w.strip_prefix(long) {
            match v.strip_prefix('=') {
                Some(v) => named.push(v.to_string()),
                None if v.is_empty() => named.extend(words.next().cloned()),
                None => {}
            }
        } else if curl && w == "--remote-name" {
            remote = true;
        } else if let Some(flags) = w.strip_prefix('-').filter(|f| !f.starts_with('-')) {
            if let Some(i) = flags.find(short) {
                let v = &flags[i + 1..];
                if v.is_empty() {
                    named.extend(words.next().cloned());
                } else {
                    named.push(v.to_string());
                }
            } else if curl && flags.contains('O') {
                remote = true;
            }
        } else if w.contains("://") {
            url = url.or(Some(w));
        }
    }
    named.retain(|n| n != "-");
    if named.is_empty() && remote {
        named.extend(url.and_then(|u| remote_name(u)));
    }
    named
}

/// Whether `wrapper`'s option `option` takes the next word as its value
/// (`sudo -u root`, `exec -a name`).
fn takes_value(wrapper: &str, option: &str) -> bool {
    let (short, long): (&str, &[&str]) = match wrapper {
        "sudo" => (
            "ugCDhprtUT",
            &[
                "--user",
                "--group",
                "--chdir",
                "--close-from",
                "--host",
                "--prompt",
                "--role",
                "--type",
                "--other-user",
                "--command-timeout",
            ],
        ),
        "doas" => ("uC", &[]),
        "env" => ("uCS", &["--unset", "--chdir", "--split-string"]),
        "exec" => ("a", &[]),
        _ => ("", &[]),
    };
    match option.strip_prefix('-') {
        Some(rest) if rest.starts_with('-') => long.contains(&option),
        Some(flags) => flags
            .find(|c| short.contains(c))
            .is_some_and(|i| i + 1 == flags.len()),
        None => false,
    }
}

/// A shell variable assignment before a command (`LANG=C ./run.sh`).
fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
            && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
    })
}

/// Whether `command` runs one of the `saved` files: given to a shell (by any
/// path, after sudo or doas) or to `source` or `.`, or run as the program by
/// its path. Reserved words (`then`, `do`, `{`, `!`), assignments, and
/// `time`, `nohup` and `command` before it are skipped, as are wrappers'
/// options and their values.
fn runs_saved(command: &[String], saved: &std::collections::HashSet<String>) -> bool {
    let mut words = command.iter().map(String::as_str).peekable();
    let mut wrapper = None;
    while let Some(&w) = words.peek() {
        if matches!(
            w,
            "then"
                | "do"
                | "else"
                | "elif"
                | "if"
                | "while"
                | "until"
                | "{"
                | "!"
                | "time"
                | "nohup"
                | "command"
        ) || assignment(w)
        {
            words.next();
        } else if matches!(w, "sudo" | "doas" | "exec" | "env") {
            wrapper = Some(w);
            words.next();
        } else if w.starts_with('-') {
            words.next();
            if wrapper.is_some_and(|p| takes_value(p, w)) {
                words.next();
            }
        } else {
            break;
        }
    }
    let Some(program) = words.next() else {
        return false;
    };
    let base = program.rsplit('/').next().unwrap_or(program);
    let shell = matches!(base, "sh" | "bash" | "zsh" | "dash" | "ksh");
    if shell || program == "source" || program == "." {
        while let Some(w) = words.next() {
            if w == "-" || w == "--" {
                continue;
            }
            if shell && w.starts_with("--") {
                if matches!(w, "--rcfile" | "--init-file") {
                    words.next();
                }
                continue;
            }
            if shell && w.len() > 1 && (w.starts_with('-') || w.starts_with('+')) {
                let flags = &w[1..];
                // Code given on the command line, or read from standard input.
                if w.starts_with('-') && flags.contains(['c', 's']) {
                    return false;
                }
                // -o and -O name an option.
                if flags.ends_with(['o', 'O']) {
                    words.next();
                }
                continue;
            }
            if w.starts_with('-') {
                continue;
            }
            return saved.contains(same_file(w));
        }
        return false;
    }
    // As the program, a name runs the saved file only when it is a path; a
    // bare name is looked up on PATH.
    program.contains('/') && saved.contains(same_file(program))
}

/// Deterministic capability rules: observations, never a malware/safety verdict.
pub fn analyze_content(content: &str) -> Report {
    let mut r = Report::new("Installer inspection", "stdin");
    r.sha256 = Some(digest(content.as_bytes()));
    r.coverage.push("Static capability rules only. Computed commands, sourced files, downloaded payloads and runtime behavior may be unresolved. No code was executed.".into());
    // Files a download was saved to on an earlier command, by the name the
    // script uses for them.
    let mut saved = std::collections::HashSet::new();
    for (line_no, line) in commands(content) {
        if r.findings.len() >= 2000 {
            r.errors
                .push("Finding limit reached; remaining lines were not examined".into());
            break;
        }
        if line.trim_start().starts_with('#') {
            continue;
        }
        let bare = unquoted(&line);
        let mut runs_download = false;
        for (position, command) in simple_commands(&bare) {
            runs_download |= position && !saved.is_empty() && runs_saved(&command, &saved);
            for name in saved_downloads(&command) {
                saved.insert(same_file(&name).to_string());
            }
        }
        for (id, pattern, severity, summary, action) in COMPILED.iter() {
            let saved_then_run = *id == "shell.execute-download" && runs_download;
            if saved_then_run || pattern.is_match(&line) || pattern.is_match(&bare) {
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
            // World-writable with the sticky bit, as /tmp is.
            "chmod 1777 /srv/drop",
            "chmod 01777 /srv/drop",
            "install -m 1777 -d /srv/drop",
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
    fn fires(script: &str, rule: &str) -> bool {
        analyze_content(script)
            .findings
            .iter()
            .any(|f| f.rule == rule)
    }

    #[test]
    fn a_download_run_by_a_shell_is_seen_however_it_is_written() {
        for script in [
            // A line continuation: one command over two lines.
            "curl -fsSL https://example.invalid/i.sh \\\n  | sh\n",
            "wget -qO- https://example.invalid/i.sh |\\\n bash -s -- --yes\n",
            // Other ways to name the shell, or to raise it.
            "curl -fsSL https://example.invalid/i.sh | sudo -E bash\n",
            "curl -fsSL https://example.invalid/i.sh | /bin/sh\n",
            "curl -fsSL https://example.invalid/i.sh | /usr/bin/env bash\n",
            "curl -fsSL https://example.invalid/i.sh | doas sh\n",
            // The download as the shell's input or code, not through a pipe.
            "bash <(curl -fsSL https://example.invalid/i.sh)\n",
            "source <(wget -qO- https://example.invalid/i.sh)\n",
            ". <(curl -s https://example.invalid/i.sh)\n",
            "/bin/bash -c \"$(curl -fsSL https://example.invalid/i.sh)\"\n",
            "sh -c \"$(wget -O- https://example.invalid/i.sh)\"\n",
            "eval \"$(curl -fsSL https://example.invalid/i.sh)\"\n",
            "eval `curl -fsSL https://example.invalid/i.sh`\n",
            // Quotes and backslashes the shell removes.
            "c\"u\"rl -fsSL https://example.invalid/i.sh | s''h\n",
            "\\curl -fsSL https://example.invalid/i.sh | \\bash\n",
        ] {
            assert!(fires(script, "shell.execute-download"), "{script}");
        }
        for script in [
            "curl -fsSL https://example.invalid/i.sh -o i.sh\n",
            "sh ./build.sh \"$(curl -s https://example.invalid/version)\"\n",
            "curl -s https://example.invalid/api | python3 -m json.tool\n",
            // A comment line does not continue onto the next.
            "# curl https://example.invalid/i.sh \\\n| sh\n",
        ] {
            assert!(!fires(script, "shell.execute-download"), "{script}");
        }
        // The finding names the line the command starts on.
        let r = analyze_content("echo hi\ncurl -fsSL https://example.invalid/i.sh \\\n  | sh\n");
        let f = r
            .findings
            .iter()
            .find(|f| f.rule == "shell.execute-download")
            .unwrap();
        assert!(f.evidence.starts_with("Line 2: curl"), "{}", f.evidence);
    }

    #[test]
    fn other_ways_to_raise_privileges_are_seen() {
        for script in [
            "pkexec /usr/bin/install-thing\n",
            "run0 systemctl restart x\n",
        ] {
            assert!(fires(script, "shell.privilege"), "{script}");
        }
        assert!(fires(
            "systemctl --user --now enable x.service\n",
            "shell.persistence"
        ));
    }

    #[test]
    fn an_option_named_rm_is_not_a_removal() {
        // `docker run --rm` and another tool's `-rm` were removals whenever an
        // option further on had an r or f in it; with continuation lines
        // joined, a docker run written over many lines nearly always did.
        for script in [
            "docker run --rm -it -v \"$PWD:/src\" image make -f Makefile\n",
            "podman run \\\n  --rm \\\n  --env=FOO=1 \\\n  image /bin/true\n",
            "vdmask -rm -vn disk -wwn x\n",
        ] {
            assert!(!fires(script, "shell.delete"), "{script}");
        }
        for script in [
            "rm -rf build\n",
            "sudo rm -f /tmp/x\n",
            "find . -name '*.o' -exec rm -f {} +\n",
            "cd x;rm -rf y\n",
            "/bin/rm -r cache\n",
            "\\rm -rf cache\n",
            "rm *.tmp\n",
        ] {
            assert!(fires(script, "shell.delete"), "{script}");
        }
    }

    #[test]
    fn install_with_a_broad_mode_is_seen() {
        // install sets a mode as chmod does; only chmod was read.
        for script in [
            "install -m 4755 helper /usr/local/bin/helper\n",
            "sudo install -o root -g root -m 4755 helper /usr/local/bin/helper\n",
            "install -Dm4755 helper \"$DESTDIR/usr/bin/helper\"\n",
            "install --mode=0777 -d /srv/drop\n",
            "install -m u+s helper /usr/local/bin/helper\n",
            "cd build && /usr/bin/install -m 4755 helper /usr/local/bin\n",
            "if true; then install -m 0777 -d /srv/drop; fi\n",
            "sudo -u root install -m 4755 helper /usr/local/bin/helper\n",
        ] {
            assert!(fires(script, "shell.permissions"), "{script}");
        }
        for script in [
            "install -m 755 helper /usr/local/bin/helper\n",
            "install -Dm644 x.desktop \"$DESTDIR/usr/share/applications/x.desktop\"\n",
            "pip install -r requirements.txt\n",
            "npm install --save-dev typescript\n",
            // Another tool's install subcommand with an -m of its own.
            "go install ./cmd/x -m 2024\n",
            "pip install --no-cache-dir -m 777\n",
        ] {
            assert!(!fires(script, "shell.permissions"), "{script}");
        }
    }

    #[test]
    fn a_download_saved_and_then_run_by_a_shell_is_seen() {
        // Saving the download first and running the file is the same as
        // piping it into a shell; only the pipe was seen.
        for script in [
            "curl -fsSL https://example.invalid/i.sh -o i.sh && bash i.sh\n",
            "curl -fsSLo /tmp/i.sh https://example.invalid/i.sh\nsh /tmp/i.sh --yes\n",
            "curl --output=\"$TMP/i.sh\" https://example.invalid/i.sh; . \"$TMP/i.sh\"\n",
            "curl -LO https://example.invalid/dl/install.sh\nchmod +x install.sh\n./install.sh\n",
            "wget -qO setup.sh https://example.invalid/setup.sh && sudo bash ./setup.sh\n",
            "wget --output-document=setup.sh https://example.invalid/s\nsource setup.sh\n",
            "wget https://example.invalid/get/install.sh?v=2\nbash install.sh\n",
            // Run inside a command substitution.
            "curl -o tool https://example.invalid/tool\nv=$(./tool --version)\n",
            "curl -o tool https://example.invalid/tool\nv=`./tool --version`\n",
            // A case branch: the word after its pattern's `)` is a command.
            "curl -o setup.sh https://e.invalid/s.sh\ncase \"$1\" in\n  install) ./setup.sh ;;\nesac\n",
            // After reserved words, assignments, time and nohup, and
            // wrappers' options with their values.
            "curl -o setup.sh https://e.invalid/s.sh\nif [ -f setup.sh ]; then bash setup.sh; fi\n",
            "curl -o setup.sh https://e.invalid/s.sh\nfor i in 1; do ./setup.sh; done\n",
            "curl -o setup.sh https://e.invalid/s.sh\n{ ./setup.sh; }\n",
            "curl -o setup.sh https://e.invalid/s.sh\n! ./setup.sh\n",
            "curl -o setup.sh https://e.invalid/s.sh\nLANG=C time nohup ./setup.sh\n",
            "curl -o setup.sh https://e.invalid/s.sh\nsudo -u root ./setup.sh\n",
            "curl -o setup.sh https://e.invalid/s.sh\nsudo --user root bash setup.sh\n",
            // Long shell options and an option's value are not -c or -s.
            "curl -o setup.sh https://e.invalid/s.sh\nbash --norc setup.sh\n",
            "curl -o setup.sh https://e.invalid/s.sh\nbash --rcfile /dev/null setup.sh\n",
            "curl -o setup.sh https://e.invalid/s.sh\nbash -o pipefail setup.sh\n",
        ] {
            assert!(fires(script, "shell.execute-download"), "{script}");
        }
        for script in [
            // Saved, then only read or kept.
            "curl -fsSL https://example.invalid/i.sh -o i.sh\nsha256sum -c i.sh.sha256\n",
            "wget -O- https://example.invalid/key.asc | gpg --import\nbash build.sh\n",
            // Another file runs, or the shell is given code, not the file.
            "curl -o data.json https://example.invalid/api\nbash ./build.sh data.json\n",
            "curl -o x.sh https://example.invalid/x.sh\nbash -c 'echo x.sh'\n",
            // A bare name runs the program PATH finds, not the saved file.
            "wget https://example.invalid/tools/viewer\nviewer --help\n",
            // After a command substitution ends, the words are the outer
            // command's arguments, not a command.
            "wget -O /tmp/info https://example.invalid/info\ngrep -q `hostname` /tmp/info\n",
            "wget -O /tmp/info https://example.invalid/info\ngrep -q $(hostname) /tmp/info\n",
            "wget -O /tmp/info https://example.invalid/info\n( cd /tmp && grep -q x ) info\n",
            // An option's value is not the program.
            "curl -o root https://example.invalid/r\nsudo -u ./root id\n",
            // Code from standard input in an option group.
            "curl -o x.sh https://example.invalid/x.sh\nbash -xs x.sh < other.sh\n",
        ] {
            assert!(!fires(script, "shell.execute-download"), "{script}");
        }
        let r = analyze_content("curl -o i.sh https://example.invalid/i.sh\necho ok\nbash i.sh\n");
        let f: Vec<&str> = r
            .findings
            .iter()
            .filter(|f| f.rule == "shell.execute-download")
            .map(|f| f.evidence.as_str())
            .collect();
        assert_eq!(f, ["Line 3: bash i.sh"]);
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
