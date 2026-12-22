# Event export

> Part of the [Bigman README](../README.md).

For organizations whose log collector (a Wazuh agent, Fluent Bit, Vector, rsyslog, a SIEM's own agent) gathers security events. When you turn export on, bigmand writes each Activity entry, each time an entry to review is closed or reopened, a heartbeat and a few lifecycle records as JSON, on this computer, to the system journal, a file, or both. The collector the organization already runs forwards them. Bigman itself sends nothing over the network. Export is off until someone at the keyboard turns it on, or until an administrator's policy file turns it on ([organizations.md](organizations.md)). A policy needs nobody at the keyboard, so when one turns a sink on, adds one, lowers `min_severity` or includes evidence that was left out, bigmand says what is now sent and where in an Activity entry and one desktop notification, and `bigman export status` names the file and the settings it fixes (the status the app reads carries the same, as `fixed_by`).

## Turning it on

In the app: Setup > What leaves this computer > Sending records to a log collector. Each change opens a preview with the destinations, what records can contain and your newest Activity entry as it would be sent; nothing changes until you confirm, and the result offers Undo.

On the command line, `set` shows the same preview and changes nothing without `--apply`. With `--apply` it makes the change at once and prints only the result, without the preview or a record, so run it without `--apply` first to see what will be sent:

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

An organization can fix any of these settings in `/etc/bigman/policy.toml` ([organizations.md](organizations.md)). Setup then shows them as set by your organization, and a change to one is refused, with its name, from the app and the command line alike.

## Sinks

### System journal (recommended)

Records go to journald over its native protocol, as described in systemd's [Native Journal Protocol](https://systemd.io/JOURNAL_NATIVE_PROTOCOL/), on `/run/systemd/journal/socket`. Each record is one journal entry with these fields:

| Field | Value |
|---|---|
| `MESSAGE` | The record: one line of JSON |
| `SYSLOG_IDENTIFIER` | `bigman` |
| `PRIORITY` | `6` for Info and every record that is not a timeline entry (closings included, whatever the item's rating), `5` for Review, `4` for High |
| `BIGMAN_SCHEMA` | `bigman.event/1` |
| `BIGMAN_KIND` | The record's `kind` |
| `BIGMAN_RULE` | The rule ID, only when the record has one: a timeline entry from a rule, or a closing of such an entry |
| `BIGMAN_SEVERITY` | `info`, `review` or `high`, only on timeline entries |

`BIGMAN_RULE` and `BIGMAN_SEVERITY` are left out when the record has none, never sent empty. Bigman does not send `SYSLOG_PID`, so collectors use the `_PID` journald records itself. An entry too large for one datagram is passed in a sealed memory file, as systemd's own client does, though records are kept under 60,000 bytes (see below).

What journald adds itself can be trusted; fields inside `MESSAGE` cannot: `_UID` (the account bigmand runs as), `_PID`, `_EXE` (the bigmand binary), `_COMM`, `_BOOT_ID` and `_HOSTNAME`. Any program running as the same account can write to the journal with `SYSLOG_IDENTIFIER=bigman`; `_EXE` is what tells those apart from bigmand. It names the program that wrote the entry, not which instance of it: the same account can start `/usr/bin/bigmand --state DIR` with a data folder of its own, and that instance's records have the same `_EXE` and `_UID`, with a `store_id` of their own (see [Limits](#limits)). An unprivileged account cannot change or delete journal entries once written.

Where that check happens matters. A Wazuh agent reading the journal forwards only the message, the identifier, the host and the PID to its manager, so a manager-side rule cannot see `_EXE` or `_UID`. Filter at the agent instead, on `_EXE=/usr/bin/bigmand` (and `_UID` if you want one account): that needs Bigman installed from the system package, so the binary lives in a path the account cannot write. A bigmand run from `~/.local/bin` or a build folder has an `_EXE` the account controls. For Wazuh specifics, including the agent configuration and how its filtered journald block affects a journald block the agent already has, see the [Wazuh pack's README](../integrations/wazuh/README.md).

To read them: `journalctl -t bigman -o cat`. Where your journal is persistent (`/var/log/journal` exists, the default on Fedora), you can read entries written by your own account; reading everyone's needs membership of `systemd-journal`, `adm` or `wheel`, which a collector running as root has.

### File

JSON lines appended to a file, by default `$XDG_STATE_HOME/bigman/export/events.jsonl` (`~/.local/state/bigman/export/events.jsonl`). The folder is created mode 0700 and the file 0600, and a folder that is a symlink, belongs to someone else or is open to other users is refused, as Bigman's own state folder is, and so is a file that already holds something other than Bigman's records (an empty file is fine), so a mistyped path cannot append to, change the mode of or rename another file. Before a write would take the file past 10 MiB it is renamed to `events.jsonl.1` (`.1` to `.2`, `.2` to `.3`, the old `.3` dropped) and a new file is started, so a collector tailing by name follows it. Each record is one `write`, and data is flushed to disk before the position moves on; a file about to be renamed is flushed first. A write that stops part way (a full disk, a kill) leaves the start of a record at the end of the file. The record is sent again whole, and bigmand first ends the fragment with a newline, so a collector reads one line it cannot parse and then every record intact; the fragment is not cut off, because a file that shrinks makes a collector following it start over.

The account that runs Bigman can edit or delete this file. Use it for collectors that cannot read the journal, and prefer the journal where an organization needs records it can trust. A Wazuh agent opens a file it has never seen before at its end, so records already in the file when the agent first finds it are not collected; the journal has no such gap. Rotation loses nothing there: after the rename the agent finishes the renamed file through the handle it has open and reads the new file from its beginning, with no records missed or repeated.

## Records: schema `bigman.event/1`

One JSON object per line, UTF-8, no newline inside a record, never longer than 60,000 bytes (Wazuh cuts lines and journal messages at about 64 KiB including its own prefix). Everything is under one top-level key, `bigman`, so a collector's flattened names are `bigman.<field>`. Fields that do not apply are left out, never `null`. Within `/1` fields may be added but are never renamed or given another type; a change of that kind moves to `bigman.event/2`. Collectors should ignore fields they do not know.

`bigman export sample` prints one record of each kind (and a second timeline entry without the optional fields, and a second `settings_changed` made by a policy); [tests/golden/export-sample.jsonl](../tests/golden/export-sample.jsonl) keeps the same lines.

### Every record

| Field | Type | Meaning |
|---|---|---|
| `schema` | string | `bigman.event/1` |
| `kind` | string | `event` (a timeline entry), `heartbeat`, `started`, `stopped`, `settings_changed`, `source_changed`, `policy_changed`, `item_closed`, `item_reopened`, `test` |
| `id` | string | Unique within a store and stable: a record sent twice has the same `id`, so a collector can drop one it already has. See below, including the one case that can repeat |
| `at` | string | When, RFC 3339 in UTC to the second with `Z`: `2026-11-19T14:02:11Z` |
| `host` | string | The kernel hostname as it was when bigmand started. A hostname changed later shows from bigmand's next start; journald's own `_HOSTNAME` is current |
| `host_id` | string | Present when `/etc/machine-id` is readable: the first 32 lowercase hex characters of HMAC-SHA256 with the machine ID as read (trimmed) as the key and `bigman.export.host/1` as the message. The machine ID itself is never sent; systemd's [machine-id](https://www.freedesktop.org/software/systemd/man/latest/machine-id.html) page asks that it be treated as confidential |
| `user` | string | The account name, when it can be looked up (once, when bigmand starts) |
| `uid` | number | The account's user ID |
| `version` | string | Bigman's version |
| `store_id` | string | 16 hex characters, random per Bigman event store. A new value means Bigman's data was deleted or a separate profile (`--state`) is running, and `event_id` started again from 1 |
| `summary` | string | One plain sentence. For a timeline entry, exactly the Activity text |
| `truncated` | bool | Present (true) only when `summary` or `key` was shortened, or `policy_unknown` or `policy_invalid` lost entries from the end, to keep the record under 60,000 bytes |

`id` is `<host_id>:<uid>:<store_id>:<event_id>` for a timeline entry and `<host_id>:<uid>:<store_id>:<kind>:<n>` for the others, where `n` is the queued record's number for `started`, `stopped`, `settings_changed`, `source_changed`, `policy_changed`, `item_closed` and `item_reopened`, and for `heartbeat` the Unix time in seconds when it was sent, or one more than the last heartbeat's number when that would repeat it (the clock was set back, or two fall in one second); the last number is kept in the store, so this holds across restarts. For `test` it is the Unix time in milliseconds, the one `id` that can repeat: only if the clock is set back between two `bigman export test` runs. Without a `host_id`, the hostname takes its place.

### `event`: a timeline entry

Every entry in Activity is a row in Bigman's timeline with an increasing number. Something entered again is a row of its own, counted in `seen_before`. Not everything a check sees is entered: a state that has not changed since the last check (a program that keeps listening, the same result of a scheduled check) is entered once, and comes again only when it changes or goes away and comes back. Every row at or above `min_severity` that is entered while export is on is a record; rows from before it was turned on are not sent.

| Field | Type | When present |
|---|---|---|
| `event_id` | number | Always. Increases with each entry in this store |
| `source` | string | Always: `network`, `listener`, `receipt`, `startup`, `canary`, `denial`, `flatpak`, `container`, `scan`, `download`, `project`, `advisory`, `extension`, `import`, `ssh`, `skill`, `running`, `hardening` (a hardening suggestion rated Review or High, entered when it becomes open), `policy` (the policy file turned export on or made it send more; always Info). New sources may be added |
| `rule` | string | When the entry comes from a rule; the rule's stable ID, explained in [rules.md](rules.md) |
| `severity` | string | Always: `info`, `review` or `high` |
| `level` | number | Always: 1, 2 or 3 for the same, to compare as numbers |
| `evidence` | string | Unless `evidence` is set to `none`: verbatim detail, control characters escaped as in Activity, at most 8 KiB (8,192 bytes), cut on a character boundary |
| `evidence_truncated` | bool | With `evidence`: true when it was cut, to 8 KiB or further to keep the record under 60,000 bytes |
| `key` | string | Always: what makes two observations the same thing |
| `first_seen` | bool | Always: true the first time this key is seen |
| `seen_before` | number | Always: how many times the key was seen before; 0 when `first_seen` |
| `first_at` | string | Always: when the key was first seen, RFC 3339 |
| `link` | object | When the entry has a report or install receipt: `{"kind":"report","id":"…"}` or `{"kind":"receipt","id":"…"}`. The report stays on this computer |

### `heartbeat` and `started`

A heartbeat goes to each working sink at the configured interval (default 300 seconds, 60 to 86,400), and at once when a sink is turned on. The interval is counted from the last heartbeat a sink took, on a clock that setting the time of day does not move (`CLOCK_BOOTTIME`, which also counts time asleep, so one is due as soon as a laptop wakes after longer than the interval). A heartbeat that no sink took stays due and goes out with the first send that works. `started` has the same body and is written when bigmand starts with export on. A missing heartbeat is how an organization sees that Bigman stopped without saying so.

| Field | Type | Meaning |
|---|---|---|
| `interval_secs` | number | Seconds until the next heartbeat |
| `uptime_secs` | number | Seconds since bigmand started (0 in `started`) |
| `managed` | bool | Whether an administrator's policy file (`/etc/bigman/policy.toml`) is in force ([organizations.md](organizations.md)). Parts of it may still be ignored; see the next fields |
| `policy_sha256` | string | The policy file's SHA-256, when `managed`: compare it with the file you deployed |
| `policy_error` | string | When a policy file is there but not in force: `untrusted` (it or a folder above it is not owned by root, or can be written by group or others), `symlink`, `unreadable` or `invalid` (not TOML). `managed` is then false |
| `policy_unknown` | array of strings | Keys in the policy this version does not know, ignored (`checks.watch_everything`, `telemetry`). Left out when there are none |
| `policy_invalid` | array of strings | Keys whose value was refused (wrong type, out of range). Those settings stay the user's choice, except `export.evidence` and `export.min_severity`, which are held at `none` and `high` until the file is corrected, so a mistyped value never sends more than was meant. Left out when there are none |
| `policy_path` | string | The policy file bigmand reads, only when it is not `/etc/bigman/policy.toml` (bigmand was started with `--policy-path` to try a file). `managed` is then always false, whatever the file says |
| `checks` | object | Each automatic check you can switch, by name, and whether it is on (as in effect, policy included): `check_updates`, `watch_downloads`, `watch_projects`, `update_signatures`, `check_installs` |
| `export` | object | What export is set to: `journald` (bool), `file` (bool), `min_severity` (string), `evidence` (`full` or `none`) |
| `sources` | array | Each collector's health: `{name, ok, off, why?}`. `off` is a check you turned off, not a gap; `ok: false` is a gap (for `signatures`, `tool_missing` while ClamAV is not installed and signature updates are on), with `why` one of `tool_missing`, `permission_denied`, `needs_helper`, `limit_reached`, `cancelled`, `unreadable`, `failed`, `not_applicable`, `daemon_unavailable`. The sinks are listed too, as `export_journald` and `export_file`, so a heartbeat on one sink shows the other failing |
| `last_event_id` | number | The newest timeline entry, when there is one |
| `previous` | object | `started` only, when known: `{"at": "<RFC 3339>", "clean": <bool>}`, when bigmand last stopped and whether that was a normal stop. After a kill, crash or power loss, `clean` is false and `at` is the last time it was seen running (within about 5 seconds) |

### `stopped`

Written when bigmand stops normally. `reason` is `request` (Setup, the tray, `bigman daemon stop`), `signal` (SIGTERM or SIGINT, as at logout or `systemctl --user stop`) or `error` (the socket server failed). A kill or a crash leaves no `stopped` record, only a gap in heartbeats.

### `settings_changed`

One record per field when a setting changes, from Setup, the tray or the CLI, or because a policy appeared, changed or went away, so turning monitoring down is itself visible.

| Field | Type | Meaning |
|---|---|---|
| `setting` | string | `checks.check_updates`, `checks.watch_downloads`, `checks.watch_projects`, `checks.update_signatures`, `checks.check_installs`, `notifications.findings`, `notifications.minor_findings`, `notifications.new_connections`, `notifications.new_listeners`, `notifications.packages`, `notifications.denials`, `export.journald`, `export.file`, `export.min_severity`, `export.evidence`, `export.heartbeat_secs` |
| `from`, `to` | bool, string or number | The value before and after: a JSON boolean for an on/off setting, a string for `export.file`, `export.min_severity` and `export.evidence`, a number for `export.heartbeat_secs`. Left out when unset, as `export.file` is while the file is off |
| `lowered` | bool | True when the change reduces what is checked, shown or sent: a check or notification category turned off, a sink turned off or the file cleared, `min_severity` raised, `evidence` set to `none`, `heartbeat_secs` lengthened |
| `by` | string | `user` for a request through bigmand (Setup, the tray, the CLI); `policy` when the policy file locking, changing or releasing the setting changed the value in effect (releasing gives the user's own choice back). The summary starts "Changed" or "The policy changed" |

Pausing notifications from the tray is not recorded: Activity and the export keep every entry while paused.

Turning a sink off writes its own `settings_changed` record to that sink before it closes.

### `policy_changed`

One record when what the policy file says changes: it appears, its content changes, it disappears, or it becomes unusable or usable again (see [organizations.md](organizations.md#when-the-file-is-not-right)). A change made while bigmand was stopped is recorded when it starts. Each setting whose value in effect moved also gets a `settings_changed` record with `by: "policy"`, after this one. Rereading an unchanged file writes nothing.

| Field | Type | Meaning |
|---|---|---|
| `from` | string | SHA-256 of the policy that was in force before; left out when none was |
| `to` | string | SHA-256 of the policy in force now; left out when none is |
| `locked` | array of strings | The settings now locked, by the names `settings_changed` uses; empty when none |
| `lowered` | bool | True when a setting locked before is not locked now (including the policy going away or becoming unusable) |
| `managed`, `policy_sha256`, `policy_error`, `policy_unknown`, `policy_invalid`, `policy_path` | | As in a heartbeat, for the state after the change |

### `source_changed`

One record when a source's status flips: it stops being able to read (or an export sink stops being able to write), works again, or is turned off or on. A status that stays the same, or a source's first status after bigmand starts, is not a change. Turning an export sink off or on writes no `source_changed` record, only `settings_changed`: a sink that is off is not listed at all. Heartbeats still carry every source.

| Field | Type | Meaning |
|---|---|---|
| `name` | string | The source, as in a heartbeat's `sources`: `denials`, `downloads`, `updates`, `export_journald`, … |
| `ok` | bool | It can read (or write) now |
| `off` | bool | It is turned off in Setup; not a gap |
| `why` | string | When `ok` is false: one of the reasons listed under `sources` above |

A sink's own failure reaches the other sink at once and that sink itself once it works again.

### `item_closed` and `item_reopened`

An *open item* is something Activity folds together (one `source` and `key`) with an entry rated Review or High that nobody has dealt with; the app counts these as entries to review. `item_closed` is written each time one is dealt with: by the verb its view has (I recognise this for a running-system row, an AI skill's version or the startup files, Leave as it is, the hardening change, Quarantine of every flagged file), by Mark as reviewed, or by Bigman itself when what it was about no longer applies. `item_reopened` is written when that decision is taken back. Together they let an organization see what the person at the keyboard said they recognise or marked as reviewed, and when. Decisions made with the `bigman` command, or while bigmand was not running, are recorded when bigmand next reads Bigman's records (at start, or when the command tells it), with that time.

| Field | Type | Meaning |
|---|---|---|
| `source` | string | The item's source, as in a timeline entry |
| `key` | string | The item's key, as in its timeline entries |
| `verb` | string | The decision. Closing: `mark_known`, `approve` and `accept_baseline` (the app's I recognise this, for a running-system row, an AI skill's version and the startup files; the names are from before the app's wording changed and stay as they are), `leave_as_is`, `harden`, `quarantine`, `looked` (Mark as reviewed: the person read it, not a judgement that it is harmless), `no_longer_applies` (Bigman: a later complete check of the same thing no longer finds it, or a hardening setting is now in place) and `seen` (Bigman, on upgrading: you had marked Activity as seen up to that entry before items were tracked). `carried_over` is reserved and never written by this version. Reopening: `take_back_mark`, `take_back_approval` and `restore_baseline` (Take back of those three), `suggest_again`, `undo_hardening`, `restore`, `reopen` (Undo of Mark as reviewed) |
| `by` | string | `user` when the person at the keyboard decided (the record's `user` is that account; only it can reach bigmand), `bigmand` for what Bigman closed itself. The same field and values as `settings_changed`'s `by`, which also has `policy` |
| `through_event_id` | number | The newest entry (`event_id`) the closing covered; an entry after it opens the item again. For `item_reopened`, the newest entry that is open again |
| `rule` | string | The rule of that entry, when it has one |
| `severity` | string | That entry's rating, `review` or `high`; left out, with `rule`, when Bigman has no Review or High entry for the item (the summary then names the item's key). There is no `level`: a closing is not itself a finding, and its journal `PRIORITY` is 6 |
| `summary` | string | `Closed by <account>, <decision>: <the entry's summary>` or `Reopened by <account>, <decision>: …`, with `Bigman` when `by` is `bigmand`; the decision is worded as Activity › Decisions words it (`recognised`, `took back Recognised`, …) |

They are queued like the other lifecycle records, so they have the same delivery: at least once, from when export was turned on (closings from before that are not sent), kept for 30 days while a sink is down. They follow `min_severity` as their entries do: with only High sent, closing or reopening an item rated Review writes no record.

### `test`

`bigman export test` sends one record with `kind: "test"` and the summary "Test record from bigman export test; not a finding". It is not queued: it goes only to the sinks that are on at that moment, and the command reports each one's result.

## Delivery

- **At least once.** Each sink has a position, kept in Bigman's store: the last timeline entry and the last queued lifecycle record it has. A record counts only once the sink took it (the file sink after the data is on disk). After a crash, a kill or a failure part way through a batch, the sink gets everything after its position again, so a collector can see a record twice and should drop repeats by `id`.
- **From now.** A sink turned on starts at the newest entry; earlier Activity is not sent. A file sink pointed at another file starts afresh.
- **Failures.** A sink that cannot write keeps its position and is retried after 2, 4, 8 … seconds, at most every five minutes, counted on the same clock as heartbeats, so setting the time of day neither delays nor hurries a retry. Meanwhile it shows in Setup (What is collected, and Sending records to a log collector) and in `bigman export status`, and every heartbeat carries it under `sources`. Timeline entries stay in Bigman's store, so nothing is lost while a sink is down; queued lifecycle records are kept for 30 days.
- **Paced for journald.** journald drops what one unit logs past `RateLimitBurst=` messages in `RateLimitIntervalSec=` (10,000 in 30 seconds by default, multiplied by up to 6 with free disk space), and the sender is not told: the datagram was taken ([journald.conf(5)](https://www.freedesktop.org/software/systemd/man/latest/journald.conf.html)). The unit it counts is the system one, so for bigmand that is the account's user manager, `user@UID.service`: bigmand shares one allowance with everything else the account runs as a user service and every app its desktop started (seen with systemd 249 to 262 on Ubuntu 22.04, Debian 12, Ubuntu 24.04, Fedora 44 and Arch, where journald reports "Suppressed N messages from user@1001.service"). So the journal sink sends at most 5,000 records in any 30 seconds, counted by the running bigmand in memory: the count starts again when bigmand restarts or the sink is turned off and on, so up to 10,000 can go out within 30 seconds across a restart. A backlog larger than that (after the journal was unavailable, or a burst of Activity) goes out over the next passes instead of being dropped: in a test against a real journald allowing about 7,500 a window, a backlog of 20,000 all arrived, where 20,000 sent at once kept 7,499. What the account's other programs log at the same time still counts: while another of the account's services logged 7,000 entries, fewer than 500 of 3,000 records arrived (the same on all five distributions tested). Where that matters, raise the limit for every account's user manager with a drop-in, `/etc/systemd/system/user@.service.d/50-log-rate.conf`:

  ```ini
  [Service]
  LogRateLimitIntervalSec=30s
  LogRateLimitBurst=100000
  ```

  then `systemctl daemon-reload`; it applies from each account's next login (with it, the same test lost nothing). A `LogRateLimitBurst=` in `bigmand.service` itself has no effect, since journald counts the user manager. The file sink is not paced.
- **Never in the way.** Sending runs on its own thread. A slow or stuck journal delays only the export (each send gives up after 2 seconds and is retried); Bigman's checks and Activity carry on.
- **Order.** Each sink gets records in the order things happened in bigmand: timeline entries in `event_id` order, and each lifecycle record (closings included) after every entry recorded before it was written. So `stopped` is the last record of a run and `started` the first of the next (entries left unsent from before a restart go out ahead of it, and so do the `policy_changed` and `settings_changed` records of a policy file that changed while bigmand was stopped, which it reads before it writes `started`), and an `item_closed` follows the entry it covers. After a crash or kill, records resent from the saved position keep this order. `at` comes from different clocks (an entry's is when it was observed), so order by arrival or by `event_id`, and match a closing with its entry by `through_event_id`.
- **On the way out.** At a normal stop bigmand gives each sink up to 3 seconds to take what is left, the `stopped` record included; what does not make it goes at the next start.
- **Size.** A record longer than 60,000 bytes once encoded is shortened before it is sent. A heartbeat, `started` or `policy_changed` record can only be that long through `policy_unknown` and `policy_invalid` (a policy file may name thousands of keys), so those lists lose entries from the end first. Then `evidence` is cut, then `summary`, then `key`, each on a character boundary. `evidence_truncated` or `truncated` says so.
- **Filtering.** Timeline entries below `min_severity` are skipped (their position still moves on), and so are the `item_closed` and `item_reopened` records of an item rated below it. Heartbeats and the other lifecycle records are always sent.

## What records contain, and how to send less

Every record carries the hostname, the host ID derived from the machine ID, the account name and user ID, Bigman's version and the store ID. Beyond that, records can contain file paths (and so user and project names), file hashes, program names and command lines, network and web addresses and ports, package names and versions, the account name of whoever closed an item, the export file's path and the policy file's path and SHA-256 in settings and policy records, and, in `evidence`, the lines of scripts, launchers and configuration files a rule matched. They never contain whole files, file contents beyond the evidence, or the machine ID. The preview shown before export is turned on (in Setup and by `bigman export set`) lists the same things.

Secrets are redacted in `summary`, `evidence` and `key` before a record is written, the same way as in Activity and reports ([features.md](features.md), History/export): tokens in well-known formats (GitHub, GitLab, npm, PyPI, Slack, Stripe, AWS, JWT, Hugging Face, Anthropic and other `sk-` keys, Google API keys, SendGrid, Docker Hub, age identities, DigitalOcean, Shopify, Linear, Grafana service accounts, Sentry, Postman, Databricks, HashiCorp Vault, Tailscale, Doppler, 1Password service accounts); passwords in URLs (to the last `@` before the host) and signed or token query parameters; the secret part of Slack and Discord webhook URLs and of Telegram bot URLs; the whole value of `Authorization`, `Proxy-Authorization`, `Cookie` and `Set-Cookie` headers, and the token of `X-API-Key`, `X-Auth-Token` and `Private-Token`; private key blocks; `NAME=value` and `name: value` where the name contains secret, token, password, passwd, passphrase, credential, or an API, access, account or private key, has `key` as a word of its own, or ends in the word `pass` or `pwd` after another (`DB_PASS`, `MYSQL_PWD`); long flags whose last word is one of those or a private, account, auth or master key (`--db-password VALUE`, `--github-token VALUE`, `--private-key VALUE`); a setting given to a `config` or `configure` command whose name ends in token, password, secret, passphrase or `_key` (`aws configure set aws_secret_access_key VALUE`, `git config github.token VALUE`); and a password given to `curl -u` (also with no user name, `-u :TOKEN`), `sshpass -p`, `docker login -p` and other registry and cloud logins, the MySQL and MariaDB clients, the MongoDB tools' `-p`, `sqlcmd -P`, `redis-cli -a`, the LDAP tools' `-w`, `unzip -P`, 7-Zip, `ssh-keygen -P` and `-N`, `gh secret set --body` and openssl's `pass:`. Each becomes a marker that keeps the prefix and length, such as `ghp_[redacted 40 chars]`. A value in quotes is redacted to its closing quote. Evidence is redacted before it is cut to 8 KiB, so a cut never leaves part of a secret. Redaction goes by format and name; a secret in another shape stays as written (a bare `pwd=` or `pass=`, a `-p` after any other command, a password under an ordinary name), so `--evidence none` is still the way to send the least.

To send less:

- `bigman export set --evidence none` leaves `evidence` and `evidence_truncated` out of every record. Summaries and keys can still name paths and programs, and some keys hold a hash (of a download's contents, of an AI skill's files).
- `bigman export set --min-severity review` (or `high`) sends only those timeline entries.
- Turn off a sink, or all of export, at any time; that is written as a last record.

## Limits

- **Bigman runs as you.** You (and any program running as you) can turn export off, stop bigmand, edit or delete the export file, and write journal entries that claim to be from Bigman. What an organization can rely on: journald's own `_UID` and `_EXE` fields, `settings_changed`, `policy_changed` and `stopped` records, and gaps in heartbeats. An administrator's policy file ([organizations.md](organizations.md)) can lock these settings so a change from Setup or the CLI is refused, but it cannot stop the account from stopping Bigman, running a modified copy or editing its store.
- **Not a transport.** Bigman writes locally and does not forward, buffer remotely, encrypt or sign records; that is the collector's job.
- **Only what Bigman sees.** Records are Bigman's timeline. A source that cannot read (shown as a gap) produces no records for that time; the heartbeat says so.
- **The file sink is not tamper-evident**, and its rotation keeps at most about 40 MiB.

## For integrators

- Test against `bigman export sample` or [tests/golden/export-sample.jsonl](../tests/golden/export-sample.jsonl).
- Match on `bigman.schema == "bigman.event/1"`; compare `bigman.level` numerically; group by `bigman.kind`; alert on `first_seen` with `level >= 2`; treat `settings_changed` with `lowered: true`, `policy_changed` with `lowered: true` or a `policy_error`, a heartbeat whose `managed` is false or whose `policy_sha256` is not the one you deployed, `source_changed` with `ok: false`, `started` with `previous.clean: false`, `item_closed` with `verb: "looked"` on a `high` item, and a missing heartbeat for more than two intervals, as worth a look.
- A missing heartbeat cannot be caught by a rule that matches records, since nothing arrives; it needs a check on the collector's side (the Wazuh pack ships one).
- Rule severities are the registry's ([rules.md](rules.md)); a few rules raise their usual severity from context (a skill that runs commands is Review, High when a command downloads and runs code), so key alerts on `level`, not on the rule ID alone.
- De-duplicate on `bigman.id`.
