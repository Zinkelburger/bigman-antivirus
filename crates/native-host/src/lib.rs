//! Browser native messaging uses bounded stdio frames. Results are persisted once;
//! the desktop reads the same history, so no listening socket or duplicate scan is needed.
use anyhow::{bail, Result};
use bigman_core::{
    checks::{gitremote, inspect, pdf, scan, setup},
    model::Report,
    runner::Cancel,
    store::Store,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX_MESSAGE: usize = 64 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub op: String,
    #[serde(rename = "filePath")]
    pub file_path: Option<String>,
    pub url: Option<String>,
}
#[derive(Serialize)]
pub struct Response {
    pub status: String,
    pub reason: String,
    pub report: Option<Report>,
}
pub fn read_frame(input: &mut impl Read) -> Result<Request> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let n = u32::from_ne_bytes(length) as usize;
    if n == 0 || n > MAX_MESSAGE {
        bail!("Invalid native message size");
    }
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
pub fn handle(store: &Store, req: Request, stop: &Cancel) -> Result<Response> {
    if req.op == "health" {
        return Ok(Response {
            status: "AVAILABLE".into(),
            reason:
                "Native host reachable. Scanner availability and coverage are reported per job."
                    .into(),
            report: None,
        });
    }
    let report = if req.op == "repo-check" {
        // Only a repository page on a known code host; anything else stays in the app.
        let url = req
            .url
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Missing URL"))?;
        if gitremote::repo_url(url).is_none() {
            bail!("Only a GitHub, GitLab, Codeberg or Bitbucket repository address can be checked from the browser");
        }
        gitremote::check(store, url, stop)?
    } else if req.op == "inspect-url" {
        let url = url::Url::parse(
            req.url
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("Missing URL"))?,
        )?;
        if url.scheme() != "https" {
            bail!("Native installer previews require HTTPS URLs; select local scripts in the desktop app");
        }
        // The address as parsed, not the text sent: the parser accepts "HTTPS://" and
        // leading spaces, which the inspector would read as a local file path.
        inspect::inspect(store, url.as_str(), stop)?
    } else if ["", "scan", "pdf", "inspect-file"].contains(&req.op.as_str()) {
        let p = download_path(
            &req.file_path
                .ok_or_else(|| anyhow::anyhow!("Missing filePath"))?,
            &setup::downloads(),
            &bigman_core::store::home(),
        )?;
        match req.op.as_str() {
            "" | "scan" => scan::scan(store, &p, stop)?,
            "pdf" => pdf::scan_pdf(store, &p, stop)?,
            _ => inspect::inspect(store, &p.to_string_lossy(), stop)?,
        }
    } else {
        bail!("Unsupported native operation");
    };
    Ok(Response {
        status: status_of(&report).into(),
        reason: report.status().into(),
        report: Some(report),
    })
}
/// The extension's word for a report's result: the same three results as
/// `Report::status`, which the reason gives in words.
fn status_of(report: &Report) -> &'static str {
    if report.is_incomplete() {
        "INCOMPLETE"
    } else if report.status() == "Findings to review" {
        "FINDINGS"
    } else {
        "NO_FINDINGS"
    }
}
/// The file a browser download handoff names, if it is a regular file in the
/// downloads folder. A browser extension can send any path, so every other
/// answer is the same refusal: it does not tell which files exist elsewhere.
fn download_path(requested: &str, downloads: &Path, home: &Path) -> Result<PathBuf> {
    let downloads = std::fs::canonicalize(downloads).map_err(|e| {
        anyhow::anyhow!(
            "Your downloads folder {} cannot be read: {e}",
            downloads.display()
        )
    })?;
    // A downloads folder that is the home folder, or one above it, would let a
    // handoff read any file there (XDG_DOWNLOAD_DIR="$HOME/Downloads/..", a link to $HOME).
    if std::fs::canonicalize(home).is_ok_and(|home| home.starts_with(&downloads)) {
        bail!("Your downloads folder is {}, which is your home folder or above it, so Bigman does not take files from the browser. Set XDG_DOWNLOAD_DIR in ~/.config/user-dirs.dirs to a folder of its own.", downloads.display());
    }
    let refused = || {
        anyhow::anyhow!("Browser scans are restricted to regular files in your downloads folder ({}). Open other files explicitly in the desktop app.", downloads.display())
    };
    let p = PathBuf::from(requested);
    // The file itself must not be a link; links in the folders above it resolve below.
    if std::fs::symlink_metadata(&p).map_or(true, |m| m.file_type().is_symlink()) {
        return Err(refused());
    }
    let p = std::fs::canonicalize(p).map_err(|_| refused())?;
    if !p.starts_with(&downloads) || !p.is_file() {
        return Err(refused());
    }
    Ok(p)
}
pub fn host(store: &Store, stop: &Cancel) -> Result<()> {
    let response = match read_frame(&mut std::io::stdin()).and_then(|r| handle(store, r, stop)) {
        Ok(r) => r,
        Err(e) => Response {
            status: "INCOMPLETE".into(),
            reason: e.to_string(),
            report: None,
        },
    };
    let mut bytes = serde_json::to_vec(&response)?;
    if bytes.len() > 900 * 1024 {
        bytes = serde_json::to_vec(&Response {
            status: response.status,
            reason: format!(
                "{}. Full report is available in desktop history.",
                response.reason
            ),
            report: None,
        })?;
    }
    let mut out = std::io::stdout().lock();
    out.write_all(&(bytes.len() as u32).to_ne_bytes())?;
    out.write_all(&bytes)?;
    out.flush()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_native_frames_rejected() {
        let mut b = (MAX_MESSAGE as u32 + 1).to_ne_bytes().as_slice().to_owned();
        assert!(read_frame(&mut b.as_slice()).is_err());
        b = 10u32.to_ne_bytes().to_vec();
        assert!(read_frame(&mut b.as_slice()).is_err());
    }
    #[test]
    fn repository_checks_take_only_repository_addresses() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        for url in [
            "https://example.org/install.sh",
            "http://github.com/owner/repo",
            "https://github.com/owner/repo/tree/main",
            "file:///home/user/project",
        ] {
            let req = Request {
                op: "repo-check".into(),
                file_path: None,
                url: Some(url.into()),
            };
            let e = handle(&store, req, &bigman_core::runner::cancel())
                .err()
                .unwrap();
            assert!(e.to_string().contains("repository address"), "{url}: {e}");
        }
    }
    fn request(op: &str, file_path: Option<&str>, url: Option<&str>) -> Request {
        Request {
            op: op.into(),
            file_path: file_path.map(Into::into),
            url: url.map(Into::into),
        }
    }
    #[test]
    fn installer_previews_inspect_the_address_that_was_checked() {
        // The URL parser accepts an upper-case scheme and leading spaces; the
        // inspector must get the address it checked, never the raw text, which
        // it would read as a local file path.
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        for url in [
            "HTTPS://user:pw@example.invalid/install.sh",
            "  https://user:pw@example.invalid/install.sh",
            "ht\ttps://user:pw@example.invalid/install.sh",
        ] {
            let r = handle(
                &store,
                request("inspect-url", None, Some(url)),
                &bigman_core::runner::cancel(),
            )
            .unwrap()
            .report
            .unwrap();
            assert!(
                r.subject.starts_with("https://user:"),
                "{url:?}: {}",
                r.subject
            );
            assert!(
                !r.errors.iter().any(|e| e.contains("Cannot open")),
                "{url:?}: {:?}",
                r.errors
            );
        }
    }
    #[test]
    fn a_download_handoff_reads_only_regular_files_in_the_downloads_folder() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        let downloads = home.join("Downloads");
        std::fs::create_dir_all(downloads.join("sub")).unwrap();
        std::fs::write(downloads.join("sub/tool.sh"), "echo hi\n").unwrap();
        std::fs::write(home.join(".secret"), "key").unwrap();
        std::os::unix::fs::symlink(home.join(".secret"), downloads.join("link")).unwrap();
        std::os::unix::fs::symlink(&home, downloads.join("up")).unwrap();
        let ok = download_path(
            downloads.join("sub/tool.sh").to_str().unwrap(),
            &downloads,
            &home,
        )
        .unwrap();
        assert_eq!(
            ok,
            std::fs::canonicalize(downloads.join("sub/tool.sh")).unwrap()
        );
        // Every refusal reads the same, so the answer does not tell which files exist elsewhere.
        let refusals: Vec<String> = [
            home.join(".secret"),
            home.join("missing"),
            downloads.join("link"),
            downloads.join("up/.secret"),
            downloads.join("sub"),
            downloads.join("../.secret"),
            PathBuf::from("/etc/hostname"),
            PathBuf::from("/nonexistent-bigman-test/file"),
        ]
        .iter()
        .map(|p| {
            download_path(p.to_str().unwrap(), &downloads, &home)
                .unwrap_err()
                .to_string()
        })
        .collect();
        assert!(refusals.iter().all(|r| r == &refusals[0]), "{refusals:#?}");
        assert!(refusals[0].contains("Downloads"), "{}", refusals[0]);
    }
    #[test]
    fn a_downloads_folder_that_is_the_home_folder_or_above_it_is_refused() {
        // XDG_DOWNLOAD_DIR="$HOME/Downloads/..", a Downloads link to $HOME, or "/":
        // the handoff would read any file under it.
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        std::fs::create_dir_all(home.join("Downloads")).unwrap();
        std::fs::write(home.join(".secret"), "key").unwrap();
        for downloads in [
            home.join("Downloads/.."),
            d.path().to_path_buf(),
            PathBuf::from("/"),
        ] {
            let e = download_path(home.join(".secret").to_str().unwrap(), &downloads, &home)
                .unwrap_err();
            assert!(
                e.to_string().contains("home folder"),
                "{}: {e}",
                downloads.display()
            );
        }
    }
    #[test]
    fn an_unknown_operation_is_refused_before_any_file_is_looked_at() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let e = handle(
            &store,
            request("delete", Some("/nonexistent-bigman-test/file"), None),
            &bigman_core::runner::cancel(),
        )
        .err()
        .unwrap();
        assert_eq!(e.to_string(), "Unsupported native operation");
    }
    #[test]
    fn status_says_what_the_report_says() {
        use bigman_core::model::{Severity, SkipReason};
        let mut r = Report::new("Inspection", "fixture");
        assert_eq!(
            (status_of(&r), r.status()),
            ("NO_FINDINGS", "No findings from these checks")
        );
        // An Info note is not something to review, as for the CLI's exit code.
        r.add("tool.missing", Severity::Info, "A note", "", "");
        assert_eq!(
            (status_of(&r), r.status()),
            ("NO_FINDINGS", "No findings from these checks")
        );
        r.add("shell.privilege", Severity::Review, "A finding", "", "");
        assert_eq!(
            (status_of(&r), r.status()),
            ("FINDINGS", "Findings to review")
        );
        // Skipped coverage makes the result incomplete, with or without errors.
        r.coverage
            .skip("ShellCheck", SkipReason::ToolMissing, "not installed");
        assert_eq!((status_of(&r), r.status()), ("INCOMPLETE", "Incomplete"));
    }
    #[test]
    fn unknown_fields_rejected() {
        let b = br#"{"op":"health","command":"arbitrary"}"#;
        let mut frame = (b.len() as u32).to_ne_bytes().to_vec();
        frame.extend(b);
        assert!(read_frame(&mut frame.as_slice()).is_err());
    }
}
