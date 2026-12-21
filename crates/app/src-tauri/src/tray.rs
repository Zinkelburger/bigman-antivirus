//! Tray icon: quiet; attention while there is something to look at first (the
//! same count the rail badge and the top of Overview show; what can wait is only
//! in the tooltip); problem when the daemon is down or
//! malware signatures are missing or out of date (the checkup's threshold). The
//! tooltip names the cause. A left click opens the window. The right-click menu: Open, Pause notifications (a daemon setting, since
//! the daemon raises them), and two ways to quit, because bigmand outlives the
//! window unless asked to stop. Closing the window leaves the app here when the
//! desktop shows tray icons.
use crate::daemon::Launcher;
use bigman_core::{
    ipc::{client::Client, Live, Request, Response},
    model::{now, Attention},
};
use std::{
    process::{Command, Stdio},
    sync::Arc,
    time::Duration,
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayState {
    Quiet,
    Attention,
    Problem,
}

const QUIET: &[u8] = include_bytes!("../icons/tray-quiet.png");
const ATTENTION: &[u8] = include_bytes!("../icons/tray-attention.png");
const PROBLEM: &[u8] = include_bytes!("../icons/tray-problem.png");

fn icon(state: TrayState) -> tauri::Result<Image<'static>> {
    Image::from_bytes(match state {
        TrayState::Quiet => QUIET,
        TrayState::Attention => ATTENTION,
        TrayState::Problem => PROBLEM,
    })
}

/// What the tray shows: the icon, and the line under the name "Bigman" (the tray
/// item's title) when the pointer rests on it, which says why.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shown {
    pub state: TrayState,
    pub tooltip: String,
}

/// None with nothing open.
fn waiting(a: Attention) -> Option<String> {
    match (a.important, a.open) {
        (0, 0) => None,
        (0, 1) => Some("1 entry can wait".into()),
        (0, n) => Some(format!("{n} entries can wait")),
        (1, _) => Some("1 thing to look at first".into()),
        (n, _) => Some(format!("{n} things to look at first")),
    }
}

/// The icon and its tooltip from what the daemon said: `None` when it did not answer.
pub fn shown(
    status: Option<&bigman_core::ipc::ProtectionStatus>,
    attention: Attention,
    now: u64,
) -> Shown {
    let Some(status) = status else {
        return Shown {
            state: TrayState::Problem,
            tooltip: "Background checks are not running".into(),
        };
    };
    let problem = match &status.signatures {
        None => Some("No malware signatures yet".to_string()),
        Some(s) if s.stale => Some(format!(
            "Malware signatures are {} days old",
            now.saturating_sub(s.updated) / 86_400
        )),
        Some(_) => None,
    };
    match (problem, waiting(attention)) {
        (Some(p), None) => Shown {
            state: TrayState::Problem,
            tooltip: p,
        },
        (Some(p), Some(w)) => Shown {
            state: TrayState::Problem,
            tooltip: format!("{p} · {w}"),
        },
        (None, None) => Shown {
            state: TrayState::Quiet,
            tooltip: "Nothing to review".into(),
        },
        (None, Some(w)) => Shown {
            state: if attention.important > 0 {
                TrayState::Attention
            } else {
                TrayState::Quiet
            },
            tooltip: w,
        },
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Bigman", true, None::<&str>)?;
    let pause = MenuItem::with_id(
        app,
        "pause",
        "Pause notifications for 1 hour",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(
        app,
        "quit",
        "Quit, keep background checks running",
        true,
        None::<&str>,
    )?;
    let quit_all = MenuItem::with_id(
        app,
        "quit_all",
        "Quit and stop background checks",
        true,
        None::<&str>,
    )?;
    let menu = Menu::with_items(app, &[&open, &pause, &quit, &quit_all])?;
    let tray = TrayIconBuilder::with_id("bigman")
        .icon(icon(TrayState::Quiet)?)
        // The name the desktop lists this icon under, and the tooltip's first line.
        .title("Bigman")
        .tooltip("Nothing to review")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                crate::show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => crate::show_window(app),
            "pause" => {
                let launcher = app.state::<Arc<Launcher>>().inner().clone();
                std::thread::spawn(move || pause_notifications(&launcher));
            }
            "quit" => app.exit(0),
            "quit_all" => {
                let launcher = app.state::<Arc<Launcher>>().inner().clone();
                let app = app.clone();
                std::thread::spawn(move || {
                    launcher.stop_daemon();
                    app.exit(0);
                });
            }
            _ => {}
        })
        .build(app)?;

    // The open count changes the moment an item opens or closes: a subscription
    // wakes the loop then. It also asks every 15 seconds, for signatures and for
    // a daemon that went away.
    let (wake, woken) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || loop {
        if let Ok(mut client) = Client::connect() {
            let _ = client.subscribe(true, false, |live| match live {
                Live::Attention(_) => wake.send(()).is_ok(),
                _ => true,
            });
        }
        std::thread::sleep(Duration::from_secs(5));
    });
    let launcher = app.state::<Arc<Launcher>>().inner().clone();
    std::thread::spawn(move || {
        let mut last: Option<Shown> = None;
        loop {
            // A daemon that answers with an error keeps what was shown.
            if let Some(now_shown) = current_state(&launcher) {
                let icon_ok = last.as_ref().map(|l| l.state) == Some(now_shown.state)
                    || tray.set_icon(icon(now_shown.state).ok()).is_ok();
                // Only what took is remembered, so a failed change is tried again.
                if icon_ok
                    && last.as_ref() != Some(&now_shown)
                    && tray.set_tooltip(Some(now_shown.tooltip.as_str())).is_ok()
                {
                    last = Some(now_shown);
                }
            }
            let _ = woken.recv_timeout(Duration::from_secs(15));
        }
    });
    Ok(())
}

/// Whether this desktop shows tray icons: something owns the StatusNotifierItem
/// watcher name, as KDE Plasma does and GNOME does with the AppIndicator extension.
/// Asked through `gdbus`, which ships with GLib. No answer counts as no tray, so a
/// closed window is never left running where nothing on screen leads back to it.
pub fn desktop_has_tray() -> bool {
    Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.freedesktop.DBus",
            "--object-path",
            "/org/freedesktop/DBus",
            "--method",
            "org.freedesktop.DBus.NameHasOwner",
            "org.kde.StatusNotifierWatcher",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success() && out.stdout.starts_with(b"(true"))
}

fn pause_notifications(launcher: &Launcher) {
    if let Ok(Response::Notifications(mut settings)) = launcher.request(Request::Notifications) {
        settings.paused_until = Some(now() + 3_600);
        let _ = launcher.request(Request::SetNotifications { settings });
    }
}

fn current_state(launcher: &Launcher) -> Option<Shown> {
    let Ok(Response::Status(status)) = launcher.request(Request::Status) else {
        return Some(shown(None, Attention::default(), now()));
    };
    match launcher.request(Request::Attention) {
        Ok(Response::Attention(a)) => Some(shown(Some(&status), a, now())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bigman_core::{checks::doctor::SignatureState, ipc::ProtectionStatus};

    fn status(signatures: Option<SignatureState>) -> ProtectionStatus {
        ProtectionStatus {
            checked_at: 0,
            tools: vec![],
            signatures,
            monitor: None,
            last_scan: None,
            downloads: "/home/sam/Downloads".into(),
            receipt_hook: None,
            services: false,
            login: bigman_core::checks::setup::LoginServices {
                daemon: bigman_core::checks::setup::StartedBy::Off,
                update: bigman_core::checks::setup::StartedBy::Off,
                packaged: false,
                own_units: false,
            },
            monitor_expected: false,
        }
    }

    fn signatures(updated: u64, stale: bool) -> Option<SignatureState> {
        Some(SignatureState {
            updated,
            location: "/var/lib/clamav".into(),
            stale,
        })
    }

    #[test]
    fn the_tray_shows_what_to_look_at_first_and_names_the_cause_of_a_problem() {
        let now = 10 * 86_400;
        let none = Attention::default();
        let open = |important, open| Attention {
            open,
            important,
            ..none
        };
        let fresh = status(signatures(now - 3_600, false));
        assert_eq!(
            shown(Some(&fresh), none, now),
            Shown {
                state: TrayState::Quiet,
                tooltip: "Nothing to review".into()
            }
        );
        assert_eq!(
            shown(Some(&fresh), open(2, 9), now),
            Shown {
                state: TrayState::Attention,
                tooltip: "2 things to look at first".into()
            }
        );
        // What can wait does not change the icon.
        assert_eq!(
            shown(Some(&fresh), open(0, 9), now),
            Shown {
                state: TrayState::Quiet,
                tooltip: "9 entries can wait".into()
            }
        );
        assert_eq!(
            shown(None, none, now).tooltip,
            "Background checks are not running"
        );
        assert_eq!(
            shown(Some(&status(None)), open(1, 1), now),
            Shown {
                state: TrayState::Problem,
                tooltip: "No malware signatures yet · 1 thing to look at first".into()
            }
        );
        // The daemon decides staleness with the one threshold the app uses too.
        let old = status(signatures(now - 4 * 86_400, true));
        assert_eq!(
            shown(Some(&old), none, now).tooltip,
            "Malware signatures are 4 days old"
        );
        assert_eq!(
            shown(
                Some(&status(signatures(now - 4 * 86_400, false))),
                none,
                now
            )
            .state,
            TrayState::Quiet
        );
    }
}
