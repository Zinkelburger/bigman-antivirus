# What Bigman notices, and what it does not

> Part of the [Bigman README](../README.md).

{count} ways into a Linux desktop, and what Bigman does about each with the settings it comes with. This is what the tests see it do, not what it is meant to do: every row is played out by `cargo test -p bigman-daemon`, with harmless stand-ins, and a test fails when this page and the result differ. The page is written from `crates/daemon/tests/scenario/table.rs`.

Bigman observes and explains. It does not stop, remove or undo anything on its own, so "notices" below never means "prevents". The times are the longest an entry takes on a computer that is not overloaded, while Bigman is running. An entry says what was found, not that someone broke in: most of these also happen for ordinary reasons.

An ordinary working day is tested too: project folders and git worktrees arriving together, AI skills updating, sixty pending security updates, a development server open to the network, hundreds of new connections, package upgrades and a restart of Bigman. It shows no notification, and Overview has nothing to look at first. A new SSH key in the middle of that day shows exactly one.
