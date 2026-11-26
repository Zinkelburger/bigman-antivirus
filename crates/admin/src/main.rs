//! bigman-admin: Bigman's administrator entry point. See the library docs.
//!
//!     bigman-admin OPERATION [VALUES...] [--expect=DIGEST]   as root, through pkexec
//!     bigman-admin --explain OPERATION [VALUES...]           as anyone; changes nothing
//!     bigman-admin --policy                                  the polkit policy file
//!     bigman-admin --list                                    operations, action IDs, messages
use bigman_admin::{
    exec::Exec,
    explain, ops, perform, policy,
    system::{self, stand_ins_from_env, RealSystem},
    valid_digest, Report,
};

fn print(report: &Report) -> ! {
    println!(
        "{}",
        serde_json::to_string(report).unwrap_or_else(|_| "{}".into())
    );
    std::process::exit(report.exit_code());
}

fn main() {
    // Read what is needed from the environment, then clear it: nothing the
    // caller set reaches a program this one runs.
    let pkexec_uid = std::env::var("PKEXEC_UID").ok();
    let stand_ins = stand_ins_from_env();
    for (key, _) in std::env::vars_os() {
        std::env::remove_var(key);
    }
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    unsafe { libc::umask(0o022) };
    let _ = std::env::set_current_dir("/");
    // Nor do its resource limits or ignored signals.
    let limits = bigman_admin::exec::reset_inherited(unsafe { libc::geteuid() } == 0);

    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<Result<_, _>>()
    {
        Ok(a) => a,
        Err(_) => print(&Report::refused(vec![], None, "Arguments must be text")),
    };
    let sys = RealSystem {
        stand_ins: stand_ins.clone(),
        pkexec_uid,
    };
    let root = unsafe { libc::geteuid() } == 0;
    match args.first().map(String::as_str) {
        Some("--policy") if args.len() == 1 => {
            print!("{}", policy::xml());
            return;
        }
        Some("--list") if args.len() == 1 => {
            for a in ops::actions() {
                println!("{}\t{}\t{}", a.name, a.id(), a.message);
            }
            return;
        }
        // Asked by the test suites before they start (see STAND_INS_PROBE).
        Some(flag)
            if args.len() == 1 && flag.strip_prefix("--") == Some(system::STAND_INS_PROBE) =>
        {
            std::process::exit(system::answer_stand_ins_probe(stand_ins.as_deref()));
        }
        Some("--explain") => {
            let rest = args[1..].to_vec();
            match ops::Op::parse(&rest) {
                Ok(op) => print(&explain(&op, &sys)),
                Err(why) => print(&Report::refused(rest, None, why)),
            }
        }
        _ => {}
    }
    let mut rest = args.clone();
    let expect = match rest.last().and_then(|a| a.strip_prefix("--expect=")) {
        Some(d) if valid_digest(d) => {
            let d = d.to_string();
            rest.pop();
            Some(d)
        }
        Some(_) => print(&Report::refused(
            args,
            None,
            "--expect takes the 16 hex digits --explain reported",
        )),
        None => None,
    };
    let op = match ops::Op::parse(&rest) {
        Ok(op) => op,
        Err(why) => print(&Report::refused(rest, None, why)),
    };
    // Tests run a debug build as themselves with stand-in programs; anything
    // else changes the system only as root.
    let exec = match (root, &stand_ins) {
        (true, _) => match limits {
            Ok(()) => Exec::as_root(),
            Err(why) => print(&Report::refused(rest, Some(&op), why)),
        },
        (false, Some(_)) => Exec {
            check: |_| Ok(()),
            chown_root: false,
        },
        (false, None) => print(&Report::refused(
            rest,
            Some(&op),
            "bigman-admin changes the system as root; Bigman runs it through pkexec. Use --explain to see what it would do.",
        )),
    };
    print(&perform(&op, &sys, expect.as_deref(), &exec));
}
