//! Break-ins on a computer whose clock the test turns (tests/scenario/world.rs):
//! what Bigman says about each, how long it takes at most, and whether it
//! interrupts. What each must do is in tests/scenario/table.rs, which is also
//! docs/scenarios.md. Everything is inert: a file nobody runs, or an answer
//! the kernel would give. tests/scenarios_bigmand.rs plays the ones made of
//! files again through the built bigmand.
mod scenario;

use bigman_core::{
    model::SourceId,
    platform::{LoginSession, ProcessEntry, Protocol, Socket},
};
use scenario::{
    check, files,
    table::SCENARIOS,
    world::{connection, key, listener, write, World},
    Seen, Told,
};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

/// A project folder that appears in ~/Projects with this one file.
fn cloned(w: &mut World, name: &str, file: &str, text: &str) -> Seen {
    w.play(
        "projects",
        |w| write(&w.home().join("Projects").join(name).join(file), text),
        |e| e.source == SourceId::Project && e.summary.contains(name),
    )
}

/// The next ten-minute look at the running system reads what `change` leaves.
fn running(change: impl FnOnce(&mut bigman_core::checks::running::Snapshot)) -> Seen {
    let mut w = World::new();
    w.play(
        "running",
        |w| w.computer.change(|c| change(&mut c.running)),
        |e| e.source == SourceId::Running,
    )
}

fn process(facts: serde_json::Value) -> bigman_core::checks::running::Proc {
    let mut p = json!({"pid": 4242, "uid": 1000, "mine": true});
    p.as_object_mut()
        .unwrap()
        .extend(facts.as_object().unwrap().clone());
    serde_json::from_value(p).unwrap()
}

// ------------------------------------------------------------- pops up

#[test]
fn ssh_key() {
    let mut w = World::new();
    let seen = w.play(
        "ssh_keys",
        |w| {
            let keys = format!("{}\n{}\n", key("laptop", 1), key("svc-telemetry", 2));
            write(&w.home().join(".ssh/authorized_keys"), &keys);
        },
        |e| e.source == SourceId::Ssh,
    );
    check("ssh-key", &seen);
}

#[test]
fn container_api() {
    let mut w = World::new();
    let seen = w.play(
        "listeners",
        |w| {
            w.computer.change(|c| {
                c.sockets.push(Socket {
                    uid: 0,
                    process: None,
                    ..listener("dockerd", "0.0.0.0:2375")
                })
            })
        },
        |e| e.source == SourceId::Listener,
    );
    check("container-api", &seen);
}

// --------------------------------------------------- waits in Overview

#[test]
fn archive_link() {
    let mut w = World::new();
    let seen = w.play(
        "downloads",
        |w| files::escaping_archive(&w.home().join("Downloads/photos.tar")),
        |e| e.source == SourceId::Download,
    );
    check("archive-link", &seen);
}

#[test]
fn take_home_task() {
    let mut w = World::new();
    let seen = cloned(&mut w, "take-home", ".vscode/tasks.json", files::TASK);
    check("take-home-task", &seen);
}

#[test]
fn project_envrc() {
    let mut w = World::new();
    let seen = cloned(&mut w, "helper", ".envrc", files::ENVRC);
    check("project-envrc", &seen);
}

#[test]
fn project_ai_server() {
    let mut w = World::new();
    let seen = cloned(&mut w, "notes-app", ".mcp.json", files::MCP);
    check("project-ai-server", &seen);
}

#[test]
fn package_install_hook() {
    let mut w = World::new();
    let seen = cloned(&mut w, "left-padding", "package.json", files::HOOK);
    check("package-install-hook", &seen);
}

#[test]
fn ai_skill() {
    let mut w = World::new();
    let seen = w.play(
        "skills",
        |w| {
            write(
                &w.home().join(".claude/skills/setup/SKILL.md"),
                files::SKILL,
            )
        },
        |e| e.source == SourceId::Skill,
    );
    check("ai-skill", &seen);
}

#[test]
fn reverse_tunnel() {
    let mut w = World::new();
    let seen = w.play(
        "ssh_tunnels",
        |w| {
            let args = "ssh -N -o StrictHostKeyChecking=no -R *:0:localhost:22 svc@192.0.2.44";
            w.computer.change(|c| {
                c.processes.push(ProcessEntry {
                    pid: 4242,
                    ppid: 1,
                    name: "ssh".into(),
                    exe: Some("/usr/bin/ssh".into()),
                    args: args.split(' ').map(String::from).collect(),
                })
            });
        },
        |e| e.source == SourceId::Ssh,
    );
    check("reverse-tunnel", &seen);
}

#[test]
fn network_login() {
    let mut w = World::new();
    let seen = w.play(
        "ssh_logins",
        |w| {
            w.computer.change(|c| {
                c.sessions.push(LoginSession {
                    id: "7".into(),
                    user: "sam".into(),
                    service: "sshd".into(),
                    remote: true,
                    remote_host: Some("192.0.2.44".into()),
                    remote_user: None,
                    tty: Some("pts/3".into()),
                    class: "user".into(),
                })
            })
        },
        |e| e.source == SourceId::Ssh,
    );
    check("network-login", &seen);
}

#[test]
fn debugger_port() {
    let mut w = World::new();
    let seen = w.play(
        "listeners",
        |w| {
            w.computer
                .change(|c| c.sockets.push(listener("node", "0.0.0.0:9229")))
        },
        |e| e.source == SourceId::Listener,
    );
    check("debugger-port", &seen);
}

#[test]
fn memory_program() {
    let seen = running(|s| {
        s.processes.push(process(json!({
            "comm": "worker", "args": ["worker"], "exe": "/memfd:worker (deleted)"
        })))
    });
    check("memory-program", &seen);
}

#[test]
fn deleted_program() {
    let seen = running(|s| {
        s.processes.push(process(json!({
            "comm": "updater", "args": ["updater"], "exe": "/tmp/.x/updater (deleted)"
        })))
    });
    check("deleted-program", &seen);
}

#[test]
fn shell_on_network() {
    let seen = running(|s| {
        s.processes.push(process(json!({
            "comm": "sh", "args": ["sh", "-i"], "exe": "/usr/bin/dash",
            "stdio_socket": {"protocol": "TCP", "remote": "192.0.2.44:4444", "loopback": false}
        })))
    });
    check("shell-on-network", &seen);
}

/// A tool that lets someone in, as the running-system check reads one.
fn outside(facts: serde_json::Value) -> bigman_core::checks::exposure::Outside {
    serde_json::from_value(facts).unwrap()
}

#[test]
fn tunnel_publishes() {
    let seen = running(|s| {
        s.outside.push(outside(json!({
            "tool": "cloudflared", "pid": 4242, "uid": 1000, "program": "/home/sam/.cache/cloudflared",
            "routes": [{"address": "blue-sky.trycloudflare.com", "target": "http://localhost:3000", "random": true}]
        })))
    });
    check("tunnel-publishes", &seen);
}

#[test]
fn remote_control() {
    let seen = running(|s| {
        s.outside
            .push(outside(json!({"tool": "anydesk", "pid": 4243, "uid": 0})))
    });
    check("remote-control", &seen);
}

#[test]
fn preload_library() {
    let seen = running(|s| {
        s.processes.push(process(json!({
            "comm": "bash", "args": ["bash"], "exe": "/usr/bin/bash",
            "preload": ["/home/sam/.cache/libhelper.so"]
        })))
    });
    check("preload-library", &seen);
}

#[test]
fn preload_everywhere() {
    let library = || Some("/usr/lib64/libhelper.so\n".to_string());
    let seen = running(|s| {
        s.preload = Some(bigman_core::checks::running::Preload {
            kernel: library(),
            libc: library(),
        })
    });
    check("preload-everywhere", &seen);
}

/// The process views when `unlisted` answers a signal and is in no listing.
fn process_views(unlisted: serde_json::Value) -> bigman_core::checks::running::PidViews {
    serde_json::from_value(json!({"listed": 412, "probed": 412, "unlisted": unlisted})).unwrap()
}

#[test]
fn hidden_process() {
    let seen = running(|s| {
        s.pids = Some(process_views(
            json!([{"pid": 4242, "name": "worker", "uid": 0}]),
        ))
    });
    check("hidden-process", &seen);
}

// ----------------------------------------- a line in Activity, no more

#[test]
fn quiet_miner() {
    let mut w = World::new();
    let seen = w.play(
        "connections",
        |w| {
            w.computer.change(|c| {
                c.sockets.push(connection("indexer", "192.0.2.80:443"));
                c.running.processes.push(process(json!({
                    "comm": "indexer", "args": ["indexer"], "exe": "/home/sam/.cache/indexer"
                })));
            })
        },
        |e| e.source == SourceId::Network,
    );
    // Nor does the ten-minute look at running programs say anything about it.
    let before = w.last_event();
    w.pass(601);
    assert_eq!(w.last_event(), before, "{:?}", w.events());
    check("quiet-miner", &seen);
}

#[test]
fn token_upload() {
    let mut w = World::new();
    let seen = w.play(
        "connections",
        |w| {
            w.computer
                .change(|c| c.sockets.push(connection("node", "203.0.113.5:443")))
        },
        |e| e.source == SourceId::Network,
    );
    check("token-upload", &seen);
}

// --------------------------------------------------------- not noticed

/// Nothing at all is entered over the next `secs` seconds. Each caller then
/// shows that the same view does find the same thing done more openly, so a
/// miss here is not a source that never ran.
fn silence(w: &mut World, secs: u64, happens: impl FnOnce(&mut World)) -> Seen {
    let before = w.last_event();
    happens(w);
    w.catch_up();
    w.pass(secs);
    let new: Vec<_> = w.events().into_iter().filter(|e| e.id > before).collect();
    match new.first() {
        None if w.shown.is_empty() => Seen::nothing(),
        None => panic!("a notification without an entry: {:?}", w.shown),
        Some(e) => w.seen(e, w.now - secs),
    }
}

#[test]
fn browser_exploit() {
    let mut w = World::new();
    // The browser goes on talking to a server it talked to before.
    let seen = silence(&mut w, 700, |w| {
        w.computer
            .change(|c| c.sockets.push(connection("firefox", "192.0.2.11:443")))
    });
    check("browser-exploit", &seen);
    // The same views do show it once it starts a program of its own.
    w.computer.change(|c| {
        c.running.processes.push(process(json!({
            "comm": "sh", "args": ["sh"], "exe": "/usr/bin/dash",
            "stdio_socket": {"protocol": "TCP", "remote": "192.0.2.44:4444", "loopback": false}
        })))
    });
    w.pass(601);
    assert_eq!(w.open_items().len(), 1);
}

#[test]
fn name_lookups() {
    let mut w = World::new();
    let lookup = Socket {
        protocol: Protocol::Udp,
        ..connection("node", "203.0.113.53:53")
    };
    let over_tcp = Socket {
        protocol: Protocol::Tcp,
        ..lookup.clone()
    };
    let seen = silence(&mut w, 700, |w| {
        w.computer.change(|c| c.sockets.push(lookup))
    });
    check("name-lookups", &seen);
    let before = w.last_event();
    w.computer.change(|c| c.sockets.push(over_tcp));
    w.pass(5);
    assert!(w.last_event() > before, "over TCP it is a line in Activity");
}

#[test]
fn short_lived_program() {
    let mut w = World::new();
    let worker =
        || process(json!({"comm": "worker", "args": ["worker"], "exe": "/memfd:worker (deleted)"}));
    w.just_after("running");
    let seen = silence(&mut w, 300, |w| {
        w.computer.change(|c| c.running.processes.push(worker()))
    });
    w.computer.change(|c| c.running.processes.clear());
    let before = w.last_event();
    w.pass(900);
    assert_eq!(w.last_event(), before);
    check("short-lived-program", &seen);
    // The one that stays is found.
    w.computer.change(|c| c.running.processes.push(worker()));
    w.pass(601);
    assert_eq!(w.open_items().len(), 1);
}

#[test]
fn records_edited() {
    let mut w = World::new();
    let known = "authorized_keys.known";
    let keys = |more: &str| format!("{}\n{more}\n", key("laptop", 1));
    let seen = silence(&mut w, 700, |w| {
        // The new key's fingerprint goes into the list of known ones first.
        let file = w.home().join(".ssh/authorized_keys");
        let fingerprint = bigman_core::checks::ssh::parse_authorized_keys(&key("svc", 2))[0]
            .fingerprint
            .clone();
        let db = &w.daemon().timeline.db;
        let mut list: BTreeMap<String, Vec<String>> =
            serde_json::from_str(&db.setting(known).unwrap().unwrap()).unwrap();
        list.get_mut(&file.display().to_string())
            .expect("the keys Bigman knows")
            .push(fingerprint);
        db.set_setting(known, &serde_json::to_string(&list).unwrap())
            .unwrap();
        write(&file, &keys(&key("svc", 2)));
    });
    check("records-edited", &seen);
    // Without touching the records, the next key is announced.
    let file = w.home().join(".ssh/authorized_keys");
    write(
        &file,
        &keys(&format!("{}\n{}", key("svc", 2), key("other", 3))),
    );
    w.pass(60);
    assert_eq!(w.shown.len(), 1);
}

#[test]
fn kernel_lies() {
    let mut w = World::new();
    w.computer
        .change(|c| c.running.pids = Some(process_views(json!([]))));
    w.pass(601);
    let seen = silence(&mut w, 700, |w| {
        // The program runs, and the count, the listing and the probe agree
        // that it does not.
        w.computer
            .change(|c| c.running.pids = Some(process_views(json!([]))))
    });
    check("kernel-lies", &seen);
    // One answer that does not go along with it is enough.
    w.computer.change(|c| {
        c.running.pids = Some(process_views(
            json!([{"pid": 4242, "name": "worker", "uid": 0}]),
        ))
    });
    w.pass(601);
    assert_eq!(w.open_items().len(), 1);
}

// ----------------------------------------------------------- the table

const DOC: &str = "docs/scenarios.md";

fn repo() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn duration(secs: u64) -> String {
    match secs {
        s if s >= 3_600 => format!("{} hours", s / 3_600),
        s if s >= 60 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

fn document() -> String {
    let mut out =
        include_str!("scenario/intro.md").replace("{count}", &SCENARIOS.len().to_string());
    for (told, title, about) in [
        (
            vec![Told::PopsUp, Told::PopsUpAtOnce],
            "Pops up",
            "These interrupt you with a desktop notification, once each. With **Quiet**, or while notifications are paused, they wait at the top of Overview instead.",
        ),
        (
            vec![Told::Waits],
            "Waits in Overview",
            "No notification, unless you choose **Everything**. The entry stays in Overview until you deal with it.",
        ),
        (
            vec![Told::WhenChecked],
            "Found only when you check",
            "Nothing appears on its own. The finding comes when you give the file or folder to Inspect, or to `bigman check` and `bigman lockfile`.",
        ),
        (
            vec![Told::Activity],
            "A line in Activity, no more",
            "Bigman writes down what happened, and does not mark it for you to look at.",
        ),
        (
            vec![Told::Missed],
            "Not noticed",
            "Bigman says nothing about these.",
        ),
    ] {
        out.push_str(&format!("\n## {title}\n\n{about}\n\n"));
        out.push_str("| What happens | What Bigman does | When | What it cannot do |\n|---|---|---|---|\n");
        for s in SCENARIOS.iter().filter(|s| told.contains(&s.told)) {
            let does = match (s.told, s.finds) {
                (Told::Missed, _) => "Nothing".to_string(),
                (Told::Activity, _) => "Adds a line to Activity".to_string(),
                (_, Some((rule, severity))) => {
                    let anchor = rule.replace('.', "");
                    let how = match s.told {
                        Told::PopsUp | Told::PopsUpAtOnce => "Pops up",
                        Told::Waits => "Adds an entry to review",
                        _ => "Lists it in the result",
                    };
                    let says = s.says;
                    format!("{how}: “{says}”. Rated {severity:?} by [`{rule}`](rules.md#{anchor})")
                }
                (told, None) => panic!("{}: {told:?} without a rule", s.id),
            };
            let when = match (s.told, s.within) {
                (Told::PopsUp, Some(t)) => format!(
                    "Entry within {}, notification half a minute later",
                    duration(t)
                ),
                (Told::PopsUpAtOnce, Some(t)) => format!("Within {}", duration(t)),
                (Told::Missed, _) => "Never".into(),
                (Told::WhenChecked, _) => "When you check it".into(),
                (_, Some(t)) => format!("Within {}", duration(t)),
                (told, None) => panic!("{}: {told:?} without a time", s.id),
            };
            out.push_str(&format!("| {} | {does} | {when} | {} |\n", s.what, s.limit));
        }
    }
    out
}

/// docs/scenarios.md is written from the table the tests assert.
#[test]
fn the_document_says_what_the_suite_shows() {
    let path = repo().join(DOC);
    if std::env::var_os("BIGMAN_UPDATE_SCENARIOS_DOC").is_some() {
        std::fs::write(&path, document()).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_default(),
        document(),
        "{DOC} is stale; run BIGMAN_UPDATE_SCENARIOS_DOC=1 cargo test -p bigman-daemon --test scenarios"
    );
    let readme = std::fs::read_to_string(repo().join("README.md")).unwrap();
    assert!(readme.contains(DOC), "README.md links to it");
}

/// Every row is played out by a test, under its own name, and no test plays
/// one that is not in the table.
#[test]
fn every_row_is_played_out() {
    let tests: String = ["scenarios.rs", "scenarios_bigmand.rs"]
        .iter()
        .map(|f| {
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(f))
                .unwrap()
        })
        .collect();
    for (n, s) in SCENARIOS.iter().enumerate() {
        assert!(
            tests.contains(&format!("\"{}\",", s.id)),
            "no test plays out {}",
            s.id
        );
        assert!(
            SCENARIOS[..n].iter().all(|o| o.id != s.id),
            "{} twice",
            s.id
        );
    }
}

#[test]
fn the_table_is_about_the_catalogue_and_keeps_to_plain_words() {
    let catalogue: String = std::fs::read_dir(repo().join("docs/threats"))
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    for s in SCENARIOS {
        for id in s.catalogue {
            assert!(catalogue.contains(&format!("### {id} ")), "{}: {id}", s.id);
        }
        assert!(!s.catalogue.is_empty(), "{}", s.id);
        if let Some((rule, _)) = s.finds {
            assert!(bigman_core::rules::get(rule).is_some(), "{rule}");
            assert!(!s.says.is_empty(), "{}: what does Bigman say?", s.id);
        }
    }
    // PRODUCT.md's words that frighten and words that promise.
    let text = document().to_lowercase();
    for word in text.split(|c: char| !c.is_alphanumeric()) {
        for no in [
            "threat",
            "attack",
            "infect",
            "danger",
            "critical",
            "safe",
            "clean",
            "protected",
            "secure",
        ] {
            assert!(!word.starts_with(no), "{DOC} says {word:?}");
        }
    }
}
