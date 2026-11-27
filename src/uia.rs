//! UIA 只用一件事：读控件的可访问名（地址栏 ToolbarWindow32 的 Name = 「地址: <路径>」）。
//! 写入路径不使用 UIA（DESIGN.md 5.3：ValuePattern 实测不支持，写入走 Win32 消息）。

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement};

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
