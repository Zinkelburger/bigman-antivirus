# Bigman Security Companion

Bigman helps with two questions on a Linux desktop: *is anything on my computer new or worth a look?* and *what would this thing I downloaded do if I ran it?* It inspects downloads, installer scripts, packages and cloned projects before you run them. It also notes new network activity and package changes, watches the files that start programs when you log in, and tells you which security updates matter. It has a desktop app, a command-line tool (`bigman`) and an optional extension for Chrome, Chromium and Firefox.

Every result comes from a fixed rule with a plain explanation; there is no AI model. Results say **findings to review**, **no findings from these checks**, or **incomplete**. Bigman never says a file or computer is safe, because no scan can know that.

Bigman never deletes, moves or runs anything on its own, never uploads your files, and sends no telemetry. Anything that changes your system, such as installing a tool, quarantining a file or changing a setting, first shows exactly what will happen and waits for you to confirm.

![Bigman's Overview tab: findings to review, five status tiles and the last 24 hours of activity, shown with sample data](docs/images/overview.png)

## Install

Download the package for your distribution from the [latest release](https://github.com/Zinkelburger/bigman-antivirus/releases/latest). Each one contains `bigman` (the CLI), `bigmand` (the background service that runs every check) and `bigman-app` (the desktop app), with an application-menu entry, plus `bigman-canary-helper`, which is used only if you turn on reader identification for canaries (it needs one of these system-wide packages, not a copy under `~/.local`), and `/usr/libexec/bigman/bigman-admin`, the one program every change Bigman makes as root goes through, each after an administrator's password; it sets nothing to start at login. Packages are built for x86-64 and tested on Ubuntu 22.04 and later, Debian 12 and later, Fedora 43 and later, and Arch. An administrator rolling Bigman out to many laptops can turn `bigmand` on for every account with one command; installing alone does not ([docs/organizations.md](docs/organizations.md#rolling-bigman-out)).

```sh
sudo apt install ./bigman_VERSION_amd64.deb      # Debian, Ubuntu
sudo dnf install ./bigman-VERSION-1.x86_64.rpm   # Fedora
# Arch: build the release's PKGBUILD with makepkg -si
# Anything else: unpack bigman-VERSION-x86_64-linux.tar.gz and run ./install.sh (installs under ~/.local)
```

Check a download against the release's `SHA256SUMS`, or confirm that this repository's release workflow built it with `gh attestation verify FILE -R Zinkelburger/bigman-antivirus`.

### From source

Requirements: Linux, a current stable Rust toolchain, Node.js 22 with npm, and WebKitGTK development files for the desktop app ([build dependencies](docs/development.md#desktop-app)). Build checks were run with Rust 1.98. The CLI works without a graphical session.

```sh
./install.sh
```

This builds `bigman` (the CLI), `bigmand` (the background service that runs every check) and `bigman-app` (the desktop app), and installs them under `~/.local` with an application-menu entry. It installs no other packages and sets nothing to start at login.

## First use

1. Open **Bigman** from the application menu. Background checks start, and everything below that only reads your computer, or downloads public data, runs on its own.
2. **Overview** shows the steps left, if any, as one short list (they are also in **Setup → Readiness**, which reads *Ready* once they are done):
   - **Install ClamAV**, if it is missing (one previewed action and your administrator password). Bigman then downloads its malware signatures itself within a few minutes and scans what is already in Downloads once.
   - **Look through your startup files and say you recognise them.** About ten minutes after Bigman first starts it lists every file that starts programs or controls how you log in (or click **List them now**). Read the list in **Protect → Startup files**, then click **I recognise these…**. Only you can do this; Bigman never does it for you, and later comparisons show only what changed. **Take back…** forgets it again.
   - **Join systemd-journal**, only if SELinux and AppArmor denials cannot be read on your system (a previewed polkit action; it takes effect at your next login).
3. Optional, from **Setup → Readiness → Optional**: start Bigman when you log in (**Install services…**), show package changes before they run, and install other tools. In **Protect → Canaries**, **Create, monitor and test…** puts a decoy file in your Documents folder.

On a computer an organization manages, installing tools and joining groups are left to whoever looks after it: **Setup** shows them as they are, with their action, and Overview asks only for the startup files.

Installing tools works on Fedora, Debian and Ubuntu, from the repositories you already use, with your administrator password through polkit. Bigman does not add repositories or turn off security tools you already have.

## What runs on its own

Opening the app starts `bigmand` if it isn't already running. It runs as you, without administrator rights, and **keeps running after you close the window, until you log out**. While it runs:

- **New downloads** are checked once they finish downloading, with the inspector that fits the file (installer script, archive, launcher, package, PDF and so on) or with ClamAV when none does. Files are only read: nothing is moved, deleted or opened.
- **New project folders** cloned or unpacked into `~/Projects`, `~/src`, `~/code` (and similar folders) or Downloads are checked for what they would run when opened in an editor or terminal. Nothing in them is run.
- **Security updates** are checked once a day and shortly after package changes. It downloads public security data from your distribution and CISA's list of exploited vulnerabilities; no package list is sent.
- **Malware signatures** are downloaded once a day into Bigman's private folder, once ClamAV is installed (a failed download is tried again an hour later). The first time they arrive, the files already in Downloads are scanned once. This sends nothing.
- **Installed packages**: a few minutes after npm, pip, cargo and the like or an editor installed something, it is looked up in public lists of malicious packages and extensions. The lists (about 55 MB) are downloaded then, at most once a day, and compared on your computer. With the two items above, this is the only automatic use of the network.
- **Startup files** are compared with the list you recognised within ten minutes of a change to one of them, shortly after package changes and every six hours, and **package sources** are read once a day; both only read configuration. **The running system** and **hardening suggestions** are checked every ten minutes, and **AI skills and plugins** whenever one is added or changes. Each view says when its check last ran and has one **Check now**.
- **Activity** records the first time each of your programs connects somewhere new, new listening programs, package installs, SELinux and AppArmor denials, SSH keys and logins, AI-tool plugins and hardening suggestions. This only reads your own computer.
- **Entries to review**: anything rated Review or High that you have not dealt with yet. **Overview** leads with them, one row each, and the rail badge, the tray icon and Protect's views show how many there are. Deciding where the thing is decided closes it at once. Three verbs say you dealt with something, and they promise different things: **I recognise this** records a running-system row, an AI skill's version or the list of startup files *as it is now*, and it counts again if that changes; **Leave as it is** keeps a hardening suggestion from being suggested; **Mark as reviewed**, for entries with no such choice (a network login, a listening program), records that you read it, not that it is harmless, and it counts again if Bigman sees it again. Making the hardening change or quarantining a scan's flagged files closes their entries too. **Activity → Decisions** lists every decision, yours and the ones Bigman made because something no longer applies, and each one is undone with **Take back** while it still holds (**Undo** for a change Bigman made to the computer).
- **Canaries**: once you set up a decoy file, its monitor runs as part of `bigmand`. It stops whenever `bigmand` stops, however that happens.
- **Notifications**: by default only a few findings interrupt you: a malware match, an installed package or extension that is on a list of malicious ones, an opened decoy file, a new SSH key that can log in, and a container API open on the network. Each appears once, and again only if it comes back after you dealt with it. Everything else waits in the app. The top of Overview has **Quiet**, **Important only** and **Everything**, and a pause; **Setup → Settings** has a switch for each kind.

**Before an install** is up to you: turn on *npm, pip and cargo packages are checked before an install* in **Setup → Readiness**, or run `bigman guard on`. It adds one line to your shell's startup file. After that, `npm install NAME` asks Bigman first, with nothing extra to type, and stops only when a package that would be installed is on the list of malicious ones. [Checking before an install](docs/features.md#checking-before-an-install) says what it covers.

The Downloads and project watches, the two daily downloads and the look-up after an install can be turned off in **Setup → Settings → Checks that run on their own** (an organization's policy can fix them). **Setup → Readiness** lists every source under *What is collected* and whether it can read.

On a desktop that shows tray icons (KDE Plasma, or GNOME with the AppIndicator extension), closing the window also leaves the app itself in the tray; clicking the tray icon, or opening Bigman again, brings the same window back, and a right click shows its menu. On other desktops, closing the window quits the app. `bigman-app --background` starts it in the tray without opening a window, which is what a login autostart entry should run.

To stop it, click **Stop background checks…** in **Setup → Readiness** (Bigman quits too, since the open app would start it again), choose **Quit and stop background checks** from the tray menu, or run `bigman daemon stop`. It starts again the next time you open Bigman. The canary monitor stops with it. If you installed the background services, it also starts at your next login, and the services' daily signature timer keeps running (it downloads ClamAV signatures only on a day bigmand did not, and follows the same Update malware signatures setting); remove the services in **Setup → Readiness → Optional** or with `bigman services --remove --apply`. If an administrator turned it on for every account on the computer, it starts at your next login whatever you set, and Setup says so.

## What it checks

| Area | Examples | Where |
|---|---|---|
| Before you run something | Installer scripts (`curl … \| sh`), archives, `.desktop` launchers, `.deb`, `.rpm`, Arch and AppImage packages, npm, Python, Rust and VS Code packages, lockfiles, PDFs, cloned projects | **Inspect**, `bigman check FILE-FOLDER-OR-URL` |
| Files | ClamAV scans, quarantine and restore | **Protect → Files**, `bigman scan` |
| Your system | Startup and login files against the list you recognised, package sources, security updates, hardening suggestions, AI-tool skills and plugins | **Protect** |
| What happens | Connections, listening programs, traffic by program, package changes with install receipts, denials, SSH access | **Activity**, **Network** |
| Decoys | Canary files that alert you when read | **Protect → Canaries**, [docs/canaries.md](docs/canaries.md) |
| Browser (Chrome, Chromium, Firefox) | Lookalike links, ClickFix pages, sponsored search results, your own blocklists | [docs/browser-extension.md](docs/browser-extension.md) |

What each workflow does, and the limit it promises, is in [docs/features.md](docs/features.md). Which break-ins Bigman notices, how soon, and which it misses is in [docs/scenarios.md](docs/scenarios.md), written from tests that play each one out. Every rule, with its explanation and fix, is in [docs/rules.md](docs/rules.md).

## Command line

```sh
bigman doctor                       # read-only checkup
bigman secrets                      # passwords and tokens left in plain files; never shows them
bigman check ~/Downloads/tool.deb   # inspect a file, folder or HTTPS URL; never runs it
bigman scan ~/Downloads             # ClamAV scan
bigman changes                      # compare startup files with the list you recognised
bigman advisories                   # security updates
bigman history                      # past reports
bigman daemon stop                  # stop background checks
```

Commands that print a report return **0** when there is nothing to review, **1** when there are findings to review, and **2** when something could not be checked, also when there are findings. Add `--json` for machine-readable reports. The full reference, including quarantine, the offline rehearsal sandbox and optional tools, is in [docs/cli.md](docs/cli.md).

## Your data

Reports stay in `~/.local/share/bigman` (mode 0700) and leave the computer only when you export one. They can contain local paths, file hashes and the source of scripts you inspected. Secrets in that evidence are replaced by a marker that keeps their prefix and length, such as `NPM_TOKEN=npm_[redacted 40 chars]`: tokens in well-known formats (GitHub, GitLab, npm, PyPI, Slack, Stripe, AWS access keys and the secret after one, JWTs), passwords and signed parameters in URLs, credential headers, private keys, and `NAME=value` where the name says secret, token, password or key. This works from those formats and names, so a secret in any other shape stays as written; the saved copy of an inspected script is kept exactly as downloaded, in the same private folder, so its hash still matches. Bigman sends no telemetry. The network is used by the daily security-update check and the daily malware signature download, which you can each turn off, and by checks you start that say so, such as fetching an installer from an HTTPS address. Bigman's private files protect against other users on the computer, not against malware already running as you.

For organizations, **event export** (off by default) writes each Activity entry, a heartbeat, records of starts, stops, settings and policy changes and of a check or destination that stops or starts working, and a record each time an entry to review is closed or reopened (by whom, with which choice) as JSON to the system journal or a file, for a log collector such as a Wazuh agent to forward. Bigman writes them on this computer and sends no records over the network itself. Turning it on in Setup, or with `bigman export set` before you add `--apply`, shows a real record first. Every record names this computer and you: its hostname, an ID derived from its machine ID (never the machine ID itself), and your account name and user ID. Records can also contain paths, hashes and matched script lines, with secrets redacted as above, and `--evidence none` leaves the evidence out. See [docs/export.md](docs/export.md).

An organization can also **lock settings** with a root-owned file, `/etc/bigman/policy.toml`: which automatic checks run, which notifications appear, and where records go and whether they include evidence. When it does, Setup opens by saying that your organization manages Bigman on this computer, what it fixes, exactly what is sent and where, and who to ask; locked settings are shown as set by your organization. Bigman still runs as you, and you can still stop it; your organization sees that it stopped. See [docs/organizations.md](docs/organizations.md).

## More

- [docs/guide](docs/guide/README.md): what goes wrong on Linux computers and what to do about it, in plain words: ten things to do first, [what to do when something ran](docs/guide/something-ran.md), and [every threat with its remedy](docs/guide/mitigations.md)
- [docs/features.md](docs/features.md): every workflow, what it does and the boundary it promises
- [docs/cli.md](docs/cli.md): command reference, quarantine, the rehearsal sandbox, limits and optional tools
- [docs/servers.md](docs/servers.md): `bigman brief` on a server over SSH: new keys, logins, ports, startup files, containers and updates on one page, for you or an AI agent, with an optional hourly timer and alerts
- [docs/canaries.md](docs/canaries.md): decoy files and the monitor
- [docs/export.md](docs/export.md): event export for an organization's log collector: the record schema, the journald and file sinks, delivery and limits
- [docs/organizations.md](docs/organizations.md): for administrators: the policy file that locks settings, what employees are shown, seeing a laptop that went quiet, and the limits
- [docs/browser-extension.md](docs/browser-extension.md): building and connecting the extension
- [docs/development.md](docs/development.md): crates, state, tests and building the desktop app
- [docs/releasing.md](docs/releasing.md): tagging a release and what the packages contain
- [docs/threats](docs/threats/README.md): the threats Bigman addresses and how
- [SECURITY.md](SECURITY.md): reporting a vulnerability

Not implemented: telling which program read a file across the whole system, blocking files as they are opened, cleaning up after an incident, Windows and macOS, and a console or server for monitoring many computers (event export hands records to a log collector the organization already runs, and an administrator's policy file locks settings on each computer; neither enforces anything against the person using it, who can stop Bigman).
