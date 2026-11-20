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
        .contains("“Notifications for findings to review” is set by your organization"));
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
