//! The administrator's policy in a real daemon: locked settings refused over
//! the request path with the rest of the request, unlocked ones applied, the
//! user's own choice kept and given back when the policy goes, every error case
//! shown in the status and the heartbeat, and the records a policy change
//! writes. The policy file lives in a scratch folder under $XDG_RUNTIME_DIR (or
//! $HOME), trusted as this account instead of root.
use bigman_core::{
    actions::Action,
    export::{record::Kind, By, EvidenceMode, ExportSettings, Record},
    ipc::{Request, Response},
    model::now,
    notify::NotificationSettings,
    policy::{Account, PolicyError, Source, Trust},
    runner,
    sources::Preferences,
    store::Store,
};
use bigman_daemon::Daemon;
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

struct Scratch {
    _dir: tempfile::TempDir,
    root: PathBuf,
    file: PathBuf,
}

/// A folder whose ancestors all belong to root or to us and are closed to
/// others, as the ownership test needs.
fn scratch() -> Scratch {
    let base = ["XDG_RUNTIME_DIR", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|p| p.is_dir())
        .expect("XDG_RUNTIME_DIR or HOME");
    let dir = tempfile::tempdir_in(base).unwrap();
    let root = dir.path().to_path_buf();
    let etc = root.join("etc");
    std::fs::create_dir(&etc).unwrap();
    for p in [&root, &etc] {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Scratch {
        file: etc.join("policy.toml"),
        root,
        _dir: dir,
    }
}

fn source(s: &Scratch, admin: bool) -> Source {
    Source {
        path: s.file.clone(),
        trust: Trust::root_or(unsafe { libc::geteuid() }),
        account: Account {
            user: "alice".into(),
            home: s.root.join("home"),
        },
        admin,
    }
}

fn daemon(s: &Scratch, admin: bool) -> Daemon {
    Daemon::with_policy(
        Store::open(Some(s.root.join("state"))).unwrap(),
        source(s, admin),
    )
    .unwrap()
}

fn write(path: &Path, text: &str, mode: u32) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn ask(daemon: &Daemon, request: Request) -> Result<Response, String> {
    match daemon.handle(request, &runner::cancel()) {
        Response::Error(e) => Err(e.message),
        r => Ok(r),
    }
}

fn prefs(daemon: &Daemon) -> Preferences {
    match ask(daemon, Request::Preferences).unwrap() {
        Response::Preferences(p) => p,
        other => panic!("{other:?}"),
    }
}

fn notifications(daemon: &Daemon) -> NotificationSettings {
    match ask(daemon, Request::Notifications).unwrap() {
        Response::Notifications(n) => n,
        other => panic!("{other:?}"),
    }
}

fn export(daemon: &Daemon) -> ExportSettings {
    match ask(daemon, Request::Export).unwrap() {
        Response::Export(s) => s.settings,
        other => panic!("{other:?}"),
    }
}

fn apply_export(daemon: &Daemon, settings: ExportSettings) -> Result<Response, String> {
    let action = Action::Export { settings };
    ask(
        daemon,
        Request::Preview {
            action: action.clone(),
        },
    )?;
    ask(
        daemon,
        Request::Apply {
            action,
            fingerprint: None,
        },
    )
}

fn pass(daemon: &Daemon) {
    daemon.exporter.pass(
        &daemon.timeline,
        daemon.started,
        Instant::now() + Duration::from_secs(5),
        false,
    );
}

fn records(path: &Path) -> Vec<Record> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| Record::from_line(l).unwrap())
        .collect()
}

fn heartbeat(daemon: &Daemon) -> serde_json::Value {
    let r = daemon.exporter.heartbeat(
        &daemon.timeline,
        &ExportSettings::load(&daemon.timeline.db),
        now(),
        daemon.started,
    );
    serde_json::from_str::<serde_json::Value>(&r.to_line()).unwrap()["bigman"].clone()
}

#[test]
fn locked_settings_are_refused_whole_unlocked_ones_apply_and_the_users_choice_returns() {
    let s = scratch();
    let d = daemon(&s, true);
    let events = s.root.join("home/.local/state/bigman/export/events.jsonl");
    // The user's own choices before any policy.
    let mine = Preferences {
        watch_downloads: false,
        ..Preferences::default()
    };
    assert!(matches!(
        ask(&d, Request::SetPreferences { preferences: mine }),
        Ok(Response::Preferences(_))
    ));
    write(
        &s.file,
        "[checks]\nwatch_downloads = true\n[notifications]\nfindings = true\n[export]\nfile = \"%h/.local/state/bigman/export/events.jsonl\"\nevidence = \"none\"\n[contact]\nname = \"IT Security\"\n",
        0o644,
    );
    d.refresh_policy();
    let status = d.policy_status();
    assert!(status.managed && status.error.is_none(), "{status:?}");
    assert_eq!(status.contact.name.as_deref(), Some("IT Security"));
    // Every reader sees the policy over the stored choice.
    assert!(prefs(&d).watch_downloads);
    assert_eq!(export(&d).file.as_deref(), Some(events.as_path()));
    assert_eq!(export(&d).evidence, EvidenceMode::None);
    // The policy turned the file sink on: its first records say why.
    pass(&d);
    let written = records(&events);
    let policy = written
        .iter()
        .find(|r| r.kind == Kind::PolicyChanged)
        .expect("policy_changed");
    assert_eq!(policy.managed, Some(true));
    assert_eq!(
        policy.locked.as_deref().unwrap(),
        [
            "checks.watch_downloads",
            "export.evidence",
            "export.file",
            "notifications.findings"
        ]
    );
    let by_policy: Vec<(&str, Option<By>)> = written
        .iter()
        .filter(|r| r.kind == Kind::SettingsChanged)
        .map(|r| (r.setting.as_deref().unwrap(), r.by))
        .collect();
    assert_eq!(
        by_policy,
        [
            ("checks.watch_downloads", Some(By::Policy)),
            ("export.evidence", Some(By::Policy)),
            ("export.file", Some(By::Policy)),
        ],
        "findings was already on, so it did not change"
    );

    // A request that changes a locked setting is refused whole.
    let both = Preferences {
        watch_downloads: false,
        check_updates: false,
        ..prefs(&d)
    };
    let e = ask(&d, Request::SetPreferences { preferences: both }).unwrap_err();
    assert!(
        e.starts_with("“Check new downloads” is set by your organization and cannot be changed here (checks.watch_downloads in "),
        "{e}"
    );
    assert!(prefs(&d).check_updates, "nothing in the request applied");
    // One that leaves locked settings as they are applies.
    let unlocked = Preferences {
        check_updates: false,
        ..prefs(&d)
    };
    match ask(
        &d,
        Request::SetPreferences {
            preferences: unlocked,
        },
    )
    .unwrap()
    {
        Response::Preferences(p) => assert!(p.watch_downloads && !p.check_updates),
        other => panic!("{other:?}"),
    }
    assert!(
        !Preferences::stored(&d.timeline.db).watch_downloads,
        "your own choice is kept under the lock"
    );

    // Notifications: the same rule.
    let quiet = NotificationSettings {
        findings: false,
        ..notifications(&d)
    };
    assert!(ask(&d, Request::SetNotifications { settings: quiet })
        .unwrap_err()
        .contains("“Notifications for findings to look at first” is set by your organization"));
    let more = NotificationSettings {
        new_connections: true,
        ..notifications(&d)
    };
    assert!(ask(&d, Request::SetNotifications { settings: more }).is_ok());
    assert!(notifications(&d).new_connections);

    // Export: the preview is refused too, and an unlocked field applies.
    let full = ExportSettings {
        evidence: EvidenceMode::Full,
        ..export(&d)
    };
    assert!(apply_export(&d, full)
        .unwrap_err()
        .contains("“Whether records include evidence” is set by your organization"));
    let fewer = ExportSettings {
        min_severity: bigman_core::model::Severity::Review,
        ..export(&d)
    };
    assert!(apply_export(&d, fewer).is_ok());
    assert_eq!(
        export(&d).min_severity,
        bigman_core::model::Severity::Review
    );
    assert_eq!(ExportSettings::stored(&d.timeline.db).file, None);

    // The policy goes: your choices come back, and the file sink, which only
    // the policy had turned on, is told before it closes.
    std::fs::remove_file(&s.file).unwrap();
    d.refresh_policy();
    let status = d.policy_status();
    assert!(!status.managed && status.locks.is_empty() && status.error.is_none());
    assert!(!prefs(&d).watch_downloads && !prefs(&d).check_updates);
    assert_eq!(export(&d).file, None);
    assert_eq!(
        export(&d).min_severity,
        bigman_core::model::Severity::Review
    );
    let last = records(&events);
    let gone = last
        .iter()
        .rev()
        .find(|r| r.kind == Kind::PolicyChanged)
        .unwrap();
    assert_eq!((gone.managed, gone.lowered), (Some(false), Some(true)));
    assert!(gone.to.is_none() && gone.from.is_some());
    assert!(last
        .iter()
        .any(|r| r.setting.as_deref() == Some("checks.watch_downloads")
            && r.by == Some(By::Policy)
            && r.lowered == Some(true)));
}

#[test]
fn a_managed_heartbeat_carries_the_policy_hash_and_a_tried_file_never_counts_as_managed() {
    let s = scratch();
    let text = "[checks]\nwatch_projects = true\n";
    write(&s.file, text, 0o644);
    let d = daemon(&s, true);
    d.refresh_policy();
    let b = heartbeat(&d);
    assert_eq!(b["managed"], true);
    assert_eq!(
        b["policy_sha256"],
        bigman_core::store::digest(text.as_bytes())
    );
    assert!(b.get("policy_path").is_none() || b["policy_path"] == s.file.display().to_string());
    drop(d);

    // The same file named with --policy-path: enforced, named, not managed.
    let other = Scratch {
        _dir: tempfile::tempdir().unwrap(),
        root: s.root.join("other"),
        file: s.file.clone(),
    };
    std::fs::create_dir(&other.root).unwrap();
    let d = daemon(&other, false);
    d.refresh_policy();
    assert!(d.policy_status().in_force && !d.policy_status().managed);
    let b = heartbeat(&d);
    assert_eq!(b["managed"], false);
    assert!(b.get("policy_sha256").is_none());
    assert_eq!(b["policy_path"], s.file.display().to_string());
    assert!(prefs(&d).watch_projects);
}

#[test]
fn each_error_case_is_shown_in_status_and_heartbeat_and_locks_nothing() {
    let s = scratch();
    let d = daemon(&s, true);
    let lock = "[checks]\nwatch_downloads = false\n";
    type Case<'a> = (&'a str, Box<dyn Fn() + 'a>, Option<PolicyError>);
    let cases: Vec<Case> = vec![
        (
            "group-writable",
            Box::new(|| write(&s.file, lock, 0o664)),
            Some(PolicyError::Untrusted),
        ),
        (
            "unparsable",
            Box::new(|| write(&s.file, "[checks\n", 0o644)),
            Some(PolicyError::Invalid),
        ),
        (
            "symlink",
            Box::new(|| {
                let real = s.root.join("real.toml");
                write(&real, lock, 0o644);
                std::fs::remove_file(&s.file).unwrap();
                std::os::unix::fs::symlink(&real, &s.file).unwrap();
            }),
            Some(PolicyError::Symlink),
        ),
        (
            "unreadable",
            Box::new(|| {
                std::fs::remove_file(&s.file).unwrap();
                write(&s.file, lock, 0o000);
            }),
            Some(PolicyError::Unreadable),
        ),
    ];
    for (name, make, error) in cases {
        if name == "unreadable" && unsafe { libc::geteuid() } == 0 {
            continue;
        }
        make();
        d.refresh_policy();
        let status = d.policy_status();
        assert_eq!(status.error, error, "{name}: {status:?}");
        assert!(
            status.detail.is_some() && !status.managed && status.locks.is_empty(),
            "{name}"
        );
        assert!(prefs(&d).watch_downloads, "{name}: nothing locked");
        let b = heartbeat(&d);
        assert_eq!(b["managed"], false, "{name}");
        assert_eq!(b["policy_error"], error.unwrap().as_str(), "{name}");
    }
    // Unknown keys and a wrong type: the rest applies, the heartbeat lists them.
    std::fs::remove_file(&s.file).unwrap();
    write(
        &s.file,
        "[checks]\nwatch_downloads = false\nwatch_all = true\ncheck_updates = \"no\"\n[colour]\nx = 1\n",
        0o644,
    );
    d.refresh_policy();
    let status = d.policy_status();
    assert!(status.managed && status.error.is_none());
    assert_eq!(status.unknown, ["checks.watch_all", "colour"]);
    assert_eq!(status.invalid[0].key, "checks.check_updates");
    assert!(!prefs(&d).watch_downloads && prefs(&d).check_updates);
    let b = heartbeat(&d);
    assert_eq!(
        b["policy_unknown"],
        serde_json::json!(["checks.watch_all", "colour"])
    );
    assert_eq!(
        b["policy_invalid"],
        serde_json::json!(["checks.check_updates"])
    );
    // Disappearing: no policy, no error.
    std::fs::remove_file(&s.file).unwrap();
    d.refresh_policy();
    let status = d.policy_status();
    assert!(!status.managed && status.error.is_none() && status.locks.is_empty());
    assert!(prefs(&d).watch_downloads);
}

#[test]
fn a_policy_that_arrived_while_bigmand_was_stopped_is_recorded_at_the_next_start() {
    let s = scratch();
    let events = s.root.join("export/events.jsonl");
    {
        let d = daemon(&s, true);
        d.refresh_policy();
        assert!(apply_export(
            &d,
            ExportSettings {
                file: Some(events.clone()),
                ..ExportSettings::default()
            }
        )
        .is_ok());
        pass(&d);
    }
    write(&s.file, "[checks]\ncheck_updates = false\n", 0o644);
    let d = daemon(&s, true);
    d.refresh_policy();
    pass(&d);
    let written = records(&events);
    let policy = written
        .iter()
        .find(|r| r.kind == Kind::PolicyChanged)
        .expect("recorded at start");
    assert!(policy.from.is_none() && policy.to.is_some());
    let change = written
        .iter()
        .find(|r| r.setting.as_deref() == Some("checks.check_updates"))
        .unwrap();
    assert_eq!((change.by, change.lowered), (Some(By::Policy), Some(true)));
    // Reading the same file again changes nothing and records nothing.
    let before = records(&events).len();
    d.refresh_policy();
    pass(&d);
    assert_eq!(
        records(&events)
            .iter()
            .filter(|r| r.kind == Kind::PolicyChanged)
            .count(),
        1
    );
    assert!(records(&events).len() >= before);
}

/// Keeps what would have been shown on the desktop.
#[derive(Clone, Default)]
struct Shown(std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>);
impl bigman_core::platform::Notifier for Shown {
    fn notify(&self, title: &str, body: &str) {
        self.0.lock().unwrap().push((title.into(), body.into()));
    }
}

fn policy_entries(d: &Daemon) -> Vec<bigman_core::model::Event> {
    match ask(
        d,
        Request::Events {
            since: 0,
            until: None,
            sources: vec![bigman_core::model::SourceId::Policy],
            limit: 100,
        },
    )
    .unwrap()
    {
        Response::Events(mut events) => {
            events.reverse();
            events
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_policy_that_turns_export_on_or_sends_more_tells_the_person_once() {
    let s = scratch();
    let file = s.root.join("home/.local/state/bigman/export/events.jsonl");
    let on = "[export]\nfile = \"%h/.local/state/bigman/export/events.jsonl\"\nmin_severity = \"high\"\nevidence = \"none\"\n[contact]\nname = \"IT Security\"\nemail = \"security@example.com\"\n";
    let d = std::sync::Arc::new(daemon(&s, true));
    d.refresh_policy();
    assert!(policy_entries(&d).is_empty() && d.timeline.waiting_notice().is_none());

    // The policy turns export on. Nobody at the keyboard previewed anything.
    write(&s.file, on, 0o644);
    d.refresh_policy();
    assert!(export(&d).enabled());
    let entries = policy_entries(&d);
    assert_eq!(entries.len(), 1, "{entries:?}");
    let entry = &entries[0];
    assert_eq!(entry.severity, bigman_core::model::Severity::Info);
    assert_eq!(
        entry.summary,
        format!(
            "Your organization's settings file ({}) turned on sending records to a log collector: Bigman now writes each Activity entry rated High without its evidence, and a heartbeat every 5 minutes, to {}",
            s.file.display(),
            file.display()
        )
    );
    for said in [
        "Before: Bigman wrote no records for a log collector",
        "Now: Bigman writes each Activity entry rated High without its evidence",
        "export.file = ",
        "export.min_severity = \"high\"",
        "export.evidence = \"none\"",
        "You cannot change a fixed setting",
        "Who to ask: IT Security, security@example.com",
        "hostname",
        "account name",
        "closed or reopened",
        "sends nothing over the network",
    ] {
        assert!(entry.evidence.contains(said), "{said}: {}", entry.evidence);
    }
    let notice = d.timeline.waiting_notice().expect("a notification waits");
    assert_eq!(
        notice.title,
        "Bigman now writes records for a log collector"
    );
    assert!(
        notice.body.starts_with("Your organization's settings file")
            && notice.body.ends_with("Activity has the details."),
        "{}",
        notice.body
    );
    // The words Bigman does not use, in anything it just said.
    for text in [&entry.summary, &entry.evidence, &notice.title, &notice.body] {
        let lower = text.to_lowercase();
        for word in [
            "threat",
            "attack",
            "infected",
            "danger",
            "critical",
            "safe",
            "clean",
            "protected",
            "secure",
        ] {
            assert!(
                !lower.split(|c: char| !c.is_alphabetic()).any(|w| w == word),
                "{word}: {text}"
            );
        }
    }

    // The notification thread shows it once; a pause holds it until it ends.
    let far = now() + 3_600;
    d.timeline
        .set_notifications(&NotificationSettings {
            paused_until: Some(far),
            ..NotificationSettings::default()
        })
        .unwrap();
    assert!(d.timeline.take_notice(now()).is_none(), "held while paused");
    assert!(d.timeline.waiting_notice().is_some());
    assert!(d.timeline.take_notice(far + 1).is_some(), "shown after it");
    assert!(d.timeline.take_notice(far + 2).is_none(), "and only once");

    // Reading the same file again, and a restart with it, say nothing more.
    d.refresh_policy();
    d.refresh_policy();
    let restarted = daemon(&s, true);
    restarted.refresh_policy();
    assert_eq!(policy_entries(&restarted).len(), 1);
    assert!(restarted.timeline.waiting_notice().is_none());

    // The same policy now sends more: that is said, as a change.
    write(&s.file, &on.replace("\"none\"", "\"full\""), 0o644);
    d.refresh_policy();
    let entries = policy_entries(&d);
    assert_eq!(entries.len(), 2);
    assert!(
        entries[1].summary.contains(
            "changed what is sent: Bigman now writes each Activity entry rated High with its evidence"
        ),
        "{}",
        entries[1].summary
    );
    assert!(entries[1]
        .evidence
        .contains("Before: Bigman wrote each Activity entry rated High without its evidence"));
    assert_eq!(
        d.timeline.waiting_notice().unwrap().title,
        "Bigman now writes more for a log collector"
    );
    assert!(d.timeline.take_notice(far + 3).is_some());

    // Sending less, or the same with another heartbeat, is not announced here
    // (the records and Setup show it).
    write(
        &s.file,
        &on.replace("\"none\"", "\"full\"")
            .replace("[contact]", "heartbeat_secs = 600\n[contact]"),
        0o644,
    );
    d.refresh_policy();
    write(&s.file, on, 0o644);
    d.refresh_policy();
    assert_eq!(policy_entries(&d).len(), 2);
    assert!(d.timeline.waiting_notice().is_none());

    // The policy goes and export goes with it: nothing is sent more.
    std::fs::remove_file(&s.file).unwrap();
    d.refresh_policy();
    assert!(!export(&d).enabled());
    assert_eq!(policy_entries(&d).len(), 2);
}

#[test]
fn a_policy_that_stops_holding_export_down_says_your_own_settings_apply_again() {
    let s = scratch();
    let file = s.root.join("export/events.jsonl");
    let d = daemon(&s, false);
    d.refresh_policy();
    // Your own choice: everything, with evidence.
    apply_export(
        &d,
        ExportSettings {
            file: Some(file.clone()),
            ..ExportSettings::default()
        },
    )
    .unwrap();
    write(&s.file, "[export]\nevidence = \"none\"\n", 0o644);
    d.refresh_policy();
    assert!(
        policy_entries(&d).is_empty(),
        "sending less is not announced"
    );
    assert_eq!(export(&d).evidence, EvidenceMode::None);
    std::fs::remove_file(&s.file).unwrap();
    d.refresh_policy();
    let entries = policy_entries(&d);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].summary,
        format!(
            "The settings file {} no longer fixes what is sent, so your own export settings apply again: Bigman now writes every Activity entry with its evidence, and a heartbeat every 5 minutes, to {}",
            s.file.display(),
            file.display()
        )
    );
    assert!(!entries[0].evidence.contains("Fixed by"));
}

#[test]
fn the_notice_reaches_the_notifier_and_export_status_names_the_policy() {
    let s = scratch();
    write(
        &s.file,
        "[export]\nfile = \"%h/export/events.jsonl\"\n[contact]\nname = \"IT Security\"\n",
        0o644,
    );
    let d = std::sync::Arc::new(daemon(&s, true));
    // As at start: the policy is read before anything can show a notification.
    d.refresh_policy();
    assert!(d.timeline.waiting_notice().is_some());
    let shown = Shown::default();
    let stop = runner::cancel();
    let threads = bigman_daemon::timeline::start(&d, vec![], Box::new(shown.clone()), &stop);
    let deadline = Instant::now() + Duration::from_secs(20);
    while shown.0.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for t in threads {
        t.join().unwrap();
    }
    let shown = shown.0.lock().unwrap().clone();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(shown[0].0, "Bigman now writes records for a log collector");

    let status = match ask(&d, Request::Export).unwrap() {
        Response::Export(status) => status,
        other => panic!("{other:?}"),
    };
    let fixed = status.fixed_by.expect("the policy fixes an export setting");
    assert!(fixed.managed);
    assert_eq!(fixed.path, s.file);
    assert_eq!(
        fixed.settings.keys().collect::<Vec<_>>(),
        ["export.file"],
        "only the export settings it fixes"
    );
    assert_eq!(fixed.contact.name.as_deref(), Some("IT Security"));
    // Without a policy that fixes export, nothing is named.
    write(&s.file, "[checks]\ncheck_updates = true\n", 0o644);
    d.refresh_policy();
    let Response::Export(status) = ask(&d, Request::Export).unwrap() else {
        panic!("export status")
    };
    assert!(status.fixed_by.is_none());
}
