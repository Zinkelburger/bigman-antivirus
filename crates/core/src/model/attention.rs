//! What needs your attention. An item is what the timeline folds together: one
//! source and key. It is open while it has an entry rated Review or High newer
//! than the last time you dealt with it. Info entries are never open items.
use super::{Event, SourceId};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How many items are open. The tray, the rail badge and the top of Overview
/// show `important`; Overview's full list and Activity show `open`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[ts(export)]
pub struct Attention {
    /// Open items: distinct things rated Review or High that nobody has dealt with.
    pub open: u32,
    /// How many of the open items are rated High.
    pub high: u32,
    /// How many of the open items are ones to look at first
    /// (`notify::IMPORTANT`), the ones that notify by default. The rest can wait.
    pub important: u32,
}

/// The decision that closes or reopens an item. Most are the verb the view
/// already has; `Looked` is the one for entries that have none.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Verb {
    /// Protect › Running: I recognise this.
    MarkKnown,
    /// Protect › AI skills: I recognise this.
    Approve,
    /// Protect › Startup files: I recognise these.
    AcceptBaseline,
    /// Protect > Hardening: Leave as it is.
    LeaveAsIs,
    /// Protect > Hardening: the suggested change, made by Bigman.
    Harden,
    /// A scan's flagged files, every one of them moved into quarantine.
    Quarantine,
    /// Mark as reviewed: you read the entry. Not a judgement that it is harmless.
    Looked,
    /// Bigman: a later check of the same thing no longer finds it, or a
    /// hardening suggestion's setting is now in place.
    NoLongerApplies,
    /// Bigman, on upgrading: you had marked Activity as seen up to this entry.
    Seen,
    /// Bigman, on upgrading: the decision was made before items were tracked.
    CarriedOver,
    // Reopening.
    /// Take back: you recognise this (Running).
    TakeBackMark,
    /// Take back: you recognise this (AI skills).
    TakeBackApproval,
    /// Take back: you recognise the startup files.
    RestoreBaseline,
    /// Suggest again (Hardening).
    SuggestAgain,
    /// Undo a hardening change.
    UndoHardening,
    /// Restore a quarantined file.
    Restore,
    /// Undo of Mark as reviewed.
    Reopen,
}

impl Verb {
    /// Whether this verb closes an item; the rest reopen one.
    pub fn closes(self) -> bool {
        !matches!(
            self,
            Verb::TakeBackMark
                | Verb::TakeBackApproval
                | Verb::RestoreBaseline
                | Verb::SuggestAgain
                | Verb::UndoHardening
                | Verb::Restore
                | Verb::Reopen
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Verb::MarkKnown => "mark_known",
            Verb::Approve => "approve",
            Verb::AcceptBaseline => "accept_baseline",
            Verb::LeaveAsIs => "leave_as_is",
            Verb::Harden => "harden",
            Verb::Quarantine => "quarantine",
            Verb::Looked => "looked",
            Verb::NoLongerApplies => "no_longer_applies",
            Verb::Seen => "seen",
            Verb::CarriedOver => "carried_over",
            Verb::TakeBackMark => "take_back_mark",
            Verb::TakeBackApproval => "take_back_approval",
            Verb::RestoreBaseline => "restore_baseline",
            Verb::SuggestAgain => "suggest_again",
            Verb::UndoHardening => "undo_hardening",
            Verb::Restore => "restore",
            Verb::Reopen => "reopen",
        }
    }

    pub fn parse(s: &str) -> Option<Verb> {
        ALL_VERBS.iter().copied().find(|v| v.as_str() == s)
    }
}

/// Every verb, in declaration order.
pub const ALL_VERBS: [Verb; 17] = [
    Verb::MarkKnown,
    Verb::Approve,
    Verb::AcceptBaseline,
    Verb::LeaveAsIs,
    Verb::Harden,
    Verb::Quarantine,
    Verb::Looked,
    Verb::NoLongerApplies,
    Verb::Seen,
    Verb::CarriedOver,
    Verb::TakeBackMark,
    Verb::TakeBackApproval,
    Verb::RestoreBaseline,
    Verb::SuggestAgain,
    Verb::UndoHardening,
    Verb::Restore,
    Verb::Reopen,
];

/// One open item, as Overview lists it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct OpenItem {
    /// The newest entry rated Review or High. Its tally (`seen_before + 1`) is
    /// how many times the thing was seen; `first_at` is when it was first seen.
    pub event: Event,
    /// The verb that closes it where it is decided. `looked` when the thing has
    /// no verb of its own, or its verb no longer applies (the row is gone).
    pub decide: Verb,
    /// One to look at first (`notify::IMPORTANT`); the others can wait.
    pub important: bool,
    /// The kind of report the entry links to, such as "File scan", so a client
    /// can say which view holds the decision.
    pub report_kind: Option<String>,
    /// What was found, in one sentence, when the entry's own sentence names the
    /// check rather than the finding: the linked report's highest-rated finding
    /// (its `summary`), or a hardening suggestion's title. None when the entry's
    /// sentence already says what was found.
    pub headline: Option<String>,
    /// How many other findings rated Review or High the linked report holds.
    pub more: u32,
}

/// One closing or reopening, as recorded. These records are the audit trail of
/// what people decided, kept in one table in the order they happened.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct Closing {
    pub id: i64,
    /// Unix seconds.
    pub at: u64,
    pub source: SourceId,
    pub key: String,
    pub verb: Verb,
    /// Whether this reopened the item rather than closing it.
    pub reopen: bool,
    /// The account that decided, or "bigmand" for what Bigman closed itself.
    pub by: String,
    /// The newest entry id the closing covered; for a reopening, the newest
    /// entry it opened again (0 in reopenings recorded before that was kept).
    pub through: i64,
    /// What the verb acted on: a row or skill key, a report or suggestion id.
    pub subject: String,
}

/// One thing a past decision was about: the item and its newest entry then.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct DecidedItem {
    pub source: SourceId,
    pub key: String,
    /// The sentence of the newest entry the decision covered, if it is kept.
    pub summary: Option<String>,
    pub severity: Option<super::Severity>,
}

/// One past decision for Activity › Decisions: closings or reopenings made
/// together (the same verb, by the same account, at the same moment, on the
/// same thing), newest first, with the way to take it back while it holds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[ts(export)]
pub struct PastDecision {
    /// The newest closing id of the group: a stable key.
    pub id: i64,
    /// Unix seconds.
    pub at: u64,
    pub verb: Verb,
    pub reopen: bool,
    /// The account that decided, or "bigmand" for what Bigman closed itself.
    pub by: String,
    /// What the verb acted on: a row or skill key, a report or suggestion id.
    pub subject: String,
    pub items: Vec<DecidedItem>,
    /// The previewed action that takes this decision back, while it is still
    /// the last word on its items. None for Bigman's own closings, reopenings,
    /// quarantine (restored file by file) and Mark as reviewed.
    pub undo: Option<crate::actions::Action>,
    /// Mark as reviewed that still holds: taken back by reopening each item.
    pub reopenable: bool,
}

/// Who Bigman records for its own closings.
pub const BY_BIGMAND: &str = "bigmand";
