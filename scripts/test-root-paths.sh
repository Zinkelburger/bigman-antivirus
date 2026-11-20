#!/usr/bin/env bash
# Checks, as real root, what Bigman does as root or for every account: the
# packages' maintainer scripts and units, an administrator's policy file and
# user-unit enablement, the journal and file sinks, the receipt hook in real
# package transactions and the canary helper's service. Each distribution runs
# in its own rootless Podman container with systemd as PID 1, a system journal,
# a login session for an ordinary account and no network; nothing on the host
# changes. scripts/test-root-paths-inside.sh is what runs in each container.
#
#   scripts/test-root-paths.sh [--old OLD_DIST] [--keep] [--clean] DIST [DISTRO...]
#
# DIST and OLD_DIST are folders scripts/build-packages.sh wrote (dist/). With
# --old, each run starts from the older packages and upgrades. DISTRO is any of
# debian12 ubuntu2204 ubuntu2404 fedora44 arch (all by default). Images are
# named bigman-pkgtest-DISTRO and kept for the next run; --clean removes them
# afterwards. --keep leaves each container running for a look
# (podman exec -it bigman-pkgtest-DISTRO-run bash). Logs go to
# $BIGMAN_ROOT_TEST_LOGS (default ./root-test-logs), one per distribution.
# Exit status: 0 when every distribution passed.
set -euo pipefail
# PODMAN="sudo podman" for rootful Podman (as CI does).
read -ra podman <<< "${PODMAN:-podman}"
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
old='' keep=false clean=false
while [[ ${1:-} == --* ]]; do
  case $1 in
    --old) old="$(cd -- "$2" && pwd)"; shift 2 ;;
    --keep) keep=true; shift ;;
    --clean) clean=true; shift ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
dist="$(cd -- "${1:?usage: $0 [--old OLD_DIST] [--keep] [--clean] DIST [DISTRO...]}" && pwd)"
shift
distros=("$@")
((${#distros[@]})) || distros=(debian12 ubuntu2204 ubuntu2404 fedora44 arch)
logs="$(mkdir -p "${BIGMAN_ROOT_TEST_LOGS:-root-test-logs}" && cd "${BIGMAN_ROOT_TEST_LOGS:-root-test-logs}" && pwd)"

# What each image adds to the distribution: systemd as init, logind sessions
# (machinectl), polkit's pkexec and text agent with expect to answer it, sudo,
# sqlite3 to prepare a store, the desktop
# app's libraries (so installing works offline), tools to build a small package
# for the receipt-hook transactions, and two ordinary accounts.
containerfile() {
  local apt='systemd systemd-sysv systemd-container dbus dbus-user-session pkexec sqlite3 procps python3 expect libwebkit2gtk-4.1-0 libgtk-3-0 libayatana-appindicator3-1 ca-certificates'
  case $1 in
    debian12 | ubuntu2204 | ubuntu2404)
      local base=${1/debian12/debian:12}
      base=${base/ubuntu2204/ubuntu:22.04}
      base=${base/ubuntu2404/ubuntu:24.04}
      # Ubuntu 22.04 has pkexec in policykit-1; 24.04 has an account "ubuntu" with UID 1000.
      [[ $1 == ubuntu2204 ]] && apt=${apt/ pkexec / policykit-1 }
      cat <<EOF
FROM docker.io/library/$base
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends $apt >/dev/null && rm -rf /var/lib/apt/lists/*
RUN $([[ $1 == ubuntu2404 ]] && echo '(userdel -r ubuntu 2>/dev/null || true) && ')useradd -m -u 1000 alice && useradd -m -u 1001 bob
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends sudo >/dev/null && rm -rf /var/lib/apt/lists/*
EOF
      ;;
    fedora44)
      cat <<'EOF'
FROM registry.fedoraproject.org/fedora:44
RUN dnf install -y -q systemd systemd-container polkit dbus-broker sqlite procps-ng util-linux webkit2gtk4.1 libappindicator-gtk3 python3 findutils expect && dnf clean all
RUN useradd -m -u 1000 alice && useradd -m -u 1001 bob
RUN dnf install -y -q sudo rpm-build libdnf5-plugin-actions libayatana-appindicator-gtk3 && dnf clean all
EOF
      ;;
    arch)
      cat <<'EOF'
FROM docker.io/library/archlinux:latest
RUN pacman -Syu --noconfirm --needed -q base-devel polkit sqlite procps-ng python expect webkit2gtk-4.1 gtk3 libsoup3 >/dev/null && pacman -Scc --noconfirm >/dev/null
RUN useradd -m -u 1000 alice && useradd -m -u 1001 bob && useradd -m builder
# The image leaves out /usr/share/doc, where the package puts the policy
# example, and ships no machine ID, without which dbus-broker and machined do
# not start ("Package not installed"); a computer has both.
RUN sed -i '/^NoExtract *= *usr\/share\/gtk-doc/d' /etc/pacman.conf && systemd-machine-id-setup >/dev/null
EOF
      ;;
    *) echo "unknown distribution $1" >&2; return 2 ;;
  esac
  # alice may use sudo, so a transaction can be hers (SUDO_UID), as on a laptop.
  echo "RUN echo 'alice ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/alice && chmod 0440 /etc/sudoers.d/alice"
  echo 'CMD ["/usr/lib/systemd/systemd"]'
}

failed=()
for d in "${distros[@]}"; do
  image=bigman-pkgtest-$d name=bigman-pkgtest-$d-run log="$logs/$d.log"
  start=$(date +%s)
  if ! "${podman[@]}" image exists "$image" || [[ -n ${BIGMAN_ROOT_TEST_REBUILD:-} ]]; then
    containerfile "$d" | "${podman[@]}" build -q -t "$image" -f - "$here" > /dev/null
  fi
  "${podman[@]}" rm -f "$name" > /dev/null 2>&1 || true
  mounts=(-v "$dist:/dist:ro" -v "$here:/scripts:ro")
  [[ -n $old ]] && mounts+=(-v "$old:/old:ro")
  # No network: the packages' dependencies are in the image, and bigmand's
  # advisory download simply fails. No published ports. CAP_SYS_PTRACE, which
  # journald has on a computer, lets it read a sender's /proc/PID/exe for _EXE;
  # a tmpfs gives the canary helper a filesystem fanotify can mark.
  # CAP_SYS_ADMIN, only within the container's user namespace, which systemd
  # has on a computer too: without it systemd cannot start polkit 121 and later
  # as its polkitd user (Fedora 44, Ubuntu 24.04, Arch), and step 1 needs polkit.
  "${podman[@]}" run -d --name "$name" --systemd=always --network none --hostname "bigman-$d" \
    --cap-add SYS_PTRACE,SYS_ADMIN --tmpfs /srv/decoys:rw,mode=0755 \
    --security-opt label=disable "${mounts[@]}" "$image" > /dev/null
  set +e
  "${podman[@]}" exec "$name" bash /scripts/test-root-paths-inside.sh > "$log" 2>&1
  code=$?
  set -e
  echo "$d: exit $code in $(($(date +%s) - start)) s; $(grep -c '^PASS' "$log") passed, $(grep -c '^FAIL' "$log") failed; log $log"
  ((code == 0)) || failed+=("$d")
  $keep || "${podman[@]}" rm -f "$name" > /dev/null
  $clean && "${podman[@]}" rmi -f "$image" > /dev/null
done
if ((${#failed[@]})); then
  echo "FAILED: ${failed[*]}"
  exit 1
fi
echo "PASS: every distribution"
