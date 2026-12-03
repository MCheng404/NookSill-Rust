//! `[Settings]` key table: enum variants, ranges, defaults.
//!
//! The table is the only key list; lookups live in `key_query` and section
//! ownership in `sections`.

/// Keys of the `[Settings]` section. Enum order is the save order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    IconSize,
    ZoomSize,
    Spacing,
    Margin,
    Padding,
    Radius,
    Opacity,
    Blur,
    Zoom,
    Theme,
    Dots,
    Labels,
    Bounce,
    WebAppMode,
    Border,
    BgMode,
    Mode,
    Reserve,
    Edge,
    Monitor,
    Preview,
    ShowRunning,
    Lock,
    Hotkey,
    DotStyle,
    PlateRadius,
    BgColor1,
    BgColor2,
    AccentTone,
    Reflect,
    Clock,
    FolderFan,
    MinAnim,
    Notes,
    UiTheme,
    /// Bare numeric key; the index points into [`NUMERIC_KEYS`].
    ///
    /// Most of these are plain `int` values with no enum semantics, so the
    /// table-driven form keeps "add a key" down to one row.
    Numeric(u16),
}

/// Bare numeric keys: `(ini name, min, max, default, is bool, is length)`.
///
/// The last column marks 96 DPI logical-pixel lengths, scaled by `dpi / 96`
/// at render time. [`Key::is_length`] is the single source of that decision,
/// so a new length key only needs the flag here. Percentages, angles, enums
/// and colors are never lengths.
///
/// Raw ints are not clamped elsewhere, so every key carries its own safe
/// range; the bounds follow the settings row type (`RSl` slider, `RCmb`
/// dropdown, `RTog` toggle, `RCol` color).
///
/// Row order is the ini write order and must not change.
pub const NUMERIC_KEYS: &[(&str, i32, i32, i32, bool, bool)] = &[
    ("PlateMode", 0, 2, 0, false, false),
    ("PlateTheme", 0, 2, 2, false, false),
    ("PlateOpacity", 0, 100, 100, false, false),
    ("BgColor3", -1, 16777215, -1, false, false),
    ("MenuTheme", 0, 2, 2, false, false),
    ("BorderColor", -1, 16777215, -1, false, false),
    ("BorderWidth", 1, 6, 1, false, false),
    ("SepColor", -1, 16777215, -1, false, false),
    ("DotColor", -1, 16777215, -1, false, false),
    ("GradAngle", 0, 360, 90, false, false),
    ("GradA1", 0, 100, 100, false, false),
    ("GradA2", 0, 100, 100, false, false),
    ("GradA3", 0, 100, 100, false, false),
    ("ClockShow", 0, 2, 0, false, false),
    ("ClockColLight", -1, 16777215, -1, false, false),
    ("ClockColDark", -1, 16777215, -1, false, false),
    ("ReflSize", 10, 80, 38, false, false),
    ("ReflGap", 0, 30, 3, false, true),
    ("ReflOpacity", 0, 100, 30, false, false),
    ("FanArc", 0, 100, 40, false, false),
    ("FanGap", 0, 40, 9, false, false),
    ("FanCut", 0, 1, 0, false, false),
    ("GroupFrost", 0, 1, 1, true, false),
    ("GroupPos", 0, 1, 0, false, false),
    ("Guardian", 0, 1, 1, true, false),
    ("ClickToggle", 0, 1, 1, true, false),
    ("SepGap", 0, 64, 4, false, true),
    ("SepWidth", 0, 16, 2, false, true),
    ("ClockSec", 0, 1, 0, true, false),
    ("ClockWeek", 0, 1, 1, true, false),
    ("DateFmt", 0, 2, 0, false, false),
    ("ClockOrder", 0, 1, 0, false, false),
    ("ClockBoldT", 0, 1, 1, true, false),
    ("ClockBoldD", 0, 1, 0, true, false),
    ("Browser", 0, 4, 0, false, false),
    ("GrpOpacity", 20, 100, 94, false, false),
    ("GrpBg", -1, 16777215, -1, false, false),
    ("MinStyle", 0, 1, 0, false, false),
    ("MnAuto", 0, 1, 1, true, false),
    ("MnNotes", 0, 1, 1, true, false),
    ("MnAdd", 0, 1, 1, true, false),
    // Second batch, all appended after `MnAdd`. Color keys use -1 = follow theme.
    ("Launchpad", 0, 1, 0, true, false),
    // WSide: widget strip on the right (0) or left (1) of the bar.
    ("WSide", 0, 1, 0, true, false),
    // WOrder: clock first (0) or notifications first (1).
    ("WOrder", 0, 1, 0, true, false),
    // NotifyW: notification widget.
    ("NotifyW", 0, 1, 0, true, false),
    // Fan{Bg,Fg}{L,D}: fan label background and text color, light and dark theme.
    ("FanBgL", -1, 16777215, -1, false, false),
    ("FanBgD", -1, 16777215, -1, false, false),
    ("FanFgL", -1, 16777215, -1, false, false),
    ("FanFgD", -1, 16777215, -1, false, false),
    // PinMenu: add "Pin to NookSill" to the Explorer context menu.
    ("PinMenu", 0, 1, 0, true, false),
    // MultiMode: merge a multi-window app into one icon (0) or one icon per
    // document window (1).
    ("MultiMode", 0, 1, 0, false, false),
    // UpdChk: automatic checks; UpdLast: Unix hours of the last successful check.
    ("UpdChk", 0, 1, 1, true, false),
    ("UpdLast", 0, 2_000_000, 0, false, false),
    // LpCols / LpRows: launchpad columns and rows per page. Clamped here
    // rather than at use.
    ("LpCols", 3, 12, 7, false, false),
    ("LpRows", 2, 8, 4, false, false),
    // FanDrag: allow dragging files out of the fan.
    ("FanDrag", 0, 1, 1, true, false),
    // TrayHide: hide the notification area icons.
    ("TrayHide", 0, 1, 0, true, false),
    // CtrlCenter: control center widget; CcHotspot: its hotspot tile.
    // CcEnergy is retired: kept for ini compatibility, no longer read.
    ("CtrlCenter", 0, 1, 1, true, false),
    ("CcEnergy", 0, 1, 1, true, false),
    ("CcHotspot", 0, 1, 1, true, false),
    // ResMon: resource monitor widget.
    ("ResMon", 0, 1, 1, true, false),
    // ToolW: timer and todo widget.
    ("ToolW", 0, 1, 1, true, false),
    // WideMask: bit k marks widget k as double width; there are 6 widgets.
    ("WideMask", 0, 63, 0, false, false),
    // ModeW: focus mode widget.
    ("ModeW", 0, 1, 1, true, false),
    // Third batch. `HPad` sits after `Margin` in the ini row order but is a
    // constant index here, so new rows are appended to keep indices stable.
    ("HPad", 0, 40, 12, false, true),
    ("UiFrost", 0, 1, 1, true, false),
    ("LpFrost", 0, 1, 1, true, false),
    ("TrayW", 0, 1, 1, true, false),
    ("WMerge", 0, 1, 1, true, false),
    ("StatusBar", 0, 1, 0, true, false),
    ("SbFrost", 0, 1, 1, true, false),
    ("SbOpacity", 0, 100, 88, false, false),
    ("SbColor", -1, 16777215, -1, false, false),
    ("SbRadius", 0, 24, 10, false, false),
    ("SbHeight", 22, 48, 32, false, false),
    ("SbFollowSys", 0, 1, 1, true, false),
    ("SbTopGap", 0, 80, 0, false, false),
    ("SbMaxAvoid", 0, 1, 0, true, false),
    ("SbFloat", 0, 1, 0, true, false),
    ("SbSideGap", 0, 80, 12, false, false),
    ("SbAutoHide", 0, 1, 0, true, false),
    ("SepScale", 0, 1, 0, true, false),
    ("MenuFrost", 0, 1, 0, true, false),
    // Own keys, see `Key::EXTRA`. Smoke ranges hold option indices, not
    // ratios: the runtime indexes an array with them and the ini stores i32.
    ("Smoke", 0, 1, 1, true, false),
    ("SmokeColor", 0, 9, 0, false, false),
    ("SmokeColor2", -1, 7, -1, false, false),
    ("SmokeOpacity", 0, 6, 3, false, false),
    ("SmokeDensity", 0, 2, 1, false, false),
    ("SmokeSpeed", 0, 2, 1, false, false),
    ("SmokeTone", 0, 1, 0, true, false),
    ("SmokeThick", 0, 3, 1, false, false),
    ("SmokeMouse", 0, 2, 1, false, false),
    ("SmokeReach", 0, 2, 1, false, false),
    ("SmokeClouds", 0, 1, 1, true, false),
    // PanelDismiss: dismiss the widget panel by clicking outside it.
    ("PanelDismiss", 0, 1, 1, true, false),
    // UiScale: settings window UI scale percent, 0 = follow system. The dock
    // scales through its own size keys; 80 is the floor for a usable window.
    ("UiScale", 0, 300, 0, false, false),
    // UiAccent: -1 = follow the system accent, 0..0xFFFFFF = COLORREF.
    // UiAccentDock mirrors it onto the dock bar.
    ("UiAccent", -1, 16777215, -1, false, false),
    // UiAccentDock: apply the accent to the dock bar and running dots.
    ("UiAccentDock", 0, 1, 0, true, false),
    // Frame pacing. FrameCap 0 = unlimited; VSync aligns to DWM refresh.
    ("FrameCap", 0, 240, 0, false, false),
    ("VSync", 0, 1, 0, true, false),
    // MSAA samples: 0 = auto by window area, 1/2/4 = forced (next launch).
    ("Msaa", 0, 4, 0, false, false),
    // UiAccentDockIcons / UiAccentCcIcons are independent of UiAccentDock and
    // on by default; turning one off falls back to that window's neutral color.
    ("UiAccentDockIcons", 0, 1, 1, true, false),
    ("UiAccentCcIcons", 0, 1, 1, true, false),
    // Updater, hidden behind the About page.
    ("NetSecureDns", 0, 1, 1, true, false),
    ("NetMirrorAll", 0, 1, 0, true, false),
    // Auto-hide delays in ms, one pair per scenario: Hide* for the cursor
    // leaving the bar, Show* for the cursor entering the hot zone.
    ("HideDelay", 0, 5000, 450, false, false),
    ("ShowDelay", 0, 5000, 180, false, false),
    ("HideDelayMax", 0, 5000, 900, false, false),
    ("ShowDelayMax", 0, 5000, 400, false, false),
    // Widget appearance, 0 = follow the bar or global frost.
    ("WidgetOpacity", 0, 100, 0, false, false),
    ("WidgetRadius", 0, 40, 0, false, true),
    ("WidgetGap", 0, 24, 6, false, true),
    ("WidgetBlur", 0, 14, 0, false, false),
    // Pop-up panel, 0 = follow the frost default.
    ("PanelOpacity", 0, 100, 0, false, false),
    ("PanelOverlay", 0, 100, 28, false, false),
    // Experimental temporal reprojection blur, off by default.
    ("FrostIllusion", 0, 1, 0, true, false),
    // Updater: channel selection, update prompt and silent auto-download.
    ("UpdChannel", 0, 1, 0, false, false),
    ("UpdPrompt", 0, 1, 1, true, false),
    ("UpdAuto", 0, 1, 0, true, false),
    // PanelPos: 0 above the widget, 1 centred on screen, 2 automatic.
    ("PanelPos", 0, 2, 0, false, false),
    // PanelPosOverride: two bits per panel, 0 inherits PanelPos.
    ("PanelPosOverride", 0, 4095, 0, false, false),
    // PanelBg: 0 follows the bar, 1 solid, 2 gradient, 3 frosted.
    ("PanelBg", 0, 3, 0, false, false),
    // PreloadPanels: create the popup windows at startup, off = lazy again.
    ("PreloadPanels", 0, 1, 1, true, false),
    // GlowStrength: soft-light overlay strength in percent; 0 disables it.
    ("GlowStrength", 0, 100, 50, false, false),
    // HostLink: publish discovered Host Link apps into the launchpad.
    ("HostLink", 0, 1, 1, true, false),
    // HostLinkAutoScan: re-discover manifests every time the launchpad opens.
    ("HostLinkAutoScan", 0, 1, 1, true, false),
    // UpdInterval: hours between automatic checks; 0 = the default 24 h.
    ("UpdInterval", 0, 720, 0, false, false),
    // UpdMirror: 0 = benchmark, 1 = built-in mirrors only, 2 = GitHub direct.
    ("UpdMirror", 0, 2, 0, false, false),
    // NetProxy: 0 = follow system, 1 = custom address, 2 = direct.
    ("NetProxy", 0, 2, 0, false, false),
    // GpuAccel: 0 = CPU raster with one-shot frost and no smoke, 1 = GPU.
    ("GpuAccel", 0, 1, 0, true, false),
    // RimStyle: 0 = light, 1 = standard, 2 = thick, 3 = custom.
    ("RimStyle", 0, 3, 1, false, false),
    // Custom rim: width and bend are whole logical points, dark is a percent.
    ("RimWidth", 2, 16, 7, false, false),
    ("RimBend", 0, 24, 10, false, false),
    ("RimDark", 0, 60, 24, false, false),
    // LabelStripExt: hide a short file suffix such as .exe in the hover name.
    ("LabelStripExt", 0, 1, 1, true, false),
    // Label font metrics are logical points consumed directly by egui.
    ("LabelFontSize", 9, 24, 12, false, false),
    ("LabelCorner", 0, 24, 9, false, false),
    ("LabelPad", 4, 32, 12, false, false),
    // Zero keeps the old unbounded width; a positive value elides with an ellipsis.
    ("LabelMaxWidth", 0, 600, 0, false, false),
    ("LabelOpacity", 0, 100, 89, false, false),
    // PreviewMode: 0 = Windows-style thumbnails, 1 = window title list.
    ("PreviewMode", 0, 1, 0, false, false),
    // PreviewDelay: hover dwell before the preview opens, in milliseconds.
    ("PreviewDelay", 0, 2000, 400, false, false),
    // FrostMode: 0 = own screen capture, 1 = redirection-bitmap alpha,
    // 2 = DWM host backdrop. Only mode 0 reads the seven timing keys below.
    ("FrostMode", 0, 2, 0, false, false),
    // Capture resolution as a percentage of the client area. Lower is cheaper
    // and, past the blur, visually indistinguishable.
    ("FrostCapturePct", 10, 100, 25, false, false),
    // Capture cadence: active follow-up, first idle step, idle ceiling, probe
    // tick, hard floor between captures, and the forced-capture fallback.
    ("FrostActiveMs", 16, 500, 50, false, false),
    ("FrostIdleMs", 50, 2000, 100, false, false),
    ("FrostIdleMaxMs", 100, 5000, 800, false, false),
    ("FrostProbeMs", 5, 200, 25, false, false),
    ("FrostMinGapMs", 10, 500, 40, false, false),
    ("FrostForceMs", 100, 3000, 300, false, false),
    // Semantic colours, COLORREF. Kept separate from UiAccent on purpose: they
    // carry meaning (danger, running) that must not follow the user's hue.
    ("UiDanger", 0, 16777215, 4606694, false, false),
    ("UiSuccess", 0, 16777215, 7915600, false, false),
    // WidgetTheme: 0 = light, 1 = dark, 2 = follow the bar. Same encoding as
    // PlateTheme / MenuTheme, so the popup panels can leave the bar's theme.
    ("WidgetTheme", 0, 2, 2, false, false),
    // TrayAppsLayout: 0 = list, 1 = grid.
    ("TrayAppsLayout", 0, 1, 0, false, false),
    // TrayListRows: list rows before scrolling; 0 shows every row.
    ("TrayListRows", 0, 32, 16, false, false),
    // TrayListOverflow: 0 = scroll, 1 = add another list column.
    ("TrayListOverflow", 0, 1, 0, false, false),
    // Folder popup defaults, matching upstream v2.9.0 `FolderGrid` / `Grid*`.
    // `-1` for the two colours means "follow the theme".
    ("FolderGrid", 0, 1, 0, true, false),
    ("FolderHover", 0, 1, 1, true, false),
    ("GridOp", 20, 100, 90, false, false),
    ("GridRad", 0, 40, 22, false, true),
    ("GridBlur", 0, 200, 100, false, false),
    // Widget strip: fill colour per theme, own opacity, and the gap slider.
    ("WFillD", -1, 16777215, -1, false, false),
    ("WFillL", -1, 16777215, -1, false, false),
    ("WOpOn", 0, 1, 0, true, false),
    ("WOp", 20, 100, 60, false, false),
    ("WDockGap", 0, 200, 100, false, false),
    // Desktop and IME widgets.
    ("DeskW", 0, 1, 0, true, false),
    ("ImeW", 0, 1, 0, true, false),
    // Context menu: its own opacity and blur factor (percent).
    ("MenuOp", 20, 100, 96, false, false),
    ("MenuBlur", 0, 100, 100, false, false),
];
