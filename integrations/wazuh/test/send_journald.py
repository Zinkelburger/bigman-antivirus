"""Write Bigman export records to the journal the way bigmand's journald sink does.

Runs inside the test agent container as an ordinary user, interpreted by
/usr/bin/bigmand (a copy of Python there), so journald stamps each entry with
_EXE=/usr/bin/bigmand and the user's _UID, as it would for the real daemon.

Each line of the input file is one record. Fields follow the export contract:
MESSAGE is the record, SYSLOG_IDENTIFIER=bigman, PRIORITY (6 info, 5 review,
4 high; lifecycle 6), BIGMAN_SCHEMA, BIGMAN_KIND, and BIGMAN_RULE and
BIGMAN_SEVERITY when the record has them. Sent with the native protocol over
/run/systemd/journal/socket, one datagram per record.

Usage: bigmand send_journald.py RECORDS.jsonl
Python 3.9 compatible (the agent image's interpreter).
"""

import json
import socket
import struct
import sys

SOCKET = "/run/systemd/journal/socket"
PRIORITY = {"info": "6", "review": "5", "high": "4"}


def field(name, value):
    data = value.encode("utf-8")
    if b"\n" in data:
        # Binary-safe form: name, newline, little-endian 64-bit length, data.
        return name.encode() + b"\n" + struct.pack("<Q", len(data)) + data + b"\n"
    return name.encode() + b"=" + data + b"\n"


def entry(line):
    record = json.loads(line)["bigman"]
    fields = [
        ("MESSAGE", line),
        ("SYSLOG_IDENTIFIER", "bigman"),
        ("PRIORITY", PRIORITY.get(record.get("severity"), "6") if record.get("kind") == "event" else "6"),
        ("BIGMAN_SCHEMA", record.get("schema", "")),
        ("BIGMAN_KIND", record.get("kind", "")),
    ]
    if "rule" in record:
        fields.append(("BIGMAN_RULE", record["rule"]))
    if "severity" in record:
        fields.append(("BIGMAN_SEVERITY", record["severity"]))
    return b"".join(field(k, v) for k, v in fields)


def main():
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    sent = 0
    with open(sys.argv[1], encoding="utf-8") as f:
        for line in f:
            line = line.rstrip("\n")
            if line:
                sock.sendto(entry(line), SOCKET)
                sent += 1
    print(sent)


if __name__ == "__main__":
    main()
