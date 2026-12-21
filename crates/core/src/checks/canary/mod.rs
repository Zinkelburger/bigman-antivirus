use crate::{
    model::{now, Report, Severity},
    notify::NotificationSettings,
    runner::{self, Cancel},
    store::{read_file, Store, MAX_INPUT},
    usage::{UsageEntry, UsageKind},
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    ffi::CString,
    fs,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use ts_rs::TS;
pub mod helper;
pub mod respond;
pub mod setup;
pub use respond::{Access, Reader, Responses};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Canary {
    pub id: String,
    pub path: PathBuf,
    pub created: u64,
    pub kind: String,
    /// What happens beyond logging and a notification when the decoy is touched.
    #[serde(default)]
    pub responses: Responses,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export, rename = "MonitorHealth")]
pub struct Health {
    pub updated: u64,
    pub pid: u32,
    pub watched: usize,
    pub configured: usize,
    pub errors: Vec<String>,
    #[serde(default)]
    pub watched_ids: Vec<String>,
    /// The reader-identification helper, as the monitor last saw it.
    #[serde(default)]
    pub helper: HelperHealth,
}
/// The monitor's link to the optional root helper that names readers.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct HelperHealth {
    pub connected: bool,
    /// Decoys the helper confirmed it watches.
    pub watched_ids: Vec<String>,
    pub errors: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ReadReceipt {
    pub id: String,
    pub canary_id: String,
    pub monitor_pid: u32,
    pub created: u64,
}
/// Registered decoys, the monitor heartbeat and the suggested path for a new one.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CanaryState {
    pub canaries: Vec<Canary>,
    pub monitor: Option<Health>,
    pub default_path: PathBuf,
    /// The root helper's system unit is installed.
    pub helper_installed: bool,
    /// Why reader identification cannot be turned on here, while it is off and
    /// cannot (it needs the Bigman package, which installs the helper).
    pub helper_unavailable: Option<String>,
    /// Why "lock your account" cannot work here, when it cannot.
    pub lock_unavailable: Option<String>,
    /// What locking this account costs here beyond what the choice says, when
    /// you are the only one who could unlock it.
    pub lock_warning: Option<String>,
    /// An administrator has let the helper lock this account. Saving a decoy
    /// with "lock your account" asks for that once.
    pub lock_allowed: bool,
}

pub fn state(store: &Store) -> Result<CanaryState> {
    Ok(CanaryState {
        canaries: list(store)?,
        monitor: setup::health(store),
        default_path: setup::default_path(),
        helper_installed: helper::installed(),
        helper_unavailable: (!helper::installed())
            .then(|| crate::privileged::unavailable(&bigman_admin::ops::Op::HelperOn))
            .flatten(),
        lock_unavailable: lock_unavailable(Path::new("/etc/passwd"), unsafe { libc::getuid() }),
        lock_warning: lock_warning_here(),
        lock_allowed: helper::lock_allowed(),
    })
}

/// The warning for this account on this computer, when locking can work at all.
pub fn lock_warning_here() -> Option<String> {
    let uid = unsafe { libc::getuid() };
    let passwd = Path::new("/etc/passwd");
    lock_unavailable(passwd, uid)
        .is_none()
        .then(|| lock_warning(passwd, Path::new("/etc/group"), uid))
        .flatten()
}

/// A locked account cannot use sudo or answer a password prompt either. When
/// this account is the only member of the administrators' group (wheel or
/// sudo), nobody is left to unlock it from inside the running system.
pub fn lock_warning(passwd: &Path, group: &Path, uid: u32) -> Option<String> {
    let name = bigman_canary_helper::server::local_user(passwd, uid)?;
    let groups = fs::read_to_string(group).ok()?;
    let mut admins = BTreeSet::new();
    let mut gids = vec![];
    for fields in groups.lines().map(|l| l.split(':').collect::<Vec<_>>()) {
        if fields.len() >= 4 && matches!(fields[0], "wheel" | "sudo") {
            gids.push(fields[2].to_string());
            admins.extend(
                fields[3]
                    .split(',')
                    .filter(|m| !m.is_empty())
                    .map(str::to_string),
            );
        }
    }
    // Members through their primary group are not in the group's own list.
    for fields in fs::read_to_string(passwd)
        .ok()?
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
    {
        if fields.len() >= 4 && gids.iter().any(|g| g == fields[3]) {
            admins.insert(fields[0].to_string());
        }
    }
    admins.remove("root");
    (admins.len() == 1 && admins.contains(&name)).then(|| {
        "You are this computer's only administrator. Unless root has a password of its own, unlocking the account then means starting the computer from a rescue system.".to_string()
    })
}

/// Account locking uses usermod, which only works on local accounts.
pub fn lock_unavailable(passwd: &Path, uid: u32) -> Option<String> {
    let defs = Path::new("/etc/login.defs");
    if uid < bigman_canary_helper::server::uid_min(defs)
        || uid > bigman_canary_helper::server::uid_max(defs)
    {
        return Some("Your account is a system account, which Bigman never locks.".into());
    }
    if bigman_canary_helper::server::local_user(passwd, uid).is_none() {
        return Some("Your account comes from a directory service (such as SSSD, LDAP or Active Directory), not this computer's /etc/passwd, so it can only be locked there.".into());
    }
    None
}

pub fn list(store: &Store) -> Result<Vec<Canary>> {
    if !store.root.join("canaries.json").exists() {
        return Ok(vec![]);
    }
    store.read("canaries.json")
}
pub fn create(store: &Store, path: &Path, remote_url: Option<&str>) -> Result<Canary> {
    create_with(store, path, remote_url, Responses::default())
}
pub fn create_with(
    store: &Store,
    path: &Path,
    remote_url: Option<&str>,
    responses: Responses,
) -> Result<Canary> {
    responses.validate()?;
    let _lock = store.lock("canaries.lock")?;
    let parent = fs::canonicalize(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    let p = parent.join(path.file_name().context("Choose a filename")?);
    if p.starts_with(&store.root) && !p.starts_with(store.root.join("canaries")) {
        bail!("Choose a decoy path outside application metadata");
    }
    let id = uuid::Uuid::new_v4().to_string();
    let (kind, contents) = if let Some(link) = remote_url {
        let u = url::Url::parse(link)?;
        if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
            bail!("Use an HTTPS token URL without embedded credentials");
        }
        ("hosted-url", format!("[InternetShortcut]\nURL={u}\n"))
    } else {
        ("local-decoy",format!("# Synthetic Bigman canary. Not a functioning credential.\nBIGMAN_CANARY_ID={id}\nDECOY_API_TOKEN=bigman_decoy_{}\n",uuid::Uuid::new_v4()))
    };
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&p)
        .context("Canaries never overwrite an existing file")?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    let c = Canary {
        id,
        path: p,
        created: now(),
        kind: kind.into(),
        responses,
    };
    let mut entries = list(store)?;
    entries.push(c.clone());
    store.write("canaries.json", &entries)?;
    Ok(c)
}
/// Replaces a decoy's responses. The monitor picks them up within a second.
pub fn set_responses(store: &Store, id: &str, responses: Responses) -> Result<Canary> {
    responses.validate()?;
    let _lock = store.lock("canaries.lock")?;
    let mut entries = list(store)?;
    let c = entries
        .iter_mut()
        .find(|c| c.id == id)
        .context("Unknown canary ID")?;
    c.responses = responses;
    let out = c.clone();
    store.write("canaries.json", &entries)?;
    Ok(out)
}
pub fn disarm(store: &Store, id: &str) -> Result<()> {
    let _lock = store.lock("canaries.lock")?;
    let mut entries = list(store)?;
    let old = entries.len();
    entries.retain(|c| c.id != id);
    if old == entries.len() {
        bail!("Unknown canary ID");
    }
    store.write("canaries.json", &entries)?;
    Ok(())
}
pub fn self_test(store: &Store, id: &str) -> Result<()> {
    let entries = list(store)?;
    let c = entries
        .iter()
        .find(|c| c.id == id)
        .context("Unknown canary ID")?;
    let _ = read_file(&c.path, MAX_INPUT)?;
    Ok(())
}
/// A pop-up from the monitor itself, which does not wait for bigmand to gather
/// entries, under the same choice as every other notification: none while they
/// are paused, and only findings to look at first unless you asked for the rest.
fn alert(store: &Store, rule: &str, summary: &str, body: &str) {
    // Settings that cannot be read are the defaults: a touched decoy is shown.
    let settings = store
        .path("bigman.db")
        .ok()
        .filter(|p| p.exists())
        .and_then(|p| crate::store::db::Db::open(&p).ok())
        .map(|db| NotificationSettings::load(&db))
        .unwrap_or_default();
    let wanted = if crate::notify::important(Some(rule)) {
        settings.findings
    } else {
        settings.minor_findings
    };
    if !wanted || settings.paused(now()) {
        return;
    }
    notify(summary, body);
    let _ = crate::usage::add(
        store,
        &[UsageEntry {
            at: now(),
            by: "bigman".into(),
            kind: UsageKind::Notification,
            name: rule.into(),
        }],
    );
}

pub fn notify(summary: &str, body: &str) {
    // Tests run the real monitor loop; under test only a stand-in notify-send
    // runs (crate::acting), never one that posts to the desktop of whoever is
    // sitting at it.
    if runner::available("notify-send") {
        if let Ok(mut notify_send) = crate::acting::command("notify-send") {
            let _ = runner::run(
                notify_send.args(["--app-name=Bigman", "--", summary, body]),
                3,
                &runner::cancel(),
            );
        }
    }
}

pub struct Watcher {
    file: fs::File,
    watches: HashMap<i32, PathBuf>,
}
impl Watcher {
    pub fn new() -> Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self {
            file: unsafe { fs::File::from_raw_fd(fd) },
            watches: HashMap::new(),
        })
    }
    pub fn configure(&mut self, entries: &[Canary]) -> Vec<String> {
        let parents: BTreeMap<PathBuf, ()> = entries
            .iter()
            .filter_map(|c| c.path.parent().map(|p| (p.to_path_buf(), ())))
            .collect();
        let obsolete: Vec<_> = self
            .watches
            .iter()
            .filter(|(_, p)| !parents.contains_key(*p))
            .map(|(wd, _)| *wd)
            .collect();
        for wd in obsolete {
            unsafe {
                libc::inotify_rm_watch(self.file.as_raw_fd(), wd);
            };
            self.watches.remove(&wd);
        }
        let mut errors = vec![];
        for p in parents.keys() {
            if self.watches.values().any(|v| v == p) {
                continue;
            }
            let c = match CString::new(p.as_os_str().as_bytes()) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            let mask = libc::IN_ACCESS
                | libc::IN_MODIFY
                | libc::IN_ATTRIB
                | libc::IN_DELETE
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_CREATE
                | libc::IN_DELETE_SELF
                | libc::IN_MOVE_SELF
                | libc::IN_ONLYDIR
                | libc::IN_DONT_FOLLOW;
            let wd = unsafe { libc::inotify_add_watch(self.file.as_raw_fd(), c.as_ptr(), mask) };
            if wd < 0 {
                errors.push(format!(
                    "Cannot watch {}: {}",
                    p.display(),
                    std::io::Error::last_os_error()
                ));
            } else {
                self.watches.insert(wd, p.clone());
            }
        }
        errors
    }
    /// Watches one directory with `mask`, for watchers other than the canaries'.
    pub fn add_dir(&mut self, dir: &Path, mask: u32) -> Result<()> {
        let c = CString::new(dir.as_os_str().as_bytes())?;
        let wd = unsafe { libc::inotify_add_watch(self.file.as_raw_fd(), c.as_ptr(), mask) };
        if wd < 0 {
            bail!(
                "Cannot watch {}: {}",
                dir.display(),
                std::io::Error::last_os_error()
            );
        }
        self.watches.insert(wd, dir.to_path_buf());
        Ok(())
    }
    pub fn events(&mut self) -> Result<Vec<(Option<PathBuf>, u32)>> {
        let mut buffer = [0u8; 65536];
        let mut out = vec![];
        loop {
            let size = match self.file.read(&mut buffer) {
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            if size == 0 {
                break;
            }
            let mut offset = 0;
            while offset + std::mem::size_of::<libc::inotify_event>() <= size {
                let event = unsafe {
                    std::ptr::read_unaligned(
                        buffer.as_ptr().add(offset).cast::<libc::inotify_event>(),
                    )
                };
                let start = offset + std::mem::size_of::<libc::inotify_event>();
                let end = start + event.len as usize;
                if end > size {
                    bail!("Truncated inotify event");
                }
                let name = &buffer[start..end];
                let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
                let path = self.watches.get(&event.wd).map(|p| {
                    if name.is_empty() {
                        p.clone()
                    } else {
                        p.join(std::ffi::OsStr::from_bytes(name))
                    }
                });
                if event.mask & (libc::IN_IGNORED | libc::IN_MOVE_SELF | libc::IN_DELETE_SELF) != 0
                {
                    if event.mask & libc::IN_IGNORED == 0 {
                        unsafe {
                            libc::inotify_rm_watch(self.file.as_raw_fd(), event.wd);
                        }
                    }
                    self.watches.remove(&event.wd);
                }
                out.push((path, event.mask));
                offset = end;
            }
        }
        Ok(out)
    }
}
/// What an inotify event mask means for a decoy, in plain words.
pub fn event_kinds(mask: u32) -> Vec<&'static str> {
    let mut kinds = vec![];
    if mask & libc::IN_ACCESS != 0 {
        kinds.push("content read");
    }
    if mask & libc::IN_MODIFY != 0 {
        kinds.push("content changed");
    }
    if mask & libc::IN_ATTRIB != 0 {
        kinds.push("metadata changed");
    }
    if mask & (libc::IN_DELETE | libc::IN_DELETE_SELF | libc::IN_MOVED_FROM | libc::IN_MOVE_SELF)
        != 0
    {
        kinds.push("removed or moved");
    }
    if mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 {
        kinds.push("created or replaced");
    }
    kinds
}

/// The canary rule: a decoy was touched while the monitor ran.
pub fn event_finding(r: &mut Report, canary_id: &str, kinds: &[&str], readers: &[Reader]) {
    let mut evidence = format!("Canary {}: {}", canary_id, kinds.join(", "));
    for reader in readers {
        evidence.push_str(&format!("\nBy {}", reader.label()));
        if !reader.cmdline.is_empty() {
            evidence.push_str(&format!(": {}", reader.cmdline));
        }
        if !reader.parents.is_empty() {
            evidence.push_str(&format!("\n  started by {}", reader.parents.join(" < ")));
        }
    }
    let advice = if readers.is_empty() {
        "Check recent activity. Backup/indexing tools and the Test button can also trigger decoys. Without reader identification, inotify cannot say which process did it."
    } else {
        "Check whether you recognise the process. Backup/indexing tools and the Test button can also trigger decoys."
    };
    r.add(
        "canary.event",
        Severity::High,
        "A decoy file was accessed or changed",
        evidence,
        advice,
    );
}

/// A decoy the helper was told to watch, with its device and inode then.
type Marked = (bigman_canary_helper::WatchFile, Option<(u64, u64)>);

/// The monitor's connection to the optional root helper. Absent or broken, the
/// monitor works as before and accesses are logged without a reader.
struct HelperLink {
    socket: PathBuf,
    client: Option<bigman_canary_helper::Client>,
    tried: Option<Instant>,
    /// What the helper was last told to watch, with each file's device and
    /// inode: its mark is on the inode, so a replaced decoy needs a new one.
    sent: Option<Vec<Marked>>,
    health: HelperHealth,
    /// Readers reported recently, waiting for inotify's event.
    readers: Vec<Named>,
    lost: bool,
}

/// One report from the helper: a process and what it did to a decoy.
struct Named {
    /// When the monitor received it.
    at: Instant,
    id: String,
    /// The fanotify events the report is for.
    mask: u64,
    reader: Reader,
}

/// How long a reader report waits for the matching inotify event.
const READER_WINDOW: Duration = Duration::from_secs(4);

/// The fanotify events that are a touch of the decoy by themselves. Opening
/// or closing the file is not one until something is read or changed.
const TOUCHED: u64 = libc::FAN_ACCESS | libc::FAN_MODIFY | libc::FAN_ATTRIB;

/// What a fanotify event mask means for a decoy, in the words of [`event_kinds`].
fn reported_kinds(mask: u64) -> Vec<&'static str> {
    let mut kinds = vec![];
    if mask & libc::FAN_ACCESS != 0 {
        kinds.push("content read");
    }
    if mask & libc::FAN_MODIFY != 0 {
        kinds.push("content changed");
    }
    if mask & libc::FAN_ATTRIB != 0 {
        kinds.push("metadata changed");
    }
    kinds
}

impl HelperLink {
    fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            client: None,
            tried: None,
            sent: None,
            health: HelperHealth::default(),
            readers: vec![],
            lost: false,
        }
    }
    fn drop_link(&mut self, error: impl std::fmt::Display) {
        self.client = None;
        self.sent = None;
        self.health = HelperHealth {
            errors: vec![format!("Lost the reader-identification helper: {error}")],
            ..HelperHealth::default()
        };
    }
    /// Connects when the helper is there (retrying every ten seconds), tells it
    /// the current decoys, and collects what it reported.
    fn sync(&mut self, entries: &[Canary]) {
        if self.client.is_none() {
            if self
                .tried
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
            {
                return;
            }
            self.tried = Some(Instant::now());
            match bigman_canary_helper::Client::connect(&self.socket) {
                Ok(c) => self.client = Some(c),
                Err(e) => {
                    self.health = HelperHealth::default();
                    if self.socket.exists() {
                        self.health.errors = vec![format!(
                            "Cannot reach the reader-identification helper: {e}"
                        )];
                    }
                    return;
                }
            }
        }
        let files: Vec<_> = entries
            .iter()
            .filter(|c| c.kind == "local-decoy")
            .map(|c| {
                let inode = fs::symlink_metadata(&c.path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| (m.dev(), m.ino()));
                let file = bigman_canary_helper::WatchFile {
                    id: c.id.clone(),
                    path: c.path.clone(),
                };
                (file, inode)
            })
            .collect();
        // Sent again when a decoy was replaced (an atomic save, a restore, a
        // copy moved over it), or reader identification would silently end.
        if self.sent.as_ref() != Some(&files) {
            let message = bigman_canary_helper::ClientMessage::Watch {
                files: files.iter().map(|(f, _)| f.clone()).collect(),
            };
            if let Err(e) = self.client.as_mut().map_or(Ok(()), |c| c.send(&message)) {
                return self.drop_link(e);
            }
            self.sent = Some(files);
        }
        self.poll();
    }
    fn poll(&mut self) {
        use bigman_canary_helper::HelperMessage;
        let Some(client) = self.client.as_mut() else {
            return;
        };
        match client.poll() {
            Ok(messages) => {
                for m in messages {
                    match m {
                        HelperMessage::Watching { ids, errors } => {
                            self.health = HelperHealth {
                                connected: true,
                                watched_ids: ids,
                                errors,
                            }
                        }
                        HelperMessage::Event {
                            id,
                            mask,
                            reader: Some(r),
                        } => self.readers.push(Named {
                            at: Instant::now(),
                            id,
                            mask,
                            reader: r.into(),
                        }),
                        HelperMessage::Event { .. } | HelperMessage::Locked { .. } => {}
                        HelperMessage::Lost => self.lost = true,
                        HelperMessage::Error { message } => self.health.errors.push(message),
                    }
                }
            }
            Err(e) => self.drop_link(e),
        }
        self.readers.retain(|n| n.at.elapsed() < READER_WINDOW);
    }
    /// The processes reported for decoy `id`, waiting briefly for the helper's
    /// report when it watches that decoy. Each is returned once.
    fn take_readers(&mut self, id: &str) -> Vec<Reader> {
        // Read what the helper has sent first: an older report for this decoy
        // must not stand in for the reader of this access.
        self.poll();
        if self.health.watched_ids.iter().any(|w| w == id) {
            let started = Instant::now();
            while self.client.is_some()
                && !self.readers.iter().any(|n| n.id == id)
                && started.elapsed() < Duration::from_millis(300)
            {
                std::thread::sleep(Duration::from_millis(20));
                self.poll();
            }
        }
        self.take(|n| n.id == id).1
    }
    /// The processes already reported for decoy `id`, without waiting: for an
    /// event inside the grouping window, where a burst of events must not hold
    /// the monitor up. A report that comes later is found by
    /// [`Self::late_readers`].
    fn ready_readers(&mut self, id: &str) -> Vec<Reader> {
        self.poll();
        self.take(|n| n.id == id).1
    }
    /// The reports for decoy `id` that no event claimed: those received before
    /// `drained`, when the monitor last emptied inotify's queue. The kernel
    /// queues an access for inotify before the helper can report it, so the
    /// event each of them belongs to has been dealt with by now. Returns what
    /// they say was done and by whom, leaving out reports that are not a touch
    /// by themselves (the file was only opened or closed).
    fn late_readers(&mut self, id: &str, drained: Instant) -> (u64, Vec<Reader>) {
        self.take(|n| n.id == id && n.at < drained && n.mask & TOUCHED == 0);
        let (mask, readers) = self.take(|n| n.id == id && n.at < drained);
        (mask & TOUCHED, readers)
    }
    /// Removes the reports `which` picks and returns their events and their
    /// processes, each process (PID and start time) once.
    fn take(&mut self, which: impl Fn(&Named) -> bool) -> (u64, Vec<Reader>) {
        let mut mask = 0;
        let mut out: Vec<Reader> = vec![];
        self.readers.retain(|n| {
            if !which(n) {
                return true;
            }
            mask |= n.mask;
            if !out
                .iter()
                .any(|o| (o.pid, o.start_time) == (n.reader.pid, n.reader.start_time))
            {
                out.push(n.reader.clone());
            }
            false
        });
        (mask, out)
    }
}

/// How long after a logged access further events for the decoy are grouped
/// with it.
const GROUPING: Duration = Duration::from_secs(3);

/// What was logged for one decoy inside the grouping window. A burst of events
/// from one access is logged once, but only an event that adds nothing is part
/// of the burst: a process the logged accesses did not name is another access,
/// however soon after the first it comes.
#[derive(Default)]
struct Logged {
    /// When the latest access was logged.
    at: Option<Instant>,
    /// The readers named in logged accesses (PID and start time), and when.
    readers: Vec<((u32, Option<u64>), Instant)>,
    /// The latest access was Bigman's own test read and named no reader: the
    /// helper's report for it, if it comes late, names Bigman.
    unnamed_test: bool,
}

impl Logged {
    /// True when an event by `readers` (none, when the helper named nobody) is
    /// part of an access already logged: one was logged within [`GROUPING`],
    /// and so was each of these readers.
    fn covers(&self, readers: &[Reader]) -> bool {
        self.covers_with(readers, Reader::bigman)
    }
    fn covers_with(&self, readers: &[Reader], bigman: impl Fn(&Reader) -> bool) -> bool {
        self.at.is_some_and(|t| t.elapsed() < GROUPING)
            && readers.iter().all(|r| {
                (self.unnamed_test && bigman(r))
                    || self
                        .readers
                        .iter()
                        .any(|(k, t)| *k == (r.pid, r.start_time) && t.elapsed() < GROUPING)
            })
    }
    /// Records an access logged at `now`.
    fn add(&mut self, readers: &[Reader], self_test: bool, now: Instant) {
        self.readers
            .retain(|(_, t)| now.saturating_duration_since(*t) < GROUPING);
        self.readers
            .extend(readers.iter().map(|r| ((r.pid, r.start_time), now)));
        self.at = Some(now);
        self.unnamed_test = self_test && readers.is_empty();
    }
}

/// True when an inotify event on `path` concerns decoy `c`. Events on the
/// folder itself only count when the folder is moved or deleted: listing a
/// folder (ls) reports a read of the folder, not of the decoy. A file manager
/// or file chooser showing the folder is different: it opens files whose name
/// does not say what they are, the decoy among them, and that is a read.
fn concerns(c: &Canary, path: &Path, mask: u32) -> bool {
    c.path == path
        || (c.path.parent() == Some(path)
            && mask & (libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) != 0)
}

/// The decoy no longer exists, in a folder that still does. A missing folder may
/// be an unmounted drive that comes back, so that decoy stays registered.
fn decoy_gone(path: &Path) -> bool {
    path.parent().is_some_and(Path::is_dir)
        && matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// How long after the responses ran for a reader (or, with no reader named,
/// for the decoy) they are held back, so one burst of reads runs a script or
/// logs out once.
const RESPONSE_COOLDOWN: Duration = Duration::from_secs(60);

/// Runs the monitor in the foreground until `stop`, for `bigman watch`.
pub fn watch(store: &Store, stop: &Cancel) -> Result<()> {
    monitor(store, stop, &|| true, respond::Commands::default())
}

/// The foreground monitor with the commands its responses run given, so tests
/// can substitute harmless ones.
pub fn watch_with(store: &Store, stop: &Cancel, commands: respond::Commands) -> Result<()> {
    monitor(store, stop, &|| true, commands)
}

/// bigmand's monitor thread: runs the monitor while it is switched on. Living in
/// bigmand's process, it ends however bigmand ends, even when bigmand is killed.
pub fn supervise(store: &Store, stop: &Cancel) {
    let mut reported = None;
    while !stop.load(Ordering::Relaxed) {
        let mut pause = Duration::from_millis(500);
        if setup::wanted(store) {
            let commands = respond::Commands::default();
            if let Err(e) = monitor(store, stop, &|| setup::wanted(store), commands) {
                let message = format!("{e:#}");
                if reported.as_ref() != Some(&message) {
                    eprintln!("bigmand: canary monitor: {}", crate::model::clean(&message));
                    reported = Some(message);
                }
                pause = Duration::from_secs(5);
            }
        }
        let started = Instant::now();
        while started.elapsed() < pause && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn monitor(
    store: &Store,
    stop: &Cancel,
    wanted: &dyn Fn() -> bool,
    commands: respond::Commands,
) -> Result<()> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(store.root.join("monitor.lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock).context("A monitor is already running")?;
    let mut watcher = Watcher::new()?;
    let mut helper = HelperLink::new(commands.helper_socket.clone());
    let commands = std::sync::Arc::new(commands);
    let mut logged: HashMap<String, Logged> = HashMap::new();
    let mut responded: HashMap<String, Instant> = HashMap::new();
    // The decoys the previous pass knew. Events for one that is new this pass
    // are its own creation, queued before it was registered: not a touch.
    let mut known: BTreeSet<String> = BTreeSet::new();
    let mut persist = Instant::now();
    let checking = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let startup = Report::new("Monitor started", "Canary and persistence monitoring");
    store.save(&startup)?;
    let result = (|| -> Result<()> {
        while !stop.load(Ordering::Relaxed) && wanted() {
            let entries = list(store)?;
            let mut errors = watcher.configure(&entries);
            helper.sync(&entries);
            for c in &entries {
                if !fs::symlink_metadata(&c.path).is_ok_and(|m| m.is_file()) {
                    errors.push(format!(
                        "Canary missing or replaced by a non-regular file: {}",
                        c.path.display()
                    ));
                }
            }
            store.write(
                "monitor-health.json",
                &Health {
                    updated: now(),
                    pid: std::process::id(),
                    watched: entries
                        .iter()
                        .filter(|c| {
                            c.path
                                .parent()
                                .is_some_and(|p| watcher.watches.values().any(|v| v == p))
                        })
                        .count(),
                    configured: entries.len(),
                    errors,
                    watched_ids: entries
                        .iter()
                        .filter(|c| {
                            fs::symlink_metadata(&c.path).is_ok_and(|m| m.is_file())
                                && c.path
                                    .parent()
                                    .is_some_and(|p| watcher.watches.values().any(|v| v == p))
                        })
                        .map(|c| c.id.clone())
                        .collect(),
                    helper: helper.health.clone(),
                },
            )?;
            if std::mem::take(&mut helper.lost) {
                let mut r = Report::new("Monitor event loss", "Reader identification");
                r.errors.push(
                    "The reader-identification queue overflowed. Some readers were not named."
                        .into(),
                );
                store.save(&r)?;
            }
            let drained = Instant::now();
            for (path, mask) in watcher.events()? {
                if mask & libc::IN_Q_OVERFLOW != 0 {
                    let mut r = Report::new("Monitor event loss", "inotify queue");
                    r.errors.push(
                        "Kernel event queue overflowed. Some access events were lost.".into(),
                    );
                    store.save(&r)?;
                    alert(
                        store,
                        "monitor.stopped",
                        "Bigman monitoring incomplete",
                        "Kernel event queue overflowed",
                    );
                    continue;
                }
                let Some(path) = path else {
                    continue;
                };
                for c in entries
                    .iter()
                    .filter(|c| known.contains(&c.id) && concerns(c, &path, mask))
                {
                    // A receipt proves a new kernel read event, even when notifications are debounced.
                    if c.path == path && mask & libc::IN_ACCESS != 0 {
                        store.write(
                            &format!("canaries/{}.read.json", c.id),
                            &ReadReceipt {
                                id: uuid::Uuid::new_v4().to_string(),
                                canary_id: c.id.clone(),
                                monitor_pid: std::process::id(),
                                created: now(),
                            },
                        )?;
                    }
                    // The check below reports a decoy's removal, once and undebounced.
                    if c.path == path
                        && mask & (libc::IN_DELETE | libc::IN_MOVED_FROM) != 0
                        && decoy_gone(&c.path)
                    {
                        continue;
                    }
                    let kinds = event_kinds(mask);
                    let readers = match logged.get(&c.id).filter(|l| l.covers(&[])) {
                        // Inside the grouping window of an access just logged.
                        // The helper's reports are read before the event is
                        // taken for part of that access: a process it did not
                        // name is another access, logged and answered.
                        Some(l) => {
                            let readers = helper.ready_readers(&c.id);
                            if kinds.is_empty() || l.covers(&readers) {
                                // Grouped. What belongs to the logged access
                                // is used up with it: a test read's marker and
                                // these reports must not attach to a later one.
                                if mask & libc::IN_ACCESS != 0 {
                                    respond::drop_test_marker(store, &c.id);
                                }
                                continue;
                            }
                            readers
                        }
                        None if kinds.is_empty() => continue,
                        None => helper.take_readers(&c.id),
                    };
                    let state = (store, &commands, &mut responded, &mut logged);
                    triggered(state, c, &kinds, readers)?;
                }
            }
            // A process the helper named only after its event was dealt with:
            // the report came late, the kernel had merged two readers' events
            // into one, or the decoy was reached by another name (a hard
            // link), which the watch on its folder does not see.
            for c in entries
                .iter()
                .filter(|c| known.contains(&c.id) && !decoy_gone(&c.path))
            {
                let (mask, readers) = helper.late_readers(&c.id, drained);
                if readers.is_empty() || logged.get(&c.id).is_some_and(|l| l.covers(&readers)) {
                    continue;
                }
                let state = (store, &commands, &mut responded, &mut logged);
                triggered(state, c, &reported_kinds(mask), readers)?;
            }
            // A deleted decoy alerts once and leaves the list, so nothing about a
            // file that no longer exists can alert again.
            for c in entries.iter().filter(|c| decoy_gone(&c.path)) {
                let mut r = Report::new("Canary triggered", c.path.display());
                event_finding(&mut r, &c.id, &["removed or moved"], &[]);
                r.coverage.push(
                    "The decoy no longer exists, so Bigman stopped watching it. Set up a new one to keep watching this path.".into(),
                );
                store.save(&r)?;
                disarm(store, &c.id)?;
                alert(
                    store,
                    "canary.event",
                    "Bigman canary removed",
                    &format!(
                        "{} is gone, so Bigman stopped watching it",
                        c.path.display()
                    ),
                );
            }
            known = entries.iter().map(|c| c.id.clone()).collect();
            // The startup-file comparison hashes thousands of files. It runs
            // beside the loop, so decoy events (and a test read's marker) are
            // never left waiting behind it.
            if persist.elapsed() > Duration::from_secs(300)
                && !checking.swap(true, Ordering::Relaxed)
            {
                persist = Instant::now();
                let (store, checking, stop) = (store.clone(), checking.clone(), stop.clone());
                std::thread::spawn(move || {
                    // Stopping the monitor cancels the comparison; that is not an error.
                    if let Err(e) = persistence_check(&store, &stop) {
                        if !stop.load(Ordering::Relaxed) {
                            eprintln!("bigman: the startup-file comparison did not finish: {e:#}");
                        }
                    }
                    checking.store(false, Ordering::Relaxed);
                });
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Ok(())
    })();
    let _ = fs::remove_file(store.root.join("monitor-health.json"));
    result
}

/// Compares startup files with the reviewed baseline and reports what changed
/// since the last comparison.
fn persistence_check(store: &Store, stop: &Cancel) -> Result<()> {
    let r = crate::checks::changes::changes(store, stop)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let fingerprint = crate::store::digest(&serde_json::to_vec(&(&r.findings, &r.errors))?);
    let previous = store
        .read::<String>("last-change-fingerprint.json")
        .unwrap_or_default();
    if previous != fingerprint {
        if !r.findings.is_empty() || !r.errors.is_empty() {
            store.save(&r)?;
        }
        if r.findings.iter().any(|f| f.severity != Severity::Info) || !r.errors.is_empty() {
            alert(
                store,
                "persistence.change",
                "Bigman system changes",
                r.status(),
            );
        }
        store.write("last-change-fingerprint.json", &fingerprint)?;
    }
    Ok(())
}

/// What a response cooldown is kept per: each named reader of the decoy (PID
/// and start time), so a throwaway process that touches the decoy first does
/// not use up the responses for the one that reads it next. Without reader
/// identification there is only the decoy.
fn cooldown_keys(id: &str, readers: &[Reader]) -> Vec<String> {
    if readers.is_empty() {
        return vec![id.to_string()];
    }
    readers
        .iter()
        .map(|r| format!("{id} {} {}", r.pid, r.start_time.unwrap_or_default()))
        .collect()
}

/// What every access is logged with: the store, the commands its responses
/// run, when the responses last ran, and what was logged for each decoy.
type AccessState<'a> = (
    &'a Store,
    &'a std::sync::Arc<respond::Commands>,
    &'a mut HashMap<String, Instant>,
    &'a mut HashMap<String, Logged>,
);

/// One noticed access by `readers` (none, when the helper named nobody): log
/// it, report it, run the decoy's responses in the background so the monitor
/// keeps watching meanwhile, then notify.
fn triggered(
    (store, commands, responded, logged): AccessState,
    c: &Canary,
    kinds: &[&str],
    readers: Vec<Reader>,
) -> Result<()> {
    let self_test = respond::take_self_test(store, &c.id, kinds, &readers);
    let routine = respond::routine_readers(&readers);
    let keys = cooldown_keys(&c.id, &readers);
    let cooling = keys.iter().all(|k| {
        responded
            .get(k)
            .is_some_and(|t| t.elapsed() < RESPONSE_COOLDOWN)
    });
    let run = c.responses.any() && !self_test && routine.is_none() && !cooling;
    let mut entry = Access {
        id: uuid::Uuid::new_v4().to_string(),
        time: now(),
        kinds: kinds.iter().map(|k| k.to_string()).collect(),
        readers: readers.clone(),
        self_test,
        skipped: (c.responses.any() && !run).then(|| {
            if self_test {
                "Bigman's own test read".to_string()
            } else if let Some(why) = &routine {
                why.clone()
            } else if readers.is_empty() {
                "The responses already ran for this decoy in the last minute".to_string()
            } else {
                "The responses already ran for this reader in the last minute".to_string()
            }
        }),
        outcomes: vec![],
    };
    // Read before this access is recorded, and before a log-out could end the monitor.
    let logged_out = respond::logged_out_recently(store, &c.id);
    respond::record(store, &c.id, &entry)?;
    logged
        .entry(c.id.clone())
        .or_default()
        .add(&readers, self_test, Instant::now());
    let mut r = Report::new("Canary triggered", c.path.display());
    event_finding(&mut r, &c.id, kinds, &readers);
    if self_test {
        r.details = "Bigman's own test read.".into();
        // Nothing to look at: setting a decoy up is not a decoy being opened.
        for f in &mut r.findings {
            f.severity = Severity::Info;
        }
    } else if run {
        r.details = format!("Responses started: {}", c.responses.describe().join("; "));
    } else if let Some(why) = routine.as_ref().filter(|_| c.responses.any()) {
        r.details = format!("Responses not run. {why}.");
    }
    r.coverage.push("Local events while monitor is running only; not access prevention or proof of exfiltration. Repeated events within three seconds are grouped, unless reader identification names a process the logged access did not. The decoy's access log records each access and what its responses did.".into());
    if readers.is_empty() {
        r.coverage.push("No reader identified: without the optional root helper, inotify cannot say which process did it.".into());
    }
    store.save(&r)?;
    let by = readers
        .first()
        .map(|r| format!(" by {}", r.label()))
        .unwrap_or_default();
    let summary = format!("{}: {}{by}", c.path.display(), kinds.join(", "));
    if run {
        responded.retain(|_, t| t.elapsed() < RESPONSE_COOLDOWN);
        for k in keys {
            responded.insert(k, Instant::now());
        }
        let (store, commands, c) = (store.clone(), commands.clone(), c.clone());
        // Started before the notification, which can take seconds to post.
        std::thread::spawn(move || {
            let (kinds, readers) = (entry.kinds.clone(), entry.readers.clone());
            let touch = respond::Touch {
                canary_id: &c.id,
                path: &c.path,
                kinds: &kinds,
                readers: &readers,
                logged_out,
            };
            respond::respond(&commands, &c.responses, &touch, |outcomes| {
                entry.outcomes = outcomes.to_vec();
                let _ = respond::record(&store, &c.id, &entry);
            });
        });
    }
    if !self_test {
        alert(store, "canary.event", "Bigman canary triggered", &summary);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_cannot_use_up_the_responses_for_the_next_one() {
        let reader = |pid, start| Reader {
            pid,
            start_time: Some(start),
            ..Reader::default()
        };
        let throwaway = cooldown_keys("d", &[reader(10, 1)]);
        let thief = cooldown_keys("d", &[reader(11, 2)]);
        assert!(throwaway.iter().all(|k| !thief.contains(k)));
        // The same process again, and a reused PID, by start time.
        assert_eq!(throwaway, cooldown_keys("d", &[reader(10, 1)]));
        assert_ne!(throwaway, cooldown_keys("d", &[reader(10, 5)]));
        // Another decoy has its own; with no reader named, only the decoy is known.
        assert_ne!(throwaway, cooldown_keys("e", &[reader(10, 1)]));
        assert_eq!(cooldown_keys("d", &[]), ["d"]);
    }

    #[test]
    fn only_an_event_that_adds_nothing_is_grouped_with_a_logged_access() {
        let reader = |pid, start| Reader {
            pid,
            start_time: Some(start),
            ..Reader::default()
        };
        let nobody = |_: &Reader| false;
        let now = Instant::now();
        let mut l = Logged::default();
        assert!(!l.covers_with(&[], nobody), "nothing is logged yet");
        l.add(&[reader(10, 1)], false, now);
        // More events of the same read: no reader named, or the same one.
        assert!(l.covers_with(&[], nobody));
        assert!(l.covers_with(&[reader(10, 1)], nobody));
        // Another process, alone or beside the logged one, and a reused PID.
        assert!(!l.covers_with(&[reader(11, 2)], nobody));
        assert!(!l.covers_with(&[reader(10, 1), reader(11, 2)], nobody));
        assert!(!l.covers_with(&[reader(10, 5)], nobody));
        // Once it is logged too, both are part of what was logged.
        l.add(&[reader(11, 2)], false, now);
        assert!(l.covers_with(&[reader(10, 1), reader(11, 2)], nobody));

        // Past the window nothing is grouped, and a reader logged before it
        // is logged again even when another access was logged since.
        let Some(before) = now.checked_sub(GROUPING + Duration::from_secs(1)) else {
            return;
        };
        let mut l = Logged::default();
        l.add(&[reader(10, 1)], false, before);
        assert!(!l.covers_with(&[], nobody));
        assert!(!l.covers_with(&[reader(10, 1)], nobody));
        l.add(&[reader(11, 2)], false, now);
        assert!(l.covers_with(&[reader(11, 2)], nobody));
        assert!(!l.covers_with(&[reader(10, 1)], nobody));

        // Bigman's own test read, logged before the helper named anyone: its
        // late report names Bigman and is part of the test. Any other process
        // is not, and a test that named its reader allows nobody else.
        let bigman = |r: &Reader| r.pid == 10;
        let mut t = Logged::default();
        t.add(&[], true, now);
        assert!(t.covers_with(&[reader(10, 1)], bigman));
        assert!(!t.covers_with(&[reader(11, 2)], bigman));
        let mut t = Logged::default();
        t.add(&[reader(12, 3)], true, now);
        assert!(!t.covers_with(&[reader(10, 1)], bigman));
    }

    #[test]
    fn a_report_no_event_claimed_is_taken_once_its_event_was_dealt_with() {
        let mut h = HelperLink::new("/nonexistent/helper.sock".into());
        let report = |id: &str, mask, pid| Named {
            at: Instant::now(),
            id: id.into(),
            mask,
            reader: Reader {
                pid,
                start_time: Some(1),
                ..Reader::default()
            },
        };
        h.readers.push(report("d", libc::FAN_OPEN, 10));
        h.readers.push(report("d", libc::FAN_ACCESS, 11));
        h.readers
            .push(report("d", libc::FAN_OPEN | libc::FAN_MODIFY, 12));
        h.readers.push(report("d", libc::FAN_ACCESS, 11));
        h.readers.push(report("e", libc::FAN_ACCESS, 13));
        std::thread::sleep(Duration::from_millis(5));
        let drained = Instant::now();
        std::thread::sleep(Duration::from_millis(5));
        h.readers.push(report("d", libc::FAN_ACCESS, 14));
        let pids = |readers: &[Reader]| readers.iter().map(|r| r.pid).collect::<Vec<_>>();
        // Opening the file is not a touch by itself, and each process is named once.
        let (mask, readers) = h.late_readers("d", drained);
        assert_eq!(pids(&readers), [11, 12]);
        assert_eq!(reported_kinds(mask), ["content read", "content changed"]);
        // The other decoy's report and the one whose event may still come stay.
        assert_eq!(h.readers.len(), 2);
        assert_eq!(pids(&h.late_readers("d", drained).1), [] as [u32; 0]);
        assert_eq!(pids(&h.ready_readers("d")), [14]);
        assert_eq!(pids(&h.take_readers("e")), [13]);
    }

    #[test]
    fn a_reader_the_logged_access_did_not_name_is_logged_and_answered() {
        use bigman_canary_helper::{ClientMessage, HelperMessage};
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        use std::sync::{Arc, Mutex};
        let d = crate::acting::stand_in_folder().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let sockets = tempfile::tempdir_in(runtime).unwrap();
        let socket = sockets.path().join("h.sock");
        // A helper that watches whatever it is asked to and names whoever the
        // test tells it to, so the readers and their timing are the test's.
        let listener = UnixListener::bind(&socket).unwrap();
        let (connected, connection) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let writer = Arc::new(Mutex::new(stream.try_clone().unwrap()));
                let _ = connected.send(writer.clone());
                std::thread::spawn(move || {
                    let mut input = std::io::BufReader::new(stream);
                    while let Ok(Some(ClientMessage::Watch { files })) =
                        bigman_canary_helper::receive(&mut input)
                    {
                        let reply = HelperMessage::Watching {
                            ids: files.into_iter().map(|f| f.id).collect(),
                            errors: vec![],
                        };
                        if bigman_canary_helper::send(&mut *writer.lock().unwrap(), &reply).is_err()
                        {
                            break;
                        }
                    }
                });
            }
        });
        let calls = d.path().join("calls");
        let fake = |name: &str| {
            let p = d.path().join(name);
            fs::write(
                &p,
                format!(
                    "#!/bin/sh\necho \"{name} $BIGMAN_READER_PID\" >> {}\n",
                    calls.display()
                ),
            )
            .unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
            p
        };
        let commands = respond::Commands {
            loginctl: fake("loginctl"),
            nmcli: fake("nmcli"),
            proc: "/proc".into(),
            helper_socket: socket,
            script_timeout: 5,
        };
        // Only a script: nothing here locks, logs out or kills.
        let c = create_with(
            &store,
            &d.path().join("decoy.env"),
            None,
            Responses {
                script: Some(fake("script")),
                ..Responses::default()
            },
        )
        .unwrap();
        let stop = runner::cancel();
        let monitor = {
            let (store, stop) = (store.clone(), stop.clone());
            std::thread::spawn(move || watch_with(&store, &stop, commands))
        };
        let helper = connection
            .recv_timeout(Duration::from_secs(10))
            .expect("the monitor connects to the helper");
        wait_for(|| {
            setup::health(&store)
                .filter(|h| h.watched_ids.contains(&c.id) && h.helper.watched_ids.contains(&c.id))
        });
        let name = |mask: u64, reader: bigman_canary_helper::Reader| {
            let event = HelperMessage::Event {
                id: c.id.clone(),
                mask,
                reader: Some(reader),
            };
            bigman_canary_helper::send(&mut *helper.lock().unwrap(), &event).unwrap();
        };
        let entry_by = |pid: u32| {
            respond::log(&store, &c.id)
                .unwrap()
                .into_iter()
                .find(|a| a.readers.iter().any(|r| r.pid == pid))
        };
        // No process has a PID above the kernel's limit of 4194304.
        let stranger = |pid: u32| bigman_canary_helper::Reader {
            pid,
            uid: Some(unsafe { libc::getuid() }),
            name: "stealer".into(),
            exe: Some("/home/u/.cache/stealer".into()),
            start_time: Some(7),
            user_code: Some(vec!["it runs a file of yours".into()]),
            ..Default::default()
        };

        // A routine reader first: the monitoring process itself.
        let me = std::process::id();
        name(
            libc::FAN_ACCESS,
            bigman_canary_helper::Reader {
                pid: me,
                name: "bigmand".into(),
                start_time: bigman_canary_helper::reader::start_time(Path::new("/proc"), me),
                ..Default::default()
            },
        );
        fs::read(&c.path).unwrap();
        let routine = wait_for(|| entry_by(me));
        assert!(
            routine
                .skipped
                .as_deref()
                .is_some_and(|s| s.contains("Bigman itself")),
            "{routine:?}"
        );
        assert!(routine.outcomes.is_empty());

        // Another process reads the decoy at once, well inside the three
        // seconds in which events are grouped with that access. It is not
        // part of it: it is logged, and the responses run for it.
        name(libc::FAN_ACCESS, stranger(5_000_001));
        fs::read(&c.path).unwrap();
        let second = wait_for(|| entry_by(5_000_001).filter(|a| a.outcomes.len() == 1));
        assert_eq!(second.kinds, ["content read"]);
        assert!(!second.self_test && second.skipped.is_none(), "{second:?}");
        assert!(second.outcomes[0].ok, "{second:?}");
        assert_ne!(second.id, routine.id);

        // A process named with no event of its own left to match (the report
        // came after its event was grouped, or the read was through a hard
        // link) is an access too.
        name(libc::FAN_ACCESS | libc::FAN_OPEN, stranger(5_000_002));
        let late = wait_for(|| entry_by(5_000_002).filter(|a| a.outcomes.len() == 1));
        assert_eq!(late.kinds, ["content read"]);
        assert!(late.outcomes[0].ok, "{late:?}");

        // Opening the decoy without reading it is not an access.
        name(libc::FAN_OPEN, stranger(5_000_003));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(entry_by(5_000_003).is_none());
        assert_eq!(
            fs::read_to_string(&calls)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["script 5000001", "script 5000002"]
        );
        stop.store(true, Ordering::Relaxed);
        monitor.join().unwrap().unwrap();
    }

    fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
        let started = Instant::now();
        loop {
            if let Some(v) = f() {
                return v;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn the_helper_names_the_process_in_the_access_log() {
        use std::os::unix::net::UnixListener;
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        // Socket paths under the temp dir can exceed the 107-byte limit.
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let sockets = tempfile::tempdir_in(runtime).unwrap();
        let socket = sockets.path().join("h.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let uid = bigman_canary_helper::server::peer_uid(&stream).unwrap();
                std::thread::spawn(move || {
                    let config = bigman_canary_helper::server::Config {
                        usermod: "/bin/false".into(),
                        ..Default::default()
                    };
                    let _ = bigman_canary_helper::server::serve(&config, stream, uid);
                });
            }
        });
        let c = create(&store, &d.path().join("decoy.env"), None).unwrap();
        let stop = runner::cancel();
        let commands = respond::Commands {
            helper_socket: socket,
            ..Default::default()
        };
        let monitor = {
            let (store, stop) = (store.clone(), stop.clone());
            std::thread::spawn(move || watch_with(&store, &stop, commands))
        };
        wait_for(|| {
            setup::health(&store)
                .filter(|h| h.helper.connected && h.helper.watched_ids.contains(&c.id))
        });
        // The helper runs in this process without root, so the kernel names
        // only this process: exactly the reader here.
        fs::read(&c.path).unwrap();
        let access = wait_for(|| respond::log(&store, &c.id).unwrap().pop());
        assert_eq!(access.readers.len(), 1, "{access:?}");
        assert_eq!(access.readers[0].pid, std::process::id());
        assert_eq!(access.readers[0].uid, Some(unsafe { libc::getuid() }));
        // The log entry is written just before the report.
        let report = wait_for(|| {
            store
                .history()
                .unwrap()
                .into_iter()
                .find(|r| r.kind == "Canary triggered")
        });
        let full = store.report(&report.id).unwrap();
        assert!(full.findings[0]
            .evidence
            .contains(&format!("PID {}", std::process::id())));

        // The decoy is replaced by a copy moved over it, as an editor's save
        // or a restore does. The helper's mark was on the old file: the monitor
        // asks for a new one, so the next read still names its reader.
        let copy = d.path().join("decoy.env.new");
        fs::copy(&c.path, &copy).unwrap();
        fs::rename(&copy, &c.path).unwrap();
        // Past the three seconds in which events are grouped with the replacement.
        std::thread::sleep(Duration::from_millis(3500));
        fs::read(&c.path).unwrap();
        let read = wait_for(|| {
            respond::log(&store, &c.id)
                .unwrap()
                .into_iter()
                .find(|a| a.kinds == ["content read"] && a.id != access.id)
        });
        assert_eq!(read.readers.len(), 1, "{read:?}");
        assert_eq!(read.readers[0].pid, std::process::id());
        stop.store(true, Ordering::Relaxed);
        monitor.join().unwrap().unwrap();
    }

    #[test]
    fn listing_the_folder_is_not_a_read_of_the_decoy() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let c = create(&store, &d.path().join("decoy.env"), None).unwrap();
        let mut w = Watcher::new().unwrap();
        assert!(w.configure(std::slice::from_ref(&c)).is_empty());
        fs::read_dir(d.path()).unwrap().for_each(drop);
        let events = w.events().unwrap();
        assert!(
            !events.is_empty(),
            "listing a watched folder reports a folder read"
        );
        assert!(events
            .iter()
            .all(|(p, m)| !p.as_ref().is_some_and(|p| concerns(&c, p, *m))));
        self_test(&store, &c.id).unwrap();
        assert!(w
            .events()
            .unwrap()
            .iter()
            .any(|(p, m)| p.as_ref().is_some_and(|p| concerns(&c, p, *m))));
    }

    #[test]
    fn a_touch_is_logged_and_runs_the_chosen_responses_but_a_test_read_does_not() {
        use std::os::unix::fs::PermissionsExt;
        let d = crate::acting::stand_in_folder().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let decoys = d.path().join("documents");
        fs::create_dir(&decoys).unwrap();
        let calls = d.path().join("calls");
        let fake = |name: &str| {
            let p = d.path().join(name);
            fs::write(
                &p,
                format!("#!/bin/sh\necho \"{name} $*\" >> {}\n", calls.display()),
            )
            .unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
            p
        };
        let commands = respond::Commands {
            loginctl: fake("loginctl"),
            nmcli: fake("nmcli"),
            proc: "/proc".into(),
            helper_socket: d.path().join("no-helper.sock"),
            script_timeout: 5,
        };
        let c = create_with(
            &store,
            &decoys.join("decoy.env"),
            None,
            Responses {
                network_off: true,
                script: Some(fake("script")),
                ..Responses::default()
            },
        )
        .unwrap();
        let stop = runner::cancel();
        let monitor = {
            let (store, stop) = (store.clone(), stop.clone());
            std::thread::spawn(move || watch_with(&store, &stop, commands))
        };
        wait_for(|| setup::health(&store).filter(|h| h.watched_ids.contains(&c.id)));

        respond::mark_test(&store, &c.id).unwrap();
        self_test(&store, &c.id).unwrap();
        let test = wait_for(|| respond::log(&store, &c.id).unwrap().pop());
        assert!(test.self_test);
        let entered = wait_for(|| {
            let all = store.history().unwrap();
            all.into_iter().find(|r| r.kind == "Canary triggered")
        });
        assert_eq!(entered.findings[0].severity, Severity::Info);
        assert_eq!(test.skipped.as_deref(), Some("Bigman's own test read"));
        assert!(
            !store
                .path(&format!("canaries/{}.test.json", c.id))
                .unwrap()
                .exists(),
            "the monitor uses the test marker up"
        );

        std::thread::sleep(Duration::from_secs(3));
        fs::read_dir(&decoys).unwrap().for_each(drop);
        fs::read(&c.path).unwrap();
        let touch = wait_for(|| {
            respond::log(&store, &c.id)
                .unwrap()
                .into_iter()
                .find(|a| !a.self_test && a.outcomes.len() == 2)
        });
        assert_eq!(touch.kinds, ["content read"]);
        assert!(touch.outcomes.iter().all(|o| o.ok), "{touch:?}");
        assert_eq!(
            fs::read_to_string(&calls)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["script ", "nmcli networking off"]
        );
        assert_eq!(
            respond::log(&store, &c.id).unwrap().len(),
            2,
            "the folder listing was not logged"
        );
        let reports = store.history().unwrap();
        assert!(reports.iter().any(|r| r.kind == "Canary triggered"));

        // A second decoy in the folder already watched: writing it is not a
        // touch, so its responses stay quiet until something reads it.
        let second = create_with(
            &store,
            &decoys.join("second.env"),
            None,
            Responses {
                network_off: true,
                ..Responses::default()
            },
        )
        .unwrap();
        wait_for(|| setup::health(&store).filter(|h| h.watched_ids.contains(&second.id)));
        std::thread::sleep(Duration::from_millis(1500));
        assert!(
            respond::log(&store, &second.id).unwrap().is_empty(),
            "creating a decoy was logged as an access"
        );
        assert_eq!(fs::read_to_string(&calls).unwrap().lines().count(), 2);
        fs::read(&second.path).unwrap();
        let read = wait_for(|| {
            respond::log(&store, &second.id)
                .unwrap()
                .into_iter()
                .find(|a| a.outcomes.len() == 1)
        });
        assert_eq!(read.kinds, ["content read"]);
        stop.store(true, Ordering::Relaxed);
        monitor.join().unwrap().unwrap();
    }

    #[test]
    fn warns_only_the_one_administrator_about_locking() {
        let d = tempfile::tempdir().unwrap();
        let (passwd, group) = (d.path().join("passwd"), d.path().join("group"));
        fs::write(
            &passwd,
            "root:x:0:0::/root:/bin/bash\nana:x:1000:1000::/home/ana:/bin/bash\nben:x:1001:1001::/home/ben:/bin/bash\nops:x:1002:10::/home/ops:/bin/bash\n",
        )
        .unwrap();
        fs::write(&group, "root:x:0:\nwheel:x:10:root,ana\nana:x:1000:\n").unwrap();
        // ops is in wheel through its primary group, so ana is not the only one.
        assert_eq!(lock_warning(&passwd, &group, 1000), None);
        fs::write(&group, "root:x:0:\nwheel:x:27:root,ana\nana:x:1000:\n").unwrap();
        assert!(lock_warning(&passwd, &group, 1000)
            .unwrap()
            .contains("only administrator"));
        // Someone who is not an administrator has one to turn to.
        assert_eq!(lock_warning(&passwd, &group, 1001), None);
        fs::write(&group, "sudo:x:27:ana,ben\n").unwrap();
        assert_eq!(lock_warning(&passwd, &group, 1000), None);
    }
    #[test]
    fn only_the_decoy_or_its_folder_going_away_concerns_it() {
        let c = Canary {
            id: "id".into(),
            path: PathBuf::from("/home/u/Documents/decoy.env"),
            created: 0,
            kind: "local-decoy".into(),
            responses: Responses::default(),
        };
        let folder = Path::new("/home/u/Documents");
        let listing = libc::IN_ACCESS | libc::IN_ISDIR;
        assert!(!concerns(&c, folder, listing));
        assert!(!concerns(&c, folder, libc::IN_ATTRIB | libc::IN_ISDIR));
        assert!(!concerns(&c, &folder.join("other.txt"), libc::IN_ACCESS));
        assert!(concerns(&c, folder, libc::IN_DELETE_SELF));
        assert!(concerns(&c, folder, libc::IN_MOVE_SELF));
        assert!(concerns(&c, &c.path, libc::IN_ACCESS));
    }
    #[test]
    fn only_a_missing_file_in_a_present_folder_is_gone() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("decoy.env");
        assert!(decoy_gone(&file));
        fs::write(&file, "x").unwrap();
        assert!(!decoy_gone(&file));
        assert!(!decoy_gone(&d.path().join("unmounted/decoy.env")));
    }
    #[test]
    fn a_deleted_decoy_alerts_once_and_leaves_the_list() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let folder = d.path().join("documents");
        fs::create_dir(&folder).unwrap();
        let c = create(&store, &folder.join("decoy.env"), None).unwrap();
        let stop = runner::cancel();
        let thread = {
            let (store, stop) = (store.clone(), stop.clone());
            std::thread::spawn(move || watch(&store, &stop))
        };
        let wait_for = |done: &dyn Fn() -> bool| {
            let started = Instant::now();
            while !done() {
                assert!(started.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        wait_for(&|| setup::health(&store).is_some_and(|h| h.watched_ids == [c.id.clone()]));
        fs::remove_file(&c.path).unwrap();
        wait_for(&|| list(&store).unwrap().is_empty());
        fs::read_dir(&folder).unwrap().for_each(drop);
        std::thread::sleep(Duration::from_millis(1200));
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap().unwrap();
        let alerts: Vec<_> = fs::read_dir(store.root.join("reports"))
            .unwrap()
            .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
            .filter(|r| r.contains("canary.event"))
            .collect();
        assert_eq!(alerts.len(), 1, "{alerts:?}");
        assert!(alerts[0].contains("removed or moved"));
    }
    #[test]
    fn reattaches_after_parent_directory_replacement() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let parent = d.path().join("documents");
        fs::create_dir(&parent).unwrap();
        let c = create(&store, &parent.join("decoy.env"), None).unwrap();
        let mut watcher = Watcher::new().unwrap();
        assert!(watcher.configure(std::slice::from_ref(&c)).is_empty());
        fs::rename(&parent, d.path().join("old-documents")).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&c.path, "replacement fixture").unwrap();
        watcher.events().unwrap();
        assert!(watcher.configure(std::slice::from_ref(&c)).is_empty());
        self_test(&store, &c.id).unwrap();
        assert!(watcher
            .events()
            .unwrap()
            .iter()
            .any(|(path, mask)| path.as_ref() == Some(&c.path) && mask & libc::IN_ACCESS != 0));
    }
    #[test]
    fn real_kernel_read_event_and_no_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(Some(d.path().join("state"))).unwrap();
        let p = d.path().join("decoy.env");
        let c = create(&s, &p, None).unwrap();
        assert!(create(&s, &p, None).is_err());
        let mut w = Watcher::new().unwrap();
        assert!(w.configure(std::slice::from_ref(&c)).is_empty());
        self_test(&s, &c.id).unwrap();
        let events = w.events().unwrap();
        assert!(events
            .iter()
            .any(|(p, m)| p.as_ref() == Some(&c.path) && m & libc::IN_ACCESS != 0));
        disarm(&s, &c.id).unwrap();
        assert!(p.exists());
        assert!(list(&s).unwrap().is_empty());
    }
}
