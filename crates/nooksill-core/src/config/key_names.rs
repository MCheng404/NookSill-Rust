//! Named constants for the key table rows.
//!
//! Split out of `keys.rs` so both files stay under the size limit. An inherent
//! impl can live in any module of the crate, so `Key::PLATE_THEME` and friends
//! keep their paths.

use super::Key;

impl Key {
    // Named constants for the table rows; the index is the row index in
    // `NUMERIC_KEYS` and a test keeps the two in sync.

    /// `PlateMode`
    pub const PLATE_MODE: Key = Key::Numeric(0);
    /// `PlateTheme`
    pub const PLATE_THEME: Key = Key::Numeric(1);
    /// `PlateOpacity`
    pub const PLATE_OPACITY: Key = Key::Numeric(2);
    /// `BgColor3`
    pub const BG_COLOR3: Key = Key::Numeric(3);
    /// `MenuTheme`
    pub const MENU_THEME: Key = Key::Numeric(4);
    /// `BorderColor`
    pub const BORDER_COLOR: Key = Key::Numeric(5);
    /// `BorderWidth`
    pub const BORDER_WIDTH: Key = Key::Numeric(6);
    /// `SepColor`
    pub const SEP_COLOR: Key = Key::Numeric(7);
    /// `DotColor`
    pub const DOT_COLOR: Key = Key::Numeric(8);
    /// `GradAngle`
    pub const GRAD_ANGLE: Key = Key::Numeric(9);
    /// `GradA1`
    pub const GRAD_A1: Key = Key::Numeric(10);
    /// `GradA2`
    pub const GRAD_A2: Key = Key::Numeric(11);
    /// `GradA3`
    pub const GRAD_A3: Key = Key::Numeric(12);
    /// `ClockShow`
    pub const CLOCK_SHOW: Key = Key::Numeric(13);
    /// `ClockColLight`
    pub const CLOCK_COL_LIGHT: Key = Key::Numeric(14);
    /// `ClockColDark`
    pub const CLOCK_COL_DARK: Key = Key::Numeric(15);
    /// `ReflSize`
    pub const REFL_SIZE: Key = Key::Numeric(16);
    /// `ReflGap`
    pub const REFL_GAP: Key = Key::Numeric(17);
    /// `ReflOpacity`
    pub const REFL_OPACITY: Key = Key::Numeric(18);
    /// `FanArc`
    pub const FAN_ARC: Key = Key::Numeric(19);
    /// `FanGap`
    pub const FAN_GAP: Key = Key::Numeric(20);
    /// `FanCut`
    pub const FAN_CUT: Key = Key::Numeric(21);
    /// `GroupFrost`
    pub const GROUP_FROST: Key = Key::Numeric(22);
    /// `GroupPos`
    pub const GROUP_POS: Key = Key::Numeric(23);
    /// `Guardian`
    pub const GUARDIAN: Key = Key::Numeric(24);
    /// `ClickToggle`
    pub const CLICK_TOGGLE: Key = Key::Numeric(25);
    /// `SepGap`
    pub const SEP_GAP: Key = Key::Numeric(26);
    /// `SepWidth`
    pub const SEP_WIDTH: Key = Key::Numeric(27);
    /// `ClockSec`
    pub const CLOCK_SEC: Key = Key::Numeric(28);
    /// `ClockWeek`
    pub const CLOCK_WEEK: Key = Key::Numeric(29);
    /// `DateFmt`
    pub const DATE_FMT: Key = Key::Numeric(30);
    /// `ClockOrder`
    pub const CLOCK_ORDER: Key = Key::Numeric(31);
    /// `ClockBoldT`
    pub const CLOCK_BOLD_T: Key = Key::Numeric(32);
    /// `ClockBoldD`
    pub const CLOCK_BOLD_D: Key = Key::Numeric(33);
    /// `Browser`
    pub const BROWSER: Key = Key::Numeric(34);
    /// `GrpOpacity`
    pub const GRP_OPACITY: Key = Key::Numeric(35);
    /// `GrpBg`
    pub const GRP_BG: Key = Key::Numeric(36);
    /// `MinStyle`
    pub const MIN_STYLE: Key = Key::Numeric(37);
    /// `MnAuto`
    pub const MN_AUTO: Key = Key::Numeric(38);
    /// `MnNotes`
    pub const MN_NOTES: Key = Key::Numeric(39);
    /// `MnAdd`
    pub const MN_ADD: Key = Key::Numeric(40);
    /// `Launchpad`
    pub const LAUNCHPAD: Key = Key::Numeric(41);
    /// `WSide`
    pub const W_SIDE: Key = Key::Numeric(42);
    /// `WOrder`
    pub const W_ORDER: Key = Key::Numeric(43);
    /// `NotifyW`
    pub const NOTIFY_W: Key = Key::Numeric(44);
    /// `FanBgL`
    pub const FAN_BG_L: Key = Key::Numeric(45);
    /// `FanBgD`
    pub const FAN_BG_D: Key = Key::Numeric(46);
    /// `FanFgL`
    pub const FAN_FG_L: Key = Key::Numeric(47);
    /// `FanFgD`
    pub const FAN_FG_D: Key = Key::Numeric(48);
    /// `PinMenu`
    pub const PIN_MENU: Key = Key::Numeric(49);
    /// `MultiMode`
    pub const MULTI_MODE: Key = Key::Numeric(50);
    /// `UpdChk`
    pub const UPD_CHK: Key = Key::Numeric(51);
    /// `UpdLast`
    pub const UPD_LAST: Key = Key::Numeric(52);
    /// `LpCols`
    pub const LP_COLS: Key = Key::Numeric(53);
    /// `LpRows`
    pub const LP_ROWS: Key = Key::Numeric(54);
    /// `FanDrag`
    pub const FAN_DRAG: Key = Key::Numeric(55);
    /// `TrayHide`
    pub const TRAY_HIDE: Key = Key::Numeric(56);
    /// `CtrlCenter`
    pub const CTRL_CENTER: Key = Key::Numeric(57);
    /// `CcEnergy`
    pub const CC_ENERGY: Key = Key::Numeric(58);
    /// `CcHotspot`
    pub const CC_HOTSPOT: Key = Key::Numeric(59);
    /// `ResMon`
    pub const RES_MON: Key = Key::Numeric(60);
    /// `ToolW`
    pub const TOOL_W: Key = Key::Numeric(61);
    /// `WideMask`
    pub const WIDE_MASK: Key = Key::Numeric(62);
    /// `ModeW`
    pub const MODE_W: Key = Key::Numeric(63);
    /// `HPad`
    pub const HPAD: Key = Key::Numeric(64);
    /// `UiFrost`
    pub const UI_FROST: Key = Key::Numeric(65);
    /// `LpFrost`
    pub const LP_FROST: Key = Key::Numeric(66);
    /// `TrayW`
    pub const TRAY_W: Key = Key::Numeric(67);
    /// `WMerge`
    pub const W_MERGE: Key = Key::Numeric(68);
    /// `StatusBar`
    pub const STATUS_BAR: Key = Key::Numeric(69);
    /// `SbFrost`
    pub const SB_FROST: Key = Key::Numeric(70);
    /// `SbOpacity`
    pub const SB_OPACITY: Key = Key::Numeric(71);
    /// `SbColor`
    pub const SB_COLOR: Key = Key::Numeric(72);
    /// `SbRadius`
    pub const SB_RADIUS: Key = Key::Numeric(73);
    /// `SbHeight`
    pub const SB_HEIGHT: Key = Key::Numeric(74);
    /// `SbFollowSys`
    pub const SB_FOLLOW_SYS: Key = Key::Numeric(75);
    /// `SbTopGap`
    pub const SB_TOP_GAP: Key = Key::Numeric(76);
    /// `SbMaxAvoid`
    pub const SB_MAX_AVOID: Key = Key::Numeric(77);
    /// `SbFloat`
    pub const SB_FLOAT: Key = Key::Numeric(78);
    /// `SbSideGap`
    pub const SB_SIDE_GAP: Key = Key::Numeric(79);
    /// `SbAutoHide`
    pub const SB_AUTO_HIDE: Key = Key::Numeric(80);
    /// `SepScale`
    pub const SEP_SCALE: Key = Key::Numeric(81);
    /// `MenuFrost`
    pub const MENU_FROST: Key = Key::Numeric(82);

    // Own keys, kept out of the sequence above: inserting one would shift
    // every later constant silently. New keys are appended at the end.
    /// `Smoke`
    pub const SMOKE: Key = Key::Numeric(83);
    /// `SmokeColor`
    pub const SMOKE_COLOR: Key = Key::Numeric(84);
    /// `SmokeColor2`
    pub const SMOKE_COLOR2: Key = Key::Numeric(85);
    /// `SmokeOpacity`
    pub const SMOKE_OPACITY: Key = Key::Numeric(86);
    /// `SmokeDensity`
    pub const SMOKE_DENSITY: Key = Key::Numeric(87);
    /// `SmokeSpeed`
    pub const SMOKE_SPEED: Key = Key::Numeric(88);
    /// `SmokeTone`
    pub const SMOKE_TONE: Key = Key::Numeric(89);
    /// `SmokeThick`
    pub const SMOKE_THICK: Key = Key::Numeric(90);
    /// `SmokeMouse`
    pub const SMOKE_MOUSE: Key = Key::Numeric(91);
    /// `SmokeReach`
    pub const SMOKE_REACH: Key = Key::Numeric(92);
    /// `SmokeClouds`
    pub const SMOKE_CLOUDS: Key = Key::Numeric(93);
    /// `PanelDismiss`
    pub const PANEL_DISMISS: Key = Key::Numeric(94);
    /// `UiScale`: settings window UI scale percent; 0 = follow system.
    pub const UI_SCALE: Key = Key::Numeric(95);
    /// `UiAccent`: UI accent color; -1 = follow the system accent.
    pub const UI_ACCENT: Key = Key::Numeric(96);
    /// `UiAccentDock`: sync the accent color to the dock.
    pub const UI_ACCENT_DOCK: Key = Key::Numeric(97);
    /// `FrameCap`: frame rate cap; 0 = unlimited.
    pub const FRAME_CAP: Key = Key::Numeric(98);
    /// `VSync`: align to the DWM refresh rate.
    pub const VSYNC: Key = Key::Numeric(99);
    /// `Msaa`: 0 = auto by window area, 1/2/4 = forced level.
    pub const MSAA: Key = Key::Numeric(100);
    /// `NetSecureDns`: verify system DNS over DoH during updates (default on).
    pub const NET_SECURE_DNS: Key = Key::Numeric(103);
    /// `NetMirrorAll`: wait for every mirror before picking one.
    pub const NET_MIRROR_ALL: Key = Key::Numeric(104);
    /// `HideDelay`: delay before hiding once the cursor leaves, in ms.
    pub const HIDE_DELAY: Key = Key::Numeric(105);
    /// `ShowDelay`: dwell time in the hot zone before showing again, in ms.
    pub const SHOW_DELAY: Key = Key::Numeric(106);
    /// `HideDelayMax`: hide delay while a foreground window is maximized, in ms.
    pub const HIDE_DELAY_MAX: Key = Key::Numeric(107);
    /// `ShowDelayMax`: show delay while a foreground window is maximized, in ms.
    pub const SHOW_DELAY_MAX: Key = Key::Numeric(108);
    /// `WidgetOpacity`: widget card opacity; 0 = follow the bar.
    pub const WIDGET_OPACITY: Key = Key::Numeric(109);
    /// `WidgetRadius`: widget card corner radius; 0 = follow the bar.
    pub const WIDGET_RADIUS: Key = Key::Numeric(110);
    /// `WidgetGap`: extra gap between widget strip members, in logical pixels.
    pub const WIDGET_GAP: Key = Key::Numeric(111);
    /// `WidgetBlur`: pop-up blur radius; 0 = follow the global `Blur`.
    pub const WIDGET_BLUR: Key = Key::Numeric(112);
    /// `PanelOpacity`: panel fill opacity; 0 = follow the frost.
    pub const PANEL_OPACITY: Key = Key::Numeric(113);
    /// `PanelOverlay`: panel overlay (haze) strength.
    pub const PANEL_OVERLAY: Key = Key::Numeric(114);
    /// `FrostIllusion`: experimental temporal reprojection blur; 0 = keep the
    /// plain Gaussian.
    pub const FROST_ILLUSION: Key = Key::Numeric(115);
    /// `UpdChannel`: 0 = stable channel, 1 = beta channel.
    pub const UPD_CHANNEL: Key = Key::Numeric(116);
    /// `UpdPrompt`: show a centered update dialog on opening settings.
    pub const UPD_PROMPT: Key = Key::Numeric(117);
    /// `UpdAuto`: download silently and replace on the next launch.
    pub const UPD_AUTO: Key = Key::Numeric(118);
    /// `PanelPos`: default placement for widget panels.
    pub const PANEL_POS: Key = Key::Numeric(119);
    /// `PanelPosOverride`: per-panel placement, two bits each.
    pub const PANEL_POS_OVERRIDE: Key = Key::Numeric(120);
    /// `PanelBg`: background material for widget panels.
    pub const PANEL_BG: Key = Key::Numeric(121);
    /// `PreloadPanels`: build the popup windows at startup instead of first click.
    pub const PRELOAD_PANELS: Key = Key::Numeric(122);
    /// `GlowStrength`: soft-light overlay strength in percent.
    pub const GLOW_STRENGTH: Key = Key::Numeric(123);
    /// `HostLink`: inject Host Link apps into the launchpad.
    pub const HOST_LINK_ENABLED: Key = Key::Numeric(124);
    /// `HostLinkAutoScan`: rescan manifests on every launchpad open.
    pub const HOST_LINK_AUTOSCAN: Key = Key::Numeric(125);
    /// `UpdInterval`: automatic check interval in hours; 0 = 24 h.
    pub const UPD_INTERVAL: Key = Key::Numeric(126);
    /// `UpdMirror`: 0 = benchmark, 1 = built-in mirrors only, 2 = direct.
    pub const UPD_MIRROR: Key = Key::Numeric(127);
    /// `NetProxy`: 0 = follow system, 1 = custom, 2 = direct.
    pub const NET_PROXY: Key = Key::Numeric(128);
    /// `GpuAccel`: 0 = CPU raster, one-shot frost, no smoke; 1 = GPU path.
    pub const GPU_ACCEL: Key = Key::Numeric(129);
    /// `RimStyle`: 0 = light, 1 = standard, 2 = thick, 3 = custom.
    pub const RIM_STYLE: Key = Key::Numeric(130);
    /// `RimWidth`: custom rim width in logical points.
    pub const RIM_WIDTH: Key = Key::Numeric(131);
    /// `RimBend`: custom outward UV bend in logical points.
    pub const RIM_BEND: Key = Key::Numeric(132);
    /// `RimDark`: custom dark-side gain as a percentage.
    pub const RIM_DARK: Key = Key::Numeric(133);
    /// `LabelStripExt`: hide a short file suffix in the hover name.
    pub const LABEL_STRIP_EXT: Key = Key::Numeric(134);
    /// `LabelFontSize`: hover name font size in logical points.
    pub const LABEL_FONT_SIZE: Key = Key::Numeric(135);
    /// `LabelCorner`: hover bubble corner radius in logical points.
    pub const LABEL_CORNER: Key = Key::Numeric(136);
    /// `LabelPad`: hover bubble horizontal padding in logical points.
    pub const LABEL_PAD: Key = Key::Numeric(137);
    /// `LabelMaxWidth`: hover name cap in logical points; 0 = unlimited.
    pub const LABEL_MAX_WIDTH: Key = Key::Numeric(138);
    /// `LabelOpacity`: hover bubble background opacity in percent.
    pub const LABEL_OPACITY: Key = Key::Numeric(139);
    /// `PreviewMode`: 0 = Windows thumbnails, 1 = window title list.
    pub const PREVIEW_MODE: Key = Key::Numeric(140);
    /// `PreviewDelay`: hover dwell before opening the preview, in milliseconds.
    pub const PREVIEW_DELAY: Key = Key::Numeric(141);
    /// `FrostMode`: 0 = own capture, 1 = redirection alpha, 2 = host backdrop.
    pub const FROST_MODE: Key = Key::Numeric(142);
    /// `FrostCapturePct`: capture resolution as a percent of the client area.
    pub const FROST_CAPTURE_PCT: Key = Key::Numeric(143);
    /// `FrostActiveMs`: capture interval while the desktop is changing.
    pub const FROST_ACTIVE_MS: Key = Key::Numeric(144);
    /// `FrostIdleMs`: first idle interval; doubles up to `FrostIdleMaxMs`.
    pub const FROST_IDLE_MS: Key = Key::Numeric(145);
    /// `FrostIdleMaxMs`: idle backoff ceiling.
    pub const FROST_IDLE_MAX_MS: Key = Key::Numeric(146);
    /// `FrostProbeMs`: cheap pixel-probe period.
    pub const FROST_PROBE_MS: Key = Key::Numeric(147);
    /// `FrostMinGapMs`: hard floor between two full captures.
    pub const FROST_MIN_GAP_MS: Key = Key::Numeric(148);
    /// `FrostForceMs`: forced capture interval when the probe sees nothing.
    pub const FROST_FORCE_MS: Key = Key::Numeric(149);

    /// `UiDanger`: weekend dates, solar terms and destructive actions.
    pub const UI_DANGER: Key = Key::Numeric(150);
    /// `UiSuccess`: the running indicator in a group panel.
    pub const UI_SUCCESS: Key = Key::Numeric(151);
    /// `WidgetTheme`: popup panel theme, independent of the bar.
    pub const WIDGET_THEME: Key = Key::Numeric(152);
    /// `TrayAppsLayout`: 0 = list, 1 = grid for taskbar app buttons.
    pub const TRAY_APPS_LAYOUT: Key = Key::Numeric(153);
    /// `TrayListRows`: visible list rows before scrolling; 0 = all.
    pub const TRAY_LIST_ROWS: Key = Key::Numeric(154);
    /// `TrayListOverflow`: 0 = scroll, 1 = another list column.
    pub const TRAY_LIST_OVERFLOW: Key = Key::Numeric(155);

    /// `FolderGrid`: default folder popup is a grid instead of a fan.
    pub const FOLDER_GRID: Key = Key::Numeric(156);
    /// `FolderHover`: open a folder popup after a short hover.
    pub const FOLDER_HOVER: Key = Key::Numeric(157);
    /// `GridOp`: folder grid panel opacity in percent.
    pub const GRID_OP: Key = Key::Numeric(158);
    /// `GridRad`: folder grid panel corner radius (logical pixels).
    pub const GRID_RAD: Key = Key::Numeric(159);
    /// `GridBlur`: folder grid blur factor in percent.
    pub const GRID_BLUR: Key = Key::Numeric(160);
    /// `WFillD`: widget fill colour in dark mode (`-1` follows the theme).
    pub const W_FILL_D: Key = Key::Numeric(161);
    /// `WFillL`: widget fill colour in light mode (`-1` follows the theme).
    pub const W_FILL_L: Key = Key::Numeric(162);
    /// `WOpOn`: let the widget strip use its own opacity.
    pub const W_OP_ON: Key = Key::Numeric(163);
    /// `WOp`: widget strip opacity in percent.
    pub const W_OP: Key = Key::Numeric(164);
    /// `WDockGap`: widget strip to bar gap in percent.
    pub const W_DOCK_GAP: Key = Key::Numeric(165);
    /// `DeskW`: show the return-to-desktop widget.
    pub const DESK_W: Key = Key::Numeric(166);
    /// `ImeW`: show the input-method widget.
    pub const IME_W: Key = Key::Numeric(167);
    /// `MenuOp`: context menu background opacity in percent.
    pub const MENU_OP: Key = Key::Numeric(168);
    /// `MenuBlur`: context menu blur factor in percent.
    pub const MENU_BLUR: Key = Key::Numeric(169);

    /// `UiAccentDockIcons`: apply the accent color to dock icons.
    pub const UI_ACCENT_DOCK_ICONS: Key = Key::Numeric(101);
    /// `UiAccentCcIcons`: apply the accent color to control center tile icons.
    pub const UI_ACCENT_CC_ICONS: Key = Key::Numeric(102);
}
