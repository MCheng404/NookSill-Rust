//! Pure decisions for apps with several top-level windows.
//!
//! Window handles stay opaque integers here; Win32 lives in `nooksill-platform`.
//! Keeping the choice logic pure makes the grouped-click and preview rules
//! testable without a desktop session.

/// One window of a running app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRef {
    /// Opaque window handle; never interpreted here.
    pub hwnd: isize,
    /// Whether the window is minimized.
    pub minimized: bool,
    /// Whether this window currently holds the foreground.
    pub foreground: bool,
}

/// What a dock click should do for a group of windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupAction {
    /// Nothing running: launch a new instance.
    Launch,
    /// Minimize every window; used when a group member is already in front.
    MinimizeAll,
    /// Restore and foreground this window.
    Focus(isize),
}

impl GroupAction {
    /// Whether the app counts as running after this action.
    #[must_use]
    pub const fn is_running(self) -> bool {
        !matches!(self, Self::Launch)
    }
}

/// Pick the click target of a group, following Windows taskbar semantics.
///
/// When `toggle` is on and any member is in front, minimize the whole group;
/// otherwise raise the topmost non-minimized window, or restore the first
/// minimized one when the app is entirely minimized.
#[must_use]
pub fn group_click(windows: &[WindowRef], toggle: bool) -> GroupAction {
    let Some(first) = windows.first() else {
        return GroupAction::Launch;
    };
    if toggle && windows.iter().any(|w| w.foreground) {
        return GroupAction::MinimizeAll;
    }
    if let Some(w) = windows.iter().find(|w| !w.minimized) {
        return GroupAction::Focus(w.hwnd);
    }
    GroupAction::Focus(first.hwnd)
}

/// Sharpen a window list for preview display.
///
/// Rejects invalid handles and caps the count so the preview cannot grow past
/// the screen. De-duplication keeps one row per handle.
#[must_use]
pub fn preview_windows(windows: &[WindowRef], limit: usize) -> Vec<isize> {
    let mut out = Vec::new();
    for w in windows {
        if w.hwnd <= 0 || out.contains(&w.hwnd) {
            continue;
        }
        out.push(w.hwnd);
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(hwnd: isize, minimized: bool, foreground: bool) -> WindowRef {
        WindowRef {
            hwnd,
            minimized,
            foreground,
        }
    }

    #[test]
    fn empty_group_launches() {
        assert_eq!(group_click(&[], true), GroupAction::Launch);
        assert!(preview_windows(&[], 8).is_empty());
    }

    #[test]
    fn foreground_member_minimizes_the_whole_group() {
        let ws = [w(1, false, false), w(2, false, true), w(3, true, false)];
        assert_eq!(group_click(&ws, true), GroupAction::MinimizeAll);
        // With toggle off, the click only raises the first available window.
        assert_eq!(group_click(&ws, false), GroupAction::Focus(1));
    }

    #[test]
    fn entirely_minimized_group_restores_the_first_window() {
        let ws = [w(7, true, false), w(8, true, false)];
        assert_eq!(group_click(&ws, true), GroupAction::Focus(7));
    }

    #[test]
    fn preview_uses_distinct_valid_handles_in_order() {
        let ws = [
            w(0, false, false),
            w(4, false, false),
            w(4, false, false),
            w(9, false, false),
        ];
        assert_eq!(preview_windows(&ws, 8), vec![4, 9]);
        assert_eq!(preview_windows(&ws, 1), vec![4]);
    }
}
