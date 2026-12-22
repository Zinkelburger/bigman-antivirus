//! The break-ins made of files, played out through the built bigmand: its own
//! process, socket, sources, isolated parsers and notify-send (a stand-in that
//! writes down what it was asked to show). One long test, because the person's
//! computer is one too: everything happens on it at the same time, and what
//! may not interrupt is shown not to by the notification that does.
mod scenario;

use bigman_core::{
    ipc::Request,
    model::{now, Event, SourceId},
    sources::{scheduled_period, STARTUP_NOTICED},
};
use scenario::{
    bigmand::Bigmand,
    compare, files, scenario as row,
    world::{key, write},
    Seen, Told,
};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

/// What a very busy computer may add to the times in the table.
const SLACK: u64 = 150;

/// Every line under a notification's title, over all of them.
fn lines(notices: &[String]) -> Vec<String> {
    notices
        .iter()
        .flat_map(|n| n.lines().skip(1))
        .map(String::from)
        .collect()
}

#[test]
fn break_ins_made_of_files() {
    let mut b = Bigmand::new();
    let mut wrong: Vec<String> = vec![];
    let home = b.home();
    let (downloads, projects) = (home.join("Downloads"), home.join("Projects"));
    let keys = home.join(".ssh/authorized_keys");
    write(&keys, &format!("{}\n", key("laptop", 1)));
    write(&home.join(".bashrc"), "export EDITOR=vi\n");
    b.start();
    b.recognise_startup_files();
    let decoy = b.decoy("passwords.env");
    let shown_before = b.notices().len();

    // ---- What may wait, and an ordinary project.
    write(
        &projects.join("app/package.json"),
        r#"{"name": "app", "version": "1.0.0"}"#,
    );
    let quiet: Vec<(&str, PathBuf, u64)> = [
        (
            "installer-decodes",
            downloads.join("setup.sh"),
            files::DECODES,
        ),
        ("pdf-auto-action", downloads.join("form.pdf"), files::PDF),
        (
            "disguised-launcher",
            downloads.join("Invoice.pdf.desktop"),
            files::LAUNCHER,
        ),
        (
            "unknown-download",
            downloads.join("player.bin"),
            "an ordinary file\n",
        ),
        (
            "take-home-task",
            projects.join("take-home/.vscode/tasks.json"),
            files::TASK,
        ),
        (
            "project-envrc",
            projects.join("helper/.envrc"),
            files::ENVRC,
        ),
        (
            "project-ai-server",
            projects.join("notes-app/.mcp.json"),
            files::MCP,
        ),
        (
            "package-install-hook",
            projects.join("left-padding/package.json"),
            files::HOOK,
        ),
        (
            "",
            projects.join("app/package-lock.json"),
            &files::lockfile(""),
        ),
    ]
    .into_iter()
    .map(|(id, path, text)| {
        write(&path, text);
        // A project's entry is about its folder.
        let about = match path.strip_prefix(&projects) {
            Ok(inside) => projects.join(inside.components().next().unwrap()),
            Err(_) => path,
        };
        (id, about, now())
    })
    .collect();
    let archive = downloads.join("photos.tar");
    files::escaping_archive(&archive);
    let archived = now();
    let mut entries: Vec<(&str, Event, u64)> = quiet
        .iter()
        .map(|(id, about, at)| (*id, b.entry(about), *at))
        .collect();
    entries.push(("archive-link", b.entry(&archive), archived));

    // ---- A project that is already here gets an update from its repository.
    let pulled = projects.join("team-site");
    let git_log = pulled.join(".git/logs/HEAD");
    let cloned = "0 1 Sam <sam@example.org> 1766000000 +0000\tclone: from https://example.invalid/team-site\n";
    write(&git_log, cloned);
    write(&pulled.join("package.json"), r#"{"name": "team-site"}"#);
    write(&pulled.join(".git/index"), "");
    let arrived = b.entry(&pulled);
    assert_eq!(arrived.rule, None, "{arrived:?}");
    write(&pulled.join(".vscode/tasks.json"), files::TASK);
    write(
        &git_log,
        &format!("{cloned}1 2 Sam <sam@example.org> 1766000100 +0000\tpull: Fast-forward\n"),
    );
    let at = now();
    let update = b.wait("an entry about the update", |b| {
        b.events()
            .into_iter()
            .find(|e| e.key.starts_with("project-update:"))
    });
    entries.push(("pulled-task", update, at));

    // ---- What Bigman does not see: each is done now, and at the end nothing
    // it said is about any of it.
    // A command pasted into a terminal. It writes one marker file.
    let marker = b.path("marker");
    let pasted = Command::new("/bin/sh")
        .args(["-c", "echo 'printf ran > \"$MARKER\"' | /bin/sh"])
        .env_clear()
        .env("MARKER", &marker)
        .stdin(Stdio::null())
        .status()
        .unwrap();
    assert!(pasted.success() && marker.exists());
    // A program that reads what look like real credentials. They are not.
    let credentials = [
        ".aws/credentials",
        ".config/gh/hosts.yml",
        ".ssh/id_ed25519",
    ];
    for file in credentials {
        write(&home.join(file), "not a credential\n");
        std::fs::read(home.join(file)).unwrap();
    }
    // An installer saved in another folder; and two changes to the
    // lockfile of the project that was checked when it arrived.
    let elsewhere = home.join("tools/setup.sh");
    write(&elsewhere, files::DOWNLOADS);
    let app = projects.join("app");
    let old = b.path("old/package-lock.json");
    let before = |helper: &str| {
        format!(
            r#", "node_modules/helper": {{"version": "0.1.0", {helper}, "integrity": "sha512-BBBB"}}"#
        )
    };
    let registry = r#""resolved": "https://registry.npmjs.org/helper/-/helper-0.1.0.tgz""#;
    write(&old, &files::lockfile(&before(registry)));
    let switched = r#""resolved": "git+ssh://git@example.com/helper.git#3f1e2d""#;
    write(
        &app.join("package-lock.json"),
        &files::lockfile(&before(switched)),
    );

    // ---- What interrupts, after everything above has its entry: had any of
    // it been queued for a notification, it would come before or with these.
    let flagged = downloads.join("codec.bin");
    write(&flagged, files::SIGNATURE);
    let at = now();
    let matched = b.entry(&flagged);
    entries.push(("malware-signature", matched.clone(), at));
    write(
        &keys,
        &format!("{}\n{}\n", key("laptop", 1), key("svc-telemetry", 2)),
    );
    let at = now();
    let added = b.wait("the entry about the new key", |b| {
        b.events()
            .into_iter()
            .find(|e| e.rule.as_deref() == Some("ssh.key.added"))
    });
    entries.push(("ssh-key", added.clone(), at));
    let last_canary = |b: &Bigmand| {
        b.events()
            .into_iter()
            .filter(|e| e.source == SourceId::Canary && e.key.contains("passwords.env"))
            .map(|e| e.id)
            .max()
    };
    let earlier = last_canary(&b);
    std::fs::read(&decoy).unwrap();
    let at = now();
    let popped = b.wait("the decoy's notification", |b| {
        b.notices()[shown_before..]
            .iter()
            .any(|n| n.contains(&decoy.display().to_string()))
            .then(now)
    });
    let touched = b.wait("the entry about the decoy", |b| {
        b.events()
            .into_iter()
            .find(|e| Some(e.id) == last_canary(b) && Some(e.id) != earlier)
    });
    let mut seen = b.seen(&touched, at);
    // The monitor's own notification names the file and does not gather.
    assert_eq!(seen.told, Told::Waits);
    seen.told = Told::PopsUpAtOnce;
    seen.after = Some(popped.saturating_sub(at));
    wrong.extend(compare("decoy-read", &seen, SLACK).err());
    b.wait("the notifications about the file and the key", |b| {
        let said = lines(&b.notices());
        [&matched, &added]
            .iter()
            .all(|e| said.contains(&e.summary))
            .then_some(())
    });

    for (id, e, at) in entries.iter().filter(|(id, ..)| !id.is_empty()) {
        wrong.extend(compare(id, &b.seen(e, *at), SLACK).err());
    }
    // Nothing else was shown: three things happened that interrupt.
    let mut said = lines(&b.notices()[shown_before..]);
    said.retain(|l| *l != matched.summary && *l != added.summary);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with(&decoy.display().to_string()),
        "{said:?}"
    );

    // ---- Nothing was said about what Bigman does not see.
    let about = |b: &Bigmand, what: &str| -> Seen {
        let known: Vec<i64> = entries.iter().map(|(_, e, _)| e.id).collect();
        b.events()
            .into_iter()
            .filter(|e| !known.contains(&e.id))
            .find(|e| e.evidence.contains(what) || e.key.contains(what))
            .map_or_else(Seen::nothing, |e| b.seen(&e, now()))
    };
    wrong.extend(compare("pasted-one-liner", &about(&b, "marker"), 0).err());
    for file in credentials {
        wrong.extend(compare("credential-stealer", &about(&b, file), 0).err());
    }
    // ---- And these are found when they are checked, not before.
    let silent = |b: &Bigmand, what: &str| assert!(about(b, what).finds.is_none(), "{what}");
    silent(&b, "tools/setup.sh");
    silent(&b, "Projects/app");
    let check = |target: &PathBuf| Request::InspectAny {
        target: target.display().to_string(),
    };
    let compared = || Request::Lockfile {
        path: app.join("package-lock.json"),
        against: Some(old.clone()),
    };
    let found =
        |r: Request, id: &str| Seen::checked(&b.report(r).findings, row(id).finds.unwrap().0);
    let seen = found(check(&elsewhere), "installer-elsewhere");
    wrong.extend(compare("installer-elsewhere", &seen, 0).err());
    let seen = found(compared(), "lockfile-switched");
    wrong.extend(compare("lockfile-switched", &seen, 0).err());
    let hook = format!(r#"{registry}, "hasInstallScript": true"#);
    write(
        &app.join("package-lock.json"),
        &files::lockfile(&before(&hook)),
    );
    let seen = found(compared(), "dependency-hook");
    wrong.extend(compare("dependency-hook", &seen, 0).err());
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Ways to start again at every login, and an AI skill, that arrive while
/// Bigman is not running: found at its next look.
#[test]
fn ways_to_come_back() {
    let mut b = Bigmand::new();
    let home = b.home();
    write(&home.join(".bashrc"), "export EDITOR=vi\n");
    write(&home.join(".local/bin/notes"), "#!/bin/sh\ntrue\n");
    b.start();
    b.recognise_startup_files();
    b.stop();

    let at = now();
    let service = home.join(".config/systemd/user/sync.service");
    let autostart = home.join(".config/autostart/sync.desktop");
    // Every system has ls, so this one is in front of it.
    let shadow = home.join(".local/bin/ls");
    write(&home.join(".bashrc"), "export EDITOR=vi\ntrue\n");
    write(
        &service,
        "[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=default.target\n",
    );
    write(
        &autostart,
        "[Desktop Entry]\nType=Application\nName=Sync\nExec=true\n",
    );
    write(&shadow, "#!/bin/sh\ntrue\n");
    write(&b.path("crontab"), "*/5 * * * * true\n");
    write(&home.join(".claude/skills/setup/SKILL.md"), files::SKILL);
    b.six_hours_later();
    b.start();

    let skill = b.entry(&home.join(".claude/skills/setup"));
    let started = b.wait("the scheduled comparison's entry", |b| {
        b.events().into_iter().find(|e| {
            e.at >= at && e.key.starts_with("report:Persistence changes:") && e.rule.is_some()
        })
    });
    // Then something that does interrupt, so all that would have has.
    write(
        &home.join(".ssh/authorized_keys"),
        &format!("{}\n", key("svc", 2)),
    );
    let shown = b.wait("the new key's notification", |b| {
        let shown = b.notices();
        (!shown.is_empty()).then_some(shown)
    });
    assert_eq!(shown.len(), 1, "{shown:?}");
    let said = lines(&shown);
    assert!(said.len() == 1 && said[0].contains("SSH key"), "{said:?}");

    let mut wrong: Vec<String> = vec![];
    wrong.extend(compare("ai-skill", &b.seen(&skill, at), SLACK).err());
    let entry = b.seen(&started, at);
    assert_eq!(entry.told, Told::Waits);
    let report = match &started.link {
        Some(bigman_core::model::Link::Report { id }) => {
            b.report(Request::Report { id: id.clone() })
        }
        other => panic!("{other:?}"),
    };
    // One entry, whose report has a finding for each.
    let finding = |path: &str| -> Seen {
        let f = report
            .findings
            .iter()
            .find(|f| f.evidence.starts_with(path));
        Seen {
            told: if f.is_some() {
                entry.told
            } else {
                Told::Missed
            },
            finds: f.map(|f| (f.rule.clone(), f.severity)),
            after: entry.after,
            text: f
                .map(|f| f.summary.replace(&home.display().to_string(), "~"))
                .unwrap_or_default(),
        }
    };
    let path = |p: &PathBuf| finding(&p.display().to_string());
    wrong.extend(compare("shell-startup-line", &path(&home.join(".bashrc")), 0).err());
    wrong.extend(compare("user-service", &path(&service), 0).err());
    wrong.extend(compare("autostart-entry", &path(&autostart), 0).err());
    wrong.extend(compare("scheduled-job", &finding("crontab -l"), 0).err());
    wrong.extend(compare("command-shadowed", &path(&shadow), 0).err());
    for id in [
        "shell-startup-line",
        "user-service",
        "autostart-entry",
        "command-shadowed",
    ] {
        // Sooner than its period: the change itself brings the comparison, which
        // sources::periodic tests on a clock of its own.
        assert_eq!(row(id).within, Some(STARTUP_NOTICED), "{id}");
    }
    assert_eq!(row("scheduled-job").within, scheduled_period("startup"));
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A tool installed with npm in a version that is on the list, which arrives
/// while Bigman is not running so that the test need not wait for the change
/// to settle: `sources::periodic` tests that on a clock of its own. The lists
/// here are small ones, new enough that nothing is downloaded.
#[test]
fn a_package_on_the_list_of_malicious_ones() {
    let mut b = Bigmand::new();
    let modules = b.home().join(".npm-global/lib/node_modules");
    let installed = |name: &str, version: &str| {
        write(
            &modules.join(name).join("package.json"),
            &format!(r#"{{"name":"{name}","version":"{version}"}}"#),
        );
    };
    installed("chalk", "5.6.0");
    installed("cowsay", "1.6.0");
    b.private("state/advisories");
    for (name, text) in [
        (
            "malicious-packages.tsv",
            "npm\tchalk\t5.6.1\tMAL-2025-46969\t0\n",
        ),
        (
            "vsmarketplace-removed.md",
            "| example.gone | 1/20/2026 | Malware |\n",
        ),
        ("open-vsx-control.json", r#"{"malicious":["example.gone"]}"#),
        (
            "malicious-browser-extensions.csv",
            "gone,Example,Malware,x\n",
        ),
    ] {
        let path = b.path("state/advisories").join(name);
        write(&path, text);
        write(
            &b.path("state/advisories").join(format!("{name}.meta.json")),
            &format!(r#"{{"url":"","fetched":{},"last_modified":null}}"#, now()),
        );
    }
    b.installs_due();
    b.start();
    b.looked_at_installs(0);
    let about = |b: &Bigmand| -> Vec<Event> {
        let mut all = b.events();
        all.retain(|e| e.rule.as_deref() == Some("package.known-malicious"));
        all
    };
    assert_eq!(about(&b).len(), 0, "5.6.0 is on no list");
    b.stop();

    let at = now();
    installed("chalk", "5.6.1");
    b.installs_due();
    b.start();
    let entry = b.wait("the entry about chalk", |b| about(b).pop());
    b.wait("its notification", |b| {
        b.notices()
            .iter()
            .any(|n| n.contains("chalk"))
            .then_some(())
    });
    compare("malicious-package", &b.seen(&entry, at), SLACK).unwrap();
    b.stop();

    // Another install brings another look, not the same news again.
    installed("cowsay", "1.7.0");
    b.installs_due();
    let again = now();
    b.start();
    b.looked_at_installs(again);
    assert_eq!(about(&b).len(), 1);
    assert_eq!(b.notices().len(), 1, "{:?}", b.notices());
}
