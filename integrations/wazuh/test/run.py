#!/usr/bin/env python3
"""Prove the Bigman Wazuh pack against a real Wazuh manager and agent in Podman.

Starts a Wazuh manager and a Wazuh agent in rootless Podman containers on a
private network (no published ports), installs the pack exactly as the README
tells an administrator to, sends Bigman export records into the agent through
both sinks, and checks the manager's alerts.json (and archives.json, for
records that make no alert) for exactly the expected result. Everything it
creates is named bigman-wazuh-test-<random>-* and removed by exact name at the
end, also on failure or Ctrl-C (unless --keep).

What is sent:
  journald  every record, written to the agent container's own journal by a
            process whose executable is /usr/bin/bigmand, as the real daemon's
            journald sink would; plus a forged copy written by another program
            with identical fields, which the agent must drop.
  file      every record, appended to alice's export file in two halves with
            a rotation by rename in between; a record in a file created after
            the agent started (Wazuh skips what such a file already holds, so
            that one must not arrive) followed by one appended later (which
            must); and a record behind a symlink from bob's export path to a
            root-only file (which the agent must refuse to read).
  stopped   one more record to both sinks while the agent is stopped, which
            must arrive once it starts again.
  check     agent/bigman-heartbeat-check runs every 30 seconds for both sinks:
            alice reported, so no alert; bob has a session but never reported
            on journald (rule 117371) and has a symlink instead of an export
            file (rule 117372).

Usage:
  integrations/wazuh/test/run.py                      # the pack's samples
  integrations/wazuh/test/run.py --records out.jsonl  # e.g. real exporter output

The samples are built at each run by make_samples.py from the repository's
tests/golden/export-sample.jsonl. Their expected alerts are in expected.json
(written by hand), and classify.py, which mirrors the rules, must agree with
it. With --records, the expected alert for each record comes from classify.py.
After the agent checks, the optional manager/bigman_site_policy.xml is checked
with wazuh-logtest, as shipped and set to one policy hash.

It can run under setpriv --no-new-privs, which keeps anything it starts
from gaining privileges. Podman's setuid helpers are then unusable too, so
Podman must already have its rootless user namespace (run any rootless
container once without setpriv, e.g. podman run --rm alpine true).

Needs: podman (rootless is fine), python3, network access the first time to
pull docker.io/wazuh/wazuh-manager and wazuh-agent (about 1.9 GB) and to build
the test agent image (dnf install systemd, a few minutes). Later runs take
five to seven minutes. Not part of the default test gates.
"""

import argparse
import copy
import hashlib
import json
import os
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
PACK = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from classify import SITE_ANY, classify  # noqa: E402
import make_samples  # noqa: E402

DEFAULT_VERSION = "4.14.10"
ALICE, BOB, CAROL = ("alice", 1000), ("bob", 1001), ("carol", 1002)
EXPORT = "/home/{}/.local/state/bigman/export"
CHECK_PATH = "/usr/local/libexec/bigman-wazuh/bigman-heartbeat-check"
SECRET = "/var/lib/bigman-test-root-only.jsonl"
WORK = "/tmp/bigman-test"  # inside the agent container
LOGTEST_MAX = 30000


def log(msg):
    print("[%s] %s" % (time.strftime("%H:%M:%S"), msg), flush=True)


class Failure(Exception):
    pass


def run(args, check=True, input=None, timeout=600):
    p = subprocess.run(args, input=input, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                       universal_newlines=True, timeout=timeout)
    if check and p.returncode != 0:
        raise Failure("command failed (%d): %s\n%s%s" % (p.returncode, " ".join(args), p.stdout, p.stderr))
    return p


def pexec(container, script, user=None, check=True, input=None, timeout=300):
    args = ["podman", "exec"]
    if input is not None:
        args.append("-i")
    args += [container]
    if user:
        args += ["runuser", "-u", user, "--"]
    args += ["sh", "-c", script]
    return run(args, check=check, input=input, timeout=timeout).stdout


def wait_for(what, predicate, timeout, interval=2.0):
    deadline = time.monotonic() + timeout
    while True:
        result = predicate()
        if result:
            return result
        if time.monotonic() > deadline:
            raise Failure("timed out after %ds waiting for %s" % (timeout, what))
        time.sleep(interval)


def sh_quote(s):
    return "'" + s.replace("'", "'\"'\"'") + "'"


# ----------------------------------------------------------------- records


def load_records(path):
    with open(path, encoding="utf-8") as f:
        return parse_records([line.rstrip("\n") for line in f], path)


def parse_records(raw, path):
    lines, records, ids = [], [], set()
    if True:
        for n, line in enumerate(raw, 1):
            if not line.strip():
                continue
            try:
                rec = json.loads(line)
                rid = rec["bigman"]["id"]
            except (ValueError, KeyError, TypeError):
                raise Failure("%s line %d is not a Bigman record with bigman.id" % (path, n))
            if rid in ids:
                raise Failure("%s line %d repeats id %s; ids must be unique" % (path, n, rid))
            ids.add(rid)
            lines.append(line)
            records.append(rec)
    if not records:
        raise Failure("%s holds no records" % path)
    return lines, records


def make_samples_policy_hash(records):
    """The deployed-policy hash the site-policy check uses for a records file:
    the first policy_sha256 in it, or one that matches nothing."""
    for rec in records:
        sha = rec["bigman"].get("policy_sha256")
        if isinstance(sha, str):
            return sha
    return "0" * 64


def variant(record, suffix, user=None):
    """A copy of record with a new id (and optionally another user)."""
    rec = copy.deepcopy(record)
    b = rec["bigman"]
    b["id"] = "bigman-wazuh-test:%s" % suffix
    if user:
        b["user"], b["uid"] = user
    return rec


def dumps(rec):
    return json.dumps(rec, ensure_ascii=False, separators=(",", ":"))


# ------------------------------------------------------------------ podman


class Lab:
    def __init__(self, version, keep):
        self.version = version
        self.keep = keep
        self.prefix = "bigman-wazuh-test-" + secrets.token_hex(4)
        self.net = self.prefix + "-net"
        self.manager = self.prefix + "-manager"
        self.agent = self.prefix + "-agent"
        self.containers = []
        self.networks = []
        self.tmp = tempfile.mkdtemp(prefix="bigman-wazuh-test-")
        self.manager_image = "docker.io/wazuh/wazuh-manager:" + version
        self.agent_base = "docker.io/wazuh/wazuh-agent:" + version
        containerfile = os.path.join(HERE, "agent.Containerfile")
        with open(containerfile, "rb") as f:
            digest = hashlib.sha256(f.read()).hexdigest()[:8]
        self.agent_image = "localhost/bigman-wazuh-test-agent:%s-%s" % (version, digest)

    # -- lifecycle

    def cleanup(self):
        if self.keep:
            log("--keep: leaving %s (remove with: podman rm -f -v %s; podman network rm %s)"
                % (self.prefix, " ".join(self.containers), " ".join(self.networks)))
            return
        for name in reversed(self.containers):
            run(["podman", "rm", "--force", "--volumes", "--time", "3", name], check=False)
        for name in self.networks:
            run(["podman", "network", "rm", name], check=False)
        shutil.rmtree(self.tmp, ignore_errors=True)
        log("removed %s" % ", ".join(self.containers + self.networks))

    def ensure_images(self):
        for image in (self.manager_image, self.agent_base):
            if run(["podman", "image", "exists", image], check=False).returncode != 0:
                log("pulling %s (first run only)" % image)
                run(["podman", "pull", "--quiet", image], timeout=3600)
        if run(["podman", "image", "exists", self.agent_image], check=False).returncode != 0:
            log("building %s (first run only, a few minutes)" % self.agent_image)
            ctx = os.path.join(self.tmp, "build")
            os.mkdir(ctx)
            run(["podman", "build", "--quiet", "--build-arg", "WAZUH_VERSION=" + self.version,
                 "-t", self.agent_image, "-f", os.path.join(HERE, "agent.Containerfile"), ctx],
                timeout=3600)

    # -- manager

    def start_manager(self):
        run(["podman", "network", "create", self.net])
        self.networks.append(self.net)
        run(["podman", "run", "--detach", "--name", self.manager, "--network", self.net,
             "--hostname", "wazuh-manager", self.manager_image])
        self.containers.append(self.manager)
        self.wait_manager("start")

    def wait_manager(self, what):
        need = ("wazuh-analysisd", "wazuh-remoted", "wazuh-authd", "wazuh-db")

        def ready():
            out = pexec(self.manager, "/var/ossec/bin/wazuh-control status 2>/dev/null || true", check=False)
            return all("%s is running" % d in out for d in need)

        wait_for("the manager to %s" % what, ready, timeout=600, interval=3)

    def install_pack(self):
        """Install the decoder and rules as the README says, plus test-only settings."""
        for src, dst in (("manager/bigman_decoders.xml", "/var/ossec/etc/decoders/bigman_decoders.xml"),
                         ("manager/bigman_rules.xml", "/var/ossec/etc/rules/bigman_rules.xml")):
            run(["podman", "cp", os.path.join(PACK, src), "%s:%s" % (self.manager, dst)])
            pexec(self.manager, "chown wazuh:wazuh %s && chmod 0660 %s" % (dst, dst))
        conf = os.path.join(self.tmp, "manager-ossec.conf")
        run(["podman", "cp", self.manager + ":/var/ossec/etc/ossec.conf", conf])
        with open(conf) as f:
            text = f.read()
        # Test only: archive every event (to see records that make no alert) and
        # switch off the parts that look for an indexer this lab does not run.
        text = text.replace("<logall_json>no</logall_json>", "<logall_json>yes</logall_json>")
        text = re.sub(r"(<vulnerability-detection>\s*<enabled>)yes", r"\1no", text)
        text = re.sub(r"(<indexer>\s*<enabled>)yes", r"\1no", text)
        with open(conf, "w") as f:
            f.write(text)
        run(["podman", "cp", conf, self.manager + ":/var/ossec/etc/ossec.conf"])
        pexec(self.manager, "chown root:wazuh /var/ossec/etc/ossec.conf")
        test = run(["podman", "exec", self.manager, "/var/ossec/bin/wazuh-analysisd", "-t"], check=False)
        complaints = [l for l in (test.stdout + test.stderr).splitlines()
                      if re.search(r"ERROR|WARNING|CRITICAL", l)]
        if test.returncode != 0 or complaints:
            raise Failure("wazuh-analysisd -t rejected the pack:\n" + test.stdout + test.stderr)
        log("wazuh-analysisd -t accepts the decoder and rules")
        self.manager_log_mark = int(pexec(self.manager, "wc -l < /var/ossec/logs/ossec.log").strip())
        pexec(self.manager, "/var/ossec/bin/wazuh-control restart >/dev/null 2>&1", check=False)
        self.wait_manager("restart with the pack")

    def manager_warnings(self):
        out = pexec(self.manager, "tail -n +%d /var/ossec/logs/ossec.log" % (self.manager_log_mark + 1))
        return [l for l in out.splitlines()
                if "wazuh-analysisd" in l and re.search(r"WARNING|ERROR|CRITICAL", l)]

    def logtest(self, lines, prefix=""):
        """Rule id and level wazuh-logtest gives each line (None if no rule)."""
        data = "".join(prefix + l + "\n" for l in lines)
        out = pexec(self.manager, "/var/ossec/bin/wazuh-logtest 2>&1", input=data, timeout=600)
        chunks = out.split("**Phase 1: Completed pre-decoding.")[1:]
        results = []
        for chunk in chunks:
            phase3 = chunk.split("**Phase 3: Completed filtering (rules).")
            if len(phase3) < 2:
                results.append(None)
                continue
            rid = re.search(r"\bid: '(\d+)'", phase3[1])
            lvl = re.search(r"\blevel: '(\d+)'", phase3[1])
            results.append((int(rid.group(1)), int(lvl.group(1))) if rid and lvl else None)
        if len(results) != len(lines):
            raise Failure("wazuh-logtest returned %d results for %d lines:\n%s" % (len(results), len(lines), out[-3000:]))
        return results

    # -- agent

    def agent_config(self):
        conf_dir = os.path.join(self.tmp, "agent-config", "etc")
        os.makedirs(conf_dir)
        default = run(["podman", "run", "--rm", "--entrypoint", "cat", self.agent_image,
                       "/var/ossec/etc/ossec.conf"]).stdout
        parts = [default]
        for name in ("bigman-journald.xml", "bigman-file.xml"):
            with open(os.path.join(PACK, "agent", name)) as f:
                parts.append(f.read())
        with open(os.path.join(PACK, "agent", "bigman-heartbeat-check.xml")) as f:
            check = f.read()
        if "<interval>10m</interval>" not in check or "<tag>bigman-heartbeat</tag>" not in check:
            raise Failure("bigman-heartbeat-check.xml no longer has the interval or tag this test adjusts")
        # Test only: run the check every 30 seconds instead of every 10 minutes,
        # and a second copy of it for the file sink.
        check = check.replace("<interval>10m</interval>", "<interval>30s</interval>")
        parts.append(check)
        parts.append(check.replace("<tag>bigman-heartbeat</tag>", "<tag>bigman-heartbeat-file</tag>")
                     .replace("bigman-heartbeat-check --max-age", "bigman-heartbeat-check --sink file --max-age"))
        # Test only: quiet modules that have nothing to do with the pack.
        parts.append("""<ossec_config>
  <rootcheck><disabled>yes</disabled></rootcheck>
  <syscheck><disabled>yes</disabled></syscheck>
  <sca><enabled>no</enabled></sca>
  <wodle name="syscollector"><disabled>yes</disabled></wodle>
</ossec_config>
""")
        with open(os.path.join(conf_dir, "ossec.conf"), "w") as f:
            f.write("\n".join(parts))
        script = os.path.join(self.tmp, "bigman-heartbeat-check")
        shutil.copyfile(os.path.join(PACK, "agent", "bigman-heartbeat-check"), script)
        os.chmod(script, 0o755)
        return os.path.dirname(conf_dir), script

    def agent_log(self, start=0):
        return pexec(self.agent, "tail -n +%d /var/ossec/logs/ossec.log" % (start + 1))

    def agent_log_len(self):
        return int(pexec(self.agent, "wc -l < /var/ossec/logs/ossec.log").strip())

    def start_agent(self):
        conf, script = self.agent_config()
        # SYS_PTRACE: journald needs it to read /proc/<pid>/exe of the sending
        # process and record _EXE. On a real computer journald runs as root
        # with every capability; in a rootless container it does not by default.
        run(["podman", "run", "--detach", "--name", self.agent, "--network", self.net,
             "--hostname", "bigman-test-laptop", "--cap-add", "SYS_PTRACE",
             "-e", "WAZUH_MANAGER_SERVER=" + self.manager, "-e", "WAZUH_AGENT_NAME=bigman-test-laptop",
             "-v", conf + ":/wazuh-config-mount:ro,Z",
             "-v", script + ":" + CHECK_PATH + ":ro,Z",
             self.agent_image])
        self.containers.append(self.agent)
        wait_for("the agent to connect", lambda: "Connected to the server" in self.agent_log(), timeout=300)
        # On first contact the agent fetches its group's shared configuration and
        # reloads; wait for that so it does not restart in the middle of the test.
        try:
            wait_for("the agent's shared-configuration reload",
                     lambda: "reloading due to shared configuration" in self.agent_log(), timeout=90)
            wait_for("the agent to settle after reloading",
                     lambda: self.agent_log().split("reloading due to shared configuration")[-1]
                     .count("Monitoring journal entries") > 0, timeout=120)
        except Failure:
            log("no shared-configuration reload seen; carrying on")
        wait_for("journald in the agent container",
                 lambda: pexec(self.agent, "test -S /run/systemd/journal/socket && echo y", check=False).strip(),
                 timeout=60)

    def restart_agent(self):
        mark = self.agent_log_len()
        pexec(self.agent, "/var/ossec/bin/wazuh-control restart >/dev/null 2>&1", check=False)
        wait_for("the agent's log collector to open the journal",
                 lambda: "Monitoring journal entries" in self.agent_log(mark), timeout=180)
        wait_for("the agent's log collector to open alice's export file",
                 lambda: EXPORT.format("alice") + "/events.jsonl" in self.agent_log(mark), timeout=60)
        return mark

    def manager_json(self, path):
        out = pexec(self.manager, "cat %s 2>/dev/null || true" % path, check=False)
        items = []
        for line in out.splitlines():
            try:
                items.append(json.loads(line))
            except ValueError:
                pass
        return items


# ----------------------------------------------------------------- checks


def sink_of(event):
    return "journald" if event.get("location") == "journald" else "file"


def pack_alerts(alerts):
    """Alerts from rules 117300-117399, keyed for comparison."""
    records, checks = {}, {}
    for a in alerts:
        rule = a.get("rule", {})
        try:
            rid = int(rule.get("id", 0))
        except ValueError:
            continue
        if not 117300 <= rid <= 117399:
            continue
        data = a.get("data", {})
        if "bigman_heartbeat_check" in data:
            c = data["bigman_heartbeat_check"]
            key = (c.get("sink"), c.get("user"), c.get("status"))
            checks.setdefault(key, []).append((rid, int(rule.get("level", -1))))
        else:
            bid = data.get("bigman", {}).get("id")
            records.setdefault((sink_of(a), bid), []).append((rid, int(rule.get("level", -1))))
    return records, checks


def archived(archives):
    counts = {}
    for e in archives:
        bid = e.get("data", {}).get("bigman", {}).get("id")
        if bid:
            key = (sink_of(e), bid)
            counts[key] = counts.get(key, 0) + 1
    return counts


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter, epilog=__doc__)
    ap.add_argument("--records", help="records file (JSON lines, schema bigman.event/1); default: the pack's samples")
    ap.add_argument("--expected", help="expected results (JSON, like expected.json); default: expected.json "
                    "for the pack's samples, classify.py otherwise")
    ap.add_argument("--wazuh-version", default=DEFAULT_VERSION, help="default %(default)s")
    ap.add_argument("--timeout", type=int, default=300, help="seconds to wait for alerts (default %(default)s)")
    ap.add_argument("--keep", action="store_true", help="leave the containers running for inspection")
    args = ap.parse_args(argv)

    started = time.monotonic()
    if args.records:
        records_path = args.records
        lines, records = load_records(records_path)
    else:
        records_path = "the samples make_samples.py builds from " + os.path.relpath(make_samples.GOLDEN)
        lines, records = parse_records(make_samples.build(), "samples")
    expected_path = args.expected or (None if args.records else os.path.join(HERE, "expected.json"))

    # What should happen to each record: with the base rules (expect), and with
    # bigman_site_policy.xml installed, first as shipped (expect_any) and then
    # set to one deployed policy hash (expect_site).
    expect, expect_any, expect_site = {}, {}, {}
    mismatched = []
    hand = {}
    site_hash = make_samples_policy_hash(records)
    if expected_path:
        with open(expected_path) as f:
            loaded = json.load(f)
        hand = {k: v for k, v in loaded.items() if not k.startswith("_")}
        site_hash = loaded.get("_site_policy_sha256", site_hash)
    for rec in records:
        rid = rec["bigman"]["id"]
        computed = classify(rec)
        computed_site = classify(rec, [site_hash])
        if expected_path:
            if rid not in hand:
                raise Failure("%s has no expectation for %s" % (expected_path, rid))
            want = (hand[rid]["rule"], hand[rid]["level"])
            site = hand[rid].get("site", hand[rid])
            want_site = (site["rule"], site["level"])
            if computed != want:
                mismatched.append("%s: expected.json says %s, classify.py says %s" % (rid, want, computed))
            if computed_site != want_site:
                mismatched.append("%s with the site policy file: expected.json says %s, classify.py says %s"
                                  % (rid, want_site, computed_site))
        else:
            want, want_site = computed, computed_site
        expect[rid] = want
        expect_site[rid] = want_site
        expect_any[rid] = classify(rec, SITE_ANY)
    if mismatched:
        raise Failure("classify.py disagrees with %s:\n  %s" % (expected_path, "\n  ".join(mismatched)))
    log("%d records from %s" % (len(records), records_path))

    first_event = next((r for r in records if r["bigman"].get("kind") == "event"
                        and classify(r) and classify(r)[1] > 0), None)
    if first_event is None:
        first_event = next((r for r in records if classify(r) and classify(r)[1] > 0), None)
    if first_event is None:
        raise Failure("no record in %s makes an alert; the side cases need one" % records_path)
    forged = variant(first_event, "forged-journald")
    secret = variant(first_event, "symlink-root-only", BOB)
    carol_early = variant(first_event, "new-file-early", CAROL)
    carol_late = variant(first_event, "new-file-late", CAROL)
    while_stopped = variant(first_event, "while-agent-stopped")
    side_want = classify(first_event)
    # A heartbeat in the exporter's shape, so the heartbeat check sees alice reporting.
    check_heartbeat = {"bigman": {"schema": "bigman.event/1", "kind": "heartbeat",
                                  "id": "bigman-wazuh-test:heartbeat-for-check", "at": "2026-11-19T14:00:00Z",
                                  "host": "bigman-test-laptop", "user": "alice", "uid": 1000,
                                  "version": str(first_event["bigman"].get("version", "")),
                                  "store_id": "0000000000000000", "summary": "Bigman is running",
                                  "interval_secs": 300, "uptime_secs": 60, "managed": False,
                                  "checks": {"check_updates": True}, "export": {"journald": True, "file": True,
                                  "min_severity": "info", "evidence": "full"}, "sources": [], "last_event_id": 1}}

    lab = Lab(args.wazuh_version, args.keep)

    def on_term(signum, frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, on_term)
    failures = []
    try:
        lab.ensure_images()
        log("starting manager %s" % lab.manager)
        lab.start_manager()
        lab.install_pack()

        # wazuh-logtest: the rule for every record, including those that make no alert.
        # Very long records are left to the agent path: wazuh-logtest wraps each
        # line in a JSON request, and near 60,000 bytes it returns no result.
        short = [(l, r) for l, r in zip(lines, records) if len(l.encode()) <= LOGTEST_MAX]
        for label, prefix in (("file", ""), ("journald", "Nov 19 14:00:00 bigman-test-laptop bigman[4242]: ")):
            got = lab.logtest([l for l, _ in short], prefix)
            for (_, rec), g in zip(short, got):
                rid = rec["bigman"]["id"]
                if g != expect[rid]:
                    failures.append("logtest (%s form) %s: got %s, expected %s" % (label, rid, g, expect[rid]))
        log("wazuh-logtest: %d records checked in both forms%s" % (
            len(short), "" if len(short) == len(lines) else
            "; %d longer than %d bytes checked only through the agent" % (len(lines) - len(short), LOGTEST_MAX)))

        log("starting agent %s" % lab.agent)
        lab.start_agent()

        # Export folders as Bigman's file sink leaves them, before the log
        # collector (re)starts: alice's empty file, bob's symlink to a root-only
        # file holding a record. carol gets hers later.
        a, b = EXPORT.format("alice"), EXPORT.format("bob")
        pexec(lab.agent, "umask 077; mkdir -p %s && : > %s/events.jsonl" % (a, a), user="alice")
        pexec(lab.agent, "umask 077; printf '%%s\\n' %s > %s" % (sh_quote(dumps(secret)), SECRET))
        pexec(lab.agent, "umask 077; mkdir -p %s && ln -s %s %s/events.jsonl" % (b, SECRET, b), user="bob")
        mark = lab.restart_agent()
        log("agent ready: journald and file collection open")

        # Records and helpers into the agent container.
        pexec(lab.agent, "mkdir -p %s && chmod 0755 %s" % (WORK, WORK))
        files = {"records.jsonl": "\n".join(lines) + "\n", "forged.jsonl": dumps(forged) + "\n",
                 "heartbeat.jsonl": dumps(check_heartbeat) + "\n",
                 "carol-early.jsonl": dumps(carol_early) + "\n", "carol-late.jsonl": dumps(carol_late) + "\n",
                 "while-stopped.jsonl": dumps(while_stopped) + "\n"}
        half = len(lines) // 2
        files["first-half.jsonl"] = "".join(l + "\n" for l in lines[:half])
        files["second-half.jsonl"] = "".join(l + "\n" for l in lines[half:])
        for name, content in files.items():
            pexec(lab.agent, "cat > %s/%s && chmod 0644 %s/%s" % (WORK, name, WORK, name), input=content)
        run(["podman", "cp", os.path.join(HERE, "send_journald.py"), lab.agent + ":" + WORK + "/send_journald.py"])
        pexec(lab.agent, "chmod 0644 %s/send_journald.py" % WORK)

        # Written while the agent is stopped: both sinks must deliver it once
        # the agent is back (only-future-events "no").
        pexec(lab.agent, "/var/ossec/bin/wazuh-control stop >/dev/null 2>&1", check=False)
        wait_for("the agent to stop",
                 lambda: "wazuh-logcollector not running" in pexec(lab.agent, "/var/ossec/bin/wazuh-control status", check=False),
                 timeout=60)
        pexec(lab.agent, "/usr/bin/bigmand %s/send_journald.py %s/while-stopped.jsonl" % (WORK, WORK), user="alice")
        pexec(lab.agent, "cat %s/while-stopped.jsonl >> %s/events.jsonl" % (WORK, a), user="alice")
        mark = lab.agent_log_len()
        pexec(lab.agent, "/var/ossec/bin/wazuh-control start >/dev/null 2>&1", check=False)
        wait_for("the agent's log collector to come back",
                 lambda: "Monitoring journal entries" in lab.agent_log(mark), timeout=180)
        log("1 record written to both sinks while the agent was stopped, then the agent started again")

        sent_at = time.monotonic()
        # journald: the real path, then a forgery with identical fields from another program.
        n = pexec(lab.agent, "/usr/bin/bigmand %s/send_journald.py %s/records.jsonl" % (WORK, WORK), user="alice").strip()
        log("journald: %s records written by /usr/bin/bigmand as alice" % n)
        pexec(lab.agent, "/usr/bin/python3 %s/send_journald.py %s/forged.jsonl" % (WORK, WORK), user="alice")
        log("journald: 1 forged record written by /usr/bin/python3 as alice (must be dropped)")
        pexec(lab.agent, "/usr/bin/bigmand %s/send_journald.py %s/heartbeat.jsonl" % (WORK, WORK), user="alice")
        log("journald: 1 heartbeat for the heartbeat check (not compared)")

        # file: append half, rotate by rename at once, carry on in a new file.
        d = a
        pexec(lab.agent, "umask 077; cat %s/first-half.jsonl >> %s/events.jsonl && mv %s/events.jsonl %s/events.jsonl.1 "
              "&& cat %s/second-half.jsonl > %s/events.jsonl" % (WORK, d, d, d, WORK, d), user="alice")
        log("file: %d records to alice's file, renamed to events.jsonl.1, %d more to a new events.jsonl"
            % (half, len(lines) - half))
        d = EXPORT.format("carol")
        pexec(lab.agent, "umask 077; mkdir -p %s && cat %s/carol-early.jsonl > %s/events.jsonl" % (d, WORK, d), user="carol")
        log("file: carol's export file created after the agent started, holding 1 record")

        # Sessions for the heartbeat check: alice and bob are logged in.
        pexec(lab.agent, "for u in 1000 1001; do mkdir -p /run/user/$u && chown $u:$u /run/user/$u && chmod 0700 /run/user/$u; done")

        wait_for("the agent to notice carol's new file",
                 lambda: EXPORT.format("carol") + "/events.jsonl" in lab.agent_log(mark), timeout=150)
        pexec(lab.agent, "cat %s/carol-late.jsonl >> %s/events.jsonl" % (WORK, d), user="carol")
        log("file: 1 record appended to carol's file after the agent picked it up")

        # Expected outcome.
        want_alerts = {}
        want_archived = {}
        for rec in records:
            rid = rec["bigman"]["id"]
            for sink in ("journald", "file"):
                want_archived[(sink, rid)] = 1
                if expect[rid] and expect[rid][1] > 0:
                    want_alerts[(sink, rid)] = expect[rid]
        cl = carol_late["bigman"]["id"]
        want_alerts[("file", cl)] = side_want
        want_archived[("file", cl)] = 1
        for sink in ("journald", "file"):
            want_alerts[(sink, while_stopped["bigman"]["id"])] = side_want
        never = [("journald", forged["bigman"]["id"]), ("file", secret["bigman"]["id"]),
                 ("journald", secret["bigman"]["id"]), ("file", carol_early["bigman"]["id"])]
        want_checks = {("journald", "bob", "missing"): (117371, 9), ("file", "bob", "error"): (117372, 5)}

        def complete():
            got, checks = pack_alerts(lab.manager_json("/var/ossec/logs/alerts/alerts.json"))
            return all(k in got for k in want_alerts) and all(k in checks for k in want_checks)

        try:
            wait_for("the expected alerts", complete, timeout=args.timeout, interval=5)
            log("all expected alerts present after %ds; waiting 20s for strays" % (time.monotonic() - sent_at))
            time.sleep(20)
        except Failure as e:
            failures.append(str(e))

        alerts = lab.manager_json("/var/ossec/logs/alerts/alerts.json")
        archives = lab.manager_json("/var/ossec/logs/archives/archives.json")
        got, checks = pack_alerts(alerts)
        counts = archived(archives)

        # Compare.
        print()
        print("%-58s %-16s %-16s %-16s" % ("record", "expected", "journald", "file"))
        for rec in records + [while_stopped, carol_late]:
            rid = rec["bigman"]["id"]
            want = expect.get(rid, side_want)
            cells = []
            for sink in ("journald", "file"):
                key = (sink, rid)
                if rec is carol_late and sink == "journald":
                    cells.append("-")
                    continue
                if want and want[1] > 0:
                    g = got.get(key, [])
                    cells.append(",".join("%d/%d" % x for x in g) or "none")
                    if g != [want]:
                        failures.append("%s via %s: got alerts %s, expected exactly one %s" % (rid, sink, g, want))
                else:
                    g = got.get(key, [])
                    n = counts.get(key, 0)
                    cells.append("no alert, archived %d" % n if not g else ",".join("%d/%d" % x for x in g))
                    if g:
                        failures.append("%s via %s: expected no alert, got %s" % (rid, sink, g))
                if counts.get(key, 0) != 1:
                    failures.append("%s via %s: archived %d times, expected once" % (rid, sink, counts.get(key, 0)))
            print("%-58s %-16s %-16s %-16s" % (rid[-58:], "%s/%s" % want if want else "none", *cells))

        for key in never:
            if key in got or counts.get(key):
                failures.append("%s via %s must not reach the manager: alerts %s, archived %d"
                                % (key[1], key[0], got.get(key), counts.get(key, 0)))
        print()
        for key, label in ((never[0], "forged journald record (python3, not bigmand)"),
                           (never[1], "record behind bob's symlink to a root-only file"),
                           (never[3], "record already in carol's file when the agent found it")):
            print("%-58s %s" % (label, "not received (expected)" if key not in got and not counts.get(key)
                                else "RECEIVED"))
        for key, want in want_checks.items():
            g = checks.get(key, [])
            print("%-58s %s" % ("heartbeat check %s: %s %s" % key, "%d alert(s) %s" % (len(g), sorted(set(g))) if g else "none"))
            if not g or set(g) != {want}:
                failures.append("heartbeat check %s: got %s, expected rule/level %s" % (key, g, want))
        for key, g in checks.items():
            if key not in want_checks:
                failures.append("unexpected heartbeat check alert %s: %s" % (key, g))
        compared = {(s, r["bigman"]["id"]) for r in records + [while_stopped, carol_late] for s in ("journald", "file")}
        for key, g in got.items():
            if key not in compared and key not in never:
                failures.append("unexpected alert for %s via %s: %s" % (key[1], key[0], g))

        # The optional site policy file, with wazuh-logtest (it reads the rule
        # files afresh for each run, so the live manager is not restarted):
        # as shipped it must change nothing but add 117326; set to one hash
        # it must also flag other policies (117327).
        short = [(l, r) for l, r in zip(lines, records) if len(l.encode()) <= LOGTEST_MAX]
        site_src = os.path.join(PACK, "manager", "bigman_site_policy.xml")
        with open(site_src) as f:
            site_text = f.read()
        shipped = '<var name="BIGMAN_POLICY_SHA256">[0-9a-f]{64}</var>'
        if shipped not in site_text:
            raise Failure("bigman_site_policy.xml no longer has the variable line this test sets")
        for label, text, want in (("as shipped", site_text, expect_any),
                                  ("set to %s..." % site_hash[:12], site_text.replace(
                                      shipped, '<var name="BIGMAN_POLICY_SHA256">%s</var>' % site_hash), expect_site)):
            path = os.path.join(lab.tmp, "bigman_site_policy.xml")
            with open(path, "w") as f:
                f.write(text)
            run(["podman", "cp", path, lab.manager + ":/var/ossec/etc/rules/bigman_site_policy.xml"])
            pexec(lab.manager, "chown wazuh:wazuh /var/ossec/etc/rules/bigman_site_policy.xml && "
                  "chmod 0660 /var/ossec/etc/rules/bigman_site_policy.xml")
            test = run(["podman", "exec", lab.manager, "/var/ossec/bin/wazuh-analysisd", "-t"], check=False)
            if test.returncode != 0 or re.search(r"ERROR|WARNING|CRITICAL", test.stdout + test.stderr):
                failures.append("wazuh-analysisd -t rejected bigman_site_policy.xml (%s):\n%s"
                                % (label, test.stdout + test.stderr))
                continue
            got = lab.logtest([l for l, _ in short])
            changed = 0
            for (_, rec), g in zip(short, got):
                rid = rec["bigman"]["id"]
                if g != want[rid]:
                    failures.append("site policy file %s, %s: got %s, expected %s" % (label, rid, g, want[rid]))
                if want[rid] != expect[rid]:
                    changed += 1
            print("site policy file %s: %d records checked with wazuh-logtest, %d of them get a site rule"
                  % (label, len(short), changed))

        warnings = lab.manager_warnings()
        for w in warnings:
            if re.search(r"1173\d\d|bigman|[Mm]itre", w):
                failures.append("manager log: " + w)
        refused = [l for l in lab.agent_log(mark).splitlines()
                   if SECRET in l or (EXPORT.format("bob") in l and "WARNING" in l)]
        if refused:
            print("\nagent log on bob's symlink:\n  " + "\n  ".join(refused[:3]))
        rotated = [e for e in archives if "File rotated" in e.get("full_log", "")
                   and EXPORT.format("alice") in e.get("full_log", "")]
        print("agent reported the rotation of alice's file: %s" % ("yes" if rotated else "no"))
    except Failure as e:
        failures.append(str(e))
    except KeyboardInterrupt:
        failures.append("interrupted")
    finally:
        lab.cleanup()

    elapsed = time.monotonic() - started
    print()
    if failures:
        print("FAIL (%ds)" % elapsed)
        for f in failures:
            print("  - " + f)
        return 1
    print("PASS (%ds): every record gave exactly the expected result through a real agent and manager" % elapsed)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Failure as e:
        print("FAIL: %s" % e, file=sys.stderr)
        sys.exit(1)
