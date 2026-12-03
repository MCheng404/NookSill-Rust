//! Capture resolution and cadence, published from config.
//!
//! These were compile-time constants while capture was the only frost path.
//! Now that it is one of three selectable implementations, the path that stays
//! available has to expose its cost/latency trade without a rebuild.
//!
//! Read once per capture tick rather than cached at thread start, so a slider
//! applies to the running thread instead of restarting it (ADR-080).
//!
//! Whole milliseconds and whole percent, so integer atomics round-trip at
//! exactly the granularity the config keys expose.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

/// How often the legacy path reads the desktop, and at what resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cadence {
    /// Capture size as a percent of the client area.
    pub capture_pct: u8,
    /// Follow-up interval while the desktop keeps changing.
    pub active: Duration,
    /// First interval after a capture saw no change; doubles from here.
    pub idle: Duration,
    /// Ceiling for that doubling.
    pub idle_max: Duration,
    /// Cheap pixel-probe period, which also bounds the reaction time.
    pub probe: Duration,
    /// Hard floor between two full captures.
    pub min_gap: Duration,
    /// Forced capture interval for probes that cannot see changes.
    pub force_gap: Duration,
}

impl Default for Cadence {
    fn default() -> Self {
        Self {
            capture_pct: 25,
            active: Duration::from_millis(50),
            idle: Duration::from_millis(100),
            idle_max: Duration::from_millis(800),
            probe: Duration::from_millis(25),
            min_gap: Duration::from_millis(40),
            force_gap: Duration::from_millis(300),
        }
    }
}

static PCT: AtomicU32 = AtomicU32::new(25);
static ACTIVE: AtomicU32 = AtomicU32::new(50);
static IDLE: AtomicU32 = AtomicU32::new(100);
static IDLE_MAX: AtomicU32 = AtomicU32::new(800);
static PROBE: AtomicU32 = AtomicU32::new(25);
static MIN_GAP: AtomicU32 = AtomicU32::new(40);
static FORCE: AtomicU32 = AtomicU32::new(300);

/// Publish a cadence. Called from `sync_prefs`.
///
/// The floors are not cosmetic: a zero probe period would spin the capture
/// thread, and a zero capture percent would ask GDI for an empty bitmap.
pub fn set_cadence(c: Cadence) {
    let ms = |d: Duration, lo: u32, hi: u32| (d.as_millis() as u32).clamp(lo, hi);
    PCT.store(u32::from(c.capture_pct).clamp(10, 100), Relaxed);
    ACTIVE.store(ms(c.active, 16, 500), Relaxed);
    IDLE.store(ms(c.idle, 50, 2000), Relaxed);
    IDLE_MAX.store(ms(c.idle_max, 100, 5000), Relaxed);
    PROBE.store(ms(c.probe, 5, 200), Relaxed);
    MIN_GAP.store(ms(c.min_gap, 10, 500), Relaxed);
    FORCE.store(ms(c.force_gap, 100, 3000), Relaxed);
}

/// The cadence currently in effect.
#[must_use]
pub fn cadence() -> Cadence {
    let d = |v: &AtomicU32| Duration::from_millis(u64::from(v.load(Relaxed)));
    Cadence {
        capture_pct: PCT.load(Relaxed) as u8,
        active: d(&ACTIVE),
        idle: d(&IDLE),
        idle_max: d(&IDLE_MAX),
        probe: d(&PROBE),
        min_gap: d(&MIN_GAP),
        force_gap: d(&FORCE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_and_read_round_trip_at_config_granularity() {
        let want = Cadence {
            capture_pct: 40,
            active: Duration::from_millis(33),
            idle: Duration::from_millis(120),
            idle_max: Duration::from_millis(1200),
            probe: Duration::from_millis(10),
            min_gap: Duration::from_millis(25),
            force_gap: Duration::from_millis(450),
        };
        set_cadence(want);
        assert_eq!(cadence(), want);
        set_cadence(Cadence::default());
        assert_eq!(cadence(), Cadence::default());
    }

    /// A zero period would spin the thread and a zero percent would ask GDI
    /// for an empty bitmap, so both must clamp rather than pass through.
    #[test]
    fn a_zero_cadence_clamps_to_a_working_floor() {
        set_cadence(Cadence {
            capture_pct: 0,
            active: Duration::ZERO,
            idle: Duration::ZERO,
            idle_max: Duration::ZERO,
            probe: Duration::ZERO,
            min_gap: Duration::ZERO,
            force_gap: Duration::ZERO,
        });
        let c = cadence();
        assert_eq!(c.capture_pct, 10);
        assert_eq!(c.probe, Duration::from_millis(5));
        assert_eq!(c.min_gap, Duration::from_millis(10));
        assert!(c.active > Duration::ZERO && c.idle > Duration::ZERO);
        set_cadence(Cadence::default());
    }
}
