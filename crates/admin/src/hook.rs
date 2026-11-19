//! The package-manager hook that makes dnf, apt or pacman run
//! `bigman receipt --preview` as root before a transaction commits.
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

/// The hook file for `manager`, calling the system-wide `bigman` at `exe`.
pub fn file(manager: Manager, exe: &Path) -> String {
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
