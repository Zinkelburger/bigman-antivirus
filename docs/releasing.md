# Releasing

A release is a tag `vX.Y.Z` on `main`. Pushing it runs [`.github/workflows/release.yml`](../.github/workflows/release.yml), which:

1. runs every check in `check.yml` (the release cannot publish if one fails);
2. builds the packages with [`scripts/build-packages.sh`](../scripts/build-packages.sh) in an Ubuntu 22.04 container, so the programs need glibc 2.35 or newer;
3. installs them on Ubuntu 22.04, 24.04 and 26.04, Debian 12 and 13, Fedora 43 and 44, and Arch with [`scripts/test-packages.sh`](../scripts/test-packages.sh), which checks that the four programs in `/usr/bin`, `bigman-admin` with its polkit policy, the helper's disabled unit, the user units, the menu entry and every library are there, that `bigman inspect` works, that `bigmand` starts, and that removing the package deletes a receipt-preview hook that calls `/usr/bin/bigman`; and runs [`scripts/test-root-paths.sh`](../scripts/test-root-paths.sh) (below) on each distribution it covers;
4. creates a **draft** release with the files below and signed build provenance.

| File | For |
|---|---|
| `bigman_X.Y.Z_amd64.deb` | Debian, Ubuntu |
| `bigman-X.Y.Z-1.x86_64.rpm` | Fedora, RHEL-family |
| `bigman-X.Y.Z-x86_64-linux.tar.gz` | anything else: `./install.sh` under `~/.local`, or `sudo ./install.sh /usr/local` |
| `PKGBUILD`, `bigman-bin.install` | Arch: the AUR package `bigman-bin`, built from the tarball |
| `bigman-extension-X.Y.Z.zip` | the browser extension: load it unpacked or upload it to the Chrome Web Store, or have addons.mozilla.org sign it for Firefox |
| `SHA256SUMS` | checksums of all of the above |

Each package installs `/usr/bin/bigman`, `/usr/bin/bigmand`, `/usr/bin/bigman-app`, `/usr/bin/bigman-canary-helper` with its unit `/usr/lib/systemd/system/bigman-canary-helper.service` (the optional root service for canary reader identification; installed disabled, it runs only after you turn that on), the administrator entry point `/usr/libexec/bigman/bigman-admin` with its polkit actions `/usr/share/polkit-1/actions/org.bigman.admin.policy` (every change Bigman makes as root goes through it; see [organizations.md](organizations.md#what-an-administrator-approves)), the server's hourly brief `/usr/lib/systemd/system/bigman-brief.service` and `bigman-brief.timer` (installed disabled, [servers.md](servers.md)), the user units `/usr/lib/systemd/user/bigmand.service`, `bigman-update.service` and `bigman-update.timer` with the preset `/usr/lib/systemd/user-preset/90-bigman.preset` that keeps them off (an administrator turns them on for every account, [organizations.md](organizations.md#rolling-bigman-out)), the package scripts from `packaging/linux` (on first install they apply presets to the user units; after an upgrade they restart a helper that is on and each running `bigmand.service` that runs `/usr/bin/bigmand`; before removal they turn the user units off for every account, turn the helper off and delete Bigman's receipt-preview hooks), `bigman-app.desktop` (named after the window's application ID so Wayland desktops show its icon) the icons, and in `/usr/share/doc/bigman` an example organization policy, `policy.example.toml`, and an example autostart entry for the tray icon, `bigman-app-autostart.desktop` (no package creates `/etc/bigman` or an autostart entry; see [organizations.md](organizations.md)). Nothing starts at install; the app's Setup tab turns on the packaged user units for its account, or writes its own for a copy that is not the package's.

There is no AppImage: Setup writes the daemon's path into systemd units and browser host manifests, and an AppImage's path changes every time it runs.

## Steps

1. Make sure `main` is green in Actions.
2. Rehearse: **Actions → release → Run workflow** on `main`. Everything except publishing runs; the built files are under the run's artifacts. Install one by hand if you want to look at it.
3. Set the version, commit and tag:
   ```sh
   python3 scripts/version.py set 1.0.0     # Cargo.toml, Cargo.lock, tauri.conf.json, package.json files, extension manifest, export sample records
   git commit -am 'Release 1.0.0'
   git tag -a v1.0.0 -m 'Bigman 1.0.0'
   git push origin main v1.0.0
   ```
   Versions are plain `X.Y.Z`: Chrome's manifest takes only numbers, rpm forbids `-` in a version, and dpkg would sort `1.0.0-rc.1` after `1.0.0`. CI fails if any file disagrees with `Cargo.toml` (`python3 scripts/version.py check`), and the release fails if the tag does not match.
4. When the workflow finishes, open the draft under **Releases**, write the notes (what changed, anything users must do), and publish.
5. Arch: copy the release's `PKGBUILD` and `bigman-bin.install` into the `bigman-bin` AUR repository, run `makepkg --printsrcinfo > .SRCINFO`, commit and push. The first time, create an AUR account with an SSH key and push to `ssh://aur@aur.archlinux.org/bigman-bin.git`.
6. Chrome Web Store (optional): upload `bigman-extension-X.Y.Z.zip` from the developer dashboard.
7. Firefox (optional): upload the same zip to addons.mozilla.org as an unlisted (self-distributed) version, or run `npx web-ext sign --channel unlisted` with the account's API keys, and attach the signed `.xpi` to the release. The add-on ID is fixed in `manifest.json`; keep it, or installed copies stop updating and the native host stops answering.

If a release is broken, delete the draft (or the release) and the tag, fix, and tag again with the next patch version once anything was published.

## Building packages locally

```sh
scripts/build-packages.sh                  # writes dist/
podman run --rm -v "$PWD:/src:ro" -w /src debian:12 scripts/test-packages.sh
scripts/test-root-paths.sh dist            # as real root, with systemd, in a container per distribution
scripts/test-root-paths.sh --old OLD/dist dist fedora44   # also upgrade from packages built from an older commit
```

`scripts/test-root-paths.sh` checks what `test-packages.sh` cannot without systemd and root: the maintainer scripts on install, upgrade (from older packages with `--old`), reinstall and removal; `systemctl --global enable` and an administrator's preset, a real login and `bigmand` running from `/usr/bin` as that account; a root-owned `/etc/bigman/policy.toml` and each way of getting it wrong; the journal sink against the real journald (fields, a forged entry, a 60,000-byte record, the memfd path, rate limiting) and the file sink; Setup's receipt hook in real apt, dnf and pacman transactions; and the canary helper's service and socket. It runs each distribution (Debian 12, Ubuntu 22.04 and 24.04, Fedora 44, Arch) in a rootless Podman container with systemd as PID 1 and no network, builds a `bigman-pkgtest-DISTRO` image for each the first time, and takes about ten minutes per distribution. What it cannot reach in a container is listed in [organizations.md](organizations.md#checked-in-containers-and-what-needs-a-real-computer).

Files built on a newer distribution than Ubuntu 22.04 need that distribution's glibc or newer.
