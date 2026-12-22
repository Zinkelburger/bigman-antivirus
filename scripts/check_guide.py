#!/usr/bin/env python3
"""Check that the user guide covers every threat and that its links work.

    python3 -I scripts/check_guide.py          # also print an empty row for each missing entry
    python3 -I scripts/check_guide.py --check  # problems only; exit 1 when there are any

Offline, a second or less. It checks that:

- docs/guide/mitigations.md has every entry of docs/threats exactly once, in
  order, linked to its own heading, with no empty cell;
- every relative link and #anchor in docs/guide and docs/threats/README.md
  leads somewhere, and every rule named in the table exists in docs/rules.md;
- the counts in docs/threats/README.md match the files' own summary tables.
"""
from __future__ import annotations

import argparse
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUIDE = ROOT / "docs" / "guide"
THREATS = ROOT / "docs" / "threats"
TABLE = GUIDE / "mitigations.md"
STATES = ("Covered", "Partial", "Gap")
CELL = re.compile(r"(?<!\\)\|")
LINK = re.compile(r"\]\(([^)\s]+)\)")


def prose(text: str) -> str:
    """The text without fenced blocks and code spans, whose brackets are not links.

    A link's own text may be a code span, so only the span's content goes.
    """
    text = re.sub(r"^(`{3,}).*?^\1", "", text, flags=re.S | re.M)
    return re.sub(r"`[^`\n]*`", "``", text)


def slug(heading: str) -> str:
    """GitHub's anchor for a heading."""
    heading = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", heading.strip().lower())
    return re.sub(r"[^\w\- ]", "", heading).replace(" ", "-")


def anchors(path: Path) -> set[str]:
    seen: Counter[str] = Counter()
    found = set()
    text = re.sub(r"^(`{3,}).*?^\1", "", path.read_text(), flags=re.S | re.M)
    for heading in re.findall(r"^#{1,6} (.+)$", text, re.M):
        name = slug(heading)
        found.add(f"{name}-{seen[name]}" if seen[name] else name)
        seen[name] += 1
    return found


def cells(line: str) -> list[str]:
    return [c.strip() for c in CELL.split(line)[1:-1]]


def entries() -> list[tuple[str, str, str]]:
    """Every threat: its ID, title, and the link the table should use."""
    found = []
    for path in sorted(THREATS.glob("0*.md")):
        for heading in re.findall(r"^### ([A-Z]{2}-\d\d .+)$", path.read_text(), re.M):
            ident, title = heading.split(" ", 1)
            found.append((ident, title, f"../threats/{path.name}#{slug(heading)}"))
    return found


def check_table(threats: list[tuple[str, str, str]]) -> tuple[list[str], list[str]]:
    problems = []
    rows = [cells(l) for l in TABLE.read_text().splitlines() if re.match(r"\| \[[A-Z]{2}-\d\d\]", l)]
    links = {ident: link for ident, _, link in threats}
    order = []
    for row in rows:
        ident, link = re.match(r"\[([A-Z]{2}-\d\d)\]\(([^)]*)\)", row[0]).groups()
        order.append(ident)
        if len(row) != 4 or not all(row):
            problems.append(f"mitigations.md: {ident} needs four filled cells")
        if links.get(ident) != link:
            problems.append(f"mitigations.md: {ident} should link to {links.get(ident, 'no such entry')}")
    problems += [f"mitigations.md: {i} appears {n} times" for i, n in Counter(order).items() if n > 1]
    missing = [ident for ident in links if ident not in order]
    problems += [f"mitigations.md: {i} is missing" for i in missing]
    if not missing and order != list(links):
        problems.append("mitigations.md: entries are not in the threat files' order")
    return problems, missing


def check_links() -> list[str]:
    problems = []
    rules = anchors(ROOT / "docs" / "rules.md")
    for path in [*sorted(GUIDE.glob("*.md")), THREATS / "README.md"]:
        text = path.read_text()
        for target in LINK.findall(prose(text)):
            if re.match(r"[a-z]+:", target):
                continue
            name, _, anchor = target.partition("#")
            to = (path.parent / name).resolve() if name else path
            if not to.exists():
                problems.append(f"{path.name}: {target} does not exist")
            elif anchor and to.suffix == ".md" and anchor not in anchors_of(to):
                problems.append(f"{path.name}: {target} has no such heading")
        for rule, anchor in re.findall(r"\[`([a-z]+\.[^`]+)`\]\(\.\./rules\.md#([^)]*)\)", text):
            if slug(rule) != anchor or anchor not in rules:
                problems.append(f"{path.name}: {rule} is not a rule, or links to another one")
    return problems


CACHE: dict[Path, set[str]] = {}


def anchors_of(path: Path) -> set[str]:
    if path not in CACHE:
        CACHE[path] = anchors(path)
    return CACHE[path]


def check_counts() -> list[str]:
    problems = []
    readme = (THREATS / "README.md").read_text()
    total = Counter()
    for path in sorted(THREATS.glob("0*.md")):
        counts, seen = Counter(), set()
        for line in path.read_text().splitlines():
            row = cells(line) if re.match(r"\| [A-Z]{2}-\d\d \|", line) else []
            if len(row) != 5 or row[0] in seen:
                continue
            seen.add(row[0])
            state = next((s for s in STATES if row[3].startswith(s)), None)
            if state is None:
                problems.append(f"{path.name}: {row[0]} is none of {', '.join(STATES)} in the summary table")
            counts[state] += 1
        total += counts
        want = f"| {len(seen)} | " + " | ".join(str(counts[s]) for s in STATES) + " |"
        line = next((l for l in readme.splitlines() if f"(./{path.name})" in l), "")
        if not line.endswith(want):
            problems.append(f"threats/README.md: {path.name} should end with {want}")
    want = " | ".join(f"**{n}**" for n in (sum(total.values()), *(total[s] for s in STATES)))
    if want not in readme:
        problems.append(f"threats/README.md: the total should be {want}")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="print problems only")
    args = parser.parse_args()
    threats = entries()
    problems, missing = check_table(threats)
    if not args.check:
        for ident, title, link in threats:
            if ident in missing:
                print(f"| [{ident}]({link}) | {title} |  |  |")
    problems += check_links() + check_counts()
    for problem in problems:
        print(problem, file=sys.stderr)
    print(f"{len(threats)} threats, {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
