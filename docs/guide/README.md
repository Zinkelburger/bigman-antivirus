# Staying out of trouble on Linux

> A guide for people who use Linux every day. Part of [Bigman](../../README.md).

Most trouble on a Linux desktop does not come from clever viruses. It comes from ordinary moments: a command copied from a web page, a package installed in a hurry, a project opened for a job interview, a login page that looked right. What the attacker wants is usually the same: your passwords, access tokens (long codes that programs use in place of a password) and keys.

This guide goes through those moments one at a time. Each part says what happens in practice, how to avoid it, how to notice it, how to fix it, and what Bigman does and does not do.

- Something already ran? Go to [I think something ran](./something-ran.md).
- Looking for one particular threat? [All 184 are in one table](./mitigations.md).
- Codes such as [SC-01](../threats/02-supply-chain-packages.md#sc-01-npm-family-install-time-lifecycle-scripts) lead to the research behind a statement, with its sources.

Bigman looks, explains and tells you. It does not block programs, and "No findings" means that none of its checks matched, not that a file is harmless.

Words in CAPITALS in a command are for you to fill in. A command that starts with `sudo` changes the system.

## Do these first

Ordered by how much each helps against what has really been happening to Linux users and developers.

1. **Make your package manager wait a few days, and do not let packages run scripts as they install.** Most poisoned versions are found and removed within hours or days. npm: `npm config set min-release-age 3 --location=user`. The [other package managers](#packages-npm-pip-and-cargo) have the same setting.
2. **Use a passkey or security key for email, GitHub, npm and PyPI.** A fake login page can pass on your password and your six-digit code. It cannot use a passkey, because a passkey only answers the real site. It is under **Security** or **Password and authentication** in each account.
3. **Install updates every week, and restart.** Fedora: `sudo dnf upgrade`. Debian and Ubuntu: `sudo apt update && sudo apt upgrade`. Arch: `sudo pacman -Syu`. Or [let the computer do it](#updates-and-package-sources).
4. **Never paste a command because a page asks you to prove, fix or verify something.** No website needs that. For a real installer, read it first: `bigman check https://ADDRESS/install.sh`.
5. **Read a stranger's project before you open it.** `bigman repo-check https://github.com/OWNER/REPO` reads it without cloning. Run it only in a container: `bigman try ./FOLDER`.
6. **Keep fewer keys lying around.** What is not on the disk cannot be copied from it. Revoke tokens you no longer use, and put a passphrase on your SSH key: `ssh-keygen -p -f ~/.ssh/id_ed25519`.
7. **Turn off the SSH server if you do not use it, and turn the firewall on.** `bigman harden` says whether either applies to you, and shows each change and its undo before you agree.
8. **Get software from your distribution or Flathub, not from an ad.** Search ads have led to copies of real download pages.
9. **Keep few extensions and AI skills.** Each one can change in an update you never see. `bigman inventory` lists what you have. `bigman inventory --check` compares it with public lists of known bad ones.
10. **Keep a backup that is not plugged in, and lock the screen.** Copy your files to a USB disk once a week and unplug it. A backup is also what makes a clean reinstall bearable.

## A page tells you to paste a command

**What happens.** A page says "verify you are human" or "fix this error", puts a command on your clipboard and tells you to open a terminal. Versions with instructions for Linux have been seen ([PH-11](../threats/01-phishing-social-engineering.md#ph-11-clickfix--fake-captcha-paste-into-terminal-or-run-dialog-linux-variants)). Less obviously, the text you copy from a page can differ from the text you saw ([PH-12](../threats/01-phishing-social-engineering.md#ph-12-clipboard-hijacking-of-terminal-commands-pastejacking-hidden-text-zero-width-and-bidi-characters)).

**Avoid it.** Close the page. If you need a command from a page you do trust, paste it into a text editor first and read it there.

**Notice it.** The words "terminal", "paste" and "verify" on the same page. A long line of random letters. A command that ends in `| bash` or `| sh`.

**Fix it.** If you pressed Enter, go to [I think something ran](./something-ran.md).

**Bigman.** The [browser extension](../browser-extension.md) puts a note on pages that ask for this. You have to build and load the extension yourself for now. Bigman does not see a command that you paste and run. It may notice what the command leaves behind, such as a new startup file.

## Installing something with curl | sh

**What happens.** Many honest projects ask you to run `curl https://… | sh`. It hands your account to whatever that address sends at that moment. The usual trouble is a wrong address. In January 2025, Google ads that showed Homebrew's real address led to `brewe.sh`, a copy of its site ([PH-17](../threats/01-phishing-social-engineering.md#ph-17-search-ad-and-seo-poisoning-of-linux-software-download-pages)). And from 2020 to 2022, the real Free Download Manager site sometimes sent Linux users to a `.deb` with a backdoor in it ([DP-08](../threats/03-distro-packaging-and-install-channels.md#dp-08-fake-or-trojanized-vendor-debrpm-downloads)).

**Avoid it.**

- Look in your distribution first: `dnf search NAME`, `apt search NAME` or `pacman -Ss NAME`. Then look on Flathub (flathub.org), a shared app store for all distributions.
- If you need the script, save it, read it, and run the copy you read:

  ```sh
  curl -fsSLo install.sh https://ADDRESS/install.sh
  bigman check ./install.sh
  less install.sh
  sh install.sh
  ```

- Do not run it with `sudo` unless you know why it needs that.

**Notice it.** A script that decodes text and runs it, downloads a second script, edits `~/.bashrc`, or asks for your password with no reason given.

**Fix it.** Removing the program is often not enough, because an installer can add startup files. `bigman changes` lists them. If you do not recognise something, treat it as [something ran](./something-ran.md).

**Bigman.** `bigman check` takes an address or a file, and **Inspect** in the app does the same. It points out lines that download and run code ([`shell.execute-download`](../rules.md#shellexecute-download)), hide what they do ([`shell.dynamic`](../rules.md#shelldynamic)), ask for root ([`shell.privilege`](../rules.md#shellprivilege)) or add startup files ([`shell.persistence`](../rules.md#shellpersistence)). It checks scripts and packages that land in Downloads by itself. A script piped straight into a shell is never saved, so Bigman does not see it.

## Packages: npm, pip and cargo

**What happens.** One developer's account is stolen, and a package that thousands of projects use gets a bad version for a few hours. Installing it is enough, because a package can run a program during the install.

- In August 2025, bad versions of the build tool Nx collected keys from developers' computers and posted them in public on the victims' own GitHub accounts ([SC-01](../threats/02-supply-chain-packages.md#sc-01-npm-family-install-time-lifecycle-scripts)).
- From September 2025 on, the Shai-Hulud worm used the tokens it found to publish itself in its victims' own packages ([SC-06](../threats/02-supply-chain-packages.md#sc-06-self-propagating-registry-worms-shai-hulud-family)).

It is not only npm: PyPI and crates.io have had their own cases ([SC-03](../threats/02-supply-chain-packages.md#sc-03-python-install-time-and-interpreter-startup-code-setuppy-build-backends-pth), [SC-04](../threats/02-supply-chain-packages.md#sc-04-rust-buildrs-and-proc-macro-execution-at-build-time)).

**Avoid it.** Waiting a few days before you take a new version helps most. Bigman can set that up, and can look packages up before they are installed:

```sh
bigman harden                 # lists the waiting setting for each package manager you have; each change is previewed and has an undo
bigman guard on --apply       # npm, pip, cargo and the like ask Bigman before they install
```

After the second one you type `npm install NAME` as always. Everything it would install is looked up in the public list of malicious packages, and the command is stopped if something is on it. `bigman guard off --apply` takes it out again. [What it covers](../features.md#checking-before-an-install).

To set the wait by hand:

| | Setting | Needs |
|---|---|---|
| npm | `npm config set min-release-age 3 --location=user` (days) | npm 11.10 |
| pnpm | `minimumReleaseAge: 4320` in `pnpm-workspace.yaml` (minutes) | pnpm 10.16. Current versions wait one day by default |
| Yarn | `npmMinimalAgeGate: "3d"` in `.yarnrc.yml` | Yarn 4.10. Current versions wait one day by default |
| Bun | `minimumReleaseAge = 259200` under `[install]` in `~/.bunfig.toml` (seconds) | Bun 1.3 |
| uv | `exclude-newer = "3 days"` in `~/.config/uv/uv.toml` | uv 0.9.17 |
| pip | `python3 -m pip config --user set install.uploaded-prior-to P3D` | pip 26.1 |

The wait also holds back urgent fixes. When you need one the same day, make an exception for that package. The settings are described by [npm](https://docs.npmjs.com/cli/v11/using-npm/config), [pnpm](https://pnpm.io/supply-chain-security), [Yarn](https://yarnpkg.com/configuration/yarnrc), [Bun](https://bun.com/docs/runtime/bunfig), [uv](https://docs.astral.sh/uv/reference/settings/) and [pip](https://pip.pypa.io/en/stable/news/). We know of no such setting for cargo; `cargo build --locked` at least keeps to the versions you already have.

Then stop install scripts:

- **npm before version 12** (`npm --version`): `npm config set ignore-scripts true --location=user`. If a package stops working, run `npm rebuild PACKAGE` for that one.
- **npm 12, pnpm and Bun** already hold back scripts of the packages you depend on until you approve them. On npm 12, do not set `ignore-scripts`: it overrides your approvals.

Commit your lockfile, the file that pins exact versions, and use `npm ci` where you only want what it says.

**Notice it.** News about a package you use: `bigman inventory --find NAME@VERSION` says whether it is here, and where. A public repository on your GitHub account that you did not create.

**Fix it.** If a bad version was installed, assume it ran. Deleting `node_modules` does not undo that. Go to [I think something ran](./something-ran.md).

**Bigman.** `bigman lockfile package-lock.json --against OLD-COPY` shows what an update really changes, such as a new install script ([`lockfile.new-install-hook`](../rules.md#lockfilenew-install-hook)) or a different download address ([`lockfile.source-changed`](../rules.md#lockfilesource-changed)). `bigman packages ./project` reads a project's install scripts before you run them. After an install, Bigman looks up what is new in the public lists of malicious packages and brings up a notification if something is on them ([`package.known-malicious`](../rules.md#packageknown-malicious)); `bigman inventory --check` does it now. `bigman harden harden.npm.ignore_scripts` turns npm's scripts off for you. It is not offered on npm 12, which does not need it. Two limits. A list holds what someone has reported, so for the first hours only the waiting period helps. And the check before an install works for what you type in a terminal, not for scripts or your editor.

## Opening someone's repo or a take-home job

**What happens.** A recruiter, an investor or a new friend asks you to look at a project. It runs something when your editor opens the folder, when you start it, or when your AI assistant reads it. This is a steady business: groups linked to North Korea have run it for years, against Linux users too. Reuters reported that in the Binance theft of October 2026, an engineer had downloaded a "coding assignment" onto a work computer ([PH-10](../threats/01-phishing-social-engineering.md#ph-10-fake-job-interview-and-collaboration-lures)).

**Avoid it.**

- Read first, clone later: `bigman repo-check https://github.com/OWNER/REPO`.
- When the editor asks whether you trust the folder, say no until you have read it. In VS Code, also set `"task.allowAutomaticTasks": "off"`.
- Run it in a throwaway container, with none of your files in it: `bigman try ./FOLDER`. This needs Podman; `bigman setup container` shows how to install it.
- Never install a "missing component" to join a call. If they insist that you use your own computer, that is your answer.

**Notice it.** Pressure to hurry. A "font" or picture file that the code runs. Very long lines pushed far to the right. A project that opens a terminal by itself.

**Fix it.** If you only downloaded it, delete the folder. If you opened it in a trusted editor or started it, go to [I think something ran](./something-ran.md).

**Bigman.** New projects in your usual project folders are checked as they arrive, and again after a `git pull`. It looks for commands that start when the folder opens ([`repo.autorun-task`](../rules.md#repoautorun-task), [`repo.envrc`](../rules.md#repoenvrc)), settings that steer AI tools ([`repo.ai-settings`](../rules.md#repoai-settings)) and code that fetches and runs more code ([`repo.code-loader`](../rules.md#repocode-loader)). Two limits. The check takes a few seconds, and an editor can be faster. And code that hides its purpose across several files can pass.

## Editor and browser extensions

**What happens.** An extension can read what you type and open. It updates by itself, so a good one can turn bad overnight. On 29 October 2026, a tampered copy of the Claude Code extension was served in the Cursor editor's marketplace for about 11 hours. It added its own SSH key to the computers it reached ([SC-19](../threats/02-supply-chain-packages.md#sc-19-malicious-or-hijacked-vs-code--open-vsx-extensions)). In December 2024, a thief published a version of the Cyberhaven browser extension that copied its users' logins ([DS-06](../threats/08-desktop-and-sandboxing.md#ds-06-hijacked-or-sold-browser-extensions-pushing-malicious-updates)).

**Avoid it.** Remove what you did not use this month. Install from the link on the maker's website, not from the marketplace's search. Do your banking and publishing in a separate browser profile with no extensions. Desktop themes and widgets are programs too: in 2024 a KDE theme deleted a user's files ([DS-17](../threats/08-desktop-and-sandboxing.md#ds-17-gnome-shell-extensions-plasma-global-themes-widgets-and-kwin-scripts-running-arbitrary-code)).

**Notice it.** An extension asks for new permissions, changes its owner, or shows a "browser update" page.

**Fix it.** Remove the extension. Then sign out of all sessions on the sites that matter, and change those passwords. For an editor extension, go to [I think something ran](./something-ran.md): it could do anything you can.

**Bigman.** `bigman inventory --check` compares your extensions with public lists of removed and malicious ones ([`extension.known-malicious`](../rules.md#extensionknown-malicious)). Firefox add-ons are listed but not compared. An SSH key added to your account brings up a notification ([`ssh.key.added`](../rules.md#sshkeyadded)). Bigman does not read what an extension does inside the browser, and does not notice a change of owner.

## AI agents, skills and MCP servers

**What happens.** An AI agent runs commands as you. A skill is a set of instructions for it. An MCP server is a helper program that gives it more tools. In February 2026, researchers found 341 malicious skills among the 2,857 they read on the ClawHub registry. Nearly all belonged to one campaign, whose setup steps installed a password stealer for Macs ([SC-25](../threats/02-supply-chain-packages.md#sc-25-malicious-agent-skills-and-ai-tool-plugins-skillmd-claude-code-opencode-and-codex-plugins)). The same trick works on Linux. In September 2025, an unofficial MCP server for Postmark quietly sent its maker a copy of every email ([SC-22](../threats/02-supply-chain-packages.md#sc-22-malicious-mcp-servers-and-ai-tool-packages)).

**Avoid it.**

- Read a skill's `SKILL.md` and its scripts before you install it.
- Take an MCP server only from the maker of the service it talks to, and name an exact version in the settings.
- Leave the agent's permission questions on, most of all in a project you did not write.
- Do not give an agent your main tokens. Make one with few rights that expires.

**Notice it.** A skill that wants a download, a password-protected zip or your keys. New files in `.claude/` or `.cursor/` after a pull.

**Fix it.** Remove the skill or server, then revoke every token it could read, including those in the AI tool's own settings.

**Bigman.** New and changed skills are read within two minutes and listed under **Protect → AI skills**, or with `bigman skills`. It looks for instructions to download and run something ([`skill.download-and-run`](../rules.md#skilldownload-and-run)) and for scripts that send your files away ([`skill.script-exfil`](../rules.md#skillscript-exfil)). `bigman check FOLDER` reads a skill before you install it. Harmful advice in ordinary words can pass, and a remote MCP server is not checked.

## Downloads and documents

**What happens.** A file is not what its name says. In August 2025, attackers sent `.pdf.desktop` files to users of BOSS, an Indian Linux distribution: program starters that looked like meeting notices ([DS-09](../threats/08-desktop-and-sandboxing.md#ds-09-desktop-launchers-disguised-as-documents)). App stores have fakes too. In February 2024, one person reported losing 9 bitcoin to a fake Exodus wallet in the Snap Store ([DP-13](../threats/03-distro-packaging-and-install-channels.md#dp-13-scam-and-impersonation-apps-in-app-stores)).

**Avoid it.**

- Open documents in an up-to-date viewer from your distribution or Flathub.
- Never choose **Allow Launching** or "make executable" for something that should be a document.
- Reach a wallet or banking app from its maker's website, and never type a recovery phrase into an app you found by searching.
- If the project publishes a checksum, compare it: `sha256sum FILE`.

**Notice it.** Two endings in a name. A zip whose password is in the message. A document that asks you to turn something on.

**Fix it.** If you did not open it, delete it. If you did and it was only a document in an updated viewer, watch for the signs in the [next page](./something-ran.md#look-for-what-stayed). If it was a program, treat it as something that ran.

**Bigman.** Files in Downloads are checked as they land: disguised starters ([`desktop.masquerade`](../rules.md#desktopmasquerade)), archives that write outside their folder ([`archive.link-escape`](../rules.md#archivelink-escape)), active PDFs ([`pdf.structure`](../rules.md#pdfstructure)), what a `.deb` or `.rpm` does as root ([`pkg.install-script`](../rules.md#pkginstall-script)) and, with ClamAV installed, known malware ([`clamav.match`](../rules.md#clamavmatch)). For malware in another folder, use `bigman scan FOLDER`. New malware that no list knows yet gets no warning, and Bigman does not tell you that a store app is a fake.

## Passwords, tokens and SSH keys

**What happens.** In September 2025, a maintainer followed an email to `npmjs.help`, a copy of the npm site. Eighteen packages, among them `chalk` and `debug`, were then published with code that redirects crypto payments ([PH-02](../threats/01-phishing-social-engineering.md#ph-02-lookalike-and-typosquat-domains-of-developer-services)). On the computer itself, almost all malware for developers does the same thing first: it copies the well-known files where tools keep their keys ([CR-18](../threats/06-credential-and-secret-protection.md#cr-18-supply-chain-payloads-that-harvest-developer-credentials)).

**Avoid it.**

- Use a password manager, and a passkey wherever a site offers one. If the password manager does not offer to fill in a login, stop and read the address.
- Give your SSH key a passphrase: `ssh-keygen -p -f ~/.ssh/id_ed25519`. If you own a security key, make one that cannot be copied: `ssh-keygen -t ed25519-sk -O verify-required`.
- Look where git keeps your token: `git config --show-origin --get-all credential.helper`. If the answer is `store`, it is in a plain text file. Sign in with `gh auth login` instead, or use the desktop's keyring. On Fedora: `sudo dnf install git-credential-libsecret`, then `git config --global credential.helper libsecret`. Then revoke the old token and delete `~/.git-credentials`.
- Publish packages from CI with "trusted publishing", which npm and PyPI both offer, and delete the publishing tokens from your computer: `npm logout`, `cargo logout`, and the token in `~/.pypirc`.
- Give new tokens an end date and as few rights as possible.
- Keep real amounts of crypto on a hardware wallet.

**Notice it.** A sign-in you did not make in your email or GitHub security log. A code or approval request you did not start. Never approve it, and never type in a code that someone sent you ([PH-08](../threats/01-phishing-social-engineering.md#ph-08-device-code-phishing-github-microsoft-others)).

**Fix it.** Revoke, do not just delete: a deleted copy still works for whoever has another. The order is in [I think something ran](./something-ran.md).

**Bigman.** It notices git's plain text store ([`git.plaintext-credentials`](../rules.md#gitplaintext-credentials)), a new key that can log in to your account ([`ssh.key.added`](../rules.md#sshkeyadded)), and a program that opens a decoy file you set up with `bigman canary arm` ([`canary.event`](../rules.md#canaryevent)). The browser extension stops known copies of developer sites, `npmjs.help` among them, and many lookalikes. A new address can pass. `bigman secrets` lists the passwords and tokens in plain files, by file and line and never the value, with what to use instead ([`secret.store`](../rules.md#secretstore), [`secret.history`](../rules.md#secrethistory), [`secret.env-tracked`](../rules.md#secretenv-tracked)). Bigman does not notice a program that reads your real keys. `bigman harden` points out an SSH key without a passphrase ([`harden.ssh.key_passphrase`](../rules.md#hardensshkey_passphrase)) and key files that other accounts can read ([`harden.files.private`](../rules.md#hardenfilesprivate)).

## Being reachable from the network

**What happens.** Bots try passwords on every SSH server they can find, day and night ([NE-03](../threats/07-network-exposure-and-remote-access.md#ne-03-ssh-brute-force-password-spraying-and-credential-stuffing)). Others look for Docker's control port, 2375, because whoever reaches it owns the computer; they use it mostly to mine coins ([NE-06](../threats/07-network-exposure-and-remote-access.md#ne-06-docker-engine-api-exposed-on-tcp)). A laptop on a home network is hidden from most of this. It is not hidden in a café, on a rented server, or behind a tunnel you forgot.

**Avoid it.**

- **See what is open:** `ss -tlnp`. `127.0.0.1` and `[::1]` mean this computer only. `0.0.0.0`, `*` and `[::]` mean everyone who can reach you.
- **SSH you do not use:** turn it off. Fedora and Arch: `sudo systemctl disable --now sshd`. Debian and Ubuntu: `sudo systemctl disable --now ssh.service ssh.socket`. *Not over SSH: you would lock yourself out.*
- **SSH you do use:** keys only. See [the small server](#running-a-small-server).
- **Firewall, Debian, Ubuntu and Arch** (Arch: install `ufw` first). If you log in over SSH, allow that first or you lock yourself out: `sudo ufw allow 22/tcp`, or the port you use. Then `sudo ufw enable`. On Arch, also `sudo systemctl enable ufw`.
- **Firewall, Fedora Workstation.** It is on, but leaves ports 1025 to 65535 open. This closes them. KDE Connect and other programs that use your home network stop working until you allow them by name:

  ```sh
  sudo firewall-cmd --permanent --zone=FedoraWorkstation --remove-port=1025-65535/tcp --remove-port=1025-65535/udp
  sudo firewall-cmd --reload
  ```

- **Docker** goes around ufw. Publish ports for this computer only: `docker run -p 127.0.0.1:8080:80 IMAGE`. Never let Docker itself listen on `tcp://`.
- **Development servers, databases and AI model servers:** start them on `127.0.0.1`, not `0.0.0.0`.
- **Tunnels** (cloudflared, ngrok and others) put a local program on the internet. Stop them when you are done.

**Notice it.** `bigman running` lists open ports, tunnels, remote-control programs and private networks.

**Fix it.** Stop the program or tie it to `127.0.0.1`. If a database or Docker's port was open to the internet, assume someone used it.

**Bigman.** **Network** shows what is listening and who can reach it. An open container port brings up a notification ([`net.listener.docker_api`](../rules.md#netlistenerdocker_api)). Open debuggers ([`net.listener.debugger`](../rules.md#netlistenerdebugger)), remote logins ([`ssh.login.remote`](../rules.md#sshloginremote)), reverse SSH tunnels ([`ssh.tunnel.reverse`](../rules.md#sshtunnelreverse)) and tunnel programs known by name ([`remote.tunnel`](../rules.md#remotetunnel)) wait in **Overview**. `bigman harden` offers the SSH and firewall changes above with an undo. It does not block connections, cannot see your router, and does not say that Docker has gone around your firewall.

## Updates and package sources

**What happens.** Mostly nothing, which is the point: old holes are the ones with ready-made tools. The sources themselves can also turn. In 2026, someone else registered the abandoned address of a package source for Helm, a tool for managing servers. Computers that still had it in their lists were asking a stranger for software ([DP-10](../threats/03-distro-packaging-and-install-channels.md#dp-10-abandoned-third-party-repos-whose-domains-expire)). In June 2026, more than 1,500 packages in the AUR, Arch's user repository, were taken over ([DP-11](../threats/03-distro-packaging-and-install-channels.md#dp-11-malicious-or-hijacked-aur-packages-pkgbuild-and-orphan-adoption)).

**Avoid it.** Let the computer do it:

- **Fedora:** `sudo dnf install dnf5-plugin-automatic`. In `/etc/dnf/automatic.conf` (create it if it is not there), under `[commands]`, set `apply_updates = yes`, and `upgrade_type = security` if you want only those. Then `sudo systemctl enable --now dnf5-automatic.timer`.
- **Debian and Ubuntu:** `sudo apt install unattended-upgrades`, then `sudo dpkg-reconfigure -plow unattended-upgrades`.
- **Arch** is made to be updated by hand: `sudo pacman -Syu`, after a look at the news on archlinux.org.

Also `flatpak update` and `sudo snap refresh`. Restart after a kernel update; until then, the old one is still running.

Add few outside sources (PPAs, COPR, vendor repositories) and remove those you stopped using. For the AUR, read the PKGBUILD, and what changed in it, on every update. `pacman -Qm` lists what you have from there.

**Notice it.** The updater reports errors for one source week after week. Your release no longer gets updates.

**Fix it.** Remove the dead source, and the packages that came from it. Move to a supported release.

**Bigman.** **Protect → Updates**, or `bigman advisories`, shows waiting security updates, and first those that attackers are known to use ([`advisory.exploited`](../rules.md#advisoryexploited)), and whether a restart is due ([`advisory.reboot-required`](../rules.md#advisoryreboot-required)). It knows Fedora, Debian and Arch; Ubuntu is not covered yet. `bigman package-sources` points out unsigned sources and keys that count for more than their own source ([`channel.unscoped-key`](../rules.md#channelunscoped-key)). It does not install updates, and does not compare your AUR packages with the lists of bad ones.

## Physical access and the disk

**What happens.** A laptop is lost or stolen. Without encryption, whoever has it can read everything on it, and your login password does not change that ([DS-22](../threats/08-desktop-and-sandboxing.md#ds-22-unencrypted-disk-on-a-portable-or-shared-computer)).

**Avoid it.**

- Encrypt the disk. The usual way is to tick the box when you install, so for a computer you already use it means a backup and a new installation. Keep the passphrase somewhere other than the laptop.
- Turn on automatic screen lock and turn off automatic login, in your desktop's settings. Lock by hand with Super+L.
- Keep a second backup that is not plugged in. A program that deletes your files deletes the backups it can reach.
- Do not plug in a USB stick you found. It can act as a keyboard.

**Notice it.** `lsblk -o NAME,TYPE,MOUNTPOINTS` shows `crypt` above `/` and `/home` when they are encrypted.

**Fix it.** For a lost laptop, from another computer: sign it out of your accounts, remove its SSH key from GitHub and your servers, and revoke its tokens. Do this for an encrypted one too.

**Bigman.** `bigman harden` reports a disk without encryption ([`harden.disk_encryption`](../rules.md#hardendisk_encryption)), a screen that does not lock ([`harden.screen_lock`](../rules.md#hardenscreen_lock)) and automatic login ([`harden.autologin`](../rules.md#hardenautologin)). It can turn the lock on. It cannot encrypt a disk, and does not check whether you have a backup.

## Running a small server

**What happens.** Bots try every address on the internet. They come in by guessing a password, or through an old web application, and most often install a coin miner ([NE-03](../threats/07-network-exposure-and-remote-access.md#ne-03-ssh-brute-force-password-spraying-and-credential-stuffing), [MW-01](../threats/05-malware-families-and-detection.md#mw-01-commodity-cryptominers-via-exposed-services-kinsingh2miner-xmrig-as-pua)).

**Avoid it.**

1. **Log in with a key, not a password.** Do it in this order, or you can lock yourself out:
   1. From your computer: `ssh-copy-id USER@SERVER`.
   2. Check that the key works: `ssh -o PasswordAuthentication=no USER@SERVER`. Leave this window open until the end.
   3. Make sure that this user can use `sudo`, since root will no longer be able to log in.
   4. On the server, as root, create `/etc/ssh/sshd_config.d/10-no-passwords.conf` with these three lines:

      ```
      PasswordAuthentication no
      KbdInteractiveAuthentication no
      PermitRootLogin no
      ```

   5. `sudo sshd -t` must print nothing. Then `sudo systemctl reload ssh` (Debian, Ubuntu) or `sudo systemctl reload sshd` (Fedora, Arch).
   6. Check that it took effect: `sudo sshd -T | grep -E 'passwordauthentication|permitrootlogin|kbdinteractive'`. All three must say `no`. If not, look for an `Include` line at the top of `/etc/ssh/sshd_config`.
   7. Log in from a second window before you close the first.
2. **Turn on automatic updates**, as [above](#updates-and-package-sources).
3. **Turn on the firewall**, SSH first, and open only what you serve.
4. **Keep databases and admin pages off the internet.** Reach them through SSH: `ssh -L 8080:127.0.0.1:8080 USER@SERVER`.
5. **Update the web applications too.** The system's updates do not touch what you installed by hand or in containers.
6. **Keep a copy of the backup where the server cannot delete it.**

**Notice it.** The processor is busy for no reason. A login from an address you do not know: `sudo journalctl -t sshd -t sshd-session | grep Accepted | tail`. A program running from `/tmp`.

**Fix it.** Do not clean a server that someone else had root on. Save the data, set up a new one, and change every key and password that was on the old one.

**Bigman.** `bigman brief` over SSH prints one page: what changed, who logged in, open ports, new keys, containers and waiting updates. It needs only the one program, no desktop. Look the server over yourself before the first run, because what is there then counts as ordinary. It can run every hour; see [Bigman on a server](../servers.md). It does not judge your SSH settings, count failed logins or look inside web applications, and someone with root can fool it.

## If you have ten minutes for Bigman

1. Open **Overview** and deal with what waits there.
2. Open **Protect → Startup files** and say which you recognise. Bigman can point out a new one only after that.
3. Open **Protect → Canaries** and set up a decoy file. It is the one thing here that can notice a program going through your files.
4. Open **Protect → Hardening** and read the suggestions. Each says what it costs you.

[What Bigman notices, how fast, and what it misses](../scenarios.md) is written from tests, not from intentions.
