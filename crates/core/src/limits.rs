//! Bounds every inspector applies to what it reads from a file it has not run.
//! The watches hand inspectors files nobody chose (anything that lands in
//! Downloads, any new clone), so a limit is charged with bytes actually read or
//! produced, never with a size the input declares, and reaching one is reported
//! as "Incomplete" with the reason rather than failing or passing silently.
use std::{
    io::{self, Read},
    path::Path,
};

/// Entry names and link targets one listing keeps, in bytes, across all entries.
pub const MAX_NAMES: u64 = 32 * 1024 * 1024;

/// A reader stopped at its limit. `is_limit` recognises it inside `io::Error`.
#[derive(Debug)]
pub struct LimitReached(pub String);

impl std::fmt::Display for LimitReached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LimitReached {}

fn limit_error(why: String) -> io::Error {
    io::Error::other(LimitReached(why))
}

/// Whether an I/O error is a `Capped` reader (or `read_to_limit`) stopping.
pub fn is_limit(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|inner| inner.is::<LimitReached>())
}

/// The same for an `anyhow` error chain.
pub fn is_limit_error(e: &anyhow::Error) -> bool {
    e.chain()
        .any(|c| c.is::<LimitReached>() || c.downcast_ref::<io::Error>().is_some_and(is_limit))
}

/// A reader that hands over at most `max` bytes and then fails with
/// `LimitReached`, so a decompressor or parser behind it stops as the bytes
/// are produced. Reaching exactly `max` at the end of the input is not an error.
pub struct Capped<R> {
    inner: R,
    read: u64,
    max: u64,
    what: &'static str,
}

impl<R> Capped<R> {
    /// `what` names the data in the error: "uncompressed data", "output".
    pub fn new(inner: R, max: u64, what: &'static str) -> Self {
        Self {
            inner,
            read: 0,
            max,
            what,
        }
    }
    /// Bytes handed over so far.
    pub fn read(&self) -> u64 {
        self.read
    }
    pub fn reached(&self) -> bool {
        self.read >= self.max
    }
    pub fn into_inner(self) -> R {
        self.inner
    }
    pub fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let left = self.max - self.read.min(self.max);
        if left == 0 {
            // At the limit: fine if the input ends here too.
            let mut probe = [0u8; 1];
            return match self.inner.read(&mut probe)? {
                0 => Ok(0),
                _ => Err(limit_error(format!(
                    "Stopped after {} of {}.",
                    size(self.max),
                    self.what
                ))),
            };
        }
        let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..want])?;
        self.read += n as u64;
        Ok(n)
    }
}

/// Reads everything `reader` gives, failing with `LimitReached` as soon as it
/// gives more than `max` bytes; at most `max + 1` bytes are ever held.
pub fn read_to_limit(reader: impl Read, max: u64, what: &'static str) -> io::Result<Vec<u8>> {
    let mut bytes = vec![];
    reader.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(limit_error(format!(
            "The {what} is larger than {}.",
            size(max)
        )));
    }
    Ok(bytes)
}

/// A total shared by everything one inspection reads or keeps: each charge
/// is the bytes (or items) actually taken, and a charge that does not fit is
/// refused whole, so the caller can stop and say why.
#[derive(Debug, Clone)]
pub struct Budget {
    left: u64,
    total: u64,
}

impl Budget {
    pub fn new(total: u64) -> Self {
        Self { left: total, total }
    }
    /// Takes `n` if it fits and says whether it did.
    pub fn take(&mut self, n: u64) -> bool {
        if n > self.left {
            self.left = 0;
            return false;
        }
        self.left -= n;
        true
    }
    pub fn left(&self) -> u64 {
        self.left
    }
    pub fn spent(&self) -> u64 {
        self.total - self.left
    }
    pub fn exhausted(&self) -> bool {
        self.left == 0
    }
}

/// Reads `rel`, a path the input itself names (a manifest, a build script, an
/// install file), from inside `root` and nowhere else: absolute paths and `..`
/// are refused, a folder on the way that is a link must still resolve inside
/// `root`, the file itself must be a regular file and not a link, and at most
/// `max` bytes are read (`store::read_file`).
pub fn read_inside(root: &Path, rel: &Path, max: u64) -> anyhow::Result<Vec<u8>> {
    use std::path::Component;
    let plain = rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let name = rel.file_name().filter(|_| plain);
    let Some(name) = name else {
        anyhow::bail!(
            "{} is outside the folder being checked; it was not read.",
            rel.display()
        );
    };
    let real_root = std::fs::canonicalize(root)?;
    let parent = std::fs::canonicalize(root.join(rel).parent().unwrap_or(root))?;
    if !parent.starts_with(&real_root) {
        anyhow::bail!(
            "{} leads outside the folder being checked; it was not read.",
            rel.display()
        );
    }
    crate::store::read_file(&parent.join(name), max)
}

/// "8 MiB", "64 KiB", "2 GiB": a limit as reports state it.
pub fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 && b % (1 << 30) == 0 => format!("{} GiB", b >> 30),
        b if b >= 1 << 20 && b % (1 << 20) == 0 => format!("{} MiB", b >> 20),
        b if b >= 1 << 10 && b % (1 << 10) == 0 => format!("{} KiB", b >> 10),
        b => format!("{b} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_stops_as_bytes_arrive_and_allows_exactly_the_limit() {
        let mut out = vec![];
        let e = Capped::new(&[7u8; 10][..], 4, "test data")
            .read_to_end(&mut out)
            .unwrap_err();
        assert!(is_limit(&e), "{e}");
        assert_eq!(out.len(), 4);
        let mut out = vec![];
        Capped::new(&[7u8; 4][..], 4, "test data")
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out.len(), 4);
        assert!(is_limit_error(&anyhow::Error::from(e)));
    }

    #[test]
    fn read_to_limit_holds_at_most_one_byte_over() {
        assert_eq!(read_to_limit(&b"abc"[..], 3, "x").unwrap(), b"abc");
        let e = read_to_limit(std::io::repeat(1), 1024, "manifest").unwrap_err();
        assert!(is_limit(&e));
        assert_eq!(e.to_string(), "The manifest is larger than 1 KiB.");
    }

    #[test]
    fn a_budget_refuses_a_charge_that_does_not_fit() {
        let mut b = Budget::new(10);
        assert!(b.take(6));
        assert!(!b.take(5));
        assert!(b.exhausted());
        assert_eq!(b.spent(), 10);
    }
}
