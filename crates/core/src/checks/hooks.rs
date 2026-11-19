//! The opt-in pre-transaction hooks (plan Part F, "Active"): one file per package
//! manager that makes it run `bigman receipt --preview` as root before a
//! transaction commits. Installing one is a previewed action approved through
//! polkit; removing it is the same file deleted.
use super::{preview::Manager, receipt::Receipt};
use crate::{
    ipc::{client::Client, Request, Response},
    privileged,
    runner::{self, Cancel},
};
use anyhow::{bail, Context, Result};
use std::{
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// Where each manager reads hooks from.
pub fn hook_path(manager: Manager) -> PathBuf {
    PathBuf::from(match manager {
        Manager::Dnf => "/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions",
        Manager::Apt => "/etc/apt/apt.conf.d/80bigman-preview",
        Manager::Pacman => "/etc/pacman.d/hooks/bigman-preview.hook",
    })
}

/// The hook file for `manager`, calling the system-wide `bigman` at `exe`.
pub fn hook_file(manager: Manager, exe: &Path) -> String {
    let exe = exe.display();
    match manager {
        // One action per incoming package records it; the last one previews them all
        // (dnf5 gives no local path, so the archives are found in its cache).
        Manager::Dnf => format!(
            "# Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.\n\
             pre_transaction:*:in::{exe} receipt --stage ${{pkg.full_nevra}} ${{pkg.repo_id}} ${{pkg.location}} ${{pkg.action}}\n\
             pre_transaction:::raise_error=1:{exe} receipt --preview --manager dnf\n"
        ),
        Manager::Apt => format!(
            "// Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.\n\
             DPkg::Pre-Install-Pkgs {{ \"{exe} receipt --preview --manager apt\"; }};\n"
        ),
        Manager::Pacman => format!(
            "# Bigman install-receipt preview (opt-in from Bigman's Setup). Delete this file to turn it off.\n\
             [Trigger]\nOperation = Install\nOperation = Upgrade\nType = Package\nTarget = *\n\n\
             [Action]\nDescription = Bigman install-receipt preview\nWhen = PreTransaction\n\
             Exec = {exe} receipt --preview --manager pacman\nNeedsTargets\nAbortOnFail\n"
        ),
    }
}

/// The package manager this system uses, from the package database Bigman reads.
pub fn manager() -> Option<Manager> {
    match crate::platform::packagedb::package_db()?.manager() {
        "rpm" if runner::available("dnf5") || runner::available("dnf") => Some(Manager::Dnf),
        "dpkg" if runner::available("apt-get") => Some(Manager::Apt),
        "pacman" => Some(Manager::Pacman),
        _ => None,
    }
}

/// The package manager runs the hook as root, so the program it calls must not be
/// changeable by anyone but root: otherwise any process running as you could edit
/// it and gain root at the next update.
pub fn trusted_binary(exe: &Path) -> Result<()> {
    privileged::root_only(exe).map_err(|why| {
        anyhow::anyhow!(
            "The package manager runs this hook as root, so it needs Bigman installed system-wide: install the Bigman package for your distribution (.deb, .rpm or the Arch package). {why}, so a program running as you could replace it."
        )
    })
}

pub fn installed() -> Option<(Manager, PathBuf)> {
    [Manager::Dnf, Manager::Apt, Manager::Pacman]
        .into_iter()
        .map(|m| (m, hook_path(m)))
        .find(|(_, p)| p.exists())
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The one root command that installs (or removes) the hook, shown in the
/// preview: the manager, the hook file, its text (given to the command on
/// standard input), and the pkexec command.
pub fn plan(remove: bool) -> Result<(Manager, PathBuf, String, Vec<String>)> {
    let manager = manager().context("Bigman found no dnf, apt or pacman to add a hook to")?;
    let path = hook_path(manager);
    if remove {
        return Ok((
            manager,
            path.clone(),
            String::new(),
            privileged::pkexec(&["rm", "-f", "--", &path.to_string_lossy()])?,
        ));
    }
    let exe = runner::bigman_executable()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    trusted_binary(&exe)?;
    let content = hook_file(manager, &exe);
    let mut script = String::new();
    if manager == Manager::Dnf && !rpm_installed("libdnf5-plugin-actions") {
        script.push_str("dnf install -y libdnf5-plugin-actions && ");
    }
    script.push_str(&format!(
        "install -D -m 0644 -o root -g root /dev/stdin {}",
        quote(&path.to_string_lossy())
    ));
    Ok((manager, path, content, privileged::pkexec_script(&script)?))
}

fn rpm_installed(name: &str) -> bool {
    runner::run(
        Command::new("rpm").args(["-q", name]),
        10,
        &runner::cancel(),
    )
    .is_ok_and(|o| o.ok())
}

/// Runs the plan through pkexec; the hook text goes in on standard input.
pub fn apply(remove: bool, stop: &Cancel) -> Result<String> {
    let (manager, path, content, command) = plan(remove)?;
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]);
    let out = runner::run_with_input(&mut cmd, content.as_bytes(), 600, stop)?;
    if !out.ok() {
        bail!(
            "The hook was not {}: {}",
            if remove { "removed" } else { "installed" },
            out.stderr.trim()
        );
    }
    Ok(if remove {
        format!(
            "Removed {}. {} no longer asks Bigman before a transaction.",
            path.display(),
            manager.name()
        )
    } else {
        format!(
            "Installed {}. Before each transaction {} now shows the receipt in Bigman and waits up to a minute for Continue or Abort.",
            path.display(),
            manager.name()
        )
    })
}

/// How long the hook may spend on one transaction's preview, all told: the
/// time the app gives you to decide, and a margin. After that the transaction
/// continues, whatever the daemon is doing.
pub const ASK_LIMIT: Duration = Duration::from_secs(super::preview::DECISION_SECS + 15);

/// The account whose Bigman sees the preview. Run as root, as the hooks are:
/// whoever ran sudo or pkexec, else whoever logged in (the audit login UID,
/// which su keeps and nobody but root can change). None, and so nobody asked
/// and the transaction continuing, for updates root starts itself: systemd
/// timers, PackageKit, a root login. Other accounts' daemons are never asked,
/// so no other account can stop or hold up root's transaction. Run as anyone
/// else, that account.
pub fn asking_uid() -> Option<u32> {
    let me = unsafe { libc::geteuid() };
    if me != 0 {
        return Some(me);
    }
    super::preview::invoking_uid()
        .or_else(|| login_uid(Path::new("/proc/self/loginuid")))
        .filter(|uid| *uid != 0)
}

/// The audit login UID in `path`; None when unset.
fn login_uid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path)
        .ok()?
        .trim()
        .parse()
        .ok()
        .filter(|uid| *uid != u32::MAX)
}

/// Where account `uid`'s daemon listens under `run_user` (/run/user), when the
/// folders on the way and the socket are that account's own and not links.
pub fn daemon_socket(run_user: &Path, uid: u32) -> Result<PathBuf> {
    let dir = run_user.join(uid.to_string());
    let socket = dir.join("bigman/bigmand.sock");
    for (path, want_dir) in [
        (dir.clone(), true),
        (dir.join("bigman"), true),
        (socket.clone(), false),
    ] {
        let meta = std::fs::symlink_metadata(&path)
            .with_context(|| format!("No Bigman daemon at {}", path.display()))?;
        let kind = if want_dir {
            meta.is_dir()
        } else {
            meta.file_type().is_socket()
        };
        if !kind || meta.uid() != uid {
            bail!("{} is not UID {uid}'s own", path.display());
        }
    }
    Ok(socket)
}

/// Shows the receipt to the daemon at `socket`, which must be served by
/// account `uid`, and waits for its decision. Ok(false) only when it answered
/// Abort; an error, which lets the transaction continue, for anything else: no
/// daemon, one run by another account, a reply that does not come or comes a
/// byte at a time. The whole exchange ends after `limit`. `connected` runs
/// once the daemon is found.
pub fn ask(
    socket: &Path,
    uid: u32,
    receipt: &Receipt,
    limit: Duration,
    connected: impl FnOnce() + Send + 'static,
) -> Result<bool> {
    let (done, answer) = std::sync::mpsc::channel();
    let (socket, receipt) = (socket.to_path_buf(), receipt.clone());
    // A thread, so a daemon that never finishes its reply cannot keep the
    // package manager waiting: past the limit it is left behind, and it ends
    // when the hook exits.
    std::thread::spawn(move || {
        let exchange = || -> Result<bool> {
            let mut client = Client::connect_to(&socket)?;
            let peer = client.peer_uid()?;
            if peer != uid {
                bail!(
                    "{} is served by UID {peer}, not UID {uid}",
                    socket.display()
                );
            }
            connected();
            client.set_timeout(Some(limit))?;
            client.set_write_timeout(Some(limit))?;
            Ok(
                match client.request(Request::PreviewTransaction {
                    receipt: Box::new(receipt),
                })? {
                    Response::Decision(d) => d.proceed,
                    _ => true,
                },
            )
        };
        let _ = done.send(exchange());
    });
    answer
        .recv_timeout(limit)
        .unwrap_or_else(|_| bail!("Bigman did not answer within {} s", limit.as_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_files_call_the_given_binary() {
        let exe = Path::new("/usr/bin/bigman");
        let dnf = hook_file(Manager::Dnf, exe);
        assert!(dnf.contains("pre_transaction:*:in::/usr/bin/bigman receipt --stage ${pkg.full_nevra} ${pkg.repo_id} ${pkg.location} ${pkg.action}"));
        assert!(dnf.contains(
            "pre_transaction:::raise_error=1:/usr/bin/bigman receipt --preview --manager dnf"
        ));
        assert!(hook_file(Manager::Apt, exe).contains(
            "DPkg::Pre-Install-Pkgs { \"/usr/bin/bigman receipt --preview --manager apt\"; };"
        ));
        let pacman = hook_file(Manager::Pacman, exe);
        assert!(
            pacman.contains("When = PreTransaction")
                && pacman.contains("NeedsTargets")
                && pacman.contains("AbortOnFail")
        );
    }

    /// A socket under $XDG_RUNTIME_DIR (temporary folders' paths can be too
    /// long for one), served by `serve` on each connection in turn.
    fn server(
        serve: impl Fn(std::os::unix::net::UnixStream) + Send + 'static,
    ) -> (tempfile::TempDir, PathBuf) {
        let base =
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = tempfile::Builder::new()
            .prefix("bigman-hook")
            .tempdir_in(base)
            .unwrap();
        let path = dir.path().join("s.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                serve(stream);
            }
        });
        (dir, path)
    }

    fn receipt() -> Receipt {
        super::super::preview::build(Manager::Dnf, &[], "dnf upgrade", &runner::cancel())
    }

    fn me() -> u32 {
        unsafe { libc::geteuid() }
    }

    /// A daemon that answers with `proceed`.
    fn decides(proceed: bool) -> impl Fn(std::os::unix::net::UnixStream) + Send + 'static {
        move |stream| {
            let mut input = std::io::BufReader::new(stream.try_clone().unwrap());
            let Ok(Some(frame)) = crate::ipc::read_frame::<crate::ipc::ClientFrame>(&mut input)
            else {
                return;
            };
            let response = Response::Decision(crate::ipc::Decision {
                id: "x".into(),
                proceed,
                by: "you".into(),
            });
            let _ = crate::ipc::write_frame(
                &mut &stream,
                &crate::ipc::ServerFrame {
                    id: frame.id,
                    response,
                },
            );
        }
    }

    #[test]
    fn only_the_asking_accounts_own_daemon_can_stop_a_transaction() {
        let (_d, path) = server(decides(false));
        let limit = Duration::from_secs(10);
        assert!(!ask(&path, me(), &receipt(), limit, || {}).unwrap());
        // The same answer from a daemon another account runs is not asked for.
        let other = ask(&path, me() + 1, &receipt(), limit, || {}).unwrap_err();
        assert!(other.to_string().contains("is served by UID"), "{other}");
        let (_d, path) = server(decides(true));
        assert!(ask(&path, me(), &receipt(), limit, || {}).unwrap());
    }

    #[test]
    fn a_daemon_that_never_finishes_its_reply_cannot_hold_the_transaction() {
        // One reads and never answers; one answers a byte at a time, each
        // within any per-read timeout, and never finishes the line.
        let silent = |stream: std::os::unix::net::UnixStream| {
            std::thread::spawn(move || {
                let _keep = stream;
                std::thread::sleep(Duration::from_secs(30));
            });
        };
        let drip = |stream: std::os::unix::net::UnixStream| {
            std::thread::spawn(move || {
                use std::io::Write;
                for _ in 0..300 {
                    if (&stream).write_all(b" ").is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        };
        for (name, d) in [("silent", server(silent)), ("drip", server(drip))] {
            let started = std::time::Instant::now();
            let e = ask(&d.1, me(), &receipt(), Duration::from_secs(2), || {}).unwrap_err();
            assert!(
                e.to_string().contains("did not answer within 2 s"),
                "{name}: {e}"
            );
            assert!(started.elapsed() < Duration::from_secs(4), "{name}");
        }
        // Nothing listening: continue at once.
        assert!(ask(
            Path::new("/nonexistent/bigmand.sock"),
            me(),
            &receipt(),
            Duration::from_secs(2),
            || {}
        )
        .is_err());
    }

    #[test]
    fn the_daemon_is_looked_for_only_in_the_accounts_own_folders() {
        use std::os::unix::fs::PermissionsExt;
        let base =
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let run = tempfile::Builder::new()
            .prefix("bigman-run")
            .tempdir_in(base)
            .unwrap();
        let dir = run.path().join(me().to_string());
        std::fs::create_dir_all(dir.join("bigman")).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(daemon_socket(run.path(), me()).is_err(), "no socket yet");
        let _listener =
            std::os::unix::net::UnixListener::bind(dir.join("bigman/bigmand.sock")).unwrap();
        assert_eq!(
            daemon_socket(run.path(), me()).unwrap(),
            dir.join("bigman/bigmand.sock")
        );
        // Owned by someone else: not that account's daemon.
        assert!(daemon_socket(run.path(), me() + 1).is_err());
        // A link on the way is refused, wherever it points.
        let elsewhere = run.path().join("elsewhere");
        std::fs::rename(dir.join("bigman"), &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.join("bigman")).unwrap();
        assert!(daemon_socket(run.path(), me())
            .unwrap_err()
            .to_string()
            .contains("is not UID"));
    }

    #[test]
    fn the_login_uid_is_read_and_unset_means_nobody() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("loginuid");
        std::fs::write(&file, "1000").unwrap();
        assert_eq!(login_uid(&file), Some(1000));
        std::fs::write(&file, "4294967295").unwrap();
        assert_eq!(login_uid(&file), None);
        assert_eq!(login_uid(&d.path().join("missing")), None);
    }

    #[test]
    fn a_binary_you_can_change_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bigman");
        std::fs::write(&exe, "").unwrap();
        let err = trusted_binary(&exe).unwrap_err().to_string();
        assert!(err.contains("needs Bigman installed system-wide"), "{err}");
        assert!(err.contains("is not owned by root"), "{err}");
        assert!(
            trusted_binary(Path::new("/usr/bin/sh")).is_ok() || !Path::new("/usr/bin/sh").exists()
        );
    }
}
