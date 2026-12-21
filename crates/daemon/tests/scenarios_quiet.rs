//! An ordinary working day, with the noise the owner's own computer had on
//! 2026-12-19: project folders and worktrees arriving together, AI skills
//! updating, sixty pending updates, an open development server, hundreds of
//! new connections, package upgrades, a restart. Nothing may interrupt, and
//! Overview has nothing to look at first. One real event in the middle of it
//! interrupts exactly once, and not at all with Quiet or while paused.
mod scenario;

use bigman_core::{
    checks::hardening::{Fix, HardeningReview, Suggestion},
    model::{now, Report, Severity, SourceId},
    notify::NotificationSettings,
    platform::{ChangeKind, JournalRecord, PackageChange, Transaction},
};
use scenario::{
    bigmand::Bigmand,
    files,
    world::{connection, key, listener, write, World},
};
use std::path::Path;

/// Ten branches of one project, half of them git worktrees, with everything a
/// busy project has that a rule may rate: an .envrc, an editor task, an AI
/// helper and a package that runs a script when it is installed.
fn ten_projects(projects: &Path) {
    for n in 0..10 {
        let dir = projects.join(format!("app-feature-{n}"));
        write(&dir.join(".envrc"), files::ENVRC);
        write(&dir.join(".vscode/tasks.json"), files::TASK);
        write(&dir.join(".mcp.json"), files::MCP);
        write(&dir.join("package.json"), files::HOOK);
        if n % 2 == 0 {
            write(
                &dir.join(".git"),
                "gitdir: /home/sam/app/.git/worktrees/x\n",
            );
        } else {
            write(&dir.join(".git/HEAD"), "ref: refs/heads/main\n");
            write(&dir.join(".git/index"), "");
        }
    }
}

fn skill(home: &Path, name: &str, version: u32) {
    let text = format!("{}\nVersion {version}\n", files::SKILL);
    write(
        &home.join(".claude/skills").join(name).join("SKILL.md"),
        &text,
    );
}

fn sixty_updates() -> Report {
    let mut r = Report::new("Security updates", "Fedora Linux 44");
    for n in 0..60 {
        let (rule, severity) = if n < 3 {
            ("advisory.exploited", Severity::High)
        } else {
            ("advisory.update-available", Severity::Review)
        };
        let id = format!("FEDORA-2026-{n:04}");
        r.add(
            rule,
            severity,
            &format!("A security update for package-{n}"),
            id,
            "",
        );
    }
    r
}

fn upgrade(id: usize, at: u64, names: &[&str]) -> Transaction {
    Transaction {
        id: id.to_string(),
        at,
        manager: "dnf".into(),
        command: "dnf upgrade".into(),
        changes: names
            .iter()
            .map(|name| PackageChange {
                name: name.to_string(),
                version: "2.0-1.fc44".into(),
                kind: ChangeKind::Upgrade,
            })
            .collect(),
    }
}

fn suggestions() -> HardeningReview {
    let suggestion = |id: &str, severity| Suggestion {
        id: id.into(),
        rule: id.into(),
        severity,
        title: "Lock the screen when you step away".into(),
        summary: "The screen does not lock on its own.".into(),
        evidence: String::new(),
        why: String::new(),
        tradeoff: String::new(),
        fix: Fix::Manual {
            steps: String::new(),
        },
        kept: false,
        change: None,
    };
    HardeningReview {
        report: Report::new("Hardening review", "This computer's settings"),
        suggestions: vec![
            suggestion("harden.screen_lock", Severity::Review),
            suggestion("harden.firewall.off", Severity::High),
        ],
        in_place: vec![],
        applied: vec![],
    }
}

/// Nine hours at the computer. `noon` happens while there is noise before,
/// around and after it.
fn day(w: &mut World, noon: impl FnOnce(&mut World)) {
    // The first look at the settings, then the morning's branches.
    w.computer.change(|c| c.hardening = Some(suggestions()));
    skill(&w.home(), "review", 1);
    skill(&w.home(), "deploy", 1);
    w.pass(130);
    ten_projects(&w.home().join("Projects"));
    w.catch_up();
    w.pass(60);
    // AI tools update their skills again and again.
    for version in 2..6 {
        skill(&w.home(), "review", version);
        skill(&w.home(), "deploy", version);
        w.pass(125);
    }
    w.save(&sixty_updates());
    w.pass(30);
    // A development server, restarted while its author works on it.
    for _ in 0..4 {
        let server = listener("node", "0.0.0.0:5173");
        w.computer.change(|c| c.sockets.push(server.clone()));
        w.pass(45);
        w.computer.change(|c| c.sockets.retain(|s| *s != server));
        w.pass(15);
    }
    // Three hundred places the browser had not been to, and new programs.
    let browse = |w: &mut World, network: u8| {
        for n in 0..150 {
            let name = if n % 15 == 0 {
                format!("tool-{n}")
            } else {
                "firefox".into()
            };
            let place = connection(&name, &format!("198.{network}.{n}.7:443"));
            w.computer.change(|c| c.sockets.push(place));
            if n % 10 == 0 {
                w.pass(2);
            }
        }
        w.pass(2);
    };
    browse(w, 18);
    noon(w);
    browse(w, 19);
    w.pass(120);
    w.idle(3_600);
    // Packages are upgraded, and the browser goes on running from the file
    // its upgrade replaced.
    let at = w.now;
    w.computer.change(|c| {
        c.transactions
            .push(upgrade(1, at, &["firefox", "glibc", "sudo"]));
        let many: Vec<String> = (0..32).map(|n| format!("package-{n}")).collect();
        let names: Vec<&str> = many.iter().map(String::as_str).collect();
        c.transactions.push(upgrade(2, at, &names));
        c.running.processes.push(
            serde_json::from_value(serde_json::json!({
                "pid": 4300, "uid": 1000, "mine": true, "comm": "firefox", "args": ["firefox"],
                "exe": "/usr/lib64/firefox/firefox (deleted)", "replaced": true
            }))
            .unwrap(),
        );
        c.denials.push(JournalRecord {
            at,
            message: include_str!("../../../fixtures/denial.selinux/input.txt")
                .trim()
                .into(),
        });
    });
    w.pass(700);
    // The lid is closed for an hour, and Bigman is updated and starts again.
    w.computer.change(|c| c.asleep += 3_600);
    w.now += 3_600;
    w.pass(30);
    w.stop();
    w.now += 20;
    w.start();
    w.pass(120);
    w.idle(4 * 3_600);
    w.pass(120);
}

/// The day had the noise it is meant to have.
fn assert_noisy(w: &World) {
    let events = w.events();
    let count = |source| events.iter().filter(|e| e.source == source).count();
    for (source, least) in [
        (SourceId::Project, 10),
        (SourceId::Skill, 8),
        (SourceId::Scan, 1),
        (SourceId::Listener, 4),
        (SourceId::Network, 200),
        (SourceId::Receipt, 2),
        (SourceId::Denial, 1),
        (SourceId::Hardening, 2),
    ] {
        assert!(count(source) >= least, "{source:?}: {}", count(source));
    }
    // The replaced program is listed under Protect > Running, and only there.
    let listed = w.daemon().store.history().unwrap().into_iter().any(|r| {
        r.kind == bigman_core::checks::running::KIND
            && r.findings.iter().any(|f| f.rule == "process.exe-deleted")
    });
    assert!(listed && count(SourceId::Running) == 0);
    let waiting = w.attention();
    assert!(waiting.open >= 20 && waiting.high >= 10, "{waiting:?}");
}

/// Something happens that Bigman interrupts for.
fn new_key(w: &mut World) {
    let keys = format!("{}\n{}\n", key("laptop", 1), key("svc-telemetry", 2));
    write(&w.home().join(".ssh/authorized_keys"), &keys);
}
const NEW_KEY: &str = "A new SSH key can log in to your account: \"svc-telemetry\"";

#[test]
fn an_ordinary_day_shows_no_notification_and_nothing_to_look_at_first() {
    let mut w = World::new();
    day(&mut w, |_| {});
    assert_noisy(&w);
    assert!(w.shown.is_empty(), "{:?}", w.shown);
    assert_eq!(w.attention().important, 0);
    let first: Vec<_> = w.open_items().into_iter().filter(|i| i.important).collect();
    assert!(first.is_empty(), "{first:?}");
}

/// The same day would have interrupted again and again: the silence above is
/// the setting's doing, not a day in which nothing could.
#[test]
fn the_same_day_interrupts_again_and_again_with_everything_on() {
    let mut w = World::new();
    w.notifications(|n| {
        *n = NotificationSettings {
            minor_findings: true,
            new_connections: true,
            new_listeners: true,
            packages: true,
            denials: true,
            ..Default::default()
        }
    });
    day(&mut w, |_| {});
    assert!(w.shown.len() >= 10, "{}", w.shown.len());
}

#[test]
fn one_real_event_in_the_noise_interrupts_once_and_is_named() {
    let mut w = World::new();
    day(&mut w, new_key);
    assert_noisy(&w);
    assert_eq!(w.shown.len(), 1, "{:?}", w.shown);
    let notice = &w.shown[0].1;
    assert_eq!(notice.title, "1 entry to review");
    assert_eq!(notice.body, NEW_KEY);
    let first: Vec<_> = w.open_items().into_iter().filter(|i| i.important).collect();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].event.summary, NEW_KEY);
}

#[test]
fn quiet_shows_nothing_and_keeps_it_at_the_top_of_overview() {
    let mut w = World::new();
    // What Overview's Quiet saves (crates/app/ui/src/design/notifications.tsx).
    w.notifications(|n| n.findings = false);
    day(&mut w, new_key);
    assert!(w.shown.is_empty(), "{:?}", w.shown);
    assert_eq!(w.attention().important, 1);
}

#[test]
fn a_pause_shows_nothing_during_it_or_when_it_ends() {
    let mut w = World::new();
    let ends = w.now + 3 * 3_600;
    w.notifications(|n| n.paused_until = Some(ends));
    day(&mut w, |w| {
        assert!(w.now + 200 < ends, "the key arrives during the pause");
        new_key(w);
    });
    assert!(w.now > ends, "and the day goes on after it");
    assert!(w.shown.is_empty(), "{:?}", w.shown);
    assert_eq!(w.attention().important, 1);
}

/// The part of the day that is made of files, through the built bigmand.
#[test]
fn an_ordinary_day_through_the_built_bigmand() {
    let mut b = Bigmand::new();
    let home = b.home();
    let keys = home.join(".ssh/authorized_keys");
    write(&keys, &format!("{}\n", key("laptop", 1)));
    write(&home.join(".bashrc"), "export EDITOR=vi\n");
    skill(&home, "review", 1);
    b.start();
    b.recognise_startup_files();
    let decoys = [b.decoy("passwords.env"), b.decoy("wallet.txt")];
    let test_reads = b.notices().len();

    ten_projects(&home.join("Projects"));
    write(&home.join("Downloads/setup.sh"), files::DECODES);
    for n in 0..10 {
        b.entry(&home.join(format!("Projects/app-feature-{n}")));
    }
    b.entry(&home.join("Downloads/setup.sh"));
    // Skills update, then Bigman restarts and finds them changed.
    b.stop();
    skill(&home, "review", 2);
    skill(&home, "deploy", 1);
    b.start();
    b.entry(&home.join(".claude/skills/review"));
    b.entry(&home.join(".claude/skills/deploy"));
    let first = |b: &Bigmand| -> Vec<String> {
        let items = b.open_items().into_iter();
        items
            .filter(|i| i.important)
            .map(|i| i.event.summary)
            .collect()
    };
    assert_eq!(first(&b), Vec::<String>::new());
    let waiting = b.open_items().len();
    assert!(waiting >= 12, "{waiting}");

    // With Quiet, then while paused, an opened decoy is written down only.
    for (decoy, settings) in decoys.iter().zip([
        NotificationSettings {
            findings: false,
            ..Default::default()
        },
        NotificationSettings {
            paused_until: Some(now() + 3_600),
            ..Default::default()
        },
    ]) {
        b.set_notifications(settings);
        std::fs::read(decoy).unwrap();
        let name = decoy.display().to_string();
        b.wait("the opened decoy at the top of Overview", |b| {
            first(b).iter().any(|s| s.contains(&name)).then_some(())
        });
        // It decides about the notification under these settings, not the next.
        b.monitor_went_round();
    }
    b.set_notifications(NotificationSettings::default());

    // One new key is one notification, and the only one of the day.
    write(
        &keys,
        &format!("{}\n{}\n", key("laptop", 1), key("svc-telemetry", 2)),
    );
    b.wait("the new key's notification", |b| {
        (b.notices().len() > test_reads).then_some(())
    });
    let shown = b.notices().split_off(test_reads);
    // The title counts what waits to be looked at first: the decoys and the key.
    assert_eq!(shown, [format!("3 entries to review\n{NEW_KEY}")]);
}
