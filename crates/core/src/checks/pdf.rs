use crate::{
    model::{Report, Severity, SkipReason},
    runner::{self, Cancel},
    store::{digest, read_file, Store, MAX_INPUT},
};
use anyhow::{bail, Result};
use std::{io::Read, path::Path};

/// The names the triage counts, and what each one means.
const TAGS: [(&str, &str); 8] = [
    ("OpenAction", "Action on document open"),
    ("AA", "Additional actions"),
    ("JavaScript", "JavaScript content"),
    ("JS", "JavaScript entry"),
    ("Launch", "Launch action"),
    ("EmbeddedFile", "Embedded file"),
    ("URI", "External link"),
    ("Encrypt", "Encrypted content"),
];

/// Bytes inflated from object streams, across one document.
const MAX_INFLATED: u64 = 32 * 1024 * 1024;
/// Object streams read from one document.
const MAX_OBJECT_STREAMS: usize = 100_000;

/// Adds to `counts` each name in `TAGS` written in `bytes`, also when written
/// with `#xx` escapes (`/J#61vaScript`). The escapes are decoded in place.
pub(crate) fn count_tags(mut bytes: Vec<u8>, counts: &mut [usize; TAGS.len()]) {
    let hex = |b: u8| (b as char).to_digit(16);
    let (mut i, mut w) = (0, 0);
    while i < bytes.len() {
        let escaped = (bytes[i] == b'#' && i + 2 < bytes.len())
            .then(|| Some(hex(bytes[i + 1])? * 16 + hex(bytes[i + 2])?))
            .flatten();
        match escaped {
            Some(v) => {
                bytes[w] = v as u8;
                i += 3;
            }
            None => {
                bytes[w] = bytes[i];
                i += 1;
            }
        }
        w += 1;
    }
    bytes.truncate(w);
    static PATTERNS: std::sync::LazyLock<Vec<regex::bytes::Regex>> =
        std::sync::LazyLock::new(|| {
            TAGS.iter()
                .map(|(tag, _)| {
                    regex::bytes::Regex::new(&format!(r"/{tag}(?:[\s/<>()\[\]{{}}%]|$)"))
                        .expect("valid regex")
                })
                .collect()
        });
    for (pattern, count) in PATTERNS.iter().zip(counts.iter_mut()) {
        *count += pattern.find_iter(&bytes).count();
    }
}

/// What the document's object streams held: the inflated objects of each one
/// read, and why some were not read.
#[derive(Default)]
pub(crate) struct Streams {
    read: Vec<Vec<u8>>,
    unread: Option<String>,
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// The object streams (`/Type /ObjStm`, PDF 1.5) in `bytes`, inflated. Since
/// PDF 1.5 most of a document's dictionaries, its actions among them, are
/// stored in these, so they are not in the file's raw bytes. Each stream's
/// dictionary is the text between its `obj` and `stream` keywords, and its data
/// runs to `endstream`. Only FlateDecode without a predictor is decoded; a
/// stream with any other filter, or one that does not inflate (an encrypted
/// document), is named in `unread`.
pub(crate) fn object_streams(bytes: &[u8]) -> Streams {
    let mut out = Streams::default();
    let mut budget = crate::limits::Budget::new(MAX_INFLATED);
    let mut unread = 0usize;
    let mut at = 0;
    // The last `obj` keyword seen; each stretch of the file is searched for it
    // once, so the pass stays linear however many `stream` words it holds.
    let mut obj = None;
    while let Some(start) = find(bytes, b"stream", at) {
        if let Some(i) = bytes[at..start].windows(3).rposition(|w| w == b"obj") {
            obj = Some(at + i);
        }
        at = start + 6;
        // The keyword follows its dictionary's `>>`, so a name such as
        // `/stream` inside the dictionary does not end it early.
        let before = &bytes[..start];
        let dict_end = before.len()
            - before
                .iter()
                .rev()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
        if !before[..dict_end].ends_with(b">>") {
            continue;
        }
        let data = match bytes.get(at..at + 2) {
            Some([b'\r', b'\n']) => at + 2,
            Some([b'\n', _]) | Some([b'\r', _]) => at + 1,
            _ => continue,
        };
        // The dictionary: back to this object's `obj`, at most 64 KiB away. An
        // object holds one stream, so a keyword heads one stream at most and
        // each byte is copied into a dictionary once.
        let Some(obj) = obj.take().filter(|o| start - o <= 64 * 1024) else {
            continue;
        };
        let dict = String::from_utf8_lossy(&bytes[obj..start]).replace(['\r', '\n', '\t'], " ");
        let end = find(bytes, b"endstream", data).unwrap_or(bytes.len());
        at = end;
        if !dict.contains("/ObjStm") {
            continue;
        }
        if out.read.len() >= MAX_OBJECT_STREAMS {
            unread += 1;
            continue;
        }
        // One filter name, or an array of them.
        let name = |n: &str| {
            n.split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("")
                .to_string()
        };
        let filters: Vec<String> = match dict.split("/Filter").nth(1).map(str::trim_start) {
            Some(f) if f.starts_with('[') => f[1..]
                .split(']')
                .next()
                .unwrap_or("")
                .split('/')
                .skip(1)
                .map(name)
                .collect(),
            Some(f) => f.strip_prefix('/').map(name).into_iter().collect(),
            None => vec![],
        };
        let filters: Vec<&str> = filters.iter().map(String::as_str).collect();
        let raw = &bytes[data..end];
        let objects = match filters[..] {
            [] => Some(raw.to_vec()),
            ["FlateDecode" | "Fl"] if !dict.contains("/Predictor") => {
                let left = budget.left();
                let mut inflated = vec![];
                let read = crate::limits::Capped::new(
                    flate2::read::ZlibDecoder::new(raw),
                    left,
                    "inflated object streams",
                )
                .read_to_end(&mut inflated);
                // A stream cut short still gives what it holds up to the cut.
                budget.take(inflated.len() as u64);
                match read {
                    Err(e) if crate::limits::is_limit(&e) => {
                        out.unread.get_or_insert(format!(
                            "Object streams were inflated up to {} in all.",
                            crate::limits::size(MAX_INFLATED)
                        ));
                        Some(inflated)
                    }
                    Err(_) if inflated.is_empty() => None,
                    _ => Some(inflated),
                }
            }
            _ => None,
        };
        match objects {
            Some(mut o) => {
                o.shrink_to_fit();
                out.read.push(o)
            }
            None => unread += 1,
        }
    }
    if unread > 0 {
        out.unread.get_or_insert(format!(
            "{unread} object streams use a filter this triage does not decode, or do not inflate (an encrypted document does not)."
        ));
    }
    out
}

fn scan_pdf_inner(store: &Store, path: &Path, stop: &Cancel) -> Result<Report> {
    let bytes = read_file(path, 8 * MAX_INPUT)?;
    if !bytes.starts_with(b"%PDF-") {
        bail!("File does not start with a PDF header");
    }
    let mut r = Report::new("PDF triage", path.display());
    r.sha256 = Some(digest(&bytes));
    r.coverage.push("Deterministic PDF triage, not a verdict on the document. Names are counted in the raw file and in Flate-compressed object streams; encrypted content, other compressed streams and deceptive links can require further inspection. Parsing never executes document actions.".into());
    // The raw bytes, then the objects inside compressed object streams.
    let mut counts = [0usize; TAGS.len()];
    count_tags(bytes.clone(), &mut counts);
    let streams = object_streams(&bytes);
    let read = streams.read.len();
    for objects in streams.read {
        count_tags(objects, &mut counts);
    }
    if read > 0 {
        r.coverage
            .checked(format!("{read} compressed object streams"));
    }
    if let Some(why) = streams.unread {
        r.coverage.skip(
            "Some object streams",
            SkipReason::Unreadable,
            format!("{why} The objects in them were not checked."),
        );
    }
    for ((tag, description), count) in TAGS.iter().zip(counts) {
        let tag = *tag;
        if count > 0 {
            r.add("pdf.structure",if ["Launch","JavaScript","JS"].contains(&tag){Severity::Review}else{Severity::Info},description,format!("/{tag}: {count} raw/escaped-name occurrences"),"Review parser output and extracted destinations; this tag alone is not proof of malware.");
        }
    }
    let tmp = tempfile::NamedTempFile::new_in(&store.root)?;
    std::fs::write(tmp.path(), &bytes)?;
    for (tool, args) in [
        ("pdfid.py", vec![]),
        ("pdf-parser.py", vec!["--stats"]),
        ("pdfinfo", vec!["-url"]),
    ] {
        if !runner::available(tool) {
            r.errors.push(format!("{tool} unavailable"));
            continue;
        }
        let mut cmd = match runner::parser_command(tool, &args, tmp.path()) {
            Ok(c) => c,
            Err(e) => {
                r.errors.push(e.to_string());
                continue;
            }
        };
        let o = runner::run(&mut cmd, 30, stop)?;
        if !o.ok() {
            r.errors.push(format!(
                "{tool} failed, timed out or exceeded output limit: {}",
                o.stderr
            ));
        }
        r.details
            .push_str(&format!("\n{tool}\n{}\n{}", o.stdout, o.stderr));
    }
    r.coverage.push("External parsers run in an offline Bubblewrap filesystem exposing only system tools and the PDF snapshot. Missing sandbox support disables external parsing.".into());
    store.save(&r)?;
    Ok(r)
}

pub fn scan_pdf(store: &Store, path: &Path, stop: &Cancel) -> Result<Report> {
    match scan_pdf_inner(store, path, stop) {
        Ok(r) => Ok(r),
        Err(e) => {
            let mut r = Report::new("PDF triage", path.display());
            r.errors.push(e.to_string());
            store.save(&r)?;
            Ok(r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A PDF whose only objects are in one object stream, written with `filter`.
    fn object_stream_pdf(objects: &[u8], filter: &str, encode: fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
        let data = encode(objects);
        let mut pdf = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
        pdf.extend_from_slice(
            format!(
                "1 0 obj\n<< /Type /ObjStm /N 1 /First 4 {filter}/Length {} >>\nstream\n",
                data.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(&data);
        pdf.extend_from_slice(b"\nendstream\nendobj\ntrailer\n<< /Root 2 0 R >>\n%%EOF\n");
        pdf
    }

    /// `b` compressed, with enough repetition that the encoder codes it
    /// rather than storing it, so no name shows in the compressed bytes.
    fn deflate(b: &[u8]) -> Vec<u8> {
        let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
        z.write_all(b).unwrap();
        z.write_all(&[b' '; 4096]).unwrap();
        let out = z.finish().unwrap();
        assert!(!out.windows(4).any(|w| w == b"/JS "), "stored, not coded");
        out
    }

    fn triage(pdf: &[u8]) -> Report {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("s"))).unwrap();
        let path = d.path().join("invoice.pdf");
        std::fs::write(&path, pdf).unwrap();
        scan_pdf(&store, &path, &crate::runner::cancel()).unwrap()
    }

    #[test]
    fn actions_inside_compressed_object_streams_are_seen() {
        // Since PDF 1.5 most objects sit in Flate-compressed object streams,
        // where /OpenAction and /JavaScript are not visible in the raw bytes;
        // the triage read only the raw bytes.
        let objects =
            b"2 0 << /Type /Catalog /OpenAction << /S /JavaScript /JS (app.alert(1)) >> >>";
        let r = triage(&object_stream_pdf(
            objects,
            "/Filter /FlateDecode ",
            deflate,
        ));
        let found: Vec<&str> = r.findings.iter().map(|f| f.summary.as_str()).collect();
        assert!(found.contains(&"JavaScript content"), "{found:?}");
        assert!(found.contains(&"Action on document open"), "{found:?}");
        // A `/stream` name and a newline in the dictionary, ahead of its
        // /Filter, ended the dictionary there, so the data was read as raw.
        let r = triage(&object_stream_pdf(
            objects,
            "/X /stream\n/Filter /FlateDecode ",
            deflate,
        ));
        let found: Vec<&str> = r.findings.iter().map(|f| f.summary.as_str()).collect();
        assert!(found.contains(&"Action on document open"), "{found:?}");
        // An object stream in a filter the triage does not decode is named.
        let r = triage(&object_stream_pdf(objects, "/Filter /LZWDecode ", |b| {
            b.to_vec()
        }));
        assert!(
            r.coverage
                .skipped
                .iter()
                .any(|s| s.what.contains("object stream")),
            "{:?}",
            r.coverage
        );
    }

    #[test]
    fn object_streams_are_read_within_a_total_and_in_one_pass() {
        crate::testing::bounded(
            crate::test_name!("object_streams_are_read_within_a_total_and_in_one_pass"),
            (4 * MAX_INFLATED) as usize,
            120,
            || {
                // 128 MiB of zeros inflated from a tenth of a megabyte.
                let bomb = |_: &[u8]| {
                    let mut z =
                        flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
                    let block = vec![0u8; 1 << 20];
                    for _ in 0..128 {
                        z.write_all(&block).unwrap();
                    }
                    z.finish().unwrap()
                };
                let r = triage(&object_stream_pdf(b"", "/Filter /FlateDecode ", bomb));
                let why = format!("{:?}", r.coverage.skipped);
                assert!(why.contains("inflated up to 32 MiB"), "{why}");
                // Millions of `stream` words, each a search back for its object.
                let mut pdf = b"%PDF-1.7\n1 0 obj\n".to_vec();
                pdf.extend("stream\n".repeat(1 << 20).as_bytes());
                let r = triage(&pdf);
                assert!(r.findings.is_empty());
            },
        );
    }

    #[test]
    fn one_obj_keyword_heads_one_stream() {
        // Each `stream` took its dictionary from the last `obj` keyword seen,
        // even one an earlier stream had already used, so thousands of empty
        // streams behind one `obj` and 60 KiB of filler each copied those 60
        // KiB again: about 2 GB of copying for an 8 MiB file, eight times
        // that at the 64 MiB the triage reads.
        crate::testing::bounded(
            crate::test_name!("one_obj_keyword_heads_one_stream"),
            64 << 20,
            20,
            || {
                let mut pdf = b"%PDF-1.7\n".to_vec();
                while pdf.len() < 8 << 20 {
                    pdf.extend_from_slice(b"1 0 obj\n<< ");
                    pdf.extend(std::iter::repeat_n(b' ', 60 * 1024));
                    pdf.extend_from_slice(b">>\n");
                    for _ in 0..240 {
                        pdf.extend_from_slice(b"stream\nendstream\n");
                    }
                }
                let streams = object_streams(&pdf);
                assert!(streams.read.is_empty() && streams.unread.is_none());
                // A stream still finds the dictionary of its own object.
                let objects = b"2 0 << /OpenAction 3 0 R >>";
                let pdf = object_stream_pdf(objects, "", |b| b.to_vec());
                let streams = object_streams(&pdf);
                assert_eq!(streams.read.len(), 1);
            },
        );
    }
}
