//! Choices that are not notifications: which of the daemon's automatic checks run.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The automatic checks you can turn off. Everything else the daemon collects
/// only reads what is already on this computer, and is listed in Setup.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
#[ts(export)]
pub struct Preferences {
    /// Check for security updates once a day and after package changes. This uses
    /// the network for public data only; no package list is sent.
    pub check_updates: bool,
    /// Check each new file in Downloads as it arrives.
    pub watch_downloads: bool,
    /// Check each new project folder as it is cloned or unpacked.
    pub watch_projects: bool,
    /// Download ClamAV's malware signatures once a day, into Bigman's private
    /// folder. This uses the network for public data only; nothing is sent.
    pub update_signatures: bool,
    /// Look up packages and extensions in public lists of malicious ones after
    /// you installed something. Downloads the lists then, at most once a day;
    /// no name is sent.
    pub check_installs: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            check_updates: true,
            watch_downloads: true,
            watch_projects: true,
            update_signatures: true,
            check_installs: true,
        }
    }
}

impl Preferences {
    pub const KEY: &'static str = "preferences";

    /// The checks in effect: your stored choice under any policy lock.
    pub fn load(db: &crate::store::db::Db) -> Preferences {
        crate::policy::overlay(
            crate::export::CHECKS,
            &Self::stored(db),
            crate::policy::Applied::load(db).locks(),
        )
    }

    /// Your own choice as stored, which a policy lock does not overwrite.
    pub fn stored(db: &crate::store::db::Db) -> Preferences {
        db.setting(Self::KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default()
    }

    /// Whether the source with this name may run.
    pub fn allows(&self, source: &str) -> bool {
        match source {
            "updates" => self.check_updates,
            "downloads" => self.watch_downloads,
            "projects" => self.watch_projects,
            "signatures" => self.update_signatures,
            "installs" => self.check_installs,
            _ => true,
        }
    }
}
