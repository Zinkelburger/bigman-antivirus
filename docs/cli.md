# Command line

> Part of the [Bigman README](../README.md).

## Commands

```sh
bigman doctor
bigman secrets                                  # passwords and tokens in plain files: where and what kind, never the value
bigman inventory                                # extensions, AI skills, MCP servers and packages; --json, --cyclonedx
bigman inventory --find NAME[@VERSION]          # is this here, and where? Exits 1 when it is
bigman inventory --check                        # compare it all with public lists of malicious packages and extensions; --offline
bigman guard on                                 # ask Bigman before npm, pip, cargo and the like install; shows the change, --apply makes it
bigman guard on --apply --wait 7                # leave out npm releases younger than 7 days (3 unless you say)
bigman guard status                             # is it on, where, and how old is the list
bigman guard refresh                            # download the list of malicious packages now
bigman guard allow npm:NAME                     # a package of yours that shares a listed name; disallow takes it back
bigman guard off --apply                        # take the line out again
bigman brief                                    # a server's state on one page, over SSH; --json (docs/servers.md)
bigman scan ~/Downloads
bigman scan ~/Downloads --notify
bigman update
bigman inspect ./install.sh
bigman inspect https://example.org/install.sh
cat ./install.sh | bigman
bigman packages ./project
bigman packages ./downloaded-package.tgz
bigman check ~/Downloads/tool_1.0_amd64.deb   # picks the inspector: archive, launcher, package file, PDF, …
bigman repo-check ./cloned-project
bigman repo-check https://github.com/OWNER/take-home   # read it before you clone it
bigman try ./take-home                      # shell in a disposable container with a copy of it
bigman try --offline --port 3000 ./take-home -- npm start
bigman skills                                   # installed AI skills and plugins
bigman skills --approve REPORT_ID 3             # say you recognise item 3 of that report, as you read it
bigman check ~/Downloads/some-skill.zip         # a skill folder, SKILL.md, archive or OpenCode plugin
bigman lockfile ./package-lock.json --against ./old/package-lock.json
bigman package-sources
bigman package-policy ./project                 # preview
bigman package-policy ./project --apply
bigman changes
bigman changes --accept-baseline REVIEWED_REPORT_ID   # say you recognise the startup files it listed
bigman running                                  # processes, modules and sockets, looked at two ways
bigman running --rows                           # every row with its number, key and pinned details
bigman running --known REPORT_ID 3              # say you recognise row 3, pinned to what it is now
bigman running --forget KEY                     # take that back
bigman stop-watch                               # your programs, and which Bigman will not stop
bigman stop-watch PID                           # preview: what stopping it sends
bigman stop-watch PID --apply                   # stop it and watch a minute for what starts it again
bigman stop-watch --again REPORT_ID --apply     # start it again as it ran (a system service: add --expect from its preview)
bigman harden                                   # suggestions, with what each costs
bigman harden harden.sshd                       # preview: the exact commands and the undo
bigman harden harden.sshd --apply --expect=FINGERPRINT   # a change made as root: the fingerprint the preview printed
bigman harden harden.sshd --undo --expect=FINGERPRINT    # without --expect it prints the undo's preview and fingerprint
bigman harden harden.sshd --keep                # stop suggesting it; --suggest-again
bigman history
bigman history REPORT_ID
bigman --json scan ~/Downloads
bigman usage --on                       # start the usage log (this computer only; names, never paths or arguments)
bigman usage                            # what got used in the last 30 days; --days N, --json for a model, --off
bigman daemon status
bigman daemon stop                      # stop background checks; the app starts them again when it opens
bigman export status                    # what is sent to a log collector and where; --json
bigman export set --journald on         # preview; add --apply to turn the journal sink on
bigman export set --file default --apply
bigman export test                      # one record marked as a test through each sink that is on
bigman export sample                    # fixed sample records, at least one of each kind (event, heartbeat, started, stopped, settings_changed, source_changed, policy_changed, item_closed, item_reopened, test)
bigman policy status                    # the organization's policy in force here, and why a file is not used; --json
bigman policy check policy.toml         # validate a policy file exactly as bigmand reads it; --skip-ownership for a file in a repository
```

`bigman export` talks to `bigmand`, which keeps the export settings; `sample` needs no daemon. `set` takes `--journald on|off`, `--file PATH|default|off`, `--min-severity info|review|high`, `--evidence full|none` and `--heartbeat-secs N` (60 to 86400), shows the preview and changes nothing without `--apply`. `status` exits 1 while a sink is failing, and `test` exits 1 when a sink did not take the test record. The record schema, the sinks and what records contain are in [export.md](export.md). When an organization's policy locks an export setting, a change to it is refused with the setting's name and nothing in that request is applied.

`bigman policy check FILE` reads a policy file the way `bigmand` does, including the test that it and every folder above it belong to root and cannot be written by group or others (skip that test with `--skip-ownership` for a file still in a repository), and prints what it would lock, the contact shown to employees and any ignored keys, in text or with `--json`. It exits 0 when the file would be in force with nothing ignored and 2 otherwise. `bigman policy status` asks `bigmand` what is in force and exits 1 when a file is there but not, or not wholly, in force; without `bigmand` it says what it would apply. The policy file and what it locks are in [organizations.md](organizations.md).

`bigman changes --accept-baseline` records that you recognise the startup files a report listed. It rechecks the saved report’s inventory hash and refuses if anything changed since you read it. The flags keep their names from before the app's wording changed: `--accept-baseline`, `skills --approve` and `running --known` are what the app calls **I recognise this**, and `skills --revoke` and `running --forget` are its **Take back**.

Report-producing commands return **0** when there are no review/high findings and no errors, **1** for review/high findings, and **2** for errors/incomplete coverage. Incomplete wins: a report with findings that is also incomplete returns 2. Informational findings alone do not cause exit 1. A command that stops with an error (`Bigman: …` on stderr, such as no `bigmand` to answer) also returns 2; `bigman try` returns the exit code of the command it ran. `--json` formats reports and inventories; administrative status messages remain text, and `canary list`, `canary create`, `quarantine` and `quarantined` print JSON either way. Piped input is inspection, never execution; it gets the built-in rules only, without ShellCheck, so the same script can read **No findings from these checks** piped and **Incomplete** from `bigman inspect` on a computer without ShellCheck.

Restricted execution requires both the saved report and its exact hash:

```sh
bigman sandbox REPORT_ID --approve-sha256 SHA256_FROM_REPORT
```

The saved file is rehashed before launch. The sandbox exposes system runtime files read-only, uses a disposable home/work directory, clears inherited environment credentials, omits host service/agent sockets, and denies networking through a separate network namespace. It has wall-clock, CPU, address-space, output, descriptor, file-size and UID-relative process limits. The process limit is not a dedicated cgroup quota. If Bubblewrap cannot enforce the profile, execution fails without an unrestricted retry. Missing strace makes behavioral coverage incomplete even if the script finishes.

`bigman try` shows the exact Podman commands and asks before starting (`--yes` skips the question). The folder is copied in with `podman cp`, never mounted, so nothing inside can write to it. `--image` takes a full image name with its registry; `--root` makes the shell root inside the container, for installing system packages, at the cost that an escape would act as your account. The command after `--` runs instead of a shell, and its exit code is returned. In the app, the same preview opens a terminal through `systemd-run --user`, because rootless Podman cannot start under the daemon's no-new-privileges setting.

Inspection fetches use HTTPS, bounded size/time/redirects, public destination checks and DNS pinning through curl. Each redirect is checked. Proxies and curl user configuration are disabled for these fetches. Installers that need private endpoints can be downloaded separately and explicitly inspected as local files.

ClamAV defaults: at most 2,000 regular files, 64 MiB per file, 512 MiB total snapshot data. Archive expansion is limited to 256 MiB, 256 files and nesting depth 16. Symlinks, Bigman state and registered canaries are excluded. Directory walks have a 50,000-entry limit. Limit/encryption detections mean incomplete examination. The app prefers its private definitions after `update`, otherwise ClamAV’s default database configuration applies. Checkup freshness knows the private directory and `/var/lib/clamav`; custom system configurations require separate verification.

Quarantine identifiers and indexed scan items:

```sh
# Item indexes and hashes are in STATE/artifacts/REPORT_ID.scan.json.
# In the app, open the scan in Protect › Files and use Quarantine… on a flagged file.
bigman quarantine REPORT_ID ITEM_INDEX
bigman quarantined
bigman restore QUARANTINE_ID
```

## Optional deterministic tools

```sh
bigman setup clamav                     # preview repository installation; prints its fingerprint
bigman setup clamav --apply --expect=FINGERPRINT
bigman setup shellcheck --apply --expect=FINGERPRINT
bigman setup sandbox --apply --expect=FINGERPRINT   # bubblewrap + strace
bigman setup pdf --apply --expect=FINGERPRINT       # Poppler utilities
bigman setup container --apply --expect=FINGERPRINT # Podman, for bigman try
bigman audit lynis
bigman audit osv ./project              # may query advisory services
bigman audit osquery
bigman yara ./reviewed-rules.yar ./Downloads
```

Install PDFiD/pdf-parser, OSV-Scanner, osquery and YARA-X through their upstream or distro-supported distribution methods. The PDF parser isolation profile supports executables under `/usr/bin` or `/usr/local/bin`; user virtualenv-only tools are not automatically given home-directory access. YARA-X requires a reviewed local rules file; no unreviewed rule feed is fetched.

OSV integration targets its `scan source --format=json` interface. OSV identifies known vulnerabilities, not malware; its advisory queries are an explicit network action. Lynis runs as the user, so privileged checks may be unavailable. OpenSnitch provides its own firewall interface. Bigman does not enable arbitrary firewall rules or run a second system audit collector. Socket/LLM classification is deliberately absent to keep decisions non-AI.
