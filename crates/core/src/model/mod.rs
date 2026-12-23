mod attention;
mod coverage;
mod event;
mod redact;
mod traffic;
pub use attention::{
    Attention, Closing, DecidedItem, OpenItem, PastDecision, Verb, ALL_VERBS, BY_BIGMAND,
};
pub use coverage::{Coverage, SkipReason, Skipped};
pub use event::{Event, Link, Observation, Sample, SampleSeries, SourceId, ALL_SOURCES};
pub use redact::{assigned_secrets, known_tokens, redact, Spot};
pub use traffic::{Flow, FlowSample, ProgramSeries, ProgramTotal, TrafficReport};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Severity {
    Info,
    Review,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct Finding {
    pub rule: String,
    pub severity: Severity,
    #[serde(serialize_with = "clean_text")]
    pub summary: String,
    #[serde(serialize_with = "clean_text")]
    pub evidence: String,
    pub action: String,
    /// A command the action refers to, shown as copyable machine text. Never run.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "clean_option"
    )]
    #[ts(optional)]
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Report {
    pub id: String,
    pub created: u64,
    pub kind: String,
    #[serde(serialize_with = "clean_text")]
    pub subject: String,
    pub sha256: Option<String>,
    pub findings: Vec<Finding>,
    pub coverage: Coverage,
    #[serde(serialize_with = "clean_texts")]
    pub errors: Vec<String>,
    #[serde(serialize_with = "clean_text")]
    pub details: String,
    /// Present only on history summaries, which are shortened: open the report by
    /// id for full evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub summary: Option<SummaryCounts>,
}

/// The real counts behind a shortened history summary.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
pub struct SummaryCounts {
    pub findings: u32,
    /// Findings at Review or High severity.
    pub to_review: u32,
    pub errors: u32,
}

/// "3 hours", "2 days": a duration in seconds for coverage notes.
pub fn age(seconds: u64) -> String {
    let (n, unit) = match seconds {
        s if s < 3_600 => (s / 60, "minute"),
        s if s < 86_400 => (s / 3_600, "hour"),
        s => (s / 86_400, "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
/// Evidence as it is stored, shown and sent: control, direction-changing,
/// invisible (zero-width, word joiner, byte-order mark, tag characters) and
/// line- or paragraph-separator characters escaped, and secrets (tokens, passwords in URLs, credential
/// headers, private keys, `TOKEN=value`) replaced by a marker that keeps their
/// prefix and length (`redact`). Every free-text field of a report and a
/// timeline event passes through it when it is serialized, so the store, the
/// daemon's answers and anything exported from them get the same treatment.
pub fn clean(s: &str) -> String {
    redact(&escape(s)).into_owned()
}

fn hidden(c: char) -> bool {
    (c.is_control() && c != '\n' && c != '\t')
        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Escapes `hidden` characters, except a zero-width non-joiner or joiner
/// (U+200C, U+200D) between two visible non-ASCII characters: they are part
/// of Persian and Indic words and of emoji sequences such as 👨‍💻, so a name
/// written with them still reads, and copies, as itself. Between ASCII
/// letters they only hide a split in a word, and are escaped.
fn escape(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let visible =
        |c: Option<&char>| c.is_some_and(|&c| !c.is_ascii() && !c.is_whitespace() && !hidden(c));
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        let joiner = matches!(c, '\u{200c}' | '\u{200d}')
            && i > 0
            && visible(chars.get(i - 1))
            && visible(chars.get(i + 1));
        if hidden(c) && !joiner {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// `serialize_with` for free-text fields: written cleaned (`clean`).
pub(crate) fn clean_text<S: serde::Serializer>(s: &str, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(&clean(s))
}

pub(crate) fn clean_texts<S: serde::Serializer>(v: &[String], ser: S) -> Result<S::Ok, S::Error> {
    ser.collect_seq(v.iter().map(|s| clean(s)))
}

pub(crate) fn clean_option<S: serde::Serializer>(
    v: &Option<String>,
    ser: S,
) -> Result<S::Ok, S::Error> {
    match v {
        Some(s) => ser.serialize_some(&clean(s)),
        None => ser.serialize_none(),
    }
}

impl Report {
    pub fn new(kind: &str, subject: impl ToString) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            created: now(),
            kind: kind.into(),
            subject: subject.to_string(),
            sha256: None,
            findings: vec![],
            coverage: Coverage::default(),
            errors: vec![],
            details: String::new(),
            summary: None,
        }
    }
    pub fn add(
        &mut self,
        rule: &str,
        severity: Severity,
        summary: &str,
        evidence: impl ToString,
        action: &str,
    ) {
        self.findings.push(Finding {
            rule: rule.into(),
            severity,
            summary: summary.into(),
            evidence: clean(&evidence.to_string()),
            action: action.into(),
            command: None,
        });
    }
    /// Like `add`, for a finding whose remedy is a command for you to run.
    pub fn add_command(
        &mut self,
        rule: &str,
        severity: Severity,
        summary: &str,
        evidence: impl ToString,
        action: &str,
        command: &str,
    ) {
        self.add(rule, severity, summary, evidence, action);
        if let Some(f) = self.findings.last_mut() {
            f.command = (!command.is_empty()).then(|| command.to_string());
        }
    }
    /// Tool errors or skipped coverage make a result incomplete.
    pub fn is_incomplete(&self) -> bool {
        !self.errors.is_empty() || !self.coverage.skipped.is_empty()
    }
    /// Info findings are notes; only Review and High are something to review,
    /// matching the CLI exit codes.
    pub fn status(&self) -> &'static str {
        if self.is_incomplete() {
            "Incomplete"
        } else if self.findings.iter().any(|f| f.severity != Severity::Info) {
            "Findings to review"
        } else {
            "No findings from these checks"
        }
    }
    pub fn text(&self) -> String {
        let mut out = format!(
            "{} — {}\n{}\nReport {}\n",
            self.kind,
            clean(&self.subject),
            self.status(),
            self.id
        );
        if let Some(hash) = &self.sha256 {
            out.push_str(&format!("SHA-256: {hash}\n"));
        }
        for f in &self.findings {
            out.push_str(&format!(
                "\n[{:?}] {} ({})\n{}\nNext: {}\n",
                f.severity,
                clean(&f.summary),
                f.rule,
                clean(&f.evidence),
                f.action
            ));
        }
        for e in &self.errors {
            out.push_str(&format!("\nIncomplete: {}\n", clean(e)));
        }
        for s in &self.coverage.skipped {
            out.push_str(&format!(
                "\nNot checked: {} ({:?}) {}\n",
                clean(&s.what),
                s.why,
                clean(&s.detail)
            ));
        }
        for c in &self.coverage.notes {
            out.push_str(&format!("\nCoverage: {}\n", clean(c)));
        }
        if !self.details.is_empty() {
            out.push_str(&format!("\nDetails\n{}", clean(&self.details)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A line or paragraph separator starts a new line in the app and in
    /// many terminals, and zero-width and tag characters hide text, but clean
    /// left them as they were, so a name holding one could add a line or text
    /// the reader does not see.
    #[test]
    fn invisible_and_separator_characters_are_escaped() {
        let text = "a\u{2028}No findings\u{2029}b\u{200b}c\u{200d}d\u{2060}e\u{feff}f\u{e0041}g";
        assert_eq!(
            clean(text),
            "a\\u{2028}No findings\\u{2029}b\\u{200b}c\\u{200d}d\\u{2060}e\\u{feff}f\\u{e0041}g"
        );
        // Line breaks, tabs and ordinary text outside ASCII stay as they are.
        assert_eq!(clean("é\tü\n漢字 ✓"), "é\tü\n漢字 ✓");
        // Joiners inside an emoji sequence or a Persian word are part of the
        // text; at an edge or beside a space they are escaped.
        for text in [
            "👨\u{200d}💻 notes.sh",
            "می\u{200c}خواهم",
            "🏳\u{fe0f}\u{200d}🌈",
        ] {
            assert_eq!(clean(text), text);
        }
        assert_eq!(clean("\u{200d}💻"), "\\u{200d}💻");
        assert_eq!(clean("💻\u{200c} x"), "💻\\u{200c} x");
    }

    #[test]
    fn info_notes_are_not_findings_to_review() {
        let mut r = Report::new("Security checkup", "fixture");
        r.add(
            "tool.missing",
            Severity::Info,
            "lynis is not installed",
            "",
            "",
        );
        assert_eq!(r.status(), "No findings from these checks");
        r.add(
            "shell.privilege",
            Severity::Review,
            "Requests elevated privileges",
            "",
            "",
        );
        assert_eq!(r.status(), "Findings to review");
        r.coverage
            .skip("ShellCheck", SkipReason::ToolMissing, "not installed");
        assert_eq!(r.status(), "Incomplete");
    }
}
