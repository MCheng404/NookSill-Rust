//! Win32 messages to `egui::RawInput`.
//!
//! Without eframe/winit this translation is manual. Only what the dock and the
//! settings window use is covered: pointer, buttons, wheel and a few keys.

use std::time::Instant;

use egui::{Event, ImeEvent, Modifiers, PointerButton, Pos2, RawInput, Vec2};

#[derive(Debug)]
pub struct Input {
    events: Vec<Event>,
    pointer: Pos2,
    modifiers: Modifiers,
    start: Instant,
    hovering: bool,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            pointer: Pos2::ZERO,
            modifiers: Modifiers::default(),
            start: Instant::now(),
            hovering: false,
        }
    }
}

impl Input {
    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.hovering = true;
        self.pointer = Pos2::new(x, y);
        self.events.push(Event::PointerMoved(self.pointer));
    }

    /// Cursor left the window. egui only clears hover on `PointerGone`,
    /// otherwise buttons stay highlighted.
    pub fn pointer_gone(&mut self) {
        self.hovering = false;
        self.events.push(Event::PointerGone);
    }

    #[must_use]
    pub const fn hovering(&self) -> bool {
        self.hovering
    }

    pub fn pointer_button(&mut self, pressed: bool, button: PointerButton) {
        self.events.push(Event::PointerButton {
            pos: self.pointer,
            button,
            pressed,
            modifiers: self.modifiers,
        });
    }

    /// `delta_y` is in lines (Win32 `WHEEL_DELTA` 120 equals one line).
    pub fn wheel(&mut self, delta_y: f32) {
        self.events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, delta_y),
            // A mouse wheel has no touchpad-style phase or source.
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: self.modifiers,
        });
    }

    pub fn key(&mut self, key: egui::Key, pressed: bool) {
        self.events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: self.modifiers,
        });
    }

    /// Insert text (`WM_CHAR`, or an IME commit).
    ///
    /// `TextEdit` inserts only through `Event::Text`; `Event::Key` just moves the
    /// caret and deletes. Anything else gives a focused field that ignores
    /// typing.
    pub fn text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        self.events.push(Event::Text(s.to_owned()));
    }

    /// Copy the selection.
    ///
    /// `TextEdit` answers with `OutputCommand::CopyText`, which the frame hands
    /// to [`crate::clipboard`]; pushing the text here would need a second
    /// selection parser.
    pub fn copy(&mut self) {
        self.events.push(Event::Copy);
    }

    /// Cut the selection: `TextEdit` deletes it and emits `CopyText`.
    pub fn cut(&mut self) {
        self.events.push(Event::Cut);
    }

    /// Paste `text` at the caret.
    pub fn paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.events.push(Event::Paste(text.to_owned()));
    }

    /// Runs a clipboard shortcut; paste reads the system clipboard here
    /// because a `WM_KEYDOWN` carries no text.
    pub fn clipboard(&mut self, action: ClipboardAction) {
        match action {
            ClipboardAction::Copy => self.copy(),
            ClipboardAction::Cut => self.cut(),
            ClipboardAction::Paste => {
                if let Some(text) = crate::clipboard::get_text() {
                    self.paste(&text);
                }
            }
        }
    }

    /// IME composition text (pinyin or candidates).
    ///
    /// `TextEdit` inserts the preedit into its buffer, underlines it and marks the
    /// cursor `ImeComposition`; the next Preedit or Commit removes it, which also
    /// keeps it scrolling with the caret. An empty string ends the composition.
    pub fn ime_preedit(&mut self, text: &str) {
        self.events.push(Event::Ime(ImeEvent::Preedit {
            text: text.to_owned(),
            // `GCS_COMPATTR` / `GCS_CURSORPOS` could give a selection, but
            // highlighting the whole string is enough.
            active_range_chars: None,
        }));
    }

    /// Text committed by the IME.
    ///
    /// Must be `ImeEvent::Commit`, not `Event::Text`: Commit drops the previous
    /// preedit first, otherwise the pinyin stays in the buffer.
    pub fn ime_commit(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.events
            .push(Event::Ime(ImeEvent::Commit(text.to_owned())));
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// Build this frame's `RawInput`; the event queue is drained.
    pub fn take(&mut self, size_px: (u32, u32), pixels_per_point: f32) -> RawInput {
        let logical = Vec2::new(
            size_px.0 as f32 / pixels_per_point,
            size_px.1 as f32 / pixels_per_point,
        );
        let mut raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, logical)),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        // egui 0.37 reads the native scale from
        // `ViewportInfo::native_pixels_per_point`. Leaving it unset makes egui
        // assume 1.0, so the UI covers only 1/ppp of the surface and text
        // turns blurry.
        raw.viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(pixels_per_point),
                ..Default::default()
            },
        );
        raw
    }
}

/// Clipboard shortcut a key combination asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAction {
    Copy,
    Cut,
    Paste,
}

/// Win32 virtual-key codes for the clipboard shortcuts.
const VK_C: u32 = 0x43;
const VK_V: u32 = 0x56;
const VK_X: u32 = 0x58;
const VK_INSERT: u32 = 0x2D;
const VK_DELETE: u32 = 0x2E;

/// Clipboard action for a virtual key, following the Win32 conventions:
/// Ctrl+C / Ctrl+X / Ctrl+V plus Ctrl+Insert, Shift+Insert and Shift+Delete.
///
/// Alt is ignored: Ctrl+Alt+C is a shortcut of the host application, not a way
/// to copy less.
#[must_use]
pub fn clipboard_action(vk: u32, modifiers: Modifiers) -> Option<ClipboardAction> {
    match (vk, modifiers.ctrl, modifiers.shift) {
        (VK_C | VK_INSERT, true, _) => Some(ClipboardAction::Copy),
        (VK_X, true, _) | (VK_DELETE, _, true) => Some(ClipboardAction::Cut),
        (VK_V, true, _) | (VK_INSERT, _, true) => Some(ClipboardAction::Paste),
        _ => None,
    }
}

/// `A`..`Z` in VK order, so `0x41..=0x5A` maps by index instead of 26 arms.
const LETTERS: [egui::Key; 26] = [
    egui::Key::A,
    egui::Key::B,
    egui::Key::C,
    egui::Key::D,
    egui::Key::E,
    egui::Key::F,
    egui::Key::G,
    egui::Key::H,
    egui::Key::I,
    egui::Key::J,
    egui::Key::K,
    egui::Key::L,
    egui::Key::M,
    egui::Key::N,
    egui::Key::O,
    egui::Key::P,
    egui::Key::Q,
    egui::Key::R,
    egui::Key::S,
    egui::Key::T,
    egui::Key::U,
    egui::Key::V,
    egui::Key::W,
    egui::Key::X,
    egui::Key::Y,
    egui::Key::Z,
];

/// VK code to egui key. Only the keys the settings window needs are mapped.
///
/// Letters are mapped because every shortcut egui implements (Ctrl+A / Z / Y,
/// and the Ctrl+K search) arrives as `Event::Key`; `WM_CHAR` cannot express
/// them. A bare letter key is ignored by `TextEdit`, so typing sees no change.
#[must_use]
pub fn map_vk(vk: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match vk {
        0x1B => Key::Escape,
        0x0D => Key::Enter,
        0x09 => Key::Tab,
        0x20 => Key::Space,
        0x25 => Key::ArrowLeft,
        0x26 => Key::ArrowUp,
        0x27 => Key::ArrowRight,
        0x28 => Key::ArrowDown,
        0x08 => Key::Backspace,
        0x2E => Key::Delete,
        0x24 => Key::Home,
        0x23 => Key::End,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        VK_INSERT => Key::Insert,
        0x41..=0x5A => *LETTERS.get((vk - 0x41) as usize)?,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Preedit and commit must stay distinct events: `TextEdit` draws the
    /// underline from Preedit and clears it on Commit.
    #[test]
    fn ime_preedit_and_commit_are_distinct_events() {
        let mut input = Input::default();
        input.ime_preedit("nihao");
        input.ime_commit("你好");
        let raw = input.take((100, 100), 1.0);
        assert_eq!(raw.events.len(), 2);
        assert!(matches!(
            &raw.events[0],
            Event::Ime(ImeEvent::Preedit { text, .. }) if text == "nihao"
        ));
        assert!(matches!(
            &raw.events[1],
            Event::Ime(ImeEvent::Commit(text)) if text == "你好"
        ));
    }

    /// Cancelling sends an empty Preedit to clear the text, but an empty commit
    /// emits nothing.
    #[test]
    fn empty_preedit_is_sent_but_empty_commit_is_not() {
        let mut input = Input::default();
        input.ime_preedit("");
        input.ime_commit("");
        let raw = input.take((100, 100), 1.0);
        assert_eq!(raw.events.len(), 1);
        assert!(matches!(
            &raw.events[0],
            Event::Ime(ImeEvent::Preedit { text, .. }) if text.is_empty()
        ));
    }

    /// The queue drains on take, otherwise the same pinyin repeats every frame.
    #[test]
    fn take_drains_events() {
        let mut input = Input::default();
        input.text("a");
        assert_eq!(input.take((10, 10), 1.0).events.len(), 1);
        assert!(input.take((10, 10), 1.0).events.is_empty());
    }

    /// Every letter must reach egui as `Event::Key`, else Ctrl+A / Ctrl+Z /
    /// Ctrl+Y and the Ctrl+K search can never fire.
    #[test]
    fn letters_map_in_vk_order() {
        for (i, expected) in LETTERS.iter().enumerate() {
            assert_eq!(map_vk(0x41 + i as u32), Some(*expected));
        }
        assert_eq!(map_vk(0x41), Some(egui::Key::A));
        assert_eq!(map_vk(0x4B), Some(egui::Key::K));
        assert_eq!(map_vk(0x5A), Some(egui::Key::Z));
    }

    /// Keys outside the table stay unmapped so `WM_KEYDOWN` adds no noise.
    #[test]
    fn unmapped_keys_return_none() {
        assert_eq!(map_vk(0x30), None, "digit 0 is not a shortcut here");
        assert_eq!(map_vk(0x40), None, "just below the letter block");
        assert_eq!(map_vk(0x5B), None, "just above the letter block");
        assert_eq!(map_vk(0x70), None, "F1");
    }

    #[test]
    fn paging_and_insert_are_mapped() {
        assert_eq!(map_vk(0x21), Some(egui::Key::PageUp));
        assert_eq!(map_vk(0x22), Some(egui::Key::PageDown));
        assert_eq!(map_vk(0x2D), Some(egui::Key::Insert));
        // Insert and Delete are adjacent VK codes and must not swap.
        assert_eq!(map_vk(0x2E), Some(egui::Key::Delete));
    }

    /// Both the modern Ctrl+letter and the traditional Insert family.
    #[test]
    fn clipboard_shortcuts_follow_win32_conventions() {
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let both = Modifiers {
            ctrl: true,
            shift: true,
            command: true,
            ..Default::default()
        };
        let plain = Modifiers::default();

        assert_eq!(clipboard_action(0x43, ctrl), Some(ClipboardAction::Copy));
        assert_eq!(clipboard_action(0x58, ctrl), Some(ClipboardAction::Cut));
        assert_eq!(clipboard_action(0x56, ctrl), Some(ClipboardAction::Paste));
        assert_eq!(clipboard_action(0x2D, ctrl), Some(ClipboardAction::Copy));
        assert_eq!(clipboard_action(0x2D, shift), Some(ClipboardAction::Paste));
        assert_eq!(clipboard_action(0x2E, shift), Some(ClipboardAction::Cut));
        // Unmodified typing must not trigger anything, and Shift+letters are
        // needed to type capitals.
        assert_eq!(clipboard_action(0x43, plain), None);
        assert_eq!(clipboard_action(0x43, shift), None);
        // Ctrl wins over Shift for Insert, matching Explorer.
        assert_eq!(clipboard_action(0x2D, both), Some(ClipboardAction::Copy));
    }

    /// Cut and copy must be separate events: `TextEdit` deletes only on Cut.
    #[test]
    fn clipboard_events_reach_egui() {
        let mut input = Input::default();
        input.copy();
        input.cut();
        input.paste("a\r\nb");
        input.paste("");
        let raw = input.take((10, 10), 1.0);
        assert_eq!(raw.events.len(), 3, "empty paste adds nothing");
        assert!(matches!(raw.events[0], Event::Copy));
        assert!(matches!(raw.events[1], Event::Cut));
        assert!(matches!(&raw.events[2], Event::Paste(s) if s == "a\r\nb"));
    }

    /// End to end through a real `TextEdit`: Ctrl+A only selects when the
    /// letter key is mapped, and the selection leaves as `CopyText`, the
    /// command [`crate::frame`] writes to the clipboard.
    #[test]
    fn ctrl_a_then_copy_yields_a_copy_text_command() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("clipboard-test");
        let mut text = "ab".to_owned();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 120.0));
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };

        // Frame 1: create and focus the field, so frame 2 has a target.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                ui.ctx().memory_mut(|m| m.request_focus(id));
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            },
        );
        out.textures_delta.clear();

        // Frame 2: Ctrl+A. Without the letter mapping nothing is selected and
        // the copy below has nothing to send.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![key(egui::Key::A, ctrl)],
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            },
        );
        out.textures_delta.clear();

        // Frame 3: copy the selection.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![Event::Copy],
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            },
        );
        out.textures_delta.clear();
        let copied: Vec<&str> = out
            .platform_output
            .commands
            .iter()
            .filter_map(|c| match c {
                egui::OutputCommand::CopyText(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(copied, ["ab"], "Ctrl+A 必须选中全部，Copy 才拿得到内容");
    }

    /// Runs egui for real to prove `Preedit -> Commit` clears the preedit text.
    ///
    /// `filtered_events` may drop IME events and `owns_ime_events` requires focus,
    /// so both must hold. ASCII only: egui 0.37 panics on missing CJK glyphs.
    #[test]
    fn preedit_then_commit_leaves_only_the_final_text() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("ime-test");
        let mut text = "ab".to_owned();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 120.0));

        // Frame 1: create the widget and focus it (`owns_ime_events` is
        // has_focus). There is no texture backend here, so discard the delta or
        // dropping `FullOutput` panics.
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                ui.ctx().memory_mut(|m| m.request_focus(id));
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            },
        );
        out1.textures_delta.clear();

        // Frame 2: one Win32 message carrying both the commit and a new
        // composition.
        let events = vec![
            Event::Ime(ImeEvent::Preedit {
                text: "pinyin".to_owned(),
                active_range_chars: None,
            }),
            Event::Ime(ImeEvent::Commit("hi".to_owned())),
        ];
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(id));
            },
        );
        out2.textures_delta.clear();
        assert_eq!(text, "abhi", "预编辑的拼音必须被 Commit 清掉");
    }
}
