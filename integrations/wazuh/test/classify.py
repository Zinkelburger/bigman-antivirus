"""What bigman_rules.xml should do with a record, computed independently.

run.py uses this to know which alert to expect for records it has no
hand-written expectation for, such as the real exporter's output. It mirrors
manager/bigman_rules.xml; when the two disagree, the test fails and says
which record, so a rules change without a matching change here (or the other
way round) cannot pass unnoticed.

Values are compared the way Wazuh's JSON decoder presents them to rules:
numbers as integers ("3"), booleans as "true"/"false", JSON null as "null".
A field the record lacks never matches any condition.
"""

import re

# (rule ID regex, severity level) -> (rule if seen before, rule if first seen).
# The level of each rule is that of the severity rule it refines.
FAMILIES = [
    (r"^ssh\.key\.added$", "3", 117330, 117331),
    (r"^canary\.event$", "3", 117332, 117333),
    (r"^hidden\.(process|module|net-socket|libc-view)$", "3", 117334, 117335),
    (r"^linker\.preload-present$", "3", 117336, 117337),
    (r"^process\.fake-kernel-thread$", "3", 117338, 117339),
    (r"^process\.shell-socket$", "3", 117340, 117341),
    (r"^persistence\.shadowed-command$", "3", 117342, 117343),
    (r"^ssh\.login\.remote$", "2", 117350, 117351),
    (r"^ssh\.tunnel\.reverse$", "2", 117352, 117353),
    (r"^ssh\.key\.stray$", "2", 117354, 117355),
    (r"^process\.daemon-name$", "2", 117356, 117357),
]

# (level, first_seen) -> (rule, Wazuh level)
SEVERITY = {
    ("1", "false"): (117311, 3),
    ("1", "true"): (117312, 3),
    ("2", "false"): (117313, 5),
    ("2", "true"): (117314, 8),
    ("3", "false"): (117315, 10),
    ("3", "true"): (117316, 12),
}

KNOWN_KINDS = {"event", "heartbeat", "started", "stopped", "settings_changed", "source_changed", "test"}


def wazuh_value(value):
    """The string Wazuh's JSON decoder stores for a JSON scalar, or None."""
    if isinstance(value, bool):
        return "true" if value else "false"
    if value is None:
        return "null"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        return "%d" % value if value == int(value) else "%f" % value
    if isinstance(value, str):
        return value
    return None  # objects and arrays are not compared by these rules


def classify(record):
    """(rule id, Wazuh level) for a parsed record, or None if no pack rule matches."""
    b = record.get("bigman") if isinstance(record, dict) else None
    if not isinstance(b, dict):
        return None
    get = lambda name: wazuh_value(b.get(name)) if name in b else None  # noqa: E731
    schema = get("schema")
    if schema is None or not schema.startswith("bigman.event/"):
        return None
    if schema != "bigman.event/1":
        return (117302, 3)
    kind = get("kind")
    if kind is None:
        return (117303, 3)
    if kind not in KNOWN_KINDS:
        return (117366, 3)
    if kind == "heartbeat":
        return (117360, 0)
    if kind == "test":
        return (117385, 3)
    if kind == "started":
        previous = b.get("previous")
        if isinstance(previous, dict) and "clean" in previous and wazuh_value(previous["clean"]) == "false":
            return (117365, 5)
        return (117361, 3)
    if kind == "stopped":
        return (117367, 5) if get("reason") == "error" else (117362, 3)
    if kind == "settings_changed":
        lowered = get("lowered")
        if lowered == "true":
            return (117364, 7)
        if lowered == "false":
            return (117363, 3)
        return (117303, 3)
    if kind == "source_changed":
        ok, off = get("ok"), get("off")
        if off == "true":
            return (117382, 5)
        if off == "false" and ok == "true":
            return (117380, 3)
        if off == "false" and ok == "false":
            return (117381, 7)
        return (117303, 3)
    # kind == "event"
    key = (get("level"), get("first_seen"))
    if key not in SEVERITY:
        return (117310, 3)
    rule_id, level = SEVERITY[key]
    rule = get("rule")
    if rule is not None:
        for pattern, severity, seen_rule, first_rule in FAMILIES:
            if severity == key[0] and re.search(pattern, rule):
                return (first_rule if key[1] == "true" else seen_rule, level)
    return (rule_id, level)
