//! Layout contract and navigation behaviour: geometry, hints, filtering,
//! control alignment.

use egui_kittest::kittest::Queryable;
use nooksill_settings::{Command, NavGroup, NavItem, Page};

use super::common::{harness, new_harness};

// Layout contract: these assert where things are drawn, not config values.
// Screenshot regression needs wgpu, which this layer deliberately avoids, so
// rect assertions are the only guard for "nav left, content right, no overlap".

/// Navigation items are full-width and always left of the content area.
#[test]
fn 导航栏在左且整行可点() {
    let mut h = new_harness();
    // The appearance page now lives in the first tab of the Look group.
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    assert_eq!(h.state().ui.page, Page::Appearance);

    // Query by role: the page heading carries the same label, so a text
    // query would match two nodes.
    let nav = h.get_by_role_and_label(egui::Role::Tab, "外观").rect();
    // The slider itself (`Role::Slider`); a text query also hits the title.
    let content = h
        .get_by_role_and_label(egui::Role::Slider, "图标大小")
        .rect();
    assert!(
        nav.right() <= content.left(),
        "导航项与内容区重叠：nav.right={} content.left={}",
        nav.right(),
        content.left()
    );
    assert!(
        nav.width() >= 140.0,
        "导航项应撑满整行（文字宽度只有几十像素），实得 {}",
        nav.width()
    );
}

/// With a title bar already drawn by the shell, the columns must not cover it.
#[test]
fn 有标题栏时两列不会盖住标题() {
    let mut h = harness(true);
    h.run();

    let title = h.get_by_label("NookSill").rect();
    let nav = h.get_by_role_and_label(egui::Role::Tab, "常规").rect();
    assert!(
        nav.top() >= title.bottom() - 1.0,
        "导航栏盖住了标题：nav.top={} title.bottom={}",
        nav.top(),
        title.bottom()
    );
}

/// Row notes take no layout space: they live in the dot after the title and
/// expand into a floating bubble on click.
#[test]
fn 描述收进感叹号气泡() {
    let mut h = new_harness();
    h.run();

    // The note is not laid out by default; it is only bubble content.
    assert_eq!(
        h.query_all_by_label("防止误拖动、误移除图标").count(),
        0,
        "说明文字不该再排版出来"
    );

    // The dot exists and its accessible name starts with the hint prefix.
    let hint = h.get_by_role_and_label(egui::Role::Button, "说明：防止误拖动、误移除图标");
    hint.click();
    h.run();

    // After the click the bubble is open and the note is visible.
    assert!(
        h.query_all_by_label("防止误拖动、误移除图标").count() >= 1,
        "点击感叹号后应展开说明气泡"
    );
}

/// Clicking outside closes the bubble, pinned or not.
#[test]
fn 点击气泡外收起() {
    let mut h = new_harness();
    h.run();

    h.get_by_role_and_label(egui::Role::Button, "说明：防止误拖动、误移除图标")
        .click();
    h.run();
    assert!(
        h.query_all_by_label("防止误拖动、误移除图标").count() >= 1,
        "前置：气泡应已展开"
    );

    // Click an unrelated navigation row; the click still lands.
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();

    assert_eq!(
        h.query_all_by_label("防止误拖动、误移除图标").count(),
        0,
        "点气泡外应收起"
    );
}

/// Clicking an item above the current one must land on that page.
///
/// Regression: switching mutates `state.page` mid-loop, so the "is the old page
/// visible" check followed iteration order and the auto-jump reset the page.
/// Only upward switches triggered it.
#[test]
fn 点击上一项不会跳回第一页() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Effect; // item 7
    h.run();

    h.get_by_role_and_label(egui::Role::Tab, "外观").click(); // item 2
    h.run();

    assert_eq!(
        h.state().ui.page,
        Page::Appearance,
        "点当前项之上的项应停在所点页，而不是跳回常规"
    );
}

/// With a filter active, a click on a non-first match must beat the auto-jump.
#[test]
fn 过滤态点击优先于自动跳页() {
    let mut h = new_harness();
    h.state_mut().ui.nav_filter = "图".to_owned(); // matches two groups via their tabs
    h.run();
    // A search that only matches groups must not open one by itself.
    assert!(h.state().ui.sub.is_none());

    h.get_by_role_and_label(egui::Role::Tab, "内容与图标库")
        .click();
    h.run();
    assert_eq!(h.state().ui.sub, Some(NavGroup::Content));
    assert_eq!(
        h.state().ui.page,
        Page::Library,
        "点击的分组必须落到匹配的子标签，不能被自动跳页盖掉"
    );
}

/// Search shows only matching labels, and a filtered-out current page jumps to
/// the first matching plain page.
#[test]
fn 搜索过滤导航并自动切页() {
    let mut h = new_harness();
    h.state_mut().ui.nav_filter = "关于".to_owned();
    h.run();

    assert_eq!(
        h.state().ui.page,
        Page::About,
        "常规页已被过滤，应自动跳到唯一匹配的一级页"
    );
    assert_eq!(h.state().ui.nav_filter, "关于", "过滤词要一直留在输入框里");

    // Clearing the filter does not move back; the page stays on About.
    h.state_mut().ui.nav_filter = String::new();
    h.run();
    assert_eq!(h.state().ui.page, Page::About);
}

/// Opening a group turns the sidebar into its tabs; the bottom back row
/// restores the primary column and the page it came from.
#[test]
fn 二级导航的返回按钮回到一级() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    assert_eq!(h.state().ui.sub, Some(NavGroup::Look));
    assert_eq!(h.state().ui.page, Page::Appearance);
    // The group name moved to the window title bar; the column must not
    // repeat it as a small caption above the tabs.
    assert_eq!(h.query_all_by_label("外观与质感").count(), 0);

    h.get_by_role_and_label(egui::Role::Tab, "效果").click();
    h.run();
    assert_eq!(h.state().ui.page, Page::Effect);

    h.get_by_role_and_label(egui::Role::Button, "< 返回")
        .click();
    h.run();
    assert!(h.state().ui.sub.is_none(), "返回后应是一级导航");
    assert_eq!(
        h.state().ui.primary,
        NavItem::Group(NavGroup::Look),
        "返回后一级高亮应留在进入的组，而不是常规"
    );
    assert_eq!(h.state().ui.page, Page::Effect, "内容保持在当前标签");
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感");
}

/// Back-navigation highlights the group that was open, for every group.
#[test]
fn 从任意组返回都高亮该组() {
    for group in NavGroup::ALL {
        let mut h = new_harness();
        h.get_by_role_and_label(egui::Role::Tab, group.label())
            .click();
        h.run();
        assert_eq!(h.state().ui.sub, Some(group));

        h.get_by_role_and_label(egui::Role::Button, "< 返回")
            .click();
        h.run();
        assert!(h.state().ui.sub.is_none());
        assert_eq!(
            h.state().ui.primary,
            NavItem::Group(group),
            "{group:?} 返回后高亮应留在自身"
        );
        assert!(
            h.state().ui.primary.owns(h.state().ui.page),
            "高亮项必须拥有当前内容页"
        );
    }
}

/// A soft-light field on the surfaces must not remove or displace any row.
#[test]
fn 柔光场不影响导航点击() {
    let mut h = new_harness();
    h.state_mut().ui.glow = Some(nooksill_settings::glow::Field::ambient());
    h.run();
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    assert_eq!(h.state().ui.sub, Some(NavGroup::Look));
}

/// Switching tabs must start a slide, not jump: the pill's start and target
/// differ until the 160 ms ease-out finishes.
#[test]
fn 切换标签会启动滑动指示块() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    h.get_by_role_and_label(egui::Role::Tab, "效果").click();
    h.run();

    let pill = h.state().ui.nav_pill.expect("a pill follows the selection");
    assert_ne!(pill.from, pill.to, "a new target must start a slide");
    assert_eq!(
        pill.to.width(),
        pill.from.width(),
        "the pill only slides vertically"
    );
}

/// Escape steps back a level; it must not be a close shortcut.
#[test]
fn esc_返回上一级而不是关窗() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    assert_eq!(h.state().ui.sub, Some(NavGroup::Look));

    h.input_mut().events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    });
    h.run();

    assert!(h.state().ui.sub.is_none(), "Esc 应返回一级");
    assert_eq!(
        h.state().ui.primary,
        NavItem::Group(NavGroup::Look),
        "Esc 返回后高亮应留在进入的组"
    );
}

/// The live preview belongs to Look tabs only; Behaviour tabs keep their
/// controls without a sketch that cannot show timing or widget changes.
#[test]
fn 预览只在外观组且内容可见() {
    let mut h = new_harness();
    for (tab, label, group, preview) in [
        (Page::Appearance, "图标大小", NavGroup::Look, true),
        (
            Page::Position,
            "Dock 位置（居中）",
            NavGroup::Behaviour,
            false,
        ),
        (Page::Effect, "环境烟雾", NavGroup::Look, true),
        (Page::Extras, "时钟显示内容", NavGroup::Behaviour, true),
    ] {
        h.state_mut().ui.page = tab;
        h.run();
        assert_eq!(h.state().ui.sub, Some(group));
        assert!(
            h.query_all_by_label(label).count() >= 1,
            "{tab:?} 的控件应仍在"
        );
        // The caption is gone; presence is visible as the first control being
        // pushed below the preview canvas instead of sitting under the header.
        let top = h.get_by_label(label).rect().top();
        if preview {
            assert!(top > 200.0, "{tab:?} 应显示预览并把控件下推，top={top}");
        } else {
            assert!(top < 200.0, "{tab:?} 不应显示预览，top={top}");
        }
    }
}

/// Autostart uses the same pill switch (`Role::Switch`) as config keys, and
/// toggling it only queues a command: the registry is written by the host.
#[test]
fn 自启动开关与配置开关统一() {
    let mut h = new_harness(); // opens on the general page
    h.run();
    let before = h.state().ui.auto_start;
    let (right, other_right) = {
        let a = h
            .get_by_role_and_label(egui::Role::Switch, "开机自启动")
            .rect();
        let b = h
            .get_by_role_and_label(egui::Role::Switch, "锁定 Dock 布局")
            .rect();
        (a.right(), b.right())
    };
    assert!(
        (right - other_right).abs() < 1.0,
        "自启动开关右边缘 {right} 应与其它开关 {other_right} 对齐"
    );

    h.get_by_role_and_label(egui::Role::Switch, "开机自启动")
        .click();
    h.run();
    assert_eq!(h.state().ui.auto_start, !before);
    assert_eq!(
        h.state().commands.last(),
        Some(&Command::ToggleAutostart(!before))
    );
}

/// Switches and combos must share a right edge; the widget card on the extras
/// page holds both and is where a mismatch shows up.
#[test]
fn 控件右边缘对齐() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Extras;
    h.run();

    let toggle = h
        .get_by_role_and_label(egui::Role::Switch, "控制中心")
        .rect();
    let combo = h
        .get_by_role_and_label(egui::Role::ComboBox, "组件位置")
        .rect();
    assert!(
        (toggle.right() - combo.right()).abs() < 1.0,
        "开关右边缘 {} 与下拉右边缘 {} 没对齐",
        toggle.right(),
        combo.right()
    );
}

/// A settings edit is the explicit signal to unfold a preview the user
/// scrolled away; folding itself is driven by the scroll offset.
#[test]
fn 设置操作会展开折叠的预览() {
    let mut h = new_harness();
    h.state_mut().ui.page = Page::Appearance;
    h.run(); // let the page settle before folding
    h.state_mut().ui.preview_folded = true;
    h.run();
    assert!(h.state().ui.preview_folded);

    h.get_by_label("来源").click();
    h.run();
    assert!(!h.state().ui.preview_folded, "改设置后应重新展开预览");
}

/// Content search surfaces a control that is not a navigation label, and the
/// result row restores the owning group and tab strip on click.
#[test]
fn 搜索能找到非导航文案并跳到对应页() {
    let mut h = new_harness();
    h.state_mut().ui.nav_filter = "倒影".to_owned();
    h.run();
    h.get_by_role_and_label(egui::Role::Tab, "图标倒影").click();
    h.run();

    assert_eq!(h.state().ui.page, Page::Effect);
    assert_eq!(h.state().ui.sub, Some(NavGroup::Look));
    assert_eq!(
        h.query_all_by_label("倒影大小").count(),
        1,
        "跳转后应能看到该页的控件"
    );
}

fn press_key(h: &mut egui_kittest::Harness<'_, super::common::St>, key: egui::Key) {
    let event = |pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    // Press and release in one batch: the harness runs several frames per
    // `run()`, and a held key would otherwise repeat the navigation.
    h.input_mut().events.push(event(true));
    h.input_mut().events.push(event(false));
    h.run();
}

/// Tab reaches the self-drawn nav rows; arrows move focus and Enter activates.
#[test]
fn 方向键与回车可以操作导航() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "关于").click();
    h.run();
    assert_eq!(h.state().ui.page, Page::About);
    assert_eq!(
        h.state().ui.nav_cursor,
        None,
        "鼠标点击不应留下键盘光标描边"
    );

    press_key(&mut h, egui::Key::ArrowDown);
    assert_eq!(h.state().ui.nav_cursor, Some(0));
    press_key(&mut h, egui::Key::Enter);
    assert_eq!(h.state().ui.nav_cursor, None);
    // About is the last primary row; Down wraps to the Look group.
    assert_eq!(h.state().ui.sub, Some(NavGroup::Look));
    assert_eq!(h.state().ui.page, Page::Appearance);
}

/// Inside a group, arrows walk tabs plus the back row; Left returns to the
/// primary column without a pointer.
#[test]
fn 分组内方向键切换标签与返回() {
    let mut h = new_harness();
    h.get_by_role_and_label(egui::Role::Tab, "外观与质感")
        .click();
    h.run();
    h.get_by_role_and_label(egui::Role::Tab, "效果").click();
    h.run();
    assert_eq!(h.state().ui.page, Page::Effect);

    press_key(&mut h, egui::Key::ArrowDown);
    press_key(&mut h, egui::Key::Enter);
    assert_eq!(h.state().ui.page, Page::Icons);

    press_key(&mut h, egui::Key::ArrowLeft);
    assert_eq!(h.state().ui.sub, None, "左方向键应返回一级导航");
}

/// A theme switch restores egui's default style; labels must stay read-only
/// across frames, while `TextEdit` keeps its own selection.
#[test]
fn 主题切换后文案仍不可选中() {
    let mut h = new_harness();
    h.run();
    h.ctx.set_theme(egui::Theme::Light);
    h.run();
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let style = h.ctx.style_of(theme);
        assert!(
            !style.interaction.selectable_labels,
            "{theme:?}: 标签不应可选中"
        );
        assert!(
            !style.interaction.multi_widget_text_select,
            "{theme:?}: 跨控件拖选应关闭"
        );
    }
}
