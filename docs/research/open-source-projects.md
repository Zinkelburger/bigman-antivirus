# Open source projects Bigman could take from

Researched 2026-12-22. Builds on `docs/research/linux-av-landscape-and-papers.md` (2026-10-29) and does not repeat it. Tunnel and remote-access detection is being built already, so it appears only where a project offers data for it.

**How this was checked.** Licences were read from each project's licence file at the head of its default branch; a licence quoted here without a caveat was opened. Release and commit dates come from each repository's release and commit feeds on 2026-12-22 (`https://github.com/OWNER/REPO/releases.atom`, `/commits.atom`). Data sizes come from HTTP headers or from the downloaded data files. No project code was downloaded or run. What was not checked is listed in [section 9](#9-not-confirmed). What Bigman has today was checked in the repo at `2bc0caf`.

**Licence shorthand** (engineering reading, not legal advice)

| Licence | Into AGPL-3.0-only Bigman |
|---|---|
| MIT, Apache-2.0, BSD, CC0 | Bundle or translate, keep the notice |
| CC-BY-4.0 (data) | Bundle or download, with the credit and a note of changes |
| GPL-3.0, AGPL-3.0 | Bundle or translate, keep notices |
| DRL 1.1 (Sigma) | Translate, but the rule's author must be shown in each finding |
| EPL-2.0 | Do not bundle (not GPL-compatible unless the project names a secondary licence). Download at run time |
| GPL-2.0-only, Elastic License 2.0 | Never copy. Call as a separate program, or let the user import |

Effort: **small** = one rule or parser on existing machinery; **medium** = a new check with a view; **large** = a new subsystem.

---

## 1. What changed since the October survey

1. **"Nobody covers the developer's machine" is no longer true.** The survey's market section says developer supply-chain tools are "separate and CI-oriented". Two open source tools now do the workstation inventory:
   - Perplexity's **Bumblebee** (Apache-2.0, v0.2.1 on 2026-12-09), "a read-only inventory collector for package, extension, and developer-tool metadata". https://github.com/perplexityai/bumblebee
   - StepSecurity's **Dev Machine Guard** (Apache-2.0, v1.19.1 on 2026-11-16). Its README argues that EDR and MDM have "zero visibility" into the developer tooling layer, which is Bigman's chosen direction. https://github.com/step-security/dev-machine-guard

   Neither explains findings to one person, watches continuously on its own, or covers startup files, keys and running programs. Several of Dev Machine Guard's package scanners are marked "enterprise".
2. **mcp-scan is now Snyk Agent Scan**. It needs a `SNYK_TOKEN`, uses Snyk's analysis API, and starts the MCP servers it checks. https://github.com/snyk/agent-scan
3. **Rules alone are measured to be weak on skills.** Cisco publishes 7.7% recall at a 4.0% false-positive rate for its rules without a model, on 839 malicious and 545 harmless held-out skills. That supports Bigman's stance of not judging prose, and argues against importing large skill rule sets. https://github.com/cisco-ai-defense/skill-scanner#measured-results
4. **Gitleaks is finished.** Its README says "feature complete… security patches only" and points to **Betterleaks** (MIT, v2.0.3 on 2026-12-17). `docs/threats/06` plans on gitleaks. https://github.com/gitleaks/gitleaks , https://github.com/betterleaks/betterleaks
5. **"Wait a day" is now built into package managers**, with different defaults (section 5). The survey has nothing on this.
6. **Velociraptor artifact names, unverified then, are confirmed now**: 53 files under `artifacts/definitions/Linux`, including `Sysinternals/Autoruns`, `Ssh/AuthorizedKeys`, `Sys/SUID`, `Forensics/ImmutableFiles`. https://github.com/Velocidex/velociraptor/tree/master/artifacts/definitions/Linux
7. **Versions moved**: osquery 5.25.0, Wazuh 4.14.12, Velociraptor 0.77.5, ClamAV 1.5.5, YARA-X 1.25.0, AIDE 0.19.6, Falco 0.45.2. ClamTk is still quiet (last commit 2024-03-30).
8. **The Wazuh licence reaches further than "code"**: it names "decoders, rules and any other data file". https://github.com/wazuh/wazuh/blob/main/LICENSE

---

## 2. Malicious-package data

### What Bigman does today
`bigman audit osv` runs OSV-Scanner on one folder and gives every result the same Review finding, with the text "A vulnerability is not evidence of installed malware" (`crates/core/src/checks/integrations.rs`). A `MAL-` record is evidence of malware, so that wording is wrong for it. OSV-Scanner's default mode also sends the package list to osv.dev (already noted in `vulnerability-intelligence-and-feeds.md`). Nothing checks what is already installed.

### 2.1 OpenSSF malicious-packages: take this first

- **Project**: https://github.com/ossf/malicious-packages . Commits daily; last seen 2026-12-22.
- **Licence**: Apache-2.0 for the repo, data included; OSV's data page lists it as Apache 2.0 too (https://google.github.io/osv.dev/data/). `docs/threats/02` says "data CC-BY-4.0 per repo, verify": I found no CC-BY statement in the README or LICENSE, so correct that. May be bundled, converted and redistributed.

**Three ways to get it** (sizes on 2026-12-22)

| Source | URL | Size | Conditional request |
|---|---|---|---|
| Whole repo, all ecosystems | `https://codeload.github.com/ossf/malicious-packages/tar.gz/refs/heads/main` | 49.4 MB gzip | ETag, 304 confirmed |
| OSV dump, one ecosystem | `https://osv-vulnerabilities.storage.googleapis.com/npm/all.zip` | npm 225.1 MB, PyPI 39.0 MB, crates.io 4.2 MB, RubyGems 5.5 MB, Go 13.4 MB, NuGet 2.9 MB, VSCode 23 KB; mixed with ordinary advisories | ETag, 304 confirmed |
| OSV changes list | `https://osv-vulnerabilities.storage.googleapis.com/npm/modified_id.csv` | npm 8.9 MB, PyPI 1.2 MB; newest first, `timestamp,ID` | Range requests work (206), so read only the top |

Single records are at `https://osv-vulnerabilities.storage.googleapis.com/npm/MAL-2025-46969.json`. OSV's docs recommend stopping at the last timestamp already seen: https://google.github.io/osv.dev/data/

**Format**: OSV JSON. Needed fields: `id`, `affected[].package.{ecosystem,name}`, `affected[].versions[]`, `affected[].ranges[].events[]`, `withdrawn`, `summary`. A single `introduced: "0"` event means every version is bad.

**Measured by streaming the 49 MB archive through a parser** (nothing kept):

| Ecosystem | Records | Every version bad | Exact versions | Range only |
|---|---|---|---|---|
| npm | 225,983 | 209,976 | 15,474 | 533 |
| PyPI | 12,248 | 6,408 | 5,840 | 0 |
| RubyGems | 4,380 | 73 | 4,307 | 0 |
| NuGet | 786 | 0 | 786 | 0 |
| crates.io | 33 | 9 | 24 | 0 |
| Go | 26 | 22 | 1 | 3 |
| VS Code and Open VSX | 21 | 15 | 6 | 0 |

- 357 records are withdrawn and must be skipped.
- Reduced to `ecosystem, name, versions, id`, it is **243,480 rows: 9.7 MB plain, 1.7 MB as xz**.
- About 62% of npm records (140,728) mention the tea.xyz token-farming campaign: spam packages, not credential thieves.
- Update rate: 1,524 npm and 183 PyPI `MAL-` records were created or changed from 1 to 22 December, about 80 a day.
- Compromised popular packages carry exact versions, not "every version": `axios` 0.30.4 and 1.14.1, `chalk` 5.6.1, `debug` 4.4.2, `litellm` 1.82.7, 1.82.8 and 1.107.0, `node-ipc` 9.1.6, 9.2.3 and 12.0.1.

**How it fits**: download data, match locally.
1. The first run fetches the archive and builds the small index in the cache. Afterwards read the top of each `modified_id.csv` and fetch only the changed `MAL-` records. That stays far under the 20 MB daily budget in `vulnerability-intelligence-and-feeds.md` section 4.4.
2. Refuse an update that shrinks the index sharply (the existing `advisory.data-anomaly` idea).
3. No package name leaves the computer. The changed records requested are the same for every user.
4. New rule `package.known-malicious`, High, and one of the few that should notify. For the token-farming records use Review and say "spam package".
5. `bigman lockfile`, `repo-check` and `package` use the same index, so a clone is checked before `npm install`.
6. In `osv_findings`, split IDs starting with `MAL-` now. That is a few lines.

**Alternative**: a scheduled job in the Bigman repo publishes the 1.7 MB index as a signed release file. Less traffic for users, but they then trust that job. I recommend the direct download first.

- **Effort**: medium (index and updater), plus the inventory in section 3.
- **What a user sees**: "chalk 5.6.1 in ~/Projects/shop is a known malicious release (MAL-2025-46969). Installed 9 September. Treat keys this account could read as stolen."
- **False positives**: low for exact versions. The real risk is a private package that shares its name with an "every version" record, which is how dependency confusion works. Match those only when the lockfile or install metadata says the package came from the public registry, and otherwise rate Review. The project says false positives happen and are withdrawn; when a record is withdrawn, close the item and say so.

### 2.2 Datadog malicious-software-packages-dataset: second source

- https://github.com/DataDog/malicious-software-packages-dataset . Apache-2.0, last commit 2026-12-15. The README says every package was triaged by a person.
- Take only the four manifests, never the samples, which are live malware:
  - `https://raw.githubusercontent.com/DataDog/malicious-software-packages-dataset/HEAD/samples/npm/manifest.json`: 1.78 MB, 50,373 names, 2,077 of them with versions
  - `.../samples/pypi/manifest.json`: 50 KB, 1,836 names
  - `.../samples/ide_extensions/manifest.json`: 4 KB, 103 names
  - `.../samples/ai-skills/manifest.json`: 12 KB, 204 names
- **Format**: `{"name": null}` means every version, `{"name": ["1.4.1"]}` means those versions. Conditional requests return 304.
- **What it adds**: 3,791 npm names, 440 PyPI names and all 103 editor extensions are not in the OpenSSF set by name.
- **Skill names are weak evidence.** They look like repository and skill joined together, and anyone can reuse a skill name. Review at most.
- **Effort**: small once 2.1 exists.

### 2.3 Others

- **Bumblebee `threat_intel/`**: one curated JSON file per campaign, Apache-2.0, newest dated 2026-12-10. `glassworm.json` lists 243 editor extensions. Use it for campaign names and links in finding text, not as a main feed: the README says the catalogs are assembled with an AI product and should be reviewed. https://github.com/perplexityai/bumblebee/tree/main/threat_intel
- **Datadog indicators-of-compromise**: Apache-2.0, five campaigns, last commit 2026-04-13. Too small to automate. https://github.com/DataDog/indicators-of-compromise
- **GitHub Advisory Database (malware)**: `ghsa-malware` already appears as an origin inside OpenSSF records, so a separate import adds little.

---

## 3. Inventory: what is installed on this computer

Known-bad data is only as useful as the list it is matched against. Today Bigman reads one folder at a time.

### 3.1 Bumblebee: the source list and the matching rules

- Apache-2.0 for code and docs. Read: README and `docs/inventory-sources.md`. https://github.com/perplexityai/bumblebee/blob/main/docs/inventory-sources.md
- **Take**: the per-ecosystem list of files to read without running a package manager. Main ones Bigman lacks as a machine-wide list:
  - npm: `node_modules/.package-lock.json`, `node_modules/.pnpm/NAME@VERSION`
  - Python: `*.dist-info/METADATA`, `INSTALLER` and `direct_url.json` in `~/.local/lib/python*`, pipx venvs, pyenv, and uv environments under `~/.cache/uv`
  - Go `~/go/pkg/mod`, RubyGems `specifications/*.gemspec`, Composer `installed.json`, Homebrew on Linux
- **Also take** its matching care: npm names are case-sensitive, PyPI names are normalised per PEP 503, and each record has a confidence (installed metadata, against a mere reference in a config).
- **How**: reimplement in Rust from the documentation. Optionally accept its exposure-catalog JSON, so a user can paste a published campaign list.
- **Effort**: medium.
- **What a user sees**: one searchable list, "What is installed for development", and an answer to "am I affected by today's npm attack?" without scanning folder by folder.
- **False positives**: none by itself. Watch disk cost: walk only the known project folders and tool roots, at low priority.

### 3.2 Syft and CycloneDX: export, not import

- Syft: Apache-2.0, v1.58.0 on 2026-12-16, writes CycloneDX and SPDX JSON. https://github.com/anchore/syft . CycloneDX specification: current version 1.7. https://github.com/CycloneDX/specification
- **Take**: the format. `bigman inventory --cyclonedx` lets the list go into Grype, Trivy or a company's own tool without Bigman adding matchers. Leave the hostname, username and home paths out by default.
- **Effort**: small once 3.1 exists. Mostly of use to servers and organizations, so it is outside the top 10.

### 3.3 Trivy and Grype: do not embed

- Both Apache-2.0 and very active (Trivy v0.77.0 on 2026-12-01, Grype v0.124.0 on 2026-12-17). Grype's current database is **244.8 MB** compressed (`https://grype.anchore.io/databases/v6/latest.json`). Bigman's distro advisories already cover host packages better.
- One place they win is **container images on a server**, which Bigman does not look inside. An optional "scan this image" call when `trivy` or `grype` is installed is reasonable: small effort, many findings. Show only fixable or CISA KEV entries.

---

## 4. Editor and browser extensions

Bigman already baselines installed VS Code, VSCodium, Cursor and Windsurf extensions, so it needs only lists to compare with. This is the cheapest gain in the report.

### 4.1 Editor extension block lists

| Source | URL | Content | Licence |
|---|---|---|---|
| Microsoft's removed list | `https://raw.githubusercontent.com/microsoft/vsmarketplace/HEAD/RemovedPackages.md` | About 2,700 rows of id, date, type: 1,251 impersonation, 864 malware, 374 untrustworthy, 172 spam. 154 KB, newest 2026-12-20 | MIT |
| Open VSX control file (VSCodium, Cursor and others use Open VSX) | `https://raw.githubusercontent.com/open-vsx/publish-extensions/HEAD/extension-control/extensions.json` | `malicious` array of 966 ids, plus `deprecated`. 74 KB; repo commit 2026-12-15 | EPL-2.0: download, do not bundle |
| VS Code's control file | `https://main.vscode-cdn.net/extensions/marketplace.json` | `malicious` array of 283 ids. 84 KB, changed 2026-12-14 | None stated: download only |
| OpenSSF and Datadog | Section 2 | 21 and 103 | Apache-2.0 |

- **How**: fetch daily with the other public data. New rule `extension.known-malicious`, High for "malware", Review for impersonation or untrustworthy, nothing for spam, copyright or owner request.
- **Why it is still needed**: removal from a store does not remove an installed copy in every editor, nor an extension installed from a `.vsix` file.
- **Also fix**: `~/.vscode-server/extensions`, `~/.cursor-server/extensions` and `~/.windsurf-server/extensions` appear nowhere in the code. Those folders are where remote development installs extensions **on servers**. Bumblebee lists them.
- **Effort**: small. **False positives**: low. One id can be good in one store and an impostor in the other, so say which store's list matched.

### 4.2 Browser extensions: MalExt Sentry

- https://github.com/toborrm9/malicious_extension_sentry . Updated daily; last commit 2026-12-21.
- **Licence**: data is CC-BY-4.0 for versions published from 17 October 2026 (MIT before), code is MIT. The required credit is in `LICENSE.md`. May be bundled or downloaded.
- **Data**: 9,129 ids. `Malicious-Extensions.csv` (301 KB) holds ids only; `Malicious-Extensions.md` (1.8 MB) and `malicious_extensions_detailed.csv` (2.2 MB) carry reason, source, date and browser. https://raw.githubusercontent.com/toborrm9/malicious_extension_sentry/HEAD/Malicious-Extensions.md
- **Use the reason, or it will mislead.** Only 2,014 are "Malware" and 548 "Spyware". Another 2,431 are "Adware" and 2,237 "Policy Violation", and some are still in the store. High for malware and spyware, Review for adware and search hijacking, ignore the rest.
- **How**: build the browser extension inventory already planned (DS-06 to DS-08). Bumblebee documents the paths: `PROFILE/Extensions/ID/VERSION/manifest.json` for Chromium browsers, `extensions.json` for Firefox. Remember Flatpak and Snap browser profiles.
- **Gap**: the list has Chrome and Edge ids. I found no maintained equivalent for Firefox. ExtSentry (MIT, https://github.com/extsentry/extsentry.github.io) covers more browsers, but is built from a list of "suspicious, malicious, and unwanted" extensions and needs review first.
- **Effort**: medium (inventory), small (matching). **What a user sees**: "An extension in Chrome, 'X', was removed from the store as malware on 3 December. It is still installed here."

---

## 5. AI agent and package-manager settings

### 5.1 Dev Machine Guard, UAC and Agent Scan: where agents keep their settings

- **Take, as facts and paths, from documentation**:
  - Dev Machine Guard `SCAN_COVERAGE.md` (Apache-2.0): MCP files for Cursor, Windsurf, Kiro, Antigravity, Gemini CLI, Devin, OpenCode, Pi and others; hook files; and a list of settings that matter: permission mode, allow rules, bypass and sandbox switches; base URLs, proxies, `NODE_EXTRA_CA_CERTS`; commands the agent runs such as `apiKeyHelper` and `statusLine.command`. https://github.com/step-security/dev-machine-guard/blob/main/SCAN_COVERAGE.md
  - UAC (Apache-2.0, 3.5.0 on 2026-12-07): 18 YAML files under `artifacts/files/applications/ai_tools`, including where **transcripts and stored logins** are. https://github.com/tclahr/uac/tree/main/artifacts/files/applications/ai_tools
  - Agent Scan's README table (Apache-2.0): which agents have skills and servers at system, user, project and plugin level. https://github.com/snyk/agent-scan
- **What Bigman lacks**: it checks agent settings and MCP servers **inside projects and plugins**. From the user's home it reads one key of `~/.claude/settings.json` (`disableSkillShellExecution`). `~/.claude.json` and `managed-settings` appear nowhere in the code. So an MCP server or hook written into the home folder by an attacker is not shown. `docs/threats/02` records that recent worms harvested these files.
- **How**: "AI agents on this computer", one row per agent: MCP servers with the exact command, hooks, where its traffic goes, and whether it may act without asking. Baseline it like startup files: **report changes**, not mere presence. Match MCP packages (`npx -y NAME`, `uvx NAME`) against section 2.
- **Rules**: `agent.mcp-new` and `agent.hook-new` Review; `agent.traffic-redirected` Review, High when the address is plain HTTP on another host; `agent.asks-nothing` Info.
- **Never** start an MCP server to look inside it, as Agent Scan does. Never print `env` values.
- **Effort**: medium. **False positives**: low if change-based. Company proxies redirect traffic for good reasons, so recognising must be one press.

AgentShield (MIT, v1.6.0 on 2026-09-10) advertises 17 permission, 40 hook and 49 MCP rules. Many judge style ("no description", "missing timeouts", "no Stop hooks"). Read it for ideas; do not import it. https://github.com/affaan-m/agentshield

### 5.2 A waiting period for new packages

Most malicious releases are found within a day or so, and every major manager can now wait. Dev Machine Guard audits this ("cooldown policy"). From the managers' own documentation:

| Manager | Setting | Default |
|---|---|---|
| npm | `min-release-age` (days), added in 11.10.0. https://docs.npmjs.com/cli/v11/using-npm/config | Off |
| pnpm | `minimumReleaseAge` (minutes). https://pnpm.io/supply-chain-security | 1440, one day |
| Yarn | `npmMinimalAgeGate`. https://yarnpkg.com/configuration/yarnrc | `1d` |
| Bun | `install.minimumReleaseAge` (seconds). https://bun.com/docs/runtime/bunfig | Off |
| uv | `exclude-newer`, accepts "24 hours". https://docs.astral.sh/uv/reference/settings/ | Not set |
| pip | `--uploaded-prior-to`, accepts `P3D`. https://pip.pypa.io/en/stable/news/ | Not set |

- **Built** on 2026-12-22 as `harden.packages.wait`, with three days, versions and files checked again in [hardening.md](hardening.md#a-waiting-period-for-new-packages-hardenpackageswait). A value someone set to 0 is taken as their answer and not reported.
- **How** (as first proposed): a hardening suggestion next to `harden.npm.ignore_scripts`: `harden.packages.wait`, Info, one per manager in use, previewed and undoable. Older pnpm and Yarn releases have other defaults, so read the installed version. Raise to Review when someone turned a default off (`minimumReleaseAge: 0`), because it is an explicit loosening.
- **Effort**: small. **False positives**: none; it is a choice. State the cost: an urgent fix also waits, and npm documents that `npm audit fix` can be held back.

---

## 6. Persistence and compromise checks

### 6.1 PANIX: a checklist for the startup-file list

- https://github.com/Aegrah/PANIX . MIT, v3.0.0 on 2026-12-16. It is a tool that *plants* persistence. Take only the README's technique table; ship nothing from it.
- I compared the table with `crates/core/src/checks/changes.rs`. **Not in Bigman's startup list today**:

| Group | Missing |
|---|---|
| Your account, no root needed (do these first) | `.zshenv`, `.zlogin`, `.bash_logout`, `.bash_aliases`, fish configuration, `.xprofile`, `.xsession`, `.xinitrc`, git's own configuration (`~/.gitconfig`: pager, `hooksPath`, `sshCommand`), Vim and Neovim, `.tmux.conf`, `.screenrc`, `.inputrc`, `.gdbinit`, `.lessfilter`, Python `usercustomize` and `.pth` in user site-packages, `at` jobs, `.forward`, `.procmailrc` |
| Whole system, readable without root on most distributions | `/etc/environment`, `/etc/skel`, bash completion folders, `binfmt.d`, `tmpfiles.d`, `kernel.core_pattern`, polkit rules, logrotate, apt hooks and dnf plugins, kernel-install, dracut and initramfs hooks, `glibc-hwcaps`, `Xsession.d`, auditd plugins, rsyslog, `sudo.conf`, `/etc/fstab`, system-sleep, CA-certificate hooks, needrestart |

  Fish files and several shell files are already known to `archive.rs`, so parts of this list exist in the code. `.zshenv` matters most: zsh reads it for every shell, scripts included.
- **How**: add the first group to `bigman changes`, the second to `changes` and `bigman brief` with package ownership. Each new location gets a harmless row in the scenario suite. Publish the result as "N of PANIX's techniques noticed"; I know of no other desktop tool that publishes this.
- **For file contents**: hash `.pth`, `.vimrc` and git configuration, and raise only when a line that runs something appears (`import` in a `.pth`, `core.pager`, `core.hooksPath`). Otherwise developers' daily edits make noise.
- **Effort**: small to medium. **What a user sees**: "~/.zshenv is new. It runs in every zsh, scripts included."
- **False positives**: medium for dotfiles without the line test, low with it.

### 6.2 Chainguard osquery-defense-kit: cheap process and unit checks

- https://github.com/chainguard-dev/osquery-defense-kit . Apache-2.0; last release 2025-06-18, last commit 2026-11-06. 163 detection queries (some for macOS only), each meant to return nothing on a normal machine, with exclusions learned in production.
- **Translate a handful into the Rust `running` and `brief` checks**: `unexpected-shell-parents`, `suspicious-systemd-unit` (a unit starting from `/tmp`, `/dev` or a hidden folder), `suspicious-udev-runner`, `unexpected-etc-executables`, `unexpected-dev-entries`, `hidden-cwd`, `executables-from-the-future`, `unexpected-setxid-process`, `docker-container-mounting-root` (already in `brief`; add it to the desktop).
- **Avoid** its wide allow-list queries (`unexpected-talkers`, `unexpected-https`) and anything whose own comment says false positives are "many", as `recently-created-executables-long-lived` does.
- **Effort**: medium. **False positives**: medium. Test each against the "ordinary day" scenario first. I read three queries in full and the names of the rest.

### 6.3 LOLRMM: data for the tunnel detector you are building

- https://github.com/magicsword-io/LOLRMM . Apache-2.0, last commit 2026-12-20. Bulk: `https://lolrmm.io/api/rmm_tools.json` (2.3 MB, no key), 358 tools.
- **69 list Linux**, among them AnyDesk, TeamViewer, RustDesk, MeshCentral, ShellHub, VS Code Remote Tunnels, tmate, Cloudflare Tunnel, Nezha, NetBird, Chrome Remote Desktop and LocalXpose. Many carry unit names, install paths and domains.
- **How**: at build time, extract Linux binary names, unit paths and domains into a reviewed table with credit. No daily download needed.
- **Watch**: some entries say Linux but list only Windows paths (RustDesk, Cloudflare Tunnel). Fill those by hand.
- **Effort**: small. **False positives**: these are legitimate tools, so "A remote-access tool is running", Review when new and Info once recognised.

### 6.4 Others

- **GTFOBins**: GPL-3.0, usable in AGPL. `https://gtfobins.org/api.json` (193 KB, 478 programs, 455 with a `sudo` context, 308 with `suid`). Use: when `bigman brief` as root sees a sudoers line giving one program without a password, and the program is on the list, say "this is the same as full root access". Take the names only, not the commands. Small, few false positives. https://github.com/GTFOBins/GTFOBins.github.io
- **UAC, SSH keys without a passphrase**: it runs `ssh-keygen -P '' -y -f KEY`. Bigman already plans this from key headers, which is better because no key is decrypted.
- **Velociraptor**: AGPL-3.0, the same licence. `Linux/Forensics/ImmutableFiles` is a good small idea: `chattr +i` on `authorized_keys` or a cron file is rarely ordinary.
- **Sigma**: DRL 1.1; about 200 Linux rules, mostly process-creation and auditd events. Bigman samples state and does not record process events, so few can run. Use the reverse-shell and tunnel rules as wording for `shell.*`, with the author credited in the finding. https://github.com/SigmaHQ/sigma/tree/master/rules/linux

---

## 7. Secrets

### Betterleaks rules or the Kingfisher crate

| | Betterleaks | Kingfisher | TruffleHog | detect-secrets |
|---|---|---|---|---|
| Licence | MIT | Apache-2.0 (rules marked Apache-2.0, with a NOTICES file) | AGPL-3.0 | Apache-2.0 |
| Last release | v2.0.3, 2026-12-17 | 2026-12-22 | v3.100.2, 2026-12-17 | v1.5.0, 2024-05-06 |
| Rules | 509 in `config/betterleaks.toml` (920 KB) | YAML, including a converted Betterleaks set | Compiled Go detectors | 28 entries in the plugin folder |
| For Bigman | Translate chosen rules | Rust library, "detection runs offline" | Call only | Skip |

URLs: https://github.com/betterleaks/betterleaks , https://github.com/mongodb/kingfisher , https://github.com/trufflesecurity/trufflehog , https://github.com/Yelp/detect-secrets

- **Take**: about 40 rules with a fixed prefix from Betterleaks (MIT), in the redactor's Rust style. `model/redact.rs` already recognises many of these formats, so detection and redaction can share one table. Avoid entropy-only rules. Gitleaks' 222 rules remain usable under MIT but are frozen.
- **Where to look is the new part**: shell history, `.env` files in projects, `.netrc`, `.npmrc`, `.pypirc`, and **AI agent transcripts** (`~/.claude/**/*.jsonl`, `~/.codex`, `~/.gemini`; paths from UAC). People paste keys into agents, and the transcript keeps them in plain text.
- **Report** the file, kind, count and age. Never the value, and never test a key against its provider, which all three active scanners can do.
- **Effort**: medium. A full Git-history scan stays an optional call to `betterleaks git`.
- **What a user sees**: "3 GitHub tokens and 1 AWS key are readable in your Claude Code transcripts, the oldest from March."
- **False positives**: low with prefix rules; test data and example keys need the usual ignore words. Group per folder, Review, one entry, no notification.

---

## 8. Hosts, containers and exposure

| Project | Licence (code / data) and state | Take | Fit |
|---|---|---|---|
| **endoflife.date** https://github.com/endoflife-date/endoflife.date | MIT; daily commits. `https://endoflife.date/api/v1/products/full` 3.1 MB, 490 products | End-of-support dates for PostgreSQL, Redis, nginx, Node.js, Python, PHP, Docker and others. Bigman flags only the distribution release today | Download weekly or bundle at release. "PostgreSQL 12 in container db gets no more fixes." Small. The brief makes no network connection, so ship the table in the binary. Distributions backport, so apply it to containers and self-installed software, not distribution packages |
| **docker-bench-security** https://github.com/docker/docker-bench-security | Apache-2.0; release v1.6.1 2023-12-20, commit 2026-06-04; its README says its own image is out of date | Daemon checks missing from `server.container-access`: API without TLS, no-new-privileges, user-namespace remapping, live-restore | Translate 5 or 6. The full run lists dozens of items a small server will not fix. Small |
| **trivy-checks** https://github.com/aquasecurity/trivy-checks | MIT, v2.3.1 2026-11-30 | Dockerfile rules for `repo-check`: secrets in the file, runs as root, `curl` piped to a shell | Mostly build style; take 3. Small |
| **zizmor** https://github.com/zizmorcore/zizmor | MIT, v1.33.1 2026-11-22; written in Rust | More than 40 workflow audits; Bigman has 2. Most useful: `template-injection`, `artipacked`, `excessive-permissions`, `impostor-commit`, `cache-poisoning` | Optional call reading its JSON, for maintainers. Translate `template-injection`. Small |
| **ComplianceAsCode** https://github.com/ComplianceAsCode/content | BSD-3-Clause, 0.1.83 2026-11-27 | Rationale text for sshd and sudo rules, by rule id | Translate single rules when needed. No import |
| **Lynis** https://github.com/CISOfy/lynis | GPL-3.0, 3.1.7 2026-06-25 | Already called. Every result is Review with raw text: map about 20 test ids to plain wording and drop the rest to Info | Small; less noise than today |
| **osquery packs** https://github.com/osquery/osquery/tree/master/packs | Apache-2.0 or GPL-2.0, 5.25.0 2026-12-03 | Little. `incident-response` lists what Bigman has; `unwanted-chrome-extensions` is 14 queries for Windows and macOS | Skip the packs; keep the process import |
| **ssh-audit** https://github.com/jtesta/ssh-audit | MIT, v3.9.0 2026-07-04 | Weak algorithm names for the SSH server | Read `sshd -T` as root in `brief`. Small, low priority |
| **badkeys** https://github.com/badkeys/badkeys | Code MIT, commit 2026-12-20. Data mixed: `debianopenssl` and `keypairvuln` are CC0; no licence file found for `SecurityFail/kompromat` | Tells whether an SSH key's private half is public (firmware, OS images, Debian 2008). `https://update.badkeys.info/v0/badkeysdata.json` | A strong finding, but 109 MB of data (52.3 + 57.0). Call it if installed; do not download by default |
| **kernel-hardening-checker** https://github.com/a13xp0p0v/kernel-hardening-checker | GPL-3.0, v0.6.17.1 2025-11-01 | Nothing now: build options a user cannot change | Skip |
| **MISP warninglists** https://github.com/MISP/misp-warninglists | CC0 with noted exceptions, 2026-08-17 | Cloud and CDN address ranges, to label destinations in Activity ("Cloudflare", "GitHub") | Download, label only, never a verdict. Small |

---

## 9. Not confirmed

- No scanner was run, so quality claims about other tools are their own.
- The OpenSSF token-farming share is a text match on `tea.xyz` or "tea protocol" in `details`.
- Terms for `marketplace.json` on VS Code's CDN: none found. Whether LOLRMM's website data carries terms beyond the repo licence: not checked.
- EPL-2.0 and CC-BY-4.0 compatibility with AGPL is general knowledge here, not read from a licence authority during this work. Have it checked before bundling rather than downloading.
- PANIX paths were compared with `changes.rs` by text search. A path built from pieces in code could have been missed, so confirm each before writing "not covered".
- How far Betterleaks' rule format differs from Gitleaks' in practice. It has its own filter language and minimum version, so expect to translate by hand.
- Which pnpm and Yarn releases introduced their current waiting-period defaults.
- VSXSentry (https://github.com/vsxsentry/vsxsentry.github.io) has a daily editor extension feed but no licence file under the usual names, so it is unusable until its author adds one.

---

## 10. Ranked top 10

| # | Take | From | How | Effort | False positives |
|---|---|---|---|---|---|
| 1 | Known-malicious package matching | OpenSSF malicious-packages, plus Datadog manifests | Download, match locally | Medium | Low; check the registry |
| 2 | Machine-wide list of developer packages | Bumblebee's source list | Reimplement from docs | Medium | None |
| 3 | Known-bad editor extensions, and the `*-server` extension folders | Microsoft, Open VSX, VS Code lists | Download, match existing list | Small | Low |
| 4 | AI agents on this computer: MCP servers, hooks, traffic, permissions, with changes | Dev Machine Guard, UAC, Agent Scan docs | Translate paths and keys | Medium | Low if change-based |
| 5 | Missing startup locations, and a published coverage score | PANIX technique table | Checklist, own code | Small to medium | Low with line tests |
| 6 | Waiting period for new packages | Managers' docs; idea from Dev Machine Guard | Hardening suggestion | Small | None |
| 7 | Known-bad browser extensions | MalExt Sentry | Inventory, then daily download | Medium | Low if the reason is used |
| 8 | Keys lying in history, `.env` files and AI transcripts | Betterleaks rules, UAC paths | Translate about 40 rules | Medium | Low with prefixes |
| 9 | Linux remote-tool table for the tunnel detector | LOLRMM | Extract at build time | Small | Needs "recognise" |
| 10 | Six to nine process and unit checks | osquery-defense-kit | Translate | Medium | Medium; test on the ordinary day |

**Suggested order**: 3 and 6 first (small, visible), then 1 and 2 together, because each is weak without the other. Today, as a small fix: stop telling users that a `MAL-` result is "not evidence of installed malware".

**Next in line**: endoflife.date for servers, the GTFOBins sudo check, the zizmor call, CycloneDX export.

## 11. Do not take

| What | Why |
|---|---|
| **Snyk Agent Scan** as an integration | Needs an account token, uses Snyk's API, starts the MCP servers it inspects. Breaks "no uploads" and "never run it" |
| **Cisco skill-scanner / mcp-scanner rules** | 7.7% recall without a model by their own numbers; the useful modes need a model or a cloud API |
| **Wazuh SCA and rules** | The licence covers rules and data files under GPL-2.0, and claims programs that run Wazuh as derivative. ComplianceAsCode covers the same ground under BSD |
| **Elastic detection rules** | Elastic License 2.0 |
| **malcontent's rule set** in the binary | Apache-2.0 itself, but its 14,500 rules include third-party sets from Elastic and others. Optional external call at most. https://github.com/chainguard-dev/malcontent |
| **Datadog malware samples** | Live malware; take only the manifests |
| **Trivy or Grype engines and databases** | 245 MB for Grype, and results that overlap and disagree with distribution data |
| **TruffleHog verification, Kingfisher validation** | Sends the user's keys to providers |
| **detect-secrets** | No release since May 2024; smaller than the alternatives |
| **PANIX code** | It installs backdoors. Use the list only |
| **Sigma as a rule engine** | Needs a process-event stream Bigman does not collect |
| **docker-bench, OpenSCAP or CIS runs as a whole** | Long lists a single owner will not act on; they would bury the few findings that matter |
| **AgentShield's full rule set** | Many rules judge style rather than risk |
| **VSXSentry feed** | No licence file found |
