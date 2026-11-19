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

    // An inspection that fails is still an error, as it is in-process.
    std::env::remove_var("BIGMAN_TEST_INSPECT_CHILD");
    let missing = dir.path().join("photos.zip");
    std::fs::write(&missing, "not a zip").unwrap();
    let e = route::inspect_any(&store, &missing.to_string_lossy(), &runner::cancel()).unwrap_err();
    assert!(format!("{e:#}").contains("zip"), "{e:#}");
}
