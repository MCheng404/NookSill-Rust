//! Which compositor path supplies the frost behind a window.
//!
//! The three are a ladder, not three unrelated looks: each step hands more of
//! the work to DWM and gives up a corresponding control.
//!
//! * `Capture` reads the desktop itself, so the blur radius, the glass edge and
//!   the capture cadence are all ours to tune, at the cost of a capture thread
//!   and a layered-window present.
//! * `RedirectionAlpha` keeps that same capture and blur, and only changes how
//!   the result reaches the screen: a non-layered window whose redirection
//!   bitmap carries premultiplied alpha, so `UpdateLayeredWindow` goes away.
//! * `HostBackdrop` lets DWM supply an already-blurred backdrop on every
//!   composite frame. Nothing is captured and nothing is polled, but the blur
//!   strength belongs to the system: `Blur` and the rim keys stop applying.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// Frost implementation selected by `FrostMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Capture,
    RedirectionAlpha,
    HostBackdrop,
}

impl Mode {
    /// Unknown codes fall back to the shipped path rather than to a mode that
    /// silently drops the user's blur settings.
    #[must_use]
    pub const fn from_code(v: i32) -> Self {
        match v {
            1 => Self::RedirectionAlpha,
            2 => Self::HostBackdrop,
            _ => Self::Capture,
        }
    }

    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Capture => 0,
            Self::RedirectionAlpha => 1,
            Self::HostBackdrop => 2,
        }
    }

    /// Whether the capture thread and its cadence settings are in play.
    #[must_use]
    pub const fn captures(self) -> bool {
        !matches!(self, Self::HostBackdrop)
    }

    /// Whether `Blur` and the rim keys still change what is drawn. The settings
    /// page hides those rows when this is false, so they never look effective
    /// while the system is the one deciding.
    #[must_use]
    pub const fn owns_blur(self) -> bool {
        self.captures()
    }
}

static MODE: AtomicU8 = AtomicU8::new(0);

/// Publish the mode. Called from `sync_prefs`.
pub fn set_mode(m: Mode) {
    MODE.store(m.code() as u8, Relaxed);
}

/// The mode currently in effect.
#[must_use]
pub fn mode() -> Mode {
    Mode::from_code(i32::from(MODE.load(Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_unknown_ones_keep_the_shipped_path() {
        for m in [Mode::Capture, Mode::RedirectionAlpha, Mode::HostBackdrop] {
            assert_eq!(Mode::from_code(m.code()), m);
        }
        assert_eq!(Mode::from_code(99), Mode::Capture);
        assert_eq!(Mode::from_code(-1), Mode::Capture);
    }

    /// Only the host backdrop gives up the blur controls; the alpha mode is a
    /// present change and must keep them.
    #[test]
    fn only_the_host_backdrop_gives_up_the_blur_controls() {
        assert!(Mode::Capture.owns_blur() && Mode::Capture.captures());
        assert!(Mode::RedirectionAlpha.owns_blur() && Mode::RedirectionAlpha.captures());
        assert!(!Mode::HostBackdrop.owns_blur() && !Mode::HostBackdrop.captures());
    }

    #[test]
    fn set_and_read_round_trip() {
        let _serial = super::super::mode_test_guard();
        set_mode(Mode::HostBackdrop);
        assert_eq!(mode(), Mode::HostBackdrop);
        set_mode(Mode::Capture);
        assert_eq!(mode(), Mode::Capture);
    }
}
