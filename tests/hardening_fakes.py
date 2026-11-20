"""Stand-in system tools for the hardening tests, so `bigman harden` runs
hermetically and its administrator changes are exercised without root.

- systemctl keeps unit states in a JSON file: sshd starts enabled and running,
  every other unit is not installed. `enable/disable --now` update the file.
- pkexec logs each command line (the program by name), then runs it only when
  the program is one of these fakes; a script (sh -c) is logged and not run.
  Bigman finds these through BIGMAN_TEST_STAND_INS, never PATH, and debug builds
  only honour that variable. Creating `deny-pkexec` in the tools folder makes it exit 126, as when the
  password dialog is dismissed.
- npm 10 keeps `ignore-scripts` in a file; kwriteconfig6 edits the private
  kscreenlockerrc; dbus-send does nothing.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

# How each program is asked whether it honours BIGMAN_TEST_STAND_INS
# (STAND_INS_PROBE in crates/admin/src/system.rs). Each answers without
# reading or changing anything.
PROBES = {
    'bigman': ['receipt', '--manager', 'test-stand-ins'],
    'bigmand': ['--inspect-child', 'test-stand-ins'],
    'bigman-admin': ['--test-stand-ins'],
}


def require_stand_ins(*programs) -> None:
    """Exits unless every program given takes pkexec and the programs root runs
    from the stand-in folder. Only debug builds do. A release build ignores
    BIGMAN_TEST_STAND_INS, so a suite run against one would call the real
    /usr/bin/pkexec and put a password dialog on the desktop of whoever is
    logged in. Call this before anything else in a suite that uses the fakes."""
    with tempfile.TemporaryDirectory(prefix='bigman-stand-ins-') as folder:
        for program in map(Path, programs):
            try:
                answer = subprocess.run([str(program), *PROBES[program.name]], env=dict(os.environ, BIGMAN_TEST_STAND_INS=folder),
                                        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
                honoured = answer.returncode == 0 and answer.stdout.strip() == folder
            except (OSError, subprocess.SubprocessError, KeyError):
                honoured = False
            if not honoured:
                sys.exit(f'{program} does not use stand-in programs (BIGMAN_TEST_STAND_INS), so this suite would run the real pkexec with it. '
                         'Nothing was run. Only debug builds use stand-ins: build without --release (cargo build --locked) and pass target/debug.')

SYSTEMCTL = r'''
import json, pathlib, sys
state = pathlib.Path(__file__).with_name('units.json')
units = json.loads(state.read_text())
args = sys.argv[1:]
if args[:2] == ['--user', 'show-environment'] or 'display-manager.service' in args:
    sys.exit(0)
if args and args[0] == 'show':
    names = [a for a in args[1:] if not a.startswith('-') and '=' not in a and ',' not in a]
    blocks = []
    for name in names:
        u = units.get(name, {'load': 'not-found', 'enabled': '', 'active': 'inactive'})
        blocks.append(f"Id={name}\nLoadState={u['load']}\nUnitFileState={u['enabled']}\nActiveState={u['active']}")
    print('\n\n'.join(blocks))
    sys.exit(0)
if args[:1] in (['enable'], ['disable']) and '--now' in args:
    on = args[0] == 'enable'
    for name in args[1:]:
        if name in units:
            units[name].update(enabled='enabled' if on else 'disabled', active='active' if on else 'inactive')
    state.write_text(json.dumps(units))
    sys.exit(0)
sys.exit(1)
'''

PKEXEC = r'''
import json, os, pathlib, shutil, sys
here = pathlib.Path(__file__).parent
with open(here / 'pkexec.log', 'a') as log:
    log.write(json.dumps(sys.argv[1:]) + '\n')
if (here / 'deny-pkexec').exists():
    sys.exit(126)
program = shutil.which(sys.argv[1])
if program and pathlib.Path(program).parent == here:
    os.execv(program, sys.argv[1:])
'''

NPM = r'''
import pathlib, sys
setting = pathlib.Path(__file__).with_name('npm-ignore-scripts')
args = sys.argv[1:]
if args == ['--version']:
    print('10.9.8')
elif args[:3] == ['config', 'get', 'ignore-scripts']:
    print(setting.read_text() if setting.exists() else 'false')
elif args[:4] == ['config', 'set', 'ignore-scripts', 'true']:
    setting.write_text('true')
elif args[:3] == ['config', 'delete', 'ignore-scripts']:
    setting.unlink(missing_ok=True)
else:
    sys.exit(1)
'''

KWRITECONFIG = r'''
import os, pathlib, sys
args = sys.argv[1:]
opt = lambda name: args[args.index(name) + 1]
path = pathlib.Path(os.environ['XDG_CONFIG_HOME']) / opt('--file')
group, key = opt('--group'), opt('--key')
lines = path.read_text().splitlines() if path.exists() else []
out, section = [], None
for line in lines:
    if line.startswith('['):
        section = line.strip('[]')
    elif section == group and line.split('=', 1)[0] == key:
        continue
    out.append(line)
if '--delete' not in args:
    value = args[-1]
    if f'[{group}]' not in out:
        out.append(f'[{group}]')
    out.insert(out.index(f'[{group}]') + 1, f'{key}={value}')
path.write_text('\n'.join(out) + '\n')
'''


def install(tools: Path) -> dict:
    """Writes the fakes into `tools` and returns the environment additions."""
    tools.mkdir(parents=True, exist_ok=True)
    (tools / 'units.json').write_text(json.dumps({'sshd.service': {'load': 'loaded', 'enabled': 'enabled', 'active': 'active'}}))
    for name, body in [('systemctl', SYSTEMCTL), ('pkexec', PKEXEC), ('npm', NPM), ('kwriteconfig6', KWRITECONFIG), ('dbus-send', ''), ('sh', '')]:
        script = tools / name
        script.write_text(f'#!{sys.executable}\n{body}')
        script.chmod(0o700)
    # The home-folder change runs chmod itself; give it the real one.
    os.symlink('/usr/bin/chmod' if Path('/usr/bin/chmod').exists() else '/bin/chmod', tools / 'chmod')
    return {'PATH': str(tools), 'BIGMAN_TEST_STAND_INS': str(tools), 'XDG_CURRENT_DESKTOP': 'KDE'}


def prepare_home(home: Path) -> None:
    """A home folder others can open, npm in use, and a screen that never locks."""
    (home / '.npm').mkdir(parents=True, exist_ok=True)
    config = home / '.config'
    config.mkdir(parents=True, exist_ok=True)
    (config / 'kscreenlockerrc').write_text('[Daemon]\nAutolock=false\n')
    home.chmod(0o755)


def pkexec_calls(tools: Path) -> list:
    log = tools / 'pkexec.log'
    calls = [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []
    # Bigman names each program by its full path; compare by name.
    return [[Path(c[0]).name, *c[1:]] if c else c for c in calls]


def unit(tools: Path, name: str) -> dict:
    return json.loads((tools / 'units.json').read_text())[name]


def set_unit(tools: Path, name: str, state: dict) -> None:
    """Changes a unit as something else on the computer would, between a preview and its apply."""
    units = json.loads((tools / 'units.json').read_text())
    units[name] = state
    (tools / 'units.json').write_text(json.dumps(units))


def drop_unit(tools: Path, name: str) -> None:
    units = json.loads((tools / 'units.json').read_text())
    units.pop(name, None)
    (tools / 'units.json').write_text(json.dumps(units))
