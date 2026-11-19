# Event export

> Part of the [Bigman README](../README.md).

For organizations whose log collector (a Wazuh agent, Fluent Bit, Vector, rsyslog, a SIEM's own agent) gathers security events. When you turn export on, bigmand writes each Activity entry, a heartbeat and a few lifecycle records as JSON, on this computer, to the system journal, a file, or both. The collector the organization already runs forwards them. Bigman itself sends nothing over the network, and export is off until someone at the keyboard turns it on and has seen a real record.

## Turning it on

In the app: Setup > Sending records to a log collector. Each change opens a preview with the destinations, what records can contain and your newest Activity entry as it would be sent; nothing changes until you confirm, and the result offers Undo.

On the command line, `set` shows the same preview and changes nothing without `--apply`:

```sh
bigman export set --journald on                 # preview
bigman export set --journald on --apply
bigman export set --file default --apply        # ~/.local/state/bigman/export/events.jsonl
bigman export set --file /path/to/events.jsonl --apply
bigman export set --min-severity review --evidence none --heartbeat-secs 600 --apply
bigman export set --journald off --file off --apply
bigman export status                            # settings, each sink's position and last error; --json
bigman export test                              # one record marked as a test through every sink that is on
bigman export sample                            # fixed sample records, one per kind, for integrators
```

`bigman export status` exits 1 while a sink is failing; `bigman export test` exits 1 when a sink did not take the test record.

## Sinks

### System journal (recommended)

Records go to journald over its native protocol, as described in systemd's [Native Journal Protocol](https://systemd.io/JOURNAL_NATIVE_PROTOCOL/), on `/run/systemd/journal/socket`. Each record is one journal entry with these fields:

| Field | Value |
|---|---|
| `MESSAGE` | The record: one line of JSON |
| `SYSLOG_IDENTIFIER` | `bigman` |
| `PRIORITY` | `6` for Info and every lifecycle record, `5` for Review, `4` for High |
| `BIGMAN_SCHEMA` | `bigman.event/1` |
| `BIGMAN_KIND` | The record's `kind` |
| `BIGMAN_RULE` | The rule ID, only when the entry has one |
| `BIGMAN_SEVERITY` | `info`, `review` or `high`, only on timeline entries |

An entry too large for one datagram is passed in a sealed memory file, as systemd's own client does. A collector should trust what journald adds itself, never fields inside `MESSAGE`: `_UID` (the account bigmand runs as), `_PID`, `_EXE` (the bigmand binary, normally `/usr/bin/bigmand` or `~/.local/bin/bigmand`), `_COMM`, `_BOOT_ID` and `_HOSTNAME`. Any program running as the same account can write to the journal with `SYSLOG_IDENTIFIER=bigman`; `_EXE` is what tells those apart from bigmand. An unprivileged account cannot change or delete journal entries once written.

To read them: `journalctl -t bigman -o cat`. Where your journal is persistent (`/var/log/journal` exists, the default on Fedora), you can read entries written by your own account; reading everyone's needs membership of `systemd-journal`, `adm` or `wheel`, which a collector running as root has.

### File

JSON lines appended to a file, by default `$XDG_STATE_HOME/bigman/export/events.jsonl` (`~/.local/state/bigman/export/events.jsonl`). The folder is created mode 0700 and the file 0600, and a folder that is a symlink, belongs to someone else or is open to other users is refused, as Bigman's own state folder is. Before a write would take the file past 10 MiB it is renamed to `events.jsonl.1` (`.1` to `.2`, `.2` to `.3`, the old `.3` dropped) and a new file is started, so a collector tailing by name follows it. Each record is one `write`, and data is flushed to disk before the position moves on.

The account that runs Bigman can edit or delete this file. Use it for collectors that cannot read the journal, and prefer the journal where an organization needs records it can trust.

## Records: schema `bigman.event/1`

One JSON object per line, UTF-8, no newline inside a record. Everything is under one top-level key, `bigman`, so a collector's flattened names are `bigman.<field>`. Fields that do not apply are left out, never `null`. Within `/1` fields may be added but are never renamed or given another type; a change of that kind moves to `bigman.event/2`. Collectors should ignore fields they do not know.

`bigman export sample` prints one record of each kind (and a second timeline entry without the optional fields); [tests/golden/export-sample.jsonl](../tests/golden/export-sample.jsonl) keeps the same lines.

### Every record

| Field | Type | Meaning |
|---|---|---|
| `schema` | string | `bigman.event/1` |
| `kind` | string | `event` (a timeline entry), `heartbeat`, `started`, `stopped`, `settings_changed`, `test` |
| `id` | string | Unique and stable: a collector can drop a record it already has by this. See below |
| `at` | string | When, RFC 3339 in UTC to the second with `Z`: `2026-11-19T14:02:11Z` |
| `host` | string | The kernel hostname |
| `host_id` | string | Present when `/etc/machine-id` is readable: the first 32 lowercase hex characters of HMAC-SHA256 with the machine ID as read (trimmed) as the key and `bigman.export.host/1` as the message. The machine ID itself is never sent; systemd's [machine-id](https://www.freedesktop.org/software/systemd/man/latest/machine-id.html) page asks that it be treated as confidential |
| `user` | string | The account name, when it can be looked up |
| `uid` | number | The account's user ID |
| `version` | string | Bigman's version |
| `store_id` | string | 16 hex characters, random per Bigman event store. A new value means Bigman's data was deleted or a separate profile (`--state`) is running, and `event_id` started again from 1 |
| `summary` | string | One plain sentence. For a timeline entry, exactly the Activity text |

`id` is `<host_id>:<uid>:<store_id>:<event_id>` for a timeline entry and `<host_id>:<uid>:<store_id>:<kind>:<n>` for the others, where `n` is the queued record's number for `started`, `stopped` and `settings_changed`, the Unix time in seconds for `heartbeat` and in milliseconds for `test`. Without a `host_id`, the hostname takes its place.

### `event`: a timeline entry

Every observation is a row in Bigman's timeline with an increasing number, repeats included, and every row is a record.

| Field | Type | When present |
|---|---|---|
| `event_id` | number | Always. Increases with each entry in this store |
| `source` | string | Always: `network`, `listener`, `receipt`, `startup`, `canary`, `denial`, `flatpak`, `container`, `scan`, `download`, `project`, `advisory`, `extension`, `import`, `ssh`, `skill`, `running`. New sources may be added |
| `rule` | string | When the entry comes from a rule; the rule's stable ID, explained in [rules.md](rules.md) |
| `severity` | string | Always: `info`, `review` or `high` |
| `level` | number | Always: 1, 2 or 3 for the same, to compare as numbers |
| `evidence` | string | Unless `evidence` is set to `none`: verbatim detail, control characters escaped as in Activity, at most 8 KiB (8,192 bytes), cut on a character boundary |
| `evidence_truncated` | bool | With `evidence`: true when it was cut |
| `key` | string | Always: what makes two observations the same thing |
| `first_seen` | bool | Always: true the first time this key is seen |
| `seen_before` | number | Always: how many times the key was seen before; 0 when `first_seen` |
| `first_at` | string | Always: when the key was first seen, RFC 3339 |
| `link` | object | When the entry has a report or install receipt: `{"kind":"report","id":"…"}` or `{"kind":"receipt","id":"…"}`. The report stays on this computer |

### `heartbeat` and `started`

A heartbeat goes to each working sink at the configured interval (default 300 seconds, 60 to 86,400), and at once when a sink is turned on. `started` has the same body and is written when bigmand starts with export on. A missing heartbeat is how an organization sees that Bigman stopped without saying so.

| Field | Type | Meaning |
|---|---|---|
| `interval_secs` | number | Seconds until the next heartbeat |
| `uptime_secs` | number | Seconds since bigmand started (0 in `started`) |
| `managed` | bool | Whether an administrator's policy file is in force. Always false in this version |
| `policy_sha256` | string | The policy file's SHA-256, when `managed` |
| `checks` | object | Each automatic check you can switch, by name, and whether it is on: `check_updates`, `watch_downloads`, `watch_projects` |
| `export` | object | What export is set to: `journald` (bool), `file` (bool), `min_severity` (string), `evidence` (`full` or `none`) |
| `sources` | array | Each collector's health: `{name, ok, off, why?}`. `off` is a check you turned off, not a gap; `ok: false` is a gap, with `why` one of `tool_missing`, `permission_denied`, `needs_helper`, `limit_reached`, `cancelled`, `unreadable`, `failed`, `not_applicable`, `daemon_unavailable`. The sinks are listed too, as `export_journald` and `export_file`, so a heartbeat on one sink shows the other failing |
| `last_event_id` | number | The newest timeline entry, when there is one |

### `stopped`

Written when bigmand stops normally. `reason` is `request` (Setup, the tray, `bigman daemon stop`), `signal` (SIGTERM or SIGINT, as at logout or `systemctl --user stop`) or `error` (the socket server failed). A kill or a crash leaves no `stopped` record, only a gap in heartbeats.

### `settings_changed`

One record per field when a setting changes, from Setup, the tray or the CLI, so turning monitoring down is itself visible. `setting` names the field as `<group>.<field>`: `checks.check_updates`, `checks.watch_downloads`, `checks.watch_projects`, `notifications.findings`, `notifications.new_connections`, `notifications.new_listeners`, `notifications.packages`, `notifications.denials`, `export.journald`, `export.file`, `export.min_severity`, `export.evidence`, `export.heartbeat_secs`. `from` and `to` are strings (`"true"`, `"false"`, `"info"`, `"300"`, a path); one is left out when the value was or becomes unset, as `export.file` is when the file is off. Pausing notifications from the tray is not recorded: Activity and the export keep every entry while paused.

Turning a sink off writes its own `settings_changed` record to that sink before it closes.

### `test`

`bigman export test` sends one record with `kind: "test"` and the summary "Test record from bigman export test; not a finding". It is not queued: it goes only to the sinks that are on at that moment, and the command reports each one's result.

## Delivery

- **At least once.** Each sink has a position, kept in Bigman's store: the last timeline entry and the last queued lifecycle record it has. A record counts only once the sink took it (the file sink after the data is on disk). After a crash, a kill or a failure part way through a batch, the sink gets everything after its position again, so a collector can see a record twice and should drop repeats by `id`.
- **From now.** A sink turned on starts at the newest entry; earlier Activity is not sent. A file sink pointed at another file starts afresh.
- **Failures.** A sink that cannot write keeps its position and is retried after 2, 4, 8 … seconds, at most every five minutes. Meanwhile it shows in Setup (What is collected, and Sending records to a log collector) and in `bigman export status`, and every heartbeat carries it under `sources`. Timeline entries stay in Bigman's store, so nothing is lost while a sink is down; queued lifecycle records are kept for 30 days.
- **Never in the way.** Sending runs on its own thread. A slow or stuck journal delays only the export (each send gives up after 2 seconds and is retried); Bigman's checks and Activity carry on.
- **Order.** Each sink gets queued lifecycle records first, then timeline entries in `event_id` order. Use `at` for time order across kinds.
- **On the way out.** At a normal stop bigmand gives each sink up to 3 seconds to take what is left, the `stopped` record included; what does not make it goes at the next start.
- **Filtering.** Timeline entries below `min_severity` are skipped (their position still moves on). Heartbeats and lifecycle records are always sent.

## What records contain, and how to send less

Records can contain file paths (and so user and project names), file hashes, program names and command lines, network addresses and ports, package names and versions, and, in `evidence`, the lines of scripts, launchers and configuration files a rule matched. They never contain whole files, file contents beyond the evidence, or the machine ID.

To send less:

- `bigman export set --evidence none` leaves `evidence` and `evidence_truncated` out of every record. Summaries and keys can still name paths and programs.
- `bigman export set --min-severity review` (or `high`) sends only those timeline entries.
- Turn off a sink, or all of export, at any time; that is written as a last record.

## Limits

- **Bigman runs as you.** You (and any program running as you) can turn export off, stop bigmand, edit or delete the export file, and write journal entries that claim to be from Bigman. What an organization can rely on: journald's own `_UID` and `_EXE` fields, `settings_changed` and `stopped` records, and gaps in heartbeats. A policy file that locks these settings is planned; it still cannot stop the account from stopping Bigman.
- **Not a transport.** Bigman writes locally and does not forward, buffer remotely, encrypt or sign records; that is the collector's job.
- **Only what Bigman sees.** Records are Bigman's timeline. A source that cannot read (shown as a gap) produces no records for that time; the heartbeat says so.
- **The file sink is not tamper-evident**, and its rotation keeps at most about 40 MiB.

## For integrators

- Test against `bigman export sample` or [tests/golden/export-sample.jsonl](../tests/golden/export-sample.jsonl).
- Match on `bigman.schema == "bigman.event/1"`; compare `bigman.level` numerically; group by `bigman.kind`; alert on `first_seen` with `level >= 2`; treat `kind == "settings_changed"` with `to == "false"` on a `checks.` or `export.` setting, and a missing heartbeat for more than two intervals, as worth a look.
- De-duplicate on `bigman.id`.
