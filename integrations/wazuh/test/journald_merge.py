#!/usr/bin/env python3
"""What happens to an agent's existing journald block when the pack's is added.

Wazuh 4.14 merges every journald <localfile> on an agent into one reader. This
test settles, against a real manager and agent, what that does to a block
that was collecting the whole journal before the pack's filtered block was
added, and checks the configuration the README recommends instead.

  A. an unfiltered journald block, then the pack's block (agent/bigman-journald.xml)
  B. the same, but the first block filtered to exclude SYSLOG_IDENTIFIER=bigman
  C. the same, but the first block given a filter every entry passes
     (_TRANSPORT present), the obvious way to make it collect everything again

In each case it writes, as an ordinary user, a journal entry from another
program (systemd-cat -t merge-probe), a Bigman record from /usr/bin/bigmand,
and a forged Bigman record from /usr/bin/python3, and reports which reached
the manager (archives.json, with logall_json on) and how often.

Usage: integrations/wazuh/test/journald_merge.py [--keep]
Same requirements and cleanup as run.py; takes about five minutes.
"""

import argparse
import json
import os
import secrets
import shutil
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import make_samples  # noqa: E402
import run  # noqa: E402
from run import Failure, Lab, PACK, WORK, dumps, log, pexec, wait_for  # noqa: E402

PLAIN = """<ossec_config>
  <localfile>
    <location>journald</location>
    <log_format>journald</log_format>
  </localfile>
</ossec_config>
"""
EXCLUDING = """<ossec_config>
  <localfile>
    <location>journald</location>
    <log_format>journald</log_format>
    <filter field="SYSLOG_IDENTIFIER" ignore_if_missing="yes">^(?!bigman$)</filter>
  </localfile>
</ossec_config>
"""
CATCH_ALL = """<ossec_config>
  <localfile>
    <location>journald</location>
    <log_format>journald</log_format>
    <filter field="_TRANSPORT">.</filter>
  </localfile>
</ossec_config>
"""
QUIET = """<ossec_config>
  <rootcheck><disabled>yes</disabled></rootcheck>
  <syscheck><disabled>yes</disabled></syscheck>
  <sca><enabled>no</enabled></sca>
  <wodle name="syscollector"><disabled>yes</disabled></wodle>
</ossec_config>
"""


class MergeLab(Lab):
    def agent_config(self):
        conf_dir = os.path.join(self.tmp, "agent-config", "etc")
        os.makedirs(conf_dir)
        default = run.run(["podman", "run", "--rm", "--entrypoint", "cat", self.agent_image,
                           "/var/ossec/etc/ossec.conf"]).stdout
        with open(os.path.join(PACK, "agent", "bigman-journald.xml")) as f:
            pack = f.read()
        with open(os.path.join(conf_dir, "ossec.conf"), "w") as f:
            f.write("\n".join([default, PLAIN, pack, QUIET]))
        script = os.path.join(self.tmp, "bigman-heartbeat-check")
        shutil.copyfile(os.path.join(PACK, "agent", "bigman-heartbeat-check"), script)
        os.chmod(script, 0o755)
        return os.path.dirname(conf_dir), script

    def restart_collector(self):
        mark = self.agent_log_len()
        pexec(self.agent, "/var/ossec/bin/wazuh-control restart >/dev/null 2>&1", check=False)
        wait_for("the agent's log collector to open the journal",
                 lambda: "Monitoring journal entries" in self.agent_log(mark), timeout=180)
        return mark


def record(base, rid):
    rec = json.loads(json.dumps(base))
    rec["bigman"]["id"] = rid
    return rec


def round_trip(lab, label, base):
    token = secrets.token_hex(6)
    real = record(base, "bigman-wazuh-merge:%s:real" % label)
    forged = record(base, "bigman-wazuh-merge:%s:forged" % label)
    probe = "merge probe %s %s" % (label, token)
    for name, rec in (("real.jsonl", real), ("forged.jsonl", forged)):
        pexec(lab.agent, "cat > %s/%s && chmod 0644 %s/%s" % (WORK, name, WORK, name), input=dumps(rec) + "\n")
    pexec(lab.agent, "/usr/bin/bigmand %s/send_journald.py %s/real.jsonl" % (WORK, WORK), user="alice")
    pexec(lab.agent, "/usr/bin/python3 %s/send_journald.py %s/forged.jsonl" % (WORK, WORK), user="alice")
    pexec(lab.agent, "echo %s | systemd-cat -t merge-probe" % run.sh_quote(probe), user="alice")

    def archived():
        return lab.manager_json("/var/ossec/logs/archives/archives.json")

    def ids(events, rid):
        return sum(1 for e in events if e.get("data", {}).get("bigman", {}).get("id") == rid)

    wait_for("the real Bigman record of case %s" % label, lambda: ids(archived(), real["bigman"]["id"]) > 0,
             timeout=180, interval=3)
    time.sleep(20)  # the probe and the forgery were written at the same time; give them as long again
    events = archived()
    result = {
        "real Bigman record (from /usr/bin/bigmand)": ids(events, real["bigman"]["id"]),
        "forged Bigman record (from /usr/bin/python3)": ids(events, forged["bigman"]["id"]),
        "entry from another program (merge-probe)": sum(1 for e in events if probe in e.get("full_log", "")),
    }
    print("\ncase %s" % label)
    for what, n in result.items():
        print("  %-48s reached the manager %d time(s)" % (what, n))
    return result


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--wazuh-version", default=run.DEFAULT_VERSION)
    args = ap.parse_args(argv)
    started = time.monotonic()
    with open(make_samples.GOLDEN, encoding="utf-8") as f:
        base = next(r for r in map(json.loads, f) if r["bigman"]["kind"] == "event")
    lab = MergeLab(args.wazuh_version, args.keep)
    failures, results = [], {}
    try:
        lab.ensure_images()
        log("starting manager %s" % lab.manager)
        lab.start_manager()
        lab.install_pack()
        log("starting agent %s with an unfiltered journald block and the pack's block" % lab.agent)
        lab.start_agent()
        mark = lab.restart_collector()
        merged = [l for l in lab.agent_log(mark).splitlines() if "journald" in l.lower() and "logcollector" in l]
        print("agent log after start:\n  " + "\n  ".join(merged[:6]))
        pexec(lab.agent, "mkdir -p %s && chmod 0755 %s" % (WORK, WORK))
        run.run(["podman", "cp", os.path.join(HERE, "send_journald.py"), lab.agent + ":" + WORK + "/send_journald.py"])
        pexec(lab.agent, "chmod 0644 %s/send_journald.py" % WORK)
        results["A"] = round_trip(lab, "A", base)

        current = PLAIN
        for label, block, what in (("B", EXCLUDING, "excludes SYSLOG_IDENTIFIER=bigman"),
                                   ("C", CATCH_ALL, "has a filter every entry passes")):
            conf = os.path.join(lab.tmp, "ossec-%s.conf" % label)
            run.run(["podman", "cp", lab.agent + ":/var/ossec/etc/ossec.conf", conf])
            with open(conf) as f:
                text = f.read()
            if current not in text:
                raise Failure("the first journald block is not in the agent's ossec.conf as written")
            with open(conf, "w") as f:
                f.write(text.replace(current, block))
            current = block
            run.run(["podman", "cp", conf, lab.agent + ":/var/ossec/etc/ossec.conf"])
            pexec(lab.agent, "chown root:wazuh /var/ossec/etc/ossec.conf && chmod 0660 /var/ossec/etc/ossec.conf")
            log("first block now %s; restarting the agent" % what)
            lab.restart_collector()
            results[label] = round_trip(lab, label, base)
    except Failure as e:
        failures.append(str(e))
    except KeyboardInterrupt:
        failures.append("interrupted")
    finally:
        lab.cleanup()
    print("\n(%ds)" % (time.monotonic() - started))
    if failures:
        print("FAIL\n  - " + "\n  - ".join(failures))
        return 1
    b = results["B"]
    want_b = [1, 0, 1]
    got_b = list(b.values())
    if got_b != want_b:
        print("FAIL: case B should deliver the real record once, no forgery, the other program's entry once; got %s" % got_b)
        return 1
    print("PASS: case B delivers the real record once, drops the forgery and keeps collecting other programs")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
