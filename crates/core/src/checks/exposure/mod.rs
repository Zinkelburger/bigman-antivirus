//! Ways into this computer that open no port on it. A tunnel (cloudflared,
//! ngrok, frp, Tailscale Funnel) connects outwards and publishes a local port on
//! somebody else's address, so a port that listens "on this computer only" can
//! be on the internet. A remote-control program (a VS Code tunnel, tmate,
//! RustDesk) does the same for a terminal or the screen. The list of listening
//! ports shows neither.
//!
//! Developers and small servers use all of these on purpose, so a finding says
//! what is published where, not that it is wrong. See docs/threats NE-20.
//!
//! This module holds the list of programs and the readers of what each says it
//! publishes, as pure functions over text. `gather` finds the programs that run
//! and asks them. Programs are recognised by name: a renamed one is missed.
//!
//! Tunnel programs take their credentials on the command line and in their
//! settings files. Nothing here returns either: only addresses, local targets
//! and the reason something could not be read leave this module.
pub mod gather;

use crate::model::Severity;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What a program does for someone who is not at this computer.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Publishes something that listens here on an address elsewhere.
    #[default]
    Tunnel,
    /// Hands over a terminal, an editor or the screen through a relay.
    Control,
    /// Joins this computer to a private network.
    Network,
}

pub struct Tool {
    /// Used in keys and never changed.
    pub id: &'static str,
    /// File names of the program.
    names: &'static [&'static str],
    pub label: &'static str,
    pub kind: Kind,
}

const fn tool(
    id: &'static str,
    names: &'static [&'static str],
    label: &'static str,
    kind: Kind,
) -> Tool {
    Tool {
        id,
        names,
        label,
        kind,
    }
}

/// Programs that need no open port to let someone in. Remote desktops that
/// wait on a port of their own (VNC, xrdp) are left to the listening-port
/// checks, which see them.
pub const TOOLS: &[Tool] = &[
    tool("cloudflared", &["cloudflared"], "cloudflared", Kind::Tunnel),
    tool("ngrok", &["ngrok"], "ngrok", Kind::Tunnel),
    tool("frpc", &["frpc"], "frp", Kind::Tunnel),
    tool("tailscale", &["tailscaled"], "Tailscale", Kind::Network),
    tool("ssh", &["ssh", "autossh"], "ssh", Kind::Tunnel),
    tool("bore", &["bore"], "bore", Kind::Tunnel),
    tool("zrok", &["zrok", "zrok2"], "zrok", Kind::Tunnel),
    tool("chisel", &["chisel"], "chisel", Kind::Tunnel),
    tool(
        "playit",
        &["playit", "playit-agent", "playitd"],
        "playit",
        Kind::Tunnel,
    ),
    tool(
        "devtunnel",
        &["devtunnel"],
        "Microsoft dev tunnels",
        Kind::Tunnel,
    ),
    tool("inlets", &["inlets", "inlets-pro"], "inlets", Kind::Tunnel),
    tool(
        "localtunnel",
        &["lt", "localtunnel"],
        "localtunnel",
        Kind::Tunnel,
    ),
    tool(
        "editor-tunnel",
        &[
            "code-tunnel",
            "code-tunnel-insiders",
            "cursor-tunnel",
            "code",
            "code-insiders",
            "cursor",
            "windsurf",
        ],
        "An editor's remote tunnel",
        Kind::Control,
    ),
    tool("tmate", &["tmate"], "tmate", Kind::Control),
    tool("upterm", &["upterm"], "upterm", Kind::Control),
    tool("sshx", &["sshx"], "sshx", Kind::Control),
    tool("rustdesk", &["rustdesk"], "RustDesk", Kind::Control),
    tool("anydesk", &["anydesk"], "AnyDesk", Kind::Control),
    tool("teamviewer", &["teamviewerd"], "TeamViewer", Kind::Control),
    tool(
        "chrome-remote-desktop",
        &["chrome-remote-desktop-host", "remoting_me2me_host"],
        "Chrome Remote Desktop",
        Kind::Control,
    ),
    tool(
        "meshagent",
        &["meshagent"],
        "MeshCentral agent",
        Kind::Control,
    ),
    tool("dwagent", &["dwagent", "dwagsvc"], "DWAgent", Kind::Control),
    tool(
        "splashtop",
        &["SRStreamer", "SRAgent"],
        "Splashtop",
        Kind::Control,
    ),
    tool("zerotier", &["zerotier-one"], "ZeroTier", Kind::Network),
    tool("netbird", &["netbird"], "NetBird", Kind::Network),
    tool("nebula", &["nebula"], "Nebula", Kind::Network),
];

pub fn by_id(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// The last part of a path, as a program's name.
fn base(path: &str) -> &str {
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether a running program could be one of `TOOLS`, by its names alone. The
/// brief reads a command line only when this says yes.
pub fn named_like_one(comm: &str, exe: Option<&str>) -> bool {
    let known = |n: &str| {
        TOOLS
            .iter()
            .flat_map(|t| t.names)
            // The kernel keeps 15 characters of a name.
            .any(|k| *k == n || (n.len() == 15 && k.starts_with(n)))
    };
    known(comm) || exe.is_some_and(|e| known(base(e)))
}

/// The tool a running program is, when its command line says it lets someone
/// in: `cloudflared access` and `ngrok config` do not.
pub fn identify(comm: &str, exe: Option<&str>, args: &[String]) -> Option<&'static Tool> {
    let argv0 = args.first().map(|a| base(a));
    let is = |n: &str| argv0 == Some(n) || comm == n || exe.is_some_and(|e| base(e) == n);
    let rest = args.get(1..).unwrap_or_default();
    // localtunnel is a script that Node.js runs.
    if ["node", "bun", "deno"].iter().any(|n| is(n)) {
        let script = rest.iter().find(|a| !a.starts_with('-'))?;
        return (base(script) == "lt" || script.contains("/node_modules/localtunnel/"))
            .then(|| by_id("localtunnel"))
            .flatten();
    }
    let has = |words: &[&str]| rest.iter().any(|a| words.contains(&a.as_str()));
    let first = rest.first().map(String::as_str);
    let t = TOOLS.iter().find(|t| t.names.iter().any(|n| is(n)))?;
    let on = match t.id {
        "cloudflared" => {
            has(&["tunnel"])
                || !has(&[
                    "access",
                    "forward",
                    "proxy-dns",
                    "login",
                    "update",
                    "tail",
                    "version",
                    "service",
                    "--version",
                    "-v",
                    "help",
                    "--help",
                    "-h",
                ])
        }
        "ngrok" => {
            has(&["http", "tcp", "tls", "start", "tunnel"])
                || first == Some("service") && has(&["run"])
        }
        "bore" => first == Some("local"),
        "chisel" => has(&["client"]) && rest.iter().any(|a| a.starts_with("R:")),
        "zrok" => has(&["share", "agent"]),
        "devtunnel" => has(&["host"]),
        "inlets" => has(&["client"]),
        // The editor itself has the same name as its command.
        "editor-tunnel" => {
            let own = [argv0, Some(comm), exe.map(base)]
                .into_iter()
                .flatten()
                .any(|n| n.contains("-tunnel"));
            (own || first == Some("tunnel"))
                && !has(&[
                    "status",
                    "unregister",
                    "kill",
                    "prune",
                    "rename",
                    "user",
                    "service",
                    "help",
                ])
        }
        // Only the background program, not its command.
        "netbird" => has(&["service"]) && has(&["run"]),
        "ssh" => crate::checks::ssh::parse_tunnel(args, exe.map(std::path::Path::new)).is_some(),
        _ => true,
    };
    on.then_some(t)
}

/// One thing a tool lets in.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(default)]
pub struct Route {
    /// "api.example.com", or words where the tool does not know the address.
    pub address: String,
    /// "http://localhost:8000", a folder, or words.
    pub target: String,
    /// The address is another one at every start.
    pub random: bool,
    /// Only for members of a private network.
    pub private: bool,
    /// The tool itself lets nobody through who has not signed in.
    pub login: bool,
}

/// A running tool, and what it says it publishes.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Outside {
    /// `Tool::id`.
    pub tool: String,
    pub pid: u32,
    pub uid: u32,
    /// The program's path; none when it cannot be read.
    pub program: Option<String>,
    pub container: bool,
    pub routes: Vec<Route>,
    /// Why what it publishes could not be read.
    pub unread: Option<String>,
    /// Tailscale's own SSH server is on.
    pub ssh: bool,
}

/// Addresses these services give out anew at every start.
const RANDOM: &[&str] = &[
    ".trycloudflare.com",
    ".ngrok-free.app",
    ".ngrok-free.dev",
    ".ngrok.io",
    ".loca.lt",
    ".lhr.life",
    ".devtunnels.ms",
];

fn random(address: &str) -> bool {
    let host = address.split(['/', ':']).next().unwrap_or(address);
    RANDOM.iter().any(|s| host.ends_with(s))
}

impl Route {
    fn new(address: impl Into<String>, target: impl Into<String>) -> Route {
        let address = address.into();
        Route {
            random: random(&address),
            address,
            target: without_login(&target.into()),
            ..Default::default()
        }
    }

    /// The same route from one start of the tool to the next.
    pub fn id(&self) -> String {
        if self.random {
            format!("random:{}", self.target)
        } else {
            self.address.clone()
        }
    }

    /// Its own port on this computer, when that is what it leads to.
    pub fn local_port(&self) -> Option<u16> {
        let (scheme, rest) = match self.target.split_once("://") {
            Some((s, r)) => (Some(s), r),
            None => (None, self.target.as_str()),
        };
        let authority = rest.split('/').next()?;
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) if p.bytes().all(|b| b.is_ascii_digit()) => (h, p.parse().ok()),
            _ => (authority, None),
        };
        let host = host.trim_matches(['[', ']']);
        let here = host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified());
        if !here {
            return None;
        }
        port.or(match scheme {
            Some("http") => Some(80),
            Some("https") => Some(443),
            Some("ssh") => Some(22),
            Some("rdp") => Some(3389),
            _ => None,
        })
    }

    /// Why it hands over more than one service, when it does.
    pub fn control(&self) -> Option<&'static str> {
        let engine = ["docker.sock", "podman.sock", "containerd.sock"];
        if engine.iter().any(|s| self.target.contains(s))
            || self.local_port().is_some_and(|p| p == 2375 || p == 2376)
        {
            return Some("it leads to the container engine, which controls the whole computer");
        }
        if self.local_port() == Some(22) || self.target.starts_with("ssh://") {
            return Some("it leads to an SSH server");
        }
        None
    }

    pub fn severity(&self) -> Severity {
        match (self.control().is_some(), self.private) {
            (true, false) => Severity::High,
            (true, true) | (false, false) => Severity::Review,
            (false, true) => Severity::Info,
        }
    }

    /// Who can use it, in a few words.
    pub fn open_to(&self, tool: &str) -> &'static str {
        match (tool, self.private, self.login) {
            (_, true, _) => "the private network",
            (_, _, true) => "those who sign in or have its key",
            ("ssh" | "frpc" | "chisel", ..) => "whoever reaches the tunnel's other end",
            _ => "the internet",
        }
    }

    /// The same in a sentence.
    pub fn who(&self, tool: &str) -> &'static str {
        match (tool, self.private, self.login) {
            (_, true, _) => "Members of your private network can reach it, as far as that network's rules allow.",
            (_, _, true) => "The tunnel itself asks for a login or a key first.",
            ("cloudflared", ..) => "Anyone on the internet can reach it, unless Cloudflare asks for a login first, which cannot be seen from here.",
            ("ngrok", ..) => "Anyone on the internet can reach it, unless ngrok asks for a login first, which cannot be seen from here.",
            ("ssh" | "frpc" | "chisel", ..) => "Whoever can reach that address on the tunnel's other end can reach it.",
            _ => "Anyone on the internet who has the address can reach it.",
        }
    }
}

/// A target without a user name and password in its address.
fn without_login(target: &str) -> String {
    let Some((scheme, rest)) = target.split_once("://") else {
        return target.into();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => target.into(),
    }
}

impl Outside {
    pub fn label(&self) -> &'static str {
        by_id(&self.tool).map_or("A program", |t| t.label)
    }

    /// One sentence about a route, with no text from the machine but its
    /// address and target.
    pub fn sentence(&self, r: &Route) -> String {
        let target = if r.target.is_empty() {
            "something"
        } else {
            &r.target
        };
        if r.private {
            format!("{} shares {target} with your private network", self.label())
        } else if r.random {
            format!(
                "{} publishes {target} on an address picked at each start",
                self.label()
            )
        } else {
            format!("{} publishes {target} as {}", self.label(), r.address)
        }
    }
}

// --- cloudflared --------------------------------------------------------------------------

/// Hostname, path, service and whether a Cloudflare Access login is required.
#[derive(Default)]
struct Rule {
    hostname: String,
    path: String,
    service: String,
    login: bool,
}

/// `named` is the address of a tunnel started without an account, if it is one.
fn cloudflared_routes(rules: Vec<Rule>, named: Option<&str>) -> Vec<Route> {
    rules
        .into_iter()
        // The answer for addresses no other rule takes.
        .filter(|r| !r.service.is_empty() && !r.service.starts_with("http_status"))
        .map(|r| {
            let mut address = match (r.hostname.as_str(), named) {
                ("" | "*", Some(name)) => name.to_string(),
                ("" | "*", None) => "every other address that points at this tunnel".into(),
                (host, _) => host.to_string(),
            };
            if !r.path.is_empty() {
                address.push_str(&format!(" (paths matching {})", r.path));
            }
            let target = match r.service.as_str() {
                "hello_world" | "hello-world" => "cloudflared's own test page".into(),
                "bastion" => "any address the visitor asks for".into(),
                "socks-proxy" | "socks" => "any address the visitor asks for (SOCKS)".into(),
                other => other.to_string(),
            };
            Route {
                login: r.login,
                ..Route::new(address, target)
            }
        })
        .collect()
}

/// The answer of cloudflared's own status address, `/config`: the routes in
/// use, those set in Cloudflare's dashboard included. None when it is not that.
pub fn parse_cloudflared_status(json: &str, named: Option<&str>) -> Option<Vec<Route>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let config = v.get("config")?;
    let text = |r: &serde_json::Value, k: &str| {
        r.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
    };
    let needs = |r: &serde_json::Value| {
        r.pointer("/originRequest/access/required")
            .and_then(|v| v.as_bool())
    };
    let all = needs(config).unwrap_or(false);
    let rules = match config.get("ingress")? {
        serde_json::Value::Null => vec![],
        list => list
            .as_array()?
            .iter()
            .map(|r| Rule {
                hostname: text(r, "hostname"),
                path: text(r, "path"),
                service: text(r, "service"),
                login: needs(r).unwrap_or(all),
            })
            .collect(),
    };
    Some(cloudflared_routes(rules, named))
}

/// The name in the answer of `/quicktunnel`.
pub fn parse_quick_tunnel(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let name = v.get("hostname")?.as_str()?;
    (!name.is_empty()).then(|| name.to_string())
}

fn scalar(text: &str) -> String {
    let t = text.trim();
    for q in ['"', '\''] {
        if let Some(inner) = t.strip_prefix(q).and_then(|t| t.strip_suffix(q)) {
            return inner.into();
        }
    }
    t.into()
}

/// The `ingress:` list of a cloudflared settings file, as people and
/// Cloudflare's documentation write it: one `- key: value` map per rule. None
/// when it is there in a form this does not read (inline, anchors), so that is
/// said rather than guessed. A file without rules publishes its `url:`.
pub fn parse_cloudflared_file(text: &str) -> Option<Vec<Route>> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .map(crate::checks::lockfile::yaml_uncommented)
        .filter(|l| !l.trim().is_empty() && l.trim() != "---")
        .map(|l| (l.len() - l.trim_start_matches(' ').len(), l.trim()))
        .collect();
    let top = |key: &str| {
        lines
            .iter()
            .position(|(n, l)| *n == 0 && l.strip_prefix(key).is_some_and(|r| r.starts_with(':')))
    };
    let Some(at) = top("ingress") else {
        let url = top("url").map(|i| scalar(&lines[i].1["url:".len()..]));
        return Some(url.map_or(vec![], |u| {
            cloudflared_routes(
                vec![Rule {
                    service: u,
                    ..Default::default()
                }],
                None,
            )
        }));
    };
    if lines[at].1 != "ingress:" {
        return (lines[at].1["ingress:".len()..].trim() == "[]").then(Vec::new);
    }
    let mut rules: Vec<Rule> = vec![];
    let mut dash = None;
    // The column of a rule's own keys; deeper ones belong to its settings.
    let mut column = 0;
    let mut in_access = false;
    for (indent, line) in &lines[at + 1..] {
        let (mut indent, mut line) = (*indent, *line);
        let item = line == "-" || line.starts_with("- ");
        if item && dash.is_none_or(|d| d == indent) {
            dash = Some(indent);
            rules.push(Rule::default());
            in_access = false;
            let rest = line[1..].trim_start_matches(' ');
            column = indent + line.len() - rest.len();
            if rest.is_empty() {
                column = 0;
                continue;
            }
            (indent, line) = (column, rest);
        } else if indent == 0 {
            break;
        }
        let rule = rules.last_mut()?;
        if column == 0 {
            column = indent;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = scalar(value);
        if indent > column {
            in_access |= key == "access";
            rule.login |= in_access && key == "required" && value == "true";
            continue;
        }
        in_access = false;
        if value.starts_with(['&', '*', '{', '|', '>']) && value != "*" && !value.starts_with("*.")
        {
            return None;
        }
        match scalar(key).as_str() {
            "hostname" => rule.hostname = value,
            "path" => rule.path = value,
            "service" => rule.service = value,
            _ => {}
        }
    }
    (!rules.is_empty()).then(|| cloudflared_routes(rules, None))
}

// --- ngrok --------------------------------------------------------------------------------

/// The answer of the ngrok agent's own status address, `/api/tunnels`.
pub fn parse_ngrok(json: &str) -> Option<Vec<Route>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut routes: Vec<Route> = v
        .get("tunnels")?
        .as_array()?
        .iter()
        .filter_map(|t| {
            let url = t.get("public_url")?.as_str()?;
            let addr = t
                .pointer("/config/addr")
                .and_then(|a| a.as_str())
                .unwrap_or("an unknown target");
            let address = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                .unwrap_or(url);
            let mut route = Route::new(address, addr);
            // "tcp://0.tcp.ngrok.io:53476"
            route.random |= url.starts_with("tcp://") && url.contains(".tcp.");
            Some(route)
        })
        .collect();
    routes.sort();
    routes.dedup();
    Some(routes)
}

// --- Tailscale ----------------------------------------------------------------------------

/// What `tailscale serve status --json` prints: what Serve shares with the
/// private network and Funnel with the internet.
pub fn parse_tailscale(json: &str) -> Option<Vec<Route>> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.is_null() {
        return Some(vec![]);
    }
    let mut routes = vec![];
    serve(v.as_object()?, &mut routes, 0);
    routes.sort();
    routes.dedup();
    Some(routes)
}

fn serve(c: &serde_json::Map<String, serde_json::Value>, out: &mut Vec<Route>, depth: u8) {
    let map = |k: &str| c.get(k).and_then(|v| v.as_object()).into_iter().flatten();
    let funnel: BTreeMap<&str, bool> = map("AllowFunnel")
        .map(|(k, v)| (k.as_str(), v.as_bool().unwrap_or(false)))
        .collect();
    for (at, server) in map("Web") {
        let host = at.strip_suffix(":443").unwrap_or(at);
        for (mount, h) in server
            .get("Handlers")
            .and_then(|h| h.as_object())
            .into_iter()
            .flatten()
        {
            let get = |k: &str| h.get(k).and_then(|v| v.as_str()).filter(|v| !v.is_empty());
            let target = match (get("Proxy"), get("Path"), get("Text"), get("Redirect")) {
                (Some(p), ..) => p.to_string(),
                (_, Some(p), ..) => format!("the files in {p}"),
                (_, _, Some(_), _) => "a fixed text".into(),
                (.., Some(_)) => "a redirect to another address".into(),
                _ => continue,
            };
            let path = if mount == "/" { "" } else { mount.as_str() };
            out.push(Route {
                private: !funnel.get(at.as_str()).copied().unwrap_or(false),
                ..Route::new(format!("{host}{path}"), target)
            });
        }
    }
    for (port, h) in map("TCP") {
        let Some(to) = h
            .get("TCPForward")
            .and_then(|v| v.as_str())
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        let end = format!(":{port}");
        let open = funnel.iter().find(|(at, on)| **on && at.ends_with(&end));
        out.push(Route {
            private: open.is_none(),
            ..Route::new(
                open.map_or(
                    format!("this computer's Tailscale address, port {port}"),
                    |(at, _)| at.to_string(),
                ),
                to,
            )
        });
    }
    if depth == 0 {
        for (_, inner) in map("Foreground").chain(map("Services")) {
            if let Some(inner) = inner.as_object() {
                serve(inner, out, 1);
            }
        }
    }
}

/// Whether `tailscale debug prefs` says Tailscale's own SSH server is on.
pub fn parse_tailscale_ssh(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|v| v.get("RunSSH")?.as_bool())
        .unwrap_or(false)
}

// --- frp ----------------------------------------------------------------------------------

/// A frpc settings file, TOML or the older INI. None when it is neither.
pub fn parse_frpc(text: &str) -> Option<Vec<Route>> {
    /// The keys of one proxy, by their TOML names.
    type Proxy = BTreeMap<String, String>;
    fn route(server: &str, p: &Proxy) -> Option<Route> {
        let get = |k: &str| p.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let target = match get("plugin") {
            Some("unix_domain_socket") => format!("unix:{}", get("unixPath")?),
            Some("static_file") => format!("the files in {}", get("localPath")?),
            Some("http_proxy" | "socks5") => "any address the visitor asks for".into(),
            Some(_) => get("localAddr")?.to_string(),
            None => format!(
                "{}:{}",
                get("localIP").unwrap_or("127.0.0.1"),
                get("localPort")?
            ),
        };
        let kind = get("type").unwrap_or("tcp");
        let secret = matches!(kind, "stcp" | "xtcp" | "sudp");
        let address = match (get("customDomains"), get("subdomain"), get("remotePort")) {
            _ if secret => format!("{server} as \"{}\"", get("name").unwrap_or("?")),
            (Some(domains), ..) => domains.into(),
            (_, Some(sub), _) => format!("{sub} (a subdomain of {server})"),
            (.., Some("0") | None) => format!("{server}, a port it picks"),
            (.., Some(port)) => format!("{server}:{port}"),
        };
        Some(Route {
            login: secret,
            ..Route::new(address, target)
        })
    }
    if let Ok(t) = text.parse::<toml::Table>() {
        let server = t
            .get("serverAddr")
            .and_then(|v| v.as_str())
            .unwrap_or("the frp server")
            .to_string();
        // An INI file whose values happen to be TOML has no serverAddr.
        if t.contains_key("serverAddr") || t.contains_key("proxies") {
            let mut routes = vec![];
            for p in t
                .get("proxies")
                .and_then(|p| p.as_array())
                .into_iter()
                .flatten()
            {
                let mut flat = Proxy::new();
                let plugin = p.get("plugin").and_then(|p| p.as_table());
                for (k, v) in p
                    .as_table()
                    .into_iter()
                    .flatten()
                    .chain(plugin.into_iter().flatten())
                {
                    let k = if plugin.is_some_and(|t| t.get(k) == Some(v)) && k == "type" {
                        "plugin"
                    } else {
                        k
                    };
                    let v = match v {
                        toml::Value::String(s) => s.clone(),
                        toml::Value::Integer(n) => n.to_string(),
                        toml::Value::Array(a) => a
                            .iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        _ => continue,
                    };
                    flat.insert(k.into(), v);
                }
                routes.extend(route(&server, &flat));
            }
            return Some(routes);
        }
    }
    let mut server = None;
    let mut sections: Vec<(String, Proxy)> = vec![];
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push((name.into(), Proxy::from([("name".into(), name.into())])));
            continue;
        }
        let (Some((k, v)), Some((name, proxy))) = (line.split_once('='), sections.last_mut())
        else {
            return None;
        };
        let (k, v) = (k.trim(), v.trim());
        if name == "common" {
            if k == "server_addr" {
                server = Some(v.to_string());
            }
            continue;
        }
        let k = match k {
            "local_ip" => "localIP",
            "local_port" => "localPort",
            "remote_port" => "remotePort",
            "custom_domains" => "customDomains",
            "plugin_unix_path" => "unixPath",
            "plugin_local_path" => "localPath",
            "plugin_local_addr" => "localAddr",
            other => other,
        };
        proxy.insert(k.into(), v.into());
    }
    let server = server?;
    Some(
        sections
            .iter()
            .filter(|(name, p)| name != "common" && p.get("role").is_none_or(|r| r != "visitor"))
            .filter_map(|(_, p)| route(&server, p))
            .collect(),
    )
}

// --- Command lines ------------------------------------------------------------------------

/// The value of `--name value` or `--name=value`, under any of the names.
pub fn option<'a>(args: &'a [String], names: &[&str]) -> Option<&'a str> {
    args.iter().enumerate().find_map(|(i, a)| {
        names.iter().find_map(|n| match a.strip_prefix(n)? {
            "" => args.get(i + 1).map(String::as_str),
            rest => rest.strip_prefix('='),
        })
    })
}

/// "3000" and ":3000" are ports of this computer.
fn local(target: &str) -> String {
    let port = target.strip_prefix(':').unwrap_or(target);
    if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) {
        format!("localhost:{port}")
    } else {
        target.into()
    }
}

/// Options of ngrok and bore whose value is the next word; some are secrets.
const VALUED: &[&str] = &[
    "--url",
    "--domain",
    "--hostname",
    "--authtoken",
    "--config",
    "--log",
    "--log-level",
    "--log-format",
    "--region",
    "--basic-auth",
    "--oauth",
    "--oidc",
    "--metadata",
    "--name",
    "--traffic-policy-file",
    "--host-header",
    "--scheme",
    "--remote-addr",
    "--to",
    "-t",
    "--port",
    "-p",
    "--secret",
    "-s",
    "--local-host",
    "-l",
];

/// What the command line alone says a tool publishes, for tools that have no
/// better answer. Empty when it says nothing.
pub fn from_command_line(tool: &str, args: &[String]) -> Vec<Route> {
    let rest = args.get(1..).unwrap_or_default();
    // The first word after a subcommand that is no option and no option's value.
    let after = |word: &str| {
        let at = rest.iter().position(|a| a == word)?;
        let mut words = rest[at + 1..].iter();
        while let Some(a) = words.next() {
            if !a.starts_with('-') {
                return Some(a.as_str());
            }
            if VALUED.contains(&a.as_str()) {
                words.next();
            }
        }
        None
    };
    let picked = |target: String, address: &str| Route {
        random: true,
        ..Route::new(address, target)
    };
    match tool {
        "cloudflared" => option(rest, &["--url"])
            .map(|u| picked(u.into(), "an address Cloudflare picks"))
            .into_iter()
            .collect(),
        "ngrok" => ["http", "tcp", "tls"]
            .iter()
            .find_map(|w| after(w))
            .map(
                |t| match option(rest, &["--url", "--domain", "--hostname"]) {
                    Some(name) => Route::new(name.trim_start_matches("https://"), local(t)),
                    None => picked(local(t), "an address ngrok picks"),
                },
            )
            .into_iter()
            .collect(),
        "bore" => after("local")
            .map(|p| {
                let to = option(rest, &["--to", "-t"]).unwrap_or("its server");
                picked(local(p), &format!("{to}, a port it picks"))
            })
            .into_iter()
            .collect(),
        "localtunnel" => option(rest, &["--port", "-p"])
            .map(|p| match option(rest, &["--subdomain", "-s"]) {
                Some(s) => Route {
                    random: false,
                    ..Route::new(format!("{s}.loca.lt"), local(p))
                },
                None => picked(local(p), "an address localtunnel picks"),
            })
            .into_iter()
            .collect(),
        "devtunnel" => option(rest, &["--port-numbers", "--port", "-p"])
            .map(|p| Route {
                login: !rest.iter().any(|a| a == "--allow-anonymous" || a == "-a"),
                ..picked(local(p), "an address on devtunnels.ms")
            })
            .into_iter()
            .collect(),
        // R:[address:][port:]host:port
        "chisel" => rest
            .iter()
            .filter_map(|a| a.strip_prefix("R:"))
            .map(|spec| {
                let parts: Vec<&str> = spec.split(':').collect();
                let n = parts.len();
                let target = match n {
                    1 => local(parts[0]),
                    _ => format!("{}:{}", parts[n - 2], parts[n - 1]),
                };
                let port = if n > 2 { parts[n - 3] } else { parts[n - 1] };
                Route::new(format!("port {port} of the chisel server"), target)
            })
            .collect(),
        "ssh" => crate::checks::ssh::parse_tunnel(args, None)
            .map(|t| {
                let to = t.destination.as_deref().unwrap_or("another computer");
                let to = to.rsplit('@').next().unwrap_or(to).to_string();
                t.remote_forwards
                    .iter()
                    .map(|spec| {
                        let spec = spec.replace("[::1]", "localhost");
                        let parts: Vec<&str> = spec.split(':').collect();
                        let n = parts.len();
                        if n < 3 {
                            // A port alone: a SOCKS proxy into this computer.
                            return Route::new(
                                format!("port {} of {to}", parts[n - 1]),
                                "any address the visitor asks for (SOCKS)",
                            );
                        }
                        Route::new(
                            format!("port {} of {to}", parts[n - 3]),
                            format!("{}:{}", parts[n - 2], parts[n - 1]),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests;
