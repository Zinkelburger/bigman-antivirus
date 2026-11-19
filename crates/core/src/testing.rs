//! Test support for hostile inputs: `bounded` runs a test body in a copy of the
//! test binary under an address-space and CPU limit, and fails if the body's
//! peak heap use passes a bound. A parser that still reads gigabytes then fails
//! its test quickly instead of pressing on the machine running the tests.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering},
};

/// Counts live heap bytes and their peak. Only the `bounded` child reads it.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                let grow = new_size - layout.size();
                let live = LIVE.fetch_add(grow, Ordering::Relaxed) + grow;
                PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const CHILD: &str = "BIGMAN_BOUNDED_TEST";
/// Address space the child may map: the test binary, thread stacks and
/// allocator arenas, plus the heap bound. An unbounded parser hits this and
/// aborts rather than allocating gigabytes.
const ADDRESS_SPACE: u64 = 1536 * 1024 * 1024;

/// Runs `body` in a child process limited to `ADDRESS_SPACE` and `cpu_seconds`
/// of CPU, and fails unless it finishes with a peak heap of at most `peak`
/// bytes above what was live when it started. `test` is the test's full name
/// within the crate, as `cargo test -- --exact` takes it.
pub fn bounded(test: &str, peak: usize, cpu_seconds: u64, body: impl FnOnce()) {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        let base = LIVE.load(Ordering::Relaxed);
        PEAK.store(base, Ordering::Relaxed);
        body();
        let used = PEAK.load(Ordering::Relaxed).saturating_sub(base);
        assert!(
            used <= peak,
            "peak heap {used} bytes is over the bound of {peak} bytes"
        );
        eprintln!("bounded: peak heap {used} bytes (bound {peak})");
        return;
    }
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args([test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, test);
    unsafe {
        cmd.pre_exec(move || {
            for (resource, value) in [
                (libc::RLIMIT_AS, ADDRESS_SPACE),
                (libc::RLIMIT_CPU, cpu_seconds),
            ] {
                let limit = libc::rlimit {
                    rlim_cur: value,
                    rlim_max: value,
                };
                if libc::setrlimit(resource, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let out = cmd.output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success(),
        "{test} failed in its bounded child ({}); a signal means it hit the address-space or CPU limit:\n{text}",
        out.status
    );
    assert!(
        text.contains("1 passed"),
        "{test} did not run in its bounded child:\n{text}"
    );
}

/// Processor time this process has used, user and system: what a work bound
/// is checked against, since wall time on a loaded machine says little.
pub fn cpu_time() -> std::time::Duration {
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    let t = |v: libc::timeval| {
        std::time::Duration::from_secs(v.tv_sec as u64)
            + std::time::Duration::from_micros(v.tv_usec as u64)
    };
    t(usage.ru_utime) + t(usage.ru_stime)
}

/// The name `bounded` needs for the calling test function.
#[macro_export]
macro_rules! test_name {
    ($f:literal) => {
        concat!(module_path!(), "::", $f)
            .split_once("::")
            .unwrap()
            .1
    };
}
