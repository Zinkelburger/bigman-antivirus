//! The package-manager hook that makes dnf, apt or pacman run
//! `bigman receipt --preview` as root before a transaction commits.
//!
//! Each package manager stops the transaction when a hook's command fails,
//! and a command that cannot be started has failed. So every hook first
//! checks that the program is there and executable and does nothing when it
//! is not: a `bigman` deleted by hand, or left without its hook being removed,
//! must not stop every later install, upgrade and removal, the removal of
//! Bigman's own package among them. The check is a line of shell, in the form
//! each manager's own format gives for one:
//!
//! - apt (apt.conf(5), `DPkg::Pre-Install-Pkgs`): "The commands are invoked in
//!   order using /bin/sh; should any fail APT will abort." The value is one
//!   quoted string, which "must not include backslashes or extra quotation
//!   marks"; etckeeper ships `"if [ -x /usr/bin/etckeeper ]; then etckeeper
//!   pre-install; fi";` in the same place.
//! - pacman (alpm-hooks(5)): `Exec` is not a shell ("Command arguments are
//!   split on whitespace. Values containing whitespace should be enclosed in
//!   quotes"), and `AbortOnFail` "causes the transaction to be aborted if the
//!   hook exits non-zero". Arch's own texinfo hook is `Exec = /bin/sh -c
//!   'while read -r f; do ...; done'` with `NeedsTargets`, whose targets
//!   arrive on the shell's standard input and so on `bigman`'s.
//! - dnf5 (libdnf5-actions(8)): the command is "any executable file with
//!   arguments", split at spaces, with a space inside an argument written as
//!   backslash-space; its examples are `/usr/bin/sh -c` followed by one such
//!   argument. `raise_error=1` makes a command that "did not start" or "ended
//!   with a non-zero exit code" stop the transaction; without the option
//!   (the staging line) such an error is only logged. The staging line stays
//!   a plain command: its arguments come from repository metadata and must
//!   never pass through a shell.
//!
//! What this does not cover: a `bigman` that is there and executable but
//! cannot start (a broken install) still fails the hook and stops the
//! transaction, until the hook file is deleted.
use crate::plan::System;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Dnf,
    Apt,
    Pacman,
}

impl Manager {
    pub const ALL: [Manager; 3] = [Manager::Dnf, Manager::Apt, Manager::Pacman];
}

/// Where each manager reads hooks from.
pub fn path(manager: Manager) -> &'static str {
    match manager {
        Manager::Dnf => "/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions",
        Manager::Apt => "/etc/apt/apt.conf.d/80bigman-preview",
        Manager::Pacman => "/etc/pacman.d/hooks/bigman-preview.hook",
    }
}

/// The hook file for `manager`, calling the system-wide `bigman` at `exe`: a
/// path of plain characters, with nothing a shell or these formats would read
/// as more than a name (Bigman only ever passes `/usr/bin/bigman`).
pub fn file(manager: Manager, exe: &Path) -> String {
    let exe = exe.display().to_string();
    debug_assert!(
        exe.starts_with('/')
            && exe
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)),
        "{exe}"
    );
    const HEADER: &str = "Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.";
    match manager {
        // One action per incoming package records it; the last one previews them all
        // (dnf5 gives no local path, so the archives are found in its cache).
        Manager::Dnf => {
            let guarded = format!(
                "if [ -x {exe} ]; then exec {exe} receipt --preview --manager dnf; fi"
            )
            .replace(' ', "\\ ");
            format!(
                "# {HEADER}\n\
                 pre_transaction:*:in::{exe} receipt --stage ${{pkg.full_nevra}} ${{pkg.repo_id}} ${{pkg.location}} ${{pkg.action}}\n\
                 pre_transaction:::raise_error=1:/usr/bin/sh -c {guarded}\n"
            )
        }
        Manager::Apt => format!(
            "// {HEADER}\n\
             DPkg::Pre-Install-Pkgs {{ \"if [ -x {exe} ]; then {exe} receipt --preview --manager apt; fi\"; }};\n"
        ),
        Manager::Pacman => format!(
            "# {HEADER}\n\
             [Trigger]\nOperation = Install\nOperation = Upgrade\nType = Package\nTarget = *\n\n\
             [Action]\nDescription = Bigman install-receipt preview\nWhen = PreTransaction\n\
             Exec = /bin/sh -c 'if [ -x {exe} ]; then exec {exe} receipt --preview --manager pacman; fi'\nNeedsTargets\nAbortOnFail\n"
        ),
    }
}

/// The package manager this system uses: its package database and its program.
pub fn detect(sys: &dyn System) -> Option<Manager> {
    let has = |p: &str| sys.program(p).is_ok();
    let at = |p: &str| sys.exists(Path::new(p));
    if has("rpm")
        && (at("/var/lib/rpm") || at("/usr/lib/sysimage/rpm"))
        && (has("dnf5") || has("dnf"))
    {
        return Some(Manager::Dnf);
    }
    if has("dpkg") && at("/var/lib/dpkg/status") && has("apt-get") {
        return Some(Manager::Apt);
    }
    if has("pacman") && at("/var/lib/pacman/local") {
        return Some(Manager::Pacman);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    const BIGMAN: &str = "/usr/bin/bigman";

    #[test]
    fn each_hook_is_written_in_its_managers_own_form() {
        let exe = Path::new(BIGMAN);
        assert_eq!(
            file(Manager::Dnf, exe),
            "# Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.\n\
             pre_transaction:*:in::/usr/bin/bigman receipt --stage ${pkg.full_nevra} ${pkg.repo_id} ${pkg.location} ${pkg.action}\n\
             pre_transaction:::raise_error=1:/usr/bin/sh -c if\\ [\\ -x\\ /usr/bin/bigman\\ ];\\ then\\ exec\\ /usr/bin/bigman\\ receipt\\ --preview\\ --manager\\ dnf;\\ fi\n"
        );
        assert_eq!(
            file(Manager::Apt, exe),
            "// Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.\n\
             DPkg::Pre-Install-Pkgs { \"if [ -x /usr/bin/bigman ]; then /usr/bin/bigman receipt --preview --manager apt; fi\"; };\n"
        );
        let pacman = file(Manager::Pacman, exe);
        assert!(pacman.contains(
            "\nExec = /bin/sh -c 'if [ -x /usr/bin/bigman ]; then exec /usr/bin/bigman receipt --preview --manager pacman; fi'\nNeedsTargets\nAbortOnFail\n"
        ));
        assert!(pacman.contains("\nWhen = PreTransaction\n"));
        for m in Manager::ALL {
            let text = file(m, exe);
            // What the packages' prerm and install.sh --uninstall look for
            // to tell that a hook file is Bigman's.
            assert!(text.contains("/usr/bin/bigman receipt"), "{m:?}");
            // apt.conf values take no backslashes or extra quotation marks.
            if m == Manager::Apt {
                assert_eq!(text.matches('"').count(), 2);
                assert!(!text.contains('\\'));
            }
        }
        // The staging line's arguments come from repository metadata: it is
        // a plain command, never a shell's.
        let dnf = file(Manager::Dnf, exe);
        let stage = dnf.lines().find(|l| l.contains("--stage")).unwrap();
        assert!(!stage.contains("sh -c"), "{stage}");
    }

    /// The shell command each hook hands to `sh -c`, as the package manager
    /// would after its own unquoting, with `program` in place of bigman.
    fn guarded(manager: Manager, program: &str) -> String {
        let text = file(manager, Path::new(BIGMAN));
        let command = match manager {
            Manager::Dnf => text
                .lines()
                .find_map(|l| l.strip_prefix("pre_transaction:::raise_error=1:/usr/bin/sh -c "))
                .unwrap()
                .replace("\\ ", " "),
            Manager::Apt => text.split('"').nth(1).unwrap().to_string(),
            Manager::Pacman => text
                .lines()
                .find_map(|l| l.strip_prefix("Exec = /bin/sh -c '"))
                .and_then(|l| l.strip_suffix('\''))
                .unwrap()
                .to_string(),
        };
        command.replace(BIGMAN, program)
    }

    /// Runs a hook's shell command with `input` on standard input; the exit
    /// status and what the program printed.
    fn run(command: &str, input: &str) -> (Option<i32>, String) {
        use std::io::Write;
        let mut child = Command::new("/bin/sh")
            .arg("-c")
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // A hook whose program is missing can end before it reads anything.
        match child.stdin.take().unwrap().write_all(input.as_bytes()) {
            Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => panic!("{e}"),
            _ => {}
        }
        let out = child.wait_with_output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    #[test]
    fn a_hook_whose_program_is_missing_or_cannot_run_lets_the_transaction_go_on() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        // A stand-in for bigman: prints its arguments and what it was given
        // on standard input, and exits with the status named in the file
        // beside it (0 to continue, 1 for an Abort chosen in Bigman).
        let program = d.path().join("bigman");
        let status = d.path().join("status");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\necho \"args: $*\"\ncat\nexit \"$(cat {})\"\n",
                status.display()
            ),
        )
        .unwrap();
        let mode = |m| std::fs::set_permissions(&program, std::fs::Permissions::from_mode(m));
        let path = program.to_str().unwrap();
        for m in Manager::ALL {
            let command = guarded(m, path);
            let name = format!("{m:?}").to_lowercase();
            mode(0o755).unwrap();
            // The program runs with the hook's arguments and the package
            // manager's list on standard input, and its answer is the hook's.
            std::fs::write(&status, "0").unwrap();
            let (code, out) = run(&command, "one.deb\ntwo.deb\n");
            assert_eq!(code, Some(0), "{m:?}");
            assert_eq!(
                out,
                format!("args: receipt --preview --manager {name}\none.deb\ntwo.deb\n"),
                "{m:?}"
            );
            std::fs::write(&status, "1").unwrap();
            assert_eq!(run(&command, "").0, Some(1), "{m:?}: an Abort stops it");
            // Not executable, and not there at all: nothing runs, and the
            // transaction goes on.
            mode(0o644).unwrap();
            assert_eq!(
                run(&command, "one.deb\n"),
                (Some(0), String::new()),
                "{m:?}"
            );
            let gone = guarded(m, d.path().join("no-such-bigman").to_str().unwrap());
            assert_eq!(run(&gone, "one.deb\n"), (Some(0), String::new()), "{m:?}");
        }
    }
}
