//! `harden.editor.workspace_trust`: Cursor opens every folder as trusted
//! unless you say otherwise, so a task in a project you only wanted to read
//! can start when you open it. VS Code asks first, and is not reported.
use super::{
    edit::{self, Cut, Edit, Found, PutBack},
    Before, Builder, Change, Fix, Step, Work,
};
use crate::{
    checks::repo::strip_jsonc,
    model::{Severity, SkipReason},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

pub const RULE: &str = "harden.editor.workspace_trust";
const CHECK: &str = "Cursor workspace trust";
const KEY: &str = "security.workspace.trust.enabled";
/// Settings left behind by an editor you no longer use are not reported.
const USED_WITHIN: Duration = Duration::from_secs(90 * 86_400);

/// Cursor's own user settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Cursor {
    pub file: PathBuf,
    /// Your own value for the setting.
    pub set: Option<bool>,
    /// How the setting would be added; None when Bigman cannot do it.
    pub edit: Option<Edit>,
}

fn object(text: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    match serde_json::from_str(&strip_jsonc(text)).ok()? {
        serde_json::Value::Object(o) => Some(o),
        _ => None,
    }
}

/// The first `{`, past any comments before it.
fn opening(text: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        if trimmed.starts_with('{') {
            return Some(at);
        } else if trimmed.starts_with("//") {
            at += trimmed.find('\n')?;
        } else if trimmed.starts_with("/*") {
            at += trimmed.find("*/")? + 2;
        } else {
            return None;
        }
    }
}

/// The setting as the first entry of the settings object, on a line of its
/// own, or None when the file does not read as settings afterwards.
fn insertion(text: &str) -> Option<(usize, String)> {
    if text.trim().is_empty() {
        return (text.is_empty()).then(|| (0, format!("{{\n    \"{KEY}\": true\n}}\n")));
    }
    let was = object(text)?;
    let at = opening(text)? + 1;
    let new = if was.is_empty() {
        format!("\n    \"{KEY}\": true\n")
    } else {
        format!("\n    \"{KEY}\": true,")
    };
    let mut changed = text.to_string();
    changed.insert_str(at, &new);
    let mut now = object(&changed)?;
    (now.remove(KEY) == Some(true.into()) && now == was).then_some((at, new))
}

/// Every text [`insertion`] can write.
fn written() -> [String; 3] {
    [
        format!("{{\n    \"{KEY}\": true\n}}\n"),
        format!("\n    \"{KEY}\": true\n"),
        format!("\n    \"{KEY}\": true,"),
    ]
}

fn state(file: &Path, found: &Found) -> Cursor {
    let text = match found {
        Found::Text(t) => t.as_str(),
        _ => "",
    };
    let set = object(text).and_then(|o| o.get(KEY)?.as_bool());
    let edit = set.is_none().then(|| insertion(text)).flatten();
    Cursor {
        file: file.into(),
        set,
        edit: edit.and_then(|(at, new)| {
            Edit::new(
                file,
                found,
                vec![Cut {
                    at,
                    new,
                    ..Default::default()
                }],
            )
        }),
    }
}

fn folder(home: &Path) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("Cursor/User")
}

/// Cursor's settings, when you used it in the last three months.
pub fn gather(home: &Path, unread: &mut Vec<(String, SkipReason, String)>) -> Option<Cursor> {
    let folder = folder(home);
    // Cursor writes here whenever it runs.
    let used = fs::metadata(folder.join("globalStorage/state.vscdb"))
        .and_then(|m| m.modified())
        .ok()?;
    if SystemTime::now()
        .duration_since(used)
        .is_ok_and(|age| age > USED_WITHIN)
    {
        return None;
    }
    let file = folder.join("settings.json");
    let found = edit::find(&file);
    if let Found::Unreadable(why) = &found {
        unread.push((CHECK.into(), SkipReason::Unreadable, why.clone()));
        return None;
    }
    let mut c = state(&file, &found);
    if !edit::can_change(&file) {
        c.edit = None;
    }
    Some(c)
}

pub(super) fn assess(b: &mut Builder) {
    let Some(c) = &b.inputs.cursor else {
        return;
    };
    match c.set {
        Some(true) => {
            b.ok(CHECK, "Cursor asks before it trusts a folder.");
            return;
        }
        // You turned it off yourself; that is an answer.
        Some(false) => {
            b.checked(CHECK);
            return;
        }
        None => {}
    }
    let (fix, change) = match &c.edit {
        Some(edit) => (
            Fix::Bigman {
                admin: false,
                verb: "Turn on".into(),
            },
            Some((
                Work::User(Change::user(vec![Step::Edit(edit.clone())])),
                Before::Added {
                    text: edit.cuts.iter().map(|c| c.new.as_str()).collect(),
                    created: edit.seen.is_none(),
                    folder: false,
                },
            )),
        ),
        None => (
            Fix::Manual {
                steps: format!("In Cursor, run Preferences: Open User Settings (JSON) from the command palette and add \"{KEY}\": true."),
            },
            None,
        ),
    };
    b.suggest(
        RULE.into(),
        RULE,
        Severity::Info,
        "Have Cursor ask before it trusts a folder",
        "Cursor treats every folder you open as trusted, so a project can start its own tasks as soon as you open it.".into(),
        format!("{}\n{KEY}: not set (Cursor's default is off)", c.file.display()),
        "Fake job interviews and copied projects hide a task that runs when the folder opens. With workspace trust on, nothing in a new folder runs until you say you trust it. VS Code already works this way.",
        "Cursor asks once for each folder you open, including the ones you have now. In a folder you do not trust, its AI features, tasks and some extensions stay off. It applies after you restart Cursor.".into(),
        fix,
        change,
    );
    b.checked(CHECK);
}

pub fn undo(text: &str, created: bool, home: &Path) -> Option<Change> {
    written().iter().any(|t| t == text).then(|| {
        Change::user(vec![Step::PutBack(PutBack {
            path: folder(home).join("settings.json"),
            swaps: vec![(text.into(), String::new())],
            created,
            folder: false,
        })])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::hardening::{assess as review, undo_change, Inputs, Suggestion};

    fn suggestion(c: Cursor) -> Option<Suggestion> {
        let i = Inputs {
            cursor: Some(c),
            ..Default::default()
        };
        review(&i, &Default::default())
            .0
            .into_iter()
            .find(|s| s.rule == RULE)
    }

    #[test]
    fn the_setting_goes_in_first_and_comes_out_exactly() {
        let line = "    \"security.workspace.trust.enabled\": true";
        for (was, now) in [
            ("", format!("{{\n{line}\n}}\n")),
            ("{}", format!("{{\n{line}\n}}")),
            (
                "{ // none yet\n}\n",
                format!("{{\n{line}\n // none yet\n}}\n"),
            ),
            (
                "// mine {\n/* { */ {\n\t\"a\": \"}\", // x\n\t\"b\": [1,],\n}",
                format!(
                    "// mine {{\n/* {{ */ {{\n{line},\n\t\"a\": \"}}\", // x\n\t\"b\": [1,],\n}}"
                ),
            ),
        ] {
            let found = if was.is_empty() {
                Found::Missing
            } else {
                Found::Text(was.into())
            };
            let c = state(&folder(&crate::store::home()).join("settings.json"), &found);
            let edit = c.edit.clone().unwrap_or_else(|| panic!("{was}"));
            assert_eq!(edit.on(was).unwrap(), now);
            assert_eq!(state(&c.file, &Found::Text(now.clone())).set, Some(true));
            let s = suggestion(c.clone()).unwrap();
            assert_eq!(s.severity, Severity::Info);
            let Work::User(u) = undo_change(RULE, &s.change.unwrap().1).unwrap() else {
                panic!("made as you")
            };
            let [Step::PutBack(back)] = u.steps.as_slice() else {
                panic!("{u:?}")
            };
            assert_eq!(back.path, c.file);
            assert_eq!(back.on(&now).unwrap(), was);
        }
    }

    #[test]
    fn your_own_answer_and_odd_files_are_left_alone() {
        let c = |t: &str| state(Path::new("/x"), &Found::Text(t.into()));
        assert!(suggestion(c(&format!("{{\"{KEY}\": true}}"))).is_none());
        assert!(suggestion(c(&format!("{{\"{KEY}\": false}}"))).is_none());
        for odd in ["[]", "{ \"a\": ", "not json", "  \n"] {
            let s = suggestion(c(odd)).unwrap();
            assert!(matches!(s.fix, Fix::Manual { .. }) && s.change.is_none());
        }
        let added = |text: &str| Before::Added {
            text: text.into(),
            created: false,
            folder: false,
        };
        assert!(undo_change(RULE, &added("\n    \"a\": 1,")).is_err());
    }

    #[test]
    fn an_editor_you_no_longer_use_is_not_reported() {
        let d = tempfile::tempdir().unwrap();
        // Not through XDG_CONFIG_HOME, which the test cannot set safely.
        if std::env::var_os("XDG_CONFIG_HOME").is_some() {
            return;
        }
        let mut unread = vec![];
        assert_eq!(gather(d.path(), &mut unread), None);
        let state = folder(d.path()).join("globalStorage/state.vscdb");
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        fs::write(&state, "").unwrap();
        assert!(gather(d.path(), &mut unread).unwrap().edit.is_some());
        fs::File::options()
            .write(true)
            .open(&state)
            .unwrap()
            .set_modified(SystemTime::now() - 2 * USED_WITHIN)
            .unwrap();
        assert_eq!(gather(d.path(), &mut unread), None);
        assert!(unread.is_empty());
    }
}
