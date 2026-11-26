#!/usr/bin/env python3
"""The administrator's policy against a real bigmand started with
--policy-path, pointing at a file in a scratch folder (the test cannot write
/etc or own a file as root; --policy-path also accepts a file the account owns,
and every heartbeat then names that path and says the computer is not managed).

Checks: a locked change refused over the socket and through the CLI, an
unlocked change accepted, the user's own choice kept and given back when the
policy goes, an edit picked up without a restart, each error case (an owner or
mode others could use, a symlink, TOML that does not parse, a file that cannot
be read, unknown keys and a wrong type) shown in `bigman policy status` and in
the heartbeat, policy_changed and settings_changed records, and `bigman policy
check`.

Hermetic like export_integration.py: private HOME, state directory 0700, no
desktop notifications (notify-send is not on PATH), the journald sink at a
socket this test binds, sockets under $XDG_RUNTIME_DIR, children in their own
process group. Usage: policy_integration.py target/debug"""
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time

import hardening_fakes

bin_dir = Path(sys.argv[1]).resolve()
# Only a debug build runs stand-ins alone; every child gets child_env.
hardening_fakes.hermetic(bin_dir / 'bigman', bin_dir / 'bigmand')
runtime = Path(os.environ.get('XDG_RUNTIME_DIR', tempfile.gettempdir()))


def wait_for(what, check, timeout=30):
    deadline = time.monotonic() + timeout
    while True:
        result = check()
        if result:
            return result
        assert time.monotonic() < deadline, f'timed out waiting for {what}'
        time.sleep(0.2)


with tempfile.TemporaryDirectory(prefix='bigman-policy-', dir=runtime) as work:
    root = Path(work)
    os.chmod(root, 0o755)
    home = root / 'home'
    (home / 'Downloads').mkdir(parents=True)
    tools = root / 'tools'
    tools.mkdir()
    state = root / 'state'
    state.mkdir(mode=0o700)
    etc = root / 'etc'
    etc.mkdir(mode=0o755)
    policy = etc / 'policy.toml'
    sock = root / 'run' / 'bigmand.sock'
    journal_path = root / 'journal.sock'
    export_file = home / '.local' / 'state' / 'bigman' / 'export' / 'events.jsonl'
    env = hardening_fakes.child_env(tools, home, root / 'xdg-runtime', BIGMAN_SOCKET=sock, BIGMAN_JOURNAL_SOCKET=journal_path)

    journal = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
    journal.bind(str(journal_path))
    journal.setblocking(False)

    def fields(datagram):
        """journald's native format back into a dict (as export_integration.py)."""
        out = {}
        while datagram:
            cut = min(i for i in (datagram.find(b'='), datagram.find(b'\n')) if i >= 0)
            key = datagram[:cut].decode()
            if datagram[cut:cut + 1] == b'=':
                end = datagram.index(b'\n', cut)
                out[key] = datagram[cut + 1:end]
                datagram = datagram[end + 1:]
            else:
                size = int.from_bytes(datagram[cut + 1:cut + 9], 'little')
                out[key] = datagram[cut + 9:cut + 9 + size]
                datagram = datagram[cut + 10 + size:]
        return out

    def journal_records():
        out = []
        while True:
            try:
                data = journal.recv(1 << 20)
            except BlockingIOError:
                return out
            out.append(json.loads(fields(data)['MESSAGE'])['bigman'])

    daemon = None

    def start():
        global daemon
        daemon = subprocess.Popen([str(bin_dir / 'bigmand'), '--state', str(state), '--policy-path', str(policy)],
                                  env=env, stderr=subprocess.PIPE, start_new_session=True)
        wait_for('the daemon socket', lambda: sock.exists() or daemon.poll() is not None, 10)
        assert daemon.poll() is None, daemon.stderr.read().decode()

    def bigman(*args, check=True):
        result = subprocess.run([str(bin_dir / 'bigman'), '--state', str(state), *args], env=env,
                                capture_output=True, text=True, timeout=60)
        if check:
            assert result.returncode == 0, (args, result.returncode, result.stdout, result.stderr)
        return result

    counter = [0]

    def ask(request):
        counter[0] += 1
        with socket.socket(socket.AF_UNIX) as s:
            s.settimeout(60)
            s.connect(str(sock))
            s.sendall((json.dumps({'id': counter[0], 'request': request}) + '\n').encode())
            data = b''
            while not data.endswith(b'\n'):
                chunk = s.recv(65536)
                assert chunk, 'daemon closed the connection'
                data += chunk
        return json.loads(data)['response']

    def records(kind=None):
        if not export_file.exists():
            return []
        out = [json.loads(l)['bigman'] for l in export_file.read_text().splitlines()]
        return [r for r in out if kind is None or r['kind'] == kind]

    def status():
        return json.loads(bigman('--json', 'policy', 'status', check=False).stdout)

    def prefs():
        return ask({'type': 'preferences'})['value']

    def write_policy(text, mode=0o644):
        tmp = etc / '.policy.tmp'
        tmp.write_text(text)
        os.chmod(tmp, mode)
        tmp.replace(policy)

    def sha(text):
        return hashlib.sha256(text.encode()).hexdigest()

    def heartbeat():
        """A heartbeat as of now: turning the journal sink on sends one at once."""
        journal_records()
        bigman('export', 'set', '--journald', 'on', '--apply')
        beat = wait_for('a heartbeat on the journal', lambda: next((r for r in journal_records() if r['kind'] == 'heartbeat'), None))
        bigman('export', 'set', '--journald', 'off', '--apply')
        return beat

    def policy_changes():
        return records('policy_changed')

    def policy_entries():
        """Activity entries about what a policy changed in what is sent, oldest first."""
        got = ask({'type': 'events', 'since': 0, 'until': None, 'sources': ['policy'], 'limit': 50})
        assert got['type'] == 'events', got
        return list(reversed(got['value']))

    try:
        start()
        # No file: nothing locked, and the tried path is named but not managed.
        st = status()
        assert st['in_force'] is False and st['managed'] is False and st['admin'] is False and st['error'] is None, st
        assert 'started with --policy-path' in bigman('policy', 'status').stdout
        bigman('export', 'set', '--file', 'default', '--apply')
        beat = heartbeat()
        assert beat['managed'] is False and beat['policy_path'] == str(policy) and 'policy_error' not in beat, beat

        # The user's own choice before any policy.
        ask({'type': 'set_preferences', 'preferences': dict(prefs(), watch_downloads=False)})

        # A policy appears and is in force within a few seconds, no restart.
        first = '[checks]\nwatch_downloads = true\n\n[notifications]\nfindings = true\n\n[export]\nevidence = "none"\n\n[contact]\nname = "IT Security"\nurl = "https://intranet.example/security"\n'
        write_policy(first)
        st = wait_for('the policy in force', lambda: (s := status())['in_force'] and s)
        assert st['sha256'] == sha(first) and st['managed'] is False, st
        assert st['locks'] == {'checks.watch_downloads': True, 'notifications.findings': True, 'export.evidence': 'none'}, st
        assert st['contact'] == {'name': 'IT Security', 'email': None, 'url': 'https://intranet.example/security'}, st
        assert prefs()['watch_downloads'] is True
        appeared = wait_for('the policy_changed record', lambda: policy_changes())[-1]
        assert 'from' not in appeared and appeared['to'] == sha(first) and appeared['policy_path'] == str(policy), appeared
        assert appeared['locked'] == ['checks.watch_downloads', 'export.evidence', 'notifications.findings'], appeared
        by_policy = {r['setting']: r for r in records('settings_changed') if r.get('by') == 'policy'}
        assert set(by_policy) == {'checks.watch_downloads', 'export.evidence'}, by_policy
        assert by_policy['export.evidence']['lowered'] is True and by_policy['checks.watch_downloads']['lowered'] is False
        # Export status says which settings are the policy's and not yours.
        shown = bigman('export', 'status', check=False).stdout
        assert f'The settings file {policy} (bigmand was started with --policy-path) fixes these export settings' in shown, shown
        assert 'export.evidence = "none"' in shown and 'Who to ask: IT Security' in shown, shown
        fixed = ask({'type': 'export'})['value']['fixed_by']
        assert fixed['settings'] == {'export.evidence': 'none'} and fixed['managed'] is False and fixed['path'] == str(policy), fixed
        assert policy_entries() == [], 'a policy that sends less is not announced in Activity'

        # A locked change is refused over the socket, with the rest of its request.
        refused = ask({'type': 'set_preferences', 'preferences': dict(prefs(), watch_downloads=False, check_updates=False)})
        assert refused['type'] == 'error', refused
        assert refused['value']['message'].startswith('“Check new downloads” is set by your organization and cannot be changed here'), refused
        assert prefs()['check_updates'] is True, 'nothing in a refused request applies'
        # An unlocked change applies; the locked value is kept as the policy says.
        done = ask({'type': 'set_preferences', 'preferences': dict(prefs(), check_updates=False)})
        assert done['type'] == 'preferences' and done['value']['check_updates'] is False and done['value']['watch_downloads'] is True, done
        notes = ask({'type': 'notifications'})['value']
        assert ask({'type': 'set_notifications', 'settings': dict(notes, findings=False)})['type'] == 'error'
        assert ask({'type': 'set_notifications', 'settings': dict(notes, denials=True)})['type'] == 'notifications'
        # And through the CLI, previews included.
        cli = bigman('export', 'set', '--evidence', 'full', check=False)
        assert cli.returncode != 0 and 'is set by your organization' in cli.stderr, (cli.stdout, cli.stderr)
        bigman('export', 'set', '--min-severity', 'review', '--apply')
        beat = heartbeat()
        assert beat['managed'] is False and 'policy_sha256' not in beat and beat['policy_path'] == str(policy), beat
        assert beat['checks']['watch_downloads'] is True and beat['export']['evidence'] == 'none', beat

        # An edit is picked up without a restart.
        second = first.replace('watch_downloads = true', 'watch_downloads = true\ncheck_updates = true')
        write_policy(second)
        changed = wait_for('the edit', lambda: next((r for r in policy_changes() if r.get('to') == sha(second)), None))
        assert changed['from'] == sha(first) and 'checks.check_updates' in changed['locked'], changed
        assert prefs()['check_updates'] is True

        # Each error case: nothing locked, shown in status, in the heartbeat and as a record.
        real = root / 'real.toml'
        cases = [
            ('untrusted', lambda: write_policy(second, 0o664)),
            ('invalid', lambda: write_policy('[checks\nwatch_downloads = true\n')),
            ('symlink', lambda: (real.write_text(second), os.chmod(real, 0o644), policy.unlink(), policy.symlink_to(real))),
        ]
        if os.geteuid() != 0:
            cases.append(('unreadable', lambda: (policy.unlink(), write_policy(second, 0o000))))
        for code, make in cases:
            make()
            st = wait_for(f'the {code} policy', lambda: (s := status())['error'] == code and s)
            assert st['in_force'] is False and st['locks'] == {} and st['detail'], st
            text = bigman('policy', 'status', check=False)
            assert text.returncode == 1 and 'is there but not used' in text.stdout, text.stdout
            assert prefs()['watch_downloads'] is False, f'{code}: your own choice applies'
            record = wait_for(f'the {code} record', lambda: next((r for r in policy_changes() if r.get('policy_error') == code), None))
            assert 'to' not in record and record['managed'] is False, record
            beat = heartbeat()
            assert beat['policy_error'] == code and beat['managed'] is False, beat
        if policy.is_symlink() or policy.exists():
            policy.unlink()

        # Unknown keys and a wrong type: the rest applies; the heartbeat lists them.
        partial = '[checks]\nwatch_downloads = true\nwatch_everything = true\ncheck_updates = "yes"\n[telemetry]\nsend = true\n'
        write_policy(partial)
        st = wait_for('the partial policy', lambda: (s := status())['in_force'] and s)
        assert st['unknown'] == ['checks.watch_everything', 'telemetry'] and st['invalid'][0]['key'] == 'checks.check_updates', st
        assert prefs()['watch_downloads'] is True and prefs()['check_updates'] is False
        beat = heartbeat()
        assert beat['policy_unknown'] == ['checks.watch_everything', 'telemetry'] and beat['policy_invalid'] == ['checks.check_updates'], beat

        # The policy goes: your own choices come back, and that is a record.
        policy.unlink()
        wait_for('no policy', lambda: (s := status())['in_force'] is False and s['error'] is None)
        assert prefs()['watch_downloads'] is False and prefs()['check_updates'] is False
        assert ask({'type': 'export'})['value']['settings']['evidence'] == 'full'
        gone = wait_for('the removal record', lambda: next((r for r in policy_changes() if r.get('from') == sha(partial) and 'to' not in r), None))
        assert gone['lowered'] is True and gone['locked'] == [], gone
        restored = [r for r in records('settings_changed') if r.get('by') == 'policy' and r['setting'] == 'checks.watch_downloads']
        assert restored[-1]['to'] is False and restored[-1]['lowered'] is True, restored
        # Evidence is sent again, because the policy that left it out is gone:
        # that is an Activity entry, and export status names no policy.
        back = wait_for('the entry for your own settings applying again', policy_entries)
        assert len(back) == 1 and 'no longer fixes what is sent, so your own export settings apply again' in back[0]['summary'], back
        assert 'with its evidence' in back[0]['summary'] and back[0]['severity'] == 'info', back
        assert 'fixes these export settings' not in bigman('export', 'status', check=False).stdout
        assert 'fixed_by' not in ask({'type': 'export'})['value']

        # A policy turns a sink on. Nobody previewed it, so Activity says what
        # is now sent and where, once, and export status names the file.
        journal_records()
        sink_on = '[export]\njournald = true\n[contact]\nname = "IT Security"\n'
        write_policy(sink_on)
        wait_for('the sink the policy turned on', lambda: ask({'type': 'export'})['value']['settings']['journald'])
        told = wait_for('the entry for the sink', lambda: len(e := policy_entries()) == 2 and e)[-1]
        assert told['summary'].startswith(f'The settings file {policy} changed what is sent: Bigman now writes each Activity entry rated Review or High with its evidence'), told
        assert told['summary'].endswith(f'to the system journal and {export_file}'), told
        for said in ('Before: Bigman wrote each Activity entry rated Review or High with its evidence', 'export.journald = true', 'Who to ask: IT Security',
                     'hostname', 'account name', 'closed or reopened', 'sends nothing over the network'):
            assert said in told['evidence'], (said, told['evidence'])
        shown = bigman('export', 'status', check=False).stdout
        assert 'Export is on.' in shown and 'export.journald = true' in shown and 'fixes these export settings' in shown, shown
        wait_for('a record on the journal the policy turned on', lambda: journal_records())
        time.sleep(2.5)
        assert len(policy_entries()) == 2, 'the same policy read again is not announced again'
        policy.unlink()
        wait_for('the sink off again', lambda: not ask({'type': 'export'})['value']['settings']['journald'])
        assert len(policy_entries()) == 2, 'sending less is not announced'

        # A policy written while bigmand is stopped is recorded when it starts.
        bigman('daemon', 'stop')
        assert daemon.wait(timeout=30) == 0
        write_policy(first)
        start()
        wait_for('the record at start', lambda: next((r for r in policy_changes() if r.get('to') == sha(first) and 'from' not in r and r['at'] >= gone['at']), None))
        started = wait_for('the started record', lambda: records('started') and records('started')[-1])
        assert started['managed'] is False and started['policy_path'] == str(policy), started

        # policy check: the same reading, with the ownership test unless skipped.
        good = root / 'good.toml'
        good.write_text(first)
        checked = bigman('policy', 'check', str(good), '--skip-ownership')
        assert 'It locks 3 settings' in checked.stdout and 'bigmand would put this policy in force.' in checked.stdout, checked.stdout
        as_json = json.loads(bigman('--json', 'policy', 'check', str(good), '--skip-ownership').stdout)
        assert as_json['would_apply'] is True and as_json['sha256'] == sha(first) and as_json['ownership_checked'] is False, as_json
        owned = bigman('policy', 'check', str(good), check=False)
        assert owned.returncode == 2 and 'not owned by root' in owned.stdout, owned.stdout
        bad = root / 'bad.toml'
        bad.write_text(partial)
        warned = bigman('policy', 'check', str(bad), '--skip-ownership', check=False)
        assert warned.returncode == 2 and 'ignore 3 keys' in warned.stdout and 'watch_everything' in warned.stdout, warned.stdout
        broken = root / 'broken.toml'
        broken.write_text('[checks\n')
        failed = bigman('--json', 'policy', 'check', str(broken), '--skip-ownership', check=False)
        assert failed.returncode == 2 and json.loads(failed.stdout)['error'] == 'invalid', failed.stdout

        # One owner of the signature schedule: the packaged timer's run (bigman
        # update --scheduled) follows checks.update_signatures, even when a
        # policy locks it, and never downloads twice in a day. freshclam is a
        # stand-in that records its runs and writes a database file.
        calls = root / 'freshclam.calls'
        freshclam = tools / 'freshclam'
        freshclam.write_text(f"""#!{sys.executable}
import pathlib, sys
open({str(calls)!r}, 'a').write(' '.join(sys.argv[1:]) + '\\n')
d = pathlib.Path(sys.argv[sys.argv.index('--datadir') + 1])
(d / 'daily.cvd').write_bytes(b'stand-in')
""")
        freshclam.chmod(0o700)
        runs = lambda: len(calls.read_text().splitlines()) if calls.exists() else 0
        write_policy('[checks]\nupdate_signatures = false\n')
        wait_for('the lock on signature updates', lambda: prefs()['update_signatures'] is False)
        off = bigman('update', '--scheduled')
        assert 'Signature updates are off' in off.stdout and runs() == 0, (off.stdout, runs())
        policy.unlink()
        wait_for('the lock to go', lambda: prefs()['update_signatures'] is True)
        bigman('update', '--scheduled', check=False)
        assert runs() == 1, runs()
        again = bigman('update', '--scheduled')
        assert 'less than a day ago' in again.stdout and runs() == 1, (again.stdout, runs())
        # Turned off by the user, with bigmand stopped: the stored choice still decides.
        ask({'type': 'set_preferences', 'preferences': dict(prefs(), update_signatures=False)})
        os.killpg(daemon.pid, signal.SIGTERM)
        assert daemon.wait(timeout=30) == 0
        (state / 'signatures.updated').unlink()
        (state / 'signatures' / 'daily.cvd').unlink()
        stopped_off = bigman('update', '--scheduled')
        assert 'Signature updates are off' in stopped_off.stdout and runs() == 1, (stopped_off.stdout, runs())
        start()

        os.killpg(daemon.pid, signal.SIGTERM)
        assert daemon.wait(timeout=30) == 0
        print('PASS: signature updates have one schedule: the timer run follows the preference and the policy lock and downloads at most once a day; tried policy never managed and named, locked changes refused whole (socket and CLI), unlocked applied, edit picked up live, untrusted/invalid/symlink/unreadable shown in status, record and heartbeat, unknown and invalid keys listed, removal restores your choice, a policy that turns a sink on or sends more entered in Activity once and named by export status, change while stopped recorded at start, policy check')
    finally:
        if daemon is not None and daemon.poll() is None:
            os.killpg(daemon.pid, signal.SIGTERM)
            try:
                daemon.wait(timeout=10)
            except subprocess.TimeoutExpired:
                os.killpg(daemon.pid, signal.SIGKILL)
                daemon.wait(timeout=10)
        journal.close()
