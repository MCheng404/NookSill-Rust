//! Notes and group panels: open, tick and edit.

use super::*;

impl App {
    /// Open the notes panel. `index` is the dock item; `None` (tray or context
    /// menu) anchors at the cursor instead.
    pub(super) fn open_notes(&mut self, index: Option<usize>) {
        let anchor = index
            .and_then(|i| self.dock.slot_screen_rect(i, self.pos.0, self.pos.1))
            .unwrap_or_else(|| {
                let mut pt = POINT::default();
                let _ = unsafe { GetCursorPos(&raw mut pt) };
                (pt.x, pt.y, pt.x, pt.y)
            });
        let dark = self
            .dock
            .cfg
            .widget_is_dark(nooksill_platform::theme::is_dark());
        if self.note_slot.is_none() {
            let gpu = match self.gpu() {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("速记面板创建失败：{e}");
                    return;
                }
            };
            match NoteWindow::new(&gpu, self.ppp, dark) {
                Ok(w) => self.note_slot = Some(w),
                Err(e) => {
                    eprintln!("速记面板创建失败：{e}");
                    return;
                }
            }
        }
        if let Some(w) = self.note_slot.as_mut() {
            w.show(&self.notes, anchor, self.dock.cfg.edge);
        }
    }

    /// Notes panel: render a frame and handle its action.
    pub(super) fn step_notes(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        if self.note_slot.is_none() {
            return Ok(false);
        }
        let gpu = self.gpu()?;
        let w = self.note_slot.as_mut().expect("checked above");
        let mut need_frame = false;
        if w.due() {
            w.render(&gpu)?;
            need_frame = true;
        }
        match w.take_action() {
            None | Some(NoteAction::Page(_)) => {}
            Some(NoteAction::New) => self.edit_note(None),
            Some(NoteAction::Edit(k)) => self.edit_note(Some(k)),
            Some(NoteAction::Remove(k)) => self.remove_note(k),
        }
        Ok(need_frame)
    }

    /// Create or edit a note. Text entry uses `edit_win` for multiline + IME.
    pub(super) fn edit_note(&mut self, index: Option<usize>) {
        let (title, body) = match index {
            Some(k) => match self.notes.notes.get(k) {
                Some(n) => (n.title.clone(), n.body.clone()),
                None => return,
            },
            None => (String::new(), String::new()),
        };
        let fields = vec![
            EditField {
                label: nooksill_core::i18n::t("Title").into(),
                value: title,
                hint: nooksill_core::i18n::t("Leave empty to use the first line of the body")
                    .into(),
                multiline: false,
            },
            EditField {
                label: nooksill_core::i18n::t("Body").into(),
                value: body,
                hint: nooksill_core::i18n::t("Write anything; Enter starts a new line").into(),
                multiline: true,
            },
        ];
        let Some(out) = self.edit_dialog(
            nooksill_core::i18n::t("Notes"),
            fields,
            nooksill_core::i18n::t("Save"),
        ) else {
            return;
        };
        if !out.accepted {
            return;
        }
        let title = out.value(0);
        let body = out.value(1);
        if title.trim().is_empty() && body.trim().is_empty() {
            self.status(nooksill_core::i18n::t("An empty note was not saved"));
            return;
        }
        let ok = match index {
            Some(k) => self.notes.update(k, title, body),
            None => self.notes.add(title, body).is_some(),
        };
        if !ok {
            self.status(nooksill_core::i18n::t(
                "Note limit reached or index out of range",
            ));
            return;
        }
        self.touch_notes();
        if let Some(w) = self.note_slot.as_mut() {
            w.set_notes(&self.notes);
        }
        self.status(nooksill_core::i18n::t("Note saved"));
    }

    /// Remove a note, confirming through the edit dialog (0 fields = plain
    /// confirmation) to prevent accidental loss.
    pub(super) fn remove_note(&mut self, index: usize) {
        let Some(n) = self.notes.notes.get(index) else {
            return;
        };
        let label = n.display_title();
        let out = self.edit_dialog(
            &nooksill_core::i18n::fmt("Delete {0}?", &[label.to_string().as_str()]),
            Vec::new(),
            nooksill_core::i18n::t("Delete"),
        );
        if !out.is_some_and(|o| o.accepted) {
            return;
        }
        if !self.notes.remove(index) {
            return;
        }
        self.touch_notes();
        if let Some(w) = self.note_slot.as_mut() {
            w.set_notes(&self.notes);
        }
        self.status(nooksill_core::i18n::fmt(
            "Deleted {0}",
            &[label.to_string().as_str()],
        ));
    }

    /// Mark `[Notes]` dirty; shares the debounce window with config and items.
    pub(super) fn touch_notes(&mut self) {
        self.dirty_notes = Some(Box::new(self.notes.clone()));
        self.dirty_at.get_or_insert_with(Instant::now);
    }

    /// Hover-open: resting on a folder for ~0.2 s opens its popup.
    ///
    /// A panel that is already open suppresses the timer, and a short cooldown
    /// after closing keeps the cursor over the icon from reopening it at once.
    pub(super) fn step_folder_hover(&mut self) -> bool {
        if self.dock.cfg.get_i32(Key::FOLDER_HOVER) == 0
            || self.dock.press_active()
            || self.preview_item.is_some()
            || self.group_slot.as_ref().is_some_and(|w| w.visible())
        {
            self.folder_hover = None;
            return false;
        }
        let now = self.now_ms();
        let Some(hot) = self.dock.hot else {
            self.folder_hover = None;
            return false;
        };
        if !self
            .raw
            .get(hot)
            .is_some_and(|it| it.kind == ItemKind::Folder)
        {
            self.folder_hover = None;
            return false;
        }
        if now < self.folder_cooldown_ms {
            return false;
        }
        match self.folder_hover {
            Some((i, t)) if i == hot => {
                if now.saturating_sub(t) >= 200 {
                    self.folder_hover = None;
                    self.folder_cooldown_ms = now + 500;
                    self.hide_panels();
                    self.open_group(hot);
                    return true;
                }
            }
            _ => self.folder_hover = Some((hot, now)),
        }
        // Keep the loop awake until the 200 ms elapse.
        true
    }

    /// Open a group or a folder: pop up its contents.
    ///
    /// A folder lists its contents on demand (cap 128), sorted by the item's
    /// own `appmode` bits; the last row opens the folder in Explorer, like
    /// upstream v2.9.0.
    pub(super) fn open_group(&mut self, index: usize) {
        use nooksill_core::item::FolderView;
        let Some(item) = self.raw.get(index).cloned() else {
            return;
        };
        let (name, mut kids, open_folder, fan) = match item.kind {
            ItemKind::Group => {
                let kids: Vec<GroupKid> = item
                    .kids
                    .iter()
                    .map(|k| GroupKid {
                        name: if k.name.is_empty() {
                            k.path.clone()
                        } else {
                            k.name.clone()
                        },
                        path: k.path.clone(),
                        kind: k.kind,
                        running: k.running,
                        role: nooksill_gpu::group_win::KidRole::Normal,
                    })
                    .collect();
                let name = if item.name.is_empty() {
                    nooksill_core::i18n::t("Group").to_owned()
                } else {
                    item.name.clone()
                };
                (name, kids, None, FanSpec::from_config(&self.dock.cfg))
            }
            ItemKind::Folder => {
                let entries = nooksill_platform::folder::list(
                    &item.path,
                    item.folder_sort(),
                    item.folder_asc(),
                );
                if entries.is_empty() {
                    // Empty folder (or no permission): Explorer is the honest
                    // result rather than an empty panel.
                    nooksill_platform::sysact::open_uri(&item.path);
                    return;
                }
                let mut kids: Vec<GroupKid> = entries
                    .into_iter()
                    .map(|e| GroupKid {
                        kind: if e.is_dir {
                            ItemKind::Folder
                        } else {
                            ItemKind::File
                        },
                        name: e.name,
                        path: e.path,
                        running: false,
                        role: nooksill_gpu::group_win::KidRole::Normal,
                    })
                    .collect();
                kids.push(GroupKid {
                    name: nooksill_core::i18n::t("Open in Explorer").to_owned(),
                    path: item.path.clone(),
                    kind: ItemKind::Folder,
                    running: false,
                    role: nooksill_gpu::group_win::KidRole::OpenFolder,
                });
                let mut fan = FanSpec::from_config(&self.dock.cfg);
                match item.folder_view() {
                    FolderView::Grid => fan.fan = false,
                    FolderView::Arc => fan.fan = true,
                    FolderView::Auto => {
                        if self.dock.cfg.get_i32(Key::FOLDER_GRID) != 0 {
                            fan.fan = false;
                        }
                    }
                }
                let name = if item.name.is_empty() {
                    item.path.clone()
                } else {
                    item.name.clone()
                };
                (name, kids, Some(item.path.clone()), fan)
            }
            _ => return,
        };
        // The fan shows at most ten files plus the arrow button.
        if fan.fan && kids.len() > 11 {
            let arrow = kids.pop();
            kids.truncate(10);
            if let Some(arrow) = arrow {
                kids.push(arrow);
            }
        }
        let anchor = self
            .dock
            .slot_screen_rect(index, self.pos.0, self.pos.1)
            .unwrap_or((self.pos.0, self.pos.1, self.pos.0, self.pos.1));
        let dark = self
            .dock
            .cfg
            .widget_is_dark(nooksill_platform::theme::is_dark());
        let gpu = match self.gpu() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("分组面板创建失败：{e}");
                return;
            }
        };
        if self.group_slot.is_none() {
            match GroupWindow::new(&gpu, self.ppp, dark) {
                Ok(w) => self.group_slot = Some(w),
                Err(e) => {
                    eprintln!("分组面板创建失败：{e}");
                    return;
                }
            }
        }
        if let Some(w) = self.group_slot.as_mut() {
            if let Err(e) = w.open(
                &gpu,
                &name,
                kids,
                anchor,
                fan,
                self.dock.cfg.edge,
                open_folder,
            ) {
                eprintln!("分组面板打开失败：{e}");
                return;
            }
        }
        self.group_index = Some(index);
    }

    /// Group panel: render a frame and handle the action it produced.
    pub(super) fn step_group(&mut self) -> Result<bool, Box<dyn std::error::Error>> {
        if self.group_slot.is_none() {
            return Ok(false);
        }
        let gpu = self.gpu()?;
        let w = self.group_slot.as_mut().expect("checked above");
        let mut need_frame = false;
        if w.due() {
            w.render(&gpu)?;
            need_frame = true;
        }
        let action = w.take_action();
        match action {
            GroupAction::None => {}
            GroupAction::Launch(k) => {
                // The panel shows child `k` of the group or folder at `group_index`.
                let owner = self.group_index.and_then(|gi| self.raw.get(gi)).cloned();
                let Some(owner) = owner else {
                    return Ok(need_frame);
                };
                if owner.kind == ItemKind::Folder {
                    // Folder rows are plain filesystem entries; there is no
                    // persisted child to launch.
                    let path = self
                        .group_slot
                        .as_ref()
                        .and_then(|w| w.kid_path(k))
                        .unwrap_or_default();
                    if !path.is_empty() {
                        let is_dir = std::path::Path::new(&path).is_dir();
                        let item = nooksill_core::item::Item::new(
                            if is_dir {
                                ItemKind::Folder
                            } else {
                                ItemKind::File
                            },
                            std::path::Path::new(&path)
                                .file_name()
                                .map_or(path.clone(), |n| n.to_string_lossy().into_owned()),
                            path,
                        );
                        let toggle = self.dock.cfg.get_i32(Key::CLICK_TOGGLE) != 0;
                        self.opener.submit(OpenJob {
                            item: Box::new(item),
                            force: false,
                            toggle,
                            browser: self.dock.cfg.get_i32(Key::BROWSER),
                        });
                        self.last_launch_ms = Some(self.now_ms());
                    }
                } else if let Some(kid) = owner.kids.get(k).cloned() {
                    let toggle = self.dock.cfg.get_i32(Key::CLICK_TOGGLE) != 0;
                    self.opener.submit(OpenJob {
                        item: Box::new(kid),
                        force: false,
                        toggle,
                        browser: self.dock.cfg.get_i32(Key::BROWSER),
                    });
                    self.last_launch_ms = Some(self.now_ms());
                }
            }
            GroupAction::OpenFolder => {
                if let Some(gi) = self.group_index {
                    if let Some(item) = self.raw.get(gi) {
                        nooksill_platform::sysact::open_uri(&item.path);
                    }
                }
            }
            GroupAction::Remove(k) => {
                if self
                    .group_index
                    .and_then(|gi| self.raw.get(gi))
                    .is_some_and(|it| it.kind == ItemKind::Folder)
                {
                    return Ok(need_frame);
                }
                if let Some(gi) = self.group_index {
                    match group::extract_kid(&mut self.raw, gi, k) {
                        Ok(_) => {
                            self.apply_item_change();
                            self.status(nooksill_core::i18n::t("Moved out of group"));
                            // Contents changed; reopen to stay in sync.
                            self.open_group(gi);
                        }
                        Err(e) => self.status(nooksill_core::i18n::fmt(
                            "Could not move out: {0}",
                            &[e.to_string().as_str()],
                        )),
                    }
                }
            }
            GroupAction::Dissolve => {
                if self
                    .group_index
                    .and_then(|gi| self.raw.get(gi))
                    .is_some_and(|it| it.kind == ItemKind::Folder)
                {
                    if let Some(w) = self.group_slot.as_mut() {
                        w.hide();
                    }
                    self.group_index = None;
                    return Ok(need_frame);
                }
                if let Some(gi) = self.group_index {
                    match group::dissolve_item(&mut self.raw, gi) {
                        Ok(_) => {
                            self.apply_item_change();
                            self.status(nooksill_core::i18n::t("Group dissolved"));
                        }
                        Err(e) => self.status(nooksill_core::i18n::fmt(
                            "Could not dissolve: {0}",
                            &[e.to_string().as_str()],
                        )),
                    }
                }
                if let Some(w) = self.group_slot.as_mut() {
                    w.hide();
                }
                self.group_index = None;
            }
            GroupAction::Move(k, delta) => {
                if self
                    .group_index
                    .and_then(|gi| self.raw.get(gi))
                    .is_some_and(|it| it.kind == ItemKind::Folder)
                {
                    return Ok(need_frame);
                }
                if let Some(gi) = self.group_index {
                    // Order changed; reopen to show the new arrangement.
                    if self.move_kid(gi, k, delta) {
                        self.open_group(gi);
                    }
                }
            }
        }
        Ok(need_frame)
    }
}
