//! The export forwarder against real sinks: the file sink in a scratch folder and
//! the journald sink against a datagram socket the test binds (never the real
//! journal). Positions, start-from-now, retries, settings_changed records and
//! the lifecycle records.
use bigman_core::{
    actions::Action,
    export::{record::Kind, By, EvidenceMode, ExportSettings, Record},
    ipc::{Request, Response},
    model::{now, Observation, Severity, SourceId},
    notify::NotificationSettings,
    runner,
    sources::Preferences,
    store::Store,
};
use bigman_daemon::Daemon;
use serde_json::json;
use std::{
    os::unix::net::UnixDatagram,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn daemon(dir: &Path) -> Daemon {
    Daemon::new(Store::open(Some(dir.join("state"))).unwrap()).unwrap()
}

fn observe(daemon: &Daemon, key: &str, severity: Severity) -> i64 {
    daemon
        .timeline
        .db
        .record(&Observation {
            at: now(),
            source: SourceId::Download,
            key: key.into(),
            rule: (severity != Severity::Info).then(|| "download.desktop-file".to_string()),
            severity,
            summary: format!("Saw {key}"),
            evidence: format!("evidence of {key}\nsecond line"),
            link: None,
        })
        .unwrap()
        .id
}

fn ask(daemon: &Daemon, request: Request) -> Response {
    let response = daemon.handle(request, &runner::cancel());
    if let Response::Error(e) = &response {
        panic!("{}", e.message);
    }
    response
}

fn set_export(daemon: &Daemon, settings: ExportSettings) -> Option<Action> {
    let action = Action::Export { settings };
    let Response::Plan(_) = ask(
        daemon,
        Request::Preview {
            action: action.clone(),
        },
    ) else {
        panic!("no plan")
    };
    match ask(
        daemon,
        Request::Apply {
            action,
            fingerprint: None,
        },
    ) {
        Response::Done(done) => done.undo,
        other => panic!("{other:?}"),
    }
}

fn pass(daemon: &Daemon) {
    daemon.exporter.pass(
        &daemon.timeline,
        daemon.started,
        Instant::now() + Duration::from_secs(5),
        false,
    );
}

fn read(path: &Path) -> Vec<Record> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| Record::from_line(l).unwrap())
        .collect()
}

fn events(records: &[Record]) -> Vec<String> {
    records
        .iter()
        .filter(|r| r.kind == Kind::Event)
        .map(|r| r.summary.clone().unwrap())
        .collect()
}

type Changed = (
    String,
    Option<serde_json::Value>,
    Option<serde_json::Value>,
    bool,
);

fn changed(records: &[Record]) -> Vec<Changed> {
    records
        .iter()
        .filter(|r| r.kind == Kind::SettingsChanged)
        .map(|r| {
            (
                r.setting.clone().unwrap(),
                r.from.clone(),
                r.to.clone(),
                r.lowered.unwrap(),
            )
        })
        .collect()
}

fn file_settings(path: &Path) -> ExportSettings {
    ExportSettings {
        file: Some(path.into()),
        ..ExportSettings::default()
    }
}

#[test]
fn turning_the_file_sink_on_starts_from_now_and_records_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let file = dir.path().join("export/events.jsonl");
    observe(&daemon, "before", Severity::High);

    let Response::Plan(plan) = ask(
        &daemon,
        Request::Preview {
            action: Action::Export {
                settings: file_settings(&file),
            },
        },
    ) else {
        panic!()
    };
    assert_eq!(plan.verb, "Start sending");
    assert!(
        plan.details.contains("Saw before"),
        "the sample is the newest entry: {}",
        plan.details
    );
    assert!(plan.summary.contains(&file.display().to_string()));
    assert!(!file.exists(), "a preview changes nothing");

    let undo = set_export(&daemon, file_settings(&file));
    assert_eq!(
        undo,
        Some(Action::Export {
            settings: ExportSettings::default()
        })
    );
    observe(&daemon, "after", Severity::Info);
    pass(&daemon);

    let records = read(&file);
    assert_eq!(
        events(&records),
        ["Saw after"],
        "no history before the sink was turned on"
    );
    assert_eq!(
        changed(&records),
        [(
            "export.file".to_string(),
            None,
            Some(json!(file.display().to_string())),
            false
        )]
    );
    let heartbeat = records
        .iter()
        .find(|r| r.kind == Kind::Heartbeat)
        .expect("a heartbeat right away");
    assert_eq!(heartbeat.interval_secs, Some(300));
    assert_eq!(heartbeat.managed, Some(false));
    assert!(heartbeat.policy_sha256.is_none());
    assert!(heartbeat.checks.as_ref().unwrap()["watch_downloads"]);

    // Positions persist: a second daemon on the same store sends only what is new.
    drop(daemon);
    let daemon = self::daemon(dir.path());
    observe(&daemon, "after restart", Severity::Info);
    pass(&daemon);
    let records = read(&file);
    assert_eq!(events(&records), ["Saw after", "Saw after restart"]);
    let ids: Vec<&String> = records.iter().map(|r| &r.id).collect();
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids.len(), unique.len(), "no record twice");
}

#[test]
fn every_settings_group_change_is_a_record_and_turning_off_is_the_last_one() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let file = dir.path().join("export/events.jsonl");
    set_export(&daemon, file_settings(&file));

    ask(
        &daemon,
        Request::SetPreferences {
            preferences: Preferences {
                watch_downloads: false,
                ..Preferences::default()
            },
        },
    );
    ask(
        &daemon,
        Request::SetNotifications {
            settings: NotificationSettings {
                findings: false,
                ..NotificationSettings::default()
            },
        },
    );
    // A pause turns nothing down; it is not recorded.
    ask(
        &daemon,
        Request::SetNotifications {
            settings: NotificationSettings {
                findings: false,
                paused_until: Some(now() + 3_600),
                ..NotificationSettings::default()
            },
        },
    );
    set_export(
        &daemon,
        ExportSettings {
            min_severity: Severity::Review,
            evidence: EvidenceMode::None,
            ..file_settings(&file)
        },
    );
    observe(&daemon, "quiet", Severity::Info);
    observe(&daemon, "loud", Severity::High);
    pass(&daemon);
    let records = read(&file);
    let path = json!(file.display().to_string());
    assert_eq!(
        changed(&records),
        [
            ("export.file".to_string(), None, Some(path.clone()), false),
            (
                "checks.watch_downloads".to_string(),
                Some(json!(true)),
                Some(json!(false)),
                true
            ),
            (
                "notifications.findings".to_string(),
                Some(json!(true)),
                Some(json!(false)),
                true
            ),
            (
                "export.evidence".to_string(),
                Some(json!("full")),
                Some(json!("none")),
                true
            ),
            (
                "export.min_severity".to_string(),
                Some(json!("info")),
                Some(json!("review")),
                true
            ),
        ]
    );
    assert_eq!(events(&records), ["Saw loud"], "Info entries are held back");
    let loud = records.iter().find(|r| r.kind == Kind::Event).unwrap();
    assert!(loud.evidence.is_none() && loud.evidence_truncated.is_none());
    let line = std::fs::read_to_string(&file).unwrap();
    assert!(!line.contains("evidence of loud"));

    let before = read(&file).len();
    set_export(
        &daemon,
        ExportSettings {
            min_severity: Severity::Review,
            evidence: EvidenceMode::None,
            ..ExportSettings::default()
        },
    );
    let records = read(&file);
    assert_eq!(
        changed(&records[before..]),
        [("export.file".to_string(), Some(path), None, true)],
        "the file gets the record that it was turned off"
    );
    observe(&daemon, "after off", Severity::High);
    pass(&daemon);
    assert_eq!(read(&file).len(), records.len(), "nothing more once off");
    let Response::Export(status) = ask(&daemon, Request::Export) else {
        panic!()
    };
    assert!(status.sinks.is_empty());
    assert!(!daemon
        .timeline
        .statuses()
        .iter()
        .any(|s| s.name.starts_with("export_")));
}

#[test]
fn started_and_stopped_are_records_and_the_stop_reaches_the_sink() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let file = dir.path().join("export/events.jsonl");
    set_export(&daemon, file_settings(&file));
    daemon.exporter.started(
        &daemon.timeline,
        daemon.started,
        Some((daemon.started - 90, false)),
    );
    pass(&daemon);
    daemon
        .exporter
        .stopped(&daemon.timeline, daemon.started, "request");
    let records = read(&file);
    let kinds: Vec<Kind> = records.iter().map(|r| r.kind).collect();
    assert!(kinds.contains(&Kind::Started), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&Kind::Stopped));
    let started = records.iter().find(|r| r.kind == Kind::Started).unwrap();
    assert!(
        started.sources.is_some()
            && started.checks.is_some()
            && started.uptime_secs == Some(0)
            && started.previous.as_ref().is_some_and(|p| !p.clean)
    );
    assert_eq!(records.last().unwrap().reason.as_deref(), Some("request"));
    assert!(records.last().unwrap().id.contains(":stopped:"));
}

/// A datagram socket standing in for journald, under $XDG_RUNTIME_DIR so the
/// path stays within the 107 bytes Unix sockets allow.
fn runtime_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("bm-export")
        .tempdir_in(
            std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from),
        )
        .unwrap()
}

fn drain(socket: &UnixDatagram) -> Vec<Record> {
    socket.set_nonblocking(true).unwrap();
    let mut buf = vec![0u8; 1 << 20];
    let mut out = vec![];
    while let Ok(n) = socket.recv(&mut buf) {
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        let message = text
            .lines()
            .find_map(|l| l.strip_prefix("MESSAGE="))
            .expect("MESSAGE= in the simple form");
        assert!(text.contains("SYSLOG_IDENTIFIER=bigman\n"), "{text}");
        out.push(Record::from_line(message).unwrap());
    }
    out
}

#[test]
fn a_failing_journal_keeps_its_place_shows_as_a_gap_and_catches_up() {
    let run = runtime_dir();
    let socket_path = run.path().join("journal.sock");
    // Only this test turns the journald sink on, and only at this fake socket.
    std::env::set_var("BIGMAN_JOURNAL_SOCKET", &socket_path);
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let file = dir.path().join("export/events.jsonl");
    set_export(
        &daemon,
        ExportSettings {
            journald: true,
            ..file_settings(&file)
        },
    );
    observe(&daemon, "while the journal is away", Severity::Review);
    pass(&daemon);

    // The journal is not there: a gap in the source statuses and in the status.
    let gap = daemon
        .timeline
        .statuses()
        .into_iter()
        .find(|s| s.name == "export_journald")
        .unwrap();
    assert!(
        !gap.ok && gap.detail.contains("Cannot write to the journal"),
        "{gap:?}"
    );
    let Response::Export(status) = ask(&daemon, Request::Export) else {
        panic!()
    };
    let journald = status.sinks.iter().find(|s| s.name == "journald").unwrap();
    assert!(
        !journald.ok && journald.retry_at.is_some() && journald.pending == 1,
        "{journald:?}"
    );
    // The file sink went on.
    let records = read(&file);
    assert_eq!(events(&records), ["Saw while the journal is away"]);
    // The flip is itself a record, on the sink that works, at the next pass.
    pass(&daemon);
    let flip = read(&file)
        .into_iter()
        .find(|r| r.kind == Kind::SourceChanged)
        .expect("a source_changed record");
    assert_eq!(
        (flip.name.as_deref(), flip.ok, flip.off),
        (Some("export_journald"), Some(false), Some(false))
    );
    assert_eq!(serde_json::to_value(flip.why).unwrap(), "failed");
    // The next heartbeat, written to the file while the journal waits for its
    // retry, names the gap.
    daemon.exporter.beat_now();
    std::thread::sleep(Duration::from_millis(1_100));
    pass(&daemon);
    let beat = read(&file)
        .into_iter()
        .rfind(|r| r.kind == Kind::Heartbeat)
        .unwrap();
    let sources = beat.sources.unwrap();
    let away = sources
        .iter()
        .find(|s| s.name == "export_journald")
        .unwrap();
    assert!(!away.ok && !away.off, "{sources:?}");
    assert_eq!(serde_json::to_value(away.why).unwrap(), "failed");
    assert!(sources.iter().any(|s| s.name == "export_file" && s.ok));

    // A test record reports each sink.
    let Response::ExportTest(results) = ask(&daemon, Request::ExportTest) else {
        panic!()
    };
    assert_eq!(results.len(), 2);
    assert!(results.iter().any(|r| r.name == "file" && r.ok));
    assert!(results.iter().any(|r| r.name == "journald" && !r.ok));

    // The journal comes back: the retry sends what was waiting, in order.
    let journal = UnixDatagram::bind(&socket_path).unwrap();
    daemon.exporter.pass(
        &daemon.timeline,
        daemon.started,
        Instant::now() + Duration::from_secs(5),
        true,
    );
    let got = drain(&journal);
    assert_eq!(events(&got), ["Saw while the journal is away"]);
    assert!(
        got.iter().any(|r| r.kind == Kind::SettingsChanged),
        "the change that turned it on"
    );
    let ok = daemon
        .timeline
        .statuses()
        .into_iter()
        .find(|s| s.name == "export_journald")
        .unwrap();
    assert!(ok.ok && ok.last_run.is_some(), "{ok:?}");

    observe(&daemon, "back", Severity::High);
    pass(&daemon);
    let got = drain(&journal);
    assert_eq!(events(&got), ["Saw back"]);
    let Response::ExportTest(results) = ask(&daemon, Request::ExportTest) else {
        panic!()
    };
    assert!(results.iter().all(|r| r.ok), "{results:?}");
    let test = drain(&journal);
    assert_eq!(test.len(), 1);
    assert_eq!(test[0].kind, Kind::Test);
}

#[test]
fn closings_reach_the_sink_redacted_and_only_while_export_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let file = dir.path().join("export/events.jsonl");
    // A token-shaped secret (GitHub's format) in the item's key and summary.
    let token = format!("ghp_{}", "Z9y8X7w6V5u4T3s2R1q0P9o8N7m6L5k4J3i2");
    let key = format!("download:https://x:{token}@example.org/a.sh");
    let close = |key: &str, through: i64| {
        ask(
            &daemon,
            Request::CloseItem {
                source: SourceId::Download,
                key: key.into(),
                through,
            },
        )
    };
    let before = observe(&daemon, "decided-before", Severity::High);
    close("decided-before", before);
    set_export(&daemon, file_settings(&file));
    pass(&daemon);

    let entry = observe(&daemon, &key, Severity::High);
    close(&key, entry);
    ask(
        &daemon,
        Request::ReopenItem {
            source: SourceId::Download,
            key: key.clone(),
        },
    );
    pass(&daemon);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        !text.contains(&token[4..]),
        "the secret was exported: {text}"
    );
    let records = read(&file);
    let closings: Vec<&Record> = records
        .iter()
        .filter(|r| matches!(r.kind, Kind::ItemClosed | Kind::ItemReopened))
        .collect();
    assert_eq!(
        closings
            .iter()
            .map(|r| (r.kind, r.verb.as_deref().unwrap(), r.through_event_id))
            .collect::<Vec<_>>(),
        [
            (Kind::ItemClosed, "looked", Some(entry)),
            (Kind::ItemReopened, "reopen", Some(entry))
        ],
        "only closings made while export is on, each once"
    );
    let c = closings[0];
    assert_eq!(c.source.as_deref(), Some("download"));
    assert_eq!(c.by, Some(By::User));
    assert_eq!(c.rule.as_deref(), Some("download.desktop-file"));
    assert_eq!((c.severity, c.level), (Some(Severity::High), None));
    assert!(c.key.as_deref().unwrap().contains("ghp_[redacted"), "{c:?}");
    assert!(c.summary.as_deref().unwrap().starts_with(&format!(
        "Closed by {}, marked as reviewed: Saw download:https://x:",
        daemon.timeline.person
    )));

    // A closing made just before the file is turned off still reaches it.
    let last = observe(&daemon, "last", Severity::Review);
    close("last", last);
    set_export(&daemon, ExportSettings::default());
    let records = read(&file);
    let closed_at = records
        .iter()
        .position(|r| r.kind == Kind::ItemClosed && r.through_event_id == Some(last))
        .expect("the closing made before the sink was turned off");
    let off_at = records
        .iter()
        .rposition(|r| r.kind == Kind::SettingsChanged)
        .unwrap();
    assert!(
        closed_at < off_at,
        "queued before the change that closed the sink"
    );
}
