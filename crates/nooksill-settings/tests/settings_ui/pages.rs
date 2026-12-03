//! Per-page rendering and config writes: the control exists, a click lands.

use egui::{Event, Key as EKey, Modifiers};
use egui_kittest::kittest::Queryable;
use nooksill_core::config::{BgMode, Key};
use nooksill_settings::{Command, Page};

use super::common::new_harness;

#[test]
fn 点击开关会写入配置() {
    let mut h = new_harness();
    assert!(!h.state().cfg.lock, "默认不锁定");

    h.get_by_label("锁定 Dock 布局").click();
    h.run();

    assert!(h.state().cfg.lock, "点击后应当锁定");
}

#[test]
fn 资源监视器行可勾选与排序() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extras;
    h.run();
    assert_eq!(
        h.state().ui.page,
        Page::Extras,
        "page={:?}",
        h.state().ui.page
    );
    assert_eq!(h.state().cfg.res_order, "", "默认走内置顺序，不写 ini");

    h.get_by_role_and_label(egui::Role::Switch, "网络")
        .scroll_to_me();
    // The Extras preview pushes the resource rows down; let the fold and the
    // scroll offset settle before clicking a node queried from the tree.
    h.run();
    h.run();
    h.get_by_role_and_label(egui::Role::Switch, "网络").click();
    h.run();
    let hidden = h.state().cfg.res_order.clone();
    assert!(
        !hidden.is_empty() && !hidden.split(',').any(|k| k == "net"),
        "hidden={hidden:?}"
    );

    // CPU is the first visible row, so it has no up-arrow; the first arrow in
    // the tree belongs to GPU and swaps it with CPU.
    let ups: Vec<_> = h.query_all_by_label("↑").collect();
    assert_eq!(ups.len(), 5, "no arrow for the first row");
    ups[0].click();
    h.run();
    let order = h.state().cfg.res_order.clone();
    assert_eq!(
        order.split(',').next(),
        Some("gpu"),
        "排序应写回配置: {order}"
    );
}

#[test]
fn 页面切换后能看到该页控件() {
    let mut h = new_harness();
    // Only the appearance page has this slider, so it proves the switch.
    assert_eq!(h.query_all_by_label("图标大小").count(), 0);

    // Appearance is the first tab of the Look group.
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    assert_eq!(h.state().ui.page, Page::Appearance);
    // Both the slider and its label match, hence the `all` query.
    assert!(
        h.query_all_by_label("图标大小").count() >= 1,
        "外观页应出现尺寸滑杆"
    );
}

#[test]
fn 名称标签页提供后缀与字号控制() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Icons;
    h.run();
    for label in [
        "隐藏文件扩展名",
        "字体大小",
        "名称内边距",
        "名称圆角",
        "名称最大宽度",
        "名称背景不透明度",
    ] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "缺控件：{label}");
    }
    assert_eq!(h.state().cfg.get_i32(Key::LABEL_STRIP_EXT), 1);

    h.get_by_label("隐藏文件扩展名").click();
    h.run();
    assert_eq!(h.state().cfg.get_i32(Key::LABEL_STRIP_EXT), 0);
}

#[test]
fn 交互页提供窗口预览模式设置() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Interaction;
    h.run();
    for label in ["悬停运行中应用显示窗口预览", "窗口预览方式", "预览延迟"] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "缺控件：{label}");
    }
    assert_eq!(h.state().cfg.get_i32(Key::PREVIEW_MODE), 0);
    assert!(h.state().cfg.preview);
}

#[test]
fn 性能页不再重复磨砂开关() {
    let mut h = new_harness();
    // Performance now lives under the System group, not a primary row.
    h.state_mut().ui.page = Page::Performance;
    h.run();
    // The material is chosen once, on the appearance page; a second switch
    // here used to write the same `BgMode` key and could disagree with it.
    assert_eq!(h.query_all_by_label("磨砂玻璃背景").count(), 0);
    assert_eq!(h.state().cfg.bg_mode, BgMode::Frost);
}

/// The clock and the context-menu switches belong to Extras and Interaction;
/// a second copy on the performance page could disagree with the first one.
#[test]
fn 性能页不再重复时钟倒影与右键菜单开关() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Performance;
    h.run();
    for label in [
        "日期显示周几",
        "时间显示秒数",
        "时钟显示内容",
        "日期格式",
        "图标倒影",
        "点击运行中的应用 = 最小化 / 恢复",
        "右键菜单显示开机自启开关",
        "右键菜单显示速记开关",
        "空白处右键显示新建项",
    ] {
        assert_eq!(
            h.query_all_by_label(label).count(),
            0,
            "性能页不应出现：{label}"
        );
    }
}

/// The clock details follow their switch on the Extras page, and all four
/// context-menu switches live in one card on the Interaction page.
#[test]
fn 时钟细节归扩展页右键菜单归交互页() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extras;
    h.run();
    for label in ["时钟显示内容", "日期格式", "日期显示周几", "时间显示秒数"]
    {
        assert_eq!(h.query_all_by_label(label).count(), 1, "扩展页缺：{label}");
    }

    h.state_mut().ui.page = Page::Interaction;
    h.run();
    assert_eq!(
        h.query_all_by_label("右键菜单").count(),
        1,
        "交互页应有一张右键菜单卡"
    );
    for label in [
        "点击运行中的应用 = 最小化 / 恢复",
        "右键菜单显示开机自启开关",
        "右键菜单显示速记开关",
        "空白处右键显示新建项",
    ] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "交互页缺：{label}");
    }
    // The switch still writes its key from the new home.
    assert_eq!(h.state().cfg.get_i32(Key::MN_AUTO), 1);
    h.get_by_label("右键菜单显示开机自启开关").scroll_to_me();
    h.run();
    h.get_by_label("右键菜单显示开机自启开关").click();
    h.run();
    assert_eq!(h.state().cfg.get_i32(Key::MN_AUTO), 0, "点击后应关闭");
}

#[test]
fn 重置按钮产出命令而不是直接改配置() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "内容与图标库")
        .click();
    h.run();
    h.get_by_role_and_label(egui::Role::Tab, "添加").click();
    h.run();

    h.get_by_label("恢复默认设置").click();
    h.run();

    assert_eq!(h.state().commands.last(), Some(&Command::ResetDefaults));
    // No side effects: the config changes only after the host runs the command.
    assert!(!h.state().cfg.lock);
}

#[test]
fn 每一页都能渲染且不崩溃() {
    let mut h = new_harness();
    for page in Page::ALL {
        h.state_mut().ui.page = page;
        h.run();
    }
}

/// Both note entry points: the add page adds an item, extras opens the panel.
#[test]
fn 速记入口产出命令() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Add;
    h.run();
    h.get_by_label("添加速记").click();
    h.run();
    assert!(
        h.state()
            .commands
            .iter()
            .any(|c| matches!(c, Command::AddNote)),
        "应当产出 AddNote"
    );

    h.state_mut().ui.page = Page::Extras;
    h.run();
    h.get_by_label("打开速记…").click();
    h.run();
    assert!(
        h.state()
            .commands
            .iter()
            .any(|c| matches!(c, Command::OpenNotes)),
        "应当产出 OpenNotes"
    );
}

/// Frost knobs stay on Appearance; widget card sliders moved to Widgets.
#[test]
fn 磨砂参数集中在外观页卡片参数集中在组件页() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Appearance;
    h.run();
    // One frost card owns material, blur, glow and the popup tint; the card
    // card only keeps the plate geometry. No control may appear twice.
    for label in [
        "磨砂模糊强度",
        "磨砂柔光",
        "弹出面板不透明度",
        "弹出面板叠加层",
    ] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "缺滑条：{label}");
    }
    assert_eq!(
        h.query_all_by_label("背景材质").count(),
        1,
        "材质下拉是唯一的磨砂入口"
    );
    h.state_mut().ui.page = Page::Extras;
    h.run();
    for label in ["卡片不透明度", "卡片圆角", "条带成员间距"] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "组件页缺：{label}");
    }
    assert_eq!(
        h.state().cfg.get_i32(Key::WIDGET_OPACITY),
        0,
        "默认跟随栏体"
    );
    assert_eq!(h.state().cfg.get_i32(Key::WIDGET_RADIUS), 0, "默认跟随栏体");
    assert_eq!(
        h.state().cfg.get_i32(Key::WIDGET_GAP),
        6,
        "默认与旧硬编码一致"
    );
    assert_eq!(
        h.state().cfg.get_i32(Key::WIDGET_BLUR),
        0,
        "默认跟随全局 Blur"
    );
    assert_eq!(
        h.state().cfg.get_i32(Key::PANEL_OPACITY),
        0,
        "默认跟随毛玻璃"
    );
    assert_eq!(h.state().cfg.get_i32(Key::PANEL_OVERLAY), 28);
}

/// The host backdrop owns the blur, so every knob it overrides must disappear
/// rather than sit there moving without effect.
#[test]
fn 系统背景模式隐藏失效的磨砂与抓屏设置() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Appearance;
    h.run();
    // Capture mode: the material knobs and the cadence card are both live.
    for label in ["磨砂模糊强度", "磨砂柔光", "玻璃边缘"] {
        assert_eq!(
            h.query_all_by_label(label).count(),
            1,
            "抓屏模式缺：{label}"
        );
    }
    h.state_mut().ui.page = Page::Performance;
    h.run();
    assert_eq!(h.query_all_by_label("抓屏分辨率").count(), 1);
    assert_eq!(h.query_all_by_label("探针间隔").count(), 1);

    h.state_mut().cfg.apply_i32(Key::FROST_MODE, 2);
    h.state_mut().ui.page = Page::Appearance;
    h.run();
    for label in ["磨砂模糊强度", "磨砂柔光", "玻璃边缘"] {
        assert_eq!(h.query_all_by_label(label).count(), 0, "应隐藏：{label}");
    }
    // The mode picker itself must survive, or the choice is a one-way door.
    assert_eq!(h.query_all_by_label("磨砂实现").count(), 1);
    h.state_mut().ui.page = Page::Performance;
    h.run();
    for label in ["抓屏分辨率", "活跃间隔", "空闲间隔", "探针间隔"] {
        assert_eq!(h.query_all_by_label(label).count(), 0, "应隐藏：{label}");
    }
}

/// The semantic colours are editable, and changing one must not move the other
/// or the accent: they carry meaning that the user's hue must not overwrite.
#[test]
fn 语义色可独立于主题色编辑() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Appearance;
    h.run();
    for label in ["警示颜色", "运行颜色"] {
        assert_eq!(h.query_all_by_label(label).count(), 1, "缺行：{label}");
    }
    let before_success = h.state().cfg.get_i32(Key::UI_SUCCESS);
    let before_accent = h.state().cfg.get_i32(Key::UI_ACCENT);
    h.state_mut().cfg.apply_i32(Key::UI_DANGER, 0x00FF_8800);
    h.run();
    assert_eq!(h.state().cfg.get_i32(Key::UI_DANGER), 0x00FF_8800);
    assert_eq!(h.state().cfg.get_i32(Key::UI_SUCCESS), before_success);
    assert_eq!(h.state().cfg.get_i32(Key::UI_ACCENT), before_accent);
}

/// All four delay sliders render on the interaction page. Two scenarios, each
/// with a pair of same-named labels on different cards. Always visible mode
/// never hides, so the cards only exist in the auto-hide modes.
#[test]
fn 交互页显示隐藏灵敏度四条滑条() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Interaction;
    h.run();
    // Default is Always visible: the reveal delays would move nothing.
    assert_eq!(h.query_all_by_label("移开光标后收起延迟").count(), 0);

    h.state_mut().cfg.apply_i32(Key::Mode, 1);
    h.run();

    // Each same-named label appears once per card.
    assert_eq!(h.query_all_by_label("移开光标后收起延迟").count(), 2);
    assert_eq!(h.query_all_by_label("隐藏时唤醒显示延迟").count(), 2);
    // Defaults: 450/180 normally, 900/400 while maximized.
    assert_eq!(h.state().cfg.get_i32(Key::HIDE_DELAY), 450);
    assert_eq!(h.state().cfg.get_i32(Key::SHOW_DELAY), 180);
    assert_eq!(h.state().cfg.get_i32(Key::HIDE_DELAY_MAX), 900);
    assert_eq!(h.state().cfg.get_i32(Key::SHOW_DELAY_MAX), 400);
}

#[test]
fn 两个热键输入框按配置初始化() {
    let mut h = new_harness();
    h.run();
    assert_eq!(
        h.state().ui.hotkey_toggle_input,
        h.state().cfg.hotkey_combo.display()
    );
    assert_eq!(
        h.state().ui.hotkey_launchpad_input,
        h.state().cfg.hotkey_launchpad.display()
    );
    assert_eq!(h.state().ui.hotkey_toggle_input, "Ctrl+Alt+D");
    assert!(!h.state().ui.hotkey_error);
    assert!(!h.state().ui.hotkey_launchpad_error);
    h.get_by_role_and_label(egui::Role::TextInput, "切换快捷键");
    h.get_by_role_and_label(egui::Role::TextInput, "起动台热键");
}

#[test]
fn 起动台热键可编辑并写回配置() {
    let mut h = new_harness();
    h.run();
    h.get_by_role_and_label(egui::Role::TextInput, "起动台热键")
        .click();
    h.run();
    h.input_mut().events.push(Event::Key {
        key: EKey::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    h.input_mut()
        .events
        .push(Event::Text("Ctrl+Alt+L".to_owned()));
    h.run();
    assert_eq!(h.state().cfg.hotkey_launchpad.display(), "Ctrl+Alt+L");
    assert_eq!(h.state().ui.hotkey_launchpad_input, "Ctrl+Alt+L");
    assert!(!h.state().ui.hotkey_launchpad_error);
}

#[test]
fn 托盘组件开关写回配置() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extras;
    h.run();
    assert_eq!(h.state().cfg.get_i32(Key::TRAY_W), 1, "默认显示");

    h.get_by_label("系统托盘组件").click();
    h.run();

    assert_eq!(h.state().cfg.get_i32(Key::TRAY_W), 0, "点击后应当隐藏");
}

#[test]
fn 扩展页开关与命令写回() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extensions;
    h.run();

    assert_eq!(h.state().cfg.get_i32(Key::HOST_LINK_ENABLED), 1, "默认启用");
    h.get_by_label("启用扩展").click();
    h.run();
    assert_eq!(
        h.state().cfg.get_i32(Key::HOST_LINK_ENABLED),
        0,
        "点击后应关闭"
    );

    h.get_by_label("立即重新扫描").click();
    h.run();
    assert_eq!(h.state().commands.last(), Some(&Command::HostLinkRescan));
}

#[test]
fn 已支持扩展显示项目链接() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extensions;
    h.run();

    h.get_by_label("ModularClipboard").click();
    h.run();

    assert_eq!(
        h.state().commands.last(),
        Some(&Command::OpenUrl(
            "https://github.com/MCheng404/ModularClipboard"
        ))
    );
}

#[test]
fn 扩展页可添加到工具栏() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extensions;
    h.state_mut()
        .ui
        .extensions
        .push(nooksill_settings::ExtensionRow {
            id: "com.example.clip".to_owned(),
            name: "Clipboard".to_owned(),
            exe: r"C:\clip.exe".to_owned(),
            ready: true,
            detail: "ready".to_owned(),
        });
    h.run();

    h.get_by_label("添加到 Dock 栏").click();
    h.run();

    assert!(matches!(
        h.state().commands.last(),
        Some(Command::HostLinkAddToDock { .. })
    ));
}

#[test]
fn 插件列表可重新扫描() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extensions;
    h.run();

    h.get_by_label("重新扫描插件").click();
    h.run();

    assert_eq!(h.state().commands.last(), Some(&Command::PluginRescan));
}

/// Reflection is a bar effect, widget look belongs to the widget page. Each
/// setting now has exactly one home after the Extras -> Widgets rename.
#[test]
fn 倒影归效果组件外观归组件() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Effect;
    h.run();
    for label in [
        "倒影",
        "图标倒影",
        "倒影大小",
        "倒影与 Dock 的距离",
        "倒影不透明度",
    ] {
        assert!(
            h.query_all_by_label(label).count() >= 1,
            "效果页缺：{label}"
        );
    }

    h.state_mut().ui.page = Page::Extras;
    h.run();
    for label in ["倒影大小", "倒影与 Dock 的距离", "倒影不透明度"] {
        assert_eq!(
            h.query_all_by_label(label).count(),
            0,
            "组件页不应出现：{label}"
        );
    }
    assert!(
        h.query_all_by_label("组件外观").count() >= 1,
        "组件外观应在组件页"
    );
}

/// The page subtitle is the header's job; a card must not repeat it and push
/// its controls below the fold for no new information.
#[test]
fn 卡片不重复页面副标题() {
    let mut h = new_harness();
    for page in Page::ALL {
        h.state_mut().ui.page = page;
        h.run();
        let subtitle = page.subtitle();
        assert!(
            !subtitle.is_empty(),
            "{page:?} missing subtitle in the header"
        );
        assert_eq!(
            h.query_all_by_label(subtitle).count(),
            1,
            "{page:?} 副标题在卡片里重复"
        );
    }
}
