#!/usr/bin/env bash
# The checks scripts/test-root-paths.sh runs in each container, as root, with
# systemd as PID 1: the built packages in /dist (and older ones in /old), these
# scripts in /scripts, accounts alice (UID 1000, may sudo) and bob (UID 1001).
# Every check prints PASS, FAIL or INFO with what it saw; the exit status is
# the number of failures (0: all passed). Not meant for a computer of your own:
# it installs and removes packages, writes /etc and locks an account.
set -uo pipefail
# So it refuses to run anywhere else, before anything: as root it sets root's
# password, writes a polkit rule, deletes /etc/bigman and installs and removes
# packages, and it goes on after a command fails (no set -e: each check counts
# its own failure). Podman marks a container with /run/.containerenv, Docker
# with /.dockerenv, and systemd as PID 1 in one writes /run/systemd/container;
# scripts/test-root-paths.sh mounts the packages at /dist. Exit status 125:
# not a count of failed checks.
if [[ ! -e /run/.containerenv && ! -e /.dockerenv && ! -e /run/systemd/container ]] ||
  ! grep -q ' /dist ' /proc/self/mountinfo 2> /dev/null || [[ ! -f /dist/PKGBUILD ]]; then
  echo 'REFUSED: this runs only inside a container that scripts/test-root-paths.sh started (no container marker, or no packages mounted at /dist). Nothing was run.' >&2
  exit 125
fi
export LC_ALL=C.UTF-8 SYSTEMD_PAGER='' PAGER=cat
failures=0
pass() { echo "PASS: $*"; }
fail() { echo "FAIL: $*"; failures=$((failures + 1)); }
info() { echo "INFO: $*"; }
step() { echo; echo "== $*"; }
# Files named bigman anywhere a package or install.sh could put one, except
# /run/systemd/propagate/UNIT: systemd's own runtime folder for a sandboxed
# unit, which systemd 249 (Ubuntu 22.04) keeps after the unit stops until boot.
leftovers() {
  find /etc /usr /opt /run -path /run/user -prune -o -name '*bigman*' -print 2> /dev/null |
    grep -v -e '^/run/user' -e '^/run/systemd/propagate/' -e 'bigman-test-dummy' | sort
}
check() {
  local what=$1
  shift
  if "$@"; then pass "$what"; else fail "$what"; fi
}
# wait_for SECONDS COMMAND...: true once COMMAND succeeds within the time.
wait_for() {
  local until=$(($(date +%s) + $1))
  shift
  until "$@" 2> /dev/null; do
    (($(date +%s) >= until)) && return 1
    sleep 0.5
  done
}

# Boot must be over: on Debian, systemd-tmpfiles empties /tmp during it.
until [[ $(systemctl is-system-running 2> /dev/null) =~ ^(running|degraded)$ ]]; do
  ((SECONDS > 120)) && { echo "FAIL: the container did not finish booting: $(systemctl is-system-running)"; exit 1; }
  sleep 1
done
. /etc/os-release
info "$PRETTY_NAME, $(systemctl --version | head -1)"
if command -v apt-get > /dev/null; then fam=apt; elif command -v dnf > /dev/null; then fam=dnf; else fam=pacman; fi
version() { sed -n 's/^pkgver=//p' "$1/PKGBUILD"; }
new_version=$(version /dist)
old_version=''
[[ -d /old ]] && old_version=$(version /old)

# ------------------------------------------------------------- helpers
# A program run as an account, inside its user manager (a login's services
# run there too), with its environment: XDG_RUNTIME_DIR, HOME and the bus.
as_user() {
  local user=$1
  shift
  systemd-run --user -M "$user@" --wait --pipe --quiet --collect -- "$@"
}
uid_of() { id -u "$1"; }
# A login like a person's: a PAM session through logind, which starts the
# account's user manager, held open until logout().
declare -A sessions=()
login() {
  setsid machinectl shell "$1@" /usr/bin/sleep infinity < /dev/null > /dev/null 2>&1 &
  sessions[$1]=$!
  wait_for 30 systemctl -q is-active "user@$(uid_of "$1").service"
}
logout() {
  [[ -n ${sessions[$1]:-} ]] && kill "${sessions[$1]}" 2> /dev/null
  unset "sessions[$1]"
  loginctl terminate-user "$1" 2> /dev/null
  wait_for 30 bash -c "! systemctl -q is-active user@$(uid_of "$1").service"
}
# bigmand's PID in an account's user manager, when bigmand.service runs.
daemon_pid() {
  local pid
  pid=$(systemctl --user -M "$1@" show -p MainPID --value bigmand.service 2> /dev/null)
  [[ -n $pid && $pid != 0 ]] && echo "$pid"
}
running() { daemon_pid "$1" > /dev/null; }
ustl() {
  local user=$1
  shift
  systemctl --user -M "$user@" "$@"
}
not() { ! "$@"; }
has() { grep -q -- "$1" <<< "$2"; }
lacks() { ! grep -q -- "$1" <<< "$2"; }
# bigmand runs for USER with a PID other than OLD (and, with a third
# argument, from /usr/bin/bigmand).
restarted() {
  local p
  p=$(daemon_pid "$1") || return 1
  [[ $p != "$2" ]] && { [[ -z ${3:-} ]] || [[ $(readlink /proc/"$p"/exe) == /usr/bin/bigmand ]]; }
}
answers_as() { ask "$1" '{"type":"health"}' | grep -q "\"version\": \"$2\""; }
one_daemon() { [[ $(pgrep -u "$1" -x bigmand | wc -l) == 1 ]]; }
in_force() { as_user bob bigman --json policy status | grep -q '"in_force": true'; }

cat > /srv/client.py << 'PY'
"""A client for bigmand's socket and the canary helper's, run as an account."""
import json, os, socket, sys, time

def daemon_path():
    return os.environ.get('BIGMAN_SOCKET') or os.path.join(os.environ['XDG_RUNTIME_DIR'], 'bigman/bigmand.sock')

def ask(request, timeout=90):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(timeout)
        s.connect(daemon_path())
        s.sendall((json.dumps({'id': 1, 'request': request}) + '\n').encode())
        data = b''
        while not data.endswith(b'\n'):
            chunk = s.recv(1 << 20)
            if not chunk:
                break
            data += chunk
    return json.loads(data)['response']

def helper_connect():
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(10)
    s.connect('/run/bigman-canary/helper.sock')
    return s

def helper_line(s):
    data = b''
    while not data.endswith(b'\n'):
        chunk = s.recv(65536)
        if not chunk:
            return None
        data += chunk
    return json.loads(data)

def watch(s, path):
    s.sendall((json.dumps({'type': 'watch', 'files': [{'id': 'test', 'path': path}]}) + '\n').encode())
    return helper_line(s)

cmd, args = sys.argv[1], sys.argv[2:]
if cmd == 'ask':
    print(json.dumps(ask(json.loads(args[0]))))
elif cmd == 'set-pref':
    prefs = ask({'type': 'preferences'})['value']
    prefs[args[0]] = json.loads(args[1])
    print(json.dumps(ask({'type': 'set_preferences', 'preferences': prefs})))
elif cmd == 'decide':
    # Subscribes, waits for the next transaction preview and answers it.
    proceed = args[0] == 'continue'
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(float(args[1]))
        s.connect(daemon_path())
        s.sendall((json.dumps({'id': 7, 'request': {'type': 'subscribe', 'events': True, 'samples': False}}) + '\n').encode())
        print('subscribed', flush=True)
        for line in s.makefile('rb'):
            r = json.loads(line).get('response', {})
            if r.get('type') == 'live' and r['value'].get('type') == 'preview':
                print(json.dumps(ask({'type': 'decide', 'id': r['value']['value']['receipt']['id'], 'proceed': proceed})))
                break
elif cmd == 'forge':
    # A journal entry that claims to be Bigman's, from another program.
    payload = b'SYSLOG_IDENTIFIER=bigman\nBIGMAN_SCHEMA=bigman.event/1\nMESSAGE={"bigman":{"kind":"heartbeat","forged":true}}\n'
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as s:
        s.sendto(payload, '/run/systemd/journal/socket')
elif cmd == 'burst':
    # args: identifier, count. As fast as the socket takes them.
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as s:
        s.connect('/run/systemd/journal/socket')
        for i in range(int(args[1])):
            s.send(b'SYSLOG_IDENTIFIER=%s\nMESSAGE=burst %d\n' % (args[0].encode(), i))
elif cmd == 'too-big':
    # Whether a 60,000-byte datagram is refused (EMSGSIZE) with an 8 MiB send buffer asked for.
    with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as s:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 8 << 20)
        s.connect('/run/systemd/journal/socket')
        try:
            s.send(b'SYSLOG_IDENTIFIER=bigman-size\nMESSAGE=' + b'x' * 60000 + b'\n')
            print('sent')
        except OSError as e:
            print('refused', e.errno)
elif cmd == 'helper-watch':
    s = helper_connect()
    print(json.dumps(watch(s, args[0])), flush=True)
    if len(args) > 1:
        # Waits this long for one access to be reported.
        s.settimeout(float(args[1]))
        try:
            print(json.dumps(helper_line(s)))
        except socket.timeout:
            print('no event')
elif cmd == 'helper-lock':
    s = helper_connect()
    s.sendall(b'{"type":"lock_account"}\n')
    print(json.dumps(helper_line(s)))
elif cmd == 'helper-first':
    # The first thing the helper says without a request (a refusal), or EOF.
    s = helper_connect()
    try:
        print(json.dumps(helper_line(s)))
    except socket.timeout:
        print('nothing')
elif cmd == 'helper-hold':
    # Holds N connections that each sent a request, then opens one more.
    held = []
    for _ in range(int(args[0])):
        s = helper_connect()
        watch(s, '/nonexistent/bigman-test')
        held.append(s)
    s = helper_connect()
    print(json.dumps(helper_line(s)))
elif cmd == 'helper-idle':
    s = helper_connect()
    start = time.monotonic()
    s.settimeout(30)
    got = s.recv(4096)
    print('closed after %.1f s' % (time.monotonic() - start) if got == b'' else 'it said: %r' % got)
PY
chmod 0644 /srv/client.py
ask() { as_user "$1" python3 /srv/client.py ask "$2"; }
# A change made as root runs only as previewed: preview it, then apply with
# the preview's fingerprint, as the app does.
apply_previewed() {
  local fp
  fp=$(ask "$1" "{\"type\":\"preview\",\"action\":$2}" | python3 -c 'import json,sys; print(json.load(sys.stdin)["value"].get("fingerprint", ""))' 2> /dev/null)
  ask "$1" "{\"type\":\"apply\",\"action\":$2,\"fingerprint\":\"$fp\"}"
}
json() { python3 -c "import json,sys; d=json.load(sys.stdin); print(eval(sys.argv[1], {'d': d}))" "$1"; }

# ------------------------------------------------------------- packages
# Arch: build bigman-bin from the release tarball with the release PKGBUILD.
arch_build() {
  local from=$1 build
  build=$(mktemp -d /tmp/arch-XXXX)
  cp "$from"/PKGBUILD "$from"/bigman-*-x86_64-linux.tar.gz "$build/"
  [[ -f $from/bigman-bin.install ]] && cp "$from/bigman-bin.install" "$build/"
  sed -i 's|^source=.*|source=("bigman-$pkgver-x86_64-linux.tar.gz")|' "$build/PKGBUILD"
  chown -R builder "$build"
  su builder -c "cd '$build' && makepkg --nodeps --noconfirm" > /dev/null 2>&1 || return 1
  ls "$build"/bigman-bin-*.pkg.tar.zst
}
package_file() {
  case $fam in
    apt) echo "$1/bigman_$(version "$1")_amd64.deb" ;;
    dnf) echo "$1/bigman-$(version "$1")-1.x86_64.rpm" ;;
    pacman) arch_build "$1" ;;
  esac
}
pkg_install() {
  case $fam in
    apt) apt-get install -y -qq "$1" > /dev/null ;;
    dnf) dnf install -y -q --setopt=reposdir=/nonexistent "$1" ;;
    pacman) pacman -U --noconfirm "$1" > /dev/null ;;
  esac
}
pkg_reinstall() {
  case $fam in
    apt) apt-get install -y -qq --reinstall "$1" > /dev/null ;;
    dnf) dnf reinstall -y -q --setopt=reposdir=/nonexistent "$1" ;;
    pacman) pacman -U --noconfirm "$1" > /dev/null ;;
  esac
}
pkg_remove() {
  case $fam in
    apt) apt-get remove -y -qq bigman > /dev/null ;;
    dnf) dnf remove -y -q bigman ;;
    pacman) pacman -R --noconfirm bigman-bin > /dev/null ;;
  esac
}
installed_version() {
  case $fam in
    apt) dpkg-query -W -f '${Version}' bigman 2> /dev/null ;;
    dnf) rpm -q --qf '%{VERSION}' bigman 2> /dev/null ;;
    pacman) pacman -Q bigman-bin 2> /dev/null | awk '{print $2}' | sed 's/-[0-9]*$//' ;;
  esac
}
NEW=$(package_file /dist) || { fail "the new package could not be built"; exit 1; }
OLD=''
[[ -n $old_version ]] && { OLD=$(package_file /old) || fail "the old package could not be built"; }

# Checks that hold after every install of the new package.
installed_checks() { # [helper-on]: reader identification was on before
  check "bigman $new_version is installed" test "$(installed_version)" = "$new_version"
  for f in /usr/bin/bigman /usr/bin/bigmand /usr/bin/bigman-app /usr/bin/bigman-canary-helper \
    /usr/lib/systemd/system/bigman-canary-helper.service /usr/lib/systemd/user/bigmand.service \
    /usr/lib/systemd/system/bigman-brief.service /usr/lib/systemd/system/bigman-brief.timer \
    /usr/lib/systemd/user/bigman-update.service /usr/lib/systemd/user/bigman-update.timer \
    /usr/lib/systemd/user-preset/90-bigman.preset /usr/share/doc/bigman/policy.example.toml \
    /usr/share/doc/bigman/bigman-app-autostart.desktop /usr/libexec/bigman/bigman-admin \
    /usr/share/polkit-1/actions/org.bigman.admin.policy; do
    check "$f is installed" test -f "$f"
  done
  # The administrator entry point at the path its polkit policy names, root's alone.
  check "bigman-admin is root's and executable" bash -c '[[ $(stat -c %U:%a /usr/libexec/bigman/bigman-admin) == root:755 ]]'
  check "the polkit policy names /usr/libexec/bigman/bigman-admin" grep -q '<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/bigman/bigman-admin</annotate>' /usr/share/polkit-1/actions/org.bigman.admin.policy
  check "and bigman-admin prints that same policy" bash -c 'cmp -s <(/usr/libexec/bigman/bigman-admin --policy) /usr/share/polkit-1/actions/org.bigman.admin.policy'
  check "the user unit runs /usr/bin/bigmand" grep -qx 'ExecStart=/usr/bin/bigmand' /usr/lib/systemd/user/bigmand.service
  check "the server's brief is installed disabled" test ! -e /etc/systemd/system/timers.target.wants/bigman-brief.timer
  check "installing created no /etc/bigman" test ! -e /etc/bigman
  check "no autostart entry was installed" test ! -e /etc/xdg/autostart/bigman-app.desktop
  [[ -n ${1:-} ]] || check "the helper is installed disabled" test ! -e /etc/systemd/system/multi-user.target.wants/bigman-canary-helper.service
}
global_link=/etc/systemd/user/default.target.wants/bigmand.service
timer_link=/etc/systemd/user/timers.target.wants/bigman-update.timer
helper=bigman-canary-helper.service

# ------------------------------------------------------------- 5: upgrade from the older package
if [[ -n $OLD ]]; then
  step "5. Upgrade from $old_version (an older commit) to $new_version"
  pkg_install "$OLD" && pass "installed $old_version" || fail "installing $old_version"
  # What an older Bigman set up as root for reader identification: its own
  # copy of the helper and a unit in /etc, made by its own code ("pkexec",
  # which it found on PATH, stands for root here).
  mkdir -p /tmp/shim
  printf '#!/bin/sh\nexec "$@"\n' > /tmp/shim/pkexec
  chmod 0755 /tmp/shim/pkexec
  HOME=/root PATH=/tmp/shim:$PATH bigman canary helper --apply > /tmp/old-helper.txt 2>&1
  info "older Bigman turning reader identification on: $(tr '\n' ' ' < /tmp/old-helper.txt | cut -c1-200)"
  check "the older Bigman copied the helper to /usr/local/libexec/bigman" test -x /usr/local/libexec/bigman/bigman-canary-helper
  check "and enabled its own unit in /etc/systemd/system" systemctl -q is-enabled $helper
  # The upgrade moves it onto the packaged unit as it was: running only if it ran.
  if systemctl -q is-active $helper; then helper_ran=yes; else helper_ran=no; fi
  # alice installed the background services with the older Bigman's Setup.
  login alice
  as_user alice bigman services --apply > /tmp/old-services.txt 2>&1
  check "the older Setup wrote alice's own bigmand.service" test -f /home/alice/.config/systemd/user/bigmand.service
  check "alice's bigmand runs from it" wait_for 20 running alice
  old_pid=$(daemon_pid alice)
  info "alice's own unit from the older Setup: $(grep -E '^(ExecStart|NoNewPrivileges)' /home/alice/.config/systemd/user/bigmand.service | tr '\n' ' ')"

  pkg_install "$NEW" && pass "upgraded to $new_version" || fail "upgrading to $new_version"
  [[ $(installed_version) == "$new_version" ]] || { echo "Stopping: $new_version is not installed"; exit 1; }
  installed_checks helper-on
  check "the older copy of the helper is gone" test ! -e /usr/local/libexec/bigman
  check "the older unit in /etc/systemd/system is gone" test ! -e /etc/systemd/system/$helper
  check "reader identification stayed on, now from the packaged unit" systemctl -q is-enabled $helper
  check "and the helper runs after the upgrade exactly if it ran before (it did: $helper_ran)" bash -c "if systemctl -q is-active $helper; then now=yes; else now=no; fi; [[ \$now == $helper_ran ]]"
  info "helper after the upgrade: $(systemctl show -p ActiveState,SubState,FragmentPath,ExecMainStatus $helper | tr '\n' ' ')"
  check "alice's bigmand restarted on the new program" wait_for 20 restarted alice "$old_pid" exe
  check "alice's bigmand answers as $new_version" wait_for 20 answers_as alice "$new_version"
  check "nothing is enabled for every account after the upgrade" test ! -e $global_link
  status=$(ask alice '{"type":"status"}')
  login_state=$(json "d['value']['login']" <<< "$status")
  info "Setup's view for alice (own units from the older Setup): $login_state"
  check "Setup sees alice's own units in front of the packaged ones" grep -q "'own_units': True" <<< "$login_state"
  check "and that she turned them on herself" grep -q "'daemon': 'you'" <<< "$login_state"
  check "systemd agrees: alice's bigmand.service comes from ~/.config" test "$(ustl alice show -p FragmentPath --value bigmand.service)" = /home/alice/.config/systemd/user/bigmand.service
  # The older Setup's unit sets NoNewPrivileges=true: pkexec, which bigmand
  # runs for the changes alice approves, refuses to work under it.
  nnp=$(apply_previewed alice '{"kind":"journal_access","remove":false}')
  info "a change through polkit with the older unit: $(cut -c1-300 <<< "$nnp")"
  check "under the older unit pkexec refuses (NoNewPrivileges)" grep -q 'must be setuid root' <<< "$nnp"
  as_user alice bigman services --apply > /tmp/services.txt 2>&1
  info "Setup > Background services again: $(tr '\n' ' ' < /tmp/services.txt | cut -c1-300)"
  check "the older Setup's units are gone from ~/.config" test ! -e /home/alice/.config/systemd/user/bigmand.service -a ! -e /home/alice/.config/systemd/user/bigman-update.service
  check "alice's bigmand.service is now the packaged unit" test "$(ustl alice show -p FragmentPath --value bigmand.service)" = /usr/lib/systemd/user/bigmand.service
  check "systemd says it is enabled for alice" test "$(ustl alice is-enabled bigmand.service)" = enabled
  check "and bigman-update.timer too" test "$(ustl alice is-enabled bigman-update.timer)" = enabled
  login_state=$(ask alice '{"type":"status"}' | json "d['value']['login']")
  check "Setup's view: alice turned on the packaged units, none of her own" test "$login_state" = "{'daemon': 'you', 'update': 'you', 'packaged': True, 'own_units': False}"
  check "a single bigmand runs for alice" wait_for 20 one_daemon alice
  nnp=$(apply_previewed alice '{"kind":"journal_access","remove":false}')
  info "the same change with the packaged unit: $(cut -c1-300 <<< "$nnp")"
  check "with the packaged unit pkexec runs (it gets as far as polkit)" bash -c '[[ -n $1 && $1 != *"must be setuid root"* ]]' _ "$nnp"
  pid=$(daemon_pid alice)
  check "the packaged unit's UMask=0077 applies" grep -q '^Umask:.*0077' /proc/"$pid"/status
  check "and LimitCORE=0" grep -Eq '^Max core file size +0 +0' /proc/"$pid"/limits
  logout alice
else
  step "Install $new_version"
  pkg_install "$NEW" && pass "installed $new_version" || fail "installing $new_version"
  [[ $(installed_version) == "$new_version" ]] || { echo "Stopping: $new_version is not installed"; exit 1; }
  installed_checks
fi

# ------------------------------------------------------------- 5: an upgrade restarts what is on
step "5. Upgrade scripts on an installed $new_version (reinstall)"
systemctl enable --now $helper > /dev/null 2>&1
systemctl --global enable bigmand.service bigman-update.timer > /dev/null 2>&1
helper_before=$(systemctl show -p InvocationID --value $helper)
login alice
as_user alice bigman services --apply > /dev/null 2>&1
wait_for 20 running alice
alice_before=$(daemon_pid alice)
pkg_reinstall "$NEW" && pass "reinstalled $new_version" || fail "reinstalling"
check "a helper that was on restarted" test "$(systemctl show -p InvocationID --value $helper)" != "$helper_before"
check "alice's bigmand restarted" wait_for 20 restarted alice "$alice_before"
check "an upgrade keeps the administrator's --global links" test -L $global_link -a -L $timer_link

# ------------------------------------------------------------- 5: removal
step "5. Removal"
check "systemctl --global enable linked both units for every account" test -L $global_link -a -L $timer_link
hook_apt=/etc/apt/apt.conf.d/80bigman-preview
hook_dnf=/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions
hook_pacman=/etc/pacman.d/hooks/bigman-preview.hook
case $fam in apt) hook=$hook_apt ;; dnf) hook=$hook_dnf ;; pacman) hook=$hook_pacman ;; esac
mkdir -p "${hook%/*}"
case $fam in
  apt) printf 'DPkg::Pre-Install-Pkgs { "/usr/bin/bigman receipt --preview --manager apt"; };\n' > "$hook" ;;
  dnf) printf 'pre_transaction:::raise_error=1:/usr/bin/bigman receipt --preview --manager dnf\n' > "$hook" ;;
  pacman) printf '[Trigger]\nOperation = Install\nType = Package\nTarget = *\n\n[Action]\nWhen = PreTransaction\nExec = /usr/bin/bigman receipt --preview --manager pacman\nAbortOnFail\n' > "$hook" ;;
esac
mkdir -p /etc/bigman-canary && echo 1000 > /etc/bigman-canary/lock-uids
# A setting applied from Hardening, as bigman-admin writes it. It is the
# administrator's setting in force, so removal keeps it (and names it in what
# the package manager prints, which is not captured here).
kept_setting=/etc/sysctl.d/90-bigman-ptrace-scope.conf
mkdir -p /etc/sysctl.d
printf '# Written by Bigman. Remove this file to undo.\nkernel.yama.ptrace_scope = 1\n' > "$kept_setting"
pkg_remove && pass "removed" || fail "removing"
check "a hardening setting an administrator applied is kept" test -f "$kept_setting"
rm -f "$kept_setting"
for f in /usr/bin/bigman /usr/bin/bigmand /usr/bin/bigman-canary-helper /usr/lib/systemd/user/bigmand.service \
  /usr/lib/systemd/user-preset/90-bigman.preset /usr/lib/systemd/system/$helper; do
  check "$f is gone" test ! -e "$f"
done
check "the links for every account are gone" test ! -e $global_link -a ! -e $timer_link
check "alice's bigmand was stopped" wait_for 20 bash -c '! pgrep -u alice -x bigmand > /dev/null'
check "and turned off in her user manager" test ! -e /home/alice/.config/systemd/user/default.target.wants/bigmand.service
check "the helper is off" bash -c "! systemctl -q is-active $helper"
check "the receipt-preview hook is gone" test ! -e "$hook"
check "root's account-locking opt-in is gone" test ! -e /etc/bigman-canary
logout alice
if [[ $fam == apt ]]; then
  apt-get purge -y -qq bigman > /dev/null 2>&1
  check "purge leaves no dpkg record" bash -c '! dpkg -s bigman > /dev/null 2>&1'
else
  info "$fam has no purge: removal is all there is"
fi

# ------------------------------------------------------------- 1: an administrator's preset
step "1. A preset an administrator placed before installing"
mkdir -p /etc/systemd/user-preset
printf 'enable bigmand.service\nenable bigman-update.timer\n' > /etc/systemd/user-preset/50-bigman.preset
pkg_install "$NEW" > /dev/null && pass "installed with /etc/systemd/user-preset/50-bigman.preset in place" || fail "installing"
check "the package applied it: enabled for every account" test -L $global_link -a -L $timer_link
pkg_remove > /dev/null
check "removal turned it off again" test ! -e $global_link
rm -f /etc/systemd/user-preset/50-bigman.preset
[[ $fam == apt ]] && apt-get purge -y -qq bigman > /dev/null 2>&1

# ------------------------------------------------------------- 1: install, enable for everyone, log in
step "1. Install, enable for every account, log in"
login alice
pkg_install "$NEW" && pass "installed" || fail "installing"
installed_checks
check "installing enabled nothing for every account" test ! -e $global_link -a ! -e $timer_link
sleep 2
check "installing started nothing for a logged-in account" bash -c '! pgrep -x bigmand > /dev/null'
# The documented command.
systemctl --global enable bigmand.service
check "systemctl --global enable bigmand.service linked it" test -L $global_link
login bob
check "bob's login started bigmand" wait_for 30 running bob
pid=$(daemon_pid bob)
check "bigmand runs from /usr/bin/bigmand" test "$(readlink /proc/"$pid"/exe)" = /usr/bin/bigmand
check "as bob" test "$(stat -c %u /proc/"$pid")" = "$(uid_of bob)"
info "bob's session: $(loginctl list-sessions --no-legend | grep bob | tr -s ' ' | tr '\n' ';')"
check "systemd says enabled for bob" test "$(ustl bob is-enabled bigmand.service)" = enabled
# No ClamAV here: the daily update is skipped by its condition, not failed.
ustl bob start bigman-update.service
check "bigman-update.service is skipped without freshclam, not failed" test "$(ustl bob show -p ActiveState,ConditionResult --value bigman-update.service | tr '\n' ' ')" = "inactive no "
login_state=$(ask bob '{"type":"status"}' | json "d['value']['login']")
check "Setup's view for bob: started for every account" test "$login_state" = "{'daemon': 'everyone', 'update': 'off', 'packaged': True, 'own_units': False}"
preview=$(as_user bob bigman services 2>&1)
check "the Background services preview says an administrator turned it on" grep -q 'An administrator turned on bigmand.service for every account' <<< "$preview"
check "alice, logged in before, has no bigmand yet" not running alice
# The documented way to start it now for accounts already logged in.
loginctl list-users --no-legend | while read -r uid user _; do
  [ "$uid" -ge 1000 ] && systemctl --user -M "$user@" start bigmand.service
done
check "the documented loop started alice's" wait_for 20 running alice
check "one bigmand per account" bash -c '[[ $(pgrep -x bigmand | wc -l) == 2 ]]'

# ------------------------------------------------------------- 1: a change through the entry point
step "1. A change made as root from bob's bigmand, started by the packaged unit at login"
# As on a laptop: bigmand (from the packaged user unit, no sandboxing) runs
# pkexec of /usr/libexec/bigman/bigman-admin, polkit asks the agent registered
# for bigmand (pkexec's subject is its parent), and the administrator's
# password is typed into polkit's text agent.
echo 'root:rootpw' | chpasswd
# The administrator polkit asks for is root. Arch's polkit asks only for members
# of wheel (none here) and does not fall back to root as the others do.
mkdir -p /etc/polkit-1/rules.d
echo 'polkit.addAdminRule(function(action, subject) { return ["unix-user:0"]; });' > /etc/polkit-1/rules.d/40-bigman-test-admin.rules
cat > /srv/auth.exp << 'EXP'
set timeout 120
set password [lindex $argv 0]
set cmd [lrange $argv 1 end]
set tries 0
eval spawn -noecho $cmd
expect {
  -re "Password: ?$" {
    incr tries
    if {$tries > 3} { send "\003"; exp_continue }
    # polkit's text agent flushes the terminal when it turns echo off.
    sleep 1
    send "$password\r"; exp_continue
  }
  timeout { exec kill -9 [exp_pid] }
  eof
}
EXP
chmod 0644 /srv/auth.exp
pid=$(daemon_pid bob)
plan=$(ask bob '{"type":"preview","action":{"kind":"journal_access","remove":false}}')
check "the preview names the entry point's polkit action" grep -q 'org.bigman.admin.journal-join' <<< "$plan"
check "and the command line runs /usr/libexec/bigman/bigman-admin" grep -q '/usr/libexec/bigman/bigman-admin journal-join --expect=' <<< "$plan"
systemd-run --user -M bob@ --unit=bigman-test-agent --collect --quiet -- expect /srv/auth.exp rootpw pkttyagent --process "$pid"
sleep 3
applied=$(apply_previewed bob '{"kind":"journal_access","remove":false}')
info "the change through polkit's text agent: $(cut -c1-300 <<< "$applied")"
# The agent runs as bob, as a desktop's does, so Arch's polkit 128 accepts it
# too (it refuses pkexec's own fallback agent, which runs as root).
check "it was made" grep -q '"type": "done"' <<< "$applied"
check "bob is in systemd-journal" bash -c 'id -nG bob | tr " " "\n" | grep -qx systemd-journal'
# polkit logs the action it authorized, or pkexec what it ran once polkit
# said yes (Ubuntu 22.04's polkit 0.105 logs neither under polkit.service).
check "the journal shows the entry point's journal-join approved for bob" bash -c "journalctl -q --no-pager | grep -Eq 'org.bigman.admin.journal-join|bigman-admin journal-join'"
systemctl --user -M bob@ stop bigman-test-agent.service 2> /dev/null || true
rm -f /etc/polkit-1/rules.d/40-bigman-test-admin.rules

# ------------------------------------------------------------- 2: the policy file
step "2. A root-owned /etc/bigman/policy.toml"
cat > /tmp/policy.toml << 'EOF'
[checks]
watch_downloads = false

[export]
journald = true
file = "%h/.local/state/bigman/export/%u.jsonl"
heartbeat_secs = 60

[contact]
name = "IT Security"
EOF
check "bigman policy check --skip-ownership passes before deployment" as_user bob bigman policy check /tmp/policy.toml --skip-ownership
install -D -o root -g root -m 0644 /tmp/policy.toml /etc/bigman/policy.toml
check "bigman policy check passes on the installed file" as_user bob bigman policy check /etc/bigman/policy.toml
sha=$(sha256sum /etc/bigman/policy.toml | cut -d' ' -f1)
policy_status() { as_user bob bigman --json policy status; }
check "bigmand put it in force" wait_for 10 in_force
st=$(policy_status)
check "bigman policy status: managed, with the file's SHA-256" test "$(json "(d['managed'], d['sha256'])" <<< "$st")" = "(True, '$sha')"
refused=$(as_user bob python3 /srv/client.py set-pref watch_downloads true)
check "a locked change is refused with its name" grep -q 'is set by your organization and cannot be changed here (checks.watch_downloads in /etc/bigman/policy.toml)' <<< "$refused"
cli=$(as_user bob bigman export set --journald off --apply 2>&1)
check "and from the command line" grep -q 'is set by your organization' <<< "$cli"
expect_error() { # WHAT ERROR: the status, the exit codes and check's verdict
  local st code
  sleep 2
  st=$(policy_status)
  code=$?
  check "$1: status says policy_error $2, not in force, exit 1" test "$(json "(d['error'], d['in_force'])" <<< "$st") $code" = "('$2', False) 1"
  info "$1: $(json "d.get('detail')" <<< "$st")"
  as_user bob bigman policy check /etc/bigman/policy.toml > /dev/null 2>&1
  check "$1: bigman policy check exits 2" test $? = 2
}
chmod 0664 /etc/bigman/policy.toml
expect_error "group-writable file" untrusted
chmod 0644 /etc/bigman/policy.toml
chown bob /etc/bigman/policy.toml
expect_error "file owned by bob" untrusted
chown root /etc/bigman/policy.toml
mv /etc/bigman/policy.toml /etc/bigman/real.toml && ln -s real.toml /etc/bigman/policy.toml
expect_error "symbolic link" symlink
rm /etc/bigman/policy.toml && mv /etc/bigman/real.toml /etc/bigman/policy.toml
chmod 0775 /etc/bigman
expect_error "group-writable /etc/bigman" untrusted
chmod 0755 /etc/bigman
check "back in force once fixed" wait_for 10 in_force

# ------------------------------------------------------------- 3: the journal
step "3. The journal sink and the real journald"
bob_uid=$(uid_of bob)
records() { journalctl -o json --no-pager SYSLOG_IDENTIFIER=bigman "$@"; }
check "bob's records reach the journal" wait_for 90 bash -c "journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _UID=$bob_uid BIGMAN_KIND=heartbeat | grep -q '\"managed\":true'"
records "_UID=$bob_uid" > /tmp/bob-records.json
info "kinds bob's bigmand wrote: $(python3 -c "import json,sys,collections; print(dict(collections.Counter(json.loads(l)['BIGMAN_KIND'] for l in open(sys.argv[1]))))" /tmp/bob-records.json)"
fields_ok() {
  python3 - "$1" "$bob_uid" << 'PY'
import json, sys
bad = []
for line in open(sys.argv[1]):
    e = json.loads(line)
    want = {'_EXE': '/usr/bin/bigmand', '_UID': sys.argv[2], 'SYSLOG_IDENTIFIER': 'bigman', 'BIGMAN_SCHEMA': 'bigman.event/1'}
    if any(e.get(k) != v for k, v in want.items()) or 'SYSLOG_PID' in e:
        bad.append({k: e.get(k) for k in list(want) + ['SYSLOG_PID']})
print(bad[:3])
sys.exit(1 if bad else 0)
PY
}
check "every record: _EXE=/usr/bin/bigmand, bob's _UID, SYSLOG_IDENTIFIER=bigman, no SYSLOG_PID" fields_ok /tmp/bob-records.json
as_user bob python3 /srv/client.py forge
sleep 1
forged=$(journalctl -o json --no-pager SYSLOG_IDENTIFIER=bigman _UID="$bob_uid" | grep '"forged' | json "d['_EXE']")
info "a forged entry from bob's python: _EXE=$forged"
check "the forged entry has another _EXE" test -n "$forged" -a "$forged" != /usr/bin/bigmand
check "and _EXE=/usr/bin/bigmand leaves it out" bash -c "! journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _EXE=/usr/bin/bigmand | grep -q forged"

db=/home/bob/.local/share/bigman/bigman.db
# Entries put straight into bob's store while his bigmand is stopped, so it
# sends them as a backlog when it starts.
backlog() { # COUNT SUMMARY_SQL
  ustl bob stop bigmand.service
  su bob -s /bin/sh -c "sqlite3 $db \"WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < $1)
    INSERT INTO events (at, source, key, rule, severity, summary, evidence, seen_before, first_at, link)
    SELECT strftime('%s','now'), 'listener', 'listener:test-' || abs(random()), NULL, 'info', $2, '', 0, strftime('%s','now'), NULL FROM n;\""
  ustl bob start bigmand.service
}
backlog 1 "'big ' || hex(zeroblob(35000))"
check "a 70,000-byte entry arrives" wait_for 30 bash -c "journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _UID=$bob_uid BIGMAN_KIND=event | grep -q '\"truncated\":true'"
size=$(journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _UID="$bob_uid" BIGMAN_KIND=event | grep '"truncated":true' | tail -1 | wc -c)
check "cut to at most 60,000 bytes ($((size - 1)) with the newline removed)" test $((size - 1)) -le 60000 -a $((size - 1)) -gt 59000
# The memfd path: with the send buffer capped below 60,000 bytes, journald's
# socket refuses the datagram (EMSGSIZE) and bigmand passes a sealed memfd.
if echo 4096 > /proc/sys/net/core/wmem_max 2> /dev/null; then
  refused=$(as_user bob python3 /srv/client.py too-big)
  check "with net.core.wmem_max=4096 a 60,000-byte datagram is refused" grep -q "refused 90" <<< "$refused"
  before=$(journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _UID="$bob_uid" BIGMAN_KIND=event | grep -c '"truncated":true')
  backlog 1 "'memfd ' || hex(zeroblob(35000))"
  check "the same size of record still arrives (through the memfd)" wait_for 30 bash -c "[[ \$(journalctl -q -o cat SYSLOG_IDENTIFIER=bigman _UID=$bob_uid BIGMAN_KIND=event | grep -c '\"truncated\":true') -gt $before ]]"
  echo 212992 > /proc/sys/net/core/wmem_max
else
  info "net.core.wmem_max cannot be changed here; the memfd path was not exercised"
fi

# Rate limiting. journald drops a service's messages past RateLimitBurst= in
# RateLimitIntervalSec=, scaled by free disk space; the sender is not told.
mkdir -p /etc/systemd/journald.conf.d
limit() {
  printf '[Journal]\nRateLimitIntervalSec=30s\nRateLimitBurst=%s\n' "$1" > /etc/systemd/journald.conf.d/50-bigman-test.conf
  systemctl restart systemd-journald
  sleep 1
}
burst() { # ACCOUNT COUNT: how many of COUNT entries sent at once from one service arrive
  local id
  id=burst-$RANDOM
  as_user "$1" python3 /srv/client.py burst "$id" "$2"
  sleep 2
  journalctl -q -o cat SYSLOG_IDENTIFIER="$id" | wc -l
}
limit 1000
kept=$(burst alice 20000)
factor=$(((kept + 500) / 1000))
((factor >= 1)) || factor=1
info "RateLimitBurst=1000: $kept of 20000 entries sent at once were kept (free-space factor $factor)"
check "journald drops what a service sends past its allowance" test "$kept" -lt 20000
# An allowance of about 8,000 in 30 s: above bigmand's pace (5,000), below a backlog of 20,000.
limit $(((8000 + factor - 1) / factor))
kept=$(burst alice 20000)
info "with about 8,000 allowed: $kept of 20000 sent at once were kept, which is what bigmand would lose without pacing"
arrived() { journalctl -q -o cat --since "$1" SYSLOG_IDENTIFIER=bigman _UID="$bob_uid" BIGMAN_KIND=event | grep -c "$2"; }
sleep 31
started=$(date +%s)
since=$(date '+%Y-%m-%d %H:%M:%S')
backlog 20000 "'Backlog entry ' || i"
wait_for 240 bash -c "[[ \$(journalctl -q -o cat --since '$since' SYSLOG_IDENTIFIER=bigman _UID=$bob_uid BIGMAN_KIND=event | grep -c 'Backlog entry') -ge 20000 ]]"
got=$(arrived "$since" 'Backlog entry')
info "bigmand sent a backlog of 20000 entries: $got arrived in $(($(date +%s) - started)) s"
check "all 20,000 arrived" test "$got" = 20000
# The allowance is per system unit: everything under bob's user manager
# (user@UID.service) shares it, bigmand and his other services alike.
shared() { # how many of a 3,000-entry backlog arrive while bob's other service logs 7,000
  local since
  # journald's 30 s window starts at the first entry after the last window
  # ended. bigmand stays stopped through the 31 s of quiet (backlog starts
  # it), so its own records (a heartbeat, the backlog's tail) cannot start a
  # window that ends in the middle of the burst and give each half a fresh
  # allowance; that is how Arch once kept all 10,000.
  ustl bob stop bigmand.service
  sleep 31
  since=$(date '+%Y-%m-%d %H:%M:%S')
  as_user bob python3 /srv/client.py burst other-service 7000
  backlog 3000 "'Shared entry ' || i"
  wait_for 40 bash -c "[[ \$(journalctl -q -o cat --since '$since' SYSLOG_IDENTIFIER=bigman _UID=$bob_uid BIGMAN_KIND=event | grep -c 'Shared entry') -ge 3000 ]]"
  arrived "$since" 'Shared entry'
}
got=$(shared)
info "while another of bob's services logged 7,000 entries, $got of bigmand's 3,000 arrived"
check "bob's other services and bigmand share one allowance" test "$got" -lt 3000
info "journald names the unit it limits: $(journalctl -q -o cat _COMM=systemd-journal | grep Suppressed | tail -1)"
# A limit in bigmand.service itself: journald counts the user manager, not it.
mkdir -p /etc/systemd/user/bigmand.service.d
printf '[Service]\nLogRateLimitIntervalSec=30s\nLogRateLimitBurst=200000\n' > /etc/systemd/user/bigmand.service.d/50-log-rate.conf
ustl bob daemon-reload
got=$(shared)
info "with LogRateLimitBurst=200000 in bigmand.service: $got of 3,000 arrived"
check "a limit in bigmand.service does not help" test "$got" -lt 3000
rm -r /etc/systemd/user/bigmand.service.d
ustl bob daemon-reload
# An administrator's remedy: a higher limit for every account's user manager.
mkdir -p /etc/systemd/system/user@.service.d
printf '[Service]\nLogRateLimitIntervalSec=30s\nLogRateLimitBurst=200000\n' > /etc/systemd/system/user@.service.d/50-bigman-log-rate.conf
systemctl daemon-reload
logout bob
login bob
wait_for 30 running bob
got=$(shared)
info "with LogRateLimitBurst=200000 for user@.service: $got of 3,000 arrived"
check "raising the limit for user@.service keeps them all" test "$got" = 3000
rm /etc/systemd/system/user@.service.d/50-bigman-log-rate.conf
systemctl daemon-reload
rm /etc/systemd/journald.conf.d/50-bigman-test.conf
systemctl restart systemd-journald

# ------------------------------------------------------------- 4: the file sink
step "4. The file sink from the policy, with %u and %h"
f=/home/bob/.local/state/bigman/export/bob.jsonl
check "bob's records go to $f" wait_for 10 test -s "$f"
check "it is bob's, mode 0600" test "$(stat -c '%U %a' "$f")" = "bob 600"
check "with a managed heartbeat or start" grep -q '"managed":true' "$f"
check "bigman export status: both sinks working, exit 0" as_user bob bigman export status
check "alice's to her own file" wait_for 70 test -s /home/alice/.local/state/bigman/export/alice.jsonl
rm -rf /etc/bigman

# ------------------------------------------------------------- 6: the receipt hook
step "6. The receipt-preview hook in real $fam transactions"
# A small package to install, built here.
dummy=''
case $fam in
  apt)
    mkdir -p /tmp/dummy/DEBIAN
    printf 'Package: bigman-test-dummy\nVersion: 1.0\nArchitecture: all\nMaintainer: test <test@test.invalid>\nDescription: test\n' > /tmp/dummy/DEBIAN/control
    dpkg-deb --build /tmp/dummy /tmp/bigman-test-dummy.deb > /dev/null && dummy=/tmp/bigman-test-dummy.deb
    tx_install() { apt-get install -y -qq "$dummy"; }
    tx_remove() { apt-get remove -y -qq bigman-test-dummy > /dev/null 2>&1; }
    ;;
  dnf)
    mkdir -p /tmp/rpm
    printf 'Name: bigman-test-dummy\nVersion: 1.0\nRelease: 1\nSummary: test\nLicense: MIT\nBuildArch: noarch\n%%description\ntest\n%%files\n' > /tmp/rpm/dummy.spec
    rpmbuild -bb --define "_topdir /tmp/rpm" /tmp/rpm/dummy.spec > /dev/null 2>&1 && dummy=$(ls /tmp/rpm/RPMS/noarch/*.rpm)
    tx_install() { dnf install -y -q --setopt=reposdir=/nonexistent "$dummy"; }
    tx_remove() { dnf remove -y -q bigman-test-dummy > /dev/null 2>&1; }
    ;;
  pacman)
    mkdir -p /tmp/pkg && printf 'pkgname=bigman-test-dummy\npkgver=1.0\npkgrel=1\narch=(any)\npackage() { :; }\n' > /tmp/pkg/PKGBUILD
    chown -R builder /tmp/pkg && su builder -c 'cd /tmp/pkg && makepkg --noconfirm' > /dev/null 2>&1 && dummy=$(ls /tmp/pkg/*.pkg.tar.zst)
    tx_install() { pacman -U --noconfirm "$dummy"; }
    tx_remove() { pacman -R --noconfirm bigman-test-dummy > /dev/null 2>&1; }
    ;;
esac
check "built a package to install" test -n "$dummy"
# Installed the way Setup does: the preview names the entry point's command
# line, and root runs it as pkexec would (PKEXEC_UID set), without polkit.
root_runs() { # USER ACTION_JSON: the preview's "Command line", run as root; prints the report
  local plan command
  plan=$(ask "$1" "{\"type\":\"preview\",\"action\":$2}")
  command=$(json "[f['value'] for f in d['value']['facts'] if f['label'] == 'Command line'][0]" <<< "$plan" 2> /dev/null)
  info "Setup's root command: $command"
  [[ $command == /usr/bin/pkexec\ /usr/libexec/bigman/bigman-admin\ * ]] || { echo "no entry-point command in: $plan"; return 1; }
  # shellcheck disable=SC2086 # the command line's words, as pkexec gets them
  env PKEXEC_UID="$(uid_of "$1")" ${command#/usr/bin/pkexec }
}
report=$(root_runs alice '{"kind":"receipt_hook","remove":false}')
check "the entry point added the hook" grep -Eq '"outcome": ?"done"' <<< "$report"
hook_path=$hook
# dnf's actions format writes the spaces of a shell command with a backslash.
check "the hook file is in place as Setup writes it" grep -q '/usr/bin/bigman.\{1,2\}receipt.\{1,2\}--preview' "$hook_path"
info "hook: $(tr '\n' ' ' < "$hook_path")"
transaction() { # WHAT EXPECT(0|fail) COMMAND...
  local what=$1 expect=$2 out code
  shift 2
  tx_remove
  local t0=$SECONDS
  out=$("$@" 2>&1)
  code=$?
  info "$what: exit $code after $((SECONDS - t0)) s; $(grep -i bigman <<< "$out" | grep -v 'bigman-test-dummy' | tr '\n' ' ' | cut -c1-300)"
  if [[ $expect == 0 ]]; then check "$what: the transaction went ahead" test $code = 0; else check "$what: the transaction was stopped" test $code != 0; fi
}
transaction "root, no account asked" 0 tx_install
# A bigman that cannot be run (deleted by hand, or not executable) must not
# stop transactions, the removal of Bigman's own package among them: the hook
# checks for it first.
bigman_mode=$(stat -c %a /usr/bin/bigman)
chmod a-x /usr/bin/bigman
transaction "the hook's /usr/bin/bigman is not executable" 0 tx_install
chmod "$bigman_mode" /usr/bin/bigman
transaction "root with HOME unset" 0 env -u HOME bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
transaction "a timer-like system service (no HOME, no login)" 0 systemd-run --wait --pipe --quiet --collect -- bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
ustl alice stop bigmand.service
transaction "alice's sudo, her bigmand not running" 0 as_user alice sudo -n bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
ustl alice start bigmand.service
wait_for 20 test -S /run/user/1000/bigman/bigmand.sock
decide() {
  : > /tmp/decision
  as_user alice python3 /srv/client.py decide "$1" 120 > /tmp/decision 2>&1 &
  decider=$!
  wait_for 10 grep -q subscribed /tmp/decision
}
decide continue
transaction "alice's sudo, Continue in her Bigman" 0 as_user alice sudo -n bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
wait "$decider"
info "decision: $(tail -1 /tmp/decision)"
check "alice's Bigman answered it" grep -q '"type": "done"' /tmp/decision
decide abort
transaction "alice's sudo, Abort in her Bigman" fail as_user alice sudo -n bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
wait "$decider"
info "decision: $(tail -1 /tmp/decision)"
check "alice's Bigman answered it" grep -q '"type": "done"' /tmp/decision
started=$(date +%s)
transaction "alice's sudo, nobody answers" 0 as_user alice sudo -n bash -c "$(declare -f tx_install); dummy=$dummy; tx_install"
info "it went ahead after $(($(date +%s) - started)) s"
tx_remove

# ------------------------------------------------------------- 7: the canary helper
step "7. The canary helper as root"
report=$(root_runs alice '{"kind":"canary_helper","remove":false}')
check "the entry point turned it on" grep -Eq '"outcome": ?"done"' <<< "$report"
check "the packaged unit is on" systemctl -q is-active $helper
info "unit: $(systemctl show -p ActiveState,SubState,MainPID,FragmentPath $helper | tr '\n' ' ')"
info "its log: $(journalctl -q -o cat -u $helper | tail -3 | tr '\n' ' ')"
# The unit is Type=simple: active as soon as the program starts, a moment before
# its socket exists.
wait_for 10 test -S /run/bigman-canary/helper.sock
check "the socket is there, mode 0666, in a root folder of mode 0755" test "$(stat -c '%a %U' /run/bigman-canary/helper.sock) $(stat -c '%a %U' /run/bigman-canary)" = "666 root 755 root"
touch /home/alice/decoy && chown alice /home/alice/decoy
touch /home/bob/secret && chown bob /home/bob/secret && chmod 0600 /home/bob/secret
own=$(as_user alice python3 /srv/client.py helper-watch /home/alice/decoy)
info "alice watches her own file: $own"
other=$(as_user alice python3 /srv/client.py helper-watch /home/bob/secret)
missing=$(as_user alice python3 /srv/client.py helper-watch /home/bob/no-such-file)
info "alice asks for bob's file: $other"
check "bob's file and a missing one get the same answer" test "$(sed 's#/home/bob/[a-z-]*##' <<< "$other")" = "$(sed 's#/home/bob/[a-z-]*##' <<< "$missing")"
check "and neither is watched" grep -q '"ids": \[\]' <<< "$other"
# A decoy on tmpfs (/srv/decoys), which fanotify can mark where overlayfs cannot.
mkdir -m 0700 /srv/decoys/alice && chown alice: /srv/decoys/alice
touch /srv/decoys/alice/decoy && chown alice /srv/decoys/alice/decoy
(sleep 3; cat /srv/decoys/alice/decoy) &
event=$(as_user alice python3 /srv/client.py helper-watch /srv/decoys/alice/decoy 8)
info "alice watches a decoy on tmpfs, root reads it: $(tr '\n' ' ' <<< "$event")"
# A closed connection gives its slot back within the helper's 0.5 s poll.
sleep 1
limit5=$(as_user alice python3 /srv/client.py helper-hold 4)
check "a fifth connection from one account is refused" grep -q 'Too many connections' <<< "$limit5"
sleep 1
idle=$(as_user alice python3 /srv/client.py helper-idle)
info "a connection that sends nothing: $idle"
check "is closed after about five seconds" grep -Eq 'closed after [4-7]\.' <<< "$idle"
nobody=$(setpriv --reuid=4242 --regid=4242 --clear-groups python3 /srv/client.py helper-first)
check "UID 4242, no account, gets no connection" grep -q 'UID 4242 is not an account on this computer' <<< "$nobody"
# Each lock is a new connection; the last one's slot comes back within 0.5 s.
lock() { sleep 1; as_user alice python3 /srv/client.py helper-lock; }
echo 'alice:not-a-real-password' | chpasswd
check "alice's password works before (not locked)" bash -c "getent shadow alice | awk -F: '\$2 !~ /^!/ {ok=1} END {exit !ok}'"
rm -rf /etc/bigman-canary
out=$(lock)
info "lock without an opt-in: $out"
check "locking is refused without root's opt-in" lacks '"ok": true' "$out"
mkdir -p /etc/bigman-canary && echo 1000 > /etc/bigman-canary/lock-uids
chmod 0664 /etc/bigman-canary/lock-uids
check "refused when the opt-in is group-writable" lacks '"ok": true' "$(lock)"
chmod 0644 /etc/bigman-canary/lock-uids && chown alice /etc/bigman-canary/lock-uids
check "refused when alice owns the opt-in" lacks '"ok": true' "$(lock)"
chown root /etc/bigman-canary/lock-uids
echo 1001 > /etc/bigman-canary/lock-uids
check "refused when the opt-in lists someone else" lacks '"ok": true' "$(lock)"
echo 1000 > /etc/bigman-canary/lock-uids
out=$(lock)
info "lock with root's opt-in: $out"
check "locked with root's opt-in" grep -q '"ok": true' <<< "$out"
check "alice's password is locked and the account expired" bash -c "getent shadow alice | awk -F: '\$2 ~ /^!/ && \$8 == 1 {ok=1} END {exit !ok}'"
info "alice's user manager after the lock: $(systemctl is-active user@1000.service)"
usermod --unlock --expiredate '' alice
root_runs alice '{"kind":"canary_helper","remove":true}' > /dev/null 2>&1
check "turned off" bash -c "! systemctl -q is-active $helper && ! systemctl -q is-enabled $helper"
check "turning it off removed the opt-in" test ! -e /etc/bigman-canary/lock-uids

# ------------------------------------------------------------- 5: final removal
step "5. Final removal: nothing left"
logout alice
# bob also runs Setup for a second profile (--state): Setup writes its own unit
# for that, which takes the place of the packaged one.
as_user bob mkdir -m 0700 -p /home/bob/profile2
as_user bob bigman --state /home/bob/profile2 services --apply > /tmp/own.txt 2>&1
check "Setup wrote bob's own unit for the other profile" grep -q -- '--state "/home/bob/profile2"' /home/bob/.config/systemd/user/bigmand.service
check "and it runs, once" wait_for 20 bash -c '[[ $(systemctl --user -M bob@ show -p FragmentPath --value bigmand.service) == /home/bob/.config/systemd/user/bigmand.service && $(pgrep -u bob -x bigmand | wc -l) == 1 ]]'
login_state=$(ask bob '{"type":"status"}' | json "d['value']['login']")
info "Setup's view for bob with his own unit and the global link: $login_state"
pkg_remove > /dev/null && pass "removed" || fail "removing"
check "removal stopped bob's own unit, which runs /usr/bin/bigmand" wait_for 20 bash -c '! pgrep -u bob -x bigmand > /dev/null'
check "and left bob's own unit file to him" test -f /home/bob/.config/systemd/user/bigmand.service
logout bob
login bob
sleep 3
check "at bob's next login his unit is skipped, not failing" test "$(ustl bob show -p ActiveState,ConditionResult --value bigmand.service | tr '\n' ' ')" = "inactive no "
info "bob's unit after removal: $(ustl bob show -p ActiveState,SubState,ConditionResult,NRestarts bigmand.service | tr '\n' ' ')"
logout bob
[[ $fam == apt ]] && apt-get purge -y -qq bigman > /dev/null 2>&1
systemctl --global disable bigmand.service > /dev/null 2>&1
unknown=$(journalctl -q -o cat | grep -E 'bigman[^ ]*\.(service|timer).*(Unknown key|Unknown section|Invalid|Failed to parse)' | sort -u)
info "what systemd said about Bigman's units: ${unknown:-nothing}"
check "systemd understood every line of every Bigman unit" test -z "$unknown"
left=$(leftovers)
info "files named bigman left: ${left:-none}"
check "no unit, link, hook, preset or program left" test -z "$left"
check "no bigmand running" bash -c '! pgrep -x bigmand > /dev/null'

# ------------------------------------------------------------- 8: the tarball as root
step "8. The release tarball's install.sh as root, then --uninstall"
tar_dir=$(mktemp -d /tmp/tarball-XXXX)
tar -xzf /dist/bigman-"$new_version"-x86_64-linux.tar.gz -C "$tar_dir"
# Debian computers installed long ago keep /usr/local root:staff 2775, and
# staff has no members: root may install there. With bob in staff, bob could
# replace what root writes, so it is refused and nothing is installed.
info "/usr/local as the image has it: $(stat -c '%U:%G %a' /usr/local /usr/local/bin /usr/local/share | tr '\n' ' ')"
made_staff=false
getent group staff > /dev/null || { groupadd -r staff && made_staff=true; }
chown root:staff /usr/local && chmod 2775 /usr/local
usermod -aG staff bob
"$tar_dir/bigman-$new_version/install.sh" /usr/local > /tmp/tarball.txt 2>&1
code=$?
check "with bob in staff, /usr/local root:staff 2775 is refused" bash -c "[[ $code == 2 ]] && grep -q 'only root can change' /tmp/tarball.txt"
check "and nothing was installed" test ! -e /usr/local/bin/bigman -a ! -e /usr/libexec/bigman/bigman-admin
gpasswd -d bob staff > /dev/null
info "installing into /usr/local $(stat -c '%U:%G %a' /usr/local), group $(getent group staff)"
"$tar_dir/bigman-$new_version/install.sh" /usr/local > /tmp/tarball.txt 2>&1 && pass "sudo ./install.sh /usr/local" || fail "sudo ./install.sh /usr/local: $(cat /tmp/tarball.txt)"
check "it installed /usr/libexec/bigman/bigman-admin, root:root 755" test "$(stat -c '%U:%G %a' /usr/libexec/bigman/bigman-admin 2> /dev/null)" = "root:root 755"
check "and the polkit policy the entry point prints" bash -c 'cmp -s <(/usr/libexec/bigman/bigman-admin --policy) /usr/share/polkit-1/actions/org.bigman.admin.policy'
# What a released Bigman from before the packages shipped the helper set up as
# root for reader identification: a copy of the helper and a unit naming it.
# --uninstall as root must not leave that root service behind.
old_copy=/usr/local/libexec/bigman/bigman-canary-helper
mkdir -p /usr/local/libexec/bigman /etc/bigman-canary
cp /usr/local/bin/bigman-canary-helper "$old_copy"
printf '[Unit]\nDescription=Bigman canary reader identification\n\n[Service]\nExecStart=%s\nRuntimeDirectory=bigman-canary\n\n[Install]\nWantedBy=multi-user.target\n' "$old_copy" > /etc/systemd/system/$helper
echo 1000 > /etc/bigman-canary/lock-uids
systemctl daemon-reload
systemctl enable --now $helper > /dev/null 2>&1
info "an earlier version's own helper before --uninstall: $(systemctl is-enabled $helper 2>&1), $(systemctl is-active $helper 2>&1)"
"$tar_dir/bigman-$new_version/install.sh" --uninstall /usr/local > /tmp/tarball.txt 2>&1 && pass "sudo ./install.sh --uninstall /usr/local" || fail "--uninstall: $(cat /tmp/tarball.txt)"
check "--uninstall turned the earlier version's helper off" bash -c "! systemctl -q is-active $helper && ! systemctl -q is-enabled $helper"
check "and removed its unit, its copy and root's account-locking opt-in" test ! -e /etc/systemd/system/$helper -a ! -e /usr/local/libexec/bigman -a ! -e /etc/bigman-canary
rm -rf "$tar_dir"
chown root:root /usr/local && chmod 00755 /usr/local
$made_staff && groupdel staff
left=$(leftovers)
info "files named bigman left: ${left:-none}"
check "--uninstall left no program, entry point or policy" test -z "$left"

echo
echo "$failures failed"
exit "$failures"
