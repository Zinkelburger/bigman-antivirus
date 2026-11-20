//! The journald sink: journald's native protocol over its datagram socket,
//! written from systemd's description (docs/references: "Native Journal
//! Protocol", https://systemd.io/JOURNAL_NATIVE_PROTOCOL/) and checked against
//! its client, src/libsystemd/sd-journal/journal-send.c.
//!
//! Each datagram is one entry: `KEY=value\n` per field, or, for a value that
//! contains a newline, `KEY\n`, the value's length as a little-endian u64, the
//! value and `\n`. An entry too large for a datagram (EMSGSIZE, or ENOBUFS as
//! systemd also treats it) is written to a sealed memfd whose descriptor is sent
//! with an empty payload. journald adds `_UID`, `_PID` and `_EXE` itself, which
//! is what lets a collector tell bigmand's records from forged ones.
use super::{Partial, Record, Sink, SCHEMA};
use anyhow::Context;
use std::{
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::net::UnixDatagram,
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const SOCKET: &str = "/run/systemd/journal/socket";
/// journald drops a unit's messages past RateLimitBurst= (10,000 by default,
/// up to 6 times that with free disk space) in RateLimitIntervalSec= (30 s),
/// and the sender cannot tell: the datagram was taken. The unit it counts is
/// the system one, so everything an account runs under its user manager
/// (user@UID.service: bigmand, its other services, apps the desktop started)
/// shares one allowance; seen with systemd 259. Records use at most half of
/// the default, and a backlog leaves over several passes instead of being
/// dropped; what the account's other programs log is beyond bigmand's reach.
pub const PACE: usize = 5_000;
pub const PACE_WINDOW: Duration = Duration::from_secs(30);
/// How long one send may wait on a full journal queue before it counts as a
/// failure and is retried later.
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
/// systemd's own client asks for this much send buffer; the kernel caps it.
const SNDBUF: libc::c_int = 8 * 1024 * 1024;

/// Points tests at a socket they bind instead of journald's. Read by debug
/// builds only, like BIGMAN_TEST_STAND_INS: nothing in a person's environment
/// can send a release build's records somewhere other than the journal.
pub const TEST_SOCKET: &str = "BIGMAN_JOURNAL_SOCKET";

/// journald's socket (in a debug build, the one `TEST_SOCKET` names).
pub fn socket_path() -> PathBuf {
    socket_path_for(cfg!(debug_assertions), std::env::var_os(TEST_SOCKET))
}

fn socket_path_for(debug_build: bool, test_socket: Option<std::ffi::OsString>) -> PathBuf {
    test_socket
        .filter(|_| debug_build)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(SOCKET))
}

/// A field name journald accepts and does not treat as trusted: uppercase
/// ASCII letters, digits and underscores, not starting with an underscore.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && !key.starts_with('_')
        && !key.starts_with(|c: char| c.is_ascii_digit())
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// Serializes fields for one entry, choosing the length-prefixed form for any
/// value that contains a newline.
pub fn encode(fields: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (key, value) in fields {
        debug_assert!(valid_key(key), "{key}");
        out.extend_from_slice(key.as_bytes());
        if value.contains(&b'\n') {
            out.push(b'\n');
            out.extend_from_slice(&(value.len() as u64).to_le_bytes());
        } else {
            out.push(b'=');
        }
        out.extend_from_slice(value);
        out.push(b'\n');
    }
    out
}

/// The journal fields of one record.
pub fn fields(r: &Record) -> Vec<(&'static str, String)> {
    let mut f = vec![
        ("MESSAGE", r.to_line()),
        ("PRIORITY", r.priority().to_string()),
        ("SYSLOG_IDENTIFIER", "bigman".into()),
        ("BIGMAN_SCHEMA", SCHEMA.into()),
        ("BIGMAN_KIND", r.kind.as_str().into()),
    ];
    // Left out, never sent empty, when the record has none. No SYSLOG_PID either:
    // Wazuh's agent would take it over the PID journald records itself.
    if let Some(rule) = r.rule.as_ref().filter(|rule| !rule.is_empty()) {
        f.push(("BIGMAN_RULE", rule.clone()));
    }
    if let Some(s) = r.severity_str() {
        f.push(("BIGMAN_SEVERITY", s.into()));
    }
    f
}

/// Sends one entry: as the datagram payload, or through a sealed memfd when it
/// is too large for one.
pub fn send_payload(socket: &UnixDatagram, payload: &[u8]) -> io::Result<()> {
    match socket.send(payload) {
        Ok(n) if n == payload.len() => Ok(()),
        Ok(n) => Err(io::Error::other(format!(
            "The journal took {n} of {} bytes",
            payload.len()
        ))),
        Err(e) if matches!(e.raw_os_error(), Some(libc::EMSGSIZE | libc::ENOBUFS)) => {
            send_memfd(socket, payload)
        }
        Err(e) => Err(e),
    }
}

fn send_memfd(socket: &UnixDatagram, payload: &[u8]) -> io::Result<()> {
    let fd = unsafe {
        libc::memfd_create(
            c"bigman-journal".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // Owns the descriptor from here, so every return closes it.
    let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.write_all(payload)?;
    let seals = libc::F_SEAL_SEAL | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE;
    if unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // An empty payload with exactly one descriptor in SCM_RIGHTS.
    let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) } as usize;
    let mut control = vec![0u8; space];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = space as _;
    unsafe {
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<libc::c_int>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(cmsg).cast::<libc::c_int>(), fd);
    }
    if unsafe { libc::sendmsg(socket.as_raw_fd(), &msg, libc::MSG_NOSIGNAL) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The journald sink. Connects lazily and reconnects after a failure, so a
/// restarted journald is picked up on the next try.
pub struct Journald {
    path: PathBuf,
    socket: Option<UnixDatagram>,
    /// When each record of the last [`PACE_WINDOW`] went out.
    recent: std::collections::VecDeque<Instant>,
    pace: usize,
}

impl Journald {
    pub fn new(path: &Path) -> Self {
        Self::paced(path, PACE)
    }

    /// A sink that sends at most `pace` records in any [`PACE_WINDOW`].
    pub fn paced(path: &Path, pace: usize) -> Self {
        Journald {
            path: path.into(),
            socket: None,
            recent: Default::default(),
            pace,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(&mut self) -> io::Result<&UnixDatagram> {
        if self.socket.is_none() {
            let socket = UnixDatagram::unbound()?;
            socket.set_write_timeout(Some(SEND_TIMEOUT))?;
            // Best effort: a larger buffer delays blocking, as systemd's client does.
            unsafe {
                libc::setsockopt(
                    socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    (&SNDBUF as *const libc::c_int).cast(),
                    std::mem::size_of::<libc::c_int>() as libc::socklen_t,
                );
            }
            socket.connect(&self.path)?;
            self.socket = Some(socket);
        }
        Ok(self.socket.as_ref().expect("connected above"))
    }

    fn send_one(&mut self, r: &Record) -> anyhow::Result<()> {
        let owned = fields(r);
        let borrowed: Vec<(&str, &[u8])> = owned.iter().map(|(k, v)| (*k, v.as_bytes())).collect();
        let payload = encode(&borrowed);
        let path = self.path.clone();
        let result = self
            .connect()
            .and_then(|socket| send_payload(socket, &payload));
        if result.is_err() {
            self.socket = None;
        } else {
            self.recent.push_back(Instant::now());
        }
        result.with_context(|| format!("Cannot write to the journal at {}", path.display()))
    }
}

impl Sink for Journald {
    fn send(&mut self, records: &[Record]) -> Result<(), Partial> {
        for (sent, r) in records.iter().enumerate() {
            if let Err(error) = self.send_one(r) {
                return Err(Partial { sent, error });
            }
        }
        Ok(())
    }

    fn room(&mut self) -> Option<usize> {
        while self
            .recent
            .front()
            .is_some_and(|at| at.elapsed() >= PACE_WINDOW)
        {
            self.recent.pop_front();
        }
        Some(self.pace.saturating_sub(self.recent.len()))
    }
}

#[cfg(test)]
#[test]
fn only_a_debug_build_takes_another_socket() {
    let named = Some(std::ffi::OsString::from("/run/user/1000/fake.sock"));
    assert_eq!(
        socket_path_for(true, named.clone()),
        Path::new("/run/user/1000/fake.sock")
    );
    assert_eq!(socket_path_for(false, named), Path::new(SOCKET));
    assert_eq!(socket_path_for(true, None), Path::new(SOCKET));
}

/// Test support: reads journald's format back into fields.
#[cfg(test)]
pub fn decode(mut data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = vec![];
    while !data.is_empty() {
        let end = data.iter().position(|b| *b == b'\n' || *b == b'=').unwrap();
        let key = String::from_utf8(data[..end].to_vec()).unwrap();
        if data[end] == b'=' {
            let stop = end + 1 + data[end + 1..].iter().position(|b| *b == b'\n').unwrap();
            out.push((key, data[end + 1..stop].to_vec()));
            data = &data[stop + 1..];
        } else {
            let len = u64::from_le_bytes(data[end + 1..end + 9].try_into().unwrap()) as usize;
            let start = end + 9;
            out.push((key, data[start..start + len].to_vec()));
            assert_eq!(data[start + len], b'\n');
            data = &data[start + len + 1..];
        }
    }
    out
}

/// Test support: a datagram socket standing in for journald, in a short private
/// directory (socket paths are limited to 107 bytes).
#[cfg(test)]
pub fn fake_journal() -> (tempfile::TempDir, PathBuf, UnixDatagram) {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let dir = tempfile::Builder::new()
        .prefix("bigman-j")
        .tempdir_in(base)
        .unwrap();
    let path = dir.path().join("journal.sock");
    let socket = UnixDatagram::bind(&path).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    (dir, path, socket)
}

/// Test support: one datagram and the descriptor passed with it, if any.
#[cfg(test)]
pub fn receive(socket: &UnixDatagram) -> (Vec<u8>, Option<std::fs::File>) {
    let mut buf = vec![0u8; 1 << 20];
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr().cast(),
        iov_len: buf.len(),
    };
    let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<libc::c_int>() as u32) } as usize;
    let mut control = vec![0u8; space];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = space as _;
    let n = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut msg, libc::MSG_CMSG_CLOEXEC) };
    assert!(n >= 0, "{}", io::Error::last_os_error());
    let mut file = None;
    unsafe {
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        if !cmsg.is_null() && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
            let fd = std::ptr::read_unaligned(libc::CMSG_DATA(cmsg).cast::<libc::c_int>());
            file = Some(std::fs::File::from_raw_fd(fd));
        }
    }
    buf.truncate(n as usize);
    (buf, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{record::Kind, Identity};
    use std::io::{Read, Seek};

    fn identity() -> Identity {
        Identity {
            host: "h".into(),
            host_id: None,
            user: None,
            uid: 1000,
            version: "0.2.0".into(),
            store_id: "s".into(),
        }
    }

    fn get<'a>(fields: &'a [(String, Vec<u8>)], key: &str) -> Option<&'a str> {
        fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| std::str::from_utf8(v).unwrap())
    }

    #[test]
    fn encodes_both_forms_as_systemd_documents() {
        // The documentation's own examples: FOO=BAR, and FOO with BAR length-prefixed.
        assert_eq!(encode(&[("FOO", b"BAR")]), b"FOO=BAR\n");
        assert_eq!(
            encode(&[("FOO", b"BAR\nBAZ")]),
            b"FOO\n\x07\x00\x00\x00\x00\x00\x00\x00BAR\nBAZ\n"
        );
        let mixed = encode(&[("A", b"1"), ("B", b"two\nlines"), ("C", b"")]);
        assert_eq!(
            decode(&mixed),
            vec![
                ("A".to_string(), b"1".to_vec()),
                ("B".to_string(), b"two\nlines".to_vec()),
                ("C".to_string(), b"".to_vec()),
            ]
        );
    }

    #[test]
    fn field_names_are_ones_journald_keeps() {
        let r = Record::event(
            &crate::model::Event {
                id: 1,
                at: 0,
                source: crate::model::SourceId::Scan,
                key: "k".into(),
                rule: Some("scan.detected".into()),
                severity: crate::model::Severity::High,
                summary: "s".into(),
                evidence: String::new(),
                seen_before: 0,
                first_at: 0,
                link: None,
            },
            &identity(),
            crate::export::EvidenceMode::Full,
        );
        for (key, _) in fields(&r) {
            assert!(valid_key(key), "{key}");
        }
        assert!(!valid_key("_UID") && !valid_key("lower") && !valid_key("") && !valid_key("1A"));
    }

    #[test]
    fn records_reach_a_fake_journal_with_their_fields() {
        let (_dir, path, server) = fake_journal();
        let mut sink = Journald::new(&path);
        let stopped = Record::stopped(&identity(), 3, 60, "request");
        let mut high = Record::lifecycle(&identity(), Kind::Event, 1, 0);
        high.severity = Some(crate::model::Severity::High);
        high.rule = Some("skill.runs-on-load".into());
        sink.send(&[stopped.clone(), high])
            .map_err(|p| p.error)
            .unwrap();
        let (first, fd) = receive(&server);
        assert!(fd.is_none());
        let f = decode(&first);
        assert_eq!(get(&f, "MESSAGE"), Some(stopped.to_line().as_str()));
        assert_eq!(get(&f, "SYSLOG_IDENTIFIER"), Some("bigman"));
        assert_eq!(get(&f, "PRIORITY"), Some("6"));
        assert_eq!(get(&f, "BIGMAN_SCHEMA"), Some("bigman.event/1"));
        assert_eq!(get(&f, "BIGMAN_KIND"), Some("stopped"));
        assert_eq!(get(&f, "BIGMAN_RULE"), None);
        assert_eq!(get(&f, "BIGMAN_SEVERITY"), None);
        assert_eq!(get(&f, "SYSLOG_PID"), None);
        let f = decode(&receive(&server).0);
        assert_eq!(get(&f, "PRIORITY"), Some("4"));
        assert_eq!(get(&f, "BIGMAN_RULE"), Some("skill.runs-on-load"));
        assert_eq!(get(&f, "BIGMAN_SEVERITY"), Some("high"));
    }

    #[test]
    fn an_entry_too_large_for_a_datagram_goes_through_a_sealed_memfd() {
        let (_dir, path, server) = fake_journal();
        let client = UnixDatagram::unbound().unwrap();
        // A small send buffer makes the kernel refuse a 64 KiB datagram with EMSGSIZE.
        let small: libc::c_int = 4096;
        unsafe {
            libc::setsockopt(
                client.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&small as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
        client.connect(&path).unwrap();
        let big = "x".repeat(64 * 1024) + "\nsecond line";
        let payload = encode(&[("MESSAGE", big.as_bytes()), ("PRIORITY", b"6")]);
        assert_eq!(
            client.send(&payload).unwrap_err().raw_os_error(),
            Some(libc::EMSGSIZE),
            "the test needs the plain send to be refused"
        );
        send_payload(&client, &payload).unwrap();
        let (data, fd) = receive(&server);
        assert!(
            data.is_empty(),
            "the payload is empty when a memfd is passed"
        );
        let mut file = fd.expect("a descriptor");
        let seals = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GET_SEALS) };
        let wanted =
            libc::F_SEAL_SEAL | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE;
        assert_eq!(seals & wanted, wanted, "fully sealed");
        let mut content = vec![];
        file.rewind().unwrap();
        file.read_to_end(&mut content).unwrap();
        let f = decode(&content);
        assert_eq!(get(&f, "MESSAGE"), Some(big.as_str()));
    }

    #[test]
    fn records_past_the_pace_wait_for_a_later_pass() {
        let (_dir, path, server) = fake_journal();
        let mut sink = Journald::paced(&path, 3);
        assert_eq!(sink.room(), Some(3));
        let r = Record::stopped(&identity(), 1, 0, "signal");
        sink.send(&[r.clone(), r.clone()])
            .map_err(|p| p.error)
            .unwrap();
        assert_eq!(sink.room(), Some(1));
        sink.send(std::slice::from_ref(&r))
            .map_err(|p| p.error)
            .unwrap();
        assert_eq!(sink.room(), Some(0));
        // Older than the window, they no longer count.
        let old = Instant::now().checked_sub(PACE_WINDOW).unwrap();
        sink.recent.iter_mut().take(2).for_each(|at| *at = old);
        assert_eq!(sink.room(), Some(2));
        for _ in 0..3 {
            receive(&server);
        }
        const {
            assert!(
                PACE * 2 <= 10_000,
                "half of journald's default burst at most"
            )
        };
    }

    #[test]
    fn a_missing_journal_is_a_failure_and_nothing_counts_as_sent() {
        let dir = tempfile::tempdir().unwrap();
        let mut sink = Journald::new(&dir.path().join("none.sock"));
        let p = sink
            .send(&[Record::stopped(&identity(), 1, 0, "signal")])
            .unwrap_err();
        assert_eq!(p.sent, 0);
        assert!(
            p.error.to_string().contains("Cannot write to the journal"),
            "{:#}",
            p.error
        );
    }
}
