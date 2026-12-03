//! Win32 system services.
//!
//! This layer only reads system state and calls shell APIs; no dock logic
//! lives here. Every function returns safe types, `unsafe` never escapes.

#![deny(missing_debug_implementations)]

pub mod adapter;
pub mod app_window;
pub mod appbar;
pub mod audio;
pub mod brightness;
pub mod display;
pub mod filedialog;
pub mod folder;
pub mod gpu;
pub mod hostlink;
pub mod hotkey;
pub mod icon;
pub mod image_icon;
pub mod ime;
pub mod json;
pub mod launch;
pub mod launchpad;
pub mod locale;
pub mod net;
pub mod occlusion;
pub mod overlay;
pub mod paths;
pub mod plugin;
pub mod preview;
pub mod preview_visual;
pub mod radio;
pub mod restart;
pub mod shortcut;
pub mod single_instance;
pub mod sysact;
pub mod sysinfo;
pub mod taskbar_apps;
#[cfg(test)]
mod test_env;
pub mod theme;
pub mod tray;
pub mod tray_ui;
pub mod update;
pub mod wechat;
pub mod win;

pub use appbar::AppBar;
pub use audio::{Audio, Battery};
pub use display::{monitors, system_dpi, work_area, Monitor};
pub use gpu::{AdapterInfo, AdapterKind};
pub use icon::IconBitmap;
pub use paths::Paths;
pub use single_instance::SingleInstance;
pub use sysinfo::{CpuSampler, NetSampler, SysInfo};
