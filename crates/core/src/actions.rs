//! Every state-changing workflow as an `Action`: `preview` says exactly what will
//! change without changing anything, `apply` does it. The CLI, the daemon and the
//! desktop app all go through these, so a preview can never drift from the change.
use crate::{
    checks::{
        canary, changes, disposable, guard, hardening, hooks, inspect, packages, respawn, running,
        scan, setup, skills,
    },
    model::Report,
    runner::Cancel,
    store::Store,
};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum Action {
    /// Install an optional tool group from the distribution repositories via polkit.
    InstallTool {
        tool: String,
    },
    /// Install (or remove) the package-manager hook that previews receipts.
    ReceiptHook {
        remove: bool,
    },
    /// Put a line in your shell's startup files (or take it out) that asks
    /// Bigman before npm, pip and the like install something.
    PackageGuard {
        remove: bool,
    },
    /// Join (or leave) systemd-journal so SELinux and AppArmor denials can be read.
    JournalAccess {
        remove: bool,
    },
    /// Install (or remove) the per-user collector, monitor and daily signature update units.
    Services {
        remove: bool,
    },
    /// Write `ignore-scripts=true` to a project's `.npmrc`, keeping a backup.
    PackagePolicy {
        path: PathBuf,
    },
    /// Save a reviewed startup inventory as the baseline.
    AcceptBaseline {
        report: String,
    },
    /// Put back the baseline the last acceptance replaced.
    RestorePreviousBaseline,
    /// Record the version of a skill or plugin an inventory report showed as
    /// reviewed. Refused when it changed since.
    ApproveSkill {
        report: String,
        key: String,
    },
    /// Take back that you recognise a skill, restoring the version recognised before.
    RevokeSkillApproval {
        key: String,
    },
    /// Record a row of a Running system report as one you recognise, pinned to
    /// what it is now. Refused when it changed since the report.
    MarkKnown {
        report: String,
        key: String,
    },
    /// Take that back, restoring what was recognised before.
    ForgetKnown {
        key: String,
    },
    /// Ask one of your programs to stop (SIGTERM), then watch for a minute for
    /// anything that starts it again. `start` is its start time from the
    /// programs list, so a reused process ID is refused.
    StopAndWatch {
        pid: u32,
        start: u64,
    },
    /// Start a program stopped by StopAndWatch again, the way it ran.
    StartAgain {
        report: String,
    },
    /// Move a scan finding into private quarantine.
    Quarantine {
        report: String,
        index: usize,
    },
    /// Put a quarantined file back at its original path.
    Restore {
        id: String,
    },
    /// Run an inspected installer, by exact hash, in the offline sandbox.
    Rehearse {
        report: String,
        sha256: String,
    },
    /// Open a terminal with a shell in a disposable container holding a copy of
    /// a folder or file.
    OpenContainer {
        path: PathBuf,
        offline: bool,
        port: Option<u16>,
    },
    /// Create (or reuse) a local decoy, start monitoring and verify a real read.
    ArmCanary {
        path: PathBuf,
        session_only: bool,
        /// What else happens when the decoy is touched.
        #[serde(default)]
        responses: canary::Responses,
    },
    /// Change what happens when a decoy is touched.
    CanaryResponses {
        id: String,
        responses: canary::Responses,
    },
    /// Install (or remove) the optional root service that names the process and
    /// user behind each canary access.
    CanaryHelper {
        remove: bool,
    },
    StartMonitor {
        session_only: bool,
    },
    StopMonitor {
        session_only: bool,
    },
    /// Save a provider's hosted token URL as a shortcut file.
    CreateHostedCanary {
        path: PathBuf,
        url: String,
    },
    /// Stop watching a decoy; the file stays on disk.
    DisarmCanary {
        id: String,
    },
    /// Register the browser extension's native-messaging host: for Firefox, and
    /// for Chrome and Chromium too when a Chrome extension ID is given.
    RegisterNativeHost {
        extension_id: Option<String>,
    },
    /// Make a hardening suggestion's change. The daemon works out the change
    /// from the computer's current state; the id only says which suggestion.
    Harden {
        id: String,
    },
    /// Reverse a hardening change Bigman made, from its record.
    UndoHardening {
        id: String,
    },
    /// Stop (or resume) suggesting a hardening change.
    KeepSetting {
        id: String,
        keep: bool,
    },
    /// Replace the export settings: where Bigman's records go and what they
    /// carry. bigmand previews and applies it, since it keeps the settings and
    /// builds the sample record from the timeline.
    Export {
        settings: crate::export::ExportSettings,
    },
}

/// What an action will do, shown before anything happens.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct ActionPlan {
    pub title: String,
    /// The confirm button's label: "Quarantine", "Install", "Accept".
    pub verb: String,
    /// One plain sentence: what changes.
    pub summary: String,
    /// Exact commands, file contents or paths, shown verbatim.
    pub details: String,
    /// How to undo it, when the subsystem allows.
    pub undo: Option<String>,
    /// True when the change runs code the user has not reviewed (the installer
    /// rehearsal); the UI asks for an explicit acknowledgment.
    pub careful: bool,
    /// Plain facts the decision rests on, shown above `details`.
    pub facts: Vec<PlanFact>,
    /// One plain sentence after the summary: a limit the reader should know.
    pub note: Option<String>,
    /// The label over `details`, when "Exactly what changes" does not fit.
    pub details_label: Option<String>,
    /// Present when the change reaches root: the fingerprint of exactly this
    /// preview and what it would run as root. Apply sends it back, and the
    /// change is refused if what would run no longer matches what was shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct PlanFact {
    pub label: String,
    pub value: String,
}

/// What an action did.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ActionOutcome {
    pub message: String,
    pub report: Option<Report>,
    /// The action that reverses this one, offered as Undo in the result.
    pub undo: Option<Action>,
}

/// For actions on settings that bigmand keeps in its event store.
const DAEMON_ONLY: &str =
    "This change is made by bigmand; ask it through the app or `bigman export set`.";

fn plan(
    title: &str,
    verb: &str,
    summary: impl Into<String>,
    details: impl Into<String>,
) -> ActionPlan {
    ActionPlan {
        title: title.into(),
        verb: verb.into(),
        summary: summary.into(),
        details: details.into(),
        undo: None,
        careful: false,
        facts: vec![],
        note: None,
        details_label: None,
        fingerprint: None,
    }
}

/// The plan of a change made as root: `summary`, then who asks for what; the
/// password prompt, the polkit action and the command line as facts; and the
/// commands as Bigman's administrator helper reports it will run them (or, with
/// no helper installed, the one command pkexec runs).
fn admin_plan(
    op: &bigman_admin::ops::Op,
    title: &str,
    verb: &str,
    summary: impl Into<String>,
) -> Result<ActionPlan> {
    let shown = crate::privileged::explain(op)?.shown()?;
    Ok(ActionPlan {
        facts: shown
            .facts
            .into_iter()
            .map(|(label, value)| PlanFact { label, value })
            .collect(),
        details_label: Some(shown.details_label),
        ..plan(
            title,
            verb,
            format!("{}\n\n{}", summary.into(), shown.who),
            shown.details,
        )
    })
}

fn message(text: impl Into<String>) -> ActionOutcome {
    ActionOutcome {
        message: text.into(),
        report: None,
        undo: None,
    }
}

fn with_report(text: impl Into<String>, report: Report) -> ActionOutcome {
    ActionOutcome {
        report: Some(report),
        ..message(text)
    }
}

fn undoable(outcome: ActionOutcome, undo: Action) -> ActionOutcome {
    ActionOutcome {
        undo: Some(undo),
        ..outcome
    }
}

/// The startup entries a persistence report would accept, one per line.
fn baseline_entries(report: &Report) -> String {
    let label = |rule: &str| match rule {
        "persistence.change" | "persistence.package_update" => "Changed",
        "persistence.owned_modified" | "persistence.sensitive_modified" => {
            "Differs from its package"
        }
        "persistence.privilege" => "Gained privileges",
        "persistence.metadata" => "Permissions changed",
        "persistence.removed" => "Removed",
        "persistence.initial" => "Recorded",
        "persistence.extension-new" => "New extension",
        "persistence.extension-updated" => "Extension updated",
        "persistence.extension-modified" => "Extension code changed",
        "persistence.shadowed-command" => "Hides a system command",
        _ => "Entry",
    };
    // A first inventory lists every entry once; the attribution notes repeat paths.
    let initial = report
        .findings
        .iter()
        .any(|f| f.rule == "persistence.initial");
    report
        .findings
        .iter()
        .filter(|f| !initial || f.rule == "persistence.initial")
        .map(|f| {
            let path = f.evidence.lines().next().unwrap_or_default();
            format!("{}: {path}", label(&f.rule))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The responses a canary action sets, as plan facts.
fn response_facts(r: &canary::Responses) -> Vec<PlanFact> {
    let mut chosen = r.describe();
    if chosen.is_empty() {
        chosen.push("Nothing else".into());
    }
    vec![
        PlanFact {
            label: "Always".into(),
            value: "Log the access and show a notification".into(),
        },
        PlanFact {
            label: "Then, in order".into(),
            value: chosen.join("\n"),
        },
    ]
}

/// Whether a canary change needs root first: its responses lock the account
/// and root has not yet let the helper do that for this account. The helper
/// refuses until then, whoever asks: without this, any program running as you
/// could have the installed helper lock you out.
fn lock_opt_in(r: &canary::Responses) -> bool {
    r.lock_account && canary::helper::installed() && !canary::helper::lock_allowed()
}

/// Adds that step to a plan, so the password prompt is expected and what it
/// says and runs is on screen before it appears.
fn with_lock_opt_in(mut p: ActionPlan, r: &canary::Responses) -> Result<ActionPlan> {
    if lock_opt_in(r) {
        let shown = crate::privileged::explain(&bigman_admin::ops::Op::LockAllow)?.shown()?;
        p.summary.push_str(&format!("\n\n\"Lock your account\" only works after an administrator allows the reader-identification helper to lock this account; until then the helper refuses. {}", shown.who));
        p.details.push_str(&format!(
            "\n\nRun once, to allow account locking:\n{}\n\n{}:\n{}",
            shown
                .facts
                .iter()
                .map(|(label, value)| format!("{label}: {value}"))
                .collect::<Vec<_>>()
                .join("\n"),
            shown.details_label,
            shown.details
        ));
    }
    Ok(p)
}

/// What a reader of a canary plan needs to know before agreeing: every cost
/// of the chosen responses, not only the first.
fn response_note(r: &canary::Responses) -> Option<String> {
    response_notes(r, canary::lock_warning_here())
}

fn response_notes(r: &canary::Responses, lock_warning: Option<String>) -> Option<String> {
    let mut notes: Vec<String> = vec![];
    if r.lock_account {
        notes.push("Locking applies only when your own account touched the decoy. Your password, sudo and SSH logins then stop working until an administrator unlocks the account.".into());
        notes.extend(lock_warning);
        if r.lock_screen || r.log_out {
            notes.push("With Lock the screen or Log out also chosen, you cannot get back into this session either.".into());
        }
    }
    if r.log_out {
        notes.push("Logging out ends every program you run, Bigman's monitor included, until you log back in. It needs reader identification, and a decoy that logged you out waits ten minutes before it can do so again.".into());
    }
    if r.any() {
        notes.push("A backup tool or anything else that reads the decoy sets these off too. A file manager, file chooser or search indexer that reader identification names does not, and neither does Bigman's own Test read.".into());
    }
    (!notes.is_empty()).then(|| notes.join(" "))
}

fn scan_item(store: &Store, report: &str, index: usize) -> Result<scan::ScanItem> {
    let items = scan::inventory(store, report)?;
    let item = items.get(index).context("That scan item does not exist")?;
    if !item.detected {
        bail!("Only files with a scan finding can be quarantined");
    }
    Ok(item.clone())
}

fn quarantined(store: &Store, id: &str) -> Result<scan::Quarantined> {
    scan::quarantined(store)?
        .into_iter()
        .find(|q| q.id == id)
        .context("Unknown quarantine ID")
}

fn container_plan(
    path: &std::path::Path,
    offline: bool,
    port: Option<u16>,
) -> Result<disposable::Plan> {
    disposable::plan(
        path,
        disposable::Options {
            offline,
            ports: port.into_iter().collect(),
            ..Default::default()
        },
    )
}

fn paths(list: &[PathBuf]) -> String {
    list.iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What `action` would do, shown before anything happens. A change that
/// reaches root carries the fingerprint an Apply must send back.
pub fn preview(action: &Action, store: &Store) -> Result<ActionPlan> {
    let (plan, intents) = crate::privileged::recording(|| preview_inner(action, store));
    let mut plan = plan?;
    if !intents.is_empty() {
        plan.fingerprint = Some(fingerprint(&plan, &intents));
    }
    Ok(plan)
}

/// The fingerprint of a preview that reaches root: everything it shows, and
/// each operation's or command's steps as the entry point worked them out.
fn fingerprint(plan: &ActionPlan, intents: &crate::privileged::Intents) -> String {
    let shown = ActionPlan {
        fingerprint: None,
        ..plan.clone()
    };
    let root: Vec<_> = intents.iter().collect();
    let text = serde_json::json!({ "plan": shown, "root": root }).to_string();
    crate::store::digest(text.as_bytes())
}

/// Applies `action` as the preview whose fingerprint is `expect` showed it.
/// When the change reaches root, the preview is worked out again first and
/// the change is refused unless it is the same (`privileged::CHANGED`), or
/// when there is no fingerprint at all (`privileged::PREVIEW_FIRST`); root
/// may then run only what that preview showed. Other changes apply as they are.
pub fn apply_previewed(
    action: &Action,
    store: &Store,
    stop: &Cancel,
    expect: Option<&str>,
) -> Result<ActionOutcome> {
    let (plan, intents) = crate::privileged::recording(|| preview_inner(action, store));
    if intents.is_empty() {
        return apply(action, store, stop);
    }
    let now = fingerprint(&plan?, &intents);
    match expect {
        None => bail!(crate::privileged::PREVIEW_FIRST),
        Some(e) if e != now => bail!(crate::privileged::CHANGED),
        Some(_) => crate::privileged::previewed(intents, || apply(action, store, stop)),
    }
}

fn preview_inner(action: &Action, store: &Store) -> Result<ActionPlan> {
    Ok(match action {
        Action::Export { .. } => bail!(DAEMON_ONLY),
        Action::ReceiptHook { remove } => ActionPlan {
            undo: Some(if *remove {
                "Turn the preview on again from Setup.".into()
            } else {
                "Undo removes the hook file again.".into()
            }),
            ..admin_plan(
                &hooks::operation(*remove),
                if *remove { "Stop previewing package changes" } else { "Preview package changes before they happen" },
                if *remove { "Remove the hook" } else { "Install the hook" },
                if *remove {
                    "Delete Bigman's hook file. The package manager stops asking Bigman before a transaction; receipts afterwards continue."
                } else {
                    "Add a hook so the package manager shows each transaction's receipt in Bigman first, with Continue and Abort. It continues on its own after a minute, so unattended upgrades never wait, and it continues whenever Bigman is not running or cannot read a package."
                },
            )?
        },
        Action::PackageGuard { remove } => ActionPlan {
            undo: Some(if *remove {
                "Turn it on again from Setup.".into()
            } else {
                "Undo takes the line out again; so does bigman guard off.".into()
            }),
            note: (!*remove).then(|| format!("With npm older than 11.10, releases from the last {} days are left out too, because a hijacked release is usually found within days. A security fix waits as well; to take the newest once, and leave Bigman out, write command npm install NAME.", guard::WAIT)),
            ..plan(
                if *remove { "Stop checking packages before an install" } else { "Check packages before they are installed" },
                if *remove { "Turn off" } else { "Turn on" },
                if *remove {
                    "Take Bigman's line out of your shell's startup files. Bigman still looks up what you installed afterwards."
                } else {
                    "From the next terminal you open, npm, npx, pnpm, yarn, bun, pip, pipx, uv and cargo ask Bigman before they install something. Bigman looks the packages up in the public list of malicious ones, on this computer, and stops the command only when one is on it. If Bigman is missing or has no answer, the command runs as always. Scripts, editors and other programs are not changed."
                },
                guard::preview(store, *remove)?,
            )
        },
        Action::Harden { id } => {
            let (s, work, _) = hardening::find(store, id, &crate::runner::cancel())?;
            let verb = match &s.fix {
                hardening::Fix::Bigman { verb, .. } => verb.clone(),
                _ => "Change".into(),
            };
            let shown = match &work {
                // Paragraphs: what it costs, then who runs the commands below.
                hardening::Work::User(c) => plan(
                    &s.title,
                    &verb,
                    format!("{}\n\n{}", s.tradeoff, c.who()),
                    c.describe(),
                ),
                hardening::Work::Admin(op) => admin_plan(op, &s.title, &verb, s.tradeoff.clone())?,
            };
            ActionPlan {
                undo: Some(format!(
                    "Offered right after the change, and later under Changed by Bigman (bigman harden {id} --undo), each with its own preview."
                )),
                ..shown
            }
        }
        Action::UndoHardening { id } => {
            let (a, work) = hardening::undo_plan(store, id)?;
            let title = format!("Undo: {}", a.title);
            let summary = "Put the setting back the way it was before Bigman changed it.";
            let shown = match &work {
                hardening::Work::User(c) => plan(&title, "Undo", format!("{summary}\n\n{}", c.who()), c.describe()),
                hardening::Work::Admin(op) => admin_plan(op, &title, "Undo", summary)?,
            };
            ActionPlan {
                note: Some("Bigman works these commands out itself. Its record of the change holds only the old values, never commands to run.".into()),
                ..shown
            }
        }
        Action::KeepSetting { id, keep } => {
            let title = hardening::review(store, &crate::runner::cancel())?
                .suggestions
                .into_iter()
                .find(|s| s.id == *id)
                .map(|s| s.title)
                .context("This suggestion no longer applies: the setting may have changed since you last looked")?;
            ActionPlan {
                undo: Some(if *keep {
                    format!("Take back… under Left as it is, or in Activity › Decisions (bigman harden {id} --suggest-again).")
                } else {
                    format!("Leave as it is… on the suggestion (bigman harden {id} --keep).")
                }),
                ..plan(
                    &if *keep {
                        format!("Leave as it is: {title}")
                    } else {
                        format!("Take back: {title}")
                    },
                    if *keep { "Leave as it is" } else { "Take back" },
                    if *keep {
                        "Bigman stops counting this suggestion and lists it under Left as it is. Nothing on this computer changes."
                    } else {
                        "Bigman suggests this again and counts it until you make the change or leave it as it is. Nothing on this computer changes."
                    },
                    "",
                )
            }
        },
        Action::JournalAccess { remove } => ActionPlan {
            undo: Some(if *remove {
                "Join the group again from Setup.".into()
            } else {
                "Undo removes you from the group again.".into()
            }),
            ..admin_plan(
                &setup::journal_operation(*remove),
                if *remove { "Stop reading the system journal" } else { "Read SELinux and AppArmor denials" },
                if *remove { "Leave the group" } else { "Join the group" },
                if *remove {
                    "Remove your account from systemd-journal. Bigman stops collecting denials from your next login."
                } else {
                    "Add your account to systemd-journal, the group that may read the system journal. Bigman then turns denials into plain sentences in Activity. Your account can also read other system logs; nothing gains write access. It takes effect at your next login."
                },
            )?
        },
        Action::InstallTool { tool } => {
            let op = setup::tool_operation(tool)?;
            let label = match &op {
                bigman_admin::ops::Op::ToolInstall(t) => t.label,
                _ => tool.as_str(),
            };
            ActionPlan {
                undo: Some("Remove the packages with your package manager if you no longer want them.".into()),
                ..admin_plan(
                    &op,
                    "Install optional tools",
                    "Install",
                    format!("Install {label} from your distribution's configured repositories."),
                )?
            }
        }
        Action::Services { remove } => ActionPlan {
            undo: Some(if *remove {
                "Install the services again from Setup.".into()
            } else {
                "Undo removes them again.".into()
            }),
            ..plan(
                if *remove { "Remove background services" } else { "Install background services" },
                if *remove { "Remove" } else { "Install" },
                match (*remove, setup::uses_packaged_units(store)) {
                    (true, false) => "Stop and remove Bigman's per-user collector and daily update units; the canary monitor runs inside the collector and stops with it. Reports, the timeline and canary files stay.",
                    (true, true) => "Stop the collector and the daily update for your account and stop them starting at login; the canary monitor runs inside the collector and stops with it. The units stay installed by the Bigman package. Reports, the timeline and canary files stay.",
                    (false, false) => "Write and enable per-user units so these start when you log in, not only when you open Bigman: the collector daemon (Activity, Network history, the Downloads and project watches, and the canary and startup monitor if it is on), and a daily timer that downloads ClamAV signatures on a day bigmand did not (bigmand owns that schedule; the timer follows Update malware signatures too). Nothing system-wide.",
                    (false, true) => "Turn on, for your account, the units the Bigman package installed, so these start when you log in, not only when you open Bigman: the collector daemon (Activity, Network history, the Downloads and project watches, and the canary and startup monitor if it is on), and a daily timer that downloads ClamAV signatures on a day bigmand did not (bigmand owns that schedule; the timer follows Update malware signatures too). Nothing system-wide.",
                },
                setup::services(store, false, *remove, &crate::runner::cancel())?,
            )
        },
        Action::PackagePolicy { path } => ActionPlan {
            undo: Some("Delete the added lines from .npmrc; an existing file is backed up next to it first.".into()),
            ..plan(
                "Disable automatic install scripts",
                "Write .npmrc",
                "Add ignore-scripts=true to this project's .npmrc so npm and pnpm do not run lifecycle scripts during install.",
                packages::policy(path, false)?,
            )
        },
        Action::AcceptBaseline { report } => {
            let r = store.report(report)?;
            if r.kind != "Persistence changes" || !r.errors.is_empty() {
                bail!("Choose a complete startup inventory report first");
            }
            let recorded = r.findings.iter().filter(|f| f.rule == "persistence.initial").count();
            let changed = if recorded > 0 { 0 } else { r.findings.len() };
            ActionPlan {
                undo: Some(if store.root.join("baseline.json").exists() {
                    "Bigman keeps the list this replaces; Take back puts it back.".into()
                } else {
                    "Take back forgets this list, and the next comparison lists every startup file again.".into()
                }),
                ..plan(
                    "You recognise these startup files",
                    "I recognise these",
                    if changed == 1 {
                        "Record the changed startup entry below, as it is now, as one you recognise. Do it only if you know why it changed. Later comparisons show only what changes after this. It does not say it is trustworthy, and Bigman refuses if anything changed since this list was made.".to_string()
                    } else if changed > 0 {
                        format!("Record the {changed} changed startup entries below, as they are now, as ones you recognise. Do it only if you know why they changed. Later comparisons show only what changes after this. It does not say they are trustworthy, and Bigman refuses if anything changed since this list was made.")
                    } else {
                        format!("Record these {recorded} startup entries, as they are now, as ones you recognise. Later comparisons show only what changes after this. It does not say they are trustworthy, and Bigman refuses if anything changed since this list was made.")
                    },
                    baseline_entries(&r),
                )
            }
        }
        Action::ApproveSkill { report, key } => {
            let (summary, details) = skills::approval_plan(store, report, key)?;
            ActionPlan {
                undo: Some("Take it back at any time; what you recognised before is restored.".into()),
                details_label: Some("What is recorded".into()),
                ..plan("You recognise this version", "I recognise this", summary, details)
            }
        }
        Action::RevokeSkillApproval { key } => plan(
            "Take back: you recognise this",
            "Take back",
            format!(
                "Stop treating {} as one you recognise. The version you recognised before comes back if there was one; otherwise it is listed as not recognised yet.",
                skills::approved_name(store, key).unwrap_or_else(|| "this skill or plugin".into())
            ),
            key.clone(),
        ),
        Action::MarkKnown { report, key } => {
            let (summary, details, note) = running::mark_plan(store, report, key)?;
            ActionPlan {
                undo: Some("Take it back at any time; what you recognised before is restored.".into()),
                note,
                details_label: Some("What is recorded".into()),
                ..plan("You recognise this", "I recognise this", summary, details)
            }
        }
        Action::ForgetKnown { key } => plan(
            "Take back: you recognise this",
            "Take back",
            format!(
                "Stop treating \"{}\" as something you recognise. What you recognised before comes back if there was something; otherwise it counts as something to review again.",
                crate::checks::known::title(store, key).unwrap_or_else(|| "this row".into())
            ),
            "",
        ),
        Action::StopAndWatch { pid, start } => {
            let respawn::StopPlan {
                summary,
                note,
                facts,
                details,
            } = respawn::stop_plan(*pid, *start)?;
            ActionPlan {
                facts: facts
                    .into_iter()
                    .map(|(label, value)| PlanFact { label, value })
                    .collect(),
                note: Some(note),
                undo: Some("If nothing starts it again, Start it again appears under Stopped recently when the minute is up.".into()),
                details_label: Some("Exactly what Bigman sends".into()),
                ..plan("Stop and watch", "Stop and watch", summary, details)
            }
        }
        Action::StartAgain { report } => {
            let (summary, details, note) = respawn::start_plan(store, report)?;
            ActionPlan {
                note,
                details_label: Some("Exactly what runs".into()),
                ..plan("Start it again", "Start it again", summary, details)
            }
        }
        Action::RestorePreviousBaseline => plan(
            "Take back: you recognise the startup files",
            "Take back",
            if changes::has_previous_baseline(store) {
                "Put back the list of startup files you recognised before this one. Nothing on this computer changes."
            } else {
                "Forget the list of startup files you recognised, so the next comparison lists every startup file again for you to look through. Nothing on this computer changes."
            },
            "",
        ),
        Action::Quarantine { report, index } => {
            let item = scan_item(store, report, *index)?;
            ActionPlan {
                undo: Some("Undo restores it, as long as nothing new has taken its path.".into()),
                ..plan(
                    "Quarantine a file",
                    "Quarantine",
                    "Save a private recovery copy, check the file is unchanged since the scan, then remove it from its folder. No other file is touched.",
                    format!(
                        "{}\nSignature {}\nSHA-256 {}",
                        item.path.display(),
                        item.signature,
                        item.hash
                    ),
                )
            }
        }
        Action::Restore { id } => {
            let q = quarantined(store, id)?;
            plan(
                "Restore a quarantined file",
                "Restore",
                "Write the recovery copy back to its original path with permissions 0600. Bigman refuses to overwrite an existing file. This file was flagged by a scan.",
                format!("{}\nSHA-256 {}", q.original.display(), q.hash),
            )
        }
        Action::Rehearse { report, sha256 } => {
            let r = store.report(report)?;
            ActionPlan {
                careful: true,
                ..plan(
                    "Rehearse the installer",
                    "Run in the sandbox",
                    "Run the saved installer in a disposable offline sandbox with no home directory, credentials or network. It may fail because of these limits. This runs the code; it does not install anything on your system.",
                    format!("{}\nSHA-256 {sha256}", r.subject),
                )
            }
        }
        Action::OpenContainer {
            path,
            offline,
            port,
        } => {
            let p = container_plan(path, *offline, *port)?;
            if !crate::runner::available("podman") {
                bail!("Podman is not installed. Install it from Setup, under Podman.");
            }
            ActionPlan {
                facts: p
                    .facts()
                    .into_iter()
                    .map(|(label, value)| PlanFact { label, value })
                    .collect(),
                note: Some(disposable::KERNEL.into()),
                details_label: Some("The commands Bigman runs".into()),
                ..plan(
                    "Open in a disposable container",
                    "Open in a disposable container",
                    p.summary(),
                    p.commands(true),
                )
            }
        }
        Action::ArmCanary {
            path,
            session_only,
            responses,
        } => with_lock_opt_in(ActionPlan {
            undo: Some("Undo stops watching the decoy; the file stays where it is.".into()),
            facts: response_facts(responses),
            careful: responses.log_out || responses.lock_account,
            note: response_note(responses),
            ..plan(
                "Set up a canary file",
                "Create and test",
                if *session_only {
                    "Create a decoy file (or reuse a registered one), start monitoring with Bigman's background checks until you restart, and read it once to prove detection works."
                } else {
                    "Create a decoy file (or reuse a registered one), start monitoring now, start Bigman's background checks at each login so it keeps running, and read it once to prove detection works."
                },
                format!(
                    "{}\nThe file contains a synthetic token, not a working credential. Existing files are never overwritten.",
                    path.display()
                ),
            )
        }, responses)?,
        Action::StartMonitor { session_only } => plan(
            "Start canary monitoring",
            "Start",
            if *session_only {
                "Start the monitor for the registered decoys until you restart, along with Bigman's background checks. No files are created."
            } else {
                "Start the monitor for the registered decoys and start Bigman's background checks, which run it, at each login. No files are created."
            },
            paths(&canary::list(store)?.into_iter().map(|c| c.path).collect::<Vec<_>>()),
        ),
        Action::StopMonitor { session_only } => ActionPlan {
            undo: Some("Start monitoring again from Protect > Canaries.".into()),
            ..plan(
                "Stop canary monitoring",
                "Stop",
                if *session_only {
                    "Stop the monitor until you restart. If it was set to run at each login, it comes back after that."
                } else {
                    "Stop the monitor; it stays off until you start it again. Decoy files and history stay. Reads while stopped are not noticed."
                },
                "",
            )
        },
        Action::CreateHostedCanary { path, url } => plan(
            "Save a hosted canary shortcut",
            "Save shortcut",
            "Write a shortcut file that points at your provider's token URL. Bigman does not visit the URL.",
            format!("{}\n{url}", path.display()),
        ),
        Action::CanaryResponses { id, responses } => {
            let c = canary::list(store)?
                .into_iter()
                .find(|c| &c.id == id)
                .context("Unknown canary ID")?;
            responses.validate()?;
            with_lock_opt_in(
                ActionPlan {
                    facts: response_facts(responses),
                    careful: responses.log_out || responses.lock_account,
                    note: response_note(responses),
                    undo: Some("Open the decoy again and change its responses back.".into()),
                    ..plan(
                        "Change what happens when a decoy is touched",
                        "Save",
                        "Every access is still logged and notified. The monitor uses the new responses from the next access; Bigman's own Test read never runs them.",
                        c.path.display().to_string(),
                    )
                },
                responses,
            )?
        }
        Action::CanaryHelper { remove } => {
            let mut p = admin_plan(
                &canary::helper::operation(*remove),
                if *remove { "Turn off reader identification" } else { "Turn on reader identification" },
                if *remove { "Turn off" } else { "Turn on" },
                if *remove {
                    "Stop and disable the root service. Accesses are still logged, without the process behind them."
                } else {
                    "Start a small root service that uses the kernel's fanotify to name the process and user behind each access to your decoys. It also makes \"Kill the process\" and \"Lock your account\" possible."
                },
            )?;
            if !*remove {
                p.facts.insert(0, PlanFact {
                    label: "Runs as root".into(),
                    value: format!("{}, with the unit {}, both installed by the Bigman package", bigman_canary_helper::PACKAGED_BINARY, bigman_canary_helper::PACKAGED_UNIT),
                });
            }
            ActionPlan {
                undo: Some(if *remove {
                    "Turn reader identification on again from Protect > Canaries.".into()
                } else {
                    "Turn it off from Protect > Canaries; that stops and disables the service.".into()
                }),
                note: (!*remove).then(|| "It can only watch files your account owns, reports a reader only to the decoy's owner, and only locks the owner's own local account.".into()),
                ..p
            }
        }
        Action::DisarmCanary { id } => {
            let c = canary::list(store)?
                .into_iter()
                .find(|c| &c.id == id)
                .context("Unknown canary ID")?;
            plan(
                "Stop watching a decoy",
                "Stop watching",
                "Remove this decoy from Bigman's list. The file itself stays where it is.",
                c.path.display().to_string(),
            )
        }
        Action::RegisterNativeHost { extension_id } => ActionPlan {
            undo: Some("Delete the manifest files listed above.".into()),
            ..plan(
                "Connect the browser extension",
                "Connect",
                "Write native-messaging host manifests that let only Bigman's extension talk to Bigman.",
                format!(
                    "{}\n{}",
                    match extension_id {
                        Some(id) => format!("Firefox, and Chrome extension {id}"),
                        None => "Firefox".to_string(),
                    },
                    paths(&setup::native_manifest_paths(extension_id.as_deref()))
                ),
            )
        },
    })
}

pub fn apply(action: &Action, store: &Store, stop: &Cancel) -> Result<ActionOutcome> {
    Ok(match action {
        Action::Export { .. } => bail!(DAEMON_ONLY),
        Action::Harden { id } => undoable(
            message(hardening::apply(store, id, stop)?),
            Action::UndoHardening { id: id.clone() },
        ),
        Action::UndoHardening { id } => message(hardening::undo(store, id, stop)?),
        Action::KeepSetting { id, keep } => {
            hardening::keep(store, id, *keep)?;
            undoable(
                message(if *keep {
                    "Left as it is. Bigman no longer counts it."
                } else {
                    "Bigman suggests it again."
                }),
                Action::KeepSetting {
                    id: id.clone(),
                    keep: !*keep,
                },
            )
        }
        Action::InstallTool { tool } => message(setup::install_tool(tool, true, stop)?),
        Action::ReceiptHook { remove } => {
            let done = message(hooks::apply(*remove, stop)?);
            if *remove {
                done
            } else {
                undoable(done, Action::ReceiptHook { remove: true })
            }
        }
        Action::PackageGuard { remove } => {
            let done = message(guard::apply(store, *remove, None)?);
            if *remove {
                done
            } else {
                undoable(done, Action::PackageGuard { remove: true })
            }
        }
        Action::JournalAccess { remove } => {
            let done = message(setup::journal_group(*remove, stop)?);
            if *remove {
                done
            } else {
                undoable(done, Action::JournalAccess { remove: true })
            }
        }
        Action::Services { remove } => {
            let done = message(setup::services(store, true, *remove, stop)?);
            if *remove {
                done
            } else {
                undoable(done, Action::Services { remove: true })
            }
        }
        Action::PackagePolicy { path } => message(packages::policy(path, true)?),
        Action::AcceptBaseline { report } => {
            let saved = with_report(
                "Recorded: you recognise these startup files. Later comparisons show only what changes after this.",
                changes::accept_reviewed_baseline(store, report)?,
            );
            undoable(saved, Action::RestorePreviousBaseline)
        }
        Action::ApproveSkill { report, key } => undoable(
            message(skills::approve(store, report, key)?),
            Action::RevokeSkillApproval { key: key.clone() },
        ),
        Action::RevokeSkillApproval { key } => message(skills::revoke(store, key)?),
        Action::MarkKnown { report, key } => undoable(
            message(running::mark(store, report, key, stop)?),
            Action::ForgetKnown { key: key.clone() },
        ),
        Action::ForgetKnown { key } => message(running::forget(store, key)?),
        Action::StopAndWatch { pid, start } => {
            message(respawn::stop_in_background(store, *pid, *start)?)
        }
        Action::StartAgain { report } => message(respawn::start_again(store, report)?),
        Action::RestorePreviousBaseline => {
            let had = changes::has_previous_baseline(store);
            changes::restore_previous_baseline(store)?;
            message(if had {
                "The list you recognised before is back."
            } else {
                "The startup files are no longer recorded as recognised."
            })
        }
        Action::Quarantine { report, index } => {
            let q = scan::quarantine(store, report, *index)?;
            undoable(
                message(format!(
                    "A recovery copy is saved and {} was removed from its folder.",
                    q.original.display()
                )),
                Action::Restore { id: q.id },
            )
        }
        Action::Restore { id } => message(format!(
            "Restored without executable permissions: {}",
            scan::restore(store, id)?.display()
        )),
        Action::Rehearse { report, sha256 } => with_report(
            "Rehearsal finished.",
            inspect::sandbox(store, report, sha256, stop)?,
        ),
        Action::OpenContainer {
            path,
            offline,
            port,
        } => message(disposable::open_in_terminal(
            store,
            &container_plan(path, *offline, *port)?,
        )?),
        Action::ArmCanary {
            path,
            session_only,
            responses,
        } => {
            responses.validate()?;
            if lock_opt_in(responses) {
                canary::helper::allow_lock()?;
            }
            let report = canary::setup::arm(store, path, *session_only, responses.clone(), stop)?;
            let armed = canary::list(store)?
                .into_iter()
                .find(|c| report.subject == c.path.display().to_string());
            let done = with_report("Canary setup finished.", report);
            match armed {
                Some(c) => undoable(done, Action::DisarmCanary { id: c.id }),
                None => done,
            }
        }
        Action::StartMonitor { session_only } => with_report(
            "Monitor startup finished.",
            canary::setup::start_monitor(store, *session_only, stop)?,
        ),
        Action::StopMonitor { session_only } => with_report(
            "Monitor stopped.",
            canary::setup::stop_monitor(store, *session_only, stop)?,
        ),
        Action::CreateHostedCanary { path, url } => {
            let c = canary::create(store, path, Some(url))?;
            message(format!("Shortcut saved at {}", c.path.display()))
        }
        Action::CanaryResponses { id, responses } => {
            let previous = canary::list(store)?
                .into_iter()
                .find(|c| &c.id == id)
                .context("Unknown canary ID")?
                .responses;
            responses.validate()?;
            if lock_opt_in(responses) {
                canary::helper::allow_lock()?;
            }
            canary::set_responses(store, id, responses.clone())?;
            undoable(
                message("Saved. The monitor uses them from the next access."),
                Action::CanaryResponses {
                    id: id.clone(),
                    responses: previous,
                },
            )
        }
        Action::CanaryHelper { remove } => {
            let done = message(canary::helper::apply(*remove, stop)?);
            if *remove {
                done
            } else {
                undoable(done, Action::CanaryHelper { remove: true })
            }
        }
        Action::DisarmCanary { id } => {
            canary::disarm(store, id)?;
            message("Decoy removed from the list; its file was kept.")
        }
        Action::RegisterNativeHost { extension_id } => {
            let manifests = setup::register_native_hosts(extension_id.as_deref())?;
            message(format!(
                "Registered {}",
                paths(&manifests).replace('\n', ", ")
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_canary_plan_names_every_cost_of_its_responses() {
        let all = canary::Responses {
            lock_account: true,
            log_out: true,
            ..Default::default()
        };
        let warning = "You are this computer's only administrator.".to_string();
        let note = response_notes(&all, Some(warning)).unwrap();
        for part in [
            "only administrator",
            "cannot get back into this session",
            "Logging out ends every program",
            "file manager",
        ] {
            assert!(note.contains(part), "{part} is missing from: {note}");
        }
        let quiet = canary::Responses {
            lock_screen: true,
            ..Default::default()
        };
        assert!(!response_notes(&quiet, None)
            .unwrap()
            .contains("administrator"));
        assert_eq!(response_notes(&canary::Responses::default(), None), None);
    }
    #[test]
    fn a_change_made_as_root_applies_only_with_the_fingerprint_of_its_preview() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let action = Action::InstallTool {
            tool: "lynis".into(),
        };
        // Previewing needs pkexec and a known distribution; skip where there is none.
        let Ok(plan) = preview(&action, &store) else {
            return;
        };
        let shown = plan
            .fingerprint
            .clone()
            .expect("a change made as root has a fingerprint");
        assert_eq!(
            preview(&action, &store).unwrap().fingerprint,
            Some(shown.clone()),
            "the same preview, the same fingerprint"
        );
        let stop = crate::runner::cancel();
        let e = apply_previewed(&action, &store, &stop, None)
            .unwrap_err()
            .to_string();
        assert_eq!(e, crate::privileged::PREVIEW_FIRST);
        let e = apply_previewed(&action, &store, &stop, Some("0123"))
            .unwrap_err()
            .to_string();
        assert_eq!(e, crate::privileged::CHANGED);
        // The right fingerprint gets as far as running it, which unit tests
        // refuse without stand-ins: no password dialog, nothing installed.
        let e = apply_previewed(&action, &store, &stop, Some(&shown))
            .unwrap_err()
            .to_string();
        assert!(e.contains("only with stand-in programs"), "{e}");
        // A change that never reaches root needs no fingerprint.
        assert!(preview(&Action::RestorePreviousBaseline, &store)
            .unwrap()
            .fingerprint
            .is_none());
    }

    #[test]
    fn an_edited_hardening_record_cannot_change_what_the_undo_runs() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        // The record of turning the SSH server off, as older Bigman wrote it,
        // with the steps edited by something that can write your data folder.
        let edited = serde_json::json!([{
            "id": "harden.sshd",
            "title": "Turn off the SSH server",
            "at": 1,
            "undo": "systemctl enable --now sshd.service",
            "revert": {"admin": true, "steps": [
                {"step": "write", "path": "/etc/sudoers.d/x", "content": "user ALL=(ALL) NOPASSWD:ALL\n"}
            ]}
        }]);
        store.write("hardening-applied.json", &edited).unwrap();
        let action = Action::UndoHardening {
            id: "harden.sshd".into(),
        };
        // Stored steps are never run: they only show what the change replaced,
        // and these show nothing a change to the SSH server replaces.
        let refused = preview(&action, &store).unwrap_err().to_string();
        assert!(
            refused.contains("does not match a change Bigman makes"),
            "{refused}"
        );
        assert!(hardening::undo_plan(&store, "harden.sshd").is_err());

        // A current record names only what was there before; the commands
        // come from Bigman, and text added to the record changes nothing.
        let edited = serde_json::json!([{
            "id": "harden.sshd",
            "title": "Turn off the SSH server",
            "at": 1,
            "undo": "systemctl enable --now sshd.service",
            "before": {"kind": "units", "enabled": ["sshd.service"], "started": []},
            "revert": {"admin": true, "steps": [
                {"step": "write", "path": "/etc/sudoers.d/x", "content": "user ALL=(ALL) NOPASSWD:ALL\n"}
            ]}
        }]);
        store.write("hardening-applied.json", &edited).unwrap();
        // The undo is the entry point's operation, worked out from the old
        // values alone; the preview is that operation's explanation.
        let (_, runs) = hardening::undo_plan(&store, "harden.sshd").unwrap();
        assert_eq!(
            runs,
            hardening::Work::Admin(
                bigman_admin::ops::Op::parse(&[
                    "service-on.sshd".into(),
                    "--enable".into(),
                    "sshd.service".into()
                ])
                .unwrap()
            )
        );
        assert!(!format!("{runs:?}").contains("sudoers"), "{runs:?}");
        if let Ok(p) = preview(&action, &store) {
            assert_eq!(
                Ok(p.details),
                hardening::describe(&runs).map_err(|e| e.to_string())
            );
        }

        // Values the change could not have replaced are refused.
        for before in [
            serde_json::json!({"kind": "units", "enabled": ["evil.service"], "started": []}),
            serde_json::json!({"kind": "units", "enabled": [], "started": []}),
            serde_json::json!({"kind": "fixed"}),
            serde_json::json!({"kind": "ports", "ports": ["22/tcp"]}),
        ] {
            let edited =
                serde_json::json!([{"id": "harden.sshd", "title": "x", "at": 1, "before": before}]);
            store.write("hardening-applied.json", &edited).unwrap();
            assert!(preview(&action, &store).is_err(), "{before}");
        }
    }

    #[test]
    fn previews_change_nothing() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let project = d.path().join("project");
        std::fs::create_dir(&project).unwrap();
        let action = Action::PackagePolicy {
            path: project.clone(),
        };
        let p = preview(&action, &store).unwrap();
        assert!(p.details.contains("Would update"));
        assert!(!project.join(".npmrc").exists());
        apply(&action, &store, &crate::runner::cancel()).unwrap();
        assert!(std::fs::read_to_string(project.join(".npmrc"))
            .unwrap()
            .contains("ignore-scripts=true"));
        let missing = Action::Quarantine {
            report: uuid::Uuid::new_v4().to_string(),
            index: 0,
        };
        assert!(preview(&missing, &store).is_err());
    }

    #[test]
    fn accepting_a_baseline_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(Some(d.path().join("state"))).unwrap();
        let stop = crate::runner::cancel();
        let first = changes::changes(&store, &crate::runner::cancel()).unwrap();
        store.save(&first).unwrap();
        let accept = Action::AcceptBaseline {
            report: first.id.clone(),
        };
        assert_eq!(
            apply(&accept, &store, &stop).unwrap().undo,
            Some(Action::RestorePreviousBaseline),
            "the first mark can be taken back too"
        );
        apply(&Action::RestorePreviousBaseline, &store, &stop).unwrap();
        assert!(
            changes::baseline_at(&store).is_none(),
            "taking back the first mark forgets the list"
        );
        assert!(apply(&Action::RestorePreviousBaseline, &store, &stop).is_err());
        apply(&accept, &store, &stop).unwrap();
        let second = changes::changes(&store, &crate::runner::cancel()).unwrap();
        store.save(&second).unwrap();
        let outcome = apply(&Action::AcceptBaseline { report: second.id }, &store, &stop).unwrap();
        assert_eq!(outcome.undo, Some(Action::RestorePreviousBaseline));
        apply(&Action::RestorePreviousBaseline, &store, &stop).unwrap();
        assert!(!changes::has_previous_baseline(&store));
    }
}
