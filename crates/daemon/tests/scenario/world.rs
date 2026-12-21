//! The daemon's own code on a clock the test turns: every source is run by
//! `Timeline::run_source` when its interval is up, and `Timeline::due_notice`
//! is asked once a second, as `timeline::start` does with threads. What the
//! kernel, logind, the journal or a package manager would say is faked through
//! the platform traits, so nothing here opens a port, runs a program from
//! memory or shows an `ssh -R` command line that another Bigman on this
//! computer (the owner's own) would see and report. Files are real, in a
//! folder that is removed afterwards.
use super::{Seen, Told};
use bigman_core::{
    checks::{hardening::HardeningReview, running::Snapshot, skills::Places},
    ipc::{Request, Response},
    model::{now, Attention, Event, Link, OpenItem, Report, Severity},
    notify::{Notice, NotificationSettings},
    platform::{
        Attribution, Clock, Journal, JournalRecord, LoginSession, PackageDb, PackageHistory,
        PackageScript, ProcessEntry, ProcessInfo, ProcessSockets, Processes, Protocol, Sessions,
        Socket, Transaction,
    },
    runner,
    sources::{
        AuthorizedKeys, Connections, Denials, Downloads, Hardening, Heartbeat, Listeners, Packages,
        Projects, RemoteLogins, Reports, Running, Skills, Source, StrayKeys, Tunnels,
        DAEMON_STOPPED,
    },
    store::{db::EventQuery, Store},
};
use bigman_daemon::Daemon;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// What the computer looks like to Bigman, apart from its files.
#[derive(Default)]
pub struct Views {
    pub sockets: Vec<Socket>,
    pub processes: Vec<ProcessEntry>,
    pub sessions: Vec<LoginSession>,
    pub running: Snapshot,
    pub transactions: Vec<Transaction>,
    pub denials: Vec<JournalRecord>,
    pub hardening: Option<HardeningReview>,
    /// Seconds suspended since boot.
    pub asleep: u64,
}

#[derive(Clone, Default)]
pub struct Computer(pub Arc<Mutex<Views>>);

impl Computer {
    pub fn change(&self, f: impl FnOnce(&mut Views)) {
        f(&mut self.0.lock().unwrap());
    }
}

impl ProcessSockets for Computer {
    fn sockets(&self) -> anyhow::Result<Vec<Socket>> {
        Ok(self.0.lock().unwrap().sockets.clone())
    }
}
impl Processes for Computer {
    fn processes(&self) -> anyhow::Result<Vec<ProcessEntry>> {
        Ok(self.0.lock().unwrap().processes.clone())
    }
}
impl Sessions for Computer {
    fn sessions(&self) -> anyhow::Result<Vec<LoginSession>> {
        Ok(self.0.lock().unwrap().sessions.clone())
    }
}
impl Clock for Computer {
    fn boot_id(&self) -> Option<String> {
        Some("one boot".into())
    }
    fn asleep_secs(&self) -> u64 {
        self.0.lock().unwrap().asleep
    }
}
impl Journal for Computer {
    fn denials_after(
        &self,
        cursor: Option<&str>,
    ) -> anyhow::Result<Option<(Vec<JournalRecord>, Option<String>)>> {
        let after: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let all = &self.0.lock().unwrap().denials;
        Ok(Some((
            all.iter().skip(after).cloned().collect(),
            Some(all.len().to_string()),
        )))
    }
}
impl PackageHistory for Computer {
    fn transactions_after(&self, cursor: Option<&str>) -> anyhow::Result<Vec<Transaction>> {
        let after: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let all = &self.0.lock().unwrap().transactions;
        Ok(all
            .iter()
            .filter(|t| t.id.parse::<usize>().unwrap() > after)
            .cloned()
            .collect())
    }
}
impl PackageDb for Computer {
    fn manager(&self) -> &'static str {
        "rpm"
    }
    fn attribute(
        &self,
        _: &[PathBuf],
        _: &runner::Cancel,
    ) -> anyhow::Result<BTreeMap<PathBuf, Attribution>> {
        Ok(BTreeMap::new())
    }
    fn files(&self, package: &str, _: &runner::Cancel) -> anyhow::Result<Vec<PathBuf>> {
        Ok(vec![format!("/usr/share/doc/{package}/README").into()])
    }
    /// An install script such as distribution packages have.
    fn scripts(&self, package: &str, _: &runner::Cancel) -> anyhow::Result<Vec<PackageScript>> {
        Ok(vec![PackageScript {
            package: package.into(),
            phase: "postinstall".into(),
            interpreter: "/bin/sh".into(),
            text: "/sbin/ldconfig\n".into(),
        }])
    }
}

pub fn program(name: &str) -> ProcessInfo {
    ProcessInfo {
        pid: 4_000 + name.len() as u32,
        name: name.into(),
        exe: Some(format!("/usr/bin/{name}").into()),
    }
}

pub fn listener(name: &str, local: &str) -> Socket {
    Socket {
        protocol: Protocol::Tcp,
        local: local.parse().unwrap(),
        remote: None,
        state: "listen".into(),
        uid: 1000,
        process: Some(program(name)),
    }
}

pub fn connection(name: &str, remote: &str) -> Socket {
    Socket {
        remote: Some(remote.parse().unwrap()),
        state: "established".into(),
        ..listener(name, "198.51.100.20:50000")
    }
}

/// Where the runtime folder is: in memory, and short enough for a socket.
pub fn runtime_dir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in(
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from),
        )
        .unwrap()
}

pub fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

struct Scheduled {
    source: Box<dyn Source>,
    due: u64,
}

pub struct World {
    dir: tempfile::TempDir,
    pub computer: Computer,
    pub now: u64,
    daemon: Option<Daemon>,
    sources: Vec<Scheduled>,
    /// Every desktop notification, with when.
    pub shown: Vec<(u64, Notice)>,
}

impl World {
    /// An ordinary computer that Bigman has watched for a quarter of an hour.
    pub fn new() -> World {
        let dir = runtime_dir("bm-world");
        let home = dir.path().join("home");
        for folder in ["Downloads", "Projects", ".ssh", ".config", ".claude/skills"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        write(
            &home.join(".ssh/authorized_keys"),
            &format!("{}\n", key("laptop", 1)),
        );
        let computer = Computer::default();
        computer.change(|c| {
            c.sockets = vec![
                listener("cupsd", "127.0.0.1:631"),
                connection("firefox", "192.0.2.10:443"),
                connection("node", "192.0.2.20:443"),
            ];
            c.running.uid = 1000;
            c.running.home = "/home/sam".into();
        });
        let mut w = World {
            dir,
            computer,
            now: now() - 900,
            daemon: None,
            sources: vec![],
            shown: vec![],
        };
        w.start();
        w.catch_up();
        assert!(w.shown.is_empty(), "{:?}", w.shown);
        w
    }

    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    pub fn daemon(&self) -> &Daemon {
        self.daemon.as_ref().expect("the daemon is running")
    }

    fn sources(&self) -> Vec<Box<dyn Source>> {
        let (home, view) = (self.home(), || Box::new(self.computer.clone()));
        let (running, hardening) = (self.computer.clone(), self.computer.clone());
        let stop = runner::cancel;
        vec![
            Box::new(Connections::new(view())),
            Box::new(Listeners::new(view())),
            Box::new(Denials::new(view())),
            Box::new(Downloads::new(home.join("Downloads"), stop())),
            Box::new(Projects::new(
                vec![home.join("Projects"), home.join("Downloads")],
                stop(),
            )),
            Box::<Reports>::default(),
            Box::new(AuthorizedKeys::new(vec![home.join(".ssh/authorized_keys")])),
            Box::new(Tunnels::new(view())),
            Box::new(RemoteLogins::new(view(), view())),
            Box::new(StrayKeys::new(vec![home.join(".config")])),
            Box::new(Heartbeat::new(view())),
            Box::new(Skills::new(Places {
                config: home.join(".config"),
                cache: home.join(".cache"),
                system: vec![],
                home,
            })),
            Box::new(Running::reading(move || {
                Some(running.0.lock().unwrap().running.clone())
            })),
            Box::new(Hardening::reading(move |_| {
                hardening.0.lock().unwrap().hardening.clone()
            })),
            Box::new(Packages::new(view(), Some(view()))),
        ]
    }

    /// Starts bigmand's part of the work, with the records it left before.
    pub fn start(&mut self) {
        let store = Store::open(Some(self.dir.path().join("state"))).unwrap();
        self.daemon = Some(Daemon::new(store).unwrap());
        self.sources = self
            .sources()
            .into_iter()
            .map(|source| Scheduled {
                source,
                due: self.now,
            })
            .collect();
        self.run_due();
    }

    /// Stops it the way bigmand's main does.
    pub fn stop(&mut self) {
        self.sources.clear();
        let daemon = self.daemon.take().expect("the daemon is running");
        daemon
            .timeline
            .db
            .set_setting(DAEMON_STOPPED, &self.now.to_string())
            .unwrap();
    }

    fn run_due(&mut self) {
        let daemon = self.daemon.as_ref().expect("the daemon is running");
        for s in self.sources.iter_mut().filter(|s| s.due <= self.now) {
            daemon
                .timeline
                .run_source(s.source.as_mut(), &daemon.store, self.now);
            s.due = self.now + s.source.interval().as_secs();
        }
        let notices = [
            daemon.timeline.due_notice(self.now),
            daemon.timeline.take_notice(self.now),
        ];
        self.shown
            .extend(notices.into_iter().flatten().map(|n| (self.now, n)));
    }

    /// `secs` go by, one at a time.
    pub fn pass(&mut self, secs: u64) {
        for _ in 0..secs {
            self.now += 1;
            self.run_due();
        }
    }

    /// `secs` in which nothing happens, a minute at a time: every source still
    /// runs, only less often than it would.
    pub fn idle(&mut self, secs: u64) {
        for _ in 0..secs / 60 {
            self.now += 60;
            self.run_due();
        }
    }

    /// Brings this clock to the real one, which stamps the files a test
    /// writes. A clock already ahead stays there.
    pub fn catch_up(&mut self) {
        while now() > self.now + 60 {
            self.now += 60;
            self.run_due();
        }
        self.pass(now().saturating_sub(self.now));
    }

    /// Goes on until the source has only just run: whatever happens now waits
    /// for its whole interval, the longest it can take.
    pub fn just_after(&mut self, source: &str) {
        self.pass(1);
        while self.due_in(source) != self.interval(source) {
            self.pass(1);
        }
    }

    fn scheduled(&self, source: &str) -> &Scheduled {
        self.sources
            .iter()
            .find(|s| s.source.name() == source)
            .unwrap_or_else(|| panic!("no source {source}"))
    }
    fn due_in(&self, source: &str) -> u64 {
        self.scheduled(source).due - self.now
    }
    pub fn interval(&self, source: &str) -> u64 {
        self.scheduled(source).source.interval().as_secs()
    }

    pub fn ask(&self, request: Request) -> Response {
        self.daemon().handle(request, &runner::cancel())
    }

    pub fn attention(&self) -> Attention {
        self.daemon().timeline.db.attention().unwrap()
    }

    pub fn open_items(&self) -> Vec<OpenItem> {
        match self.ask(Request::OpenItems) {
            Response::OpenItems(items) => items,
            other => panic!("{other:?}"),
        }
    }

    pub fn events(&self) -> Vec<Event> {
        let all = EventQuery {
            since: 0,
            until: None,
            sources: vec![],
            limit: 20_000,
        };
        self.daemon().timeline.db.events(&all).unwrap()
    }

    pub fn last_event(&self) -> i64 {
        self.events().iter().map(|e| e.id).max().unwrap_or(0)
    }

    pub fn save(&self, report: &Report) {
        self.daemon().store.save(report).unwrap();
    }

    pub fn notifications(&self, f: impl FnOnce(&mut NotificationSettings)) {
        let mut settings = self.daemon().timeline.notifications();
        f(&mut settings);
        self.daemon().timeline.set_notifications(&settings).unwrap();
    }

    /// Something happens right after `source` looked, and `is_it` tells its
    /// entry from any other. Watches for as long as the table allows, then two
    /// more minutes for a notification.
    pub fn play(
        &mut self,
        source: &str,
        happens: impl FnOnce(&mut World),
        is_it: impl Fn(&Event) -> bool,
    ) -> Seen {
        let within = self.interval(source) + 30;
        self.just_after(source);
        let before = self.last_event();
        let from = self.now;
        happens(self);
        // Files are stamped by the real clock, and the wait counts from there.
        let from = from.max(now());
        self.catch_up();
        let deadline = from + within;
        let entry = loop {
            let found = self
                .events()
                .into_iter()
                .filter(|e| e.id > before)
                .find(|e| is_it(e));
            if found.is_some() || self.now >= deadline {
                break found;
            }
            self.pass(1);
        };
        self.pass(120);
        entry.map_or_else(Seen::nothing, |e| self.seen(&e, from))
    }

    /// How the person hears about this entry.
    pub fn seen(&self, e: &Event, from: u64) -> Seen {
        let named = self
            .shown
            .iter()
            .find(|(at, n)| *at >= e.at && n.body.contains(&e.summary));
        let item = self.open_items().into_iter().find(|i| i.event.id == e.id);
        if let Some((at, notice)) = named {
            // Entries gather for half a minute first.
            assert!((30..=31).contains(&(at - e.at)), "{} s", at - e.at);
            assert_eq!(notice.rules, [e.rule.clone().unwrap()]);
        }
        assert_eq!(
            item.as_ref().is_some_and(|i| i.important),
            named.is_some(),
            "what to look at first is what pops up"
        );
        Seen {
            told: match (&named, &item) {
                (Some(_), _) => Told::PopsUp,
                (None, Some(_)) => Told::Waits,
                (None, None) => Told::Activity,
            },
            finds: (e.severity != Severity::Info)
                .then(|| (e.rule.clone().unwrap_or_default(), e.severity)),
            after: Some(e.at.saturating_sub(from)),
            text: self.sentence(e, item.as_ref()),
        }
    }

    fn sentence(&self, e: &Event, item: Option<&OpenItem>) -> String {
        let headline = item.and_then(|i| i.headline.clone()).unwrap_or_default();
        let found = match &e.link {
            Some(Link::Report { id }) => self
                .daemon()
                .store
                .report(id)
                .map(|r| r.findings.iter().map(|f| f.rule.clone()).collect())
                .unwrap_or_else(|_| vec![]),
            _ => vec![],
        };
        format!("{} / {headline} / {}", e.summary, found.join(" "))
    }
}

/// An authorized_keys line. Not a real key: its bytes spell what it is.
pub fn key(comment: &str, n: u8) -> String {
    // "\0\0\0\x0bssh-ed25519\0\0\0 " and 32 bytes, base64.
    let body: String = std::iter::repeat_n((b'A' + n) as char, 40).collect();
    format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{body}bGE {comment}")
}
