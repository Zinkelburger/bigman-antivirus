//! What developers bring onto a computer besides its packages: editor and
//! browser extensions, AI skills and plugins, MCP servers, tools installed with
//! npm, pip, pipx, uv and cargo, and what the lockfiles of your projects name.
//! The distribution's own package list has none of it.
//!
//! It answers one question fast: when a package or an extension turns out to
//! be bad, is it here, which version, and where? Everything is read from files
//! the tools keep; nothing is run and nothing leaves the computer.
//!
//! MCP settings hold tokens in `env`, `headers`, addresses and arguments. Only
//! the server's name, the package it starts and its host name are taken.
use crate::{
    checks::{changes, lockfile, skills},
    model::{SkipReason, Skipped},
    runner::Cancel,
    store::read_file,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

const FILE: u64 = 32 * 1024 * 1024;
/// Folders looked into for lockfiles in one project, so that a very large one
/// does not keep the others from being read.
const MAX_FOLDERS: usize = 10_000;
const MAX_LOCKFILES: usize = 2_000;
/// How far below a project folder a lockfile is looked for.
const DEPTH: usize = 6;
/// Places kept for one item; the rest are counted.
const MAX_PLACES: usize = 10;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    EditorExtension,
    BrowserExtension,
    AiSkill,
    McpServer,
    /// A tool or library installed for you, outside any project.
    InstalledPackage,
    /// Named by a project's lockfile, installed or not.
    ProjectPackage,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::EditorExtension => "Editor extensions",
            Kind::BrowserExtension => "Browser extensions",
            Kind::AiSkill => "AI skills and plugins",
            Kind::McpServer => "MCP servers",
            Kind::InstalledPackage => "Installed with npm, pip, pipx, uv or cargo",
            Kind::ProjectPackage => "In your projects' lockfiles",
        }
    }
}

/// Registries, by the names the OSV schema gives them.
pub const NPM: &str = "npm";
pub const PYPI: &str = "PyPI";
pub const CRATES: &str = "crates.io";
pub const VSCODE: &str = "VSCode";

#[derive(Debug, Clone, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Item {
    pub kind: Kind,
    /// The registry, when it came from one that Bigman can name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ecosystem: Option<&'static str>,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The name people know, when it differs, or what an MCP server starts.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Files and folders it is in, at most ten.
    pub places: Vec<String>,
    /// How many places there are in all.
    pub found_in: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Inventory {
    pub items: Vec<Item>,
    /// What was not read, and why.
    pub not_read: Vec<Skipped>,
}

type Key = (Kind, Option<&'static str>, String, String);

#[derive(Default)]
struct Found {
    items: BTreeMap<Key, (String, BTreeSet<String>)>,
    not_read: Vec<Skipped>,
}

impl Found {
    fn add(
        &mut self,
        kind: Kind,
        eco: Option<&'static str>,
        name: &str,
        version: &str,
        about: &str,
        place: &Path,
    ) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let clean = |s: &str| crate::model::clean(s).replace('\n', " ");
        let e = self
            .items
            .entry((kind, eco, clean(name), clean(version.trim())))
            .or_default();
        if e.0.is_empty() {
            e.0 = clean(about);
        }
        e.1.insert(place.display().to_string());
    }
    fn list(self) -> Vec<Item> {
        self.items
            .into_iter()
            .map(|((kind, ecosystem, name, version), (about, places))| Item {
                kind,
                ecosystem,
                name,
                version,
                about,
                found_in: places.len(),
                places: places.into_iter().take(MAX_PLACES).collect(),
            })
            .collect()
    }
    fn skip(&mut self, what: impl Into<String>, why: SkipReason, detail: impl Into<String>) {
        self.not_read.push(Skipped {
            what: what.into(),
            why,
            detail: detail.into(),
        });
    }
}

fn text(path: &Path) -> Option<String> {
    Some(String::from_utf8_lossy(&read_file(path, FILE).ok()?).into_owned())
}

/// JSON, with the comments editors allow in it.
fn json(path: &Path) -> Option<Value> {
    json_text(&text(path)?)
}

fn json_text(t: &str) -> Option<Value> {
    serde_json::from_str(t)
        .or_else(|_| serde_json::from_str(&crate::checks::repo::strip_jsonc(t)))
        .ok()
}

pub(super) fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

// --- Editors and browsers -------------------------------------------------------------

fn editors(home: &Path, f: &mut Found) {
    for (folder, id, version) in changes::editor_extensions(home) {
        f.add(
            Kind::EditorExtension,
            Some(VSCODE),
            &id,
            &version,
            "",
            &folder,
        );
    }
}

/// Where browsers built on Chromium keep their profiles, under your home.
const CHROMIUM: [&str; 10] = [
    ".config/google-chrome",
    ".config/google-chrome-beta",
    ".config/chromium",
    ".config/BraveSoftware/Brave-Browser",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    ".var/app/com.google.Chrome/config/google-chrome",
    ".var/app/org.chromium.Chromium/config/chromium",
    ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
];
const FIREFOX: [&str; 4] = [
    ".mozilla/firefox",
    ".config/mozilla/firefox",
    ".var/app/org.mozilla.firefox/.mozilla/firefox",
    ".librewolf",
];

fn browsers(home: &Path, f: &mut Found) {
    for profile in CHROMIUM.iter().flat_map(|b| folders(&home.join(b))) {
        for ext in folders(&profile.join("Extensions")) {
            let id = ext
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            for version in folders(&ext) {
                let Some(m) = json(&version.join("manifest.json")) else {
                    continue;
                };
                f.add(
                    Kind::BrowserExtension,
                    None,
                    &id,
                    str_of(&m, "version"),
                    &chromium_name(&m, &version),
                    &version,
                );
            }
        }
    }
    for profile in FIREFOX.iter().flat_map(|b| folders(&home.join(b))) {
        let file = profile.join("extensions.json");
        let Some(v) = json(&file) else { continue };
        for a in v
            .get("addons")
            .and_then(|a| a.as_array())
            .into_iter()
            .flatten()
        {
            // What Firefox ships itself is not something you installed.
            if str_of(a, "type") != "extension"
                || str_of(a, "location").starts_with("app-")
                    && str_of(a, "location") != "app-profile"
            {
                continue;
            }
            let name = a
                .pointer("/defaultLocale/name")
                .and_then(|n| n.as_str())
                .unwrap_or("");
            f.add(
                Kind::BrowserExtension,
                None,
                str_of(a, "id"),
                str_of(a, "version"),
                name,
                &file,
            );
        }
    }
}

/// An extension's name, looked up in its default language when the manifest
/// only names a message.
fn chromium_name(manifest: &Value, dir: &Path) -> String {
    let name = str_of(manifest, "name");
    let Some(key) = name
        .strip_prefix("__MSG_")
        .and_then(|n| n.strip_suffix("__"))
    else {
        return name.into();
    };
    let locale = str_of(manifest, "default_locale");
    if locale.contains(['/', '.']) {
        return String::new();
    }
    json(&dir.join("_locales").join(locale).join("messages.json"))
        .and_then(|m| {
            m.as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| str_of(v, "message").to_string())
        })
        .unwrap_or_default()
}

// --- AI tools ---------------------------------------------------------------------------

fn ai(places: &skills::Places, f: &mut Found) {
    for u in skills::discover(places) {
        let folder = u
            .root
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // An npm plugin is a package, and can be on a list of bad ones.
        if u.kind == skills::Kind::NpmPlugin {
            if let Some((name, version)) = u.source.as_deref().map(npm_spec) {
                let installed =
                    json(&u.root.join("package.json")).map(|p| str_of(&p, "version").to_string());
                f.add(
                    Kind::AiSkill,
                    Some(NPM),
                    name,
                    installed.as_deref().unwrap_or(version),
                    "",
                    &u.root,
                );
            }
            continue;
        }
        let name = u.source.clone().unwrap_or(folder);
        let version = [
            ".claude-plugin/plugin.json",
            ".codex-plugin/plugin.json",
            "package.json",
        ]
        .iter()
        .find_map(|m| json(&u.root.join(m)))
        .map(|m| str_of(&m, "version").to_string())
        .unwrap_or_default();
        f.add(Kind::AiSkill, None, &name, &version, "", &u.root);
    }
}

/// `name@version` of an npm package, the version empty when there is none.
fn npm_spec(spec: &str) -> (&str, &str) {
    match spec.get(1..).and_then(|s| s.rfind('@')) {
        Some(at) => (&spec[..at + 1], &spec[at + 2..]),
        None => (spec, ""),
    }
}

/// Files with MCP servers, under your home, and the key they are under.
const MCP: [(&str, &str); 14] = [
    (".claude.json", "mcpServers"),
    (".claude/settings.json", "mcpServers"),
    (".config/Claude/claude_desktop_config.json", "mcpServers"),
    (".cursor/mcp.json", "mcpServers"),
    (".codeium/windsurf/mcp_config.json", "mcpServers"),
    (".gemini/settings.json", "mcpServers"),
    (".config/Code/User/mcp.json", "servers"),
    (".config/Code - Insiders/User/mcp.json", "servers"),
    (".config/VSCodium/User/mcp.json", "servers"),
    (".copilot/mcp-config.json", "mcpServers"),
    (".config/zed/settings.json", "context_servers"),
    (".config/opencode/opencode.json", "mcp"),
    (".config/opencode/opencode.jsonc", "mcp"),
    (".continue/config.json", "mcpServers"),
];

/// The MCP servers each settings file under your home names, with their entries
/// as written. `read` gives a file's text, or nothing to leave it out.
pub(super) fn mcp_settings(
    home: &Path,
    mut read: impl FnMut(&Path) -> Option<String>,
) -> Vec<(PathBuf, Vec<(String, Value)>)> {
    let named = |list: Option<&Value>| -> Vec<(String, Value)> {
        list.and_then(|l| l.as_object())
            .into_iter()
            .flatten()
            .map(|(name, s)| (name.clone(), s.clone()))
            .collect()
    };
    let mut out = vec![];
    for (file, key) in MCP {
        let path = home.join(file);
        let Some(v) = read(&path).and_then(|t| json_text(&t)) else {
            continue;
        };
        let mut servers = named(v.get(key));
        // Claude Code also keeps servers by project.
        let projects = v.get("projects").and_then(|p| p.as_object());
        for (_, project) in projects.into_iter().flatten() {
            servers.extend(named(project.get(key)));
        }
        out.push((path, servers));
    }
    let path = home.join(".codex/config.toml");
    if let Some(t) = read(&path).and_then(|t| t.parse::<toml::Table>().ok()) {
        let list = t
            .get("mcp_servers")
            .and_then(|m| serde_json::to_value(m).ok());
        out.push((path, named(list.as_ref())));
    }
    out
}

fn mcp(home: &Path, f: &mut Found) {
    for (path, servers) in mcp_settings(home, text) {
        for (name, s) in &servers {
            server(name, s, &path, f);
        }
    }
}

fn server(name: &str, s: &Value, path: &Path, f: &mut Found) {
    // A command is a string with `args`, one list, or a map of its own (Zed).
    let command = s.get("command");
    let mut words: Vec<&str> = match command {
        Some(Value::String(c)) => vec![c],
        Some(Value::Array(a)) => a.iter().filter_map(|w| w.as_str()).collect(),
        Some(Value::Object(o)) => o.get("path").and_then(|p| p.as_str()).into_iter().collect(),
        _ => vec![],
    };
    let args = s
        .get("args")
        .or_else(|| command.and_then(|c| c.get("args")));
    words.extend(
        args.and_then(|a| a.as_array())
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str()),
    );
    let url = ["url", "serverUrl", "httpUrl"]
        .iter()
        .map(|k| str_of(s, k))
        .find(|u| !u.is_empty());
    if let Some(host) = url.and_then(|u| url::Url::parse(u).ok()?.host_str().map(String::from)) {
        return f.add(
            Kind::McpServer,
            None,
            name,
            "",
            &format!("connects to {host}"),
            path,
        );
    }
    match package_of(&words) {
        Some((eco, package, version)) => f.add(
            Kind::McpServer,
            Some(eco),
            &package,
            &version,
            &format!("the MCP server \"{name}\""),
            path,
        ),
        None => {
            let program = words
                .first()
                .map_or("", |w| w.rsplit('/').next().unwrap_or(w));
            f.add(
                Kind::McpServer,
                None,
                name,
                "",
                &format!("starts {program}"),
                path,
            );
        }
    }
}

/// The registry package a command downloads and runs: `npx -y name@1`,
/// `uvx name==1`, `pipx run name`. Nothing else of the command is returned.
pub fn package_of(words: &[&str]) -> Option<(&'static str, String, String)> {
    let program = words.first()?.rsplit('/').next()?;
    let mut rest = words[1..].iter().copied();
    let eco = match program {
        "npx" | "bunx" | "pnpx" => NPM,
        "uvx" => PYPI,
        "npm" | "pnpm" | "yarn" | "bun" => {
            rest.next().filter(|w| ["exec", "x", "dlx"].contains(w))?;
            NPM
        }
        "pipx" => {
            rest.next().filter(|w| *w == "run")?;
            PYPI
        }
        "uv" => {
            (rest.next() == Some("tool") && rest.next() == Some("run")).then_some(())?;
            PYPI
        }
        _ => return None,
    };
    let mut package = None;
    while let Some(w) = rest.next() {
        if let Some(p) = ["--package=", "--from=", "--spec="]
            .iter()
            .find_map(|o| w.strip_prefix(o))
        {
            package = Some(p);
            break;
        }
        match w {
            "-p" | "--package" | "--from" | "--spec" if !(program == "uvx" && w == "-p") => {
                package = rest.next();
                break;
            }
            // Options of these runners that take a value.
            "-p" | "--python" | "--with" | "--index-url" | "--registry" | "-c" | "--cache" => {
                rest.next();
            }
            w if w.starts_with('-') => {}
            w => {
                package = Some(w);
                break;
            }
        }
    }
    let package = package?;
    // A folder, an archive or a repository is not from the registry.
    if package.starts_with(['.', '/', '~']) || package.contains("://") || package.contains("git+") {
        return None;
    }
    let (name, version) = if eco == NPM {
        let (n, v) = npm_spec(package);
        if n.contains('/') && !n.starts_with('@') {
            return None; // owner/repo on GitHub
        }
        (n.to_string(), v)
    } else {
        let (n, v) = package
            .split_once("==")
            .or_else(|| package.split_once('@'))
            .unwrap_or((package, ""));
        (python_name(n.split('[').next().unwrap_or(n)), v)
    };
    let version = if version == "latest" { "" } else { version };
    Some((eco, name, version.to_string()))
}

/// PyPI treats `My_Package`, `my.package` and `my-package` as one name.
pub fn python_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if matches!(c, '-' | '_' | '.') {
            if !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

// --- Installed packages ---------------------------------------------------------------

/// Folders that match a path with `*` for whole names.
fn expand(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut at = vec![root.to_path_buf()];
    for part in pattern.split('/').filter(|p| !p.is_empty()) {
        at = at
            .into_iter()
            .flat_map(|p| match part.split_once('*') {
                None => vec![p.join(part)],
                Some((before, after)) => folders(&p)
                    .into_iter()
                    .filter(|c| {
                        let n = c.file_name().unwrap_or_default().to_string_lossy();
                        n.len() >= before.len() + after.len()
                            && n.starts_with(before)
                            && n.ends_with(after)
                    })
                    .collect(),
            })
            .filter(|p| p.is_dir())
            .collect();
    }
    at
}

/// Global package folders of npm and pnpm; the first five are under your home.
const NODE: [&str; 9] = [
    ".npm-global/lib/node_modules",
    ".local/lib/node_modules",
    ".nvm/versions/node/*/lib/node_modules",
    ".local/share/mise/installs/node/*/lib/node_modules",
    ".local/share/pnpm/global/*/node_modules",
    ".local/share/fnm/node-versions/*/installation/lib/node_modules",
    ".volta/tools/image/packages/*/lib/node_modules",
    ".bun/install/global/node_modules",
    ".asdf/installs/nodejs/*/lib/node_modules",
];
const PYTHON: [&str; 5] = [
    ".local/lib/python*/site-packages",
    ".local/share/pipx/venvs/*/lib/python*/site-packages",
    ".local/pipx/venvs/*/lib/python*/site-packages",
    ".local/share/uv/tools/*/lib/python*/site-packages",
    ".local/share/mise/installs/python/*/lib/python*/site-packages",
];

fn installed(home: &Path, system: &Path, f: &mut Found) {
    let node = NODE
        .iter()
        .flat_map(|p| expand(home, p))
        .chain(expand(system, "usr/local/lib/node_modules"));
    for modules in node {
        for dir in folders(&modules) {
            let scoped = dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('@'));
            for package in if scoped { folders(&dir) } else { vec![dir] } {
                if let Some(p) = json(&package.join("package.json")) {
                    f.add(
                        Kind::InstalledPackage,
                        Some(NPM),
                        str_of(&p, "name"),
                        str_of(&p, "version"),
                        "",
                        &package,
                    );
                }
            }
        }
    }
    let python = PYTHON
        .iter()
        .flat_map(|p| expand(home, p))
        .chain(expand(system, "usr/local/lib/python*/site-packages"))
        .chain(expand(system, "usr/local/lib/python*/dist-packages"));
    for site in python {
        for dir in folders(&site) {
            let name = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let Some((name, version)) = name
                .strip_suffix(".dist-info")
                .and_then(|n| n.rsplit_once('-'))
            else {
                continue;
            };
            f.add(
                Kind::InstalledPackage,
                Some(PYPI),
                &python_name(name),
                version,
                "",
                &site,
            );
        }
    }
    let path = home.join(".cargo/.crates.toml");
    if let Some(t) = text(&path).and_then(|t| t.parse::<toml::Table>().ok()) {
        // "ripgrep 14.1.0 (registry+https://github.com/rust-lang/crates.io-index)"
        for key in t
            .get("v1")
            .and_then(|v| v.as_table())
            .into_iter()
            .flat_map(|t| t.keys())
        {
            let mut words = key.split(' ');
            let (Some(name), Some(version)) = (words.next(), words.next()) else {
                continue;
            };
            let eco = key.contains("crates.io").then_some(CRATES);
            f.add(Kind::InstalledPackage, eco, name, version, "", &path);
        }
    }
}

// --- Projects ---------------------------------------------------------------------------

/// Not looked into, as are hidden folders: what a project downloaded or built.
pub(super) const PRUNED: [&str; 7] = [
    "node_modules",
    "target",
    "venv",
    "__pycache__",
    "dist",
    "build",
    "vendor",
];

/// Python lockfiles name packages the way Cargo's does.
fn python_lock(text: &str) -> Option<Vec<(String, String)>> {
    let t: toml::Table = text.parse().ok()?;
    Some(
        t.get("package")?
            .as_array()?
            .iter()
            .filter_map(|p| {
                let get = |k: &str| p.get(k).and_then(|v| v.as_str());
                // The project itself, and folders and repositories, are not from PyPI.
                let own = p.get("source").and_then(|s| s.as_table()).is_some_and(|s| {
                    ["editable", "virtual", "directory", "path", "git"]
                        .iter()
                        .any(|k| s.contains_key(*k))
                        || s.get("type")
                            .and_then(|t| t.as_str())
                            .is_some_and(|t| t == "git" || t == "directory")
                });
                (!own).then_some(())?;
                Some((python_name(get("name")?), get("version")?.to_string()))
            })
            .collect(),
    )
}

/// The exact versions a requirements file pins.
fn requirements(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let l = l.split(['#', ';']).next()?.trim();
            let (name, version) = l.split_once("==")?;
            let name = name.split('[').next()?.trim();
            let version = version
                .trim_start_matches('=')
                .split([' ', ',', '\\'])
                .next()?
                .trim();
            (!name.is_empty()
                && !name.starts_with('-')
                && !name.contains([' ', '/', '<', '>', '~', '!'])
                && !version.is_empty())
            .then(|| (python_name(name), version.to_string()))
        })
        .collect()
}

fn projects(roots: &[PathBuf], stop: &Cancel, f: &mut Found) {
    let mut read = 0;
    // A lockfile may also lie in the folder that holds the projects.
    let each = roots.iter().flat_map(|r| {
        std::iter::once((r.clone(), 1)).chain(folders(r).into_iter().map(|p| (p, DEPTH)))
    });
    for (project, depth) in each {
        let hidden = |n: &std::ffi::OsStr| n.to_string_lossy().starts_with('.');
        if depth > 1 && project.file_name().is_some_and(hidden) {
            continue;
        }
        let mut looked = 0;
        let mut walk = walkdir::WalkDir::new(&project)
            .max_depth(depth)
            .follow_links(false)
            .into_iter();
        while let Some(next) = walk.next() {
            if stop.load(Ordering::Relaxed) {
                return f.skip(
                    "Project folders",
                    SkipReason::Cancelled,
                    "Stopped before all were read.",
                );
            }
            if read >= MAX_LOCKFILES {
                return f.skip(
                    "Some project folders",
                    SkipReason::LimitReached,
                    format!(
                        "Reading stopped in {} after {read} lockfiles.",
                        project.display()
                    ),
                );
            }
            let Ok(e) = next else { continue };
            let name = e.file_name().to_string_lossy();
            if e.file_type().is_dir() {
                looked += 1;
                if e.depth() > 0 && (name.starts_with('.') || PRUNED.contains(&name.as_ref())) {
                    walk.skip_current_dir();
                }
                if looked > MAX_FOLDERS {
                    f.skip(
                        project.display().to_string(),
                        SkipReason::LimitReached,
                        format!("It has more than {MAX_FOLDERS} folders; lockfiles in the rest were not read."),
                    );
                    break;
                }
                continue;
            }
            if !e.file_type().is_file() {
                continue;
            }
            let path = e.path();
            if !is_lockfile(path) {
                continue;
            }
            read += 1;
            read_lockfile(path, f);
        }
    }
}

fn is_lockfile(path: &Path) -> bool {
    lockfile::format_of(path).is_some()
        || path
            .file_name()
            .is_some_and(|n| n == "uv.lock" || n == "poetry.lock" || n == "requirements.txt")
}

/// The lockfiles directly in a folder.
pub fn lockfiles_in(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_lockfile(p) && p.is_file())
        .collect();
    out.sort();
    out.into_iter()
}

/// The registry packages one lockfile or requirements file names.
pub fn named_in(path: &Path) -> Vec<Item> {
    let mut f = Found::default();
    read_lockfile(path, &mut f);
    f.list()
}

fn read_lockfile(path: &Path, f: &mut Found) {
    let Some(t) = text(path) else {
        return f.skip(
            path.display().to_string(),
            SkipReason::Unreadable,
            "The file could not be read.",
        );
    };
    let mut add = |eco, name: &str, version: &str| {
        f.add(Kind::ProjectPackage, Some(eco), name, version, "", path)
    };
    if let Some(format) = lockfile::format_of(path) {
        let eco = if format == lockfile::Format::Cargo {
            CRATES
        } else {
            NPM
        };
        match lockfile::parse(format, &t) {
            Ok(list) => list
                .iter()
                .filter(|p| lockfile::from_registry(format, p))
                .for_each(|p| add(eco, &p.name, &p.version)),
            Err(e) => f.skip(
                path.display().to_string(),
                SkipReason::Failed,
                format!("{e:#}"),
            ),
        }
    } else if path.extension().is_some_and(|e| e == "lock") {
        match python_lock(&t) {
            Some(list) => list.iter().for_each(|(n, v)| add(PYPI, n, v)),
            None => f.skip(
                path.display().to_string(),
                SkipReason::Failed,
                "It is not in the form uv and poetry write.",
            ),
        }
    } else {
        requirements(&t).iter().for_each(|(n, v)| add(PYPI, n, v));
    }
}

/// Notices that something was installed, without reading what: the size and
/// time of each lockfile, of npm's own note in `node_modules`, and of the
/// folders the tools install into. The projects are walked for lockfiles once
/// an hour, and a project that appeared or whose folder changed at once.
#[derive(Default)]
pub struct Watch {
    projects: BTreeMap<PathBuf, (std::time::SystemTime, Vec<PathBuf>)>,
    walk_after: Option<std::time::Instant>,
}

impl Watch {
    pub fn stamp(&mut self, w: &Where, stop: &Cancel) -> String {
        use std::os::unix::fs::MetadataExt;
        let again = self
            .walk_after
            .is_none_or(|t| t <= std::time::Instant::now());
        if again {
            self.projects.clear();
            self.walk_after =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(3_600));
        }
        let mut is = BTreeMap::new();
        for p in w.projects.iter().flat_map(|r| folders(r)) {
            let changed = fs::metadata(&p).and_then(|m| m.modified());
            let Ok(changed) = changed else { continue };
            let kept = self.projects.remove(&p).filter(|(at, _)| *at == changed);
            is.insert(
                p.clone(),
                kept.unwrap_or_else(|| (changed, lockfiles_below(&p, stop))),
            );
        }
        self.projects = is;
        let home = &w.places.home;
        let tools = NODE
            .iter()
            .chain(&PYTHON)
            .flat_map(|p| expand(home, p))
            .chain([home.join(".cargo/.crates.toml")])
            .chain(changes::EDITOR_EXTENSIONS.iter().map(|e| home.join(e)))
            .chain(expand(&w.system, "usr/local/lib/node_modules"))
            .chain(expand(&w.system, "usr/local/lib/python*/site-packages"))
            .chain(expand(&w.system, "usr/local/lib/python*/dist-packages"));
        let mut seen = String::new();
        for path in self
            .projects
            .values()
            .flat_map(|(_, l)| l)
            .cloned()
            .chain(tools)
        {
            if let Ok(m) = fs::metadata(&path) {
                seen.push_str(&format!(
                    "{}\0{}:{}.{}\n",
                    path.display(),
                    m.size(),
                    m.mtime(),
                    m.mtime_nsec()
                ));
            }
        }
        crate::store::digest(seen.as_bytes())
    }
}

/// The lockfiles of one project, and where npm would note what it installed.
fn lockfiles_below(project: &Path, stop: &Cancel) -> Vec<PathBuf> {
    let mut out = vec![];
    let walk = walkdir::WalkDir::new(project)
        .max_depth(DEPTH)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.file_type().is_dir() && (name.starts_with('.') || PRUNED.contains(&name.as_ref())))
        });
    for e in walk.take(MAX_FOLDERS * 10).flatten() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if e.file_type().is_file() {
            if is_lockfile(e.path()) {
                out.push(e.path().into());
            } else if e.file_name() == "package.json" {
                out.push(e.path().with_file_name("node_modules/.package-lock.json"));
            }
        }
    }
    out
}

/// Where to look: the real computer, or folders made to look like one.
pub struct Where {
    pub places: skills::Places,
    /// "/" except in tests.
    pub system: PathBuf,
    pub projects: Vec<PathBuf>,
}

impl Where {
    pub fn current() -> Where {
        Where {
            places: skills::Places::current(),
            system: "/".into(),
            projects: crate::sources::projects::roots(),
        }
    }
}

pub fn take(w: &Where, stop: &Cancel) -> Inventory {
    let mut f = Found::default();
    let home = &w.places.home;
    editors(home, &mut f);
    browsers(home, &mut f);
    ai(&w.places, &mut f);
    mcp(home, &mut f);
    installed(home, &w.system, &mut f);
    projects(&w.projects, stop, &mut f);
    let not_read = std::mem::take(&mut f.not_read);
    Inventory {
        items: f.list(),
        not_read,
    }
}

impl Inventory {
    /// The items a query names: `lodash`, `lodash@4.17.21`, `@scope/name@1`.
    /// The whole name has to match, without regard to case; an item whose
    /// version is not known matches any version.
    pub fn find(&self, query: &str) -> Vec<&Item> {
        let (name, version) = npm_spec(query.trim());
        let version = version.trim_start_matches(['v', '=']);
        let python = python_name(name);
        self.items
            .iter()
            .filter(|i| {
                i.name.eq_ignore_ascii_case(name)
                    || i.about.eq_ignore_ascii_case(name)
                    || i.ecosystem == Some(PYPI) && i.name == python
            })
            .filter(|i| version.is_empty() || i.version.is_empty() || i.version == version)
            .collect()
    }

    /// The list for a person: by kind, projects' packages only counted unless
    /// something is looked for.
    pub fn text(&self, find: Option<&str>) -> String {
        let shown: Vec<&Item> = match find {
            Some(q) => self.find(q),
            None => self.items.iter().collect(),
        };
        let mut out = String::new();
        if let (Some(q), true) = (find, shown.is_empty()) {
            out.push_str(&format!("{q} is not in what Bigman read.\n"));
        }
        let mut kind = None;
        for i in &shown {
            if kind != Some(i.kind) {
                kind = Some(i.kind);
                let n = shown.iter().filter(|o| o.kind == i.kind).count();
                out.push_str(&format!("\n{} ({n})\n", i.kind.label()));
                if i.kind == Kind::ProjectPackage && find.is_none() {
                    out.push_str(
                        "  Not listed one by one: use --find NAME, --json or --cyclonedx.\n",
                    );
                }
            }
            if i.kind == Kind::ProjectPackage && find.is_none() {
                continue;
            }
            out.push_str(&format!("  {}", i.name));
            for part in [&i.version, &i.about] {
                if !part.is_empty() {
                    out.push_str(&format!("  {part}"));
                }
            }
            out.push('\n');
            if find.is_some() {
                for p in &i.places {
                    out.push_str(&format!("      {p}\n"));
                }
                if i.found_in > i.places.len() {
                    out.push_str(&format!("      and {} more\n", i.found_in - i.places.len()));
                }
            }
        }
        if !self.not_read.is_empty() {
            out.push_str("\nNot read\n");
            for s in self.not_read.iter().take(20) {
                out.push_str(&format!("  {}: {}\n", s.what, s.detail));
            }
            if self.not_read.len() > 20 {
                out.push_str(&format!("  and {} more\n", self.not_read.len() - 20));
            }
        }
        out
    }

    /// CycloneDX 1.6, which vulnerability scanners and asset lists import.
    pub fn cyclonedx(&self) -> Value {
        let components: Vec<Value> = self
            .items
            .iter()
            .map(|i| {
                let mut c = serde_json::json!({
                    "type": if i.kind == Kind::ProjectPackage { "library" } else { "application" },
                    "name": i.name,
                    "properties": [{"name": "bigman:kind", "value": i.kind}],
                });
                if !i.version.is_empty() {
                    c["version"] = i.version.clone().into();
                }
                if let Some(p) = purl(i) {
                    c["purl"] = p.clone().into();
                }
                c
            })
            .collect();
        serde_json::json!({
            "bomFormat": "CycloneDX",
            "specVersion": "1.6",
            "version": 1,
            "metadata": {"tools": {"components": [{"type": "application", "name": "bigman", "version": env!("CARGO_PKG_VERSION")}]}},
            "components": components,
        })
    }
}

/// A package address, for the registries that have an agreed form.
fn purl(i: &Item) -> Option<String> {
    let kind = match i.ecosystem? {
        NPM => "npm",
        PYPI => "pypi",
        CRATES => "cargo",
        _ => return None,
    };
    let version = if i.version.is_empty() {
        String::new()
    } else {
        format!("@{}", i.version.replace('+', "%2B"))
    };
    Some(format!(
        "pkg:{kind}/{}{version}",
        i.name.replace('@', "%40")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(tempfile::TempDir);
    impl Fake {
        fn new() -> Fake {
            Fake(tempfile::tempdir().unwrap())
        }
        fn write(&self, path: &str, text: &str) -> &Fake {
            let p = self.0.path().join(path);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
            self
        }
        fn take(&self) -> Inventory {
            let home = self.0.path().join("home");
            take(
                &Where {
                    places: skills::Places {
                        config: home.join(".config"),
                        cache: home.join(".cache"),
                        system: vec![],
                        home: home.clone(),
                    },
                    system: self.0.path().join("system"),
                    projects: vec![home.join("Projects")],
                },
                &crate::runner::cancel(),
            )
        }
    }

    fn names(i: &Inventory, kind: Kind) -> Vec<(&str, &str)> {
        i.items
            .iter()
            .filter(|x| x.kind == kind)
            .map(|x| (x.name.as_str(), x.version.as_str()))
            .collect()
    }

    #[test]
    fn mcp_servers_are_named_without_their_secrets() {
        let f = Fake::new();
        f.write(
            "home/.claude.json",
            r#"{"mcpServers":{
                "files":{"command":"npx","args":["-y","@modelcontextprotocol/server-filesystem@2026.1.1","/home/sam","--token=SECRET1"],"env":{"TOKEN":"SECRET2"}},
                "own":{"command":"/home/sam/bin/thing","args":["SECRET3"]},
                "remote":{"url":"https://user:SECRET4@mcp.example.com/SECRET5","headers":{"Authorization":"SECRET6"}}},
              "projects":{"/home/sam/x":{"mcpServers":{"db":{"command":"uvx","args":["--from","My_Tool==1.2","run"]}}}}}"#,
        )
        .write("home/.codex/config.toml", "[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-mcp\"]\nenv = { KEY = \"SECRET7\" }\n")
        .write("home/.config/Code/User/mcp.json", "{ // mine\n \"servers\": {\"gh\": {\"type\": \"http\", \"url\": \"https://api.example.com/mcp\"}}}")
        .write("home/.config/zed/settings.json", r#"{"context_servers":{"z":{"command":{"path":"npx","args":["zed-mcp@3.0.0"]}}}}"#);
        let i = f.take();
        assert_eq!(
            names(&i, Kind::McpServer),
            [
                ("gh", ""),
                ("own", ""),
                ("remote", ""),
                ("my-tool", "1.2"),
                ("@modelcontextprotocol/server-filesystem", "2026.1.1"),
                ("docs-mcp", ""),
                ("zed-mcp", "3.0.0"),
            ]
        );
        let all = format!(
            "{}{}{}",
            serde_json::to_string(&i).unwrap(),
            i.text(None),
            i.cyclonedx()
        );
        assert!(!all.contains("SECRET"), "{all}");
        assert!(all.contains("connects to mcp.example.com"), "{all}");
    }

    #[test]
    fn a_command_names_the_package_it_downloads() {
        let of = |line: &str| {
            package_of(&line.split(' ').collect::<Vec<_>>()).map(|(e, n, v)| format!("{e} {n} {v}"))
        };
        for (line, want) in [
            ("npx -y left-pad@1.3.0 --port 1", Some("npm left-pad 1.3.0")),
            ("npx --package=@a/b@2 cmd", Some("npm @a/b 2")),
            ("npx -p @a/b cmd", Some("npm @a/b ")),
            ("pnpm dlx thing@latest", Some("npm thing ")),
            (
                "uvx --python 3.12 Some.Tool[extra]==4",
                Some("PyPI some-tool 4"),
            ),
            ("uv tool run ruff@0.9", Some("PyPI ruff 0.9")),
            ("pipx run --spec black==24 black", Some("PyPI black 24")),
            ("npx github:owner/repo", Some("npm github:owner/repo ")),
            ("npx owner/repo", None),
            ("npx ./local", None),
            ("uvx --from git+https://example.com/x x", None),
            ("npm start", None),
            ("node server.js", None),
        ] {
            // A GitHub address has a slash and no scope, like owner/repo.
            let want = want.filter(|w| !w.contains("github:"));
            assert_eq!(of(line).as_deref(), want, "{line}");
        }
    }

    #[test]
    fn extensions_tools_and_projects_are_listed_with_versions() {
        let f = Fake::new();
        f.write("home/.vscode/extensions/pub.ext-1.2.3/package.json", r#"{"publisher":"Pub","name":"ext","version":"1.2.3"}"#)
            .write("home/.config/google-chrome/Default/Extensions/abcd/5.1_0/manifest.json", r#"{"name":"__MSG_appName__","version":"5.1","default_locale":"en"}"#)
            .write("home/.config/google-chrome/Default/Extensions/abcd/5.1_0/_locales/en/messages.json", r#"{"appname":{"message":"Tab Tidy"}}"#)
            .write("home/.mozilla/firefox/x.default/extensions.json", r#"{"addons":[
                {"id":"a@b","version":"2","type":"extension","location":"app-profile","defaultLocale":{"name":"Blocker"}},
                {"id":"sys@mozilla","version":"1","type":"extension","location":"app-builtin"},
                {"id":"t@b","version":"1","type":"theme","location":"app-profile"}]}"#)
            .write("home/.nvm/versions/node/v22.1.0/lib/node_modules/@scope/cli/package.json", r#"{"name":"@scope/cli","version":"9.0.0"}"#)
            .write("home/.local/share/uv/tools/ruff/lib/python3.13/site-packages/ruff-0.9.1.dist-info/METADATA", "")
            .write("home/.cargo/.crates.toml", "[v1]\n\"ripgrep 14.1.0 (registry+https://github.com/rust-lang/crates.io-index)\" = [\"rg\"]\n\"mine 0.1.0 (path+file:///x)\" = [\"mine\"]\n")
            .write("home/Projects/a/package-lock.json", r#"{"lockfileVersion":3,"packages":{"":{"name":"a"},"node_modules/chalk":{"version":"5.6.1","resolved":"https://registry.npmjs.org/chalk/-/chalk-5.6.1.tgz"},"node_modules/mine":{"version":"1.0.0","resolved":"git+ssh://git@example.com/mine.git#abc"}}}"#)
            .write("home/Projects/a/node_modules/deep/package-lock.json", "not read")
            .write("home/Projects/b/sub/uv.lock", "version = 1\n[[package]]\nname = \"b\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n[[package]]\nname = \"requests\"\nversion = \"2.32.0\"\nsource = { registry = \"https://pypi.org/simple\" }\n")
            .write("home/Projects/b/requirements.txt", "Flask_Login[x]==0.6.3 ; python_version > '3'\n-r other.txt\nnumpy>=1\n# a==1\n")
            .write("home/Projects/c/package-lock.json", "{");
        let i = f.take();
        assert_eq!(names(&i, Kind::EditorExtension), [("pub.ext", "1.2.3")]);
        assert_eq!(
            names(&i, Kind::BrowserExtension),
            [("a@b", "2"), ("abcd", "5.1")]
        );
        assert_eq!(
            names(&i, Kind::InstalledPackage),
            [
                ("mine", "0.1.0"),
                ("ruff", "0.9.1"),
                ("ripgrep", "14.1.0"),
                ("@scope/cli", "9.0.0")
            ]
        );
        assert_eq!(
            names(&i, Kind::ProjectPackage),
            [
                ("flask-login", "0.6.3"),
                ("requests", "2.32.0"),
                ("chalk", "5.6.1")
            ]
        );
        assert_eq!(i.not_read.len(), 1, "{:?}", i.not_read);
        // Found by name, by version, by the name people know, and in PyPI's spellings.
        assert_eq!(i.find("chalk@5.6.1").len(), 1);
        assert!(i.find("chalk@5.6.0").is_empty() && i.find("chal").is_empty());
        assert_eq!(i.find("tab tidy")[0].name, "abcd");
        assert_eq!(i.find("Flask.Login")[0].version, "0.6.3");
        assert_eq!(i.find("@scope/cli@v9.0.0").len(), 1);
        assert!(i
            .text(Some("chalk"))
            .contains("Projects/a/package-lock.json"));
        assert!(i.text(None).contains("Not listed one by one"));
        let bom = i.cyclonedx().to_string();
        assert!(
            bom.contains("pkg:npm/%40scope/cli@9.0.0") && bom.contains("pkg:pypi/requests@2.32.0"),
            "{bom}"
        );
    }

    #[test]
    fn an_install_is_noticed_and_an_ordinary_edit_is_not() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().join("home");
        let app = home.join("Projects/app");
        fs::create_dir_all(app.join("src")).unwrap();
        fs::write(app.join("package.json"), "{}").unwrap();
        fs::write(app.join("package-lock.json"), "{}").unwrap();
        let w = Where {
            places: skills::Places {
                config: home.join(".config"),
                cache: home.join(".cache"),
                system: vec![],
                home: home.clone(),
            },
            system: d.path().join("system"),
            projects: vec![home.join("Projects")],
        };
        let stop = crate::runner::cancel();
        let mut watch = Watch::default();
        let mut last = watch.stamp(&w, &stop);
        let mut changed = |watch: &mut Watch| {
            let now = watch.stamp(&w, &stop);
            std::mem::replace(&mut last, now.clone()) != now
        };
        assert!(!changed(&mut watch));
        fs::write(app.join("src/index.js"), "1").unwrap();
        assert!(!changed(&mut watch));
        // The lockfile, then npm's own note without one.
        fs::write(app.join("package-lock.json"), "{ }").unwrap();
        assert!(changed(&mut watch));
        fs::create_dir(app.join("node_modules")).unwrap();
        fs::write(app.join("node_modules/.package-lock.json"), "{}").unwrap();
        assert!(changed(&mut watch));
        // A tool installed for you, and a project that was not there before.
        fs::create_dir_all(home.join(".local/lib/python3.14/site-packages/x-1.dist-info")).unwrap();
        assert!(changed(&mut watch));
        fs::create_dir_all(home.join("Projects/new")).unwrap();
        fs::write(home.join("Projects/new/uv.lock"), "").unwrap();
        assert!(changed(&mut watch));
        assert!(!changed(&mut watch));
    }
}
