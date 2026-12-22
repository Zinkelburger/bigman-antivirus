//! The built bigmand, as a person's session starts it, with a home of its own.
//! Nothing it does reaches the computer running the test: its environment is
//! made from nothing (no display, no D-Bus address), PATH is a folder with the
//! stand-ins alone, and BIGMAN_TEST_STAND_INS names the same folder, so the
//! notify-send it runs only writes down what it was asked to show.
use super::{
    world::{runtime_dir, write},
    Seen, Told,
};
use bigman_core::{
    actions::Action,
    ipc::{client::Client, Request, Response},
    model::{now, Event, OpenItem, Report, Severity},
    notify::NotificationSettings,
    sources::{scheduled_period, SourceStatus},
    store::db::Db,
};
use std::{
    fs::Permissions,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// However long a step may take on a very busy computer before the test fails.
pub const PATIENCE: Duration = Duration::from_secs(180);

pub struct Bigmand {
    dir: tempfile::TempDir,
    child: Option<Child>,
}

impl Bigmand {
    pub fn new() -> Bigmand {
        let dir = runtime_dir("bm-sc");
        let root = dir.path();
        for folder in [
            "home/Downloads",
            "home/Projects",
            "home/.ssh",
            "home/.config",
            "home/.claude/skills",
            "tools",
        ] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let b = Bigmand { dir, child: None };
        b.private("state");
        b.private("run");
        assert!(b.socket().as_os_str().len() < 107);
        b.tool(
            "notify-send",
            &format!(
                "[ \"$2\" = -- ] || exit 1\nprintf '%s\\n%s\\n\\036' \"$3\" \"$4\" >> '{}'\n",
                b.path("notices").display()
            ),
        );
        // ClamAV's own output for a file that holds the test's marker.
        b.tool(
            "clamscan",
            r#"while [ "$1" != --file-list ]; do shift; done
n=0; hit=0
while IFS= read -r file || [ -n "$file" ]; do
  n=$((n+1))
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in *BIGMAN_TEST_DETECTION*) echo "$file: Bigman.Test.Fixture FOUND"; hit=1; break;; esac
  done < "$file"
done < "$2"
echo "Scanned files: $n"
exit $hit
"#,
        );
        // The person's crontab is a file here; the real one is never read.
        b.tool(
            "crontab",
            &format!(
                "[ \"$1\" = -l ] && [ -f '{0}' ] || exit 1\nwhile IFS= read -r line; do printf '%s\\n' \"$line\"; done < '{0}'\n",
                b.path("crontab").display()
            ),
        );
        b
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
    pub fn home(&self) -> PathBuf {
        self.path("home")
    }
    fn socket(&self) -> PathBuf {
        self.path("run/bigmand.sock")
    }

    /// A folder only its owner can open, as Bigman makes its own.
    pub fn private(&self, name: &str) {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(self.path(name))
            .unwrap();
    }

    fn tool(&self, name: &str, body: &str) {
        let path = self.path("tools").join(name);
        write(&path, &format!("#!/bin/sh\n{body}"));
        std::fs::set_permissions(&path, Permissions::from_mode(0o700)).unwrap();
    }

    /// Starts it and waits until every source has looked once.
    pub fn start(&mut self) {
        assert!(self.child.is_none());
        let home = self.home();
        let tools = self.path("tools");
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.path("log"))
            .unwrap();
        self.child = Some(
            Command::new(env!("CARGO_BIN_EXE_bigmand"))
                .arg("--state")
                .arg(self.path("state"))
                .env_clear()
                .env("HOME", &home)
                .env("USER", "sam")
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("XDG_DATA_HOME", home.join(".local/share"))
                .env("XDG_STATE_HOME", home.join(".local/state"))
                .env("XDG_CACHE_HOME", home.join(".cache"))
                .env("XDG_RUNTIME_DIR", self.path("run"))
                .env("TMPDIR", self.dir.path())
                .env("PATH", &tools)
                .env("BIGMAN_TEST_STAND_INS", &tools)
                .env("BIGMAN_SOCKET", self.socket())
                .env("BIGMAN_JOURNAL_SOCKET", self.path("journal.sock"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(log)
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        self.wait("its sources to look once", |b| {
            let sources = b.sources()?;
            let looked = |name: &str| {
                sources
                    .iter()
                    .any(|s| s.name == name && s.last_run.is_some())
            };
            [
                "listeners",
                "connections",
                "downloads",
                "projects",
                "reports",
                "ssh_keys",
                "skills",
                "running",
                "startup",
            ]
            .iter()
            .all(|n| looked(n))
            .then_some(())
        });
    }

    pub fn stop(&mut self) {
        let mut child = self.child.take().expect("bigmand is running");
        let pid = child.id() as libc::pid_t;
        // Its own child, not yet waited for, so the number is still its own.
        unsafe { libc::kill(pid, libc::SIGTERM) };
        let asked = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if asked.elapsed() > PATIENCE {
                unsafe { libc::killpg(pid, libc::SIGKILL) };
                let _ = child.wait();
                panic!("bigmand did not stop");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn try_ask(&self, request: Request) -> anyhow::Result<Response> {
        let mut client = Client::connect_to(&self.socket())?;
        client.set_timeout(Some(PATIENCE))?;
        client.request(request)
    }
    pub fn ask(&self, request: Request) -> Response {
        self.try_ask(request)
            .unwrap_or_else(|e| panic!("{e:#}\n{}", self.log()))
    }
    fn sources(&self) -> Option<Vec<SourceStatus>> {
        match self.try_ask(Request::Sources).ok()? {
            Response::Sources(s) => Some(s),
            other => panic!("{other:?}"),
        }
    }
    pub fn events(&self) -> Vec<Event> {
        match self.ask(Request::Events {
            since: 0,
            until: None,
            sources: vec![],
            limit: 20_000,
        }) {
            Response::Events(e) => e,
            other => panic!("{other:?}"),
        }
    }
    pub fn open_items(&self) -> Vec<OpenItem> {
        match self.ask(Request::OpenItems) {
            Response::OpenItems(i) => i,
            other => panic!("{other:?}"),
        }
    }

    /// Every notification so far: title, then body.
    pub fn notices(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("notices"))
            .unwrap_or_default()
            .split('\u{1e}')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(String::from)
            .collect()
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.path("log")).unwrap_or_default()
    }

    /// Asks again and again until there is an answer.
    pub fn wait<T>(&mut self, what: &str, mut look: impl FnMut(&Bigmand) -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            if let Some(found) = look(self) {
                return found;
            }
            let ended = self.child.as_mut().and_then(|c| c.try_wait().unwrap());
            assert!(
                ended.is_none() && started.elapsed() < PATIENCE,
                "waited {:?} for {what} (bigmand: {ended:?})\nnotifications: {:?}\n{}",
                started.elapsed(),
                self.notices(),
                self.log()
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The entry about this file or folder.
    pub fn entry(&mut self, about: &Path) -> Event {
        let name = about.display().to_string();
        self.wait(&format!("an entry about {name}"), |b| {
            b.events()
                .into_iter()
                .find(|e| e.evidence.contains(&name) || e.key.contains(&name))
        })
    }
}

impl Drop for Bigmand {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            // Not waited for yet, so its group is still its own.
            unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
            let _ = child.wait();
        }
    }
}

impl Bigmand {
    /// How the person heard about this entry, once every notification that
    /// could be about it has been shown.
    pub fn seen(&self, e: &Event, planted: u64) -> Seen {
        let item = self.open_items().into_iter().find(|i| i.event.id == e.id);
        let popped = self
            .notices()
            .iter()
            .any(|n| n.lines().skip(1).any(|line| line == e.summary));
        let headline = item.as_ref().and_then(|i| i.headline.clone());
        Seen {
            told: match (popped, &item) {
                (true, _) => Told::PopsUp,
                (false, Some(_)) => Told::Waits,
                (false, None) => Told::Activity,
            },
            finds: (e.severity != Severity::Info)
                .then(|| (e.rule.clone().unwrap_or_default(), e.severity)),
            after: Some(e.at.saturating_sub(planted)),
            text: format!("{} / {}", e.summary, headline.unwrap_or_default()),
        }
    }

    pub fn report(&self, request: Request) -> Report {
        match self.ask(request) {
            Response::Report(r) => *r,
            other => panic!("{other:?}\n{}", self.log()),
        }
    }

    pub fn apply(&self, action: Action) {
        let request = Request::Apply {
            action,
            fingerprint: None,
        };
        match self.ask(request) {
            Response::Done(_) => {}
            other => panic!("{other:?}\n{}", self.log()),
        }
    }

    /// The person looks through the startup files and says they recognise them.
    pub fn recognise_startup_files(&mut self) {
        // Refused, and tried again, if a file on this computer changed meanwhile.
        self.wait("the startup files to be recognised", |b| {
            let report = b.report(Request::Changes).id;
            let action = Action::AcceptBaseline { report };
            let request = Request::Apply {
                action,
                fingerprint: None,
            };
            matches!(b.ask(request), Response::Done(_)).then_some(())
        });
    }

    /// A decoy file, watched until the test ends. Bigman reads it once itself
    /// to test the watch, which is entered and asks nothing of the person.
    pub fn decoy(&mut self, name: &str) -> PathBuf {
        let path = self.home().join(name);
        self.apply(Action::ArmCanary {
            path: path.clone(),
            session_only: true,
            responses: Default::default(),
        });
        // Not the entry that says the decoy was set up, which can come later.
        let name = path.display().to_string();
        let e = self.wait("the test read's entry", |b| {
            b.events()
                .into_iter()
                .find(|e| e.rule.as_deref() == Some("canary.event") && e.summary.contains(&name))
        });
        assert_eq!(e.severity, Severity::Info, "{e:?}");
        // Reads within three seconds count as one.
        std::thread::sleep(Duration::from_secs(4));
        let shown = self.notices();
        assert!(!shown.iter().any(|n| n.contains(&name)), "{shown:?}");
        path
    }

    /// The decoy monitor has finished what it was doing, its notification
    /// included: it writes the time down at the start of every pass.
    pub fn monitor_went_round(&mut self) {
        let seen = now();
        self.wait("the decoy monitor's next pass", |b| {
            match b.ask(Request::Canaries) {
                Response::Canaries(c) => c.monitor.filter(|m| m.updated > seen).map(|_| ()),
                other => panic!("{other:?}"),
            }
        });
    }

    /// The scheduled startup-file comparison is due when bigmand next starts,
    /// as it is six hours after the last. Only while it is stopped.
    pub fn six_hours_later(&self) {
        assert!(self.child.is_none());
        let db = Db::open(&self.path("state/bigman.db")).unwrap();
        let last = now() - scheduled_period("startup").unwrap();
        db.set_setting("startup.last_run", &last.to_string())
            .unwrap();
    }
}

impl Bigmand {
    pub fn set_notifications(&self, settings: NotificationSettings) {
        let request = Request::SetNotifications { settings };
        assert!(matches!(self.ask(request), Response::Notifications(_)));
    }
}

impl Bigmand {
    /// What is installed is looked up when bigmand next starts, as it is once a
    /// change has settled. Only while it is stopped.
    pub fn installs_due(&self) {
        assert!(self.child.is_none());
        let db = Db::open(&self.path("state/bigman.db")).unwrap();
        db.set_setting("installs.last_run", "0").unwrap();
    }

    /// It has looked up what is installed at `since` or later.
    pub fn looked_at_installs(&mut self, since: u64) {
        self.wait("what is installed to be looked up", |b| {
            let db = Db::open(&b.path("state/bigman.db")).ok()?;
            let last: u64 = db.setting("installs.last_run").ok()??.parse().ok()?;
            (last > 0 && last >= since).then_some(())
        });
    }
}
