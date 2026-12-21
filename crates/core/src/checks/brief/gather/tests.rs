use super::*;

/// A folder made to look like a small server.
struct Fake(tempfile::TempDir);

impl Fake {
    fn new() -> Fake {
        let f = Fake(tempfile::tempdir().unwrap());
        f.write("/etc/passwd", "root:x:0:0:root:/root:/bin/bash\ndaemon:x:1:1::/usr/sbin:/usr/sbin/nologin\ndeploy:x:1000:1000:,,,:/home/deploy:/bin/bash\n");
        f.write("/proc/sys/kernel/hostname", "web1\n");
        f.write("/proc/sys/net/ipv4/ip_local_port_range", "32768\t60999\n");
        f
    }
    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path.trim_start_matches('/'))
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.path(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn link(&self, path: &str, target: &str) {
        let p = self.path(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, p).unwrap();
    }
    fn process(&self, pid: u32, name: &str, exe: &str, socket: Option<u64>) {
        self.write(&format!("/proc/{pid}/comm"), &format!("{name}\n"));
        self.write(
            &format!("/proc/{pid}/cmdline"),
            "SECRET-ON-THE-COMMAND-LINE",
        );
        self.write(
            &format!("/proc/{pid}/environ"),
            "TOKEN=SECRET-IN-THE-ENVIRONMENT",
        );
        self.link(&format!("/proc/{pid}/exe"), exe);
        if let Some(inode) = socket {
            self.link(&format!("/proc/{pid}/fd/3"), &format!("socket:[{inode}]"));
        }
    }
}

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPPpQFZtq1ipdMtRWzakAiiWvF0rBqugdNwS12wVgQRU";

fn facts(read: impl FnOnce(&Machine, &mut Facts), f: &Fake) -> Facts {
    let stop = runner::cancel();
    let m = Machine::new(f.0.path().into(), &stop);
    let mut facts = Facts::default();
    read(&m, &mut facts);
    facts
}

#[test]
fn keys_are_read_for_every_account_and_wherever_sshd_looks() {
    let f = Fake::new();
    f.write(
        "/root/.ssh/authorized_keys",
        &format!("{KEY} owner laptop\n"),
    );
    f.write(
        "/home/deploy/.ssh/authorized_keys",
        &format!("restrict,command=\"/bin/deploy\" {KEY} ci\n"),
    );
    f.write(
        "/usr/sbin/.ssh/authorized_keys2",
        &format!("{KEY} hidden\n"),
    );
    f.write(
        "/etc/ssh/sshd_config.d/10-keys.conf",
        "AuthorizedKeysFile .ssh/authorized_keys /etc/ssh/keys/%u\n",
    );
    f.write("/etc/ssh/keys/deploy", &format!("{KEY} central\n"));
    let got = facts(keys, &f);
    let found: Vec<(&str, &str, &str)> = got
        .keys
        .iter()
        .map(|k| (k.account.as_str(), k.file.as_str(), k.comment.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            ("root", "/root/.ssh/authorized_keys", "owner laptop"),
            ("deploy", "/home/deploy/.ssh/authorized_keys", "ci"),
            ("deploy", "/etc/ssh/keys/deploy", "central"),
            ("daemon", "/usr/sbin/.ssh/authorized_keys2", "hidden"),
        ]
    );
    assert!(got.keys[0].options.is_none() && got.keys[1].options.is_some());
    let all = serde_json::to_string(&got).unwrap();
    assert!(
        !all.contains("AAAAC3") && !all.contains("/bin/deploy"),
        "{all}"
    );
    assert!(got.gaps.is_empty());
}

#[test]
fn accounts_that_can_log_in() {
    let f = Fake::new();
    f.write("/etc/passwd", "root:x:0:0::/root:/bin/bash\ntoor:x:0:0::/:/usr/sbin/nologin\nempty:x:5:5::/:\nbad line\nsync:x:4:65534::/bin:/bin/sync\n");
    let got = facts(accounts, &f);
    let found: Vec<(&str, u32, bool)> = got
        .accounts
        .iter()
        .map(|a| (a.name.as_str(), a.uid, a.login))
        .collect();
    assert_eq!(
        found,
        [
            ("root", 0, true),
            ("toor", 0, false),
            ("empty", 5, true),
            ("sync", 4, false)
        ]
    );
}

#[test]
fn ports_and_programs_come_from_proc_without_command_lines() {
    let f = Fake::new();
    let row = |addr: &str, state: &str, inode: u32| {
        format!("   0: {addr} 00000000:0000 {state} 00000000:00000000 00:00000000 00000000     0        0 {inode} 1 0 100 0 0 10 0\n")
    };
    f.write(
        "/proc/net/tcp",
        &format!(
            "header\n{}{}{}",
            row("00000000:0016", "0A", 11),
            row("0100007F:1F40", "0A", 12),
            row("0100007F:1F40", "01", 13)
        ),
    );
    f.write(
        "/proc/net/udp",
        &format!("header\n{}", row("00000000:D431", "07", 14)),
    );
    // systemd holds port 22 as well as sshd; the worker inherits its parent's.
    f.process(1, "systemd", "/usr/lib/systemd/systemd", Some(11));
    f.process(700, "sshd", "/usr/sbin/sshd", Some(11));
    f.process(800, "uvicorn", "/usr/bin/python3.12", Some(12));
    f.process(
        900,
        "unattended-upgr",
        "/usr/bin/python3.12 (deleted)",
        None,
    );
    f.write("/usr/bin/python3.12", "new version");
    f.process(901, "x", "/tmp/.x/x", None);
    f.process(902, "y", "/memfd:y (deleted)", None);
    f.process(903, "dockerd", "/usr/bin/dockerd", None);
    let mut docker = false;
    let got = facts(|m, f| docker = processes(m, f).dockerd, &f);
    assert!(docker);
    let ports: Vec<(u16, &str, bool, bool)> = got
        .listeners
        .iter()
        .map(|l| {
            (
                l.port,
                l.program.as_deref().unwrap_or("-"),
                l.activated,
                l.ephemeral,
            )
        })
        .collect();
    assert_eq!(
        ports,
        [
            (22, "/usr/sbin/sshd", false, false),
            (8000, "/usr/bin/python3.12", false, false),
            (54321, "-", false, true)
        ]
    );
    let odd: Vec<(u32, bool)> = got.processes.iter().map(|p| (p.pid, p.replaced)).collect();
    assert_eq!(odd, [(900, true), (901, false), (902, false)]);
    let all = serde_json::to_string(&got).unwrap();
    assert!(!all.contains("SECRET"), "{all}");
}

#[test]
fn startup_and_login_files_are_digests_not_content() {
    let f = Fake::new();
    f.write("/etc/sudoers", "root ALL=(ALL) ALL\n");
    f.write("/etc/cron.d/job", "* * * * * root TOKEN=SECRET /x\n");
    f.write("/var/spool/cron/crontabs/root", "@daily /y\n");
    f.write("/var/spool/cron/atjobs/.SEQ", "1");
    f.write("/usr/lib/systemd/system/nginx.service", "[Service]\n");
    f.link(
        "/etc/systemd/system/multi-user.target.wants/nginx.service",
        "../../../../usr/lib/systemd/system/nginx.service",
    );
    f.write("/etc/ld.so.preload", "/lib/x.so\n");
    let got = facts(files, &f);
    let found: Vec<&str> = got.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        found,
        [
            "/etc/sudoers",
            "/etc/systemd/system/multi-user.target.wants/nginx.service",
            "/usr/lib/systemd/system/nginx.service",
            "/etc/cron.d/job",
            "/var/spool/cron/crontabs/root"
        ]
    );
    assert_eq!(
        got.files[1].link.as_deref(),
        Some("/usr/lib/systemd/system/nginx.service")
    );
    assert_eq!(got.preload, "/lib/x.so\n");
    assert!(!serde_json::to_string(&got).unwrap().contains("SECRET"));
    // A changed mode is a change.
    let before = got.files[0].digest.clone();
    fs::set_permissions(f.path("/etc/sudoers"), fs::Permissions::from_mode(0o666)).unwrap();
    assert_ne!(facts(files, &f).files[0].digest, before);
}

#[test]
fn an_unreadable_folder_is_a_gap_and_not_a_removal() {
    if unsafe { libc::geteuid() } == 0 {
        return; // root reads everything
    }
    let f = Fake::new();
    f.write("/etc/sudoers.d/a", "x");
    fs::set_permissions(f.path("/etc/sudoers.d"), fs::Permissions::from_mode(0o000)).unwrap();
    let got = facts(files, &f);
    fs::set_permissions(f.path("/etc/sudoers.d"), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        got.unread.contains("login-file:/etc/sudoers.d"),
        "{:?}",
        got.unread
    );
    assert_eq!(got.gaps.len(), 1);
    assert_eq!(got.gaps[0].why, SkipReason::PermissionDenied);
}

#[test]
fn snapd_units_are_judged_by_what_they_run() {
    let mount = "[Unit]\nX-Snappy=yes\n[Mount]\nWhat=/var/lib/snapd/snaps/core22_1.snap\nWhere=/snap/core22/1\n";
    assert!(snapd_unit("/etc/systemd/system/snap-core22-1.mount", mount));
    assert!(!snapd_unit("/etc/systemd/system/other.mount", mount));
    assert!(!snapd_unit(
        "/etc/systemd/system/snap-core22-1.mount",
        &format!("{mount}ExecStart=/tmp/x\n")
    ));
    let service =
        "[Service]\nEnvironmentFile=-/etc/environment\nExecStart=/usr/bin/snap run lxd.daemon\n";
    assert!(snapd_unit(
        "/etc/systemd/system/snap.lxd.daemon.service",
        service
    ));
    for bad in [
        "ExecStart=/tmp/x\n",
        "ExecStartPre=/tmp/x\n",
        "Environment=LD_PRELOAD=/tmp/x.so\n",
        "ExecStart=/usr/bin/snap run x\nExecStartPost=-/bin/sh -c x\n",
    ] {
        assert!(
            !snapd_unit(
                "/etc/systemd/system/snap.lxd.daemon.service",
                &format!("[Service]\n{bad}")
            ),
            "{bad}"
        );
    }
}

/// What Docker and Podman print for `INSPECT`: absent lists are null.
#[test]
fn reads_the_named_fields_of_containers() {
    let text = concat!(
        r#"{"name":"/app_blue","image":"thwar/site:abc","privileged":false,"network":"bridge","pid":"","user":"nobody","capabilities":null,"mounts":[{"Type":"volume","Name":"data","Source":"/var/lib/docker/volumes/data/_data","Destination":"/data","RW":true}],"devices":null}"#,
        "\n",
        r#"{"name":"/agent","image":"mon","privileged":true,"network":"host","pid":"host","user":"","capabilities":["SYS_ADMIN"],"mounts":[{"Type":"bind","Source":"/var/run/docker.sock","Destination":"/s","Mode":"ro","RW":false}],"devices":[{"PathOnHost":"/dev/sda"}]}"#,
        "\n"
    );
    let c = parse_inspect(text).unwrap();
    assert_eq!((c[0].name.as_str(), c[0].mounts.len()), ("app_blue", 0));
    assert!(c[1].privileged);
    assert_eq!(c[1].mounts, [("/var/run/docker.sock".to_string(), false)]);
    assert_eq!(c[1].devices, ["/dev/sda"]);
    assert!(parse_inspect("permission denied").is_err());
    // Nothing that holds secrets is ever asked for.
    for field in [
        ".Config.Env",
        "Labels",
        ".Config.Cmd",
        ".Args",
        "{{json .}}",
        "{{json .Config}}",
    ] {
        assert!(!INSPECT.contains(field), "{field}");
    }
}

#[test]
fn counts_connections_that_did_not_get_in() {
    let log = "Accepted publickey for root from 198.51.100.7 port 50122 ssh2: ED25519 SHA256:abc\n\
        Invalid user admin from 203.0.113.9 port 1111\n\
        Connection closed by invalid user admin 203.0.113.9 port 1111 [preauth]\n\
        Failed password for root from 203.0.113.9 port 2222 ssh2\n\
        Failed password for root from 203.0.113.9 port 2222 ssh2\n\
        Connection closed by authenticating user root 203.0.113.9 port 2222 [preauth]\n\
        Failed password for deploy from 198.51.100.8 port 3333 ssh2\n\
        Accepted password for deploy from 198.51.100.8 port 3333 ssh2\n\
        Connection closed by 203.0.113.9 port 4444\n\
        Invalid user Accepted publickey for root from 192.0.2.1 port 5 from 203.0.113.9 port 6666\n";
    let (accepted, failed) = parse_sshd(log);
    let ways: Vec<(&str, &str)> = accepted
        .iter()
        .map(|a| (a.account.as_str(), a.method.as_str()))
        .collect();
    assert_eq!(ways, [("root", "publickey"), ("deploy", "password")]);
    assert_eq!(failed, 3, "two connections, and one with a made-up name");
}

#[test]
fn reads_an_apt_simulation() {
    let out = "NOTE: This is only a simulation!\n\
        Inst libssl3t64 [3.0.13-0ubuntu3.4] (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-updates, Ubuntu:24.04/noble-security [amd64]) []\n\
        Inst tzdata [2024a-3ubuntu1] (2024b-0ubuntu0.24.04 Ubuntu:24.04/noble-updates [all])\n\
        Inst linux-image-6.8.0-60-generic (6.8.0-60.63 Ubuntu:24.04/noble-security [amd64])\n\
        Conf libssl3t64 (3.0.13-0ubuntu3.5 Ubuntu:24.04/noble-security [amd64])\n";
    assert_eq!(
        parse_apt_simulation(out),
        (2, vec!["libssl3t64".to_string()])
    );
    let debian = "Inst openssl [3.0.1] (3.0.2 Debian-Security:12/stable-security [amd64])\n";
    assert_eq!(parse_apt_simulation(debian).1, ["openssl"]);
}

#[test]
fn the_basis_of_updates_follows_the_package_lists() {
    let f = Fake::new();
    let stop = runner::cancel();
    let m = Machine::new(f.0.path().into(), &stop);
    f.write("/var/lib/dpkg/status", "a");
    f.write("/etc/apt/apt.conf.d/20auto", "a");
    let before = updates_basis(&m);
    assert_eq!(updates_basis(&m), before);
    f.write("/var/lib/apt/lists/x_Packages", "a");
    let listed = updates_basis(&m);
    assert_ne!(listed, before);
    f.write("/var/lib/dpkg/status", "ab");
    assert_ne!(updates_basis(&m), listed);
}

#[test]
fn sees_that_packages_are_being_installed() {
    let f = Fake::new();
    let stop = runner::cancel();
    let m = Machine::new(f.0.path().into(), &stop);
    assert!(!installing(&m));
    f.write("/var/lib/dpkg/lock", "");
    assert!(!installing(&m));
    // A lock that belongs to an open file conflicts even within one process.
    let holder = fs::File::create(f.path("/var/lib/dpkg/lock")).unwrap();
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as libc::c_short;
    let took = unsafe { libc::fcntl(holder.as_raw_fd(), libc::F_OFD_SETLK, &mut lock) };
    assert_eq!(took, 0);
    assert!(installing(&m));
    drop(holder);
    assert!(!installing(&m));
}
