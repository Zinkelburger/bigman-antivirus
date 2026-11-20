#!/usr/bin/env bash
# Installs Bigman from this release tarball: bigman (CLI), bigmand (background
# service), bigman-app (desktop app) and bigman-canary-helper (only used if you
# turn on reader identification for canaries), with an application-menu entry.
#   ./install.sh                 under ~/.local, for you only
#   sudo ./install.sh /usr/local for every user
#   ./install.sh --uninstall [PREFIX]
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
sizes=(32x32 128x128 256x256 512x512)
admin=/usr/libexec/bigman/bigman-admin
policy=/usr/share/polkit-1/actions/org.bigman.admin.policy
from_package() {
  { command -v dpkg && dpkg -S "$1"; } > /dev/null 2>&1 || { command -v rpm && rpm -qf "$1"; } > /dev/null 2>&1 ||
    { command -v pacman && pacman -Qo "$1"; } > /dev/null 2>&1
}
if $uninstall; then
  if [[ $(id -u) == 0 ]]; then
    # What Bigman set up as root for this prefix: the reader-identification unit
    # and receipt-preview hooks that call these programs.
    unit=/etc/systemd/system/bigman-canary-helper.service
    if [[ -f $unit ]] && grep -qxF "ExecStart=$prefix/bin/bigman-canary-helper" "$unit"; then
      systemctl disable --now bigman-canary-helper.service >/dev/null 2>&1 || true
      rm -f "$unit"
      systemctl daemon-reload || true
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
# The administrator entry point every root change goes through, at the path its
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
