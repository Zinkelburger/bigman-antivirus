//! Archives listed without extracting (DS-13): zip, and tar plain or compressed
//! with gzip, xz, zstd or bzip2. Names, link targets, modes and sizes are read;
//! no entry is written to disk. Launchers inside go through the `desktop` rules.
use crate::{
    checks::desktop,
    limits::{self, Budget, Capped},
    model::{Report, Severity, SkipReason},
    runner::{self, Cancel},
};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::Stdio,
    sync::atomic::Ordering,
};

const MAX_ENTRIES: usize = 100_000;
/// The zip central directory is read up to this size; 100,000 entries with
/// ordinary names take about a tenth of it.
const MAX_DIR: u64 = 64 * 1024 * 1024;
/// How much of a compressed tar stream is read before the listing stops.
const MAX_STREAM: u64 = 2 * 1024 * 1024 * 1024;
/// Declared expansion at or above this ratio and size reads as a bomb.
const BOMB_RATIO: u64 = 100;
const BOMB_SIZE: u64 = 64 * 1024 * 1024;
/// Findings of one kind show this many entries, then a count.
const EXAMPLES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarZst,
    TarBz2,
    /// Recognised, not listed: 7z, RAR.
    Unsupported(&'static str),
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::TarBz2 => "tar.bz2",
            Format::Unsupported(name) => name,
        }
    }
}

/// The format from the first bytes; the file name does not count.
pub fn format_of(path: &Path) -> Option<Format> {
    format_of_head(&head(&mut File::open(path).ok()?))
}

/// Up to the first 512 bytes the reader gives.
fn head(reader: &mut impl Read) -> Vec<u8> {
    let mut head = vec![0u8; 512];
    let mut n = 0;
    while n < head.len() {
        match reader.read(&mut head[n..]) {
            Ok(0) | Err(_) => break,
            Ok(read) => n += read,
        }
    }
    head.truncate(n);
    head
}

fn format_of_head(head: &[u8]) -> Option<Format> {
    Some(match head {
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => Format::Zip,
        [0x1f, 0x8b, ..] => Format::TarGz,
        [0xfd, b'7', b'z', b'X', b'Z', 0, ..] => Format::TarXz,
        [0x28, 0xb5, 0x2f, 0xfd, ..] => Format::TarZst,
        [b'B', b'Z', b'h', ..] => Format::TarBz2,
        [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => Format::Unsupported("7z"),
        [b'R', b'a', b'r', b'!', 0x1a, 0x07, ..] => Format::Unsupported("RAR"),
        _ if head.len() >= 262 && &head[257..262] == b"ustar" => Format::Tar,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Dir,
    Symlink,
    Hardlink,
    Device,
    Fifo,
    Other,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// Where a symlink points, or the entry a hardlink repeats.
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub mode: u32,
    /// Size once extracted, as the archive declares it.
    #[serde(default)]
    pub size: u64,
    /// The text of a small `.desktop` entry, for the launcher rules.
    #[serde(default)]
    pub content: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Listing {
    /// Size of the archive file itself.
    pub compressed: u64,
    pub entries: Vec<Entry>,
    /// The listing stopped at a limit; later entries were not seen.
    #[serde(default)]
    pub truncated: Option<String>,
    /// Every entry was listed, but the text of some wanted entries was not
    /// kept (too large, encrypted, compressed in a way this listing does not
    /// read, or past the kept-text total); rules that read text did not see them.
    #[serde(default)]
    pub unread_text: Option<String>,
}

/// Inspect's archive check: list, then apply the rules.
pub fn check(path: &Path, stop: &Cancel) -> Result<(Report, Listing)> {
    check_with(path, stop, &LAUNCHERS)
}

/// The archive check, keeping the text of the entries `want` names as well, for
/// inspectors that look further at particular archives (npm, wheels, crates).
pub fn check_with(path: &Path, stop: &Cancel, want: &Want) -> Result<(Report, Listing)> {
    let mut r = Report::new("Archive check", path.display());
    let Some(format) = format_of(path) else {
        std::fs::metadata(path).with_context(|| format!("Cannot read {}", path.display()))?;
        bail!("Not a zip or tar archive");
    };
    if let Format::Unsupported(name) = format {
        r.coverage.skip(
            format!("{name} archive"),
            SkipReason::NotApplicable,
            format!("{name} archives cannot be listed yet; nothing inside was checked."),
        );
        return Ok((r, Listing::default()));
    }
    r.sha256 = Some(file_digest(path)?);
    let listing = list_with(path, format, stop, want)?;
    let n = listing.entries.len();
    let entries = if n == 1 { "entry" } else { "entries" };
    r.coverage
        .checked(format!("{n} {entries} ({})", format.label()));
    r.coverage.push(notes().into());
    if let Some(why) = &listing.truncated {
        r.coverage.skip(
            "Later entries",
            if stop.load(Ordering::Relaxed) {
                SkipReason::Cancelled
            } else {
                SkipReason::LimitReached
            },
            why.clone(),
        );
    }
    if let Some(why) = &listing.unread_text {
        r.coverage.skip(
            "Text of some entries",
            SkipReason::LimitReached,
            why.clone(),
        );
    }
    assess(&mut r, &listing);
    Ok((r, listing))
}

pub fn notes() -> &'static str {
    "Lists the archive without extracting it: entry names, link targets, permissions and declared sizes. Launchers inside are read as text. Other file contents are not checked; scan the archive with ClamAV for known malware."
}

pub(crate) fn file_digest(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Which entries' text a listing keeps, and up to how many bytes each.
pub struct Want {
    pub entry: fn(&str) -> bool,
    /// Entries kept by their exact name as well, for names only known after a
    /// first listing (a crate's custom build script).
    pub names: Vec<String>,
    pub max: u64,
}

impl Want {
    fn keeps(&self, name: &str) -> bool {
        (self.entry)(name) || self.names.iter().any(|n| n == name)
    }
}

pub const LAUNCHERS: Want = Want {
    entry: is_launcher,
    names: Vec::new(),
    max: desktop::MAX_LAUNCHER,
};

/// Kept text across one listing, charged with the bytes kept; beyond it, later
/// entries are listed without text and the listing says so (`unread_text`).
const MAX_KEPT: u64 = 64 * 1024 * 1024;

pub fn list(path: &Path, format: Format, stop: &Cancel) -> Result<Listing> {
    list_with(path, format, stop, &LAUNCHERS)
}

/// A listing that also keeps the text of the entries `want` names.
pub fn list_with(path: &Path, format: Format, stop: &Cancel, want: &Want) -> Result<Listing> {
    let compressed = std::fs::metadata(path)?.len();
    let mut listing = match format {
        Format::Zip => zip(&mut File::open(path)?, want)?,
        Format::Tar => tar(File::open(path)?, stop, want)?,
        Format::TarGz => tar(
            flate2::read::MultiGzDecoder::new(File::open(path)?),
            stop,
            want,
        )?,
        Format::TarXz => decompressed("xz", path, stop, want)?,
        Format::TarZst => decompressed("zstd", path, stop, want)?,
        Format::TarBz2 => decompressed("bzip2", path, stop, want)?,
        Format::Unsupported(name) => bail!("{name} archives cannot be listed"),
    };
    listing.compressed = compressed;
    Ok(listing)
}

/// A compressed tar stream that is `size` bytes of `path` from `offset`, such as
/// a .deb member, listed in place without copying it out.
pub fn list_part(
    path: &Path,
    offset: u64,
    size: u64,
    stop: &Cancel,
    want: &Want,
) -> Result<Listing> {
    let part = || -> Result<std::io::Take<File>> {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        Ok(file.take(size))
    };
    let format = format_of_head(&head(&mut part()?)).context("Unknown compression")?;
    let mut listing = match format {
        Format::Tar => tar(part()?, stop, want)?,
        Format::TarGz => tar(flate2::read::MultiGzDecoder::new(part()?), stop, want)?,
        Format::TarXz | Format::TarZst | Format::TarBz2 => {
            let tool = tool(format);
            let cmd = runner::stream_parser_command(tool, &["-dc"])?;
            piped(tool, cmd, Some(Box::new(part()?)), stop, want)?
        }
        Format::Zip | Format::Unsupported(_) => bail!("{} is not a tar stream", format.label()),
    };
    listing.compressed = size;
    Ok(listing)
}

fn tool(format: Format) -> &'static str {
    match format {
        Format::TarXz => "xz",
        Format::TarZst => "zstd",
        _ => "bzip2",
    }
}

/// xz, zstd and bzip2 streams go through the system tool, isolated like the
/// PDF parsers, and are read as they come out.
fn decompressed(tool: &str, path: &Path, stop: &Cancel, want: &Want) -> Result<Listing> {
    let cmd = runner::parser_command(tool, &["-dc"], path)?;
    piped(tool, cmd, None, stop, want)
}

/// Runs a decompressor, feeding it `input` on stdin when given, and lists the
/// tar stream it writes.
fn piped(
    tool: &str,
    mut cmd: std::process::Command,
    input: Option<Box<dyn Read + Send>>,
    stop: &Cancel,
    want: &Want,
) -> Result<Listing> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Cannot start {tool}"))?;
    let feeder = input.zip(child.stdin.take()).map(|(mut from, mut to)| {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut from, &mut to);
        })
    });
    let mut out = child.stdout.take().unwrap();
    let mut listing = tar(&mut out, stop, want);
    // A listing that ended by itself: read what the tool still writes (the
    // padding after the end of a tar), so it can finish and say whether it
    // decoded the whole input. One that writes more than that is stopped;
    // extractors ignore what follows the end of a tar, so it does not count.
    let mut finished = false;
    if listing.as_ref().is_ok_and(|l| l.truncated.is_none()) {
        let rest = std::io::copy(&mut (&mut out).take(MAX_TRAILER + 1), &mut std::io::sink());
        finished = rest.is_ok_and(|n| n <= MAX_TRAILER);
    }
    if !finished {
        let _ = child.kill();
    }
    let status = child.wait();
    if let Some(feeder) = feeder {
        let _ = feeder.join();
    }
    if let Ok(l) = listing.as_mut() {
        if finished && !status.is_ok_and(|s| s.success()) {
            l.truncated = Some(format!(
                "{tool} stopped with an error before the end of its input; entries after the ones listed may be missing."
            ));
        }
    }
    listing
}

/// What a decompressor may still write after the end of the tar stream before
/// it is stopped: GNU tar pads an archive to 10 KiB records.
const MAX_TRAILER: u64 = 1024 * 1024;

/// Long names, link targets and pax records are read up to this size each;
/// PATH_MAX is 4096, so a larger one is not a name any extractor would use.
const MAX_META: u64 = 64 * 1024;

/// What a listing keeps, charged as it goes: entry names and link targets
/// against `limits::MAX_NAMES`, wanted text against `MAX_KEPT`.
struct Kept {
    names: Budget,
    text: Budget,
}

impl Kept {
    fn new() -> Self {
        Self {
            names: Budget::new(limits::MAX_NAMES),
            text: Budget::new(MAX_KEPT),
        }
    }
    /// Charges an entry's name and target; false once the names total is spent.
    fn name(&mut self, name: &str, target: &str) -> bool {
        self.names.take((name.len() + target.len()) as u64)
    }
}

fn names_limit() -> String {
    format!(
        "Stopped after {} of entry names and link targets.",
        limits::size(limits::MAX_NAMES)
    )
}

fn text_limit() -> String {
    format!(
        "The text of later entries was not read after {} in total.",
        limits::size(MAX_KEPT)
    )
}

fn unread_size(name: &str, size: u64, max: u64) -> String {
    format!(
        "{name} is {size} bytes, more than the {} read of one entry; its text was not read.",
        limits::size(max)
    )
}

/// One pending extension record (GNU long name or link, pax header) applies to
/// the next real entry.
#[derive(Default)]
struct Pending {
    long_name: Option<Vec<u8>>,
    long_link: Option<Vec<u8>>,
    pax: Option<Vec<u8>>,
}

fn pax_value<'a>(pax: &'a Option<Vec<u8>>, key: &[u8]) -> Option<&'a [u8]> {
    tar::PaxExtensions::new(pax.as_deref()?)
        .filter_map(|f| f.ok())
        .find(|f| f.key_bytes() == key)
        .map(|f| f.value_bytes())
}

fn without_nul(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(&[0]).unwrap_or(bytes)
}

/// Lists a tar stream. Entries are read raw, and GNU long names and pax
/// records are handled here rather than by the tar crate, which reads one of
/// any declared size whole into memory.
fn tar(reader: impl Read, stop: &Cancel, want: &Want) -> Result<Listing> {
    let mut archive = tar::Archive::new(Capped::new(reader, MAX_STREAM, "uncompressed data"));
    let mut listing = Listing::default();
    let mut kept = Kept::new();
    let mut pending = Pending::default();
    let mut entries = archive.entries().context("Not a tar archive")?.raw(true);
    let mut raw = 0usize;
    loop {
        if stop.load(Ordering::Relaxed) {
            listing.truncated = Some("Cancelled".into());
            break;
        }
        let i = listing.entries.len();
        if i >= MAX_ENTRIES {
            listing.truncated = Some(format!("Stopped after {MAX_ENTRIES} entries."));
            break;
        }
        let Some(entry) = entries.next() else { break };
        raw += 1;
        let mut e = match entry {
            Ok(e) => e,
            Err(_) if raw == 1 => {
                bail!("The compressed file holds a single file, not a tar archive")
            }
            Err(e) => {
                listing.truncated = Some(format!("The archive is damaged after entry {i}: {e}"));
                break;
            }
        };
        let tar_type = e.header().entry_type();
        let slot = if tar_type.is_gnu_longname() {
            Some((&mut pending.long_name, "long name"))
        } else if tar_type.is_gnu_longlink() {
            Some((&mut pending.long_link, "long link target"))
        } else if tar_type.is_pax_local_extensions() {
            Some((&mut pending.pax, "extended header"))
        } else {
            None
        };
        if let Some((slot, what)) = slot {
            let size = e.size();
            if size > MAX_META {
                listing.truncated = Some(format!(
                    "Entry {} has a {what} of {size} bytes, more than the {} any extractor uses; the listing stopped there.",
                    i + 1,
                    limits::size(MAX_META)
                ));
                break;
            }
            let mut b = vec![];
            if let Err(err) = e.read_to_end(&mut b) {
                listing.truncated = Some(format!("The archive is damaged after entry {i}: {err}"));
                break;
            }
            *slot = Some(b);
            continue;
        }
        // A global pax header describes the whole archive, not an entry.
        if tar_type.is_pax_global_extensions() {
            continue;
        }
        let meta = std::mem::take(&mut pending);
        let header = e.header();
        // The tar crate moves to the next header by the header's own size; a pax
        // size that differs would put the listing out of step with extractors.
        if let Some(pax_size) = pax_value(&meta.pax, b"size") {
            let declared = header.entry_size().unwrap_or(0).to_string();
            if pax_size != declared.as_bytes() {
                listing.truncated = Some(format!(
                    "Entry {} declares its size in an extended header ({}), which this listing does not follow; it stopped there.",
                    i + 1,
                    String::from_utf8_lossy(pax_size)
                ));
                break;
            }
        }
        let kind = if tar_type.is_dir() {
            Kind::Dir
        } else if tar_type.is_symlink() {
            Kind::Symlink
        } else if tar_type.is_hard_link() {
            Kind::Hardlink
        } else if tar_type.is_character_special() || tar_type.is_block_special() {
            Kind::Device
        } else if tar_type.is_fifo() {
            Kind::Fifo
        } else if tar_type.is_file() || tar_type.is_gnu_sparse() || tar_type.is_contiguous() {
            Kind::File
        } else {
            Kind::Other
        };
        let name = match meta.long_name.as_deref() {
            Some(long) => String::from_utf8_lossy(without_nul(long)).into_owned(),
            None => match pax_value(&meta.pax, b"path") {
                Some(path) => String::from_utf8_lossy(path).into_owned(),
                None => String::from_utf8_lossy(&header.path_bytes()).into_owned(),
            },
        };
        let target = match meta.long_link.as_deref() {
            Some(long) => String::from_utf8_lossy(without_nul(long)).into_owned(),
            None => match pax_value(&meta.pax, b"linkpath") {
                Some(path) => String::from_utf8_lossy(path).into_owned(),
                None => header
                    .link_name_bytes()
                    .map(|t| String::from_utf8_lossy(&t).into_owned())
                    .unwrap_or_default(),
            },
        };
        if !kept.name(&name, &target) {
            listing.truncated = Some(names_limit());
            break;
        }
        let mode = header.mode().unwrap_or(0);
        let size = e.size();
        let named = kind == Kind::File && want.keeps(&name);
        if named && size > want.max && listing.unread_text.is_none() {
            listing.unread_text = Some(unread_size(&name, size, want.max));
        }
        let wanted = named && size <= want.max;
        // The entry's reader ends at its size, so what is read is at most that.
        let keep = wanted && kept.text.take(size);
        if wanted && !keep && listing.unread_text.is_none() {
            listing.unread_text = Some(text_limit());
        }
        let content = keep
            .then(|| {
                let mut b = vec![];
                e.by_ref()
                    .take(want.max)
                    .read_to_end(&mut b)
                    .ok()
                    .map(|_| String::from_utf8_lossy(&b).into_owned())
            })
            .flatten();
        if keep && content.is_none() && listing.unread_text.is_none() {
            listing.unread_text = Some(format!(
                "{name} could not be read to its end; its text was not read."
            ));
        }
        listing.entries.push(Entry {
            name,
            kind,
            target,
            mode,
            size,
            content,
        });
    }
    if archive.into_inner().reached() {
        listing.truncated = Some(format!(
            "Stopped after {} of uncompressed data.",
            limits::size(MAX_STREAM)
        ));
    }
    Ok(listing)
}

fn le16(b: &[u8], at: usize) -> Option<u64> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as u64)
}
fn le32(b: &[u8], at: usize) -> Option<u64> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as u64)
}
fn le64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The zip central directory, which is what extractors go by.
fn zip(file: &mut File, want: &Want) -> Result<Listing> {
    let len = file.metadata()?.len();
    // The end record sits in the last 22 bytes plus a comment of up to 64 KiB.
    let tail_len = len.min(22 + 65535);
    file.seek(SeekFrom::Start(len - tail_len))?;
    let mut tail = vec![0; tail_len as usize];
    file.read_exact(&mut tail)?;
    let end = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..i + 4] == [b'P', b'K', 5, 6])
        .context("No zip central directory; the file is damaged or not a zip")?;
    let mut count = le16(&tail, end + 10).unwrap_or(0);
    let mut size = le32(&tail, end + 12).unwrap_or(0);
    let mut offset = le32(&tail, end + 16).unwrap_or(0);
    if (count == 0xffff || size == 0xffff_ffff || offset == 0xffff_ffff) && end >= 20 {
        // Zip64: a locator just before the end record points at the larger record.
        let locator = &tail[end - 20..end];
        if locator[..4] == [b'P', b'K', 6, 7] {
            let at = le64(locator, 8).context("zip64 locator")?;
            let mut record = [0u8; 56];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut record)?;
            if record[..4] == [b'P', b'K', 6, 6] {
                count = le64(&record, 32).unwrap_or(count);
                size = le64(&record, 40).unwrap_or(size);
                offset = le64(&record, 48).unwrap_or(offset);
            }
        }
    }
    if offset.checked_add(size).is_none_or(|e| e > len) {
        bail!("The zip central directory is larger than the file; it is damaged");
    }
    let mut listing = Listing::default();
    if size > MAX_DIR {
        listing.truncated = Some(format!(
            "Stopped after {} of the zip's central directory.",
            limits::size(MAX_DIR)
        ));
    }
    let mut dir = vec![0; size.min(MAX_DIR) as usize];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut dir)?;
    let mut kept = Kept::new();
    let mut at = 0;
    while at + 46 <= dir.len() && dir[at..at + 4] == [b'P', b'K', 1, 2] {
        if listing.entries.len() >= MAX_ENTRIES {
            listing.truncated = Some(format!("Stopped after {MAX_ENTRIES} entries."));
            break;
        }
        let host = dir[at + 5];
        let flags = le16(&dir, at + 8).unwrap_or(0);
        let method = le16(&dir, at + 10).unwrap_or(0);
        let mut packed = le32(&dir, at + 20).unwrap_or(0);
        let mut size = le32(&dir, at + 24).unwrap_or(0);
        let name_len = le16(&dir, at + 28).unwrap_or(0) as usize;
        let extra_len = le16(&dir, at + 30).unwrap_or(0) as usize;
        let comment_len = le16(&dir, at + 32).unwrap_or(0) as usize;
        let external = le32(&dir, at + 38).unwrap_or(0);
        let mut local = le32(&dir, at + 42).unwrap_or(0);
        let name_end = at + 46 + name_len;
        let Some(raw) = dir.get(at + 46..name_end) else {
            break;
        };
        let mut name = String::from_utf8_lossy(raw).into_owned();
        if let Some(extra) = dir.get(name_end..name_end + extra_len) {
            let mut i = 0;
            while i + 4 <= extra.len() {
                let id = le16(extra, i).unwrap_or(0);
                let n = le16(extra, i + 2).unwrap_or(0) as usize;
                let record = &extra[i + 4..(i + 4 + n).min(extra.len())];
                if id == 1 {
                    // Zip64 sizes and offset follow, in order, for each field
                    // saturated above.
                    let mut j = 0;
                    for field in [&mut size, &mut packed, &mut local] {
                        if *field == 0xffff_ffff {
                            *field = le64(record, j).unwrap_or(*field);
                            j += 8;
                        }
                    }
                } else if id == 0x7075 && record.first() == Some(&1) {
                    // Info-ZIP Unicode Path: unzip, libarchive and libzip name
                    // the file from it when its CRC-32 of the plain name matches.
                    let mut crc = flate2::Crc::new();
                    crc.update(raw);
                    if le32(record, 1) == Some(u64::from(crc.sum())) {
                        name = String::from_utf8_lossy(&record[5..]).into_owned();
                    }
                }
                i += 4 + n;
            }
        }
        let mode = if host == 3 {
            (external >> 16) as u32
        } else {
            0
        };
        let kind = match mode & 0o170000 {
            0o120000 => Kind::Symlink,
            0o040000 => Kind::Dir,
            0o020000 | 0o060000 => Kind::Device,
            0o010000 => Kind::Fifo,
            0o140000 => Kind::Other,
            _ if name.ends_with('/') => Kind::Dir,
            _ => Kind::File,
        };
        // A symlink's target and a launcher's text are the entry's data.
        let max = if kind == Kind::Symlink {
            4096
        } else {
            want.max
        };
        let wanted = kind == Kind::Symlink || (kind == Kind::File && want.keeps(&name));
        let fits = kind == Kind::Symlink || size <= kept.text.left();
        let keep = wanted && flags & 1 == 0 && size <= max && fits;
        // Read no more than the entry declares: entries may share one stream, and
        // an entry whose data runs past its declared size is not read at all.
        let data = keep
            .then(|| zip_data(file, local, packed, method, size).ok())
            .flatten();
        // A wanted text or link target that was not read: the rules that read
        // it did not see it, so the listing says so.
        if wanted && data.is_none() && listing.unread_text.is_none() {
            listing.unread_text = Some(if flags & 1 != 0 {
                format!("{name} is encrypted; its text was not read.")
            } else if size > max {
                unread_size(&name, size, max)
            } else if !fits {
                text_limit()
            } else {
                format!("{name} is stored with compression method {method}, which this listing does not read, or its data is damaged; its text was not read.")
            });
        }
        if kind == Kind::File {
            kept.text.take(data.as_ref().map_or(0, |d| d.len() as u64));
        }
        let (target, content) = match kind {
            Kind::Symlink => (data.unwrap_or_default(), None),
            _ => (String::new(), data),
        };
        if !kept.name(&name, &target) {
            listing.truncated = Some(names_limit());
            break;
        }
        listing.entries.push(Entry {
            name,
            kind,
            target,
            mode,
            size,
            content,
        });
        at = name_end + extra_len + comment_len;
    }
    if (listing.entries.len() as u64) < count && listing.truncated.is_none() {
        listing.truncated = Some(format!(
            "The directory lists {count} entries but only {} could be read.",
            listing.entries.len()
        ));
    }
    Ok(listing)
}

/// One small entry's bytes, stored or deflated: `size`, the size the central
/// directory declares, and an error if the data holds more.
fn zip_data(file: &mut File, local: u64, packed: u64, method: u64, size: u64) -> Result<String> {
    let mut header = [0u8; 30];
    file.seek(SeekFrom::Start(local))?;
    file.read_exact(&mut header)?;
    if header[..4] != [b'P', b'K', 3, 4] {
        bail!("no local header");
    }
    let skip = le16(&header, 26).unwrap_or(0) + le16(&header, 28).unwrap_or(0);
    file.seek(SeekFrom::Current(skip as i64))?;
    let raw = file.by_ref().take(packed);
    let out = match method {
        0 => limits::read_to_limit(raw, size, "entry")?,
        8 => limits::read_to_limit(flate2::read::DeflateDecoder::new(raw), size, "entry")?,
        other => bail!("compression method {other}"),
    };
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn is_launcher(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".desktop")
}

/// Splits on both separators: some extractors treat `\` as one.
fn parts(name: &str) -> impl Iterator<Item = &str> {
    name.split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
}

fn absolute(name: &str) -> bool {
    let b = name.as_bytes();
    name.starts_with(['/', '\\'])
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\'))
}

/// True when walking `parts` from the archive root ever climbs above it.
fn climbs<'a>(start: Vec<&'a str>, parts: impl Iterator<Item = &'a str>) -> bool {
    let mut depth = start.len() as i64;
    for p in parts {
        depth += if p == ".." { -1 } else { 1 };
        if depth < 0 {
            return true;
        }
    }
    false
}

/// Home-relative places where an extracted file runs at login or grants access.
const STARTUP: &[&str] = &[
    ".config/autostart/",
    ".config/autostart-scripts/",
    ".config/systemd/user/",
    ".config/environment.d/",
    ".config/plasma-workspace/env/",
    ".config/fish/config.fish",
    ".config/fish/conf.d/",
    ".local/share/applications/",
    ".local/share/systemd/user/",
    ".ssh/authorized_keys",
    ".ssh/rc",
    ".ssh/config",
    ".bashrc",
    ".bash_aliases",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".xprofile",
    ".xinitrc",
    ".xsessionrc",
    ".pam_environment",
    "etc/cron.d/",
    "etc/cron.daily/",
    "etc/cron.hourly/",
    "etc/cron.weekly/",
    "etc/cron.monthly/",
    "etc/crontab",
    "etc/profile.d/",
    "etc/ld.so.preload",
    "etc/ld.so.conf.d/",
    "etc/systemd/system/",
    "etc/systemd/user/",
    "usr/lib/systemd/system/",
    "usr/lib/systemd/user/",
    "lib/systemd/system/",
    "etc/sudoers.d/",
    "etc/pam.d/",
    "etc/udev/rules.d/",
    "etc/xdg/autostart/",
    "var/spool/cron/",
];

fn startup_path(name: &str) -> Option<&'static str> {
    let path = parts(name)
        .filter(|p| *p != "..")
        .collect::<Vec<_>>()
        .join("/");
    let path = format!("/{path}");
    STARTUP.iter().copied().find(|s| {
        let s = s.trim_end_matches('/');
        let at = path.find(&format!("/{s}"));
        at.is_some_and(|at| {
            let rest = &path[at + 1 + s.len()..];
            rest.is_empty() || rest.starts_with('/')
        })
    })
}

/// `s` with its line breaks shown as `\n`, for a name written into evidence
/// that is shown line by line.
pub(crate) fn one_line(s: &str) -> String {
    s.replace('\n', "\\n")
}

/// Groups entries under one finding per rule, so a thousand bad names stay readable.
#[derive(Default)]
pub(crate) struct Group(pub(crate) Vec<String>);

impl Group {
    /// One entry per line: a newline inside a name is shown as `\n`, so the
    /// name cannot add lines of its own to the evidence.
    pub(crate) fn push(&mut self, line: String) {
        self.0.push(one_line(&line));
    }
    pub(crate) fn evidence(&self) -> String {
        let mut lines: Vec<String> = self.0.iter().take(EXAMPLES).cloned().collect();
        if self.0.len() > EXAMPLES {
            lines.push(format!("and {} more", self.0.len() - EXAMPLES));
        }
        lines.join("\n")
    }
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over `bytes`, continuing from `hash`.
fn fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Symlinks already seen, by the FNV-1a hash of their normalised name: the
/// name and where the link points.
type Links = std::collections::HashMap<u64, Vec<(String, String)>>;

/// Most links followed on one path, as the kernel allows.
const MAX_HOPS: usize = 40;
/// Bytes of path walked while following links, across one archive: each part
/// costs its length, and so does a folder name built to compare with a link.
const MAX_FOLLOWED: usize = 64 * 1024 * 1024;

/// Whether walking `start` and then `rest` from the archive root leaves it,
/// with every symlink already seen on the way followed to where it points,
/// as an extractor that writes through links reaches it. Each link alone may
/// stay inside (`d/up` to `..` is the root) while the chain leaves
/// (`d/up/up` to `..`). More than `MAX_HOPS` links on one path counts as
/// leaving. Each part extends the hash of the folder before it, so a name
/// costs its length; the folder's name is built only when its hash is a link's.
/// Every part walked, and every name built, is charged to `budget` by its
/// length; `None` when it runs out.
fn leaves(links: &Links, start: &[&str], rest: &[&str], budget: &mut usize) -> Option<bool> {
    if links.is_empty() {
        return Some(climbs(start.to_vec(), rest.iter().copied()));
    }
    let mut todo: std::collections::VecDeque<String> =
        start.iter().chain(rest).map(|p| p.to_string()).collect();
    let mut folder: Vec<String> = vec![];
    let mut hashes: Vec<u64> = vec![];
    let mut hops = 0;
    // The length of `folder` joined with slashes.
    let mut length = 0;
    while let Some(part) = todo.pop_front() {
        *budget = budget.checked_sub(part.len() + 1)?;
        if part == ".." {
            let Some(last) = folder.pop() else {
                return Some(true);
            };
            length -= last.len() + 1;
            hashes.pop();
            continue;
        }
        let hash = fnv(
            hashes.last().map_or(FNV_START, |h| fnv(*h, b"/")),
            part.as_bytes(),
        );
        length += part.len() + 1;
        folder.push(part);
        hashes.push(hash);
        let Some(seen) = links.get(&hash) else {
            continue;
        };
        *budget = budget.checked_sub(length)?;
        let name = folder.join("/");
        let Some(target) = seen.iter().find(|(n, _)| *n == name).map(|(_, t)| t) else {
            continue;
        };
        hops += 1;
        if hops > MAX_HOPS || absolute(target) {
            return Some(true);
        }
        if let Some(last) = folder.pop() {
            length -= last.len() + 1;
        }
        hashes.pop();
        // Splitting the target costs its length too, before its parts are walked.
        *budget = budget.checked_sub(target.len())?;
        for p in parts(target).collect::<Vec<_>>().into_iter().rev() {
            todo.push_front(p.to_string());
        }
    }
    Some(false)
}

pub fn assess(r: &mut Report, listing: &Listing) {
    let mut traversal = Group::default();
    let mut absolute_names = Group::default();
    let mut escapes = Group::default();
    let mut special = Group::default();
    let mut startup = Group::default();
    // Links already seen that leave the archive, by their normalised name.
    // Keyed by an FNV-1a hash that a folder name can be extended into one
    // part at a time, so checking every folder above an entry never rehashes
    // the part already seen.
    let mut escaping_links = std::collections::HashMap::<u64, Vec<String>>::new();
    // Every symlink already seen, keyed the same way, for following chains.
    let mut links = Links::new();
    let mut followed = MAX_FOLLOWED;
    let mut unfollowed = false;
    let mut expanded: u64 = 0;
    for e in &listing.entries {
        if e.kind == Kind::File {
            expanded = expanded.saturating_add(e.size);
        }
        if absolute(&e.name) {
            absolute_names.push(e.name.clone());
        } else if climbs(vec![], parts(&e.name)) {
            traversal.push(e.name.clone());
        }
        if matches!(e.kind, Kind::Symlink | Kind::Hardlink) {
            // A symlink resolves from its own folder; a hardlink names another entry.
            let mut from: Vec<&str> = parts(&e.name).collect();
            if e.kind == Kind::Symlink {
                from.pop();
            } else {
                from.clear();
            }
            let to: Vec<&str> = parts(&e.target).collect();
            // Past the budget, each link is judged from its own folder alone.
            let out = leaves(&links, &from, &to, &mut followed).unwrap_or_else(|| {
                unfollowed = true;
                climbs(from.clone(), to.iter().copied())
            });
            if absolute(&e.target) || out {
                let what = if e.kind == Kind::Symlink {
                    "links to"
                } else {
                    "is a hard link to"
                };
                escapes.push(format!("{} {what} {}", e.name, e.target));
                let name = parts(&e.name).collect::<Vec<_>>().join("/");
                escaping_links
                    .entry(fnv(FNV_START, name.as_bytes()))
                    .or_default()
                    .push(name);
            }
            if e.kind == Kind::Symlink {
                let name = parts(&e.name).collect::<Vec<_>>().join("/");
                links
                    .entry(fnv(FNV_START, name.as_bytes()))
                    .or_default()
                    .push((name, e.target.clone()));
            }
        }
        // Each folder above the entry, shortest first, looked up rather than
        // compared against every link, so a large archive stays linear, and
        // built up one part at a time, so a name with thousands of parts costs
        // its length, not its length squared.
        if !escaping_links.is_empty() {
            let names: Vec<&str> = parts(&e.name).collect();
            let mut folder = String::new();
            let mut hash = FNV_START;
            for part in names.iter().take(names.len().saturating_sub(1)) {
                if !folder.is_empty() {
                    folder.push('/');
                    hash = fnv(hash, b"/");
                }
                folder.push_str(part);
                hash = fnv(hash, part.as_bytes());
                if escaping_links
                    .get(&hash)
                    .is_some_and(|names| names.contains(&folder))
                {
                    escapes.push(format!("{} is written through {folder}", e.name));
                    break;
                }
            }
        }
        match e.kind {
            Kind::Device => special.push(format!("{} is a device file", e.name)),
            Kind::Fifo => special.push(format!("{} is a named pipe", e.name)),
            _ if e.mode & 0o4000 != 0 => special.push(format!("{} is setuid", e.name)),
            _ if e.mode & 0o2000 != 0 => special.push(format!("{} is setgid", e.name)),
            _ => {}
        }
        if e.kind != Kind::Dir {
            if let Some(place) = startup_path(&e.name) {
                startup.push(format!(
                    "{} (under {})",
                    e.name,
                    place.trim_end_matches('/')
                ));
            }
        }
        if e.kind == Kind::File && is_launcher(&e.name) {
            let location = format!("In the archive: {}", e.name);
            let file_name = parts(&e.name).last().unwrap_or(&e.name).to_string();
            // Unread (too large, encrypted, unusual compression) still counts as a launcher.
            let text = e.content.as_deref().unwrap_or(desktop::UNREAD);
            desktop::assess(r, &location, &file_name, text, e.mode & 0o111 != 0);
        }
    }
    let groups = [
        (absolute_names, "archive.absolute-path", Severity::High,
            "Entries are named with an absolute path",
            "An extractor that keeps these names writes the files there, not into the folder you chose. Current tar and unzip strip the leading slash; some tools have not. Do not extract it with an unfamiliar tool, and list it first: bsdtar -tvf FILE."),
        (traversal, "archive.path-traversal", Severity::High,
            "Entries climb out of the folder they are extracted into",
            "Names with .. can write outside the destination, for example over ~/.bashrc. Ordinary archives never need them. Do not extract it."),
        (escapes, "archive.link-escape", Severity::High,
            "Links inside point outside the archive",
            "A link that leaves the extraction folder lets later entries, or the next program that follows it, write anywhere you can. Do not extract it."),
        (special, "archive.special-entry", Severity::Review,
            "Entries are devices, pipes or setuid programs",
            "A user archive rarely needs these. Extracting as an ordinary user drops setuid bits and refuses devices; extracting as root does not."),
        (startup, "archive.startup-path", Severity::Review,
            "Entries would land in startup or login files",
            "If extracted into your home folder or /, these files run at login or change who can sign in. Check each one before extracting there."),
    ];
    for (group, rule, severity, summary, action) in groups {
        if !group.0.is_empty() {
            r.add(rule, severity, summary, group.evidence(), action);
        }
    }
    if unfollowed {
        r.coverage.skip(
            "Links through other links",
            SkipReason::LimitReached,
            format!("Links were followed through other links for the first {} of path names; later links were judged from their own folder.", limits::size(MAX_FOLLOWED as u64)),
        );
    }
    let ratio = expanded / listing.compressed.max(1);
    if ratio >= BOMB_RATIO && expanded >= BOMB_SIZE {
        r.add(
            "archive.bomb-ratio",
            Severity::Review,
            "The archive expands to far more than its size",
            format!(
                "{} becomes {} when extracted, {ratio} times larger.",
                size(listing.compressed),
                size(expanded)
            ),
            "Extracting it can fill your disk. Ordinary archives shrink by 2 to 10 times, not hundreds. Extract it only somewhere with a size limit, or not at all.",
        );
    }
    r.findings.sort_by_key(|f| std::cmp::Reverse(f.severity));
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MiB", b as f64 / (1u64 << 20) as f64),
        b if b >= 1 << 10 => format!("{:.1} KiB", b as f64 / 1024.0),
        b => format!("{b} bytes"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    fn rules(r: &Report) -> Vec<&str> {
        r.findings.iter().map(|f| f.rule.as_str()).collect()
    }

    /// A stored (uncompressed) zip, written by hand: local headers, then the
    /// central directory with Unix modes.
    fn zip_file(path: &Path, entries: &[(&str, u32, &[u8])]) {
        let mut out = vec![];
        let mut central = vec![];
        for (name, mode, data) in entries {
            let offset = out.len() as u32;
            let crc = 0u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&[20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&(mode << 16).to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn a_zip_is_listed_without_extracting() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("notice.zip");
        let launcher =
            b"[Desktop Entry]\nType=Application\nIcon=application-pdf\nExec=sh -c \"echo test\"\n";
        zip_file(
            &path,
            &[
                ("../escape.txt", 0o100644, b"x"),
                ("link", 0o120777, b"/tmp"),
                ("link/x", 0o100644, b"x"),
                ("Meeting.pdf.desktop", 0o100755, launcher),
            ],
        );
        assert_eq!(format_of(&path), Some(Format::Zip));
        let (r, _) = check(&path, &runner::cancel()).unwrap();
        assert_eq!(
            rules(&r),
            [
                "desktop.masquerade",
                "archive.path-traversal",
                "archive.link-escape"
            ]
        );
        let escape = &r.findings[2].evidence;
        assert!(escape.contains("link links to /tmp"));
        assert!(escape.contains("link/x is written through link"));
        assert!(r.findings[0].evidence.contains("marked executable"));
        // Nothing was extracted next to the archive.
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_gzipped_tar_is_listed_and_a_bomb_is_measured() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("data.tar.gz");
        let gz = flate2::write::GzEncoder::new(
            File::create(&path).unwrap(),
            flate2::Compression::best(),
        );
        let mut tar = tar::Builder::new(gz);
        let mut header = tar::Header::new_gnu();
        header.set_size(BOMB_SIZE);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "zeros.bin", std::io::repeat(0).take(BOMB_SIZE))
            .unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        header.set_mode(0o4755);
        header.set_cksum();
        tar.append_data(&mut header, "home/u/.config/autostart/x.desktop", &b"x"[..])
            .unwrap();
        let mut big = tar::Header::new_gnu();
        big.set_size(desktop::MAX_LAUNCHER + 1);
        big.set_mode(0o644);
        big.set_cksum();
        tar.append_data(
            &mut big,
            "big.desktop",
            std::io::repeat(b'#').take(desktop::MAX_LAUNCHER + 1),
        )
        .unwrap();
        tar.into_inner().unwrap().finish().unwrap().flush().unwrap();
        assert_eq!(format_of(&path), Some(Format::TarGz));
        let (r, _) = check(&path, &runner::cancel()).unwrap();
        assert_eq!(
            rules(&r),
            [
                "desktop.launcher",
                "archive.special-entry",
                "archive.startup-path",
                "archive.bomb-ratio"
            ]
        );
        // A launcher too large to read is still named; one that is not a launcher is not.
        assert!(r.findings[0]
            .evidence
            .contains("big.desktop\nName: \nRuns: (not read)"));
    }

    #[test]
    fn ordinary_archives_raise_nothing() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("project.zip");
        zip_file(
            &path,
            &[
                ("project/", 0o040755, b""),
                ("project/README.md", 0o100644, b"hello"),
                ("project/current", 0o120777, b"v1/bin"),
                ("project/v1/../v1/bin/run.sh", 0o100755, b"echo"),
            ],
        );
        let (r, _) = check(&path, &runner::cancel()).unwrap();
        assert!(r.findings.is_empty(), "{:?}", rules(&r));
        assert_eq!(r.coverage.checked, ["4 entries (zip)"]);
    }

    /// A zip whose central directory lists `count` launchers that all point at
    /// one deflate stream of `inflated` bytes, each declaring `declared` bytes.
    fn shared_stream_zip(path: &Path, count: usize, inflated: u64, declared: u32) {
        let mut deflate = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
        std::io::copy(&mut std::io::repeat(b'#').take(inflated), &mut deflate).unwrap();
        let data = deflate.finish().unwrap();
        let mut out = vec![];
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&declared.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(b"x");
        out.extend_from_slice(&data);
        let mut central = vec![];
        for i in 0..count {
            let name = format!("x{i}.desktop");
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&[20, 3, 20, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&declared.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 8]);
            central.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.extend_from_slice(&(count as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, out).unwrap();
    }

    const TEXT: Want = Want {
        entry: is_launcher,
        names: Vec::new(),
        max: crate::store::MAX_INPUT,
    };

    #[test]
    fn zip_entries_sharing_one_stream_keep_no_more_than_they_declare() {
        // P1-3: 2,000 entries declaring 0 bytes, each pointing at one stream that
        // inflates to 8 MiB, were kept as 16 GB of text.
        crate::testing::bounded(
            crate::test_name!("zip_entries_sharing_one_stream_keep_no_more_than_they_declare"),
            64 << 20,
            120,
            || {
                let d = tempfile::tempdir().unwrap();
                let path = d.path().join("photos.zip");
                shared_stream_zip(&path, 2000, crate::store::MAX_INPUT, 0);
                let l = list_with(&path, Format::Zip, &runner::cancel(), &TEXT).unwrap();
                assert_eq!(l.entries.len(), 2000);
                // An entry that inflates past what it declares is not read as text.
                assert!(l.entries.iter().all(|e| e.content.is_none()));
                let (r, _) = check_with(&path, &runner::cancel(), &TEXT).unwrap();
                assert!(rules(&r).contains(&"desktop.launcher"), "{:?}", rules(&r));
            },
        );
    }

    #[test]
    fn zip_text_is_kept_up_to_a_total_charged_with_inflated_bytes() {
        // Entries that declare their real size still stop at the kept-text total.
        crate::testing::bounded(
            crate::test_name!("zip_text_is_kept_up_to_a_total_charged_with_inflated_bytes"),
            (MAX_KEPT + (24 << 20)) as usize,
            120,
            || {
                let d = tempfile::tempdir().unwrap();
                let path = d.path().join("photos.zip");
                let size = crate::store::MAX_INPUT;
                shared_stream_zip(&path, 200, size, size as u32);
                let l = list_with(&path, Format::Zip, &runner::cancel(), &TEXT).unwrap();
                let kept: u64 = l
                    .entries
                    .iter()
                    .filter_map(|e| e.content.as_ref())
                    .map(|c| c.len() as u64)
                    .sum();
                assert!(kept > 0 && kept <= MAX_KEPT, "{kept}");
                assert!(l.truncated.is_none());
                assert!(l.unread_text.is_some());
                drop(l);
                let (r, _) = check_with(&path, &runner::cancel(), &TEXT).unwrap();
                assert!(r.is_incomplete());
            },
        );
    }

    /// A gzip tar holding `before`, then a GNU long-name header that declares
    /// `declared` bytes and is followed by `actual` bytes of name.
    pub(crate) fn long_name_tgz(path: &Path, before: &[(&str, &[u8])], declared: u64, actual: u64) {
        let mut gz = flate2::write::GzEncoder::new(
            std::io::BufWriter::new(File::create(path).unwrap()),
            flate2::Compression::fast(),
        );
        // Written block by block: tar::Builder would end the archive first.
        for (name, body) in before {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_path(name).unwrap();
            h.set_cksum();
            gz.write_all(h.as_bytes()).unwrap();
            gz.write_all(body).unwrap();
            gz.write_all(&vec![0; (512 - body.len() % 512) % 512])
                .unwrap();
        }
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..13].copy_from_slice(b"././@LongLink");
        h.set_entry_type(tar::EntryType::GNULongName);
        h.set_mode(0o644);
        h.set_size(declared);
        h.set_cksum();
        gz.write_all(h.as_bytes()).unwrap();
        let block = vec![b'a'; 1 << 20];
        let mut left = actual;
        while left > 0 {
            let n = left.min(block.len() as u64);
            gz.write_all(&block[..n as usize]).unwrap();
            left -= n;
        }
        gz.finish().unwrap().flush().unwrap();
    }

    #[test]
    fn a_tar_long_name_is_not_read_past_its_limit() {
        // A long-name entry was read whole into memory, up to the 2 GiB stream cap.
        crate::testing::bounded(
            crate::test_name!("a_tar_long_name_is_not_read_past_its_limit"),
            32 << 20,
            300,
            || {
                let d = tempfile::tempdir().unwrap();
                let path = d.path().join("photos.tar.gz");
                long_name_tgz(&path, &[("README", b"hello")], 3 << 30, 1280 << 20);
                let l = list_with(&path, Format::TarGz, &runner::cancel(), &TEXT).unwrap();
                assert_eq!(l.entries.len(), 1);
                let why = l.truncated.unwrap();
                assert!(why.contains("long name"), "{why}");
            },
        );
    }

    #[test]
    fn tar_names_stop_at_a_total() {
        // Many entries with 60 KiB names compress to almost nothing.
        crate::testing::bounded(
            crate::test_name!("tar_names_stop_at_a_total"),
            (crate::limits::MAX_NAMES + (16 << 20)) as usize,
            300,
            || {
                let d = tempfile::tempdir().unwrap();
                let path = d.path().join("names.tar.gz");
                let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
                    std::io::BufWriter::new(File::create(&path).unwrap()),
                    flate2::Compression::fast(),
                ));
                let name = "n/".repeat(30 * 1024);
                for i in 0..2000 {
                    let mut h = tar::Header::new_gnu();
                    h.set_size(0);
                    h.set_mode(0o644);
                    tar.append_data(&mut h, format!("{name}{i}"), &b""[..])
                        .unwrap();
                }
                tar.into_inner().unwrap().finish().unwrap().flush().unwrap();
                let l = list_with(&path, Format::TarGz, &runner::cancel(), &TEXT).unwrap();
                assert!(l.entries.len() < 2000);
                assert!(l.truncated.unwrap().contains("names"));
            },
        );
    }

    #[test]
    fn long_names_and_pax_paths_are_still_listed() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("long.tar");
        let long = format!("{}/x.desktop", "d".repeat(300));
        let mut tar = tar::Builder::new(File::create(&path).unwrap());
        let mut h = tar::Header::new_gnu();
        h.set_size(5);
        h.set_mode(0o644);
        tar.append_data(&mut h, &long, &b"hello"[..]).unwrap();
        let mut h = tar::Header::new_ustar();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        tar.append_link(&mut h, "link", format!("../{}", "t".repeat(200)))
            .unwrap();
        tar.into_inner().unwrap().flush().unwrap();
        let l = list_with(&path, Format::Tar, &runner::cancel(), &TEXT).unwrap();
        assert!(l.truncated.is_none(), "{:?}", l.truncated);
        assert_eq!(l.entries.len(), 2);
        assert_eq!(l.entries[0].name, long);
        assert_eq!(l.entries[0].content.as_deref(), Some("hello"));
        assert_eq!(l.entries[1].target, format!("../{}", "t".repeat(200)));
    }

    #[test]
    fn deep_names_under_an_escaping_link_take_linear_time() {
        // Every folder above each entry was joined from scratch: a name of 10,000
        // parts cost 10,000 joins of up to 20 KB, for each such entry.
        crate::testing::bounded(
            crate::test_name!("deep_names_under_an_escaping_link_take_linear_time"),
            256 << 20,
            30,
            || {
                let entry = |name: String, kind: Kind, target: &str| Entry {
                    name,
                    kind,
                    target: target.into(),
                    mode: 0o644,
                    size: 0,
                    content: None,
                };
                let mut entries = vec![entry("l".into(), Kind::Symlink, "/tmp")];
                for i in 0..100 {
                    entries.push(entry(format!("{}{i}", "a/".repeat(10_000)), Kind::File, ""));
                }
                entries.push(entry("l/x".into(), Kind::File, ""));
                let listing = Listing {
                    compressed: 1,
                    entries,
                    truncated: None,
                    unread_text: None,
                };
                let mut r = Report::new("t", "t");
                assess(&mut r, &listing);
                let f = r
                    .findings
                    .iter()
                    .find(|f| f.rule == "archive.link-escape")
                    .unwrap();
                assert!(f.evidence.contains("l/x is written through l"));
            },
        );
    }

    /// `zip_file`, with every entry stored under compression `method`.
    fn zip_file_method(path: &Path, entries: &[(&str, u32, &[u8])], method: u16) {
        zip_file(path, entries);
        let mut b = std::fs::read(path).unwrap();
        let mut i = 0;
        while i + 4 <= b.len() {
            match &b[i..i + 4] {
                b"PK\x03\x04" => b[i + 8..i + 10].copy_from_slice(&method.to_le_bytes()),
                b"PK\x01\x02" => b[i + 10..i + 12].copy_from_slice(&method.to_le_bytes()),
                _ => {}
            }
            i += 1;
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn a_wanted_entry_whose_text_is_not_read_leaves_the_listing_incomplete() {
        // A wheel's .pth compressed with bzip2 or LZMA (which pip reads), a
        // launcher over its size limit and a link whose target is compressed
        // that way were listed without their text and in silence, so the rules
        // that read them passed: "No findings from these checks".
        let want = Want {
            entry: |n| n.ends_with(".pth") || is_launcher(n),
            names: Vec::new(),
            max: 64,
        };
        let d = tempfile::tempdir().unwrap();
        for (what, entries, method) in [
            (
                "bzip2 .pth",
                vec![("evil.pth", 0o100644, b"import os".as_slice())],
                12u16,
            ),
            (
                "lzma link",
                vec![("link", 0o120777, b"/etc".as_slice())],
                14,
            ),
            (
                "large launcher",
                vec![("x.desktop", 0o100644, [b'#'; 65].as_slice())],
                0,
            ),
        ] {
            let path = d.path().join("w.zip");
            zip_file_method(&path, &entries, method);
            let (r, l) = check_with(&path, &runner::cancel(), &want).unwrap();
            assert!(l.unread_text.is_some(), "{what}");
            assert_eq!(r.status(), "Incomplete", "{what}");
        }
        // The same in a tar: a wanted entry over the size limit.
        let path = d.path().join("w.tar");
        let mut tar = tar::Builder::new(File::create(&path).unwrap());
        let mut h = tar::Header::new_gnu();
        h.set_size(65);
        h.set_mode(0o644);
        tar.append_data(&mut h, "evil.pth", &[b'#'; 65][..])
            .unwrap();
        tar.into_inner().unwrap().flush().unwrap();
        let (r, l) = check_with(&path, &runner::cancel(), &want).unwrap();
        assert!(l.unread_text.is_some());
        assert_eq!(r.status(), "Incomplete");
        // An entry nobody wants the text of is listed in full as before.
        let path = d.path().join("w.zip");
        zip_file_method(&path, &[("data.bin", 0o100644, &[0u8; 100])], 12);
        let (r, l) = check_with(&path, &runner::cancel(), &want).unwrap();
        assert!(l.unread_text.is_none());
        assert_eq!(r.status(), "No findings from these checks");
    }

    /// A one-entry stored zip whose central directory entry carries `extra`.
    fn zip_with_extra(path: &Path, name: &str, extra: &[u8]) {
        let mut out = vec![];
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(b'x');
        let at = out.len() as u32;
        let mut central = vec![];
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&[20, 3, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend_from_slice(&1u32.to_le_bytes());
        central.extend_from_slice(&1u32.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        central.extend_from_slice(&[0; 6]);
        central.extend_from_slice(&(0o100644u32 << 16).to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        central.extend_from_slice(extra);
        out.extend_from_slice(&central);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(path, out).unwrap();
    }

    /// An Info-ZIP Unicode Path extra field naming `unicode` for `name`.
    fn unicode_path(name: &str, unicode: &str, crc: Option<u32>) -> Vec<u8> {
        let mut c = flate2::Crc::new();
        c.update(name.as_bytes());
        let mut extra = 0x7075u16.to_le_bytes().to_vec();
        extra.extend_from_slice(&((5 + unicode.len()) as u16).to_le_bytes());
        extra.push(1);
        extra.extend_from_slice(&crc.unwrap_or(c.sum()).to_le_bytes());
        extra.extend_from_slice(unicode.as_bytes());
        extra
    }

    #[test]
    fn a_zip_entry_is_judged_by_the_unicode_name_extractors_use() {
        // unzip, libarchive (bsdtar, file managers) and libzip name the file
        // from the Info-ZIP Unicode Path field when its checksum of the plain
        // name matches; the listing judged the plain name only.
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("notes.zip");
        zip_with_extra(
            &path,
            "notes.txt",
            &unicode_path("notes.txt", "../../.bashrc", None),
        );
        let (r, l) = check(&path, &runner::cancel()).unwrap();
        assert_eq!(l.entries[0].name, "../../.bashrc");
        assert_eq!(
            rules(&r),
            ["archive.path-traversal", "archive.startup-path"]
        );
        // A field whose checksum does not match is ignored by extractors too.
        zip_with_extra(
            &path,
            "notes.txt",
            &unicode_path("notes.txt", "../../.bashrc", Some(7)),
        );
        let (r, l) = check(&path, &runner::cancel()).unwrap();
        assert_eq!(l.entries[0].name, "notes.txt");
        assert!(r.findings.is_empty(), "{:?}", rules(&r));
    }

    #[test]
    fn links_that_leave_only_when_followed_together_are_seen() {
        // Each link climbs one folder, which on its own stays inside; but
        // d/up is the archive root, so d/up/up leads out of it, and
        // d/up/up/x is written there.
        let entry = |name: &str, kind: Kind, target: &str| Entry {
            name: name.into(),
            kind,
            target: target.into(),
            mode: 0o777,
            size: 0,
            content: None,
        };
        let listing = |entries| Listing {
            compressed: 1,
            entries,
            truncated: None,
            unread_text: None,
        };
        let mut r = Report::new("t", "t");
        assess(
            &mut r,
            &listing(vec![
                entry("d/", Kind::Dir, ""),
                entry("d/up", Kind::Symlink, ".."),
                entry("d/up/up", Kind::Symlink, ".."),
                entry("d/up/up/x", Kind::File, ""),
            ]),
        );
        assert_eq!(rules(&r), ["archive.link-escape"]);
        let e = &r.findings[0].evidence;
        assert!(e.contains("d/up/up links to .."), "{e}");
        assert!(e.contains("d/up/up/x is written through d/up/up"), "{e}");
        // A link through a link that stays inside, and links that loop, are
        // ordinary.
        let mut r = Report::new("t", "t");
        assess(
            &mut r,
            &listing(vec![
                entry("v1/bin/tool", Kind::File, ""),
                entry("current", Kind::Symlink, "v1"),
                entry("bin", Kind::Symlink, "current/bin"),
                entry("a", Kind::Symlink, "b"),
                entry("b", Kind::Symlink, "a"),
                entry("lib/libx.so", Kind::Symlink, "libx.so.1"),
            ]),
        );
        assert!(r.findings.is_empty(), "{:?}", rules(&r));
    }

    #[test]
    fn following_links_through_long_targets_stops_at_a_total() {
        // Every link under d0 is followed through d0's 2,000-part target.
        crate::testing::bounded(
            crate::test_name!("following_links_through_long_targets_stops_at_a_total"),
            256 << 20,
            60,
            || {
                let entry = |name: String, kind: Kind, target: String| Entry {
                    name,
                    kind,
                    target,
                    mode: 0o777,
                    size: 0,
                    content: None,
                };
                let mut entries = vec![entry("d0".into(), Kind::Symlink, "p/".repeat(2000))];
                for i in 0..20_000 {
                    entries.push(entry(format!("d0/s{i}"), Kind::Symlink, "..".into()));
                }
                let listing = Listing {
                    compressed: 1,
                    entries,
                    truncated: None,
                    unread_text: None,
                };
                let mut r = Report::new("t", "t");
                assess(&mut r, &listing);
                assert!(r.findings.is_empty(), "{:?}", rules(&r));
                assert!(r.is_incomplete());
            },
        );
    }

    #[test]
    fn following_links_through_long_names_stops_at_a_total() {
        // The total counted path parts, but a part costs its length: forty
        // links with 60,000-byte names, chained, cost each link under the
        // first of them 40 parts of the total and about 5 MB of hashing and
        // copying, so 2,000 such links took gigabytes of work.
        crate::testing::bounded(
            crate::test_name!("following_links_through_long_names_stops_at_a_total"),
            256 << 20,
            20,
            || {
                let entry = |name: String, target: String| Entry {
                    name,
                    kind: Kind::Symlink,
                    target,
                    mode: 0o777,
                    size: 0,
                    content: None,
                };
                let long = |i: usize| format!("{i}{}", "x".repeat(60_000));
                let mut entries = vec![entry("d".into(), long(0))];
                for i in 0..40 {
                    entries.push(entry(long(i), long(i + 1)));
                }
                for i in 0..2_000 {
                    entries.push(entry(format!("d/s{i}"), "y".into()));
                }
                let listing = Listing {
                    compressed: 1,
                    entries,
                    truncated: None,
                    unread_text: None,
                };
                let mut r = Report::new("t", "t");
                assess(&mut r, &listing);
                assert!(r.is_incomplete());
            },
        );
    }

    #[test]
    fn a_decompressor_that_fails_leaves_the_listing_incomplete() {
        // xz, zstd and bzip2 run as separate programs whose exit status was
        // never read: a stream cut where an entry ends listed what came out
        // before the cut as the whole archive.
        if !runner::available("bwrap") || !Path::new("/usr/bin/xz").is_file() {
            eprintln!("skipped: needs bwrap and /usr/bin/xz");
            return;
        }
        // Entries without the two zero blocks that end a tar.
        let mut raw = vec![];
        for name in ["README", "notes.txt"] {
            let mut h = tar::Header::new_gnu();
            h.set_size(0);
            h.set_mode(0o644);
            h.set_path(name).unwrap();
            h.set_cksum();
            raw.extend_from_slice(h.as_bytes());
        }
        let xz = std::process::Command::new("/usr/bin/xz")
            .args(["-c", "--format=xz"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        xz.stdin.as_ref().unwrap().write_all(&raw).unwrap();
        let mut whole = xz.wait_with_output().unwrap().stdout;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a.tar.xz");
        std::fs::write(&path, &whole).unwrap();
        let l = list(&path, Format::TarXz, &runner::cancel()).unwrap();
        assert_eq!((l.entries.len(), l.truncated), (2, None));
        // Without its footer, xz writes everything and then fails.
        whole.truncate(whole.len() - 12);
        std::fs::write(&path, &whole).unwrap();
        let l = list(&path, Format::TarXz, &runner::cancel()).unwrap();
        assert!(l.truncated.is_some(), "{:?}", l.entries.len());
    }

    #[test]
    fn a_name_with_a_newline_stays_on_its_own_line() {
        // Evidence lists one entry per line and is shown with its newlines, so
        // a name holding one could add lines of its own to the report.
        let entry = |name: &str| Entry {
            name: name.into(),
            kind: Kind::File,
            target: String::new(),
            mode: 0o644,
            size: 0,
            content: Some("[Desktop Entry]\nExec=true\n".into()),
        };
        let listing = Listing {
            compressed: 1,
            entries: vec![
                entry("../x\n\nNo findings from these checks"),
                entry("a\nNext: nothing to do.desktop"),
            ],
            truncated: None,
            unread_text: None,
        };
        let mut r = Report::new("t", "t");
        assess(&mut r, &listing);
        let text = r.text();
        assert!(!text.contains("\nNo findings from these checks"), "{text}");
        assert!(!text.contains("\nNext: nothing to do"), "{text}");
        assert!(text.contains("../x\\n\\nNo findings"), "{text}");
    }

    #[test]
    fn names_are_judged_by_their_parts() {
        assert!(climbs(vec![], parts("a/../../b")));
        assert!(!climbs(vec![], parts("a/../b")));
        assert!(climbs(vec!["a"], parts("../../etc")));
        assert!(absolute("C:\\Users\\x") && absolute("/etc/x") && !absolute("etc/x"));
        assert_eq!(startup_path("dotfiles/.bashrc"), Some(".bashrc"));
        assert_eq!(startup_path("docs/bashrc-notes.txt"), None);
        assert_eq!(
            startup_path("x/.ssh/authorized_keys"),
            Some(".ssh/authorized_keys")
        );
        assert_eq!(startup_path("my.profile.txt"), None);
        // Other places that run at login or boot, as the package rules know them.
        for (name, place) in [
            (
                "home/u/.local/share/systemd/user/x.service",
                ".local/share/systemd/user/",
            ),
            ("dotfiles/.bash_aliases", ".bash_aliases"),
            ("u/.config/fish/conf.d/x.fish", ".config/fish/conf.d/"),
            ("etc/cron.weekly/x", "etc/cron.weekly/"),
            ("etc/systemd/user/x.service", "etc/systemd/user/"),
            (
                "usr/lib/systemd/system/x.service",
                "usr/lib/systemd/system/",
            ),
            ("etc/sudoers.d/x", "etc/sudoers.d/"),
            ("etc/udev/rules.d/99-x.rules", "etc/udev/rules.d/"),
        ] {
            assert_eq!(startup_path(name), Some(place), "{name}");
        }
        assert_eq!(startup_path("docs/systemd/user/x.service"), None);
    }
}
