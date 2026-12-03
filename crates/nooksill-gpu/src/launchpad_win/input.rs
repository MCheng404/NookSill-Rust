//! Window messages: keys, pointer, IME and drag/drop.

use super::win::client_pos;
use super::*;

mod caret;
pub(super) use caret::{
    backspace_at, boundary_at, caret_edge, delete_at, insert_at, insert_str_at, move_cur,
    RENAME_MAX,
};

/// Moves the keyboard highlight inside an open menu, wrapping at both ends.
#[must_use]
pub(super) fn menu_move(cur: Option<usize>, delta: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let n = len as i32;
    Some(match cur {
        None if delta < 0 => (n - 1) as usize,
        None => 0,
        Some(i) => ((i as i32 + delta).rem_euclid(n)) as usize,
    })
}

impl LaunchpadWindow {
    /// Opens the rename field on `target` with the caret after `name`.
    pub(super) fn begin_rename(&mut self, target: RenameTarget, name: &str) {
        self.rename_buf.clear();
        self.rename_buf.push_str(name);
        self.rename_cur = self.rename_buf.len();
        self.renaming = Some(target);
    }

    /// Closes the rename field and drops the buffer.
    pub(super) fn end_rename(&mut self) {
        self.renaming = None;
        self.rename_buf.clear();
        self.rename_cur = 0;
    }

    /// Keys that edit the rename field; `false` = not one of them, so the
    /// caller can fall through to Esc and the window handling.
    ///
    /// Backspace is deliberately absent: it arrives as `WM_CHAR 0x08` and
    /// handling it in both places would delete two characters per press.
    pub(super) fn rename_key(&mut self, vk: u16) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            VK_DELETE, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
        };
        if vk == VK_RETURN.0 {
            self.commit_rename();
            return true;
        }
        if vk == VK_HOME.0 || vk == VK_END.0 {
            self.rename_cur = caret_edge(&self.rename_buf, vk == VK_END.0);
            return true;
        }
        let at = self.rename_cur;
        let buf = &mut self.rename_buf;
        let next = if vk == VK_DELETE.0 {
            delete_at(buf, at)
        } else if vk == VK_LEFT.0 {
            move_cur(buf, at, false)
        } else if vk == VK_RIGHT.0 {
            move_cur(buf, at, true)
        } else {
            return false;
        };
        self.rename_cur = next;
        true
    }
}

impl LaunchpadWindow {
    pub(super) fn on_message(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        // The IME messages come first: they are a separate channel from the
        // keyboard messages and would fall into the `match` below.
        if matches!(
            msg,
            windows::Win32::UI::WindowsAndMessaging::WM_IME_STARTCOMPOSITION
                | windows::Win32::UI::WindowsAndMessaging::WM_IME_COMPOSITION
                | windows::Win32::UI::WindowsAndMessaging::WM_IME_ENDCOMPOSITION
                | windows::Win32::UI::WindowsAndMessaging::WM_IME_SETCONTEXT
        ) {
            let mut committed = String::new();
            let handled = self
                .ime
                .handle(self.hwnd, msg, wparam, lparam, &mut committed);
            if !committed.is_empty() {
                // The rename field takes Chinese text too, inserted at the
                // caret like any other character.
                if self.renaming.is_some() {
                    self.rename_cur = insert_str_at(
                        &mut self.rename_buf,
                        self.rename_cur,
                        &committed,
                        RENAME_MAX,
                    );
                } else {
                    for c in committed.chars() {
                        if self.query.chars().count() < 32 {
                            self.query.push(c);
                        }
                    }
                    self.page = 0;
                    self.open_folder = None;
                }
            }
            if msg == windows::Win32::UI::WindowsAndMessaging::WM_IME_STARTCOMPOSITION {
                // Park the candidate window below the search box instead of
                // letting it float in the screen corner.
                self.ime
                    .set_caret(self.hwnd, self.size.0 * 0.5, 40.0 + SEARCH_H, self.ppp);
            }
            self.next_repaint = Instant::now();
            if handled {
                return Some(LRESULT(0));
            }
            return Some(LRESULT(Ime::default_proc(self.hwnd, msg, wparam, lparam)));
        }
        match msg {
            // Cursor: not answering this message falls back to the system
            // default. Hand over icons, buttons and menu items, arrow
            // elsewhere.
            WM_SETCURSOR => {
                let mut on_hit = false;
                if let Some((px, py)) = crate::cursor::client_pos(self.hwnd) {
                    on_hit = self.hit_at(px / self.ppp, py / self.ppp).is_some();
                }
                crate::cursor::set_hand_if(on_hit);
                Some(LRESULT(1))
            }
            WM_APP_WAKE => {
                // The icon thread has results: ask for a repaint.
                self.next_repaint = Instant::now();
                None
            }
            WM_MOUSEMOVE => {
                let (x, y) = client_pos(lparam, self.ppp);
                self.cur = (x, y);
                if self.press.is_some() {
                    let dx = x - self.down.0;
                    let dy = y - self.down.1;
                    if !self.dragging && (dx.abs() > 8.0 || dy.abs() > 8.0) {
                        // Only apps can be dragged.
                        if let Some(Hit::Cell(k)) = self.press {
                            self.dragging = true;
                            self.drag_src = Some(k);
                            self.drag_page = self.page;
                        }
                    }
                }
                let h = self.hit_at(x, y);
                if self.hover != h || self.dragging {
                    self.hover = h;
                    self.next_repaint = Instant::now();
                }
                None
            }
            WM_LBUTTONDOWN => {
                let (x, y) = client_pos(lparam, self.ppp);
                self.down = (x, y);
                self.cur = (x, y);
                self.press = self.hit_at(x, y);
                self.dragging = false;
                self.drag_src = None;
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = client_pos(lparam, self.ppp);
                let released = self.hit_at(x, y);
                if lp_trace() {
                    eprintln!(
                        "[lp] LBUTTONUP ({x:.0},{y:.0}) press={:?} released={:?} menu={:?}",
                        self.press, released, self.menu
                    );
                }
                // With the menu open this click only picks a menu item or
                // closes the menu by clicking outside.
                if self.menu.is_some() {
                    // Only a click outside closes it; clicking an item is left
                    // to `run_menu_item`, which may open a submenu.
                    if let Some(Hit::MenuItem(i)) = released {
                        self.menu_sel = Some(i);
                        self.run_menu_item(i);
                    } else {
                        self.menu = None;
                        self.menu_sel = None;
                    }
                    self.press = None;
                    self.next_repaint = Instant::now();
                    return Some(LRESULT(0));
                }
                // Clicking elsewhere while renaming commits it.
                if self.renaming.is_some() {
                    self.commit_rename();
                    self.press = None;
                    self.next_repaint = Instant::now();
                    return Some(LRESULT(0));
                }
                if self.dragging {
                    self.dragging = false;
                    self.drop(x, y);
                    self.drag_src = None;
                    self.next_repaint = Instant::now();
                    return Some(LRESULT(0));
                }
                match (self.press, released) {
                    // Clicked "move out" in the folder panel.
                    (Some(Hit::FolderOut(a)), Some(Hit::FolderOut(b))) if a == b => {
                        if let Some(fi) = self.open_folder {
                            if self.lp.take_from_folder(fi, a, TakeOut::ToTop) {
                                self.dirty_save = true;
                                if self.lp.folders()[fi].apps.len() <= 1 {
                                    self.open_folder = None;
                                }
                            }
                        }
                        self.next_repaint = Instant::now();
                    }
                    (Some(Hit::FolderCell(a)), Some(Hit::FolderCell(b))) if a == b => {
                        if let Some(fi) = self.open_folder {
                            if let Some(&ai) = self.lp.folders()[fi].apps.get(a) {
                                let path = self.lp.apps()[ai].path.clone();
                                nooksill_platform::sysact::open_uri(&path);
                                self.close();
                            }
                        }
                    }
                    (Some(Hit::Cell(a)), Some(Hit::Cell(b))) if a == b => {
                        self.activate(a);
                    }
                    (Some(Hit::Tab(a)), Some(Hit::Tab(b))) if a == b => {
                        let n = self.lp.tags().len();
                        if b <= n {
                            // Switching category resets the page and the
                            // selection, because the cell count changed.
                            self.cat = b;
                            self.page = 0;
                            self.sel = None;
                        } else if self.lp.add_tag("").is_some() {
                            // The new group starts empty and immediately in
                            // rename state: a nameless tab would otherwise
                            // only be fixable through a right click.
                            self.dirty_save = true;
                            let n = self.lp.tags().len();
                            if n > 0 {
                                self.begin_rename(RenameTarget::Tag(n - 1), "");
                                // The rename field replaces the search box, so
                                // a leftover query would keep filtering.
                                self.query.clear();
                                self.page = 0;
                                self.sel = None;
                            }
                        }
                        self.next_repaint = Instant::now();
                    }
                    (Some(Hit::SortAz), Some(Hit::SortAz)) => {
                        self.lp.sort_az();
                        self.dirty_save = true;
                        self.next_repaint = Instant::now();
                    }
                    _ => {
                        // Clicking empty space closes the launchpad, the
                        // usual behaviour of an overlay.
                        if released.is_none() && self.open_folder.is_none() {
                            self.close();
                        } else if released.is_none() {
                            self.open_folder = None;
                            self.next_repaint = Instant::now();
                        }
                    }
                }
                self.press = None;
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let (x, y) = client_pos(lparam, self.ppp);
                // Right click in the grid opens the menu of that cell.
                if lp_trace() {
                    eprintln!(
                        "[lp] RBUTTONUP ({x},{y}) hit={:?} hits={}",
                        self.hit_at(x, y),
                        self.hits.len()
                    );
                }
                if self.open_folder.is_none() {
                    // Right click on a tab opens that group's menu (rename /
                    // delete). The first tab is "all" and the last one is the
                    // plus; neither has a menu.
                    if let Some(Hit::Tab(t)) = self.hit_at(x, y) {
                        if t >= 1 && t <= self.lp.tags().len() {
                            self.menu = Some(MenuState::Tag(t - 1));
                            self.menu_sel = Some(0);
                            self.menu_at = (x.min(self.size.0 - 200.0).max(8.0), y);
                            self.next_repaint = Instant::now();
                            return Some(LRESULT(0));
                        }
                    }
                    if let Some(Hit::Cell(k)) = self.hit_at(x, y) {
                        let idx = self.page * self.per() + k;
                        // In the filtered view a cell is an app; otherwise it
                        // is a top level entry.
                        if self.filtered() {
                            if let Some(&ai) = self.shown().get(idx) {
                                self.menu = Some(MenuState::App(ai));
                                self.menu_sel = Some(0);
                                self.menu_at = (x.min(self.size.0 - 170.0), y);
                                self.next_repaint = Instant::now();
                                return Some(LRESULT(0));
                            }
                        } else if idx < self.lp.len() {
                            self.menu = Some(MenuState::Cell(idx));
                            self.menu_sel = Some(0);
                            self.menu_at = (x.min(self.size.0 - 170.0), y);
                            self.next_repaint = Instant::now();
                            return Some(LRESULT(0));
                        }
                    }
                }
                // Right click in the folder panel opens the menu of that
                // item; taking it out is one explicit step, not the click.
                if let (Some(fi), Some(Hit::FolderCell(k))) = (self.open_folder, self.hit_at(x, y))
                {
                    self.menu = Some(MenuState::FolderItem(fi, k));
                    self.menu_sel = Some(0);
                    self.menu_at = (x.min(self.size.0 - 200.0).max(8.0), y);
                    self.next_repaint = Instant::now();
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xffff) as u16 as i16;
                // Ctrl+wheel changes density; plain wheel keeps paging.
                const MK_CONTROL: usize = 0x0008;
                if (wparam.0 & MK_CONTROL) != 0 {
                    let (cols, rows) = self.grid_after_density_step(delta > 0);
                    self.set_grid(cols, rows);
                    self.cmds.push(LaunchpadCmd::SetGrid { cols, rows });
                } else if delta > 0 {
                    self.turn_page(-1);
                } else if delta < 0 {
                    self.turn_page(1);
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
                // Arrow keys and Enter belong to the grid only when no
                // overlay is open; the menu, the rename field and the folder
                // panel keep their own key semantics.
                //
                // A chain of `if` instead of `match`: unmatched keys (Esc
                // among them) have to fall through to the branch below, and
                // `_ => return None` in a `match` would swallow Esc.
                if self.menu.is_some() {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        VK_DOWN, VK_END, VK_HOME, VK_RETURN, VK_UP,
                    };
                    let vk = wparam.0 as u16;
                    let n = self.menu_items().len();
                    let next = if vk == VK_UP.0 {
                        Some(menu_move(self.menu_sel, -1, n))
                    } else if vk == VK_DOWN.0 {
                        Some(menu_move(self.menu_sel, 1, n))
                    } else if vk == VK_HOME.0 {
                        Some((n > 0).then_some(0))
                    } else if vk == VK_END.0 {
                        Some(n.checked_sub(1))
                    } else {
                        None
                    };
                    if let Some(sel) = next {
                        self.menu_sel = sel;
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    }
                    if vk == VK_RETURN.0 {
                        if let Some(i) = self.menu_sel {
                            self.run_menu_item(i);
                        }
                        return Some(LRESULT(0));
                    }
                }
                if self.menu.is_none() && self.renaming.is_none() && self.open_folder.is_none() {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
                        VK_UP,
                    };
                    let vk = wparam.0 as u16;
                    if vk == VK_LEFT.0 {
                        self.move_sel(-1, 0);
                        return Some(LRESULT(0));
                    } else if vk == VK_RIGHT.0 {
                        self.move_sel(1, 0);
                        return Some(LRESULT(0));
                    } else if vk == VK_UP.0 {
                        self.move_sel(0, -1);
                        return Some(LRESULT(0));
                    } else if vk == VK_DOWN.0 {
                        self.move_sel(0, 1);
                        return Some(LRESULT(0));
                    } else if vk == VK_HOME.0 {
                        self.sel = Some(0);
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    } else if vk == VK_END.0 {
                        self.sel = Some(self.page_len().saturating_sub(1));
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    } else if vk == VK_PRIOR.0 {
                        self.turn_page(-1);
                        return Some(LRESULT(0));
                    } else if vk == VK_NEXT.0 {
                        self.turn_page(1);
                        return Some(LRESULT(0));
                    } else if vk == VK_RETURN.0 {
                        self.enter_sel();
                        return Some(LRESULT(0));
                    }
                }
                // The rename field is an overlay too: Delete, the arrows,
                // Home/End and Enter edit the caret there and never reach the
                // grid above.
                if self.renaming.is_some() && self.rename_key(wparam.0 as u16) {
                    self.next_repaint = Instant::now();
                    return Some(LRESULT(0));
                }
                if wparam.0 == VK_ESCAPE.0 as usize {
                    // Back out one layer at a time: menu, rename, folder,
                    // search query, window.
                    if self.menu.is_some() {
                        self.menu = None;
                        self.menu_sel = None;
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    }
                    if self.renaming.is_some() {
                        self.end_rename();
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    }
                    if self.open_folder.is_some() {
                        self.open_folder = None;
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    }
                    // Esc on a typo clears the search instead of throwing the
                    // whole overlay away.
                    if !self.query.is_empty() {
                        self.query.clear();
                        self.page = 0;
                        self.sel = None;
                        self.next_repaint = Instant::now();
                        return Some(LRESULT(0));
                    }
                    self.close();
                }
                None
            }
            WM_CHAR => {
                let ch = wparam.0 as u32;
                // While renaming the keyboard only edits the name, never the
                // search box.
                if self.renaming.is_some() {
                    match char::from_u32(ch) {
                        Some('\r') | Some('\n') => self.commit_rename(),
                        Some('\u{1b}') => self.end_rename(),
                        Some('\u{8}') => {
                            self.rename_cur = backspace_at(&mut self.rename_buf, self.rename_cur);
                        }
                        Some(c) if !c.is_control() => {
                            self.rename_cur =
                                insert_at(&mut self.rename_buf, self.rename_cur, c, RENAME_MAX);
                        }
                        _ => {}
                    }
                    self.next_repaint = Instant::now();
                    return Some(LRESULT(0));
                }
                match char::from_u32(ch) {
                    Some('\u{8}') => {
                        self.query.pop();
                    }
                    Some('\u{1b}') => {}
                    Some(c) if !c.is_control() && self.query.chars().count() < 32 => {
                        self.query.push(c);
                    }
                    _ => {}
                }
                self.page = 0;
                self.open_folder = None;
                // The filtered result changed, so the old selection no longer
                // points at the same app.
                self.sel = None;
                self.next_repaint = Instant::now();
                None
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
                let n = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
                let mut files = Vec::new();
                for i in 0..n {
                    let len = unsafe { DragQueryFileW(hdrop, i, None) };
                    let mut buf = vec![0_u16; len as usize + 1];
                    let got = unsafe { DragQueryFileW(hdrop, i, Some(buf.as_mut_slice())) };
                    if got > 0 {
                        buf.truncate(got as usize);
                        files.push(String::from_utf16_lossy(&buf));
                    }
                }
                unsafe {
                    DragFinish(hdrop);
                }
                self.add_paths(files);
                Some(LRESULT(0))
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                unsafe {
                    let _ = BeginPaint(self.hwnd, &mut ps);
                    let _ = EndPaint(self.hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        backspace_at, boundary_at, caret_edge, delete_at, insert_at, insert_str_at, menu_move,
        move_cur,
    };

    const MAX: usize = 40;

    #[test]
    fn insert_in_the_middle_and_at_the_end() {
        let mut b = String::from("ac");
        assert_eq!(insert_at(&mut b, 1, 'b', MAX), 2);
        assert_eq!(b, "abc");
        let end = b.len();
        assert_eq!(insert_at(&mut b, end, 'd', MAX), 4);
        assert_eq!(b, "abcd");
    }

    #[test]
    fn insert_respects_utf8_boundaries() {
        let mut b = String::from("中文");
        // A CJK char takes three bytes, so the caret after it is at byte 3.
        assert_eq!(insert_at(&mut b, 3, 'x', MAX), 4);
        assert_eq!(b, "中x文");
        // A caret inside a character is pulled back to its start.
        let mut b = String::from("中");
        assert_eq!(insert_at(&mut b, 1, 'x', MAX), 1);
        assert_eq!(b, "x中");
    }

    #[test]
    fn insert_stops_at_forty_characters() {
        let mut b = "汉".repeat(MAX);
        let before = b.clone();
        assert_eq!(insert_at(&mut b, 0, 'x', MAX), 0);
        assert_eq!(b, before, "the limit counts characters, not bytes");
        let mut short = "汉".repeat(MAX - 1);
        assert_eq!(insert_at(&mut short, 0, 'x', MAX), 1);
        assert_eq!(short.chars().count(), MAX);
    }

    #[test]
    fn ime_commit_is_inserted_as_one_unit() {
        let mut b = String::from("ab");
        assert_eq!(insert_str_at(&mut b, 1, "汉字", MAX), 7);
        assert_eq!(b, "a汉字b");
        // A commit that would overflow is dropped entirely.
        let full = "汉".repeat(MAX);
        let mut b = full.clone();
        assert_eq!(insert_str_at(&mut b, 0, "字", MAX), 0);
        assert_eq!(b, full);
    }

    #[test]
    fn backspace_at_zero_does_nothing() {
        let mut b = String::from("ab");
        assert_eq!(backspace_at(&mut b, 0), 0);
        assert_eq!(b, "ab");
    }

    #[test]
    fn backspace_removes_one_character_not_one_byte() {
        let mut b = String::from("中文");
        assert_eq!(backspace_at(&mut b, 6), 3);
        assert_eq!(b, "中");
        assert_eq!(backspace_at(&mut b, 3), 0);
        assert_eq!(b, "");
    }

    #[test]
    fn delete_at_the_end_does_nothing() {
        let mut b = String::from("ab");
        assert_eq!(delete_at(&mut b, 2), 2);
        assert_eq!(b, "ab");
    }

    #[test]
    fn delete_removes_one_character_and_keeps_the_caret() {
        let mut b = String::from("中文");
        assert_eq!(delete_at(&mut b, 0), 0);
        assert_eq!(b, "文");
        assert_eq!(delete_at(&mut b, 0), 0);
        assert_eq!(b, "");
    }

    #[test]
    fn menu_keys_wrap_and_clamp_to_the_item_count() {
        assert_eq!(menu_move(None, 1, 3), Some(0));
        assert_eq!(menu_move(None, -1, 3), Some(2));
        assert_eq!(menu_move(Some(0), -1, 3), Some(2));
        assert_eq!(menu_move(Some(2), 1, 3), Some(0));
        assert_eq!(menu_move(Some(1), 1, 1), Some(0));
        assert_eq!(menu_move(None, 1, 0), None);
    }

    #[test]
    fn move_cur_steps_over_whole_characters() {
        let b = String::from("中文");
        assert_eq!(move_cur(&b, 0, true), 3);
        assert_eq!(move_cur(&b, 3, true), 6);
        assert_eq!(move_cur(&b, 6, true), 6, "stops at the end");
        assert_eq!(move_cur(&b, 6, false), 3);
        assert_eq!(move_cur(&b, 3, false), 0);
        assert_eq!(move_cur(&b, 0, false), 0, "stops at the start");
        assert_eq!(
            move_cur(&b, 4, false),
            0,
            "mid character snaps, then steps left"
        );
    }

    #[test]
    fn home_and_end_map_to_zero_and_length() {
        let b = String::from("中文");
        assert_eq!(caret_edge(&b, false), 0);
        assert_eq!(caret_edge(&b, true), 6);
        assert_eq!(boundary_at(&b, 99), 6, "clamped to the length");
    }
}
