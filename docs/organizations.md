# Bigman for organizations

> Part of the [Bigman README](../README.md).

For an administrator who installs Bigman on employees' Linux laptops and wants to fix which checks run and where records go. Bigman stays a tool for the person at the keyboard: it runs as them, shows them everything it does, and tells them plainly that an organization manages it.

## What Bigman gives an organization, and what it does not

It gives you three things:

1. **Records in a documented format.** Each Activity entry, a heartbeat and lifecycle records (started, stopped, a setting changed, a source changed, the policy changed) as `bigman.event/1` JSON, written on the laptop to the system journal or a file. The log collector you already run (a Wazuh agent, Fluent Bit, Vector, rsyslog, your SIEM's own agent) forwards them. See [export.md](export.md).
2. **Settings you lock** with a root-owned file, `/etc/bigman/policy.toml`: which automatic checks run, which notifications appear, and where records are written and what they contain.
3. **A heartbeat** that says Bigman is running, which checks are on, whether your policy is in force and which version of it.

It does not give you a server, a console, agent enrolment or remote control. There is nothing to connect to: **your SIEM is the console**. Bigman sends nothing over the network itself, cannot be told to run a scan, change a setting or fetch a file from a distance, and is not an EDR: it observes and explains; it does not block, quarantine on its own or respond to incidents.

## Installing

Install the system package from the [latest release](https://github.com/Zinkelburger/bigman-antivirus/releases/latest) (`.deb`, `.rpm` or Arch `PKGBUILD`) with your configuration management, as you would any other package. The system package matters: it puts `bigmand` at `/usr/bin/bigmand`, a path the employee cannot write, which is what lets a collector tell records from the real daemon apart from ones the employee forged (journald's `_EXE` field; see [export.md](export.md#system-journal-recommended)). A copy built or unpacked under `~/.local` has an `_EXE` the employee controls.

`bigmand` is a per-user service. It starts when the employee opens Bigman, or at login once the background services are installed (Setup › Background services, or `bigman services --apply`). Enabling it for every user from the package is not part of this release.

## The policy file

`/etc/bigman/policy.toml`. A key that is present is **locked** to its value; a key that is left out stays the employee's choice. [packaging/policy.example.toml](../packaging/policy.example.toml) has every key, commented; the packages install it as `/usr/share/doc/bigman/policy.example.toml`. No package creates `/etc/bigman` or a policy file: you create both, owned by root and not writable by group or others, or the file is refused as untrusted.

```toml
[checks]
check_updates = true
watch_downloads = true
watch_projects = true

[notifications]
findings = true

[export]
journald = true
min_severity = "info"
evidence = "full"
heartbeat_secs = 300

[contact]
name = "IT Security"
email = "security@example.com"
url = "https://intranet.example/security"
```

| Key | Type | Meaning |
|---|---|---|
| `checks.check_updates` | true/false | The daily security-update check (downloads public advisory data; no package list is sent) |
| `checks.watch_downloads` | true/false | Check each new file in Downloads |
| `checks.watch_projects` | true/false | Check each new project folder in `~/Projects`, `~/src`, `~/code` or Downloads |
| `checks.update_signatures` | true/false | Download ClamAV's malware signatures once a day into Bigman's private folder (public data; nothing is sent) |
| `notifications.findings` | true/false | Desktop notifications for anything rated Review or High |
| `notifications.new_connections` | true/false | … for a program reaching the network or somewhere new for the first time |
| `notifications.new_listeners` | true/false | … for a program starting to listen |
| `notifications.packages` | true/false | … for package changes |
| `notifications.denials` | true/false | … for SELinux and AppArmor denials |
| `export.journald` | true/false | Write records to the system journal (recommended) |
| `export.file` | path or `false` | Write records as JSON lines to this file; `%u` is the user name, `%h` the home folder, `%%` a percent sign. `false` keeps the file sink off |
| `export.min_severity` | `"info"`, `"review"`, `"high"` | Timeline entries below this are not sent; heartbeats and lifecycle records always are |
| `export.evidence` | `"full"`, `"none"` | Whether records include each entry's evidence (matched lines, up to 8 KiB) |
| `export.heartbeat_secs` | 60 to 86400 | Seconds between heartbeats |
| `contact.name`, `contact.email`, `contact.url` | text, one line each | Shown to the employee in Setup as who to ask |

Notifications only choose what interrupts the employee; Activity and the export keep every entry whatever they say.

### When Bigman uses the file

Only when the file and every folder above it (`/etc/bigman`, `/etc`, `/`) belong to root and cannot be written by group or others, and none of them is a symbolic link. The file must be readable by the employee's account: install it mode 0644.

```sh
sudo install -D -o root -g root -m 0644 policy.toml /etc/bigman/policy.toml
```

`bigmand` reads it at start and again about once a second, so an edit is in force within a second, without a restart, and always before the next heartbeat. Write it atomically, as a temporary file renamed into place, so a half-written file is never read.

### Checking a file

```sh
bigman policy check policy.toml --skip-ownership     # in your repository: everything but the ownership test
bigman policy check /etc/bigman/policy.toml          # on a laptop: exactly as bigmand reads it
bigman --json policy check /etc/bigman/policy.toml   # the same as JSON
bigman policy status                                 # what bigmand applies now, and why not; --json
```

`check` exits 0 when the file would be in force with nothing ignored and 2 otherwise, so it can gate a deployment. `status` exits 1 when a file is there but not (wholly) in force. Both print the SHA-256 the heartbeat will carry.

### When the file is not right

| Case | What happens | Where you see it |
|---|---|---|
| A section or key Bigman does not know (a typo, or a key from a newer version) | Ignored; the rest applies | `policy_unknown` in every heartbeat and policy_changed record; `bigman policy check` and Setup name it |
| A value of the wrong type or out of range (`watch_downloads = "yes"`, `heartbeat_secs = 10`) | That setting stays the employee's choice; the rest applies | `policy_invalid` in heartbeats and records, with the reason in `check` and Setup |
| TOML that does not parse | Nothing applies | `policy_error: "invalid"`, `managed: false`; the parser's message in `check`, `status` and Setup |
| Owned by someone other than root, or writable by group or others (the file or a folder above it) | Nothing applies | `policy_error: "untrusted"` |
| A symbolic link (the file or a folder above it) | Nothing applies | `policy_error: "symlink"` |
| Cannot be read (mode 0600, not a regular file, over 64 KiB, not UTF-8) | Nothing applies | `policy_error: "unreadable"` |
| The file disappears | Nothing applies; the employee's own settings come back | A policy_changed record with `from` and no `to`, `lowered: true`; heartbeats then say `managed: false` |

In every case `bigmand` keeps running, Setup tells the employee, and the fact reaches your SIEM in the next record. A file that was in force and stops being usable is never kept in force from memory: what applies is always what the file says now, so a laptop's behaviour does not depend on when `bigmand` last started.

### What a locked setting does

A request to change a locked setting, from Setup, the tray or the command line, is refused whole with a sentence that names it, for example: “Check new downloads” is set by your organization and cannot be changed here (checks.watch_downloads in /etc/bigman/policy.toml). Nothing was changed. Other settings in the same request are not applied either; the employee changes them on their own.

The employee's own choice for a locked setting is kept. If the policy goes away or stops locking it, their choice applies again, and that is recorded.

## Choosing the sink

Use the journal (`export.journald = true`). journald stamps the sending process's `_UID` and `_EXE` itself and the employee cannot change or delete entries, so a collector that filters on `_EXE=/usr/bin/bigmand` gets records only the real daemon wrote. The file sink is for collectors that cannot read the journal: the employee can edit or delete the file, and a Wazuh agent skips what is already in a file it finds for the first time. Details are in [export.md](export.md#sinks).

The Wazuh pack (rules, agent configuration and a missing-heartbeat check) lives under `integrations/wazuh/` on the branch that adds it; its README covers installation on the manager and agents.

## What employees are shown

Setup opens with a panel whenever a policy file is there:

- **Managed by your organization**: that the organization manages Bigman on this computer; which checks and notifications it keeps on or off; exactly what is written, where, and whether evidence is included (or that nothing is sent); any lines of the file that are not used; who to ask (`[contact]`); that the settings come from `/etc/bigman/policy.toml`; and that Bigman still runs as them, can be stopped by them, and that a stop is visible to the organization.
- **Your organization's settings file is not used**, with the reason and the error verbatim, when the file is there but refused.

The panel opens with one plain statement: who manages Bigman, how many settings it decides, and what it receives. Every locked setting is shown as its state (On or Off), marked **Set by your organization**, not as a switch. Export changes that would alter a locked setting are not offered. The status strip says **Managed by** the contact's name (or "your organization") and opens Setup. Overview's list of steps left asks the employee only to look through their startup files and mark them as known; installing tools and joining groups are left to whoever looks after the computer, and Setup's readiness checklist still shows them with their action. Things an administrator might want to decide that a policy cannot express yet (which tools are installed, the startup files of the system as a fleet baseline, canaries, hardening exceptions, quarantine and restore) stay the employee's, in the same places as on an unmanaged computer. Nothing about being managed is hidden, and the wording neither adds to nor leaves out what is sent: records are the employee's Activity entries, heartbeats and lifecycle records; whole files and Bigman's reports are not sent.

## Seeing a laptop that went quiet or was turned down

From the records you already collect:

| Signal | Field | What it means |
|---|---|---|
| Policy in force | heartbeat `managed: true` and `policy_sha256` equal to the SHA-256 of the file you deployed | Your policy is applied. Alert on anything else |
| Policy not used | heartbeat `policy_error` | The file is there but refused; see the table above |
| Parts ignored | heartbeat `policy_unknown`, `policy_invalid` | The laptop's Bigman does not know a key, or a value is wrong |
| A test file in use | heartbeat `policy_path` | `bigmand` was started with `--policy-path` (below); it never reports `managed: true` |
| Checks off | heartbeat `checks` | Each automatic check and whether it is on |
| Something turned down | `settings_changed` with `lowered: true`; `by` says whether the user (Setup, tray, CLI) or the policy did it | A check, notification category or sink turned off, the file cleared, `min_severity` raised, evidence left out or heartbeats spaced further apart |
| The policy changed | `policy_changed`: `from` and `to` (the old and new SHA-256), `locked`, `lowered` (a setting locked before is not now), `policy_error` | The file appeared, changed, disappeared or became unusable. A change made while `bigmand` was stopped is recorded when it next starts |
| Bigman stopped | `stopped` with `reason` | A normal stop (`request`, `signal`) |
| Bigman went quiet | no heartbeat for two intervals | A kill, a crash, a laptop that is off, or a collector problem. Rules that match records cannot see this; it needs a check on the collector's side (the Wazuh pack ships one) |
| Restarted after a kill | `started` with `previous.clean: false` | It stopped without saying so |

`bigman export sample` prints one record of each kind, a policy_changed and a managed heartbeat included.

## The limit

**The daemon runs as the employee.** The employee can stop it, run a modified copy, or edit its store, and so change what it applies and what it reports. A policy therefore prevents accidental and casual changes and makes deliberate ones visible, through `settings_changed`, `policy_changed` and `stopped` records and heartbeats that stop or change. **It is not a control against a determined insider.** Anything that has to hold against the employee needs a root-owned component enforcing it, and Bigman does not have one for settings.

What a policy cannot do at all: nothing in it runs a command, changes the system, or hides anything from the employee.

## Open decisions

These are recorded as open owner decisions in the implementation plan (Part K) and are not settled by this release:

- **A policy can turn export on without the employee confirming it.** Bigman's product principle 5 says nothing leaves the machine unless the user configured it and saw what will be sent. When `[export]` in the policy turns a sink on, the employee is told in Setup what is sent and where, but does not confirm a preview first. Whether that is an accepted exception for a root-owned policy, or the employee must see the preview once, is undecided.
- **Nothing enforces settings against the employee.** See the limit above: a root-owned enforcer is not part of Bigman.

## Trying a policy without root

`bigmand --policy-path FILE` reads another file instead of `/etc/bigman/policy.toml`, and accepts one the employee's own account owns as well as root (every folder above it still must not be writable by group or others). It is enforced exactly the same way, which is what Bigman's own tests use. It cannot pass for your policy: every heartbeat and `started` record then carries `policy_path` with that file, and `managed` is always `false`, so a laptop running with it looks unmanaged in your SIEM. Setup says a test file is in use.
