use super::{
    gather::{gather, program, Program},
    *,
};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
};

fn args(s: &str) -> Vec<String> {
    s.split(' ').map(String::from).collect()
}

fn tool_of(line: &str) -> Option<&'static str> {
    let a = args(line);
    let name = base(&a[0]).to_string();
    identify(&name, None, &a).map(|t| t.id)
}

fn route(address: &str, target: &str) -> Route {
    Route::new(address, target)
}

#[test]
fn tools_are_told_from_their_other_commands() {
    for (line, tool) in [
        (
            "cloudflared tunnel --url http://localhost:3000",
            Some("cloudflared"),
        ),
        (
            "/usr/bin/cloudflared --no-autoupdate --config /etc/cloudflared/config.yml tunnel run",
            Some("cloudflared"),
        ),
        (
            "cloudflared --config /etc/cloudflared/config.yml",
            Some("cloudflared"),
        ),
        ("cloudflared access ssh --hostname box.example.com", None),
        ("cloudflared proxy-dns", None),
        ("ngrok http 8080", Some("ngrok")),
        ("ngrok config check", None),
        ("frpc -c /etc/frp/frpc.toml", Some("frpc")),
        (
            "node /home/u/.npm/_npx/1/node_modules/.bin/lt --port 3000",
            Some("localtunnel"),
        ),
        ("node server.js", None),
        (
            "code tunnel --accept-server-license-terms",
            Some("editor-tunnel"),
        ),
        ("/home/u/bin/code-tunnel", Some("editor-tunnel")),
        ("code tunnel status", None),
        ("/usr/share/code/code /home/u/tunnel", None),
        ("bore local 5000 --to bore.pub", Some("bore")),
        ("bore server", None),
        (
            "chisel client https://c.example.com R:8080:localhost:80",
            Some("chisel"),
        ),
        (
            "chisel client https://c.example.com 8080:localhost:80",
            None,
        ),
        ("ssh -N -R 8080:localhost:80 host.example", Some("ssh")),
        ("ssh host.example", None),
        (
            "tailscaled --state=/var/lib/tailscale/tailscaled.state",
            Some("tailscale"),
        ),
        ("tailscale status", None),
        ("rustdesk --service", Some("rustdesk")),
        ("bash", None),
    ] {
        assert_eq!(tool_of(line), tool, "{line}");
    }
    // The kernel cuts a name to 15 characters.
    assert!(named_like_one("chrome-remote-d", None));
    assert!(named_like_one("x", Some("/usr/bin/cloudflared (deleted)")));
    assert!(!named_like_one("nginx", Some("/usr/sbin/nginx")));
}

#[test]
fn every_tool_has_an_id_of_its_own() {
    let ids: std::collections::BTreeSet<_> = TOOLS.iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), TOOLS.len());
}

#[test]
fn reads_what_cloudflared_says_it_serves() {
    // The shape cloudflared's own tests expect of a rule.
    let status = r#"{"version":7,"config":{"ingress":[
        {"hostname":"api.example.com","path":null,"service":"http://localhost:8000","Handlers":null,"originRequest":{"access":{"teamName":"","audTag":null}}},
        {"hostname":"docs.example.com","path":"/v1","service":"http://user:hunter2@127.0.0.1:8001","originRequest":{}},
        {"hostname":"admin.example.com","path":null,"service":"http://localhost:9000","originRequest":{"access":{"required":true,"teamName":"t","audTag":["SECRET"]}}},
        {"hostname":"","path":null,"service":"http_status:404","originRequest":{}}],
        "warp-routing":{},"originRequest":{"access":{"teamName":"","audTag":null}}}}"#;
    let routes = parse_cloudflared_status(status, None).unwrap();
    assert_eq!(
        routes,
        [
            route("api.example.com", "http://localhost:8000"),
            route(
                "docs.example.com (paths matching /v1)",
                "http://127.0.0.1:8001"
            ),
            Route {
                login: true,
                ..route("admin.example.com", "http://localhost:9000")
            },
        ]
    );
    assert_eq!(routes[1].local_port(), Some(8001));
    assert!(
        !format!("{routes:?}").contains("hunter2") && !format!("{routes:?}").contains("SECRET")
    );

    let quick = r#"{"version":-1,"config":{"ingress":[{"hostname":"","path":null,"service":"http://localhost:3000"}]}}"#;
    let name = parse_quick_tunnel(r#"{"hostname":"blue-sky.trycloudflare.com"}"#);
    let routes = parse_cloudflared_status(quick, name.as_deref()).unwrap();
    assert!(routes[0].random, "{routes:?}");
    assert_eq!(routes[0].id(), "random:http://localhost:3000");
    assert_eq!(parse_quick_tunnel(r#"{"hostname":""}"#), None);
    // A dashboard tunnel with nothing set yet, and an answer that is not cloudflared's.
    assert_eq!(
        parse_cloudflared_status(r#"{"version":0,"config":{"ingress":null}}"#, None),
        Some(vec![])
    );
    assert_eq!(parse_cloudflared_status(r#"{"config":"x"}"#, None), None);
    assert_eq!(parse_cloudflared_status("<html>", None), None);
}

#[test]
fn reads_a_cloudflared_settings_file() {
    let file = "tunnel: 6ff42ae2\ncredentials-file: /root/.cloudflared/SECRET.json\n\ningress:\n  # the API\n  - hostname: api.example.com\n    service: http://localhost:8000 # blue\n    originRequest:\n      noTLSVerify: true\n      service: not-this\n  - service: \"http://localhost:8001\"\n    hostname: '*.example.org'\n    originRequest:\n      access:\n        required: true\n  - service: http_status:404\nwarp-routing:\n  enabled: true\n";
    let routes = parse_cloudflared_file(file).unwrap();
    assert_eq!(
        routes,
        [
            route("api.example.com", "http://localhost:8000"),
            Route {
                login: true,
                ..route("*.example.org", "http://localhost:8001")
            }
        ]
    );
    // The list may stand at the margin, and a dash on a line of its own.
    let margin = "ingress:\n- hostname: a.example.com\n  service: ssh://localhost:22\n-\n  hostname: b.example.com\n  service: unix:/var/run/docker.sock\ntunnel: x\n";
    let routes = parse_cloudflared_file(margin).unwrap();
    assert_eq!(routes.len(), 2);
    assert!(
        routes.iter().all(|r| r.severity() == Severity::High),
        "{routes:?}"
    );
    assert_eq!(
        parse_cloudflared_file("tunnel: x\nurl: http://localhost:80\n").unwrap()[0].target,
        "http://localhost:80"
    );
    assert_eq!(parse_cloudflared_file("tunnel: x\n"), Some(vec![]));
    // Forms it does not read are said to be unread, not taken for empty.
    assert_eq!(
        parse_cloudflared_file("ingress: [{hostname: a, service: b}]\n"),
        None
    );
    assert_eq!(
        parse_cloudflared_file("ingress:\n  - hostname: &h a.example.com\n    service: b\n"),
        None
    );
}

#[test]
fn reads_ngrok_tailscale_and_frp() {
    let routes = parse_ngrok(r#"{"tunnels":[
        {"name":"a","public_url":"https://d95211d2.ngrok-free.app","proto":"https","config":{"addr":"http://localhost:8080","inspect":true}},
        {"name":"b","public_url":"tcp://0.tcp.ngrok.io:53476","proto":"tcp","config":{"addr":"localhost:22"}},
        {"name":"c","public_url":"https://app.example.com","proto":"https","config":{"addr":"http://localhost:8081"}}],"uri":"/api/tunnels"}"#).unwrap();
    assert_eq!(routes.len(), 3);
    let ssh = routes.iter().find(|r| r.target == "localhost:22").unwrap();
    assert!(ssh.random && ssh.severity() == Severity::High);
    assert!(
        !routes
            .iter()
            .find(|r| r.address == "app.example.com")
            .unwrap()
            .random
    );

    let status = r#"{"TCP":{"443":{"HTTPS":true},"8443":{"HTTPS":true},"2222":{"TCPForward":"localhost:22"}},
        "Web":{"box.tail1.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"},"/pub":{"Path":"/srv/pub"}}},
               "box.tail1.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:4000"}}}},
        "AllowFunnel":{"box.tail1.ts.net:443":true},
        "Foreground":{"s1":{"Web":{"box.tail1.ts.net:10000":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:5000"}}}},"AllowFunnel":{"box.tail1.ts.net:10000":true}}}}"#;
    let routes = parse_tailscale(status).unwrap();
    let open: Vec<&str> = routes
        .iter()
        .filter(|r| !r.private)
        .map(|r| r.address.as_str())
        .collect();
    assert_eq!(
        open,
        [
            "box.tail1.ts.net",
            "box.tail1.ts.net/pub",
            "box.tail1.ts.net:10000"
        ]
    );
    let shared = routes.iter().find(|r| r.target.contains("4000")).unwrap();
    assert!(shared.private && shared.severity() == Severity::Info);
    let ssh = routes.iter().find(|r| r.target == "localhost:22").unwrap();
    assert!(ssh.private && ssh.severity() == Severity::Review);
    assert_eq!(parse_tailscale("null"), Some(vec![]));
    assert_eq!(parse_tailscale("{}"), Some(vec![]));
    assert!(parse_tailscale_ssh(r#"{"ControlURL":"x","RunSSH":true}"#));
    assert!(!parse_tailscale_ssh("no"));

    let toml = "serverAddr = \"frp.example.com\"\nauth.token = \"SECRET\"\n[[proxies]]\nname = \"ssh\"\ntype = \"tcp\"\nlocalIP = \"127.0.0.1\"\nlocalPort = 22\nremotePort = 6001\n[[proxies]]\nname = \"web\"\ntype = \"http\"\nlocalPort = 80\ncustomDomains = [\"a.example.com\", \"b.example.com\"]\n[[proxies]]\nname = \"sock\"\ntype = \"tcp\"\nremotePort = 6003\n[proxies.plugin]\ntype = \"unix_domain_socket\"\nunixPath = \"/var/run/docker.sock\"\n";
    let routes = parse_frpc(toml).unwrap();
    assert_eq!(
        routes,
        [
            route("frp.example.com:6001", "127.0.0.1:22"),
            route("a.example.com, b.example.com", "127.0.0.1:80"),
            route("frp.example.com:6003", "unix:/var/run/docker.sock"),
        ]
    );
    assert_eq!(routes[2].severity(), Severity::High);
    let ini = "[common]\nserver_addr = frp.example.com\ntoken = SECRET\n\n[ssh]\ntype = tcp\nlocal_ip = 127.0.0.1\nlocal_port = 22\nremote_port = 6000\n";
    assert_eq!(
        parse_frpc(ini).unwrap(),
        [route("frp.example.com:6000", "127.0.0.1:22")]
    );
    assert_eq!(parse_frpc("serverAddr: yaml.example.com\n"), None);
}

#[test]
fn targets_on_this_computer_have_a_port() {
    for (target, port) in [
        ("http://localhost:8000/x", Some(8000)),
        ("https://127.0.0.1", Some(443)),
        ("localhost:5432", Some(5432)),
        ("ssh://localhost", Some(22)),
        ("tcp://[::1]:9", Some(9)),
        ("http://web:8000", None),
        ("http://192.168.1.4:80", None),
        ("unix:/run/app.sock", None),
        ("the files in /srv", None),
        ("", None),
    ] {
        assert_eq!(route("a", target).local_port(), port, "{target}");
    }
}

#[test]
fn command_lines_say_it_when_nothing_else_does() {
    let one = |tool: &str, line: &str| {
        from_command_line(tool, &args(line))
            .into_iter()
            .next()
            .unwrap()
    };
    assert_eq!(one("ngrok", "ngrok http 8080").target, "localhost:8080");
    assert_eq!(
        one("ngrok", "ngrok http --url=app.example.com 8080").address,
        "app.example.com"
    );
    let line = "ngrok http --authtoken SECRET --url app.example.com 8080";
    assert_eq!(
        one("ngrok", line),
        route("app.example.com", "localhost:8080")
    );
    assert_eq!(
        one("bore", "bore local 5000 --to bore.pub").address,
        "bore.pub, a port it picks"
    );
    assert_eq!(
        one("chisel", "chisel client c R:9000:localhost:22").severity(),
        Severity::High
    );
    let r = one("ssh", "ssh -N -R 8022:[::1]:22 u@host.example");
    assert_eq!(
        (r.address.as_str(), r.local_port()),
        ("port 8022 of host.example", Some(22))
    );
    assert!(one("devtunnel", "devtunnel host -p 3000").login);
    assert!(!one("devtunnel", "devtunnel host -p 3000 --allow-anonymous").login);
}

// --- Asking running programs --------------------------------------------------------------

struct Fake(tempfile::TempDir);

impl Fake {
    fn new() -> Fake {
        Fake(tempfile::tempdir().unwrap())
    }
    fn write(&self, path: &str, text: &str) {
        let p = self.0.path().join(path.trim_start_matches('/'));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn link(&self, path: &str, target: &str) {
        let p = self.0.path().join(path.trim_start_matches('/'));
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, p).unwrap();
    }
    fn program(&self, pid: u32, line: &str) -> Program {
        self.write(&format!("/proc/{pid}/cmdline"), &line.replace(' ', "\0"));
        let name = base(line.split(' ').next().unwrap()).to_string();
        program(self.0.path(), pid, &name, None)
    }
    fn listens(&self, port: u16, inode: u32) {
        self.write("/proc/net/tcp", &format!("header\n   0: 0100007F:{port:04X} 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 {inode} 1 0 100 0 0 10 0\n"));
    }
    fn gather(&self, programs: &[Program]) -> Vec<Outside> {
        gather(self.0.path(), programs, &|_, _| panic!("no program is run"))
    }
}

/// Answers `answers` by path until dropped; returns the port and what was asked.
fn status_server(
    answers: &'static [(&'static str, &'static str)],
) -> (u16, std::sync::mpsc::Receiver<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for s in server.incoming() {
            let mut s = s.unwrap();
            let mut buffer = [0u8; 1024];
            let n = s.read(&mut buffer).unwrap_or(0);
            let asked = String::from_utf8_lossy(&buffer[..n])
                .split(' ')
                .nth(1)
                .unwrap_or("")
                .to_string();
            let answer = answers.iter().find(|(p, _)| *p == asked);
            let _ = match answer {
                Some((_, body)) => write!(
                    s,
                    "HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\n{body}"
                ),
                None => write!(s, "HTTP/1.0 404 Not Found\r\n\r\nno"),
            };
            if tell.send(asked).is_err() {
                break;
            }
        }
    });
    (port, told)
}

#[test]
fn a_dashboard_tunnel_is_asked_what_it_serves() {
    let f = Fake::new();
    let (port, asked) = status_server(&[
        (
            "/config",
            r#"{"version":3,"config":{"ingress":[{"hostname":"new.example.com","service":"http://localhost:8000"},{"service":"http_status:404"}]}}"#,
        ),
        ("/quicktunnel", r#"{"hostname":""}"#),
    ]);
    f.listens(port, 77);
    f.link("/proc/10/fd/5", "socket:[77]");
    let p = f.program(10, "/usr/bin/cloudflared tunnel run --token SECRET-TOKEN");
    let got = f.gather(&[p]);
    assert_eq!(
        got[0].routes,
        [route("new.example.com", "http://localhost:8000")]
    );
    assert_eq!(got[0].unread, None);
    assert_eq!(asked.recv().unwrap(), "/config");
    assert!(!serde_json::to_string(&got).unwrap().contains("SECRET"));
}

#[test]
fn a_port_the_tunnel_does_not_hold_is_not_asked() {
    let f = Fake::new();
    let (port, asked) = status_server(&[("/config", "{}")]);
    f.listens(port, 77);
    f.link("/proc/10/fd/5", "socket:[78]");
    let p = f.program(10, "cloudflared tunnel run --token SECRET-TOKEN");
    let got = f.gather(&[p]);
    assert!(
        got[0].unread.as_deref().unwrap().contains("dashboard"),
        "{got:?}"
    );
    assert!(asked.try_recv().is_err());
    assert!(!serde_json::to_string(&got).unwrap().contains("SECRET"));
}

#[test]
fn an_old_cloudflared_is_read_from_its_settings_file() {
    let f = Fake::new();
    f.write(
        "/etc/cloudflared/config.yml",
        "ingress:\n  - hostname: a.example.com\n    service: http://localhost:8000\n",
    );
    f.write(
        "/srv/t/c.yml",
        "ingress:\n  - hostname: b.example.com\n    service: http://localhost:8001\n",
    );
    f.link("/proc/11/cwd", "/srv/t");
    let got = f.gather(&[
        f.program(10, "cloudflared tunnel run"),
        f.program(11, "cloudflared --config c.yml tunnel run"),
        f.program(12, "cloudflared --config /gone.yml tunnel run"),
    ]);
    assert_eq!(got[0].routes[0].address, "a.example.com");
    assert_eq!(got[1].routes[0].address, "b.example.com");
    assert_eq!(
        got[2].unread.as_deref(),
        Some("its settings file /gone.yml is not there")
    );
}

#[test]
fn tailscale_is_asked_through_its_own_command() {
    let f = Fake::new();
    let p = f.program(20, "/usr/sbin/tailscaled --port=41641");
    let got = gather(f.0.path(), std::slice::from_ref(&p), &|program, args| {
        assert_eq!(program, "tailscale");
        Some(match args {
            ["debug", "prefs"] => r#"{"RunSSH":true}"#.into(),
            _ => r#"{"Web":{"b.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}}},"AllowFunnel":{"b.ts.net:443":true}}"#.into(),
        })
    });
    assert!(got[0].ssh && !got[0].routes[0].private);
    let silent = gather(f.0.path(), &[p], &|_, _| None);
    assert!(silent[0].unread.is_some() && !silent[0].ssh);
}

#[test]
fn a_container_is_asked_only_over_a_bridge_of_this_computer() {
    let f = Fake::new();
    f.link("/proc/self/ns/net", "net:[1]");
    f.link("/proc/30/ns/net", "net:[2]");
    f.write(
        "/proc/30/net/fib_trie",
        "Main:\n  +-- 0.0.0.0/0 3 0 5\n     |-- 10.9.8.7\n        /32 host LOCAL\n",
    );
    f.write("/proc/30/net/tcp", "header\n   0: 00000000:4F11 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 5 1 0 100 0 0 10 0\n");
    f.link("/proc/30/fd/5", "socket:[5]");
    // 10.9.0.0/16 goes out of a network card here, so nothing is asked.
    f.write("/proc/net/route", "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\neth0 0000090A 00000000 0001 0 0 0 0000FFFF 0 0 0\n");
    let p = f.program(30, "cloudflared tunnel --no-autoupdate run");
    let got = f.gather(&[p]);
    assert!(got[0].container);
    assert!(
        got[0].unread.as_deref().unwrap().contains("container"),
        "{got:?}"
    );
}

#[test]
fn nothing_is_asked_when_no_tool_runs() {
    assert!(gather(Path::new("/nonexistent"), &[], &|_, _| panic!()).is_empty());
}
