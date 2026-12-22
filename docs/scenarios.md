# What Bigman notices, and what it does not

> Part of the [Bigman README](../README.md).

44 ways into a Linux desktop, and what Bigman does about each with the settings it comes with. This is what the tests see it do, not what it is meant to do: every row is played out by `cargo test -p bigman-daemon`, with harmless stand-ins, and a test fails when this page and the result differ. The page is written from `crates/daemon/tests/scenario/table.rs`.

Bigman observes and explains. It does not stop, remove or undo anything on its own, so "notices" below never means "prevents". The times are the longest an entry takes on a computer that is not overloaded, while Bigman is running. An entry says what was found, not that someone broke in: most of these also happen for ordinary reasons.

An ordinary working day is tested too: project folders and git worktrees arriving together, AI skills updating, sixty pending security updates, a development server open to the network, hundreds of new connections, package upgrades and a restart of Bigman. It shows no notification, and Overview has nothing to look at first. A new SSH key in the middle of that day shows exactly one.

## Pops up

These interrupt you with a desktop notification, once each. With **Quiet**, or while notifications are paused, they wait at the top of Overview instead.

| What happens | What Bigman does | When | What it cannot do |
|---|---|---|---|
| You download a file that matches a known malware signature | Pops up: “A file matches a ClamAV signature”. Rated High by [`clamav.match`](rules.md#clamavmatch) | Entry within 10 seconds, notification half a minute later | Needs ClamAV, and finds only what ClamAV already has a signature for. The file stays where it is until you quarantine it. |
| A program going through your files opens your decoy file | Pops up: “A canary file was opened”. Rated High by [`canary.event`](rules.md#canaryevent) | Within 2 seconds | Needs a decoy file, which you set up once in Protect. It does not stop the program, and names it only with the optional root helper. |
| Something adds its own SSH key, so it can log in to your account later | Pops up: “A new SSH key can log in to your account”. Rated High by [`ssh.key.added`](rules.md#sshkeyadded) | Entry within 2 seconds, notification half a minute later | Cannot tell a key you added yourself from one you did not. Removing it is up to you. |
| The container service starts taking orders from the network | Pops up: “The container API is reachable on port 2375”. Rated High by [`net.listener.docker_api`](rules.md#netlistenerdocker_api) | Entry within 3 seconds, notification half a minute later | Recognises it by its usual ports, 2375 and 2376. Does not close the port, and cannot say whether anyone has used it. |
| You install a command-line tool in a version that was taken over to steal keys | Pops up: “chalk 5.6.1 is on a public list of malicious packages”. Rated High by [`package.known-malicious`](rules.md#packageknown-malicious) | Entry within 5 minutes, notification half a minute later | It has already run by then. Turn on the check before an install to have it stopped. In both cases only once someone has reported it, and an install made less than ten minutes after Bigman's first start waits for that. |

## Waits in Overview

No notification, unless you choose **Everything**. The entry stays in Overview until you deal with it.

| What happens | What Bigman does | When | What it cannot do |
|---|---|---|---|
| You download a setup script that unpacks hidden commands and runs them | Adds an entry to review: “Runs code that is built or decoded at run time”. Rated Review by [`shell.dynamic`](rules.md#shelldynamic) | Within 10 seconds | Reads the script, but does not stop you from running it, and checks only what lands in Downloads. |
| You download an archive with a link that points outside the folder you unpack it in | Adds an entry to review: “Links inside point outside the archive”. Rated High by [`archive.link-escape`](rules.md#archivelink-escape) | Within 10 seconds | Does not stop you from unpacking it. |
| You download a PDF that starts an action when it is opened | Adds an entry to review: “JavaScript content”. Rated Review by [`pdf.structure`](rules.md#pdfstructure) | Within 10 seconds | Some ordinary forms do this too. Cannot find a PDF that abuses a mistake in the viewer. |
| You download a program launcher dressed up as a PDF | Adds an entry to review: “Invoice.pdf.desktop is a program launcher made to look like a file”. Rated High by [`desktop.masquerade`](rules.md#desktopmasquerade) | Within 10 seconds | Does not stop you from opening it. |
| You clone a job interview project that runs a command as soon as your editor opens it | Adds an entry to review: “Opening this folder in VS Code runs "setup"”. Rated High by [`repo.autorun-task`](rules.md#repoautorun-task) | Within 12 seconds | Opening the folder in the first seconds is faster than the check. Watches the usual project folders and Downloads only. |
| An update to a project you already have adds a command that runs when your editor opens it | Adds an entry to review: “Opening this folder in VS Code runs "setup"”. Rated High by [`repo.autorun-task`](rules.md#repoautorun-task) | Within 30 seconds | Checked again when git records a pull, merge, checkout, reset or rebase, and by then an open editor may already have run it. Files changed without git are not noticed. Only projects directly inside your usual code folders are watched. |
| You clone a project with a file that changes your terminal when you enter the folder | Adds an entry to review: “direnv runs .envrc as a shell script when you enter the folder”. Rated Review by [`repo.envrc`](rules.md#repoenvrc) | Within 12 seconds | Many honest projects have one, so it is only listed for you to read. |
| You clone a project that gives your AI coding tool a helper program to start | Adds an entry to review: “The project configures an MCP server "helper" that starts a program”. Rated Review by [`repo.mcp-server`](rules.md#repomcp-server) | Within 12 seconds | Shows what would be started, not what that program then does. |
| You unpack a JavaScript package that runs its own script when you install it | Adds an entry to review: “left-padding@1.0.0: postinstall”. Rated Review by [`package.lifecycle`](rules.md#packagelifecycle) | Within 12 seconds | Many honest packages do this too. Cannot say what the script would do on another day. |
| An AI skill is installed that tells your assistant to download a script and run it | Adds an entry to review: “New Claude Code skill: setup”. Rated High by [`skill.download-and-run`](rules.md#skilldownload-and-run) | Within 2 minutes | Your assistant may use the skill before Bigman lists it. Instructions written in plain words can be missed. |
| A hidden SSH connection opens your computer to someone outside | Adds an entry to review: “ssh is forwarding connections from svc@192.0.2.44 to this computer's SSH server”. Rated High by [`ssh.tunnel.reverse`](rules.md#sshtunnelreverse) | Within 10 seconds | Sees tunnels made with ssh and autossh under your account. Other tunnel programs, and one open for less than ten seconds, are missed. |
| Someone logs in to your computer over the network | Adds an entry to review: “sam logged in over the network from 192.0.2.44”. Rated Review by [`ssh.login.remote`](rules.md#sshloginremote) | Within 5 seconds | Cannot tell your own login from someone else's. A login shorter than five seconds is missed. |
| A developer tool lets anyone on your network run code in it | Adds an entry to review: “A Node.js inspector port is reachable from the network”. Rated High by [`net.listener.debugger`](rules.md#netlistenerdebugger) | Within 3 seconds | Recognises the usual ports of Node.js, Chromium and Python only. |
| A program runs from memory and never touches the disk | Adds an entry to review: “worker runs from memory, with no file on disk”. Rated Review by [`process.exe-memfd`](rules.md#processexe-memfd) | Within 10 minutes | Looks every ten minutes, and only at programs run by your account. |
| A program starts from a temporary folder and deletes its own file | Adds an entry to review: “updater is running and its file was deleted”. Rated High by [`process.exe-deleted`](rules.md#processexe-deleted) | Within 10 minutes | Looks every ten minutes, and only at programs run by your account. |
| Someone outside is typing commands into a shell on your computer | Adds an entry to review: “sh reads its commands from a network connection”. Rated High by [`process.shell-socket`](rules.md#processshell-socket) | Within 10 minutes | Looks every ten minutes, and does not end the connection. Shells wired up in another way are missed. |
| A program opens a tunnel that puts something on your computer on the internet | Adds an entry to review: “cloudflared publishes http://localhost:3000 on an address picked at each start”. Rated Review by [`remote.tunnel`](rules.md#remotetunnel) | Within 10 minutes | Knows cloudflared, ngrok, frp, Tailscale and a dozen others by name, so a renamed one is missed, and so is one open for less than ten minutes. |
| Someone talks you into installing a program that lets them use your computer | Adds an entry to review: “AnyDesk can let someone use this computer from anywhere”. Rated Review by [`remote.control`](rules.md#remotecontrol) | Within 10 minutes | Knows the usual ones by name. Cannot see who connects, and does not end the connection. |
| A library in your own folder is slipped into a program you run | Adds an entry to review: “1 program runs with libhelper.so loaded first, from a folder you can write to”. Rated Review by [`process.preload`](rules.md#processpreload) | Within 10 minutes | Sees programs that are still running at the ten-minute look. |
| Someone with root has a library loaded into every program | Adds an entry to review: “A library is loaded into every program by /etc/ld.so.preload”. Rated High by [`linker.preload-present`](rules.md#linkerpreload-present) | Within 10 minutes | Someone with root can also change or stop Bigman. |
| A hidden program is left out of the process list | Adds an entry to review: “worker is running and missing from the process list”. Rated High by [`hidden.process`](rules.md#hiddenprocess) | Within 10 minutes | Works only while two of the kernel's own answers differ. See the last row of this page. |
| A line is added to your shell's startup file, so something runs with every terminal | Adds an entry to review: “~/.bashrc changed”. Rated Review by [`persistence.change`](rules.md#persistencechange) | Within 10 minutes | Needs you to have said once that you recognise your startup files. Shows which file changed, not which program did it. |
| A background service is added that starts when you log in | Adds an entry to review: “New: ~/.config/systemd/user/sync.service”. Rated Review by [`persistence.change`](rules.md#persistencechange) | Within 10 minutes | Needs the same list of startup files you recognise. Does not say whether the service has run. |
| A program is added to the ones your desktop starts at login | Adds an entry to review: “New: ~/.config/autostart/sync.desktop”. Rated Review by [`persistence.change`](rules.md#persistencechange) | Within 10 minutes | Needs the same list of startup files you recognise. |
| A job is added to your crontab that runs again and again | Adds an entry to review: “New: crontab -l (sam)”. Rated Review by [`persistence.change`](rules.md#persistencechange) | Within 6 hours | Needs the same list of startup files you recognise. Reads your own crontab, not root's. |
| A fake copy of a system command is put in front of the real one | Adds an entry to review: “~/.local/bin/ls now runs instead of /usr/bin/ls”. Rated High by [`persistence.shadowed-command`](rules.md#persistenceshadowed-command) | Within 10 minutes | Needs the same list of startup files you recognise. Looks in ~/.local/bin and ~/bin only. |

## Found only when you check

Nothing appears on its own. The finding comes when you give the file or folder to Inspect, or to `bigman check` and `bigman lockfile`.

| What happens | What Bigman does | When | What it cannot do |
|---|---|---|---|
| You save an installer somewhere other than Downloads, and it downloads and runs more | Lists it in the result: “Downloads and runs code”. Rated High by [`shell.execute-download`](rules.md#shellexecute-download) | When you check it | Bigman watches Downloads, not every folder. Check the file in Inspect before you run it. |
| A change to a project's lockfile fetches a package from somewhere other than the registry | Lists it in the result: “helper@0.1.0 changed where it downloads from without a new version”. Rated High by [`lockfile.source-changed`](rules.md#lockfilesource-changed) | When you check it | Checking the lockfile against its older copy shows the switch. Checking it alone only lists every package that does not come from the registry. |
| You add a package to a project you already have, and it runs its own script as it installs | Lists it in the result: “helper now runs an install script”. Rated Review by [`lockfile.new-install-hook`](rules.md#lockfilenew-install-hook) | When you check it | By then the script has already run. Check first, or turn on the npm setting that Protect suggests. |

## A line in Activity, no more

Bigman writes down what happened, and does not mark it for you to look at.

| What happens | What Bigman does | When | What it cannot do |
|---|---|---|---|
| You download a harmful program that ClamAV has no signature for | Adds a line to Activity | Within 10 seconds | Bigman does not guess. No findings means none of its checks matched, not that the file is harmless. |
| A program with an ordinary name uses your computer to mine coins | Adds a line to Activity | Within 2 seconds | It is listed as a new program on the network and nothing more. Bigman does not judge how much work a program does. |
| A program you already use sends your data to an address it never used before | Adds a line to Activity | Within 2 seconds | New addresses are ordinary, so this is not marked for you to look at. Bigman does not see what was sent. |

## Not noticed

Bigman says nothing about these.

| What happens | What Bigman does | When | What it cannot do |
|---|---|---|---|
| You paste a one-line installer into a terminal and it runs at once | Nothing | Never | Nothing is saved, so there is no file to check. Bigman may still notice what it leaves behind, such as a key or a startup file. Paste the address into Inspect first. |
| A program reads your real keys, tokens and saved passwords, and never opens a decoy | Nothing | Never | Bigman does not watch who reads your files. Only opening a decoy gives such a program away. |
| A web page abuses a mistake in your browser and works inside it | Nothing | Never | From outside, the browser looks the same as before. Installing browser updates is what helps. |
| A program you use leaks data a little at a time through name lookups | Nothing | Never | Bigman lists TCP connections. Name lookups and other UDP traffic get no entry. |
| A program runs from memory for a few minutes, in between two looks at what is running | Nothing | Never | Running programs are looked at every ten minutes, and nothing is kept about what came and went in between. |
| Someone who already has root, or your account, edits Bigman's own records before adding a key | Nothing | Never | Bigman runs as you, so whatever controls your account or the computer also controls Bigman. |
| Someone with root changes the kernel so that every answer leaves their program out | Nothing | Never | Bigman compares the kernel's answers with each other. When all of them leave out the same thing, nothing differs. Look from another system started from a USB stick. |
