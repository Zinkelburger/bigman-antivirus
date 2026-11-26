#!/usr/bin/env bash
# Installs Bigman from this release tarball: bigman (CLI), bigmand (background
# service), bigman-app (desktop app) and bigman-canary-helper, with an
# application-menu entry.
#   ./install.sh                 under ~/.local, for you only
#   sudo ./install.sh /usr/local for every user
#   ./install.sh --uninstall [PREFIX]
# bigman-canary-helper is the root service behind reader identification for
# canaries. Bigman turns that on only from its .deb, .rpm or Arch package,
# which installs the helper and its unit as system files; the copy this script
# installs is never run as root, under any prefix (the Arch package is built
# from this tarball, which is why it is here).
# As root it also installs the administrator entry point and its polkit policy
# at the fixed paths the policy names, whatever the prefix (unless a package
# already put them there). Installs nothing else and starts nothing. Needs WebKitGTK 4.1 (webkit2gtk-4.1 on
# Arch and Fedora, libwebkit2gtk-4.1-0 on Debian and Ubuntu) for the desktop app.
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
uninstall=false
if [[ ${1:-} == --uninstall ]]; then uninstall=true; shift; fi
prefix="${1:-$HOME/.local}"
if [[ $prefix != /* || $prefix == *$'\n'* || $prefix == *$'\r'* || $prefix == *'%'* || $prefix == *'"'* || $prefix == *'`'* || $prefix == *'$'* || $prefix == *'\'* ]]; then
  echo 'Use an absolute installation prefix without desktop-file metacharacters.' >&2
  exit 2
fi
# As root, every folder of the prefix that exists must be root's and closed to
# group and others: in a folder another account can change (sudo -E keeps
# your HOME, so the default prefix is yours), root would follow that
# account's links when it writes, chmods or deletes files there. A folder
# its group can change passes only when no account but root can use that
# group: Debian computers installed long ago keep /usr/local root:staff 2775,
# and staff has no members there.
only_root_uses_group() {
  local members name
  IFS=: read -r name _ _ members < <(getent group "$1") && [[ -n $name ]] || return 1
  IFS=, read -ra members <<< "$members"
  for name in "${members[@]}"; do [[ $name == root ]] || return 1; done
  # Nor is it any other account's primary group.
  ! getent passwd | awk -F: -v gid="$1" '$4 == gid && $3 != 0 { found = 1 } END { exit !found }'
}
if [[ $(id -u) == 0 ]]; then
  part=$prefix
  while :; do
    if [[ -e $part ]]; then
      read -r owner group mode < <(stat -L -c '%u %g %a' -- "$part")
      if [[ $owner != 0 ]] || (((8#$mode & 8#002) != 0)) ||
        { (((8#$mode & 8#020) != 0)) && ! only_root_uses_group "$group"; }; then
        echo "As root, install into a folder only root can change, such as /usr/local: $part is not." >&2
        exit 2
      fi
    fi
    [[ $part == / ]] && break
    part=$(dirname -- "$part")
  done
fi
sizes=(32x32 128x128 256x256 512x512)
admin=/usr/libexec/bigman/bigman-admin
policy=/usr/share/polkit-1/actions/org.bigman.admin.policy
from_package() {
  { command -v dpkg && dpkg -S "$1"; } > /dev/null 2>&1 || { command -v rpm && rpm -qf "$1"; } > /dev/null 2>&1 ||
    { command -v pacman && pacman -Qo "$1"; } > /dev/null 2>&1
}
if $uninstall; then
  if [[ $(id -u) == 0 ]]; then
    # What Bigman set up as root: a reader-identification helper of its own and
    # receipt-preview hooks that call this prefix's programs. Released versions
    # before the packages shipped the helper copied it to
    # /usr/local/libexec/bigman, whatever the prefix, with a unit of their own
    # naming that copy (packaging/linux/postinst moves the same one onto the
    # packaged unit). That root service would keep running the old copy after
    # this uninstall, so it is turned off and deleted with what it used. A
    # unit that runs anything else, or a mask, is left alone.
    unit=/etc/systemd/system/bigman-canary-helper.service
    old_copy=/usr/local/libexec/bigman/bigman-canary-helper
    if [[ -f $unit && ! -L $unit ]] && { grep -qxF "ExecStart=$old_copy" "$unit" ||
      grep -qxF "ExecStart=$prefix/bin/bigman-canary-helper" "$unit"; }; then
      systemctl disable --now bigman-canary-helper.service >/dev/null 2>&1 || true
      rm -f "$unit" "$old_copy" /etc/bigman-canary/lock-uids
      rmdir /usr/local/libexec/bigman /etc/bigman-canary 2> /dev/null || true
      systemctl daemon-reload || true
      echo "Turned off and removed the reader-identification helper an earlier Bigman set up as root."
    fi
    for hook in /etc/dnf/libdnf5-plugins/actions.d/bigman-preview.actions /etc/apt/apt.conf.d/80bigman-preview \
      /etc/pacman.d/hooks/bigman-preview.hook; do
      if [[ -f $hook ]] && grep -qF "$prefix/bin/bigman receipt" "$hook"; then rm -f "$hook"; fi
    done
    # The entry point and its policy, unless they belong to a package.
    for file in "$admin" "$policy"; do
      if [[ -f $file ]] && ! from_package "$file"; then rm -f "$file"; fi
    done
    rmdir /usr/libexec/bigman 2> /dev/null || true
    # Settings an administrator applied from Bigman's Hardening are the
    # computer's configuration now: they are not deleted. Say which are there
    # and how to undo each by hand (packaging/linux/prerm says the same).
    kept=no
    for file in /etc/sysctl.d/90-bigman-*.conf /etc/systemd/resolved.conf.d/90-bigman-llmnr.conf; do
      [[ -f $file ]] || continue
      if [[ $kept == no ]]; then
        echo "Settings an administrator applied from Bigman's Hardening are not removed. These files stay, and stay in force:"
        kept=yes
      fi
      echo "  $file"
    done
    if [[ $kept == yes ]]; then
      echo "To undo one, delete its file. A kernel setting (a file in /etc/sysctl.d) keeps its value until the next restart, or until you run 'sysctl -w KEY=0' with the key the file named. For 90-bigman-llmnr.conf, also run 'systemctl restart systemd-resolved'."
    fi
  fi
  rm -f "$prefix/bin/bigman" "$prefix/bin/bigmand" "$prefix/bin/bigman-app" "$prefix/bin/bigman-canary-helper" \
    "$prefix/share/applications/bigman-app.desktop"
  for size in "${sizes[@]}"; do rm -f "$prefix/share/icons/hicolor/$size/apps/bigman-app.png"; done
  echo "Removed Bigman's programs from $prefix. Your settings and reports in ~/.local/share/bigman are kept."
  exit 0
fi
for bin in bigman bigmand bigman-app bigman-canary-helper; do
  install -Dm755 "$here/bin/$bin" "$prefix/bin/$bin"
done
# The administrator entry point that changes approved by an administrator go through, at the path its
# polkit policy names. Without it (a personal install), a change of one command
# runs through pkexec and polkit's generic dialog, and one of several steps is
# shown as commands to run with sudo.
if [[ $(id -u) == 0 ]]; then
  for pair in "libexec/bigman/bigman-admin:$admin:755" "share/polkit-1/actions/org.bigman.admin.policy:$policy:644"; do
    IFS=: read -r src dest mode <<< "$pair"
    if [[ -e $dest ]] && from_package "$dest"; then
      echo "Kept $dest, which a package installed."
    else
      install -Dm"$mode" -o root -g root "$here/$src" "$dest"
    fi
  done
fi
for size in "${sizes[@]}"; do
  install -Dm644 "$here/share/icons/hicolor/$size/apps/bigman-app.png" \
    "$prefix/share/icons/hicolor/$size/apps/bigman-app.png"
done
# An absolute Exec line, since the prefix's bin folder may not be on the menu's PATH.
mkdir -p "$prefix/share/applications"
sed "s|^Exec=.*|Exec=\"$prefix/bin/bigman-app\"|" "$here/share/applications/bigman-app.desktop" \
  > "$prefix/share/applications/bigman-app.desktop"
chmod 644 "$prefix/share/applications/bigman-app.desktop"
printf 'Installed %s/bin/bigman, bigmand and bigman-app. Launch Bigman from your applications menu.\n' "$prefix"
