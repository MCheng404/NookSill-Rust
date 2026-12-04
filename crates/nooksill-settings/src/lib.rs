//! Settings UI layer: egui widgets and kittest-drivable state, no windowing.

#![deny(missing_debug_implementations)]

pub mod fonts;
pub mod glow;
pub mod pages;
pub mod text_field;

pub use pages::extensions::{ExtensionRow, PluginRow};
pub use pages::{
    disable_label_selection, settings_ui, Command, ItemDrag, ItemDragFx, ItemEdit, ItemView,
    LibIcon, Modal, ModalAction, NavGroup, NavItem, NavPill, NavWipe, Outcome, Page, SettingsState,
    UpdateView,
};

/// Left navigation width in logical pixels, fixed regardless of label text.
///
/// The window layer reads the same constant for the brand area, so both stay
/// aligned when the width changes.
pub const NAV_W: f32 = 193.0;

/// Inset of the shell content from the window edge, in logical pixels.
pub const SHELL_PAD: f32 = 18.0;

/// Height of the draggable top bar, in logical pixels.
pub const BAR_H: f32 = 56.0;

/// Width of the centered search field, in logical pixels.
pub const SEARCH_W: f32 = 260.0;

/// Side of the square close button, in logical pixels.
pub const CLOSE_BTN: f32 = 28.0;
