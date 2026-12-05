//! Dump the taskbar UI Automation tree to find where the tray icons live.
//!
//! Usage: cargo run -p nooksill-platform --example tray_tree -- [max_depth] [filter]
//!
//! Read-only: nothing is injected, patched or clicked. The filter keeps only
//! the lines whose name, class or automation id contains the given text.

use windows::core::PCWSTR;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTreeWalker,
    UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId,
    UIA_LocalizedControlTypePropertyId, UIA_NamePropertyId, UIA_ProcessIdPropertyId,
    UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

fn prop(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    // SAFETY: the property id is one of the string valued ids used here.
    unsafe { element.GetCurrentPropertyValue(id) }
        .map(|value| value.to_string())
        .unwrap_or_default()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let max_depth = args.get(1).and_then(|v| v.parse().ok()).unwrap_or(8_usize);
    let filter = args.get(2).cloned().unwrap_or_default();

    nooksill_platform::win::ensure_com();
    // SAFETY: COM is initialised and the automation object is process wide.
    let Ok(uia) =
        (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_ALL) })
    else {
        eprintln!("UIA unavailable");
        return;
    };
    // SAFETY: the class name is a static wide string.
    let Ok(taskbar) = (unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), PCWSTR::null()) })
    else {
        eprintln!("Shell_TrayWnd not found");
        return;
    };
    // SAFETY: the handle is a live taskbar window.
    let Ok(root) = (unsafe { uia.ElementFromHandle(taskbar) }) else {
        eprintln!("cannot reach the taskbar element");
        return;
    };
    let Ok(walker) = (unsafe { uia.ControlViewWalker() }) else {
        eprintln!("no control view walker");
        return;
    };
    let mut count = 0_usize;
    walk(&walker, &root, 0, max_depth, &filter, &mut count);
    println!("--- {count} elements ---");
}

fn walk(
    walker: &IUIAutomationTreeWalker,
    element: &IUIAutomationElement,
    depth: usize,
    max_depth: usize,
    filter: &str,
    count: &mut usize,
) {
    if depth > max_depth || *count > 600 {
        return;
    }
    let name = prop(element, UIA_NamePropertyId);
    let class = prop(element, UIA_ClassNamePropertyId);
    let id = prop(element, UIA_AutomationIdPropertyId);
    let kind = prop(element, UIA_LocalizedControlTypePropertyId);
    let pid = prop(element, UIA_ProcessIdPropertyId);
    let box_ = prop(element, UIA_BoundingRectanglePropertyId);
    *count += 1;
    let line = format!(
        "{}[{kind}] name={name:?} class={class:?} id={id:?} pid={pid} rect={box_}",
        "  ".repeat(depth)
    );
    if filter.is_empty() || line.contains(filter) || (!name.is_empty() && name.contains(filter)) {
        println!("{line}");
    }
    // SAFETY: the walker yields elements of the same automation tree; an Err
    // from the first child means the element has no children.
    let Ok(mut child) = (unsafe { walker.GetFirstChildElement(element) }) else {
        return;
    };
    loop {
        walk(walker, &child, depth + 1, max_depth, filter, count);
        // SAFETY: `child` is a valid element until the next sibling call.
        match unsafe { walker.GetNextSiblingElement(&child) } {
            Ok(next) => child = next,
            Err(_) => break,
        }
    }
}
