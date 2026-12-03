//! Menu construction: item menu and tray menu.

use super::*;
use nooksill_core::i18n::t;

impl Menu {
    /// Builds a menu from explicit entries (widget menus).
    #[must_use]
    pub fn from_entries(entries: Vec<MenuEntry>) -> Option<Self> {
        (!entries.is_empty()).then_some(Self {
            entries,
            hover: None,
        })
    }

    /// Builds the menu for the clicked item; `None` means the whole Dock.
    ///
    /// `running` decides whether "quit" is offered. `temp` marks an unpinned
    /// running app, which has no config slot, so the index-based commands
    /// are withheld. Returns `None` when no command applies: an empty menu
    /// window is worse than no menu.
    #[must_use]
    pub fn build(item: Option<&Item>, running: bool, temp: bool, opts: MenuOpts) -> Option<Self> {
        let mut entries = Vec::new();
        match item.map(|i| i.kind) {
            None => {
                // Only files and folders: a URL needs a text field, and the
                // menu has no way to type one.
                if opts.add_items {
                    entries.push(MenuEntry::new(
                        t("Add file…"),
                        MenuCmd::AddFile,
                        false,
                        false,
                    ));
                    entries.push(MenuEntry::new(
                        t("Add folder…"),
                        MenuCmd::AddFolder,
                        false,
                        false,
                    ));
                    entries.push(MenuEntry::new(
                        t("New folder…"),
                        MenuCmd::NewFolder,
                        false,
                        true,
                    ));
                    entries.push(MenuEntry::new(
                        t("New group…"),
                        MenuCmd::NewGroup,
                        false,
                        false,
                    ));
                }
                // The caller supplies the state; the menu never touches the
                // registry.
                if let Some(on) = opts.autostart {
                    entries.push(MenuEntry::toggle(
                        t("Launch at sign-in"),
                        MenuCmd::ToggleAutostart,
                        on,
                    ));
                }
                // A shortcut to the notes panel, independent of whether the
                // Dock shows a notes icon.
                if opts.notes {
                    entries.push(MenuEntry::new(t("Notes"), MenuCmd::Notes, false, false));
                }
                entries.push(MenuEntry::new(
                    t("Exit Dock"),
                    MenuCmd::ExitDock,
                    true,
                    false,
                ));
            }
            Some(ItemKind::Separator) => {
                entries.push(MenuEntry::new(
                    t("Remove separator"),
                    MenuCmd::RemoveSep,
                    true,
                    false,
                ));
            }
            Some(ItemKind::Group) => {
                // A group behaves like a directory: open, rename, dissolve.
                entries.push(MenuEntry::new(t("Open"), MenuCmd::OpenGroup, false, false));
                entries.push(MenuEntry::new(t("Rename…"), MenuCmd::Rename, false, false));
                entries.push(MenuEntry::new(
                    t("Dissolve group"),
                    MenuCmd::DissolveGroup,
                    true,
                    true,
                ));
                if !temp {
                    entries.push(MenuEntry::new(
                        t("Add separator to the right"),
                        MenuCmd::AddSepAfter,
                        false,
                        false,
                    ));
                    entries.push(MenuEntry::new(
                        t("Remove from Dock"),
                        MenuCmd::RemoveItem,
                        true,
                        false,
                    ));
                }
            }
            Some(kind) => {
                // A running file item gets show/minimise, everything else open.
                let label = if running && kind == ItemKind::File {
                    t("Show / minimise")
                } else {
                    t("Open")
                };
                entries.push(MenuEntry::new(label, MenuCmd::Open, false, false));
                // Several windows of one app: pick one here instead of hunting
                // through Alt+Tab. Titles are free text, so they are shortened
                // to keep the menu narrow.
                if opts.windows.len() > 1 {
                    for (k, window) in opts.windows.iter().take(8).enumerate() {
                        let title = window.title.trim();
                        let label = if title.is_empty() {
                            format!("#{}", k + 1)
                        } else {
                            title.chars().take(28).collect::<String>()
                        };
                        entries.push(MenuEntry::new(
                            &label,
                            MenuCmd::ActivateWindow(window.hwnd),
                            false,
                            false,
                        ));
                    }
                    if let Some(last) = entries.last_mut() {
                        last.sep_after = true;
                    }
                }
                if kind == ItemKind::Folder {
                    entries.push(MenuEntry::new(
                        t("Open in Explorer"),
                        MenuCmd::OpenInExplorer,
                        false,
                        false,
                    ));
                    if let Some(it) = item {
                        use nooksill_core::item::{FolderSort, FolderView};
                        entries.push(MenuEntry::checked(
                            t("Sort by name"),
                            MenuCmd::FolderSort(FolderSortCmd::Name),
                            it.folder_sort() == FolderSort::Name,
                        ));
                        entries.push(MenuEntry::checked(
                            t("Sort by modified"),
                            MenuCmd::FolderSort(FolderSortCmd::Modified),
                            it.folder_sort() == FolderSort::Modified,
                        ));
                        entries.push(MenuEntry::checked(
                            t("Sort by kind"),
                            MenuCmd::FolderSort(FolderSortCmd::Kind),
                            it.folder_sort() == FolderSort::Kind,
                        ));
                        entries.push(MenuEntry::checked(
                            t("Ascending"),
                            MenuCmd::FolderAscending(true),
                            it.folder_asc(),
                        ));
                        entries.push(MenuEntry::checked(
                            t("Descending"),
                            MenuCmd::FolderAscending(false),
                            !it.folder_asc(),
                        ));
                        if let Some(last) = entries.last_mut() {
                            last.sep_after = true;
                        }
                        entries.push(MenuEntry::checked(
                            t("Show as fan"),
                            MenuCmd::FolderView(FolderViewCmd::Arc),
                            it.folder_view() == FolderView::Arc,
                        ));
                        entries.push(MenuEntry::checked(
                            t("Show as grid"),
                            MenuCmd::FolderView(FolderViewCmd::Grid),
                            it.folder_view() == FolderView::Grid,
                        ));
                    }
                }
                if running && matches!(kind, ItemKind::File | ItemKind::Url) {
                    entries.push(MenuEntry::new(
                        t("Quit app"),
                        MenuCmd::QuitApp,
                        false,
                        false,
                    ));
                }
                // An unpinned running app gets a way to stay.
                if temp && matches!(kind, ItemKind::File | ItemKind::Url) {
                    entries.push(MenuEntry::new(
                        t("Pin to Dock"),
                        MenuCmd::PinItem,
                        false,
                        false,
                    ));
                }
                if !temp {
                    entries.push(MenuEntry::new(t("Rename…"), MenuCmd::Rename, false, false));
                    entries.push(MenuEntry::new(
                        t("Duplicate"),
                        MenuCmd::Duplicate,
                        false,
                        false,
                    ));
                    // Icon picking only helps kinds that have a shell icon;
                    // URL and notes fall back to a monogram.
                    if matches!(kind, ItemKind::File | ItemKind::Folder | ItemKind::Trash) {
                        entries.push(MenuEntry::new(
                            t("Change icon…"),
                            MenuCmd::ChangeIcon,
                            false,
                            false,
                        ));
                        entries.push(MenuEntry::new(
                            t("Reset icon"),
                            MenuCmd::ResetIcon,
                            false,
                            false,
                        ));
                    }
                    entries.push(MenuEntry::new(
                        t("Add separator to the right"),
                        MenuCmd::AddSepAfter,
                        false,
                        true,
                    ));
                    entries.push(MenuEntry::new(
                        t("Remove from Dock"),
                        MenuCmd::RemoveItem,
                        true,
                        false,
                    ));
                }
            }
        }
        if entries.is_empty() {
            return None;
        }
        // Settings must be reachable from every menu: with many icons the
        // cursor almost always lands on an item, and the tray is a separate
        // window. The separator keeps it away from the common entries.
        if let Some(last) = entries.last_mut() {
            last.sep_after = true;
        }
        // Launchpad comes before settings: one is daily use, the other is not.
        entries.push(MenuEntry::new(
            t("Launchpad"),
            MenuCmd::Launchpad,
            false,
            false,
        ));
        entries.push(MenuEntry::new(
            t("Dock Settings"),
            MenuCmd::Settings,
            false,
            false,
        ));
        Some(Self {
            entries,
            hover: None,
        })
    }

    /// Builds the tray icon menu.
    ///
    /// Win32 `TrackPopupMenu` needs a foreground window owned by the calling
    /// thread, but the Dock is `WS_EX_NOACTIVATE` and the menu would then
    /// never dismiss. The self-drawn modal window is reused instead.
    #[must_use]
    pub fn tray(hidden: bool) -> Self {
        let label = if hidden {
            t("Show Dock")
        } else {
            t("Hide Dock")
        };
        Self {
            entries: vec![
                MenuEntry::new(label, MenuCmd::ToggleDock, false, false),
                MenuEntry::new(t("Launchpad"), MenuCmd::Launchpad, false, false),
                MenuEntry::new(t("Dock Settings"), MenuCmd::Settings, false, true),
                MenuEntry::new(t("Exit Dock"), MenuCmd::ExitDock, true, false),
            ],
            hover: None,
        }
    }

    /// Context menu offered for one notification icon.
    ///
    /// Process actions appear only when rect matching found an owner, so the
    /// menu never promises to terminate a system icon owned by Explorer.
    #[must_use]
    pub fn tray_icon(has_process: bool) -> Self {
        let mut entries = vec![
            MenuEntry::new(t("Native menu"), MenuCmd::TrayNative(0), false, false),
            MenuEntry::new(t("Open / activate"), MenuCmd::TrayActivate(0), false, true),
        ];
        if has_process {
            entries.push(MenuEntry::new(
                t("Open containing folder"),
                MenuCmd::TrayFolder(0),
                false,
                false,
            ));
            entries.push(MenuEntry::new(
                t("End process"),
                MenuCmd::TrayEnd(0),
                true,
                true,
            ));
        }
        Self {
            entries,
            hover: None,
        }
    }

    /// Context menu for WeChat's notification icon, with extra shortcuts.
    #[must_use]
    pub fn wechat_tray(has_process: bool) -> Self {
        let mut entries = vec![
            MenuEntry::new(t("Native menu"), MenuCmd::TrayNative(0), false, false),
            MenuEntry::new(t("Open / activate"), MenuCmd::TrayActivate(0), false, false),
            MenuEntry::new(
                t("Show WeChat window"),
                MenuCmd::WechatShow(0),
                false,
                false,
            ),
            MenuEntry::new(
                t("WeChat screenshot"),
                MenuCmd::WechatScreenshot(0),
                false,
                true,
            ),
        ];
        if has_process {
            entries.push(MenuEntry::new(
                t("Open containing folder"),
                MenuCmd::TrayFolder(0),
                false,
                false,
            ));
            entries.push(MenuEntry::new(
                t("End process"),
                MenuCmd::TrayEnd(0),
                true,
                true,
            ));
        }
        Self {
            entries,
            hover: None,
        }
    }

    /// Context menu offered for one taskbar application button.
    #[must_use]
    pub fn taskbar_app(has_tray_menu: bool) -> Self {
        let mut entries = Vec::new();
        if has_tray_menu {
            entries.push(MenuEntry::new(
                t("Native menu"),
                MenuCmd::TaskbarNative(0),
                false,
                false,
            ));
        }
        entries.extend([
            MenuEntry::new(t("Focus window"), MenuCmd::TaskbarFocus(0), false, false),
            MenuEntry::new(t("Close window"), MenuCmd::TaskbarClose(0), true, false),
        ]);
        Self {
            entries,
            hover: None,
        }
    }
}
