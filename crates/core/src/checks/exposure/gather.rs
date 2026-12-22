//! Finds the running programs of `super::TOOLS` and asks each what it
//! publishes: cloudflared and ngrok on the status address they keep on this
//! computer, Tailscale through its own command, frp and older cloudflared
//! through their settings file. Nothing is sent off this computer, and a
//! status address is asked only when the tool itself, or its account, listens
//! there.
use super::{
    from_command_line, identify, option, parse_cloudflared_file, parse_cloudflared_status,
    parse_frpc, parse_ngrok, parse_quick_tunnel, parse_tailscale, parse_tailscale_ssh, Outside,
    Route,
};
use crate::{
    platform::{linux::parse_proc_net, Protocol},
    store::read_file,
};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// A running program, as the caller already read it.
#[derive(Debug, Clone, Default)]
pub struct Program {
    pub pid: u32,
    pub uid: u32,
    pub comm: String,
    pub exe: Option<String>,
    pub args: Vec<String>,
}

/// Runs a program that only reads, and returns what it printed when it ended well.
pub type Run<'a> = dyn Fn(&str, &[&str]) -> Option<String> + 'a;

const ANSWER: u64 = 1024 * 1024;
const SETTINGS: u64 = 1024 * 1024;
const PATIENCE: Duration = Duration::from_millis(1500);
/// More routes than this are counted, not kept.
const MAX_ROUTES: usize = 200;

/// A plain GET from a server on this computer. None unless it answers 200
/// with text within `PATIENCE`.
fn ask(addr: SocketAddr, path: &str) -> Option<String> {
    let until = Instant::now() + PATIENCE;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()?;
    s.set_write_timeout(Some(PATIENCE)).ok()?;
    // HTTP/1.0: the answer comes whole and the connection closes after it.
    let request =
        format!("GET {path} HTTP/1.0\r\nHost: localhost\r\nAccept: application/json\r\n\r\n");
    s.write_all(request.as_bytes()).ok()?;
    let mut answer = vec![];
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let left = until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())?;
        s.set_read_timeout(Some(left)).ok()?;
        match s.read(&mut buffer).ok()? {
            0 => break,
            n => answer.extend_from_slice(&buffer[..n]),
        }
        if answer.len() as u64 > ANSWER {
            return None;
        }
    }
    let answer = String::from_utf8(answer).ok()?;
    let (head, body) = answer.split_once("\r\n\r\n")?;
    (head.split_whitespace().nth(1) == Some("200")).then(|| body.to_string())
}

struct Host<'a> {
    /// "/" for the real machine; a folder made to look like one in tests.
    root: &'a Path,
}

impl Host<'_> {
    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }
    fn text(&self, path: &str) -> String {
        fs::read(self.at(path))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    /// Whether the program has a network of its own, as in a container.
    fn own_network(&self, pid: u32) -> bool {
        let ns = |who: &str| fs::read_link(self.at(&format!("/proc/{who}/ns/net"))).ok();
        matches!((ns("self"), ns(&pid.to_string())), (Some(a), Some(b)) if a != b)
    }

    /// Ports the program listens on, with an address to reach each. When its
    /// open files cannot be read, those of `usual` its account listens on.
    fn status_addresses(&self, p: &Program, container: bool, usual: &[u16]) -> Vec<SocketAddr> {
        let own: Option<BTreeSet<u64>> = fs::read_dir(self.at(&format!("/proc/{}/fd", p.pid)))
            .ok()
            .map(|fds| {
                fds.flatten()
                    .filter_map(|fd| {
                        fs::read_link(fd.path())
                            .ok()?
                            .to_str()?
                            .strip_prefix("socket:[")?
                            .strip_suffix(']')?
                            .parse()
                            .ok()
                    })
                    .collect()
            });
        let of = if container {
            format!("/proc/{}/net", p.pid)
        } else {
            "/proc/net".into()
        };
        let inside = if container {
            match self.container_address(p.pid) {
                Some(ip) => Some(ip),
                None => return vec![],
            }
        } else {
            None
        };
        let mut out: Vec<SocketAddr> = ["tcp", "tcp6"]
            .iter()
            .flat_map(|t| parse_proc_net(&self.text(&format!("{of}/{t}")), Protocol::Tcp))
            .filter(|(s, _)| s.listening())
            .filter(|(s, inode)| match &own {
                Some(own) => own.contains(inode),
                None => s.uid == p.uid && usual.contains(&s.local.port()),
            })
            .filter_map(|(s, _)| {
                let ip = s.local.ip().to_canonical();
                let port = s.local.port();
                match inside {
                    // Only what listens on every address of the container can
                    // be reached from outside it.
                    Some(address) => ip.is_unspecified().then(|| (address, port).into()),
                    None if ip.is_unspecified() => Some((Ipv4Addr::LOCALHOST, port).into()),
                    None => ip.is_loopback().then(|| (ip, port).into()),
                }
            })
            .collect();
        // The usual ports first, and never more than a few questions.
        out.sort_by_key(|a| (!usual.contains(&a.port()), a.port()));
        out.dedup();
        out.truncate(6);
        out
    }

    /// The address of a container on a bridge of this computer. Traffic to it
    /// stays here; on any other kind of network that is not certain, so there
    /// is none.
    fn container_address(&self, pid: u32) -> Option<IpAddr> {
        let trie = self.text(&format!("/proc/{pid}/net/fib_trie"));
        let mut last = None;
        let mut own: BTreeSet<Ipv4Addr> = BTreeSet::new();
        for line in trie.lines().map(str::trim) {
            if let Some(ip) = line.strip_prefix("|-- ") {
                last = ip.parse::<Ipv4Addr>().ok();
            } else if line == "/32 host LOCAL" {
                own.extend(last.filter(|ip| !ip.is_loopback()));
            }
        }
        let routes = self.text("/proc/net/route");
        own.into_iter()
            .find(|ip| on_local_bridge(&routes, *ip))
            .map(IpAddr::V4)
    }

    fn home(&self, uid: u32) -> Option<String> {
        self.text("/etc/passwd").lines().find_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.len() > 5 && f[2] == uid.to_string()).then(|| f[5].to_string())
        })
    }

    /// Reads a settings file the way the program itself sees the path.
    fn settings(&self, p: &Program, path: &str, container: bool) -> Result<String, String> {
        let link = |what: &str| fs::read_link(self.at(&format!("/proc/{}/{what}", p.pid))).ok();
        let full = if path.starts_with('/') {
            PathBuf::from(path)
        } else {
            link("cwd")
                .ok_or("the folder it was started in cannot be read")?
                .join(path)
        };
        let shown = full.display().to_string();
        let file = if container {
            self.at(&format!("/proc/{}/root{shown}", p.pid))
        } else {
            self.at(&shown)
        };
        // People link settings files; follow once, then open what is there.
        let file = if container {
            file
        } else {
            fs::canonicalize(&file).unwrap_or(file)
        };
        match read_file(&file, SETTINGS) {
            Ok(b) => Ok(String::from_utf8_lossy(&b).into_owned()),
            Err(_)
                if fs::symlink_metadata(&file)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                Err(format!("its settings file {shown} is not there"))
            }
            Err(_) => Err(format!("its settings file {shown} cannot be read")),
        }
    }
}

/// Whether an address belongs to a network that hangs directly off a container
/// bridge, by /proc/net/route.
fn on_local_bridge(routes: &str, ip: Ipv4Addr) -> bool {
    // The kernel prints these addresses in the machine's own byte order.
    let hex = |h: &str| {
        u32::from_str_radix(h, 16)
            .ok()
            .map(|v| u32::from_be_bytes(v.to_ne_bytes()))
    };
    routes.lines().skip(1).any(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 8 {
            return false;
        }
        let bridge = ["docker", "br-", "podman", "cni"]
            .iter()
            .any(|b| f[0].starts_with(b));
        let (Some(net), Some(gateway), Some(mask)) = (hex(f[1]), hex(f[2]), hex(f[7])) else {
            return false;
        };
        bridge && gateway == 0 && mask != 0 && u32::from(ip) & mask == net
    })
}

/// cloudflared's own ports for its status address, since 2024.
const CLOUDFLARED: [u16; 5] = [20241, 20242, 20243, 20244, 20245];
const NGROK: [u16; 3] = [4040, 4041, 4042];

type Answer = Result<Vec<Route>, String>;

fn cloudflared(h: &Host, p: &Program, container: bool) -> Answer {
    let set =
        option(&p.args, &["--metrics"]).and_then(|m| m.rsplit(':').next()?.parse::<u16>().ok());
    let usual: Vec<u16> = set.into_iter().chain(CLOUDFLARED).collect();
    for addr in h.status_addresses(p, container, &usual) {
        let Some(answer) = ask(addr, "/config") else {
            continue;
        };
        let name = ask(addr, "/quicktunnel").and_then(|a| parse_quick_tunnel(&a));
        if let Some(routes) = parse_cloudflared_status(&answer, name.as_deref()) {
            return Ok(routes);
        }
    }
    let said = from_command_line("cloudflared", &p.args);
    if !said.is_empty() {
        return Ok(said);
    }
    let read = |text: Result<String, String>, path: &str| {
        text.and_then(|t| {
            parse_cloudflared_file(&t)
                .filter(|r| !r.is_empty())
                .ok_or(format!(
                    "its settings file {path} names no address in a form Bigman reads"
                ))
        })
    };
    if let Some(path) = option(&p.args, &["--config"]) {
        return read(h.settings(p, path, container), path);
    }
    // With a token the routes are kept at Cloudflare, and no file has them.
    let token = option(&p.args, &["--token", "--token-file"]).is_some();
    if !token {
        let home = h.home(p.uid).unwrap_or_else(|| "/root".into());
        let home = home.trim_end_matches('/');
        for folder in [
            format!("{home}/.cloudflared"),
            format!("{home}/.cloudflare-warp"),
            format!("{home}/cloudflare-warp"),
            "/etc/cloudflared".into(),
            "/usr/local/etc/cloudflared".into(),
        ] {
            for name in ["config.yml", "config.yaml"] {
                let path = format!("{folder}/{name}");
                if let Ok(text) = h.settings(p, &path, container) {
                    return read(Ok(text), &path);
                }
            }
        }
    }
    Err(if container {
        "its status address is not reachable from outside its container, and its routes may be set in Cloudflare's dashboard".into()
    } else {
        "it did not answer on its status address, and its routes may be set in Cloudflare's dashboard".into()
    })
}

fn ngrok(h: &Host, p: &Program, container: bool) -> Answer {
    for addr in h.status_addresses(p, container, &NGROK) {
        if let Some(routes) = ask(addr, "/api/tunnels").and_then(|a| parse_ngrok(&a)) {
            return Ok(routes);
        }
    }
    let said = from_command_line("ngrok", &p.args);
    if said.is_empty() {
        return Err("it did not answer on its status address".into());
    }
    Ok(said)
}

fn frpc(h: &Host, p: &Program, container: bool) -> Answer {
    let path = option(&p.args, &["-c", "--config"]).unwrap_or("./frpc.ini");
    parse_frpc(&h.settings(p, path, container)?).ok_or(format!(
        "its settings file {path} is not in a form Bigman reads"
    ))
}

/// What one running program publishes, or None when it is none of the tools.
fn one(h: &Host, p: &Program, run: &Run) -> Option<Outside> {
    let tool = identify(&p.comm, p.exe.as_deref(), &p.args)?;
    let container = h.own_network(p.pid);
    let mut out = Outside {
        tool: tool.id.into(),
        pid: p.pid,
        uid: p.uid,
        program: p.exe.clone(),
        container,
        ..Default::default()
    };
    let read = match tool.id {
        "cloudflared" => cloudflared(h, p, container),
        "ngrok" => ngrok(h, p, container),
        "frpc" => frpc(h, p, container),
        "tailscale" if container => {
            Err("Tailscale runs in a container, and what it shares can only be asked there".into())
        }
        "tailscale" => {
            out.ssh =
                run("tailscale", &["debug", "prefs"]).is_some_and(|t| parse_tailscale_ssh(&t));
            run("tailscale", &["serve", "status", "--json"])
                .and_then(|t| parse_tailscale(&t))
                .ok_or("`tailscale serve status --json` gave no answer".to_string())
        }
        id => {
            let said = from_command_line(id, &p.args);
            if said.is_empty() && tool.kind == super::Kind::Tunnel {
                Err("Bigman knows this program and not where it says what it publishes".into())
            } else {
                Ok(said)
            }
        }
    };
    match read {
        Ok(mut routes) => {
            routes.sort();
            routes.dedup();
            routes.truncate(MAX_ROUTES);
            out.routes = routes;
        }
        Err(why) => out.unread = Some(why),
    }
    Some(out)
}

/// Every tool that runs, with its routes. Processes of one tool and account
/// that publish the same are one row.
pub fn gather(root: &Path, programs: &[Program], run: &Run) -> Vec<Outside> {
    let h = Host { root };
    let mut out: Vec<Outside> = vec![];
    for found in programs.iter().filter_map(|p| one(&h, p, run)) {
        let same = out.iter().any(|o| {
            o.tool == found.tool
                && (o.uid, o.container, &o.routes, &o.unread, o.ssh)
                    == (
                        found.uid,
                        found.container,
                        &found.routes,
                        &found.unread,
                        found.ssh,
                    )
        });
        if !same {
            out.push(found);
        }
    }
    out
}

/// A program as `/proc` has it, with its command line, for callers that have
/// not read one.
pub fn program(root: &Path, pid: u32, comm: &str, exe: Option<&str>) -> Program {
    let dir = root.join(format!("proc/{pid}"));
    Program {
        pid,
        uid: fs::metadata(&dir).map(|m| m.uid()).unwrap_or(u32::MAX),
        comm: comm.into(),
        exe: exe.map(String::from),
        args: fs::read(dir.join("cmdline"))
            .unwrap_or_default()
            .split(|b| *b == 0)
            .filter(|a| !a.is_empty())
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect(),
    }
}
