//! The keyboard after full screen, on macOS. Leaving it, by our button or by
//! the system's green one, makes the window library give the keys to a view
//! of its own: none reaches the app until the next click. They go back to
//! the webview here.
#![cfg(any(test, target_os = "macos"))]

use std::time::{Duration, Instant};

/// How long after the first size out of full screen others still belong to
/// leaving it: the system animates, and the last one comes at the end.
const LEAVING: Duration = Duration::from_secs(5);

/// What the sizes of a window say about it leaving full screen.
struct Watch {
    full: bool,
    left: Option<Instant>,
}

impl Watch {
    const fn new() -> Self {
        Self {
            full: false,
            left: None,
        }
    }

    /// Notes a new size; says whether the window is leaving full screen.
    fn resized(&mut self, full: bool, now: Instant) -> bool {
        if std::mem::replace(&mut self.full, full) && !full {
            self.left = Some(now);
        }
        !full
            && self
                .left
                .is_some_and(|at| now.saturating_duration_since(at) < LEAVING)
    }
}

/// Gives the keys back to the webview while `window` leaves full screen.
#[cfg(target_os = "macos")]
pub(crate) fn keep_keys(window: &tauri::Window) {
    use std::sync::Mutex;
    use tauri::Manager;

    /// The library takes the keys on the turn after the last size.
    const AFTER: Duration = Duration::from_millis(100);
    static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

    let Ok(full) = window.is_fullscreen() else {
        return;
    };
    let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if !watch.resized(full, Instant::now()) {
        return;
    }
    let Some(webview) = window.get_webview_window(window.label()) else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(AFTER);
        let _ = AsRef::<tauri::Webview>::as_ref(&webview).set_focus();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_leaving_full_screen_gives_the_keys_back() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let mut w = Watch::new();
        // A window that was never full screen.
        assert!(!w.resized(false, at(0)));
        assert!(!w.resized(true, at(10)));
        assert!(!w.resized(true, at(3_600_000)));
        // Every size while it leaves, the last one included.
        assert!(w.resized(false, at(3_600_010)));
        assert!(w.resized(false, at(3_601_000)));
        assert!(!w.resized(false, at(3_700_000)));
        // Going back in stops it.
        assert!(!w.resized(true, at(3_700_010)));
        assert!(w.resized(false, at(3_700_020)));
        assert!(!w.resized(true, at(3_700_030)));
    }
}
