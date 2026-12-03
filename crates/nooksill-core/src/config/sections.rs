//! Which ini section a numeric key belongs to.
//!
//! Split from `keys` so the key registry keeps room to grow: this mapping gains
//! an arm per feature, while the registry gains a row and a constant.

/// Section of a numeric key, decided by name.
///
/// Exact name matches win over prefix rules because later keys span several
/// semantic sections.
pub(super) fn section_of_numeric(name: &str) -> &'static str {
    match name {
        // Widget strip: position, order, toggles, double-width mask.
        "WSide" | "WOrder" | "WideMask" | "NotifyW" | "CtrlCenter" | "CcEnergy" | "CcHotspot"
        | "ResMon" | "ToolW" | "ModeW" | "PanelDismiss" | "PanelPos" | "PanelPosOverride"
        | "PanelBg" | "PreloadPanels" | "GlowStrength" | "WidgetTheme" | "TrayAppsLayout"
        | "WFillD" | "WFillL" | "WOpOn" | "WOp" | "WDockGap" | "DeskW" | "ImeW" => {
            return "widgets"
        }
        // Folder popup: default view, hover-open and grid panel look.
        "FolderGrid" | "FolderHover" | "GridOp" | "GridRad" | "GridBlur" => {
            return "behavior.group"
        }
        // Context menu material.
        "MenuOp" | "MenuBlur" => return "menu",
        // Launchpad.
        "Launchpad" | "LpCols" | "LpRows" => return "widgets.launchpad",
        // System integration: Explorer context menu, tray icon, auto update.
        "PinMenu" | "TrayHide" | "UpdChk" | "UpdLast" => return "advanced",
        // Updater switches.
        "UpdChannel" | "UpdPrompt" | "UpdAuto" => return "advanced",
        // Multi-window app mode.
        "MultiMode" => return "behavior",
        // Fan label colors, same group as `FanArc` / `FanGap`.
        "FanBgL" | "FanBgD" | "FanFgL" | "FanFgD" | "FanDrag" => {
            return "behavior.group";
        }
        // Top status bar: its switch and appearance params form their own section.
        "StatusBar" | "SbFrost" | "SbOpacity" | "SbColor" | "SbRadius" | "SbHeight"
        | "SbFollowSys" | "SbTopGap" | "SbMaxAvoid" | "SbFloat" | "SbSideGap" | "SbAutoHide" => {
            return "widgets.statusbar"
        }
        // Tray widget and "merge all widgets into one capsule".
        "TrayW" | "WMerge" => return "widgets",
        // Launchpad frost.
        "LpFrost" => return "widgets.launchpad",
        // Settings frost, bar side padding, UI scale.
        "UiFrost" | "HPad" | "UiScale" | "UiAccent" | "UiAccentDock" | "UiAccentDockIcons"
        | "UiAccentCcIcons" | "FrostIllusion" => return "appearance",
        // Glass edge weight: preset plus the three custom rim values.
        "RimStyle" | "RimWidth" | "RimBend" | "RimDark" => return "appearance",
        // Which compositor path supplies the frost, next to the blur it drives.
        "FrostMode" => return "appearance",
        // Semantic colours sit with the accent, but do not follow it.
        "UiDanger" | "UiSuccess" => return "appearance",
        // Capture cadence is a cost/latency trade, so it sits with frame pacing.
        "FrostCapturePct" | "FrostActiveMs" | "FrostIdleMs" | "FrostIdleMaxMs" | "FrostProbeMs"
        | "FrostMinGapMs" | "FrostForceMs" => return "performance",
        // Hover name label styling lives with the rest of the bar appearance.
        "LabelStripExt" | "LabelFontSize" | "LabelCorner" | "LabelPad" | "LabelMaxWidth"
        | "LabelOpacity" => return "appearance",
        // Window preview belongs to behaviour, beside the old `Preview` switch.
        "PreviewMode" | "PreviewDelay" => return "behavior",
        // Frame pacing and sync.
        "FrameCap" | "VSync" | "Msaa" | "GpuAccel" => return "performance",
        // Updater.
        "NetSecureDns" | "NetMirrorAll" | "UpdInterval" | "UpdMirror" => return "update",
        // Network proxy: mode plus the address live in the update section.
        "NetProxy" => return "update",
        // Context menu frost.
        "MenuFrost" => return "menu",
        // Separator drag scaling.
        "SepScale" => return "behavior",
        _ => {}
    }
    if name.starts_with("Plate") {
        "appearance.plate"
    } else if name.starts_with("Smoke") {
        // Ambient smoke has 11 keys; its own section keeps it out of `appearance`.
        "effect.smoke"
    } else if name.starts_with("Grad") || name.starts_with("BgColor") {
        "appearance.background"
    } else if name.starts_with("Refl") {
        "appearance.reflect"
    } else if name.starts_with("Clock") || name.starts_with("DateFmt") {
        "widgets.clock"
    } else if name.starts_with("Fan")
        || name.starts_with("Group")
        || name.starts_with("Grp")
        || name == "MinStyle"
    {
        "behavior.group"
    } else if name.starts_with("Mn") || name == "MenuTheme" {
        "menu"
    } else if name == "Browser" {
        "advanced"
    } else {
        // Borders, separators, dots, click toggle, guardian.
        "appearance"
    }
}
