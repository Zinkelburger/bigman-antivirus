# Canaries and monitoring

> Part of the [Bigman README](../README.md).

The default is entirely local: no Canarytokens account, API key, paid service or internet connection is needed. In the app, choose **Protect → Canaries → Create, monitor and test…**. The CLI equivalent is:

```sh
bigman canary arm
```

This creates `~/Documents/backup-access.env` (or `~/backup-access.env` if Documents does not exist), starts monitoring, starts `bigmand` (which runs the monitor) at future user logins, performs a read, and waits for a fresh kernel-event receipt. Existing registered local decoys at that path are reused; unrelated existing files are refused. Install Bigman at a stable path first with `./install.sh` so the login service can still find it later.

The monitor runs inside `bigmand`, so it has no process or login service of its own. If `bigmand` stops or is killed, the monitor ends with it, and it comes back when `bigmand` does, unless you stopped it.

The setup result reports local detection and startup coverage separately. If the user service manager is unavailable or has conflicting settings, the monitor still runs for as long as `bigmand` does, and Bigman reports **incomplete** startup coverage. It does not overwrite a differently configured `bigmand` unit. The monitor continues after closing the app or CLI if `bigmand` keeps running; logout/reboot gaps are not covered.

```sh
bigman canary arm ~/Documents/another-decoy.env
bigman canary arm --session-only        # no login service changes; on until you restart
bigman canary list
bigman canary start                    # restart existing tokens; create no new files
bigman canary test CANARY_ID            # verifies a new real read receipt
bigman history
bigman canary stop                      # stop monitor; stays off until started again
bigman canary stop --session-only       # stop monitor until you restart
bigman canary disarm CANARY_ID          # remove this registration; retain its file
```

Verification fails if monitoring is stopped, the path isn't watched, or no new receipt arrives. An old receipt does not count. Receipts prove local filesystem detection and durable evidence; they do not prove desktop notifications were displayed. Alerts remain available in History if notification utilities or the desktop notification service are unavailable. Deliberate verification reads can also appear as ordinary canary alerts.

For manual creation without starting anything, use `bigman canary create PATH`, followed by `bigman watch`, which runs a monitor in the foreground outside `bigmand`. `stop` also stops the startup-file comparison the monitor runs every five minutes. Without `--session-only` it also turns off the start of `bigmand` at login that `arm` set up (not the background services from `bigman services --apply`, and not a start an administrator set up for every account), so after your next login `bigmand` and everything it runs wait until the app opens. It preserves tokens, registrations, reports and the signature update timer. `disarm` only removes the selected registration.

Creation is exclusive: an existing file, directory or symlink is not overwritten. The local token is a UUID-based decoy with no working privileges. Pick a location that ordinary applications rarely read. Test reads, backups, search indexers, antivirus tools and synchronization software can produce legitimate alerts. Bigman's own scanner skips registered decoys.

The monitor watches parent directories so replacements can be observed. Only events that name the decoy itself count, plus the folder being moved or deleted: listing the folder with `ls` reports a read of the folder, and that is not a read of the decoy. A file manager or a file chooser showing the folder is different. To choose an icon, GTK and KDE open files whose name does not say what they are (`backup-access.env` is one), and that is a real read of the decoy, so opening the decoy's folder in Files is logged as an access. Writing a new decoy into a folder the monitor already watches is not: events for a decoy are counted from the pass after the monitor first sees it registered. A deleted decoy alerts once and is removed from the list; if its whole folder is missing, such as an unmounted drive, it stays registered. The monitor reports queue overflow, missing paths and watcher failures; writes a heartbeat; and groups repeated events for a canary within three seconds (with reader identification, an event by a process the logged access did not name is not grouped: it is an access of its own). Files copied or read while the monitor is stopped cannot be reconstructed later. inotify does not provide a reader PID (see reader identification below) or tell whether data was exfiltrated. Host malware with the same user privileges can interfere with this application or its state.

## When a decoy is touched: the access log and responses

Every access goes into the decoy's access log (the last 500, shown in the decoy's panel and by `bigman canary log CANARY_ID`) and History, with a desktop notification. Each decoy can also run responses, chosen when it is created or later with **Change responses**:

| Response | What runs | Needs |
|---|---|---|
| Run a script | Your executable, for up to 30 seconds, with `BIGMAN_CANARY_ID`, `BIGMAN_CANARY_PATH`, `BIGMAN_CANARY_EVENTS`, `BIGMAN_CANARY_TIME` and, when the reader is known, `BIGMAN_READER_PID`, `_UID`, `_USER`, `_NAME`, `_CMDLINE` and `_EXE` | An absolute path to an executable that only you (or root) can change |
| Kill the process | `SIGKILL` to each identified reader that runs as you, after checking its start time against the one the helper recorded. Never Bigman's own programs, the monitor, or anything the monitor runs under (the service manager, the session) | Reader identification |
| Turn networking off | `nmcli networking off` (undo: `nmcli networking on` or the network menu) | NetworkManager |
| Lock your account | The helper runs `usermod --lock --expiredate 1` on your account, so passwords and SSH keys stop working; existing sessions continue unless you also log out. An administrator undoes it with `usermod --unlock --expiredate '' NAME` | Reader identification, a reader that ran as you, and a local account in `/etc/passwd` (not SSSD, LDAP or systemd-homed); never root or a system account |
| Lock the screen | `loginctl lock-session` for each of your sessions | systemd-logind |
| Log out | `loginctl terminate-user` for your account: every session and program of yours ends, the monitor included, until you log back in. A decoy that logged you out does not do so again for ten minutes; the guard is read from the access log, so it holds across the log-out and a program that reads the decoy at every login cannot keep you out | Reader identification and a named reader; systemd-logind |

They run in the order above, in the background, so the monitor keeps watching. The log entry is written before any of them and updated after each one, so even a log-out leaves a record. Responses run at most once a minute for each reader the helper names (by process ID and start time). With reader identification, a process the logged access did not name is an access of its own, logged and answered, even inside the three seconds in which repeated events are grouped, and also when the helper names it only after its event was grouped; so a throwaway process, or a file manager, that touches the decoy first does not use the responses up for the one that reads it next. Without reader identification Bigman cannot tell two processes apart: events within three seconds of a logged access are part of it, and the responses run once a minute per decoy, so a process that touches the decoy first does use them up for that minute. Nothing is blocked: the read has already happened when they run.

Responses do not run, and the access log says why, when:

- The read is Bigman's own test (the setup check and **Test detection**). The test leaves a marker that the monitor uses up with the one read it accounts for, so a monitor that gets to the read late still recognises it, and the next read is real. The marker is in your data folder, where any program running as you could write one, so with reader identification the process it names must also be one of Bigman's programs (`bigman`, `bigmand` or `bigman-app`, or the monitoring process itself) installed system-wide beside the monitor and passing the check below; without reader identification it is taken as it is.
- Every process named for the access is a file manager, file chooser or search indexer installed under `/usr` (Files/nautilus, nemo, caja, Thunar, Dolphin, PCManFM, the GTK, GNOME and KDE file-chooser portals, tracker/localsearch and Baloo), or Bigman itself. These read the files of any folder they show or index. A name or a path is easy for a program running as you to take on (copy itself to `~/.local/bin/bigmand`, run `LD_PRELOAD=steal.so /usr/bin/nautilus`, or bind its own file over `/usr/bin/nautilus` in a mount namespace of its own), so the helper checks the process itself: every executable file it has mapped, its program and libraries included, must be the root-only file at that path on this computer (or, for one a package update deleted since it started, a file root owned), and no debugger may be attached. The program must also be under `/usr` and root's alone. Bigman itself means the monitoring process (same process ID and start time), or an inspection it started: bigmand checks new project folders and downloads in child processes of its own program, and such a child counts when it is the `bigmand` installed system-wide beside the monitor, passes the same check, and its parent is the monitoring process. No other Bigman process counts. `bigman` and `bigmand` read whatever file their caller names and keep a copy in the data folder the caller chooses (`bigman --state DIR inspect FILE`), so a read by one that something else started runs the responses like any other program's; that includes `bigman inspect`, `bigman check` or `bigman repo-check` when you point one at a decoy, or at a folder and it reads a decoy inside. Bigman's ClamAV scan, its startup-file comparison and its Downloads watch leave registered decoys out. This needs reader identification: without it Bigman cannot tell a file manager from anything else, so opening the decoy's folder runs whatever you chose. That is why **Log out** waits for a named reader.

What this does not catch: code a program running as you writes into a file manager's memory without a file (with ptrace, where `ptrace_scope` allows it), a Python or other script extension the file manager loads from your home folder, or asking a file manager or indexer to read the decoy for it. A program running as you that knows Bigman can also read the list of decoys in your data folder, or stop the monitor through the daemon socket; decoys are for programs that do not.

An application's own built-in file dialog (not the portal) reads the decoy as that application, so it is not on the list.

```sh
bigman canary arm --lock-screen --network-off --script ~/bin/on-canary.sh
bigman canary respond CANARY_ID --log-out   # replace the responses; no flags = log and notify only
bigman canary arm                           # on a decoy that exists: monitor and test it again, keeping its responses
bigman canary log CANARY_ID
```

Choose carefully what locks you out: a backup tool, a file synchronizer or an application's own file dialog that reads the decoy triggers responses too.

## Reader identification (optional, needs root)

inotify reports that a file was read, not who read it, and only root may ask the kernel which process did (fanotify). Reader identification is a small root service, `bigman-canary-helper`, turned on from **Protect → Canaries → Turn on reader identification…** or:

```sh
bigman canary helper            # preview the exact root commands and unit, and its fingerprint
bigman canary helper --apply --expect=FINGERPRINT    # turn on through polkit, exactly as previewed
bigman canary helper --remove --apply --expect=FINGERPRINT
```

It needs the Bigman package for your distribution. The .deb, .rpm and Arch packages install `/usr/bin/bigman-canary-helper` and its unit, `/usr/lib/systemd/system/bigman-canary-helper.service`, disabled; turning reader identification on is one operation of Bigman's administrator entry point, `pkexec /usr/libexec/bigman/bigman-admin helper-on --expect=FINGERPRINT` (polkit action `org.bigman.admin.helper-on`), whose one step as root is `/usr/bin/systemctl enable --now bigman-canary-helper.service`. Root runs the packaged program where it is, with nothing copied, and only when no account but root could have replaced it: the unit, the program and every folder above them must be owned by root and not writable by group or others. An install from the release tarball cannot turn it on, under any prefix: `./install.sh` puts its copy of the helper in `~/.local/bin`, where any program running as you could swap it before an administrator approves the prompt, and `sudo ./install.sh /usr/local` installs no system unit. Bigman then says that reader identification needs the package.

Upgrading the package restarts a helper that is on, so the new program runs; removing the package turns it off and deletes root's account-locking opt-in and the receipt-preview hook (the scripts are `packaging/linux/postinst` and `prerm`). Older Bigman versions copied the helper to `/usr/local/libexec/bigman/` with a unit of their own in `/etc/systemd/system`; the package moves that onto the packaged unit (kept on if it was on), and turning reader identification off, removing the package, or `sudo ./install.sh --uninstall PREFIX` deletes that unit and copy. A file of your own at `/etc/systemd/system/bigman-canary-helper.service`, such as a mask (`systemctl mask`) or a unit that runs something else, is never deleted: turning reader identification on or off then changes nothing and says why, and removing the package leaves it. `sudo ./install.sh --uninstall PREFIX` also deletes receipt-preview hooks that call that prefix's `bigman`.

The monitor connects to `/run/bigman-canary/helper.sock` and names its decoys. Each access then records the reader's PID, name, user and login user (who logged in, even through sudo), and for your own processes its command line, the processes that started it, and whether all of its code is root's. A decoy that is replaced (an atomic save, a restore, a copy moved over it) is marked again within a second, so reader identification does not quietly end. A process that exits before the helper reads `/proc` leaves only its PID.

The helper decides what a connection may do from the kernel's peer credentials, not from the request:

- It only watches regular files the connecting account owns, and gives one answer for every path it will not watch (missing, not a regular file, someone else's), so it cannot be used to find out what exists in folders closed to you.
- It shows a reader's executable path, command line and parent processes only for that account's own processes. For another account's process it gives the name, user and login user, what `/proc` shows anyone when it hides other users' processes (`hidepid`).
- It locks only the connecting account's own local account, and only after an administrator allowed that for the account. Choosing **Lock your account** for a decoy asks for your password once and adds your user ID to `/etc/bigman-canary/lock-uids` (root-owned; the exact commands are in the preview). Until then the helper refuses, whoever asks: an installed helper is not a way for any program running as you to lock you out. It runs `usermod` at most once a minute per account, answers "already locked" without running anything, and refuses root, system accounts and IDs above `UID_MAX`. Turning reader identification off removes the file.
- A connection is bounded: IDs of at most 64 bytes, 256 files per request, events passed on one kernel buffer at a time and dropped (and reported as lost) when the monitor is not reading. Each account gets four connections and the helper 64 in all; a connection that has not sent a whole first request within five seconds is closed (the five seconds are for the request, so sending it a byte at a time does not keep the connection open), and a kernel UID that is not an account on the computer (the subordinate ranges rootless containers map) gets none, so one person cannot hold every connection. The service runs with a capability bounding set, `MemoryMax=64M` and `TasksMax=256`.

Checked as real root in a container per distribution (Debian 12, Ubuntu 22.04 and 24.04, Fedora 44, Arch; `scripts/test-root-paths.sh`): the package scripts (moving an older version's copy onto the packaged unit and keeping it on, restarting it on upgrade, turning it off and deleting its files on removal), turning the packaged unit on and off with the exact commands Bigman's preview shows, the socket's owner and mode, the same answer for a file of someone else's and a missing one, four connections per account, the five-second idle limit, no connection for a UID with no account, and account locking: refused with no opt-in, a group-writable one, one the account owns or one that lists someone else, and done with root's (password locked, account expired). Not checked there, because a rootless container cannot: which process read a decoy (the kernel withholds the reader's PID from a fanotify group without CAP_SYS_ADMIN in the initial namespace, so the helper reports the access with no reader), `PrivateNetwork=yes` (systemd could not create a network namespace and went on without one) and the unit's memory and task limits under load; [organizations.md](organizations.md#checked-in-containers-and-what-needs-a-real-computer) has the commands to check those on a computer. If **Lock your account** fails after an update, the decoy's access log shows `usermod`'s own message.

Local monitoring cannot detect later use of a stolen token on a different computer. That needs a reachable callback service, either hosted by you or a provider; Bigman does not expose a network listener or provision one. This is optional and separate from account-free local detection.

To use an existing hosted token:

```sh
bigman canary create ~/Documents/backup-access.url --hosted-url https://YOUR-PROVIDER/YOUR-TOKEN
```

Use the HTTPS URL the provider gave you. This writes a shortcut and does not visit the URL. Opening the file as plain text does not necessarily activate the provider; following the URL does. Bigman does not embed tokens in live credentials, create cloud credentials, intercept HTTPS, or change certificate trust.

Enable persistent per-user services only after installing Bigman at a stable path:

```sh
bigman services                         # show exact unit contents
bigman services --apply                 # enable bigmand (with the monitor) and the daily signature update
bigman services --remove                # removal preview
bigman services --remove --apply
systemctl --user status bigmand.service bigman-update.timer
```

The monitor compares persistence snapshots every five minutes. Look through the first list of startup files and say you recognise it first. Existing state remains after disabling services.
