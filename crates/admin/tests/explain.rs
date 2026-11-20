//! The program's `--explain` against the library: for every operation the
//! program reports the steps the library works out, which is what Bigman's
//! preview renders, and a real run as an ordinary user is refused. Explaining
//! changes nothing and needs no root.
use bigman_admin::{
    explain,
    ops::{actions, Op, SERVICES},
    system::RealSystem,
    Outcome, Report,
};
use std::process::Command;

fn argv_for(name: &str) -> Vec<String> {
    let mut a = vec![name.to_string()];
    if name == "zone-close" || name == "zone-reopen" {
        a.extend(["public".into(), "1025-65535/tcp".into()]);
    } else if let Some(key) = name.strip_prefix("service-on.") {
        let s = SERVICES.iter().find(|s| s.key == key).unwrap();
        a.extend(["--enable".into(), s.units[0].into()]);
    }
    a
}

fn program(args: &[String]) -> (Report, i32) {
    let o = Command::new(env!("CARGO_BIN_EXE_bigman-admin"))
        .args(args)
        // Neither reaches the program: it clears its environment, and a
        // stand-in folder that does not exist would only make it refuse.
        .env_remove("BIGMAN_TEST_STAND_INS")
        .env("LD_LIBRARY_PATH", "/nonexistent")
        .output()
        .unwrap();
    let report = serde_json::from_slice(&o.stdout)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&o.stdout)));
    (report, o.status.code().unwrap_or(-1))
}

#[test]
fn the_program_explains_every_operation_as_the_library_does() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let sys = RealSystem {
        stand_ins: None,
        pkexec_uid: None,
    };
    for a in actions() {
        let argv = argv_for(&a.name);
        let op = Op::parse(&argv).unwrap();
        let mut explain_args = vec!["--explain".to_string()];
        explain_args.extend(argv.clone());
        let (from_program, code) = program(&explain_args);
        let from_library = explain(&op, &sys);
        assert_eq!(from_program, from_library, "{}", a.name);
        assert_eq!(from_program.action, a.id());
        assert_eq!(from_program.message, a.message);
        assert_eq!(code, from_program.exit_code());
        assert!(matches!(
            from_program.outcome,
            Outcome::Explained | Outcome::Refused
        ));
        // A real run as an ordinary user changes nothing.
        let (run, code) = program(&argv);
        assert_eq!(run.outcome, Outcome::Refused, "{}", a.name);
        assert!(run.error.unwrap().contains("as root"));
        assert_eq!((run.ran, code), (0, 1));
    }
}

/// What the Python suites ask before they start: a program that would run the
/// real pkexec must say so, and one that uses stand-ins must name the folder.
#[test]
fn the_program_says_whether_it_uses_stand_ins() {
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let ask = |stand_ins: Option<&str>| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bigman-admin"));
        c.arg("--test-stand-ins")
            .env_remove("BIGMAN_TEST_STAND_INS");
        if let Some(dir) = stand_ins {
            c.env("BIGMAN_TEST_STAND_INS", dir);
        }
        let o = c.output().unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).trim().to_string(),
        )
    };
    // Built without --release, as the tests are, it honours the folder; a
    // release build (cargo test --release) must say that it does not.
    let honoured = if cfg!(debug_assertions) {
        (Some(0), "/nonexistent/stand-ins".to_string())
    } else {
        (Some(1), String::new())
    };
    assert_eq!(ask(Some("/nonexistent/stand-ins")), honoured);
    assert_eq!(ask(None), (Some(1), String::new()));
    // With anything after it, it is not the question, and nothing answers 0.
    let o = Command::new(env!("CARGO_BIN_EXE_bigman-admin"))
        .args(["--test-stand-ins", "x"])
        .env("BIGMAN_TEST_STAND_INS", "/nonexistent/stand-ins")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn unknown_operations_and_bad_digests_are_refused_with_a_report() {
    for args in [
        vec!["sh".to_string(), "-c".into(), "id".into()],
        vec!["--explain".into(), "/usr/bin/id".into()],
        vec!["service-off.sshd".into(), "--expect=xyz".into()],
        vec![],
    ] {
        let (r, code) = program(&args);
        assert_eq!((r.outcome, code), (Outcome::Refused, 1), "{args:?}");
        assert!(r.steps.is_empty());
    }
    let o = Command::new(env!("CARGO_BIN_EXE_bigman-admin"))
        .arg("--policy")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        bigman_admin::policy::xml()
    );
}
