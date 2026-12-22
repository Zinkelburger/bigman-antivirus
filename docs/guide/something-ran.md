# I think something ran

> Part of the [guide](./README.md).

You ran something you should not have, or a tool you use turned out to be bad. Take a breath. Go through this in order. The order matters more than the speed of any one step.

**How sure do you need to be?** If a program you do not trust ran as you, assume that it copied your keys and passwords. That takes seconds, and it leaves nothing to see. If you only downloaded a file and never opened it, or ran it only inside `bigman try`, delete it and stop here.

**A work computer?** Call your security team now, before you do anything else. They may want it left on.

## 1. Take it off the network, then turn it off

1. Turn off Wi-Fi and unplug the cable. Now nothing more can leave, and nobody can type on it.
2. Write down what you ran, where it came from, and when. Take a photo of the screen with your phone.
3. Shut the computer down.

Shutting down loses what was only in memory, which an investigator might want. For most people that is a fair price. It stops whatever is still running, and that matters in the next step: some of this malware watches your stolen token and deletes your home folder when you revoke it. It did so in May 2026 ([CR-18](../threats/06-credential-and-secret-protection.md#cr-18-supply-chain-payloads-that-harvest-developer-credentials)). A computer that is off cannot do that.

Do not log in to anything from this computer until you have been through this page.

## 2. From another computer, change what was on it

Use a computer or phone that did not run the thing. Work down the list and skip what you do not have. **Revoke** old tokens and keys; making a new one does not cancel the old one.

1. **Crypto wallets.** Move the funds to a new wallet with a new recovery phrase. This cannot be undone later, so it comes first.
2. **Email.** New password, sign out everywhere, and look for forwarding rules and recovery addresses you did not add. Whoever has your email can reset the rest.
3. **Password manager.** New main password, sign out all devices. If it was unlocked while the program ran, plan to change the passwords in it, important ones first.
4. **Publishing tokens** (npm, PyPI, crates.io). Revoke them all. Look at your packages for versions you did not publish.
5. **GitHub or GitLab.** On GitHub, under **Settings**:
   - **Developer settings → Personal access tokens:** delete them.
   - **Applications → Authorized OAuth Apps:** revoke what you do not know, and also **GitHub CLI**, whose token is on your disk.
   - **SSH and GPG keys:** delete the key of this computer, and any you did not add.
   - **Sessions:** sign out the others. Then change the password.
6. **Cloud** (AWS, Google Cloud, Azure and others). Turn off the access keys, then look for new users, new keys and machines you did not start.
7. **Your servers.** Remove this computer's key from `~/.ssh/authorized_keys` on each, and any key you do not know.
8. **AI services and other API keys**, including those in `.env` files and in the settings of your tools.
9. **Everything the browser was signed in to.** Use "sign out of all devices" on each site that matters. A stolen session works without your password, and can go on working after you change it ([CR-12](../threats/06-credential-and-secret-protection.md#cr-12-session-token-theft-and-mfa-bypass)).
10. **Bank.** Call them if you do your banking on that computer.

Turn on a passkey wherever you are in the settings anyway.

## 3. See what was done in your name

- **GitHub:** repositories you did not create, above all public ones. New workflows in `.github/workflows/`, new files in `.claude/` or `.vscode/`, new runners under **Settings → Actions → Runners** of your repositories. **Settings → Security log** lists the rest.
- **Packages:** if a bad version went out, unpublish or yank it, tell the registry, and tell your users.
- **Servers:** `sudo journalctl -t sshd -t sshd-session | grep Accepted` lists the logins, and `bigman brief` if you use it there.
- **Email:** the Sent folder and the sign-in history.

If work or other people's data was on the computer, tell them. It is better heard from you, and early.

## Look for what stayed

If you mean to reinstall anyway, skip this part: a reinstall is quicker and surer. Otherwise start the computer with the network still off, and leave it off until you have removed what you find. These commands only look.

Start with Bigman:

```sh
bigman changes     # startup files that are new or different
bigman running     # programs, open ports, tunnels, hidden things
```

Then by hand. You are looking for something you do not recognise, with a date near the time it happened:

```sh
systemctl --user list-unit-files --state=enabled
systemctl list-unit-files --state=enabled
systemctl list-timers --all; systemctl --user list-timers --all
crontab -l; sudo crontab -l; ls -la /etc/cron.d
ls -la ~/.config/autostart ~/.config/systemd/user ~/.local/bin
cat ~/.ssh/authorized_keys
tail -n 20 ~/.bashrc ~/.profile ~/.zshrc
cat /etc/ld.so.preload
```

`No such file` is a fine answer for any of these. For `/etc/ld.so.preload` it is the usual one.

Then ask the package manager whether system files were changed. Some changed settings files, listed under `/etc`, are ordinary. Changed programs are not:

- Fedora: `sudo rpm -Va`
- Debian and Ubuntu: `sudo dpkg --verify`
- Arch: `sudo pacman -Qkk`

To stop something you found, turn it off before you delete it: `systemctl --user disable --now NAME.service`. `bigman stop-watch PID` shows what stopping a program would do. With `--apply` it stops it, and then watches for a minute for whatever starts it again.

## Reinstall, or not?

**Reinstall if any of these is true:**

- It ran with `sudo`, or you typed your password at any point after it ran.
- You are in the `docker` group. That is as good as root ([HI-16](../threats/04-host-integrity-and-hardening-audit.md#hi-16-root-equivalent-group-membership)).
- You found a changed system program, something in `/etc/ld.so.preload`, a hidden process, or a change to how logins work.
- You found something you cannot explain.
- You publish software, run other people's servers, or hold money on this computer.

**You can probably keep the system if** the program ran as you, without root, you have not typed your password since, you know what it was and what it did from a good write-up, and you found and removed what it left. "Probably" is the honest word. A reinstall is an afternoon; wondering takes longer.

**How to reinstall:**

1. Make the installation stick on another computer, and check the download as your distribution describes.
2. Start from the stick without installing, and copy your documents, pictures and code to an outside disk. Leave behind programs, `node_modules`, and hidden folders and files such as `~/.config`, `~/.local`, `~/.ssh` and `~/.bashrc`. Startup entries hide there.
3. Erase the whole disk, and turn on encryption while you are there.
4. Make new SSH keys. Do not bring the old ones.
5. Before you open your old projects, read them: `bigman repo-check ./FOLDER`. Some of this malware puts itself into the projects it finds ([SC-06](../threats/02-supply-chain-packages.md#sc-06-self-propagating-registry-worms-shai-hulud-family)).

If you logged in to anything on the old system after the incident, change that password once more.

## What Bigman can and cannot tell you

It can show startup files that changed, provided that you had said which you recognise before. It can show programs that run from odd places, tunnels, new SSH keys, and, if you had set one up, that a decoy file was opened. **Activity** has the times.

It cannot tell you which files were copied. It does not see a program that ran for a few seconds and left. And whoever had root could have changed Bigman too. So "No findings" is not a reason to skip step 2.

Afterwards, the [ten things to do first](./README.md#do-these-first) are the ones that make a second time less likely.
