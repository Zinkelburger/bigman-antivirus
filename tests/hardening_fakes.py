"""Stand-in system tools for the hardening tests, so `bigman harden` runs
hermetically and its administrator changes are exercised without root.

- systemctl keeps unit states in a JSON file: sshd starts enabled and running,
  every other unit is not installed. `enable/disable --now` update the file.
- pkexec logs each command line (the program by name), then runs it only when
  the program is one of these fakes; a script (sh -c) is logged and not run.
  Bigman finds these through BIGMAN_TEST_STAND_INS, never PATH, and debug builds
  only honour that variable. Creating `deny-pkexec` in the tools folder makes it exit 126, as when the
  password dialog is dismissed.
- npm keeps `ignore-scripts` in a file, says it is 10.9.8 unless a file
  `npm-version` in the tools folder says otherwise, and reads
  `min-release-age` from the private ~/.npmrc; kwriteconfig6 edits the private
  kscreenlockerrc; dbus-send does nothing; chmod runs the real one.

Every suite also starts its children through this module (`hermetic` and
`child_env`), so none of them can act on the computer running the tests:

- Each child gets an environment built from nothing: PATH is the stand-in
  folder alone, and BIGMAN_TEST_STAND_INS names the same folder, so a debug
  Bigman runs every program that changes the computer or shows something on
  its desktop from there or refuses (crates/core/src/acting.rs). HOME, the XDG
  folders and XDG_RUNTIME_DIR are scratch folders; no session or system bus
  address and no display reach it.
- Each child starts in a process group of its own, and at exit only those
  groups are ended (killpg), and only while their leader is unreaped, so the
  group ID is still the suite's.
- At exit the journal is read: a polkit authentication request or a pkexec
  run during the suite fails it.
"""
import atexit
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

STAND_INS = 'BIGMAN_TEST_STAND_INS'

# How each program is asked whether it honours BIGMAN_TEST_STAND_INS
# (STAND_INS_PROBE in crates/admin/src/system.rs). Each answers without
# reading or changing anything.
PROBES = {
    'bigman': ['receipt', '--manager', 'test-stand-ins'],
    'bigmand': ['--inspect-child', 'test-stand-ins'],
    'bigman-admin': ['--test-stand-ins'],
}

# What a child may take from the suite's own environment: nothing that leads
# to the desktop session, its buses or its windows.
KEPT = ('LANG', 'LC_ALL', 'LC_CTYPE', 'LC_MESSAGES', 'TZ', 'TMPDIR', 'USER', 'LOGNAME', 'RUST_BACKTRACE')
# What a child must never be given: the way to the desktop's buses and windows.
FORBIDDEN = ('DBUS_SESSION_BUS_ADDRESS', 'DBUS_SYSTEM_BUS_ADDRESS', 'DISPLAY', 'WAYLAND_DISPLAY', 'XAUTHORITY')


def _kept() -> dict:
    return {k: os.environ[k] for k in KEPT if k in os.environ}


def child_env(tools: Path, home: Path, runtime: Path, **extra) -> dict:
    """The environment for every child of a suite, built from nothing rather
    than from this process's own. `tools` is the stand-in folder: PATH is that
    folder alone and BIGMAN_TEST_STAND_INS names it. HOME and the XDG folders
    are under `home`, XDG_RUNTIME_DIR is `runtime` (made here, mode 0700); no
    D-Bus address and no display are passed on. `extra` adds or replaces
    variables (BIGMAN_SOCKET, ...)."""
    runtime.mkdir(mode=0o700, parents=True, exist_ok=True)
    env = _kept()
    env.update(PATH=str(tools), HOME=str(home), XDG_CONFIG_HOME=str(home / '.config'),
               XDG_DATA_HOME=str(home / '.local/share'), XDG_STATE_HOME=str(home / '.local/state'),
               XDG_CACHE_HOME=str(home / '.cache'), XDG_RUNTIME_DIR=str(runtime))
    env[STAND_INS] = str(tools)
    env.update({k: str(v) for k, v in extra.items()})
    return env


def require_stand_ins(*programs) -> None:
    """Exits unless every program given takes pkexec and the programs root runs
    from the stand-in folder. Only debug builds do. A release build ignores
    BIGMAN_TEST_STAND_INS, so a suite run against one would call the real
    /usr/bin/pkexec and put a password dialog on the desktop of whoever is
    logged in. Call this before anything else in a suite that uses the fakes."""
    with tempfile.TemporaryDirectory(prefix='bigman-stand-ins-') as folder:
        for program in map(Path, programs):
            try:
                answer = subprocess.run([str(program), *PROBES[program.name]], env=dict(_kept(), PATH=folder, HOME=folder, **{STAND_INS: folder}),
                                        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
                honoured = answer.returncode == 0 and answer.stdout.strip() == folder
            except (OSError, subprocess.SubprocessError, KeyError):
                honoured = False
            if not honoured:
                sys.exit(f'{program} does not use stand-in programs (BIGMAN_TEST_STAND_INS), so this suite would run the real pkexec with it. '
                         'Nothing was run. Only debug builds use stand-ins: build without --release (cargo build --locked) and pass target/debug.')


_popen_init = subprocess.Popen.__init__
_children = []
_journal = {}


def _hermetic_init(self, args, *rest, **kw):
    """subprocess.Popen as every suite runs it: the environment must come from
    child_env (or a dict made from one), and the child gets a process group of
    its own and no terminal input unless it asked for them."""
    env = kw.get('env')
    problem = None
    if env is None:
        problem = "it would inherit the suite's own environment; give it env=child_env(...)"
    elif not env.get(STAND_INS) or env.get('PATH') != env[STAND_INS]:
        problem = f'its PATH must be the stand-in folder alone, the one {STAND_INS} names'
    elif any(k in env for k in FORBIDDEN):
        problem = f'it would be given {", ".join(k for k in FORBIDDEN if k in env)}'
    if problem:
        raise AssertionError(f'Not started: {args!r}: {problem} (tests/hardening_fakes.py).')
    if not kw.get('start_new_session') and kw.get('process_group') is None:
        kw['process_group'] = 0
    if kw.get('stdin') is None:
        kw['stdin'] = subprocess.DEVNULL
    _popen_init(self, args, *rest, **kw)
    _children.append(self)


def _end_children() -> None:
    for child in _children:
        # Unreaped, its PID is still its process group's ID and no other
        # process can have it, so only what this suite started is ended.
        if child.returncode is None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                pass


# Journal lines that mean polkit was asked (or pkexec ran) for someone.
POLKIT_REQUEST = re.compile(r'authenticat|Executing command|Not authorized|Error executing')


def polkit_requests(since: float) -> list:
    """polkitd's and pkexec's journal lines about a request since `since`
    (a time.time()). None when the journal cannot be read."""
    journalctl = _journal.get('journalctl')
    if not journalctl:
        return None
    try:
        out = _run_unguarded([journalctl, '--since', f'@{int(since) - 1}', '--no-pager', '-q', '-o', 'short-iso',
                              '-t', 'polkitd', '-t', 'pkexec'])
    except (OSError, subprocess.SubprocessError):
        return None
    if out.returncode != 0:
        return None
    return [line for line in out.stdout.splitlines() if POLKIT_REQUEST.search(line)]


def _run_unguarded(argv):
    """The suite's own reads of this computer (the journal), outside the rule
    for Bigman's children."""
    proc = subprocess.Popen.__new__(subprocess.Popen)
    _popen_init(proc, argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                env=dict(_kept(), PATH='/usr/bin:/bin'))
    out, err = proc.communicate(timeout=60)
    return subprocess.CompletedProcess(argv, proc.returncode, out, err)


def _finish() -> None:
    _end_children()
    found = polkit_requests(_journal['since'])
    if found is None:
        print('Note: the journal could not be read, so this suite could not check that polkit was never asked.', file=sys.stderr)
    elif found:
        print('FAIL: polkit was asked for authorization, or pkexec ran, while this suite ran (another program on this computer '
              'may have caused it; look before believing the suite):\n' + '\n'.join(found), file=sys.stderr)
        sys.stderr.flush()
        os._exit(3)


def hermetic(*programs) -> None:
    """Call first in every suite. Refuses programs that would not take their
    programs from the stand-in folder (require_stand_ins), makes every later
    subprocess use child_env and a process group of its own, and at exit ends
    those groups and fails the suite if the journal shows a polkit request
    since now."""
    if programs:
        require_stand_ins(*programs)
    _journal['since'] = time.time()
    _journal['journalctl'] = shutil.which('journalctl')
    subprocess.Popen.__init__ = _hermetic_init
    atexit.register(_finish)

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
import os, pathlib, sys
setting = pathlib.Path(__file__).with_name('npm-ignore-scripts')
version = pathlib.Path(__file__).with_name('npm-version')
rc = pathlib.Path(os.environ['HOME']) / '.npmrc'
args = sys.argv[1:]
if args == ['--version']:
    print(version.read_text() if version.exists() else '10.9.8')
elif args[:3] == ['config', 'get', 'ignore-scripts']:
    print(setting.read_text() if setting.exists() else 'false')
elif args == ['config', 'get', 'min-release-age']:
    lines = rc.read_text().splitlines() if rc.exists() else []
    print(next((l.split('=', 1)[1] for l in lines if l.startswith('min-release-age=')), 'null'))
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
    # The home-folder change runs chmod itself; give it the real one, through a
    # script of the test's own (a stand-in owned by root, as a link to it would
    # be, is refused).
    chmod = tools / 'chmod'
    chmod.write_text(f'#!/bin/sh\nexec {"/usr/bin/chmod" if Path("/usr/bin/chmod").exists() else "/bin/chmod"} "$@"\n')
    chmod.chmod(0o700)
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
