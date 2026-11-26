//! The file sink: JSON lines appended to a file in a private directory, rotated
//! by size with renames (`events.jsonl` → `events.jsonl.1` → …) so a collector
//! tailing the file follows it. The account that runs Bigman can edit this file;
//! collectors that can read the journal should use the journald sink instead.
use super::{Partial, Record, Sink};
use anyhow::{bail, Context, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Component, Path, PathBuf},
};

/// Rotate once the file would grow past this.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Rotated files kept: `events.jsonl.1` to `events.jsonl.3`.
pub const KEEP: u32 = 3;
/// The file's mode. A policy may later widen it for a collector's group.
pub const MODE: u32 = 0o600;

/// Refuses a path the sink could not use safely: it must be absolute, name a
/// file, and contain no `.` or `..` parts.
pub fn check_path(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        bail!(
            "The export file must be an absolute path: {}",
            path.display()
        );
    }
    if path.file_name().is_none()
        || path
            .components()
            .skip(1)
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!(
            "The export file must name a file without . or .. parts: {}",
            path.display()
        );
    }
    if path.parent().is_none_or(|p| p == Path::new("/")) {
        bail!(
            "The export file needs a directory of its own: {}",
            path.display()
        );
    }
    Ok(())
}

/// The directory a file sink writes in, checked like Bigman's own state
/// directory: owned by you, not a symlink, mode 0700. A missing directory is
/// fine here; it is created 0700 on first write.
pub fn check_dir(path: &Path) -> Result<()> {
    check_path(path)?;
    let dir = path.parent().context("The export file has no directory")?;
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // It is created on first write, so the nearest folder that exists
            // must let you create it.
            let parent = dir
                .ancestors()
                .skip(1)
                .find(|a| a.exists())
                .context("The export file has no existing folder above it")?;
            let path = std::ffi::CString::new(parent.as_os_str().as_encoded_bytes())?;
            if unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } != 0 {
                bail!(
                    "{} cannot be created: you cannot write to {}",
                    dir.display(),
                    parent.display()
                );
            }
            Ok(())
        }
        Err(e) => Err(e).with_context(|| format!("Cannot read {}", dir.display())),
        Ok(meta) => {
            if !meta.is_dir()
                || meta.uid() != unsafe { libc::geteuid() }
                || meta.mode() & 0o077 != 0
            {
                bail!(
                    "Private directory must be owned by you, not a symlink, and mode 0700: {}",
                    dir.display()
                );
            }
            match OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(path)
            {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e).with_context(|| format!("Cannot open {}", path.display())),
                Ok(file) => {
                    if !file.metadata()?.is_file() {
                        bail!("The export file must be a regular file: {}", path.display());
                    }
                    check_ours(&file, path)
                }
            }
        }
    }
}

/// How every record line starts.
const RECORD_START: &[u8] = b"{\"bigman\":";

/// Refuses a file that holds something other than Bigman's records: the sink
/// appends to it, sets its mode and renames it when it grows, which would
/// damage any other file (`~/.ssh/config`). An empty file, or one whose first
/// line is a record (whole, or cut short by a full disk), is fine.
fn check_ours(file: &File, path: &Path) -> Result<()> {
    let len = file.metadata()?.len();
    if len == 0 {
        return Ok(());
    }
    let mut start = vec![0u8; RECORD_START.len().min(len as usize)];
    file.read_exact_at(&mut start, 0)
        .with_context(|| format!("Cannot read {}", path.display()))?;
    if start != RECORD_START[..start.len()] {
        bail!(
            "{} already holds something other than Bigman's records; choose a new file for them",
            path.display()
        );
    }
    Ok(())
}

/// The path of rotated file `n` (`events.jsonl.1`).
pub fn rotated(path: &Path, n: u32) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{n}"));
    PathBuf::from(name)
}

pub struct FileSink {
    path: PathBuf,
    mode: u32,
    max_bytes: u64,
    keep: u32,
    file: Option<File>,
}

impl FileSink {
    pub fn new(path: &Path) -> Self {
        FileSink {
            path: path.into(),
            mode: MODE,
            max_bytes: MAX_BYTES,
            keep: KEEP,
            file: None,
        }
    }

    /// A smaller rotation size, for tests.
    pub fn with_max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The open file, reopened when the path no longer names the file we hold
    /// (removed, or rotated by someone else).
    ///
    /// A file that does not end in a newline holds the start of a record whose
    /// write stopped part way (a full disk, a kill). The record is sent again
    /// whole, so the fragment is ended with a newline first: the collector
    /// then gets one line it cannot parse and every record after it intact,
    /// rather than the fragment and the next record merged into one bad line.
    /// The fragment is not cut off instead, because a file that shrinks makes
    /// a collector that follows it start over.
    fn open(&mut self) -> Result<&mut File> {
        if let Some(file) = &self.file {
            let held = file.metadata()?;
            let current = fs::symlink_metadata(&self.path).ok();
            if !current.is_some_and(|m| m.dev() == held.dev() && m.ino() == held.ino()) {
                self.file = None;
            }
        }
        if self.file.is_none() {
            check_path(&self.path)?;
            let dir = self
                .path
                .parent()
                .context("The export file has no directory")?;
            crate::store::private_dir(dir)?;
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .mode(self.mode)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(&self.path)
                .with_context(|| format!("Cannot open {}", self.path.display()))?;
            let meta = file.metadata()?;
            if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } {
                bail!(
                    "The export file must be a regular file you own: {}",
                    self.path.display()
                );
            }
            check_ours(&file, &self.path)?;
            if meta.mode() & 0o777 != self.mode {
                file.set_permissions(fs::Permissions::from_mode(self.mode))?;
            }
            if meta.len() > 0 {
                let mut last = [0u8];
                file.read_exact_at(&mut last, meta.len() - 1)
                    .with_context(|| format!("Cannot read {}", self.path.display()))?;
                if last != *b"\n" {
                    file.write_all(b"\n")
                        .with_context(|| format!("Cannot write {}", self.path.display()))?;
                }
            }
            self.file = Some(file);
        }
        Ok(self.file.as_mut().expect("opened above"))
    }

    /// Renames the files one step down, dropping the oldest, so the next write
    /// starts a new file. What this file was given reaches the disk first:
    /// `send` flushes only the file it ends on, and the lines it wrote here
    /// earlier in the same call are counted as sent.
    fn rotate(&mut self) -> Result<()> {
        if let Some(file) = self.file.take() {
            file.sync_data().context("Cannot flush the export file")?;
        }
        for n in (1..self.keep).rev() {
            match fs::rename(rotated(&self.path, n), rotated(&self.path, n + 1)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(e).context("Cannot rotate the export file")
                }
                _ => {}
            }
        }
        fs::rename(&self.path, rotated(&self.path, 1)).context("Cannot rotate the export file")
    }

    fn write_line(&mut self, line: &[u8]) -> Result<()> {
        let max = self.max_bytes;
        // The size on disk, not a count of our own writes: anything else that
        // appended counts too.
        let size = self.open()?.metadata()?.len();
        if size > 0 && size + line.len() as u64 > max {
            self.rotate()?;
        }
        let shown = self.path.display().to_string();
        let file = self.open()?;
        // One write per record, so a reader never sees half a line from us.
        file.write_all(line)
            .with_context(|| format!("Cannot write {shown}"))
    }
}

impl Sink for FileSink {
    fn send(&mut self, records: &[Record]) -> Result<(), Partial> {
        let mut written = 0;
        let mut failure = None;
        for r in records {
            let mut line = r.to_line().into_bytes();
            line.push(b'\n');
            match self.write_line(&line) {
                Ok(()) => written += 1,
                Err(e) => {
                    failure = Some(e);
                    break;
                }
            }
        }
        // The cursor moves only past lines that reached the disk.
        if written > 0 {
            if let Some(file) = &self.file {
                if let Err(e) = file.sync_data() {
                    self.file = None;
                    return Err(Partial {
                        sent: 0,
                        error: anyhow::Error::new(e).context("Cannot flush the export file"),
                    });
                }
            }
        }
        match failure {
            Some(error) => {
                self.file = None;
                Err(Partial {
                    sent: written,
                    error,
                })
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Identity;

    fn record(n: u64) -> Record {
        let identity = Identity {
            host: "h".into(),
            host_id: None,
            user: None,
            uid: 1000,
            version: "0.2.0".into(),
            store_id: "s".into(),
        };
        Record::stopped(&identity, n, 0, "signal")
    }

    fn lines(path: &Path) -> Vec<Record> {
        fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .map(|l| Record::from_line(l).unwrap())
            .collect()
    }

    #[test]
    fn appends_json_lines_in_a_private_directory() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("state/bigman/export/events.jsonl");
        let mut sink = FileSink::new(&path);
        sink.send(&[record(1), record(2)]).unwrap();
        sink.send(&[record(3)]).unwrap();
        assert_eq!(
            lines(&path)
                .iter()
                .map(|r| r.id.clone())
                .collect::<Vec<_>>(),
            [
                "h:1000:s:stopped:1",
                "h:1000:s:stopped:2",
                "h:1000:s:stopped:3"
            ]
        );
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::metadata(path.parent().unwrap()).unwrap().mode() & 0o777,
            0o700
        );
        // A broadened file is put back to 0600 when reopened.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        let mut again = FileSink::new(&path);
        again.send(&[record(4)]).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    }

    #[test]
    fn rotates_by_size_and_keeps_three() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("export/events.jsonl");
        let size = record(1).to_line().len() as u64 + 1;
        // Two records per file.
        let mut sink = FileSink::new(&path).with_max_bytes(size * 2);
        for n in 1..=9 {
            sink.send(&[record(n)]).unwrap();
        }
        let ids = |p: &Path| {
            lines(p)
                .iter()
                .map(|r| r.id.rsplit(':').next().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&path), ["9"]);
        assert_eq!(ids(&rotated(&path, 1)), ["7", "8"]);
        assert_eq!(ids(&rotated(&path, 2)), ["5", "6"]);
        assert_eq!(ids(&rotated(&path, 3)), ["3", "4"]);
        assert!(!rotated(&path, 4).exists(), "only three are kept");
    }

    #[test]
    fn a_record_cut_short_is_ended_before_the_next_one_is_appended() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("export/events.jsonl");
        let mut sink = FileSink::new(&path);
        sink.send(&[record(1)]).unwrap();
        // The disk filled part way through record 2: its start is in the file.
        let whole = record(2).to_line();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&whole.as_bytes()[..whole.len() / 2])
            .unwrap();
        drop(file);
        // The forwarder sends record 2 again, as it does after any failure
        // (the sink is reopened, as `send` leaves it after one).
        let mut sink = FileSink::new(&path);
        sink.send(&[record(2), record(3)]).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let read: Vec<Option<String>> = text
            .lines()
            .map(|l| Record::from_line(l).ok().map(|r| r.id))
            .collect();
        assert_eq!(
            read,
            [
                Some("h:1000:s:stopped:1".to_string()),
                None,
                Some("h:1000:s:stopped:2".to_string()),
                Some("h:1000:s:stopped:3".to_string()),
            ],
            "the fragment is a line of its own and nothing after it is damaged"
        );
        assert!(text.ends_with('\n'));
        // A file that already ends in a newline gets no blank line.
        let mut sink = FileSink::new(&path);
        sink.send(&[record(4)]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), 5);
        assert!(!fs::read_to_string(&path).unwrap().contains("\n\n"));
    }

    #[test]
    fn a_fragment_counts_toward_the_size_and_rotates_with_its_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("export/events.jsonl");
        let size = record(1).to_line().len() as u64 + 1;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(&path, "{\"bigman\":{\"schema\":\"bigman.ev").unwrap();
        let mut sink = FileSink::new(&path).with_max_bytes(size * 2);
        sink.send(&[record(1), record(2), record(3)]).unwrap();
        let ids = |p: &Path| -> Vec<String> {
            fs::read_to_string(p)
                .unwrap()
                .lines()
                .filter_map(|l| Record::from_line(l).ok())
                .map(|r| r.id.rsplit(':').next().unwrap().to_string())
                .collect()
        };
        assert_eq!(ids(&rotated(&path, 1)), ["1"]);
        assert_eq!(ids(&path), ["2", "3"]);
    }

    #[test]
    fn a_file_that_holds_something_else_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("ssh");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.join("config");
        let before = "Host example\n    User me\n";
        fs::write(&path, before).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        // Refused when the setting is previewed, and by the sink itself.
        let refused = check_dir(&path).unwrap_err().to_string();
        assert!(refused.contains("something other than"), "{refused}");
        let mut sink = FileSink::new(&path).with_max_bytes(10);
        let error = sink.send(&[record(1), record(2)]).unwrap_err();
        assert_eq!(error.sent, 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert!(!rotated(&path, 1).exists());
        // An empty file, and one Bigman wrote, are used.
        let empty = dir.join("events.jsonl");
        fs::write(&empty, "").unwrap();
        check_dir(&empty).unwrap();
        FileSink::new(&empty).send(&[record(1)]).unwrap();
        check_dir(&empty).unwrap();
        FileSink::new(&empty).send(&[record(2)]).unwrap();
        assert_eq!(lines(&empty).len(), 2);
    }

    #[test]
    fn a_file_removed_underneath_is_recreated() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("export/events.jsonl");
        let mut sink = FileSink::new(&path);
        sink.send(&[record(1)]).unwrap();
        fs::remove_file(&path).unwrap();
        sink.send(&[record(2)]).unwrap();
        assert_eq!(lines(&path).len(), 1);
    }

    #[test]
    fn refuses_symlinked_and_shared_directories_and_symlinked_files() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        fs::create_dir(&real).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o700)).unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let p = FileSink::new(&link.join("events.jsonl"))
            .send(&[record(1)])
            .unwrap_err();
        assert_eq!(p.sent, 0);
        assert!(
            p.error.to_string().contains("not a symlink"),
            "{:#}",
            p.error
        );
        assert!(check_dir(&link.join("events.jsonl")).is_err());

        let shared = d.path().join("shared");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(FileSink::new(&shared.join("events.jsonl"))
            .send(&[record(1)])
            .is_err());
        assert!(check_dir(&shared.join("events.jsonl")).is_err());

        let target = d.path().join("elsewhere");
        fs::write(&target, "").unwrap();
        std::os::unix::fs::symlink(&target, real.join("events.jsonl")).unwrap();
        assert!(FileSink::new(&real.join("events.jsonl"))
            .send(&[record(1)])
            .is_err());
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "",
            "nothing written through the link"
        );

        assert!(
            check_dir(&d.path().join("new/deeper/events.jsonl")).is_ok(),
            "missing is created later"
        );
        if unsafe { libc::geteuid() } != 0 {
            let e = check_dir(Path::new("/proc/bigman-test/events.jsonl")).unwrap_err();
            assert!(e.to_string().contains("cannot be created"), "{e}");
        }
        assert!(check_path(Path::new("/events.jsonl")).is_err());
        assert!(check_path(Path::new("/home/a/../b/events.jsonl")).is_err());
        assert!(check_path(Path::new("relative.jsonl")).is_err());
    }
}
