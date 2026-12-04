//! Shared snapshot of registered notification icons.
//!
//! The hook DLL writes this cache in each owner process. The Dock reads it as
//! its only tray data source, so no taskbar element or screenshot is needed.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;

/// Maximum icons kept in the shared snapshot.
pub const MAX_TRAY_ICONS: usize = 64;
/// Stored icon side in pixels; a 32pt cell maps to 48 px at 150% DPI.
pub const TRAY_ICON_SIZE: usize = 48;
const CACHE_MAGIC: u32 = 0x4E4F4F4B;
const CACHE_VERSION: u32 = 1;

/// Named mutex protecting the snapshot across processes.
pub const TRAY_CACHE_MUTEX: &str = r"Local\NookSillTrayCache";

/// One registered notification icon.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrayCacheEntry {
    /// Nonzero while the registration is live.
    pub used: u32,
    /// Owning process id.
    pub pid: u32,
    /// Window receiving tray callback messages.
    pub owner_hwnd: u64,
    /// Application icon id.
    pub callback_id: u32,
    /// Callback message id from `NOTIFYICONDATAW`.
    pub callback_message: u32,
    /// `NOTIFY_ICON_DATA_FLAGS` seen on registration.
    pub flags: u32,
    /// Raw GUID bytes, used when `NIF_GUID` is set.
    pub guid: [u8; 16],
    /// Number of meaningful UTF-16 units in `label`.
    pub label_len: u32,
    /// Tooltip text.
    pub label: [u16; 128],
    /// Number of meaningful UTF-16 units in `exe`.
    pub exe_len: u32,
    /// Owning executable path.
    pub exe: [u16; 260],
    /// Bitmap width.
    pub width: u32,
    /// Bitmap height.
    pub height: u32,
    /// Straight RGBA pixels.
    pub rgba: [u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4],
    /// First-registration order; icon updates keep the original value.
    pub stamp: u64,
}

impl Default for TrayCacheEntry {
    fn default() -> Self {
        Self {
            used: 0,
            pid: 0,
            owner_hwnd: 0,
            callback_id: 0,
            callback_message: 0,
            flags: 0,
            guid: [0; 16],
            label_len: 0,
            label: [0; 128],
            exe_len: 0,
            exe: [0; 260],
            width: 0,
            height: 0,
            rgba: [0; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4],
            stamp: 0,
        }
    }
}

/// Fixed-layout snapshot streamed to one file.
#[derive(Clone, Debug, Default)]
pub struct TrayCache {
    /// Number of used entries.
    pub count: u32,
    /// Incremented on every write.
    pub sequence: u64,
    /// Icon slots.
    pub entries: Vec<TrayCacheEntry>,
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u16_slice(out: &mut Vec<u8>, values: &[u16]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}

impl TrayCacheEntry {
    fn encode(&self, out: &mut Vec<u8>) {
        put_u32(out, self.used);
        put_u32(out, self.pid);
        put_u64(out, self.owner_hwnd);
        put_u32(out, self.callback_id);
        put_u32(out, self.callback_message);
        put_u32(out, self.flags);
        out.extend_from_slice(&self.guid);
        put_u32(out, self.label_len);
        put_u16_slice(out, &self.label);
        put_u32(out, self.exe_len);
        put_u16_slice(out, &self.exe);
        put_u32(out, self.width);
        put_u32(out, self.height);
        out.extend_from_slice(&self.rgba);
        put_u64(out, self.stamp);
    }

    fn take_u32(bytes: &[u8], at: &mut usize) -> Option<u32> {
        let end = at.checked_add(4)?;
        let value = u32::from_le_bytes(bytes.get(*at..end)?.try_into().ok()?);
        *at = end;
        Some(value)
    }

    fn take_u64(bytes: &[u8], at: &mut usize) -> Option<u64> {
        let end = at.checked_add(8)?;
        let value = u64::from_le_bytes(bytes.get(*at..end)?.try_into().ok()?);
        *at = end;
        Some(value)
    }

    fn take_u16<const N: usize>(bytes: &[u8], at: &mut usize) -> Option<[u16; N]> {
        let end = at.checked_add(N * 2)?;
        let slice = bytes.get(*at..end)?;
        let mut out = [0_u16; N];
        for (dst, chunk) in out.iter_mut().zip(slice.as_chunks::<2>().0) {
            *dst = u16::from_le_bytes(*chunk);
        }
        *at = end;
        Some(out)
    }

    fn take_array<const N: usize>(bytes: &[u8], at: &mut usize) -> Option<[u8; N]> {
        let end = at.checked_add(N)?;
        let out = bytes.get(*at..end)?.try_into().ok()?;
        *at = end;
        Some(out)
    }

    fn decode(bytes: &[u8], at: &mut usize) -> Option<Self> {
        Some(Self {
            used: Self::take_u32(bytes, at)?,
            pid: Self::take_u32(bytes, at)?,
            owner_hwnd: Self::take_u64(bytes, at)?,
            callback_id: Self::take_u32(bytes, at)?,
            callback_message: Self::take_u32(bytes, at)?,
            flags: Self::take_u32(bytes, at)?,
            guid: Self::take_array(bytes, at)?,
            label_len: Self::take_u32(bytes, at)?,
            label: Self::take_u16(bytes, at)?,
            exe_len: Self::take_u32(bytes, at)?,
            exe: Self::take_u16(bytes, at)?,
            width: Self::take_u32(bytes, at)?,
            height: Self::take_u32(bytes, at)?,
            rgba: Self::take_array(bytes, at)?,
            stamp: Self::take_u64(bytes, at)?,
        })
    }
}

fn header(bytes: &[u8]) -> Option<(u32, u32, u32, u64)> {
    let mut at = 0;
    let magic = TrayCacheEntry::take_u32(bytes, &mut at)?;
    let version = TrayCacheEntry::take_u32(bytes, &mut at)?;
    let count = TrayCacheEntry::take_u32(bytes, &mut at)?;
    let sequence = TrayCacheEntry::take_u64(bytes, &mut at)?;
    if magic != CACHE_MAGIC || version != CACHE_VERSION {
        return None;
    }
    Some((magic, version, count, sequence))
}

fn decode_cache(bytes: &[u8]) -> Option<TrayCache> {
    let (_, _, _, sequence) = header(bytes)?;
    let mut at = 20;
    let mut out = TrayCache {
        sequence,
        ..TrayCache::default()
    };
    // The writer keeps slot positions stable; `count` is only the used total.
    while at < bytes.len() && out.entries.len() < MAX_TRAY_ICONS {
        out.entries.push(TrayCacheEntry::decode(bytes, &mut at)?);
    }
    out.count = out.entries.iter().filter(|e| e.used != 0).count() as u32;
    Some(out)
}

impl TrayCache {
    /// Read the snapshot, returning an empty one for a missing/invalid file.
    #[must_use]
    pub fn read() -> Self {
        let Ok(mut file) = OpenOptions::new().read(true).open(tray_cache_path()) else {
            return Self::default();
        };
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return Self::default();
        }
        decode_cache(&bytes).unwrap_or_default()
    }

    /// Read only the sequence number without loading icon pixels.
    #[must_use]
    pub fn read_sequence() -> Option<u64> {
        let mut file = OpenOptions::new().read(true).open(tray_cache_path()).ok()?;
        let mut head = [0_u8; 20];
        file.read_exact(&mut head).ok()?;
        header(&head).map(|(_, _, _, sequence)| sequence)
    }

    /// Atomically replace the snapshot.
    pub fn write(&self) -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(1_100_000);
        put_u32(&mut bytes, CACHE_MAGIC);
        put_u32(&mut bytes, CACHE_VERSION);
        put_u32(&mut bytes, self.count);
        put_u64(&mut bytes, self.sequence);
        for entry in &self.entries {
            entry.encode(&mut bytes);
        }
        let path = tray_cache_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&temp)?;
        file.write_all(&bytes)?;
        // No fsync: the snapshot is derived data that the next registration
        // rewrites anyway, and this write runs on other apps' UI threads.
        fs::rename(temp, path)
    }

    /// Recompute the used count.
    pub fn refresh_count(&mut self) {
        self.count = self.entries.iter().filter(|e| e.used != 0).count() as u32;
        self.entries.truncate(MAX_TRAY_ICONS);
    }
}

/// Snapshot file path.
#[must_use]
pub fn tray_cache_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("NookSill").join("tray-icons.bin");
    }
    PathBuf::from("NookSill").join("tray-icons.bin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_cache_has_zero_count() {
        let cache = TrayCache::default();
        assert_eq!(cache.count, 0);
        assert_eq!(cache.sequence, 0);
    }

    #[test]
    fn sequence_header_reads_eight_bytes_at_offset_twelve() {
        let mut bytes = Vec::new();
        put_u32(&mut bytes, CACHE_MAGIC);
        put_u32(&mut bytes, CACHE_VERSION);
        put_u32(&mut bytes, 3);
        put_u64(&mut bytes, 0x0102_0304_0506_0708);
        assert_eq!(
            header(&bytes).map(|(_, _, _, sequence)| sequence),
            Some(0x0102_0304_0506_0708)
        );
    }

    #[test]
    fn decode_reads_all_slots_not_only_the_used_count() {
        let unused = TrayCacheEntry::default();
        let used = TrayCacheEntry {
            used: 1,
            label: {
                let mut label = [0; 128];
                label[0] = u16::from(b'Q');
                label
            },
            label_len: 1,
            ..TrayCacheEntry::default()
        };
        let mut bytes = Vec::new();
        put_u32(&mut bytes, CACHE_MAGIC);
        put_u32(&mut bytes, CACHE_VERSION);
        put_u32(&mut bytes, 1);
        put_u64(&mut bytes, 9);
        unused.encode(&mut bytes);
        used.encode(&mut bytes);
        let decoded = decode_cache(&bytes).unwrap();
        assert_eq!(decoded.count, 1);
        assert_eq!(decoded.sequence, 9);
        assert_eq!(decoded.entries.len(), 2);
        assert_eq!(decoded.entries[1].label[0], u16::from(b'Q'));
    }

    #[test]
    fn round_trip_preserves_pixels() {
        let mut cache = TrayCache::default();
        cache.entries.push(TrayCacheEntry::default());
        cache.entries[0].used = 1;
        cache.entries[0].rgba[0] = 7;
        cache.entries[0].rgba[TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4 - 1] = 9;
        cache.refresh_count();
        let mut bytes = Vec::new();
        put_u32(&mut bytes, CACHE_MAGIC);
        put_u32(&mut bytes, CACHE_VERSION);
        put_u32(&mut bytes, cache.count);
        put_u64(&mut bytes, cache.sequence);
        for entry in &cache.entries {
            entry.encode(&mut bytes);
        }
        let mut at = 0;
        assert_eq!(TrayCacheEntry::take_u32(&bytes, &mut at), Some(CACHE_MAGIC));
        assert_eq!(
            TrayCacheEntry::take_u32(&bytes, &mut at),
            Some(CACHE_VERSION)
        );
        assert_eq!(TrayCacheEntry::take_u32(&bytes, &mut at), Some(1));
        assert_eq!(TrayCacheEntry::take_u64(&bytes, &mut at), Some(0));
        let first = TrayCacheEntry::decode(&bytes, &mut at).unwrap();
        assert_eq!(first.rgba[0], 7);
        assert_eq!(first.rgba[TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4 - 1], 9);
    }
}
