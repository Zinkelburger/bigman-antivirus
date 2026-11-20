//! The real system: programs by full path, unit states, files and accounts.
use crate::{plan::System, plan::UnitState, ENVIRONMENT};
use std::{
    collections::BTreeMap,
    ffi::{CStr, CString},
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Where system programs live. Directories a user may add to PATH are never searched.
pub const SYSTEM_DIRS: &[&str] = &["/usr/bin", "/usr/sbin", "/bin", "/sbin"];

/// Tests only: a folder of stand-ins for pkexec and the programs root runs, so
/// the integration tests exercise administrator changes without root. Honoured
/// only by debug builds, and never by a process running as root, so neither a
/// release build nor anything pkexec or sudo starts can be pointed at them. A
/// stand-in owned by root, or setuid or setgid, is refused.
pub const STAND_INS: &str = "BIGMAN_TEST_STAND_INS";

/// The stand-in folder, when this build and this process may use one.
pub fn stand_ins_from_env() -> Option<PathBuf> {
    if !cfg!(debug_assertions) || unsafe { libc::geteuid() } == 0 {
        return None;
    }
    std::env::var_os(STAND_INS).map(PathBuf::from)
}

/// The word a test suite asks each Bigman program with, before it starts,
/// whether that program honours [`STAND_INS`]: `bigman-admin --test-stand-ins`,
/// `bigmand --inspect-child test-stand-ins` and
/// `bigman receipt --manager test-stand-ins`. A suite that makes administrator
/// changes with stand-ins would reach the real pkexec with a program that does
/// not (a release build), so it must not start with one.
pub const STAND_INS_PROBE: &str = "test-stand-ins";

/// The answer to [`STAND_INS_PROBE`], as an exit status: 0, with the folder on
/// standard output, when this process takes its programs from `stand_ins`; 1
/// when it runs the system's own. Reads and changes nothing.
pub fn answer_stand_ins_probe(stand_ins: Option<&Path>) -> i32 {
    match stand_ins {
        Some(dir) => {
            println!("{}", dir.display());
            0
        }
        None => {
            eprintln!(
                "This program runs the system's own programs: it does not honour {STAND_INS} (only a debug build does, never as root, and only when the variable is set)."
            );
            1
        }
    }
}

/// The system's own copy of `name`, by full path, when root alone could have
/// put it there; or, with a stand-in folder, the stand-in from it and nowhere else.
pub fn system_program(name: &str, stand_ins: Option<&Path>) -> Result<PathBuf, String> {
    // A path this lookup gave earlier is checked again rather than looked up.
    if let Some((dir, file)) = name.rsplit_once('/') {
        let again = system_program(file, stand_ins)?;
        if file.is_empty() || again.parent() != Some(Path::new(dir)) {
            return Err(format!("{name} is not a system program"));
        }
        return Ok(again);
    }
    if name.is_empty() || name.starts_with('.') {
        return Err(format!("{name:?} is not a program name"));
    }
    if let Some(dir) = stand_ins {
        return stand_in(dir, name);
    }
    let path = SYSTEM_DIRS
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
        .ok_or_else(|| format!("{name} is not installed in /usr/bin or /usr/sbin"))?;
    bigman_canary_helper::trust::root_only(&path)?;
    Ok(path)
}

pub fn stand_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = dir.join(name);
    let meta = std::fs::metadata(&path)
        .map_err(|_| format!("No stand-in for {name} in {}", dir.display()))?;
    if meta.uid() == 0 || meta.mode() & 0o6000 != 0 {
        return Err(format!(
            "{} is root's or setuid, so it is not a stand-in",
            path.display()
        ));
    }
    Ok(path)
}

/// A command for a program root runs: nothing inherited but the fixed environment.
pub fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.env_clear()
        .envs(ENVIRONMENT.iter().copied())
        .current_dir("/")
        .stdin(Stdio::null());
    c
}

/// Runs a reading command and returns its standard output.
fn output(program: &Path, args: &[&str]) -> Result<String, String> {
    let o = command(program)
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run {}: {e}", program.display()))?;
    if !o.status.success() {
        return Err(format!(
            "{} {} did not complete: {}",
            program.display(),
            args.join(" "),
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// `systemctl show` blocks keyed by Id.
pub fn parse_units(text: &str) -> BTreeMap<String, UnitState> {
    text.split("\n\n")
        .filter_map(|block| {
            let mut id = None;
            let mut s = UnitState::default();
            for line in block.lines() {
                match line.split_once('=') {
                    Some(("Id", v)) => id = Some(v.to_string()),
                    Some(("LoadState", v)) => s.load = v.into(),
                    Some(("UnitFileState", v)) => s.enabled = v.into(),
                    Some(("ActiveState", v)) => s.active = v.into(),
                    _ => {}
                }
            }
            Some((id?, s))
        })
        .collect()
}

/// A login name as Bigman passes it to usermod and gpasswd.
pub fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn passwd_name(uid: u32) -> Option<String> {
    let mut buf = vec![0u8; 16384];
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let rc =
        unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr().cast(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(pw.pw_name) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// What the plans read on this computer.
pub struct RealSystem {
    /// The stand-in folder (tests only; see [`STAND_INS`]).
    pub stand_ins: Option<PathBuf>,
    /// PKEXEC_UID as pkexec set it, read before the environment was cleared.
    pub pkexec_uid: Option<String>,
}

impl RealSystem {
    /// For a process running as you (the daemon's explanation and fallback).
    pub fn for_you() -> Self {
        Self {
            stand_ins: stand_ins_from_env(),
            pkexec_uid: None,
        }
    }
}

impl System for RealSystem {
    fn units(&self, names: &[&str]) -> Result<BTreeMap<String, UnitState>, String> {
        let systemctl = self.program("systemctl")?;
        let mut args = vec![
            "show",
            "--no-pager",
            "--property=Id,LoadState,UnitFileState,ActiveState",
            "--",
        ];
        args.extend(names);
        Ok(parse_units(&output(&systemctl, &args)?))
    }

    fn exists(&self, path: &Path) -> bool {
        path.symlink_metadata().is_ok()
    }

    fn read(&self, path: &Path) -> Option<String> {
        let f = std::fs::File::open(path).ok()?;
        if !f.metadata().ok()?.is_file() {
            return None;
        }
        let mut text = String::new();
        f.take(64 * 1024).read_to_string(&mut text).ok()?;
        Some(text)
    }

    fn program(&self, name: &str) -> Result<PathBuf, String> {
        system_program(name, self.stand_ins.as_deref())
    }

    fn root_only(&self, path: &Path) -> Result<(), String> {
        bigman_canary_helper::trust::root_only(path)
    }

    fn invoking_user(&self) -> Result<(u32, String), String> {
        let uid = if self.is_root() {
            self.pkexec_uid
                .as_deref()
                .and_then(|u| u.parse::<u32>().ok())
                .ok_or("This operation is for the account that asked, which pkexec names in PKEXEC_UID; it is not set, so run it through pkexec.")?
        } else {
            unsafe { libc::getuid() }
        };
        let name =
            passwd_name(uid).ok_or_else(|| format!("UID {uid} is not in the password database"))?;
        if !plain_name(&name) {
            return Err(format!("Unexpected login name {name:?}"));
        }
        Ok((uid, name))
    }

    fn group_members(&self, group: &str) -> Option<Vec<String>> {
        let name = CString::new(group).ok()?;
        let mut buf = vec![0u8; 65536];
        let mut gr: libc::group = unsafe { std::mem::zeroed() };
        let mut out: *mut libc::group = std::ptr::null_mut();
        let rc = unsafe {
            libc::getgrnam_r(
                name.as_ptr(),
                &mut gr,
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut out,
            )
        };
        if rc != 0 || out.is_null() {
            return None;
        }
        let mut members = vec![];
        let mut p = gr.gr_mem;
        while !p.is_null() && !unsafe { *p }.is_null() {
            members.push(unsafe { CStr::from_ptr(*p) }.to_string_lossy().into_owned());
            p = unsafe { p.add(1) };
        }
        Some(members)
    }

    fn rpm_installed(&self, name: &str) -> bool {
        self.program("rpm").is_ok_and(|rpm| {
            command(&rpm)
                .args(["-q", "--", name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
    }

    fn is_root(&self) -> bool {
        unsafe { libc::geteuid() == 0 }
    }

    fn zones(&self) -> Result<Vec<String>, String> {
        let names = self.firewalld_config(
            "/org/fedoraproject/FirewallD1/config",
            "",
            "getZoneNames",
            &[],
        )?;
        Ok(names
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|z| z.as_str().map(String::from))
            .collect())
    }

    fn zone_ports(&self, zone: &str) -> Result<Vec<String>, String> {
        let path = self.firewalld_config(
            "/org/fedoraproject/FirewallD1/config",
            "",
            "getZoneByName",
            &["s", zone],
        )?;
        let path = path
            .as_str()
            .ok_or_else(|| format!("firewalld did not name the zone {zone}"))?
            .to_string();
        let ports = self.firewalld_config(&path, ".zone", "getPorts", &[])?;
        Ok(ports
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some(format!("{}/{}", p[0].as_str()?, p[1].as_str()?)))
            .collect())
    }
}

impl RealSystem {
    /// One read of firewalld's saved settings over D-Bus, the first value it
    /// returns. Never interactive: run as the person (an explanation, a
    /// preview), `firewall-cmd --permanent` asks polkit and can put a password
    /// dialog on the desktop just to read, while a refused read here is only an
    /// error. As root it reads the same settings the same way, so the steps an
    /// explanation works out are the steps the run works out.
    fn firewalld_config(
        &self,
        object: &str,
        iface: &str,
        method: &str,
        args: &[&str],
    ) -> Result<serde_json::Value, String> {
        let busctl = self.program("busctl")?;
        let iface = format!("org.fedoraproject.FirewallD1.config{iface}");
        let mut argv = vec![
            "--system",
            "--allow-interactive-authorization=no",
            "--json=short",
            "call",
            "org.fedoraproject.FirewallD1",
            object,
            iface.as_str(),
            method,
        ];
        argv.extend(args);
        let text = output(&busctl, &argv)?;
        let mut v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("firewalld's answer to {method} could not be read: {e}"))?;
        Ok(v["data"][0].take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_come_from_system_directories_and_stand_ins_only_from_theirs() {
        if Path::new("/usr/bin/sh").exists() || Path::new("/bin/sh").exists() {
            let sh = system_program("sh", None).unwrap();
            assert!(sh.is_absolute() && sh.ends_with("sh"));
            assert_eq!(system_program(&sh.to_string_lossy(), None).unwrap(), sh);
        }
        for bad in [
            "",
            "./sh",
            "/home/ana/sh",
            "../sh",
            "/usr/bin/",
            "/usr/local/bin/sh",
            ".hidden",
        ] {
            assert!(system_program(bad, None).is_err(), "{bad}");
        }
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("systemctl"), "").unwrap();
        assert_eq!(
            system_program("systemctl", Some(d.path())).unwrap(),
            d.path().join("systemctl")
        );
        assert!(system_program("pkexec", Some(d.path())).is_err());
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            d.path().join("systemctl"),
            std::fs::Permissions::from_mode(0o4755),
        )
        .unwrap();
        assert!(stand_in(d.path(), "systemctl").is_err(), "a setuid file");
        assert!(system_program("bigman-no-such-program", None)
            .unwrap_err()
            .contains("not installed"));
    }

    #[test]
    fn unit_blocks_are_read_by_id() {
        let text = "Id=ssh.service\nLoadState=loaded\nUnitFileState=enabled\nActiveState=active\n\nId=sshd.socket\nLoadState=not-found\nUnitFileState=\nActiveState=inactive\n";
        let u = parse_units(text);
        assert!(u["ssh.service"].is_enabled() && u["ssh.service"].is_active());
        assert!(!u["sshd.socket"].installed());
        assert!(
            plain_name("ana.b-c_1") && !plain_name("-x") && !plain_name("a b") && !plain_name("")
        );
    }

    /// An explanation runs as the person, in their desktop session: a read
    /// that asks polkit (firewall-cmd --permanent does, for firewalld's saved
    /// settings) would put a password dialog on the screen just to preview.
    #[test]
    fn reads_never_ask_for_authorization() {
        let code = include_str!("system.rs");
        let code = &code[..code.find("#[cfg(test)]").unwrap()];
        assert!(
            !code.contains("program(\"firewall-cmd\")"),
            "firewall-cmd is a step, never a read"
        );
        assert_eq!(
            code.matches("program(\"busctl\")").count(),
            code.matches("--allow-interactive-authorization=no").count()
        );
    }

    #[test]
    fn your_own_account_is_the_one_explained_for() {
        let you = RealSystem::for_you();
        if unsafe { libc::geteuid() } != 0 {
            if let Ok((uid, _)) = you.invoking_user() {
                assert_eq!(uid, unsafe { libc::getuid() });
            }
        }
    }
}
