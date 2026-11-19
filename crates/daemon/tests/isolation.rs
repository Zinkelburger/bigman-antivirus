//! Inspections run in a bigmand child: a child that runs out of memory or time
//! ends as a saved "Incomplete" report, and the process that started it goes on.
use bigman_core::{
    checks::{isolated, route},
    model::SkipReason,
    runner,
    store::Store,
};
use std::path::PathBuf;

#[test]
fn a_runaway_inspection_stops_in_its_child_and_ends_incomplete() {
    isolated::isolate_with(isolated::Limits {
        program: PathBuf::from(env!("CARGO_BIN_EXE_bigmand")),
        address_space: 1024 * 1024 * 1024,
        cpu_seconds: 30,
        wall_seconds: 15,
    });
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(Some(dir.path().join("state"))).unwrap();
    let launcher = dir.path().join("Invoice.pdf.desktop");
    std::fs::write(
        &launcher,
        "[Desktop Entry]\nType=Application\nName=Invoice.pdf\nExec=sh -c \"echo fixture\"\nIcon=application-pdf\n",
    )
    .unwrap();
    let target = launcher.to_string_lossy().into_owned();

    // An ordinary file: the child's report comes back from the store.
    let r = route::inspect_any(&store, &target, &runner::cancel()).unwrap();
    assert!(r.findings.iter().any(|f| f.rule == "desktop.masquerade"));
    assert_eq!(store.report(&r.id).unwrap().id, r.id);

    // A child that allocates without end stops at its address-space limit.
    std::env::set_var("BIGMAN_TEST_INSPECT_CHILD", "allocate");
    let r = route::inspect_any(&store, &target, &runner::cancel()).unwrap();
    assert_eq!(r.status(), "Incomplete");
    let s = &r.coverage.skipped[0];
    assert_eq!(s.why, SkipReason::LimitReached);
    assert!(s.detail.contains("1 GiB of memory"), "{}", s.detail);
    assert!(r.sha256.is_some());
    assert_eq!(store.report(&r.id).unwrap().status(), "Incomplete");

    // A child that never finishes is stopped at its wall-clock limit.
    std::env::set_var("BIGMAN_TEST_INSPECT_CHILD", "hang");
    let started = std::time::Instant::now();
    let r = route::project(&store, dir.path()).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
    assert_eq!(r.status(), "Incomplete");
    assert!(
        r.coverage.skipped[0]
            .detail
            .contains("did not finish within 15 seconds"),
        "{:?}",
        r.coverage.skipped
    );

    // A download whose inspection is stopped by a limit still gets the ClamAV
    // scan an unreadable one gets, here the scanner contract fixture, and the
    // result says which limit the inspector reached.
    if std::path::Path::new("/usr/bin/python3").is_file() {
        std::env::set_var("BIGMAN_TEST_INSPECT_CHILD", "allocate");
        scanned_instead_when_stopped(&store, dir.path());
    }

    // An inspection that fails is still an error, as it is in-process.
    std::env::remove_var("BIGMAN_TEST_INSPECT_CHILD");
    let missing = dir.path().join("photos.zip");
    std::fs::write(&missing, "not a zip").unwrap();
    let e = route::inspect_any(&store, &missing.to_string_lossy(), &runner::cancel()).unwrap_err();
    assert!(format!("{e:#}").contains("zip"), "{e:#}");
}

/// The ClamAV contract fixture the CLI and daemon suites use: ClamAV's output
/// and exit conventions, finding only the test marker.
const CLAMSCAN: &str = r#"#!/usr/bin/python3
import pathlib,sys
files=pathlib.Path(sys.argv[sys.argv.index('--file-list')+1]).read_text().splitlines()
detected=False
for file in files:
 if b'BIGMAN_TEST_DETECTION' in pathlib.Path(file).read_bytes():
  print(file+': Bigman.Test.Fixture FOUND');detected=True
print('Scanned files: '+str(len(files)))
sys.exit(1 if detected else 0)
"#;

fn scanned_instead_when_stopped(store: &Store, dir: &std::path::Path) {
    use bigman_core::sources::{Ctx, Downloads, Source};
    use std::os::unix::fs::PermissionsExt;
    let tools = dir.join("tools");
    std::fs::create_dir(&tools).unwrap();
    std::fs::write(tools.join("clamscan"), CLAMSCAN).unwrap();
    std::fs::set_permissions(
        tools.join("clamscan"),
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let path_before = std::env::var_os("PATH");
    std::env::set_var("PATH", &tools);
    let downloads = dir.join("Downloads");
    std::fs::create_dir(&downloads).unwrap();
    let db = bigman_core::store::db::Db::open(&dir.join("bigman.db")).unwrap();
    let mut source = Downloads::new(downloads.clone(), runner::cancel());
    let now = bigman_core::model::now();
    let mut collect = |at: u64| {
        source
            .collect(&Ctx {
                db: &db,
                store,
                now: at,
            })
            .unwrap()
            .observations
    };
    assert!(collect(now).is_empty());
    std::fs::write(
        downloads.join("photos.zip"),
        b"PK\x05\x06 BIGMAN_TEST_DETECTION",
    )
    .unwrap();
    // Seen once, then checked once it has been still for the settle time.
    let mut seen = collect(now + 10);
    seen.extend(collect(now + 20));
    match path_before {
        Some(p) => std::env::set_var("PATH", p),
        None => std::env::remove_var("PATH"),
    }
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(
        seen[0].evidence.contains("Checked with: File scan"),
        "{}",
        seen[0].evidence
    );
    let Some(bigman_core::model::Link::Report { id }) = &seen[0].link else {
        panic!("no report: {:?}", seen[0]);
    };
    let r = store.report(id).unwrap();
    assert_eq!(r.status(), "Incomplete");
    assert!(
        r.findings.iter().any(|f| f.rule == "clamav.match"),
        "{:?}",
        r.findings
    );
    let s = r
        .coverage
        .skipped
        .iter()
        .find(|s| s.what == "Archive check")
        .unwrap_or_else(|| panic!("{:?}", r.coverage.skipped));
    assert_eq!(s.why, SkipReason::LimitReached);
    assert!(s.detail.contains("1 GiB of memory"), "{}", s.detail);
    assert!(
        s.detail
            .ends_with("The file was scanned with ClamAV instead."),
        "{}",
        s.detail
    );
}
