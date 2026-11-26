#!/usr/bin/env python3
"""bigman-admin as real root, in containers: every operation, its undo, its
refusals, and the polkit dialog's action and message, on Fedora, Debian and
Arch Linux, each booted with systemd as PID 1.

    python3 tests/admin_containers.py target/debug [fedora] [debian] [arch]

Needs rootless Podman. Run it on the host as yourself and not under
`setpriv --no-new-privs`: Podman needs its setuid helpers, and everything
privileged happens inside the containers. Nothing is published and nothing
outside the containers changes. It builds the images bigman-admintest-<distro>
when they are missing, starts containers named bigman-admintest-<distro>-run,
and removes the containers (not the images) when it finishes.

The binaries in TARGET_DIR (bigman-admin, bigman, bigman-canary-helper) are
copied in, owned by root, to the packaged paths, with the polkit policy from
packaging/linux. They must run on the container's glibc: a program needs the
newest glibc symbol version it links (`objdump -T PROGRAM | grep GLIBC_`;
built on Fedora 44 that was GLIBC_2.39, which Debian trixie's 2.41 has), and
when the container's is older the run stops at "container start" saying so.
Then build them in an older distribution, as the release does in Ubuntu 22.04
(glibc 2.35), and pass that target folder:

    podman run --rm -v "$PWD:/src" -w /src -e CARGO_TARGET_DIR=/src/target/u2204 \\
      IMAGE_WITH_RUST_AND_BUILD_DEPS cargo build --locked -p bigman-cli -p bigman-admin -p bigman-canary-helper
    python3 tests/admin_containers.py target/u2204/debug debian

For each operation it checks the system before and after, that the real run
(as root, with PKEXEC_UID as pkexec sets it) performed exactly the steps the
explanation (run as an ordinary user, as the daemon runs it) reported, and
that the undo, built from what the run reported it replaced, puts it back.
"""
import json
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ADMIN = '/usr/libexec/bigman/bigman-admin'
POLICY = 'packaging/linux/org.bigman.admin.policy'

IMAGES = {
    'fedora': '''FROM docker.io/library/fedora:44
RUN dnf -y install systemd polkit firewalld openssh-server cups-browsed rpcbind systemd-resolved procps-ng shadow-utils passwd expect python3 rpm && dnf clean all
RUN groupadd -f docker && useradd -m -u 1000 alice && usermod -aG docker alice \\
 && echo 'root:rootpw' | chpasswd && echo 'alice:alicepw' | chpasswd
CMD ["/sbin/init"]
''',
    'debian': '''FROM docker.io/library/debian:trixie
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \\
    systemd systemd-sysv systemd-resolved dbus polkitd pkexec firewalld ufw openssh-server cups-browsed rpcbind \\
    procps passwd expect python3 iptables nftables
RUN groupadd -f docker && useradd -m -u 1000 alice && usermod -aG docker alice \\
 && echo 'root:rootpw' | chpasswd && echo 'alice:alicepw' | chpasswd
CMD ["/sbin/init"]
''',
    'arch': '''FROM docker.io/library/archlinux:latest
# cups: cups-browsed.service Requires= cups.service, and Arch's cups-browsed
# depends only on libcups, so without it the service cannot start.
RUN pacman -Syu --noconfirm --needed polkit firewalld ufw openssh cups cups-browsed rpcbind procps-ng expect python iptables-nft nftables \\
 && pacman -Scc --noconfirm
RUN groupadd -f docker && useradd -m -u 1000 alice && usermod -aG docker alice \\
 && echo 'root:rootpw' | chpasswd && echo 'alice:alicepw' | chpasswd
CMD ["/usr/lib/systemd/systemd"]
''',
}

# Types the password whenever a polkit text agent asks, at most three times,
# and exits with the command's status (killing it if nothing happens for two minutes).
AUTH_EXP = r'''set timeout 120
set password [lindex $argv 0]
set cmd [lrange $argv 1 end]
set tries 0
eval spawn -noecho $cmd
expect {
  -re "Password: ?$" {
    incr tries
    if {$tries > 3} { send "\003"; exp_continue }
    # polkit's text agent flushes the terminal (TCSAFLUSH) when it turns echo
    # off, so a password typed at once is lost and the agent waits for ever.
    sleep 1
    send "$password\r"; exp_continue
  }
  timeout { exec kill -9 [exp_pid] }
  eof
}
catch wait result
exit [lindex $result 3]
'''

# agent.sh [--child] COMMAND...: COMMAND as this user with polkit's text agent,
# pkttyagent, registered for the process polkit asks about, as a desktop's
# graphical agent runs as the user for the session. polkit finds an agent for
# a process outside a login session (every podman exec here) only when one is
# registered for that very process. pkexec's own fallback agent is not used:
# it runs as root, and polkit 128's socket-activated helper (Arch) refuses it
# ("No session for cookie") even with the right password; and systemctl's own
# agent finds no session on Arch, where su -l opens none.
#   --child: COMMAND is pkexec, which asks about its parent, this shell.
#   otherwise: COMMAND runs in this process (exec): systemctl, which polkit
#   asks about itself, or bigman, which runs pkexec as its child.
AGENT_SH = r'''#!/bin/sh
me=$$
child=false
[ "$1" = --child ] && { child=true; shift; }
fifo=/tmp/agent-ready.$me
mkfifo -m 0600 "$fifo"
pkttyagent --process "$me" --notify-fd 3 3> "$fifo" &
agent=$!
cat "$fifo" > /dev/null
rm -f "$fifo"
if $child; then
  "$@"
  code=$?
  kill "$agent"
  exit "$code"
fi
# Ends the agent once COMMAND has ended (a zombie has ended).
(while s=$(ps -o stat= -p "$me") && [ "${s#Z}" = "$s" ]; do sleep 0.2; done; kill "$agent") < /dev/null > /dev/null 2>&1 &
exec "$@"
'''


class Box:
    def __init__(self, distro: str):
        self.distro = distro
        self.image = f'localhost/bigman-admintest-{distro}'
        self.name = f'bigman-admintest-{distro}-run'
        self.results: list[tuple[str, str, str]] = []

    # --- plumbing -------------------------------------------------------
    def podman(self, *args, check=True, input=None):
        p = subprocess.run(['podman', *args], capture_output=True, text=True, input=input, timeout=900)
        if check and p.returncode != 0:
            raise RuntimeError(f'podman {" ".join(args[:3])}: {p.stderr.strip()}')
        return p

    def sh(self, cmd: str, user='root', check=False, env=None):
        args = ['exec']
        for k, v in (env or {}).items():
            args += ['-e', f'{k}={v}']
        return self.podman(*args, '--user', user, self.name, 'sh', '-c', cmd, check=check)

    def out(self, cmd: str, user='root') -> str:
        return self.sh(cmd, user=user).stdout.strip()

    def admin(self, *argv, user='root', uid=1000):
        env = {'PKEXEC_UID': str(uid)} if user == 'root' and uid is not None else {}
        args = ['exec']
        for k, v in env.items():
            args += ['-e', f'{k}={v}']
        p = self.podman(*args, '--user', user, self.name, ADMIN, *argv, check=False)
        try:
            report = json.loads(p.stdout)
        except json.JSONDecodeError:
            report = {'outcome': 'no-report', 'error': p.stdout + p.stderr}
        report['_code'] = p.returncode
        return report

    def record(self, case: str, ok, detail=''):
        """ok: True PASS, False FAIL, None NOTE (ran, with a limit of the
        container), 'skip' SKIP (not run here, and why)."""
        status = {True: 'PASS', False: 'FAIL', None: 'NOTE', 'skip': 'SKIP'}[ok]
        self.results.append((case, status, str(detail)[:600]))
        print(f'[{self.distro}] {status} {case}' + (f': {detail}'[:400] if detail and ok is not True else ''), flush=True)

    # --- setup ----------------------------------------------------------
    def start(self, target: Path):
        if self.podman('image', 'exists', self.image, check=False).returncode != 0:
            ctx = ROOT / 'target' / f'bigman-admintest-{self.distro}'
            ctx.mkdir(parents=True, exist_ok=True)
            (ctx / 'Containerfile').write_text(IMAGES[self.distro])
            self.podman('build', '-q', '-t', self.image, str(ctx))
        self.podman('rm', '-f', self.name, check=False)
        # CAP_SYS_ADMIN within the container's user namespace, and the
        # distributions' own services without their mount-namespace sandboxing
        # (one drop-in for every service): rootless Podman cannot set those up,
        # and polkitd, systemd-resolved, firewalld and rpcbind fail to start
        # otherwise. Nothing of Bigman's is relaxed.
        # NET_ADMIN and NET_RAW, also only in the container's own namespaces,
        # for firewalld, ufw and systemd-resolved.
        # Without the host's SELinux label on the container (as
        # scripts/test-root-paths.sh runs), as on a computer: with it, Debian's
        # systemd 257 cannot set up a unit's credentials, so journald and
        # systemd-resolved (ImportCredential=) exit 243/CREDENTIALS.
        self.podman('run', '-d', '--name', self.name, '--hostname', self.name, '--systemd=always',
                    '--cap-add', 'SYS_ADMIN,NET_ADMIN,NET_RAW', '--security-opt', 'label=disable', self.image)
        for _ in range(120):
            state = self.sh('systemctl is-system-running --wait 2>/dev/null').stdout.strip()
            if state in ('running', 'degraded'):
                break
            time.sleep(1)
        relax = '[Service]\\n' + ''.join(f'{k}=no\\n' for k in ['PrivateDevices', 'PrivateNetwork', 'PrivateTmp', 'ProtectControlGroups', 'ProtectHome', 'ProtectKernelModules', 'ProtectKernelLogs', 'ProtectKernelTunables', 'ProtectSystem', 'ProtectClock', 'ProtectHostname'])
        # systemd-logind too: Arch's (systemd 262) fails at boot under its
        # sandboxing, and polkit reads sessions from it.
        self.sh(f'mkdir -p /etc/systemd/system/service.d && printf "{relax}" > /etc/systemd/system/service.d/bigman-admintest.conf; systemctl daemon-reload; systemctl reset-failed; systemctl restart polkit'
                ' && if systemctl cat systemd-logind.service > /dev/null 2>&1; then systemctl restart systemd-logind; fi', check=True)
        for src, dest, mode in [
            (target / 'bigman-admin', ADMIN, '0755'),
            (target / 'bigman', '/usr/bin/bigman', '0755'),
            (target / 'bigman-canary-helper', '/usr/bin/bigman-canary-helper', '0755'),
            (ROOT / POLICY, '/usr/share/polkit-1/actions/org.bigman.admin.policy', '0644'),
            (ROOT / 'packaging/linux/bigman-canary-helper.service', '/usr/lib/systemd/system/bigman-canary-helper.service', '0644'),
        ]:
            self.podman('cp', str(src), f'{self.name}:/tmp/incoming')
            self.sh(f'install -D -m {mode} -o root -g root /tmp/incoming {dest} && rm -f /tmp/incoming', check=True)
        self.podman('exec', '-i', self.name, 'sh', '-c', 'cat > /tmp/auth.exp && chmod 0644 /tmp/auth.exp', input=AUTH_EXP)
        self.podman('exec', '-i', self.name, 'sh', '-c', 'cat > /tmp/agent.sh && chmod 0755 /tmp/agent.sh', input=AGENT_SH)
        self.sh('systemctl daemon-reload', check=True)
        # ldd, not the program: bigman-canary-helper takes no arguments and serves.
        for prog in [ADMIN, '/usr/bin/bigman', '/usr/bin/bigman-canary-helper']:
            p = self.sh(f'ldd {prog} 2>&1')
            if 'not found' in p.stdout:
                raise RuntimeError(f'{prog} cannot start in this container (a newer glibc than it has, or a missing library); '
                                   f'build it in an older distribution (see the top of this file): {p.stdout.strip()[:240]}')

    def stop(self):
        self.podman('rm', '-f', '-t', '5', self.name, check=False)

    # --- one operation and its undo -------------------------------------
    def explained_run(self, argv: list[str], case: str):
        """Explains as alice, runs as root with the digest, and checks the
        run performed exactly the explained steps."""
        e = self.admin('--explain', *argv, user='alice', uid=None)
        if e['outcome'] != 'explained':
            self.record(f'{case}: explained', False, e.get('error'))
            return None
        r = self.admin(*argv, f'--expect={e["digest"]}')
        same = r.get('steps') == e['steps']
        self.record(f'{case}: ran exactly the explained steps', r['outcome'] == 'done' and same and r['ran'] == len(e['steps']),
                    '' if r['outcome'] == 'done' and same else json.dumps({k: r.get(k) for k in ('outcome', 'ran', 'error')}))
        return r

    def unit_state(self, unit: str) -> tuple[str, str]:
        return (self.out(f'systemctl is-enabled {unit} 2>/dev/null || true'), self.out(f'systemctl is-active {unit} 2>/dev/null || true'))

    def undo_service(self, key: str, before: dict) -> list[str]:
        argv = [f'service-on.{key}']
        for u in before.get('enabled', []):
            argv += ['--enable', u]
        for u in before.get('started', []):
            argv += ['--start', u]
        return argv

    # --- the cases ------------------------------------------------------
    def refusals(self):
        r = self.admin('no-such-operation')
        self.record('unknown operation refused', r['outcome'] == 'refused' and r['_code'] == 1, r.get('error'))
        # A period after a real name matches no action's argv1, so pkexec would
        # run it under its generic action: it must not be the operation.
        r = self.admin('llmnr-off.')
        self.record('a real name with a trailing period refused', r['outcome'] == 'refused' and r['_code'] == 1 and not r.get('steps'), r.get('error'))
        r = self.admin('service-on.sshd', '--enable', 'evil.service')
        self.record('a unit outside the service table refused', r['outcome'] == 'refused' and 'not one of' in r.get('error', ''), r.get('error'))
        r = self.admin('zone-close', 'public', '/etc/shadow')
        self.record('a path as a value refused', r['outcome'] == 'refused', r.get('error'))
        r = self.admin('service-off.sshd', user='alice', uid=None)
        self.record('a real run as an ordinary user refused', r['outcome'] == 'refused' and 'as root' in r.get('error', ''), r.get('error'))
        r = self.admin('docker-leave', uid=None)
        self.record('root without PKEXEC_UID refused for an account change', r['outcome'] == 'refused' and 'PKEXEC_UID' in r.get('error', ''), r.get('error'))
        r = self.admin('docker-leave', uid=0)
        self.record('PKEXEC_UID=0 refused for an account change', r['outcome'] == 'refused', r.get('error'))
        # As root, stand-ins are never used (even by this debug build), and
        # nothing from the environment but PKEXEC_UID is read.
        env_leak = self.out(f'env PKEXEC_UID=1000 PATH=/tmp:$PATH BIGMAN_TEST_STAND_INS=/tmp {ADMIN} --explain journal-join; echo rc=$?')
        self.record('as root, stand-ins and PATH are ignored', 'rc=0' in env_leak and '"/tmp/' not in env_leak and '"/usr/' in env_leak and '/usermod"' in env_leak, env_leak[-300:])

    def services(self):
        for key, unit, enable in [('sshd', None, None), ('cups-browsed', 'cups-browsed.service', 'cups-browsed.service'), ('rpcbind', 'rpcbind.service', 'rpcbind.service rpcbind.socket')]:
            if key == 'sshd':
                unit = 'ssh.service' if self.distro == 'debian' else 'sshd.service'
                enable = unit
            self.sh(f'systemctl enable --now {enable}')
            start = self.unit_state(unit)
            if start[1] != 'active':
                self.record(f'service-off.{key}: set up', None, f'{unit} would not start in this container: {start}')
            stale = self.admin(f'service-off.{key}', '--expect=0000000000000000')
            self.record(f'service-off.{key}: a stale digest changes nothing', stale['outcome'] == 'refused' and self.unit_state(unit) == start, stale.get('error'))
            r = self.explained_run([f'service-off.{key}'], f'service-off.{key}')
            if not r:
                continue
            off = self.unit_state(unit)
            self.record(f'service-off.{key}: {unit} disabled and stopped', off[0] in ('disabled', 'alias', 'masked', '') and off[1] != 'active' or off == ('disabled', 'inactive'), f'{start} -> {off}; before={r.get("before")}')
            again = self.admin(f'service-off.{key}')
            self.record(f'service-off.{key}: a second run has nothing to change', again['outcome'] == 'refused' and 'already off' in again.get('error', ''), again.get('error'))
            u = self.explained_run(self.undo_service(key, r.get('before') or {}), f'service-on.{key} (undo)')
            if u:
                self.record(f'service-on.{key}: {unit} back as it was', self.unit_state(unit) == start, f'{start} -> {self.unit_state(unit)}')

    def firewall(self):
        self.sh('systemctl disable --now firewalld')
        r = self.explained_run(['firewall-on.firewalld'], 'firewall-on.firewalld')
        if r:
            self.record('firewall-on.firewalld: running and enabled', self.unit_state('firewalld.service') == ('enabled', 'active'), self.unit_state('firewalld.service'))
        if self.unit_state('firewalld.service')[1] == 'active':
            zone = self.out('firewall-cmd --get-default-zone')
            self.sh(f'firewall-cmd --permanent --zone={zone} --remove-port=1025-65535/tcp; firewall-cmd --reload')
            r = self.admin('zone-close', zone, '1025-65535/tcp')
            self.record('zone-close: a range the zone does not open is refused as root', r['outcome'] == 'refused' and 'does not open' in r.get('error', ''), r.get('error'))
            self.sh(f'firewall-cmd --permanent --zone={zone} --add-port=1025-65535/tcp --add-port=1025-65535/udp && firewall-cmd --reload')
            r = self.explained_run(['zone-close', zone, '1025-65535/tcp', '1025-65535/udp'], 'zone-close')
            ports = lambda: self.out(f'firewall-cmd --permanent --zone={zone} --list-ports') + ' | ' + self.out(f'firewall-cmd --zone={zone} --list-ports')
            if r:
                self.record('zone-close: ranges gone from the permanent and running zone', '1025-65535' not in ports(), ports())
                u = self.explained_run(['zone-reopen', zone, *r['before']['ports']], 'zone-reopen (undo)')
                if u:
                    p = ports()
                    self.record('zone-reopen: ranges back', p.count('1025-65535/tcp') == 2 and p.count('1025-65535/udp') == 2, p)
            self.sh(f'firewall-cmd --permanent --zone={zone} --remove-port=1025-65535/tcp --remove-port=1025-65535/udp; firewall-cmd --reload')
            r = self.explained_run(['firewall-off.firewalld'], 'firewall-off.firewalld (undo)')
            if r:
                self.record('firewall-off.firewalld: stopped and disabled', self.unit_state('firewalld.service')[1] != 'active', self.unit_state('firewalld.service'))
        if self.out('command -v ufw'):
            r = self.explained_run(['firewall-on.ufw'], 'firewall-on.ufw')
            if r:
                self.record('firewall-on.ufw: ufw active', 'Status: active' in self.out('ufw status'), self.out('ufw status'))
                u = self.explained_run(['firewall-off.ufw'], 'firewall-off.ufw (undo)')
                if u:
                    self.record('firewall-off.ufw: ufw inactive', 'inactive' in self.out('ufw status'), self.out('ufw status'))

    def sysctls(self):
        for short, key, file in [('ptrace-scope', 'kernel.yama.ptrace_scope', '/etc/sysctl.d/90-bigman-ptrace-scope.conf'),
                                 ('kptr-restrict', 'kernel.kptr_restrict', '/etc/sysctl.d/90-bigman-kptr-restrict.conf'),
                                 ('dmesg-restrict', 'kernel.dmesg_restrict', '/etc/sysctl.d/90-bigman-dmesg-restrict.conf')]:
            e = self.admin('--explain', f'sysctl-set.{short}', user='alice', uid=None)
            now = self.out(f'cat /proc/sys/{key.replace(".", "/")}')
            if e['outcome'] == 'refused' and now != '0' and 'not 0' in e.get('error', ''):
                # Containers share the host kernel's settings, and Bigman sets
                # one to 1 only from 0. What can be checked: root is refused too
                # and writes nothing.
                r = self.admin(f'sysctl-set.{short}')
                self.record(f'sysctl-set.{short}: with {key} at {now}, refused as root and nothing written',
                            r['outcome'] == 'refused' and 'not 0' in r.get('error', '') and self.out(f'test -e {file} && echo present || echo gone') == 'gone',
                            r.get('error'))
                self.record(f'sysctl-set.{short} and sysctl-reset.{short}: not exercised', 'skip',
                            f'this host\'s kernel has {key} = {now}, not 0, so there is nothing for Bigman to set')
                continue
            if e['outcome'] != 'explained':
                self.record(f'sysctl-set.{short}: explained', False, e.get('error'))
                continue
            r = self.admin(f'sysctl-set.{short}', f'--expect={e["digest"]}')
            content = self.out(f'cat {file}; stat -c "%U %a" {file}')
            if r['outcome'] == 'done':
                self.record(f'sysctl-set.{short}: file written and value set', f'{key} = 1' in content and 'root 644' in content and self.out(f'sysctl -n {key}') == '1', content)
            else:
                # The kernel's settings are not the container's to change.
                self.record(f'sysctl-set.{short}: file written root:root 0644, then the kernel refused sysctl -w in the container',
                            None if (f'{key} = 1' in content and 'root 644' in content and r['outcome'] == 'failed') else False,
                            f'{r["outcome"]} after {r["ran"]} of {len(r["steps"])} steps: {r.get("error", "")[:160]}')
            u = self.admin(f'sysctl-reset.{short}')
            gone = self.out(f'test -e {file} && echo present || echo gone')
            self.record(f'sysctl-reset.{short}: Bigman\'s file removed', gone == 'gone' and u['ran'] >= 1, f'{u["outcome"]} ran {u["ran"]}: {u.get("error", "")[:120]}')

    def llmnr(self):
        self.sh('systemctl enable --now systemd-resolved')
        dropin = '/etc/systemd/resolved.conf.d/90-bigman-llmnr.conf'
        r = self.explained_run(['llmnr-off'], 'llmnr-off')
        if r:
            self.record('llmnr-off: drop-in written, resolved restarted', 'LLMNR=no' in self.out(f'cat {dropin}') and self.unit_state('systemd-resolved.service')[1] == 'active', self.out(f'cat {dropin}'))
            self.record('llmnr-off: resolvectl reports LLMNR off', None if 'LLMNR' not in self.out('resolvectl status') else '-LLMNR' in self.out('resolvectl status'), self.out('resolvectl status | head -5'))
            u = self.explained_run(['llmnr-on'], 'llmnr-on (undo)')
            if u:
                self.record('llmnr-on: drop-in removed', self.out(f'test -e {dropin} && echo present || echo gone') == 'gone')

    def groups(self):
        for leave, join, group in [('docker-leave', 'docker-join', 'docker'), ('journal-leave', 'journal-join', 'systemd-journal')]:
            first, second = (leave, join) if group == 'docker' else (join, leave)
            member = lambda: group in self.out('id -nG alice').split()
            was = member()
            r = self.explained_run([first], first)
            if r:
                self.record(f'{first}: alice {"left" if first == leave else "joined"} {group}', member() != was, self.out('id -nG alice'))
                u = self.explained_run([second], f'{second} (undo)')
                if u:
                    self.record(f'{second}: alice back as she was', member() == was, self.out('id -nG alice'))

    def tool(self):
        r = self.explained_run(['tool-install.lynis'], 'tool-install.lynis')
        if r:
            self.record('tool-install.lynis: lynis installed', bool(self.out('command -v lynis')), r['steps'])

    def hook(self):
        r = self.explained_run(['hook-install'], 'hook-install')
        paths = {'fedora': '/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions', 'debian': '/etc/apt/apt.conf.d/80bigman-preview', 'arch': '/etc/pacman.d/hooks/bigman-preview.hook'}
        path = paths[self.distro]
        if r:
            text = self.out(f'cat {path}; stat -c "%U %a" {path}')
            # dnf5's actions format writes a space inside one argument as
            # backslash-space (libdnf5-actions(8)), so there the words of
            # `/usr/bin/sh -c '...'` are joined by "\ ".
            calls = re.search(r'/usr/bin/bigman(\\?) receipt\1 --preview', text)
            self.record('hook-install: hook file written for /usr/bin/bigman, root:root 0644', bool(calls) and 'root 644' in text, text[-200:])
            if self.distro == 'fedora':
                self.record('hook-install: dnf actions plugin installed first', self.sh('rpm -q libdnf5-plugin-actions').returncode == 0)
            u = self.explained_run(['hook-remove'], 'hook-remove (undo)')
            if u:
                self.record('hook-remove: hook file gone', self.out(f'test -e {path} && echo present || echo gone') == 'gone')

    def helper(self):
        # An administrator's mask keeps the helper off: turning it on must stop
        # and leave the mask where it is, not delete it.
        unit = '/etc/systemd/system/bigman-canary-helper.service'
        self.sh('systemctl mask bigman-canary-helper.service')
        r = self.admin('helper-on')
        link = self.out(f'readlink {unit}')
        self.record('helper-on: refused while an administrator\'s mask is there, and the mask stays',
                    r['outcome'] == 'refused' and 'not a file Bigman wrote' in r.get('error', '') and link == '/dev/null', f'{r.get("error")} / {link}')
        self.sh('systemctl unmask bigman-canary-helper.service')
        r = self.explained_run(['helper-on'], 'helper-on')
        if r:
            self.record('helper-on: packaged unit enabled', self.unit_state('bigman-canary-helper.service')[0] == 'enabled', self.unit_state('bigman-canary-helper.service'))
        r = self.explained_run(['lock-allow'], 'lock-allow')
        if r:
            text = self.out('cat /etc/bigman-canary/lock-uids; stat -c "%U %a" /etc/bigman-canary/lock-uids')
            self.record('lock-allow: alice (1000) listed in root\'s 0644 file', text.split('\n')[0] == '1000' and 'root 644' in text, text)
        r = self.explained_run(['helper-off'], 'helper-off (undo)')
        if r:
            self.record('helper-off: disabled, opt-in removed', self.unit_state('bigman-canary-helper.service')[0] != 'enabled' and self.out('test -e /etc/bigman-canary && echo present || echo gone') == 'gone', self.unit_state('bigman-canary-helper.service'))

    def polkit(self):
        listed = self.out('pkaction | grep -c "^org.bigman.admin\\."')
        n_actions = subprocess.run([str(self.target / 'bigman-admin'), '--list'], capture_output=True, text=True).stdout.count('\n')
        self.record('pkaction lists every Bigman action', listed == str(n_actions), f'{listed} of {n_actions}')
        verbose = self.out('pkaction --verbose --action-id org.bigman.admin.service-off.sshd')
        self.record('pkaction shows the message, auth_admin and both annotations',
                    'Bigman asks to turn off the SSH server' in verbose and 'auth_admin_keep' not in verbose and 'auth_admin' in verbose
                    and f'org.freedesktop.policykit.exec.path -> {ADMIN}' in verbose and 'org.freedesktop.policykit.exec.argv1 -> service-off.sshd' in verbose, verbose)

        def auth(password, *cmd):
            p = self.podman('exec', '--user', 'alice', self.name, 'expect', '/tmp/auth.exp', password, '/tmp/agent.sh', '--child', *cmd, check=False)
            return p.returncode, p.stdout.replace('\r', '')

        ssh = 'ssh.service' if self.distro == 'debian' else 'sshd.service'
        self.sh(f'systemctl enable --now {ssh}')
        code, text = auth('rootpw', 'pkexec', ADMIN, 'service-off.sshd')
        head = [l for l in text.split('\n') if l.strip()]
        self.record('pkexec picks org.bigman.admin.service-off.sshd and shows its message', 'AUTHENTICATING FOR org.bigman.admin.service-off.sshd' in text and 'Bigman asks to turn off the SSH server' in text, '\n'.join(head[:4]))
        report = text[text.find('{"version"'):].split('\n')[0] if '{"version"' in text else ''
        self.record('the approved run turned the SSH server off', code == 0 and '"outcome":"done"' in report and self.unit_state(ssh)[1] != 'active', f'exit {code}; {report[:200]}')
        self.dialogs.append('\n'.join(head[:4]))
        code, text = auth('wrongpw', 'pkexec', ADMIN, 'service-on.sshd', '--enable', ssh)
        self.record('a wrong password: pkexec exits 127 and nothing changes', code == 127 and self.unit_state(ssh)[1] != 'active', f'exit {code}: {text.strip().splitlines()[-1] if text.strip() else ""}')
        code, text = auth('rootpw', 'pkexec', ADMIN, 'service-on.sshd', '--enable', ssh)
        self.record('the undo through pkexec turned it back on', code == 0 and self.unit_state(ssh)[1] == 'active', f'exit {code}')
        self.limits(auth)
        code, text = auth('rootpw', 'pkexec', ADMIN, 'zone-close', 'public', '1025-65535/tcp')
        line = next((l for l in text.split('\n') if 'Bigman asks to close' in l), '')
        self.record('zone-close: the message names the zone and ranges ($(command_line) expanded)', 'zone-close public 1025-65535/tcp' in line and '$(' not in line, line)
        self.dialogs.append(line)
        code, text = auth('rootpw', 'pkexec', ADMIN, '--explain', 'service-off.sshd')
        self.record('any other first argument falls back to org.freedesktop.policykit.exec', 'AUTHENTICATING FOR org.freedesktop.policykit.exec' in text and f"`{ADMIN} --explain service-off.sshd'" in text, '\n'.join(l for l in text.split('\n')[:3]))
        # polkit asks about systemctl itself, so the agent is for its process.
        self.sh('systemctl stop cups-browsed')
        p = self.podman('exec', '--user', 'alice', self.name, 'expect', '/tmp/auth.exp', 'wrongpw', '/tmp/agent.sh', 'systemctl', 'start', '--', 'cups-browsed.service', check=False)
        text = p.stdout.replace('\r', '')
        self.record("Start it again's D-Bus path: systemd's manage-units action and message", 'org.freedesktop.systemd1.manage-units' in text and "Authentication is required to start 'cups-browsed.service'" in text, '\n'.join(text.split('\n')[:3]))
        self.dialogs.append('\n'.join(text.split('\n')[:3]))

    def limits(self, auth):
        """pkexec passes on the caller's resource limits and ignored signals
        (crates/admin/src/exec.rs, reset_inherited). alice runs hook-install
        through pkexec with a 16-byte file-size limit and SIGXFSZ ignored; the
        exec keeps pkexec's parent the agent's shell, which polkit asks about."""
        path = {'fedora': '/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions', 'debian': '/etc/apt/apt.conf.d/80bigman-preview', 'arch': '/etc/pacman.d/hooks/bigman-preview.hook'}[self.distro]

        def lowered(limit):
            wrap = f'trap "" XFSZ; exec prlimit --fsize={limit} "$@"'
            bites = self.sh(f'sh -c \'{wrap}\' sh sh -c "head -c 4096 /dev/zero > /tmp/fsize-probe"; echo rc=$?; stat -c %s /tmp/fsize-probe; rm -f /tmp/fsize-probe', user='alice').stdout.split()
            code, text = auth('rootpw', 'sh', '-c', wrap, 'sh', 'pkexec', ADMIN, 'hook-install')
            size = self.out(f'stat -c %s {path} 2>/dev/null || echo 0')
            report = text[text.find('{"version"'):].split('\n')[0] if '{"version"' in text else ''
            self.admin('hook-remove')
            # The limit holds as alice: a 4 KiB write stops at 16 bytes.
            ok = bites[:2] == ['rc=1', '16']
            return ok, code, report, int(size) if size.isdigit() else 0, f'the limit as alice: {bites}; pkexec exit {code}; hook {size} bytes; {report[:300] or text.strip()[-300:]}'

        ok, code, report, size, detail = lowered('16:unlimited')
        self.record("a caller's 16-byte file limit and ignored SIGXFSZ do not reach root: hook-install through pkexec writes the whole hook",
                    ok and code == 0 and '"outcome":"done"' in report and size > 16, detail)
        # A hard limit too: root raises it with CAP_SYS_RESOURCE, which root in
        # a rootless container lacks; there bigman-admin refuses and changes
        # nothing, rather than run dnf to SIGXFSZ part way through.
        can_raise = self.sh("prlimit --fsize=16:16 sh -c 'prlimit --pid $$ --fsize=unlimited:unlimited'").returncode == 0
        ok, code, report, size, detail = lowered('16:16')
        if can_raise:
            self.record("a caller's 16-byte hard file limit: root raises it and hook-install writes the whole hook",
                        ok and code == 0 and '"outcome":"done"' in report and size > 16, detail)
        else:
            self.record("a caller's 16-byte hard file limit, which root here cannot raise: refused, nothing run or written",
                        ok and code != 0 and '"outcome":"refused"' in report and 'file size' in report and '"ran"' not in report.replace('"ran":0', '') and size == 0, detail)

    def cli(self):
        """The real caller: bigman's preview and apply, as alice, through pkexec."""
        ssh = 'ssh.service' if self.distro == 'debian' else 'sshd.service'
        self.sh(f'systemctl enable --now {ssh}')
        p = self.sh('bigman harden harden.sshd', user='alice')
        preview = p.stdout
        ok = all(s in preview for s in ['Password prompt: Bigman asks to turn off the SSH server', 'Polkit action: org.bigman.admin.service-off.sshd', f'{ADMIN} service-off.sshd --expect=', f'systemctl disable --now {ssh}'])
        self.record('bigman harden preview shows the action, the message, the helper command and its steps', ok, preview[-700:] or p.stderr[-300:])
        # A change made as root applies only with the fingerprint its preview printed.
        shown = re.search(r'--apply (--expect=[0-9a-f]{64})', preview)
        p = self.podman('exec', '--user', 'alice', self.name, 'expect', '/tmp/auth.exp', 'rootpw', '/tmp/agent.sh', 'bigman', 'harden', 'harden.sshd', '--apply', shown.group(1) if shown else '--expect=missing', check=False)
        self.record('bigman harden --apply through pkexec and the entry point', p.returncode == 0 and 'new setting is in place' in p.stdout and self.unit_state(ssh)[1] != 'active', p.stdout.replace('\r', '')[-400:])
        undo = self.sh('bigman harden harden.sshd --undo', user='alice', check=False)
        undo_shown = re.search(r'(--expect=[0-9a-f]{64})', undo.stderr + undo.stdout)
        p = self.podman('exec', '--user', 'alice', self.name, 'expect', '/tmp/auth.exp', 'rootpw', '/tmp/agent.sh', 'bigman', 'harden', 'harden.sshd', '--undo', undo_shown.group(1) if undo_shown else '--expect=missing', check=False)
        self.record('bigman harden --undo through pkexec and the entry point', p.returncode == 0 and 'Put back' in p.stdout and self.unit_state(ssh)[1] == 'active', p.stdout.replace('\r', '')[-400:])
        # An administrator's polkit rule on the operation's own action ID
        # (docs/organizations.md, step 2): no password is asked for, and
        # Bigman says approval was not given.
        rule = '/etc/polkit-1/rules.d/40-bigman-test-forbid.rules'
        self.sh(f'mkdir -p /etc/polkit-1/rules.d && echo \'polkit.addRule(function(action, subject) {{ if (action.id == "org.bigman.admin.service-off.sshd") return polkit.Result.NO; }});\' > {rule} && chmod 0644 {rule}', check=True)
        time.sleep(3)  # polkitd reloads its rules when the folder changes
        preview = self.sh('bigman harden harden.sshd', user='alice').stdout
        shown = re.search(r'--apply (--expect=[0-9a-f]{64})', preview)
        p = self.podman('exec', '--user', 'alice', self.name, 'expect', '/tmp/auth.exp', 'rootpw', '/tmp/agent.sh', 'bigman', 'harden', 'harden.sshd', '--apply', shown.group(1) if shown else '--expect=missing', check=False)
        text = p.stdout.replace('\r', '')
        self.record('a polkit rule forbidding org.bigman.admin.service-off.sshd: no password asked, approval not given, nothing changed',
                    p.returncode != 0 and 'Password:' not in text and 'approval was not given' in text and self.unit_state(ssh)[1] == 'active', text[-400:])
        self.sh(f'rm -f {rule}')

    def run(self, target: Path):
        self.target = target
        self.dialogs: list[str] = []
        try:
            try:
                self.start(target)
            except Exception as e:
                self.record('container start', False, f'{type(e).__name__}: {e}')
                return
            for case in [self.refusals, self.services, self.firewall, self.sysctls, self.llmnr, self.groups, self.tool, self.hook, self.helper, self.polkit, self.cli]:
                try:
                    case()
                except Exception as e:  # one broken case must not hide the rest
                    self.record(case.__name__, False, f'{type(e).__name__}: {e}')
        finally:
            self.stop()


def main() -> int:
    target = Path(sys.argv[1]).resolve()
    distros = sys.argv[2:] or ['fedora', 'debian', 'arch']
    summary = {}
    for d in distros:
        box = Box(d)
        box.run(target)
        summary[d] = {'results': box.results, 'dialogs': box.dialogs}
    out = ROOT / 'target' / 'admin-containers.json'
    out.write_text(json.dumps(summary, indent=1))
    failed = [(d, c, why) for d, s in summary.items() for c, st, why in s['results'] if st == 'FAIL']
    for d, s in summary.items():
        counts = {k: sum(1 for _, st, _ in s['results'] if st == k) for k in ('PASS', 'FAIL', 'NOTE', 'SKIP')}
        print(f'{d}: {counts}')
    print(f'details in {out}')
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
