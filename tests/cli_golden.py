#!/usr/bin/env python3
"""Golden output parity for the CLI. Hermetic: synthetic inputs, empty PATH, private HOME.

Run with --update to rewrite the golden files after an intentional output change."""
import difflib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import hardening_fakes

binary = Path(sys.argv[1]).resolve()
# Only a debug build runs stand-ins alone; every child gets child_env.
hardening_fakes.hermetic(binary)
update = '--update' in sys.argv
here = Path(__file__).resolve().parent / 'golden'
inputs = here / 'inputs'
UUID = re.compile(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}')


def show_diff(golden, actual):
    old = golden.read_text().splitlines(keepends=True) if golden.exists() else []
    sys.stdout.writelines(difflib.unified_diff(old, actual.read_text().splitlines(keepends=True), str(golden), str(actual)))


def normalize(text, root):
    text = text.replace(str(root), '<root>').replace(str(inputs), '<inputs>')
    text = UUID.sub('<uuid>', text)
    return re.sub(r'"created": \d+', '"created": 0', text)


with tempfile.TemporaryDirectory(prefix='bigman-golden-') as work:
    root = Path(work)
    home = root / 'home'
    (home / 'Downloads').mkdir(parents=True)
    (home / '.bashrc').write_text('echo golden startup fixture\n')
    tools = root / 'tools'
    tools.mkdir()
    env = hardening_fakes.child_env(tools, home, root / 'xdg-runtime')
    cases = [
        ('doctor.json', ['--json', 'doctor'], None),
        ('inspect.txt', ['inspect', inputs / 'installer.sh'], None),
        ('inspect.json', ['--json', 'inspect', inputs / 'installer.sh'], None),
        ('stdin.txt', [], (inputs / 'installer.sh').read_bytes()),
        ('packages.json', ['--json', 'packages', inputs / 'project'], None),
    ]
    failures = []
    for name, args, stdin in cases:
        result = subprocess.run([str(binary), '--state', str(root / 'state'), *map(str, args)],
                                env=env, input=stdin, capture_output=True, timeout=60)
        actual = f'exit {result.returncode}\n' + normalize(result.stdout.decode(), root)
        golden = here / name
        if update:
            golden.write_text(actual)
        elif not golden.exists() or golden.read_text() != actual:
            failures.append(name)
            (root / name).write_text(actual)
            show_diff(golden, root / name)
    # The export samples are a plain JSON-lines file integrators consume, so it
    # holds exactly what `bigman export sample` prints, without an exit line.
    sample = subprocess.run([str(binary), '--state', str(root / 'state'), 'export', 'sample'],
                            env=env, capture_output=True, timeout=60)
    golden = here / 'export-sample.jsonl'
    if update:
        golden.write_bytes(sample.stdout)
    elif sample.returncode != 0 or golden.read_bytes() != sample.stdout:
        failures.append('export-sample.jsonl')
        (root / 'export-sample.jsonl').write_bytes(sample.stdout)
        show_diff(golden, root / 'export-sample.jsonl')
    if failures:
        sys.exit(f'FAIL: golden output differs for {", ".join(failures)}')
    print('UPDATED' if update else 'PASS', ', '.join([name for name, _, _ in cases] + ['export-sample.jsonl']))
