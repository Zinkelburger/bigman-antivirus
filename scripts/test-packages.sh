#!/usr/bin/env bash
# Installs a built package inside a fresh distribution container and checks that the
# programs run (scripts/test-root-paths.sh goes further, with systemd and real root).
# Run as root in the container, from the repository root, after scripts/build-packages.sh:
#   podman run --rm -v "$PWD:/src:ro" -w /src fedora:44 scripts/test-packages.sh
# Picks the .deb (apt), the .rpm (dnf) or the PKGBUILD (pacman, built with makepkg
# from the local tarball) by which package manager the container has.
set -euo pipefail
# So it refuses to run anywhere else, before anything: it installs and removes
# packages as root and writes a hook into the package manager's configuration.
# Podman marks a container with /run/.containerenv, Docker (the release
# workflow's job containers) with /.dockerenv, and systemd as PID 1 in one
# writes /run/systemd/container.
if [[ ! -e /run/.containerenv && ! -e /.dockerenv && ! -e /run/systemd/container ]]; then
  echo 'REFUSED: scripts/test-packages.sh installs and removes packages, so it runs only inside a container (see the comment at its top). Nothing was run.' >&2
  exit 2
fi
dist="$(cd -- "${1:-dist}" && pwd)"
fixture="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../tests/golden/inputs" && pwd)/installer.sh"
version="$(sed -n 's/^pkgver=//p' "$dist/PKGBUILD")"
fail() { echo "FAIL: $*" >&2; exit 1; }

(cd "$dist" && sha256sum -c SHA256SUMS)
if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq "$dist/bigman_${version}_amd64.deb" >/dev/null
elif command -v dnf >/dev/null; then
  dnf install -y -q "$dist/bigman-${version}-1.x86_64.rpm"
elif command -v pacman >/dev/null; then
  # The archlinux image's pacman.conf leaves out /usr/share/doc, where the package
  # puts the policy example; a computer's does not (test-root-paths.sh does the same).
  sed -i '/^NoExtract *= *usr\/share\/gtk-doc/d' /etc/pacman.conf
  pacman -Syu --noconfirm --needed -q base-devel >/dev/null
  id builder >/dev/null 2>&1 || useradd -m builder
  build="$(mktemp -d)"
  cp "$dist/PKGBUILD" "$dist/bigman-bin.install" "$dist/bigman-${version}-x86_64-linux.tar.gz" "$build/"
  # The release is not published yet: point the source at the local tarball.
  sed -i "s|^source=.*|source=(\"bigman-\$pkgver-x86_64-linux.tar.gz\")|" "$build/PKGBUILD"
  chown -R builder "$build"
  su builder -c "cd '$build' && makepkg --nodeps --noconfirm" >/dev/null
  pacman -U --noconfirm "$build"/bigman-bin-"$version"-*.pkg.tar.zst >/dev/null
else
  fail 'no apt-get, dnf or pacman in this container'
fi

for bin in bigman bigmand bigman-app bigman-canary-helper; do
  [[ -x /usr/bin/$bin ]] || fail "/usr/bin/$bin is missing"
done
[[ -f /usr/share/applications/bigman-app.desktop ]] || fail 'the bigman-app.desktop menu entry is missing'
# The policy example is documentation: a package never creates /etc/bigman, whose
# owner and mode decide whether an administrator's policy is trusted.
[[ -f /usr/share/doc/bigman/policy.example.toml ]] || fail 'the policy example is missing from /usr/share/doc/bigman'
[[ ! -e /etc/bigman ]] || fail 'installing the package created /etc/bigman'
unit=/usr/lib/systemd/system/bigman-canary-helper.service
grep -qx 'ExecStart=/usr/bin/bigman-canary-helper' "$unit" || fail "$unit is missing or runs another program"
# Installed disabled: nothing runs as root until reader identification is turned on.
[[ ! -e /etc/systemd/system/multi-user.target.wants/bigman-canary-helper.service ]] || fail 'the helper was enabled at install'
# The server's hourly brief, also disabled.
for unit in bigman-brief.service bigman-brief.timer; do
  [[ -f /usr/lib/systemd/system/$unit ]] || fail "/usr/lib/systemd/system/$unit is missing"
done
[[ ! -e /etc/systemd/system/timers.target.wants/bigman-brief.timer ]] || fail 'the brief timer was enabled at install'
# The user units an administrator can turn on for every account, also disabled.
for unit in bigmand.service bigman-update.service bigman-update.timer; do
  [[ -f /usr/lib/systemd/user/$unit ]] || fail "/usr/lib/systemd/user/$unit is missing"
done
grep -qx 'ExecStart=/usr/bin/bigmand' /usr/lib/systemd/user/bigmand.service || fail 'bigmand.service runs another program'
# The administrator entry point, at the path its polkit policy names.
[[ -x /usr/libexec/bigman/bigman-admin ]] || fail '/usr/libexec/bigman/bigman-admin is missing'
grep -q '<annotate key="org.freedesktop.policykit.exec.path">/usr/libexec/bigman/bigman-admin</annotate>' /usr/share/polkit-1/actions/org.bigman.admin.policy \
  || fail 'the polkit policy is missing or names another path'
[[ ! -e /etc/systemd/user/default.target.wants/bigmand.service ]] || fail 'bigmand.service was enabled for every account at install'
[[ ! -e /etc/xdg/autostart/bigman-app.desktop ]] || fail 'installing added an autostart entry'
bigman --version | grep -qF "$version" || fail "bigman --version does not say $version"
bigmand --version | grep -qF "$version" || fail "bigmand --version does not say $version"
# Every library the desktop app links must come with the package's dependencies.
if ldd /usr/bin/bigman-app | grep 'not found'; then fail 'bigman-app has unresolved libraries'; fi

home="$(mktemp -d)"
export HOME="$home" XDG_RUNTIME_DIR="$home/run"
mkdir -m 700 "$XDG_RUNTIME_DIR"
set +e
out="$(bigman --state "$home/state" inspect "$fixture")"
code=$?
set -e
[[ $code == 2 && $out == *'Installer inspection'* ]] || fail "bigman inspect gave exit $code: $out"
# The daemon starts and keeps running.
mkdir -m 700 "$home/daemon"
bigmand --state "$home/daemon" & pid=$!
sleep 3
kill -0 "$pid" 2>/dev/null || fail 'bigmand exited at startup'
kill "$pid"
wait "$pid" 2>/dev/null || true
# Removing the package deletes the receipt-preview hook that calls /usr/bin/bigman,
# which would otherwise stop every later transaction.
if command -v apt-get >/dev/null; then
  hook=/etc/apt/apt.conf.d/80bigman-preview
  printf 'DPkg::Pre-Install-Pkgs { "/usr/bin/bigman receipt --preview --manager apt"; };\n' > "$hook"
  apt-get remove -y -qq bigman >/dev/null
elif command -v dnf >/dev/null; then
  hook=/etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions
  mkdir -p "${hook%/*}"
  printf 'pre_transaction:::raise_error=1:/usr/bin/bigman receipt --preview --manager dnf\n' > "$hook"
  dnf remove -y -q bigman
else
  hook=/etc/pacman.d/hooks/bigman-preview.hook
  mkdir -p "${hook%/*}"
  printf '[Action]\nExec = /usr/bin/bigman receipt --preview --manager pacman\n' > "$hook"
  pacman -R --noconfirm bigman-bin >/dev/null
fi
[[ ! -e /usr/bin/bigman ]] || fail 'removing the package left /usr/bin/bigman'
[[ ! -e /usr/lib/systemd/user/bigmand.service ]] || fail 'removing the package left bigmand.service'
[[ ! -e /usr/libexec/bigman/bigman-admin && ! -e /usr/share/polkit-1/actions/org.bigman.admin.policy ]] || fail 'removing the package left bigman-admin or its polkit policy'
[[ ! -e $hook ]] || fail "removing the package left $hook, which calls the removed /usr/bin/bigman"
echo "PASS: bigman $version installs, runs and uninstalls cleanly on $(. /etc/os-release && echo "$PRETTY_NAME")"
