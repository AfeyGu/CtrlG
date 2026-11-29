//! UIA 两件事：读可访问名（地址栏 `Name = 「地址: <路径>」`），以及给 Qt 自绘对话框
//! 提供「按类名找元素 / 读值 / 写值 / 取矩形」——那类控件没有 HWND，Win32 消息够不着。

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
    TreeScope_Descendants, UIA_ValuePatternId,
};

pub fn init() -> Option<IUIAutomation> {
    unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() }
}

/// 读指定窗口的 UIA Name（走 MSAA 桥，地址栏工具栏即由它暴露）。
pub fn element_name(uia: &IUIAutomation, hwnd: isize) -> Option<String> {
    unsafe {
        let el: IUIAutomationElement = uia.ElementFromHandle(HWND(hwnd as *mut _)).ok()?;
        let name = el.CurrentName().ok()?;
        Some(name.to_string())
    }
}

/// 在窗口下按类名找第一个元素（深度优先，最多 8 层）。
pub fn find_by_class(
    uia: &IUIAutomation,
    hwnd: isize,
    class: &str,
) -> Option<IUIAutomationElement> {
    unsafe {
        let root: IUIAutomationElement = uia.ElementFromHandle(HWND(hwnd as *mut _)).ok()?;
        let all: Vec<IUIAutomationElement> = {
            let cond = uia.CreateTrueCondition().ok()?;
            let found = root.FindAll(TreeScope_Descendants, &cond).ok()?;
            (0..found.Length().unwrap_or(0))
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        };
        all.into_iter()
            .find(|el| el.CurrentClassName().map(|c| c.to_string()).as_deref() == Ok(class))
            .or(None)
    }
}

/// 读控件的 `ValuePattern.Value`。
pub fn value_of(el: &IUIAutomationElement) -> Option<String> {
    unsafe {
        let pattern = el
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?;
        Some(pattern.CurrentValue().ok()?.to_string())
    }
}

/// 用 `ValuePattern.SetValue` 写值（Qt 自绘输入框走这条）。
pub fn set_value(el: &IUIAutomationElement, text: &str) -> bool {
    unsafe {
        let Ok(pattern) = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
        else {
            return false;
        };
        let value = windows::core::BSTR::from(text);
        pattern.SetValue(&value).is_ok()
    }
}

/// 元素的屏幕矩形（点击锚点用）。
pub fn rect_of(el: &IUIAutomationElement) -> Option<windows::Win32::Foundation::RECT> {
    unsafe { el.CurrentBoundingRectangle().ok() }
}

/// 子元素列表（面包屑的分段就是它的子元素）。
pub fn children(el: &IUIAutomationElement, uia: &IUIAutomation) -> Vec<IUIAutomationElement> {
    unsafe {
        let Ok(cond) = uia.CreateTrueCondition() else {
            return Vec::new();
        };
        let Ok(found) = el.FindAll(windows::Win32::UI::Accessibility::TreeScope_Children, &cond)
        else {
            return Vec::new();
        };
        (0..found.Length().unwrap_or(0))
            .filter_map(|i| found.GetElement(i).ok())
            .collect()
    }
}

/// 在屏幕坐标点一下（通用动作，任何自绘界面都可能用到）。
pub fn click(x: i32, y: i32) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        mouse_event, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    };
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y);
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    }
}

/// 按一次键（通用动作）。
pub fn key(vk: u16) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
    unsafe {
        keybd_event(vk as u8, 0, Default::default(), 0);
        keybd_event(vk as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}
