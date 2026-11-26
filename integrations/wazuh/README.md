# Bigman for Wazuh

This pack lets an organization that already runs Wazuh collect Bigman's results from employee laptops. Bigman writes each timeline event and a few lifecycle records (started, stopped, heartbeat, a setting or the policy changed, a source stopped or started working, an entry to review closed or reopened, a test) in a documented JSON format, `bigman.event/1`. The Wazuh agent on each laptop picks the records up and the manager turns them into alerts. The pack has four parts:

- a decoder and a rules file for the manager;
- configuration snippets for the agent, one for each way Bigman can hand over records;
- a small script the agent runs to report a Bigman daemon that has stopped reporting while its user is logged in;
- a test that runs all of it against a real Wazuh manager and agent in Podman.

Bigman never says something is malicious. It reports findings for a person to review, and the alert descriptions here say what Bigman observed, never what it means.

Tested with Wazuh 4.14.10, manager and agent, both from the official container images (`docker.io/wazuh/wazuh-manager:4.14.10`, `docker.io/wazuh/wazuh-agent:4.14.10`). The manager alone is enough: the indexer and dashboard are not needed for the alerts to be produced, and the pack does not depend on them. Wazuh 5.0 was a release candidate when this was written and has not been tried.

## Files

| File | Goes to | Purpose |
|---|---|---|
| `manager/bigman_decoders.xml` | manager: `/var/ossec/etc/decoders/` | Decodes records that arrive through journald |
| `manager/bigman_rules.xml` | manager: `/var/ossec/etc/rules/` | Rules 117300-117395 |
| `manager/bigman_site_policy.xml` | manager: `/var/ossec/etc/rules/`, optional | Rules 117326-117327 for an organization that deploys a policy file; you set the policy's hash in it |
| `agent/bigman-journald.xml` | agent: `ossec.conf` | Collects the journald sink (recommended) |
| `agent/bigman-file.xml` | agent: `ossec.conf` | Collects the file sink (fallback) |
| `agent/bigman-heartbeat-check` | agent: `/usr/local/libexec/bigman-wazuh/` | Reports users whose Bigman stopped reporting |
| `agent/bigman-heartbeat-check.xml` | agent: `ossec.conf` | Runs that script every 10 minutes |
| `test/` | nowhere | The proof: `run.py`, `journald_merge.py`, samples built from Bigman's golden records, expected alerts |

## Which sink to use

Bigman can write its records to the systemd journal, to a file in the user's home folder, or both. Use the journal.

| | journald (recommended) | file |
|---|---|---|
| Bigman export setting | `journald = true` | `file = "/home/%u/.local/state/bigman/export/events.jsonl"` |
| Who can change a record once written | nobody except root | the user, freely |
| Can the Wazuh agent tell a record came from Bigman's daemon? | yes: journald records the sending program's path itself (`_EXE`), and the agent keeps only entries from `/usr/bin/bigmand` | no |
| Records written while the Wazuh agent is stopped | collected when it starts again (tested) | collected when it starts again (tested) |
| Records already in an export file when the agent first finds it (up to about a minute after the file appears) | not applicable | **skipped** (see Limits) |
| Wazuh agent version | journald support since 4.9, journal rotation detection since 4.12 (both from Wazuh's changelog); tested on 4.14.10 | tested on 4.14.10, which refuses to follow a symlink at the export path to someone else's file |

The file sink exists for collectors that cannot read the journal. With Wazuh, which can, there is no reason to prefer it.

## Install on the manager

On every manager node (or the master node of a cluster, which distributes them):

```sh
install -o wazuh -g wazuh -m 0660 bigman_decoders.xml /var/ossec/etc/decoders/
install -o wazuh -g wazuh -m 0660 bigman_rules.xml    /var/ossec/etc/rules/
/var/ossec/bin/wazuh-analysisd -t        # must print no WARNING or ERROR line
systemctl restart wazuh-manager
```

If you deploy a Bigman policy file to every laptop, also install `bigman_site_policy.xml` and set the policy's SHA-256 in it (see "Policy" below); it is yours to keep, and a pack upgrade does not replace it.

The decoder is only used for the journald path, but install both: the rules expect it. The default `log_alert_level` is 3, which is the lowest level the pack uses, so nothing else needs changing.

To check by hand, feed one record to `wazuh-logtest` on the manager. A record as the file path delivers it:

```sh
echo '{"bigman":{"schema":"bigman.event/1","kind":"event","id":"x:1000:1","event_id":1,"at":"2026-11-19T14:02:11Z","host":"laptop","user":"alice","uid":1000,"version":"0.2.0","source":"ssh","rule":"ssh.key.added","severity":"high","level":3,"summary":"A new SSH key can log in to your account","key":"k","first_seen":true,"seen_before":0,"first_at":"2026-11-19T14:02:11Z"}}' \
  | /var/ossec/bin/wazuh-logtest
```

shows rule 117331, level 12, MITRE T1098.004. Put `Nov 19 14:02:11 laptop bigman[4242]: ` in front of the same JSON to see the journald form: it must show the decoder `bigman` and the same rule.

### Rule IDs

The pack uses 117300-117399, inside the range Wazuh leaves for local rules (100000-120000). Wazuh 4.14.10 ships no rules in that range apart from the example 100001 in `local_rules.xml`. If any ID in 117300-117399 is already used in your installation (`grep -rn 'id="1173' /var/ossec/etc/rules`), renumber the whole pack with one substitution before installing, for example to 118400-118499:

```sh
sed -i 's/\b1173\([0-9][0-9]\)\b/1184\1/g' bigman_rules.xml bigman_site_policy.xml
```

A collision is easy to miss: Wazuh 4.14 keeps only the first rule it loads with a given ID, skips the other with the warning `(7612): Rule ID '117331' is duplicated`, and starts anyway. `wazuh-analysisd -t` prints that warning but still exits 0, so read its output after installing: it should print one INFO line about the rule tree and nothing else.

## Install on each laptop

1. **Bigman.** Install the Bigman package, so the daemon is `/usr/bin/bigmand` (a copy installed from the tarball sits in the user's `~/.local/bin`, where the user can replace it). Turn on the export as each user, in Setup (Sending records to a log collector) or with

   ```sh
   bigman export set --journald on --apply
   bigman export test        # one record marked as a test; on the manager it is rule 117385
   ```

   `bigman export set --evidence none --apply` leaves the verbatim evidence out of every record if it is too sensitive to centralize; the rules work the same without it. Bigman's `docs/export.md` describes every field.

   To turn the export on for everyone and keep it on, deploy a policy file, `/etc/bigman/policy.toml`, owned by root and not writable by group or others (Bigman's `docs/organizations.md` describes every key):

   ```toml
   [export]
   journald = true
   min_severity = "info"
   evidence = "full"
   heartbeat_secs = 300
   ```

   A locked setting cannot be changed from the laptop's Setup or command line. The user can still stop Bigman (see Limits).

2. **Wazuh agent.** Append `agent/bigman-journald.xml` to `/var/ossec/etc/ossec.conf` (a file can hold several `<ossec_config>` blocks), or paste its `<localfile>` element into a centralized `agent.conf` group. For the file sink use `agent/bigman-file.xml` instead. Restart the agent.

   The agent's own log, `/var/ossec/logs/ossec.log`, then shows `Monitoring journal entries` (journald) or `New file that matches the '/home/*/.local/state/bigman/export/events.jsonl' pattern` for each user's file (file sink).

3. **Heartbeat check** (optional, recommended; see below):

   ```sh
   install -o root -g root -m 0755 -D bigman-heartbeat-check /usr/local/libexec/bigman-wazuh/bigman-heartbeat-check
   ```

   and append `agent/bigman-heartbeat-check.xml` to `ossec.conf`. With the file sink, change its `<command>` to

   ```xml
   <command>/usr/local/libexec/bigman-wazuh/bigman-heartbeat-check --sink file --max-age 960</command>
   ```

   The script needs `python3` (3.6 or later), which desktop distributions ship. Pushing the `<wodle name="command">` block through a centralized `agent.conf` only works on agents that have `wazuh_command.remote_commands=1` in `/var/ossec/etc/local_internal_options.conf`; Wazuh refuses remote commands otherwise.

### If the agent already collects from journald

Wazuh 4.14 merges every journald `<localfile>` on an agent into one reader (the agent log says `Merge journald log configurations`). The filters inside each block are ANDed, the blocks are ORed, and a block with no filter at all stops collecting anything once another block has filters. `test/journald_merge.py` checked this on a real agent with an unfiltered journald block followed by this pack's block, writing a Bigman record from `/usr/bin/bigmand`, the same record forged from `/usr/bin/python3`, and an entry from another program:

| First block | Bigman record | Forged record | Other program's entry |
|---|---|---|---|
| no filter (as most existing blocks are) | arrives once | dropped | **lost** |
| `<filter field="_TRANSPORT">.</filter>` (matches every entry) | arrives once | **arrives** | arrives |
| `<filter field="SYSLOG_IDENTIFIER" ignore_if_missing="yes">^(?!bigman$)</filter>` | arrives once | dropped | arrives |

So adding the pack's block silently narrows an existing unfiltered block to nothing but Bigman, and the obvious repair, a filter every entry passes, lets forged Bigman entries in through the other block. If an agent already collects the journal, give that block the third filter: it keeps everything except entries that call themselves `bigman`, which only the pack's block, with its `_EXE` check, may collect. Each entry is sent once even when both blocks match it. `only-future-events` and `target` of the merged reader come from the last journald block in the file.

## What each alert means

Every alert carries the group `bigman` and the whole record under `data.bigman` (for example `data.bigman.summary`, `data.bigman.evidence`, `data.bigman.rule`). The Wazuh agent name tells you which computer; `data.bigman.user` which account.

### Events

Bigman rates each event Info, Review or High (`bigman.severity`, also as `bigman.level` 1-3) and says whether it is the first time it saw that thing (`bigman.first_seen`).

| Rule | Level | Bigman | Meaning |
|---|---|---|---|
| 117311 | 3 | info, seen before | Something Bigman noted again, such as a file in Downloads it did not check |
| 117312 | 3 | info, first seen | Something new, not a finding: a program's first network connection, a new project folder |
| 117313 | 5 | review, seen before | A finding to review that was already reported |
| 117314 | 8 | review, first seen | A new finding to review |
| 117315 | 10 | high, seen before | A high-severity finding already reported |
| 117316 | 12 | high, first seen | A new high-severity finding; 12 is Wazuh's default threshold for email |

The levels follow Bigman's own ordering: a new Review finding outranks a repeated one, and every High finding outranks every Review finding. A finding the user has not dealt with keeps being reported as "seen before" each time Bigman sees it, at the lower level.

For some Bigman rules the observation matches one MITRE ATT&CK technique closely enough to tag. These rules replace the plain severity rule, at the same level:

| Rules (seen before / first) | Bigman rule | Observation | ATT&CK |
|---|---|---|---|
| 117330 / 117331 | `ssh.key.added` | A new key in `~/.ssh/authorized_keys` | T1098.004 SSH Authorized Keys |
| 117332 / 117333 | `canary.event` | A decoy credential file Bigman planted was opened or changed | T1552.001 Credentials In Files |
| 117334 / 117335 | `hidden.process`, `hidden.module`, `hidden.net-socket`, `hidden.libc-view` | Two views of the system that should agree do not | T1014 Rootkit |
| 117336 / 117337 | `linker.preload-present` | `/etc/ld.so.preload` loads a library into every program | T1574.006 Dynamic Linker Hijacking |
| 117338 / 117339 | `process.fake-kernel-thread` | A user program is named like a kernel thread | T1036 Masquerading |
| 117340 / 117341 | `process.shell-socket` | A shell's input or output is a network connection | T1059.004 Unix Shell |
| 117342 / 117343 | `persistence.shadowed-command` | A program in a personal bin folder hides a system command | T1574.007 Path Interception by PATH |
| 117350 / 117351 | `ssh.login.remote` | Someone logged in over SSH | T1021.004 SSH |
| 117352 / 117353 | `ssh.tunnel.reverse` | SSH forwards connections back to this computer | T1572 Protocol Tunneling |
| 117354 / 117355 | `ssh.key.stray` | An SSH private key outside `~/.ssh` | T1552.004 Private Keys |
| 117356 / 117357 | `process.daemon-name` | A program has a system service's name and runs from elsewhere | T1036 Masquerading |

Most Bigman rules have no tag on purpose: package install scripts, project autoruns, AI tool skills, security advisories, hardening findings and startup file changes in general could each correspond to several techniques or to none, and a tag would be a guess.

### Lifecycle

| Rule | Level | Record | Meaning |
|---|---|---|---|
| 117360 | 0 (no alert) | `heartbeat` | Bigman is running. See "Heartbeats" |
| 117361 | 3 | `started` | Bigman started; the alert lists its version, whether a policy file is in force (`data.bigman.managed`), which checks are on (`data.bigman.checks`) and what the export sends (`data.bigman.export`) |
| 117365 | 5 | `started` | Bigman started after it last stopped without a normal shutdown (`previous.clean` is false): it was killed, crashed, or the computer lost power. `data.bigman.previous.at` is when it was last seen running |
| 117362 | 3 | `stopped` | Bigman stopped normally, on request or on a signal. Every logout and shutdown sends one, hence the low level; a daemon stopped while its user stays logged in shows up as rule 117371 |
| 117367 | 5 | `stopped` | Bigman stopped because part of it failed (`reason` is `error`) |
| 117363 | 3 | `settings_changed` | A setting changed without reducing what is checked or sent (`lowered` is false): something turned on, `min_severity` lowered, a file path set |
| 117364 | 7 | `settings_changed` | A setting changed so that this computer reports less (`lowered` is true), by the user (`by` is `user`): a check or notification category or an export sink turned off, `min_severity` raised, evidence set to `none`, heartbeats made less frequent. ATT&CK T1562.001 |
| 117368 | 3 | `settings_changed` | The same, but by the policy file (`by` is `policy`): the administrator's own change. The `policy_changed` record just before it says what changed in the file |

`data.bigman.setting` names the setting (`checks.watch_projects`, `export.min_severity`, ...), `from` and `to` its values, and `summary` says it in a sentence.

### Sources and sinks

Bigman sends a `source_changed` record once when one of its sources (what it reads: `denials`, `downloads`, ...) or export sinks (`export_journald`, `export_file`) changes status.

| Rule | Level | Meaning |
|---|---|---|
| 117381 | 7 | The source stopped collecting, or the sink stopped writing (`ok` is false; `why` says why, for example `permission_denied`). Until it comes back, this computer reports nothing from it, or nothing through that sink |
| 117382 | 5 | The source was turned off by a setting (`off` is true). The `settings_changed` record for the same change makes the level 7 alert when the user made it (117364), level 3 when the policy did (117368). A sink turned off sends no `source_changed` record, only its `settings_changed` |
| 117380 | 3 | It works again |

A failing sink's `source_changed` record goes out through the other sink at once, and through the failing sink itself when it works again.

### Test records

| Rule | Level | Meaning |
|---|---|---|
| 117385 | 3 | A record from `bigman export test`, sent to check that records arrive. Not a finding |

### Closed and reopened items

An item is a Review or High finding in Bigman's Activity (one source and key) that nobody has dealt with. Bigman sends `item_closed` each time one is dealt with and `item_reopened` when that is taken back. The record carries the item's `rule` and `severity` when known, the decision in `verb`, and who decided in `by`. It has no `level` of its own: a closing is not a finding.

| Rule | Level | Meaning |
|---|---|---|
| 117392 | 8 | The user closed a High item, for example said they recognise it (`mark_known` for a running-system row, `approve` for an AI skill, `accept_baseline` for the startup files), left it as it is, or marked it as reviewed (`looked`: they read it, which is not a judgement that it is harmless) |
| 117391 | 5 | The user closed a Review item, or one whose severity the record does not give |
| 117393 | 3 | The user closed an item by doing what Bigman suggested: applied the hardening change (`harden`) or quarantined the flagged files (`quarantine`), whatever its severity |
| 117390 | 3 | Bigman closed the item itself (`by` is `bigmand`): a later check no longer finds what it was about (`no_longer_applies`), or it was decided before items were tracked (`seen`; `carried_over` is reserved and not written by this Bigman version) |
| 117395 | 3 | A closing was taken back; the item is open again |

The descriptions say what the person did, from Bigman's own summary ("Closed by alice, recognised: ..."), and nothing about why.

There is no rule for many closings in a short time. Wazuh could count them per agent (frequency rules count events from the same agent unless `global_frequency` is set), but closings reach the manager in bursts that say nothing about how fast anyone acted: decisions made with the `bigman` command or while bigmand was not running are recorded together at its next start, a sink that was down sends its backlog at once, and the alert time is the arrival time. Each closing by the user already makes its own alert.

### Policy

Bigman reads the administrator's policy file, `/etc/bigman/policy.toml`, and reports what it found in every `started`, heartbeat and `policy_changed` record: `managed` (a policy is in force), `policy_sha256` (its hash), and when something is wrong `policy_error`, `policy_unknown`, `policy_invalid` or `policy_path`.

| Rule | Level | Record | Meaning |
|---|---|---|---|
| 117320 | 3 | `policy_changed` | The policy file appeared, changed, disappeared, or became usable again. `data.bigman.locked` lists the settings it locks now; `from` and `to` are the hashes before and after |
| 117321 | 5 | `policy_changed` | The policy now locks less than before (`lowered`), including the file going away or becoming unusable. Expected when you changed the file; otherwise someone with root on the laptop did |
| 117322 | 8 | `started`, `policy_changed` | A policy file is there but not in force: `policy_error` is `untrusted` (it or a folder above it is not owned by root, or is writable by group or others), `symlink`, `unreadable` or `invalid` (not TOML) |
| 117323 | 8 | `started`, `policy_changed` | Bigman reads another policy file (`policy_path`), as it does when started to try a file; it then never counts as managed |
| 117324 | 5 | `started`, `policy_changed` | Some values in the policy were refused (`policy_invalid`); those settings stay the user's choice, except `export.evidence` and `export.min_severity`, which are held at `none` and `high` |
| 117325 | 5 | `started`, `policy_changed` | The policy has keys this Bigman version does not know (`policy_unknown`), ignored |

With `bigman_site_policy.xml` installed:

| Rule | Level | Record | Meaning |
|---|---|---|---|
| 117326 | 8 | `started`, `policy_changed` | No policy is in force (`managed` is false) on a laptop that should have one |
| 117327 | 8 | `started`, `policy_changed` | A policy is in force, but its hash is not the one you deployed |

To set it up, replace the value of `BIGMAN_POLICY_SHA256` in that file with your policy's hash (`sha256sum /etc/bigman/policy.toml`, lowercase); during a rollout, list the old and new hashes separated by `|`. As shipped, the value accepts any hash, so 117327 stays silent until you set it, while 117326 works as soon as the file is installed. Keep the file's name sorting after `bigman_rules.xml`: Wazuh loads rule files in name order and this one extends rules in that file. Do not add `$(...)` field references to it: in a file that defines a variable, Wazuh treats every dollar sign as a variable and refuses the whole file when the name is unknown (`wazuh-analysisd -t` reports it).

**Why these states come from `started` and `policy_changed`, not heartbeats.** Heartbeats carry the same fields, but they come every five minutes, and a rule on them would repeat its alert for as long as the state lasts. `started` is written at every start of bigmand (normally each login) and `policy_changed` whenever the policy's state changes, including a file that becomes unusable while Bigman runs, so a laptop in one of these states is reported once a session and at once when it changes. The heartbeat check (rule 117371) covers a Bigman that is not running at all. Several of these rules can apply to one record; Wazuh keeps the highest level, and among equal levels the rule loaded first (117322 and 117323 come before 117326).

### Records the pack cannot place

| Rule | Level | Meaning |
|---|---|---|
| 117302 | 3 | A schema version other than `bigman.event/1`: Bigman changed its format; update this pack |
| 117303 | 3 | A schema 1 record without a `kind` |
| 117310 | 3 | An event whose `level` or `first_seen` is missing or invalid |
| 117366 | 3 | A record kind this pack does not know (new kinds may be added within schema 1) |

These keep malformed or newer records visible instead of dropping them; a kind added to Bigman later arrives as 117366 until the pack gains a rule for it.

### Heartbeat check

| Rule | Level | Meaning |
|---|---|---|
| 117371 | 9 | A user is logged in but their Bigman has not reported for more than `max_age_secs` (default 960) seconds of the computer being awake |
| 117372 | 5 | The check could not read the journal or the user's export file (with the file sink, the export path is not a regular file the user owns) |

## What to expect on day one

This is what the rules make of a normal day, worked out from the rules and Bigman's documented behaviour; no laptop's real volume was measured (the test sends synthetic records), so count your own pilot laptops before rollout.

- **Each login and logout.** `started` gives one level 3 alert (117361), or level 5 (117365) when the previous session did not end with a normal stop, as after holding the power button. `stopped` gives one level 3 alert (117362).
- **While Bigman runs.** Heartbeats make no alert. The heartbeat check makes none while Bigman reports.
- **Activity.** Every Activity entry is a record. Info entries (a program's first network connection, a new file in Downloads, a new project folder) are level 3 each (117311, 117312); how many a laptop has depends on its use. `min_severity = "review"` in the policy stops sending them. A finding nobody deals with is sent again each time Bigman sees it, as "seen before": level 5 for Review, level 10 for High. A first sighting is level 8 (Review) or 12 (High); 12 is Wazuh's default threshold for email, so out of the box only new High findings send mail.
- **Rollout of a policy.** One `policy_changed` (level 3, 117320) and one `settings_changed` for each setting whose value moved, by the policy (level 3, 117363 or 117368).
- **People dealing with findings.** Each closing by the user is level 5, or 8 for a High item; fixes (hardening, quarantine) and Bigman's own closings are level 3.
- **Sources.** A source that cannot read sends `source_changed` only when its status flips, not at every start, so a laptop where one source never works (in the golden sample, denials without permission) shows it in each `started` alert's `data.bigman.sources` but makes no 117381.

On a quiet laptop nothing reaches level 7 or more except: a new Review or any High finding, a user turning monitoring down (117364), a source or sink that stops working (117381), a user closing a High item (117392), the policy problems 117322, 117323, 117326 and 117327, and the heartbeat check's 117371. Those are the ones to route to people; level 3 to 5 alerts are for searching and dashboards.

## Heartbeats

Bigman sends a heartbeat every `heartbeat_secs` (default 300). Wazuh rules run only when a record arrives, so no rule can fire because a heartbeat did not arrive: the rules engine has frequency rules for "N records within T seconds" but nothing for "no record within T seconds". The Wazuh agent's own keepalive shows the agent is up, which says nothing about Bigman, which runs as the user.

The supported way to act on an absence in Wazuh is to have the agent run a check and report its result as an ordinary event. `bigman-heartbeat-check` does that. Every 10 minutes the agent runs it as root; for each user who has a login session (a `/run/user/<uid>` folder, uid 1000 or more) it looks up the newest heartbeat, started or stopped record and prints one JSON line. The manager's rule 117371 alerts on `"status": "missing"`.

- **journald sink**: it reads the journal and counts only entries whose `_EXE` is `/usr/bin/bigmand` and whose `_UID` is the user's. journald sets both fields itself, so another program cannot fake a heartbeat.
- **file sink** (`--sink file`): it uses the modification time of the user's export file and requires a regular file the user owns. The user can `touch` it, so this is weaker.
- **Suspend**: a laptop that slept for an hour would otherwise look like an hour without heartbeats. The script keeps the total time the computer has spent suspended from one run to the next; when it grew, the computer slept since the previous run, and nobody is reported missing on this run ("status": "waiting"). A running Bigman should have sent a heartbeat by the following run, as long as the check's interval is longer than `heartbeat_secs`.
- **New sessions**: where `loginctl` is available, a user whose session is younger than `max-age` is reported "waiting", not "missing".
- **After a kill**: a killed or crashed bigmand writes no `stopped` record. When it starts again, its `started` record says so (`previous.clean` false, rule 117365), with the time it was last seen running, so the gap is visible even if the check did not catch it.
- **Tuning**: `--max-age` should be at least twice `heartbeat_secs` plus a margin (default 960 against 300). If the policy sets `heartbeat_secs = 900`, use `--max-age 2000` and `<interval>20m</interval>`.

Heartbeats themselves make no alert (rule 117360, level 0); with `logall_json` on, they are in `archives.json`. To index every heartbeat as an alert, for a "last seen" view per laptop, override the rule in a rules file that loads after `bigman_rules.xml`, such as `local_rules.xml` (files load in name order):

```xml
<group name="bigman,">
  <rule id="117360" level="3" overwrite="yes">
    <if_sid>117303</if_sid>
    <field name="bigman.kind" type="pcre2">^heartbeat$</field>
    <description>Bigman heartbeat from $(bigman.user) on $(bigman.host)</description>
    <group>bigman_lifecycle,bigman_heartbeat,</group>
  </rule>
</group>
```

At the default interval that is 288 alerts a day per logged-in user.

## How the records look in Wazuh

- Nested keys are flattened with dots: `bigman.severity`, `bigman.checks.watch_downloads`. Rules match them as written, `<field name="bigman.severity">`.
- Wazuh stores every value as text: `bigman.uid` is `"1000"`, `bigman.first_seen` is `"true"`. Rules here compare text (`^3$`, `^true$`), never numbers; Wazuh 4 rules cannot compare numerically.
- Arrays of objects (the heartbeat's `sources`) reach the alert as JSON. A rule sees such an array only as its printed JSON text, so it can run a regular expression over the whole array but cannot test one element's field.
- The alert's `timestamp` is when the manager processed the record. A record delivered late (the laptop was offline) keeps its own time in `data.bigman.at`.
- Records are delivered at least once. Wazuh does not de-duplicate; a record sent twice makes two alerts with the same `data.bigman.id`. The id includes Bigman's `store_id`, which changes when a user's Bigman data is deleted (its event numbers then start again from 1), so ids stay unique.
- On the journald path, the manager sees only the host name, the identifier `bigman`, the process ID and the record. Bigman does not set `SYSLOG_PID`, so the process ID in that line is the one journald recorded itself. None of the journal's other fields (`_UID`, `_EXE`, `BIGMAN_*`) reach the manager; they can only be used in the agent's filters, which is where the pack uses `_EXE`.

## Limits

- **The user can stop Bigman.** `bigmand` runs as the logged-in user, who can stop it, remove its service or change its settings where the policy file does not lock them. What the organization sees: a `stopped` record (if it stopped cleanly), a `settings_changed` record for anything turned off (a sink included), the heartbeat check's "missing" alert while the user stays logged in, and rule 117365 at the next start if Bigman was killed. Nothing reports a Bigman that is not running while nobody is logged in, because then there is no user session for it to run in.
- **Forged records, journald sink.** journald stamps each entry with the sending program's path, and the agent forwards only entries from `/usr/bin/bigmand`. A user running `logger -t bigman`, `systemd-cat -t bigman` or a script that writes the same fields is filtered out on the laptop. The test checks the hardest of these: a record with every field identical, written through the native journal protocol by `/usr/bin/python3` as the same user, never reaches the manager. A user can still run `/usr/bin/bigmand` itself under a debugger or with `LD_PRELOAD` and make it write anything, so the filter stops casual forgery, not a determined local user. Entries cannot be edited or deleted by the user once written.
- **Forged records, file sink.** The user owns the file and can write, edit, delete or truncate it, and the manager cannot tell a forged line from a real one. A user can also hide records by deleting lines before the agent reads them.
- **File sink, first minute.** When the agent first sees a file (a new user, or the export just turned on) it starts at the end of the file, so the lines already in it are skipped; the agent looks for new files every 64 seconds by default (`logcollector.vcheck_files`). The first records Bigman writes to a new export file, typically the `settings_changed` for turning the export on and the first heartbeat, may be lost. Rotation is not affected: after Bigman renames `events.jsonl` to `events.jsonl.1`, the agent finishes the renamed file through the handle it holds and reads the new file from its start (the test checks this).
- **Restarts and backlog.** With `only-future-events` set to `no` (as in the snippets), the agent resumes where it stopped after a restart. On the very first start it begins at the current end of the journal or file.
- **Agent versions.** Wazuh's 4.14.10 changelog fixes logcollector "following symbolic links and opening non-regular files without validating them". On older agents a user could therefore point `events.jsonl` at a file they cannot read themselves, and the agent, running as root, would send its JSON lines to the manager. 4.14.10 refuses (the test checks this; older agents were not tried). Use 4.14.10 or later for the file sink. Journald collection needs 4.9 and journal rotation detection arrived in 4.12, according to the same changelog. Only 4.14.10 was tested.
- **Record size.** Wazuh cuts journal messages and file lines at about 64 KiB including its own prefix. Bigman never writes a record longer than 60,000 bytes (it shortens evidence, then summary, then key, and sets `evidence_truncated` or `truncated`); the test sends a record of exactly 60,000 bytes through both sinks, and an 8 KiB evidence with multibyte and escaped characters.

## The test

`test/run.py` proves the pack end to end: a Wazuh manager and agent in rootless Podman, no root, no published ports, nothing written to the host's journal. It

1. starts `wazuh-manager:4.14.10`, installs the decoder and rules as above, and requires `wazuh-analysisd -t` to accept them;
2. runs every record through `wazuh-logtest` in both the file and journald forms and checks the rule and level (records over 30,000 bytes are left to the agent path: `wazuh-logtest` gave no result for the 60,000-byte one);
3. starts a test agent: the official `wazuh-agent:4.14.10` image plus systemd-journald, so the container has its own journal, and three users (`test/agent.Containerfile`);
4. writes every record to that journal from a program at `/usr/bin/bigmand` running as a user, and a forged copy with identical fields from `/usr/bin/python3`;
5. appends every record to a user's export file, renaming the file half way to rotate it, and covers a file that appears after the agent started and a symlink to a root-only file;
6. writes one record to both sinks while the agent is stopped, and expects it once the agent is back;
7. runs the heartbeat check against both sinks;
8. waits for the alerts and checks `alerts.json`: exactly one alert with the expected rule and level per record and sink, no alert for heartbeats (but each archived once), nothing from the forged record, the symlink or the skipped lines, and the expected heartbeat-check alerts;
9. removes the containers and network it created, by exact name.

```sh
setpriv --no-new-privs integrations/wazuh/test/run.py                          # the pack's samples
setpriv --no-new-privs integrations/wazuh/test/run.py --records events.jsonl   # any other records
setpriv --no-new-privs integrations/wazuh/test/run.py --records tests/golden/export-sample.jsonl
setpriv --no-new-privs integrations/wazuh/test/run.py --keep                   # leave the containers up
setpriv --no-new-privs integrations/wazuh/test/journald_merge.py               # the journald merge question
```

The samples come from Bigman's own `tests/golden/export-sample.jsonl`, the records `bigman export sample` prints: one of each kind, exactly as bigmand writes them. The pack keeps no copy. `test/make_samples.py` builds the samples at each run: the golden records unchanged, then edge cases, each a golden record with only what the case needs changed: every severity, first seen and repeat, an event without a rule, every ATT&CK-tagged family at least once, truncated and omitted evidence, a record of exactly 60,000 bytes, each `stopped` reason, `started` after clean and unclean stops and in each policy state, a heartbeat in a policy error state, `settings_changed` with boolean, string, number and missing values and by user and by policy, each `source_changed` state, `policy_changed` going away, unusable, read from a test path, with refused values and with another policy, `item_closed` by the user on High and Review items, with a fix, without a known severity, and by Bigman, `item_reopened`, and records the pack must keep visible although it cannot place them (an unknown kind, schema 2, an event without `first_seen`). `make_samples.py OUT.jsonl` writes them out to look at. `test/expected.json` gives the expected rule and level for each, and for the records the site policy file changes, the result with it. With `--records`, the expectation comes from `test/classify.py`, which encodes the same mapping as the rules independently; with the samples, `run.py` also checks that `classify.py` agrees with `expected.json`. When Bigman's golden file gains a kind or a field, add cases to `make_samples.py` and their results to `expected.json`; `run.py` refuses to run while a sample has no expectation.

After the agent checks, `run.py` installs `bigman_site_policy.xml` on the test manager, once as shipped and once set to the golden policy's hash, and checks every record with `wazuh-logtest` (which reads the rule files afresh, so the live manager is not restarted). The site rules were not run through a live agent.

The test can run under `setpriv --no-new-privs`, as above, so nothing it starts can gain privileges. Podman's setuid helpers are then unusable too, so Podman must already have its rootless user namespace: run any rootless container once without it, for example `podman run --rm alpine true`.

The test agent container gets `CAP_SYS_PTRACE`: without it the container's journald cannot read `/proc/<pid>/exe` of the sending process and leaves `_EXE` out, so the agent's filter drops everything. On a real computer journald runs as root and needs nothing.

The first run pulls about 1.9 GB of images and builds the test agent image (a few minutes). After that a run takes five to seven minutes (runs here took between 4 min 43 s and 6 min 40 s, depending on load), most of it waiting for the manager to start, the agent to enroll and restart, and the agent's 64-second file check. It is not part of the repository's default test gates.
