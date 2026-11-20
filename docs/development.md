# Data and development

> Part of the [Bigman README](../README.md).

State defaults to `$XDG_DATA_HOME/bigman` or `~/.local/share/bigman`. Use an absolute `--state /path/to/private-directory` for separate profiles/tests. Directories are mode 0700 and report/recovery files mode 0600. Writes use temporary files and atomic replacement. Existing broad-permission or symlinked state directories are refused. This protects against other ordinary users, not compromise of the same account or root.

The Cargo workspace has seven crates. `crates/core` holds the report model, private store, bounded process runner, daemon contract (`ipc`) and one module per check under `checks/`; it has no binaries and no UI. `crates/cli` is the `bigman` command; `bigman gui` opens the desktop app. `crates/daemon` is `bigmand`, the per-user daemon that runs every check for the app: it listens on `$XDG_RUNTIME_DIR/bigman/bigmand.sock` (mode 0600, peer uid checked; `BIGMAN_SOCKET` overrides the path), and a client that disconnects cancels its running check. `bigman daemon status` queries it. `crates/app` is the desktop app. `crates/native-host` is the browser native-messaging bridge. `crates/canary-helper` is the optional root service that names the process behind a canary access (see [canaries.md](canaries.md)); it depends only on libc and serde. `crates/admin` is `bigman-admin`, the administrator entry point every root change goes through: a closed set of named operations, one polkit action each (`packaging/linux/org.bigman.admin.policy` is its `--policy` output, and a test keeps them equal), installed by the packages at `/usr/libexec/bigman/bigman-admin`; it depends on libc, serde and the canary helper crate for the root-only rule. Rules have stable IDs and local evidence: `crates/core/src/rules/mod.rs` registers every rule with its explanation, remediation and the threats it covers, [docs/rules.md](rules.md) is generated from it, and `fixtures/<rule-id>/` holds a synthetic input that must fire exactly its listed rules (`cargo test -p bigman-core --test fixtures`). There is no telemetry from Bigman; explicitly launched upstream tools may have their own network behavior.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked
python3 tests/cli_integration.py target/debug/bigman
python3 tests/canary_onboarding.py target/debug/bigman
python3 tests/cli_golden.py target/debug/bigman
python3 tests/daemon_integration.py target/debug
python3 tests/export_integration.py target/debug
python3 tests/policy_integration.py target/debug
cd browser-extension && npm run check
```

Before a release, and after changing `crates/admin` or the policy, run every administrator operation as real root in containers (rootless Podman; run this one as yourself, not under `setpriv`, which Podman's setuid helpers need):

```sh
cargo build --locked
python3 tests/admin_containers.py target/debug          # fedora, debian and arch; or name some
```

On a desktop you are logged in to, run the tests under `setpriv --no-new-privs` (for example `setpriv --no-new-privs cargo test --locked`). The kernel then ignores setuid bits, so a test that reached the real `pkexec` or `sudo` by mistake fails with an error instead of putting a password prompt on the screen. A test that fails only under it has found a path to a real privileged program: fix that, not the guard. It does not stop a request over D-Bus that makes polkit ask (a `firewall-cmd --permanent` read, `systemctl start` of a system unit): tests and previews read system services only without interactive authorization (`busctl --allow-interactive-authorization=no`), and after a run `journalctl --since -1h | grep -i polkit` should show nothing from it.

### Desktop app

The desktop app lives in `crates/app`: a Tauri 2 shell (`src-tauri`) and a React + TypeScript UI (`ui`). It is a thin client of `bigmand`; it never runs a check itself and starts the daemon if it is not answering. Every state change is a previewed action (`crates/core/src/actions.rs`): the daemon describes exactly what will change, you confirm, then it applies.

```sh
# Fedora build dependencies for the Tauri shell
sudo dnf install webkit2gtk4.1-devel libsoup3-devel javascriptcoregtk4.1-devel libappindicator-gtk3-devel librsvg2-devel openssl-devel

cd crates/app/ui
npm ci --ignore-scripts
npm run dev:browser          # UI in a normal browser against fixture data (?scenario=calm|incomplete|empty|disconnected|managed|managed-error)
npm run check                # typecheck, lint, architecture rules, vitest
npm run build                # bundle the UI into crates/app/ui/dist
cd ../../..
cargo build                  # bigman, bigmand
cargo run -p bigman-app      # the desktop app, using the built UI
# Hot reload: npm --prefix crates/app/ui run dev, then cargo run -p bigman-app --no-default-features
```

`http://127.0.0.1:1420/#/gallery` shows every design-system component in every state, light and dark. The TypeScript types for the daemon contract are generated from the Rust types by `cargo test` into `crates/app/ui/src/ipc/generated`; never edit them by hand. `tests/app_smoke.mjs` drives the built app through `tauri-driver` (install it with `cargo install tauri-driver`; it needs `WebKitWebDriver`). `cargo deny check` enforces the licence policy in `deny.toml`.

`tests/cli_integration.py` uses synthetic files and a scanner contract fixture. The hardening parts of it and of `tests/daemon_integration.py` run administrator changes against stand-ins for `pkexec` and `systemctl` (`tests/hardening_fakes.py`): Bigman never looks programs for root up on PATH, so the tests point `BIGMAN_TEST_STAND_INS` at the stand-ins' folder. Only debug builds read that variable, and never in a process running as root; with it set, every program comes from that folder, and one owned by root or setuid is refused, so it cannot reach the real `pkexec`. A release build ignores the variable and would call the real `pkexec`, so both suites first ask each program they were given whether it honours it (`bigman-admin --test-stand-ins`, `bigmand --inspect-child test-stand-ins`, `bigman receipt --manager test-stand-ins`; `require_stand_ins` in `tests/hardening_fakes.py`) and stop before running anything when one does not: pass them `target/debug`, built without `--release`. Without a `bigman-admin` in that folder the daemon uses its fallback (one command through the stand-in `pkexec`); `tests/daemon_integration.py` also copies this build's `bigman-admin` there, so the same change goes through the real entry point (its `--explain` for the preview, the run with the previewed digest), as the user, with the stand-in programs. `crates/admin/tests/explain.rs` runs the built `bigman-admin --explain` for every operation and compares it with the library. `tests/admin_containers.py` boots Fedora 44, Debian trixie and Arch Linux containers with systemd as PID 1, copies the built programs and the policy in, owned by root, and for every operation checks the system before and after, that the run as root did exactly the steps the explanation as an ordinary user reported, its undo and its refusals; then, as an ordinary user with polkit's text agent, which action pkexec picks and the message it shows, a wrong password, the generic fallback action, systemd's own prompt for starting a system service, and `bigman harden` previewing and applying through pkexec. Hosts newer than those containers' glibc cannot run the host-built programs there. `tests/cli_golden.py` pins the exact text and JSON output of `doctor`, `inspect`, piped inspection and `packages` against `tests/golden/`; rerun it with `--update` only after an intentional output change. `tests/daemon_integration.py` drives the desktop app's workflows (scan, previewed quarantine and restore, inspection, package policy, baseline, canaries, history) against a real `bigmand` over its socket. `tests/export_integration.py` runs a real `bigmand` with event export on (the journald sink at a socket the test binds, never the real journal) and checks the records, that a token-shaped secret in a real entry is redacted in both sinks, the `item_closed` and `item_reopened` records of a real close and reopen, positions across a clean stop and a kill, rotation, lifecycle records and a failing sink; `tests/golden/export-sample.jsonl` holds the records `bigman export sample` prints, checked by `cargo test` and `cli_golden.py`. `tests/policy_integration.py` runs a real `bigmand` with `--policy-path` pointing at a policy file in a scratch folder (the test cannot own a file as root; that flag also accepts the account's own file and makes every heartbeat say so) and checks refused and accepted changes, live edits, each error case in status and heartbeat, the records and `bigman policy check`. `tests/canary_onboarding.py` exercises real monitoring, fresh-read verification, repeat setup, failure fallback and stop behavior; its service manager is a fixture so tests do not change the host’s login configuration. `scripts/test-root-paths.sh DIST` checks, as real root, what the other tests do with stand-ins: it installs the built packages in a rootless Podman container per distribution with systemd as PID 1 and no network, and runs the maintainer scripts, `systemctl --global enable` and presets, a login, a root-owned policy file, the journal sink against the real journald, the receipt hook in real package transactions and the canary helper's service ([releasing.md](releasing.md#building-packages-locally)). It changes nothing on the host, but takes about ten minutes per distribution, so it is not one of the checks above; the release workflow runs it. Rust tests exercise real inotify events and filesystem safeguards. Browser tests cover host parsing, Unicode, mismatches, exceptions, ClickFix rules and DOM mutations. `tests/browser_smoke.cjs` additionally exercises the built bundle with real Chrome click events using Playwright (set `BIGMAN_PLAYWRIGHT_MODULE` and optionally `BIGMAN_CHROME`). CI runs Rust/CLI and extension checks and builds an extension artifact.

The historical [review](../REVIEW.md) explains the original prototype and proposals. The README and these docs describe the implemented interfaces and their limits. Advanced host-wide credential-read attribution, privileged on-access blocking, incident cleanup, Windows/macOS support, provider-side token provisioning and enterprise monitoring servers are not implemented or implied by this release. Event export ([export.md](export.md)) only writes records locally for an organization's own log collector, and managed settings ([organizations.md](organizations.md)) are a root-owned file the per-user daemon reads, not a server.
