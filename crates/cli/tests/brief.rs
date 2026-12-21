//! `bigman brief` as a program: what it writes, and that nothing it started is
//! left when it is killed or its reader goes away. The machine it reads is a
//! scratch folder (BIGMAN_TEST_BRIEF_ROOT, debug builds only) and the commands
//! it runs are scripts in the stand-in folder, its whole PATH.
use std::{
    fs,
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

struct Server(PathBuf);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPPpQFZtq1ipdMtRWzakAiiWvF0rBqugdNwS12wVgQRU";

impl Server {
    fn new(name: &str) -> Server {
        let s = Server(
            std::env::temp_dir().join(format!("bigman-brief-{name}-{}", std::process::id())),
        );
        let _ = fs::remove_dir_all(&s.0);
        for d in ["home", "tools", "root"] {
            fs::create_dir_all(s.0.join(d)).unwrap();
        }
        s.write("/etc/passwd", "root:x:0:0:root:/root:/bin/bash\n");
        s.write("/proc/sys/kernel/hostname", "web1\n");
        s.write("/proc/net/tcp", "header\n");
        s.write("/root/.ssh/authorized_keys", &format!("{KEY} owner\n"));
        // dockerd runs, so docker is asked.
        s.write("/proc/50/comm", "dockerd\n");
        std::os::unix::fs::symlink("/usr/bin/dockerd", s.root("/proc/50/exe")).unwrap();
        s.tool("docker", "exit 0");
        s
    }
    fn root(&self, path: &str) -> PathBuf {
        self.0.join("root").join(path.trim_start_matches('/'))
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.root(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn tool(&self, name: &str, script: &str) -> PathBuf {
        let p = self.0.join("tools").join(name);
        // Written aside and moved in, so it is never run half written.
        let new = p.with_extension("new");
        fs::write(&new, format!("#!/bin/sh\nPATH=/usr/bin:/bin\n{script}\n")).unwrap();
        fs::set_permissions(&new, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(&new, &p).unwrap();
        p
    }
    fn command(&self, args: &[&str]) -> Command {
        let tools = self.0.join("tools");
        let mut c = Command::new(env!("CARGO_BIN_EXE_bigman"));
        c.arg("brief")
            .args(args)
            .arg("--state")
            .arg(self.0.join("state"))
            .env_clear()
            .env("HOME", self.0.join("home"))
            .env("PATH", &tools)
            .env("BIGMAN_TEST_STAND_INS", &tools)
            .env("BIGMAN_TEST_BRIEF_ROOT", self.0.join("root"))
            .stdin(Stdio::null());
        c
    }
    fn run(&self, args: &[&str]) -> (Output, String) {
        let o = self.command(args).output().unwrap();
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        assert!(
            !String::from_utf8_lossy(&o.stderr).contains("panicked"),
            "{o:?}"
        );
        (o, text)
    }
    fn json(&self, args: &[&str]) -> serde_json::Value {
        let mut all = vec!["--json"];
        all.extend(args);
        let (_, text) = self.run(&all);
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
    }
}

/// Waits for `file` to hold a process ID a stand-in wrote.
fn pid_in(file: &Path) -> i32 {
    let start = Instant::now();
    loop {
        if let Some(pid) = fs::read_to_string(file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return pid;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never started");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether a process still runs. One that ended and was not reaped does not.
fn running(pid: i32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| {
        !s.rsplit(')')
            .next()
            .unwrap_or("")
            .trim_start()
            .starts_with('Z')
    })
}

fn assert_ends(pid: i32, what: &str) {
    let start = Instant::now();
    while running(pid) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{what} (process {pid}) was left running"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_starting_point_then_a_finding_then_recognised() {
    let s = Server::new("flow");
    let first = s.json(&[]);
    assert_eq!(first["schema"], "bigman.brief/1");
    assert_eq!(first["hostname"], "web1");
    assert_eq!(first["first_run"], true);
    assert_eq!(first["findings"].as_array().unwrap().len(), 0);
    s.write(
        "/root/.ssh/authorized_keys",
        &format!("{KEY} owner\n{} added\n", KEY.replace("QRU", "QRV")),
    );
    // Looking without saving leaves it new for the next brief.
    for args in [&["--no-save"][..], &[]] {
        let v = s.json(args);
        assert_eq!(v["findings"][0]["rule"], "server.key-added");
        assert_eq!(v["findings"][0]["new"], true, "{args:?}");
        assert_eq!(v["findings"][0]["untrusted"]["key_comment"], "added");
    }
    let (_, text) = s.run(&[]);
    assert!(text.contains("[High] A new SSH key can log in"), "{text}");
    assert!(!text.contains("AAAAC3"), "{text}");
    let (o, _) = s.run(&["--recognise", "0123456789ab"]);
    assert_eq!(o.status.code(), Some(2));
    let id = s.json(&[])["findings_id"].as_str().unwrap().to_string();
    let (o, said) = s.run(&["--recognise", &id]);
    assert!(
        o.status.success() && said.contains("you recognise 1 finding"),
        "{o:?}"
    );
    assert_eq!(s.json(&[])["findings"].as_array().unwrap().len(), 0);
}

#[test]
fn an_alert_command_gets_new_findings_once() {
    let s = Server::new("alert");
    s.run(&[]);
    s.write("/etc/cron.d/x", "* * * * * root /x\n");
    let sent = s.0.join("sent");
    let failing = s.tool("alert", "exit 3");
    let failing = failing.to_str().unwrap();
    let (o, text) = s.run(&["--alert-command", failing]);
    assert_eq!(o.status.code(), Some(2));
    assert!(text.contains("NOT sent for 1 new finding:"), "{text}");
    s.tool(
        "alert",
        &format!("echo \"$1\" >> {0}; cat >> {0}", sent.display()),
    );
    let v = s.json(&["--alert-command", failing]);
    assert_eq!(v["alerts"], "sent for 1 new finding");
    let v = s.json(&["--alert-command", failing]);
    assert_eq!(v["alerts"], "nothing new to send");
    let sent = fs::read_to_string(&sent).unwrap();
    assert_eq!(sent.matches("Bigman on web1:").count(), 1, "{sent}");
    assert!(sent.contains("\"/etc/cron.d/x\""), "{sent}");
    // One other accounts can change is refused before anything is read.
    fs::set_permissions(failing, fs::Permissions::from_mode(0o722)).unwrap();
    let (o, text) = s.run(&["--alert-command", failing]);
    assert!(o.status.code() == Some(2) && text.is_empty(), "{o:?}");
}

/// Starts a brief whose docker hangs, with a child of its own, and returns
/// both process IDs once they run.
fn hanging(s: &Server, set: impl FnOnce(&mut Command)) -> (Child, i32, i32) {
    let (command, child) = (s.0.join("command.pid"), s.0.join("child.pid"));
    s.tool(
        "docker",
        &format!(
            "sleep 300 &\necho $! > {}\necho $$ > {}\nwait",
            child.display(),
            command.display()
        ),
    );
    let mut c = s.command(&[]);
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    set(&mut c);
    let brief = c.spawn().unwrap();
    let pids = (pid_in(&command), pid_in(&child));
    assert!(running(pids.0) && running(pids.1));
    (brief, pids.0, pids.1)
}

#[test]
fn nothing_is_left_running_when_a_brief_is_killed() {
    for signal in [libc::SIGKILL, libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        let s = Server::new(&format!("killed-{signal}"));
        let (mut brief, command, child) = hanging(&s, |_| {});
        assert_eq!(unsafe { libc::kill(brief.id() as i32, signal) }, 0);
        brief.wait().unwrap();
        assert_ends(command, "the command");
        assert_ends(child, "what the command started");
        assert!(!s.0.join("state/brief.json").exists(), "nothing recorded");
    }
}

/// `ssh server bigman brief` with no terminal: when the connection drops no
/// signal comes, only the other end of standard output closes.
#[test]
fn a_brief_whose_reader_is_gone_stops() {
    let s = Server::new("unread");
    let (mut brief, command, child) = hanging(&s, |_| {});
    drop(brief.stdout.take());
    brief.wait().unwrap();
    assert_ends(command, "the command");
    assert_ends(child, "what the command started");
    // The same when the whole session's group is killed at once.
    let s = Server::new("group");
    let (mut brief, command, child) = hanging(&s, |c| {
        c.process_group(0);
    });
    assert_eq!(
        unsafe { libc::kill(-(brief.id() as i32), libc::SIGKILL) },
        0
    );
    brief.wait().unwrap();
    assert_ends(command, "the command");
    assert_ends(child, "what the command started");
}

#[test]
fn a_tool_that_hangs_is_a_gap() {
    let s = Server::new("slow");
    s.tool("docker", "exec sleep 300");
    let start = Instant::now();
    let v = s.json(&[]);
    assert!(start.elapsed() < Duration::from_secs(60));
    assert_eq!(v["result"], "Incomplete");
    assert!(
        v["not_checked"]
            .to_string()
            .contains("did not finish in time"),
        "{v}"
    );
}

/// With the usage log on, a brief is in it with who ran it. The timer's runs
/// are not, and with the log off nothing is written.
#[test]
fn the_usage_log_says_an_agent_ran_a_brief_and_leaves_the_timer_out() {
    let s = Server::new("usage");
    let log = s.0.join("state/usage.jsonl");
    s.run(&[]);
    assert!(!log.exists(), "the log is off until it is turned on");
    fs::write(s.0.join("state/usage.json"), "true").unwrap();

    let by_timer = |c: Command| {
        let mut sh = Command::new("/bin/sh");
        sh.args(["-c", "SYSTEMD_EXEC_PID=$$ exec \"$0\" \"$@\""])
            .arg(c.get_program())
            .args(c.get_args())
            .env_clear()
            .envs(c.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .stdin(Stdio::null());
        sh
    };
    assert!(by_timer(s.command(&[])).output().unwrap().status.code() != Some(127));
    assert!(!log.exists(), "the timer is nobody looking");

    let mut agent = s.command(&["--json"]);
    agent.env("CLAUDECODE", "1").output().unwrap();
    let kept = fs::read_to_string(&log).unwrap();
    assert_eq!(kept.lines().count(), 1, "{kept}");
    assert!(
        kept.contains("Claude Code") && kept.contains("brief"),
        "{kept}"
    );
}
