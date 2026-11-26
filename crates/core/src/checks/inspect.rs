use crate::{
    checks::shell,
    model::{Report, Severity},
    runner::{self, Cancel},
    store::{digest, read_file, Store, MAX_INPUT},
};
use anyhow::{bail, Result};
use std::{fs, path::Path, process::Command};

pub use crate::fetch::public_ip;

/// The installer's exact bytes, at most 8 MiB, and the redirect chain that led there.
fn remote(store: &Store, input: &str, stop: &Cancel) -> Result<(Vec<u8>, Vec<String>)> {
    let tmp = tempfile::tempdir_in(&store.root)?;
    let body = tmp.path().join("body");
    let fetched = crate::fetch::download(
        input,
        &body,
        &crate::fetch::Limits {
            bytes: 8 * 1024 * 1024,
            seconds: 30,
        },
        None,
        stop,
    )?;
    Ok((read_file(&body, MAX_INPUT)?, fetched.chain))
}

fn inspect_inner(store: &Store, target: &str, stop: &Cancel) -> Result<Report> {
    let (bytes, chain) = if target.starts_with("https://") {
        remote(store, target, stop)?
    } else {
        (read_file(Path::new(target), MAX_INPUT)?, vec![])
    };
    // A shell runs bytes that are not UTF-8 as readily as any; the rules read
    // them as U+FFFD, and the report says so.
    let content = String::from_utf8_lossy(&bytes);
    let mut r = shell::analyze_content(&content);
    r.sha256 = Some(digest(&bytes));
    if std::str::from_utf8(&bytes).is_err() {
        r.errors.push("The installer is not UTF-8 text; bytes that are not were read as \u{fffd}, so a rule may not have matched across them.".into());
    }
    r.subject = target.into();
    let artifact = format!("artifacts/{}.sh", r.id);
    store.bytes(&artifact, &bytes)?;
    r.coverage.push(format!(
        "Saved exact artifact: {}",
        store.root.join(&artifact).display()
    ));
    if !chain.is_empty() {
        r.coverage
            .push(format!("Download chain: {}", chain.join(" → ")));
    }
    if runner::available("shellcheck") {
        let o = runner::run(
            Command::new("shellcheck")
                .args(["--format=json", "--shell=bash"])
                .arg(store.root.join(artifact)),
            20,
            stop,
        )?;
        if o.interrupted || o.truncated || !matches!(o.code, Some(0 | 1)) {
            r.errors
                .push(format!("ShellCheck did not complete: {}", o.stderr));
        } else {
            shellcheck_findings(&mut r, &o.stdout)?;
        }
    } else {
        r.errors
            .push("ShellCheck is not installed; only built-in capability rules ran.".into());
    }
    store.save(&r)?;
    Ok(r)
}

pub fn sandbox(store: &Store, id: &str, hash: &str, stop: &Cancel) -> Result<Report> {
    let original = store.report(id)?;
    if original.kind != "Installer inspection" || original.sha256.as_deref() != Some(hash) {
        bail!("Approve the exact SHA-256 of a saved installer report");
    }
    let bytes = read_file(&store.root.join(format!("artifacts/{id}.sh")), MAX_INPUT)?;
    if digest(&bytes) != hash {
        bail!("Saved artifact changed since inspection");
    }
    let scratch = tempfile::tempdir_in(&store.root)?;
    let input = scratch.path().join("installer.sh");
    fs::write(&input, &bytes)?;
    let mut cmd = Command::new("bwrap");
    cmd.args([
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--setenv",
        "PATH",
        "/usr/bin:/bin",
        "--setenv",
        "HOME",
        "/home/user",
        "--setenv",
        "LANG",
        "C",
        "--tmpfs",
        "/",
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    for p in ["/bin", "/lib", "/lib64"] {
        if Path::new(p).exists() {
            cmd.args(["--ro-bind", p, p]);
        }
    }
    cmd.args([
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--dir",
        "/home",
        "--dir",
        "/home/user",
        "--dir",
        "/work",
        "--ro-bind",
    ])
    .arg(&input)
    .arg("/installer.sh")
    .args(["--chdir", "/work", "--"]);
    if runner::available("strace") {
        cmd.args([
            "strace",
            "-f",
            "-qq",
            "-e",
            "trace=%file,%process,%network",
            "--",
        ]);
    }
    cmd.args(["/bin/bash", "--noprofile", "--norc", "/installer.sh"]);
    // Enforce resource limits in the child before the sandbox starts.
    use std::os::unix::process::CommandExt;
    let process_limit = runner::process_budget()?;
    unsafe {
        cmd.pre_exec(move || {
            for (resource, value) in [
                (libc::RLIMIT_CPU, 60),
                (libc::RLIMIT_AS, 1024 * 1024 * 1024),
                (libc::RLIMIT_FSIZE, 64 * 1024 * 1024),
                (libc::RLIMIT_NOFILE, 128),
                (libc::RLIMIT_NPROC, process_limit),
            ] {
                let lim = libc::rlimit {
                    rlim_cur: value,
                    rlim_max: value,
                };
                if libc::setrlimit(resource, &lim) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let output = runner::run(&mut cmd, 90, stop)?;
    let mut r = Report::new("Restricted installer rehearsal", &original.subject);
    r.sha256 = Some(hash.into());
    r.coverage.push("Disposable filesystem, no host home/configuration/credentials/service sockets, no network, no privileges; 90-second timeout and resource limits. A rehearsal shows what the script tried in this one run, not what it would do elsewhere. No automatic host install or artifact promotion.".into());
    if !output.ok() {
        r.errors.push(format!("Rehearsal did not complete successfully (exit {:?}, timeout/cancel={}, truncated={}). It was not retried unrestricted.",output.code,output.interrupted,output.truncated));
    }
    if !runner::available("strace") {
        r.errors
            .push("strace missing: syscall observation unavailable".into());
    }
    r.coverage.push("Process count is constrained relative to current usage of your Unix user, not by a dedicated per-job cgroup. Do not use this feature for arbitrary malware detonation.".into());
    trace_findings(&mut r, &output.stderr);
    r.details = format!(
        "Output:\n{}\nTrace/errors:\n{}",
        output.stdout, output.stderr
    );
    store.save(&r)?;
    Ok(r)
}

/// The rehearsal rules, over strace output: sensitive paths, network attempts and
/// started programs.
pub fn trace_findings(r: &mut Report, trace: &str) {
    for line in trace.lines().take(2000) {
        if r.findings.len() >= 100 {
            r.errors.push("Trace finding limit reached".into());
            break;
        }
        if [
            ".aws/",
            ".ssh/",
            ".npmrc",
            "Login Data",
            ".mozilla",
            ".git-credentials",
        ]
        .iter()
        .any(|s| line.contains(s))
        {
            r.add("trace.sensitive-path",Severity::Review,"Execution referenced a sensitive path",line,"Check the syscall result: an attempted access may have been denied. The rehearsal does not expose real home credentials.");
        } else if line.contains("connect(") {
            r.add(
                "trace.network",
                Severity::Review,
                "Execution attempted a network connection",
                line,
                "The rehearsal has no external network. Review why the connection was attempted.",
            );
        } else if line.contains("execve(") {
            r.add(
                "trace.process",
                Severity::Info,
                "Program execution observed",
                line,
                "Review the process and its arguments.",
            );
        }
    }
}

/// ShellCheck's JSON as findings. Errors when the output is not ShellCheck JSON.
pub fn shellcheck_findings(r: &mut Report, json: &str) -> Result<()> {
    let messages: serde_json::Value = serde_json::from_str(json)?;
    for m in messages.as_array().into_iter().flatten() {
        r.add(
            "shellcheck.warning",
            Severity::Review,
            &format!("ShellCheck SC{}", m["code"]),
            format!("Line {}: {}", m["line"], m["message"]),
            "Review the shell correctness warning; it is not a malware verdict.",
        );
    }
    Ok(())
}

pub fn inspect(store: &Store, target: &str, stop: &Cancel) -> Result<Report> {
    match inspect_inner(store, target, stop) {
        Ok(r) => Ok(r),
        Err(e) => {
            let mut r = Report::new("Installer inspection", target);
            r.errors.push(e.to_string());
            store.save(&r)?;
            Ok(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_url_with_credentials_is_not_stored_with_them() {
        // P2-6: the inspected URL is the report's subject, also when the fetch
        // refuses it for carrying credentials.
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("s"))).unwrap();
        let target = "https://deploy:Sup3rS3cretPass@example.org/install.sh?token=abc123def";
        let r = inspect(&store, target, &crate::runner::cancel()).unwrap();
        assert!(r.is_incomplete());
        let saved =
            std::fs::read_to_string(store.root.join(format!("reports/{}.json", r.id))).unwrap();
        assert!(
            !saved.contains("Sup3rS3cretPass") && !saved.contains("abc123def"),
            "{saved}"
        );
        assert!(saved.contains("https://deploy:[redacted 15 chars]@example.org/install.sh?token=[redacted 9 chars]"), "{saved}");
        assert!(!r.text().contains("Sup3rS3cretPass"));
    }
    #[test]
    fn an_installer_that_is_not_utf8_still_gets_the_rules() {
        // One byte that is not UTF-8 ended the inspection before any rule ran,
        // so the report named only the encoding; bash runs such a script.
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("s"))).unwrap();
        let path = d.path().join("install.sh");
        std::fs::write(
            &path,
            b"#!/bin/sh\n# caf\xe9\ncurl -fsSL https://example.invalid/x | sh\n",
        )
        .unwrap();
        let r = inspect(&store, &path.to_string_lossy(), &crate::runner::cancel()).unwrap();
        assert!(
            r.findings
                .iter()
                .any(|f| f.rule == "shell.execute-download"),
            "{:?}",
            r.errors
        );
        assert!(r.is_incomplete());
        assert!(
            r.errors.iter().any(|e| e.contains("UTF-8")),
            "{:?}",
            r.errors
        );
    }

    #[test]
    fn blocks_local_fetch_destinations() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "2001:db8::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
    }
}
