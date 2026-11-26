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
    path::PathBuf,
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
        inspect::inspect(
            store,
            req.url
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("Missing URL"))?,
            stop,
        )?
    } else {
        let p = PathBuf::from(
            req.file_path
                .ok_or_else(|| anyhow::anyhow!("Missing filePath"))?,
        );
        if std::fs::symlink_metadata(&p)?.file_type().is_symlink() {
            bail!("Download path must not be a symlink");
        }
        let p = std::fs::canonicalize(p)?;
        let downloads = std::fs::canonicalize(setup::downloads())?;
        if !p.starts_with(downloads) || !p.is_file() {
            bail!("Browser scans are restricted to regular files in ~/Downloads. Open other files explicitly in the desktop app.");
        }
        match req.op.as_str() {
            "" | "scan" => scan::scan(store, &p, stop)?,
            "pdf" => pdf::scan_pdf(store, &p, stop)?,
            "inspect-file" => inspect::inspect(store, &p.to_string_lossy(), stop)?,
            _ => bail!("Unsupported native operation"),
        }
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
