//! WPS 自绘另存为对话框（Qt，无子 HWND）：UIA 读写 + 面包屑末端取路径。
//!
//! 能力（2026-11-28 实测）：
//! - 云端模式：没有面包屑，文件名框写路径无效 → 先点侧边栏「此电脑」切本地模式；
//! - 本地模式：`ValuePattern` 写「目录 + 尾分隔符」+ 回车 = 导航，WPS 自己还原文件名；
//! - 读当前目录：点面包屑最后一段右侧空白 → `KcfdLocNavigationLineEdit` 里是全选路径，
//!   读完后**只按一次** Esc 退出编辑态（两次会关掉对话框）。

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::IUIAutomation;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, mouse_event, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, SetCursorPos, SetForegroundWindow};

use crate::dialog::{self, JumpOutcome};
use crate::uia;

const FILENAME_CLASS: &str = "kd::KDTextField";
const BREADCRUMB_CLASS: &str = "kd::KDBreadcrumbGroup";
const EDITOR_CLASS: &str = "KcfdLocNavigationLineEdit";
const NAV_LIST_CLASS: &str = "KcfdLocationListView";

/// 只认 WPS 的自绘另存为/打开对话框：Qt 窗口类 + 标题。
pub fn matches(hwnd: HWND) -> bool {
    if dialog::class_of(hwnd) != "Qt5QWindowIcon" {
        return false;
    }
    let mut buf = [0u16; 128];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    matches!(title.as_str(), "另存为" | "打开" | "保存" | "选择文件")
}

/// 读当前目录：先切本地模式，再点面包屑末端取路径输入框的值。
pub fn current_dir(uia: &IUIAutomation, dialog: HWND) -> Option<String> {
    let crumbs = uia::find_by_class(uia, dialog.0 as isize, BREADCRUMB_CLASS);
    if crumbs.is_none() && !switch_to_local(uia, dialog) {
        return None;
    }
    read_breadcrumb(uia, dialog)
}

/// 跳转：切本地模式 → 写路径 → 回车 → 读回确认。
pub fn jump(uia: &IUIAutomation, dialog: HWND, target: &str) -> JumpOutcome {
    if uia::find_by_class(uia, dialog.0 as isize, BREADCRUMB_CLASS).is_none()
        && !switch_to_local(uia, dialog)
    {
        return JumpOutcome::SendFail("WPS 仍在云端模式，无法跳转".into());
    }
    let Some(edit) = uia::find_by_class(uia, dialog.0 as isize, FILENAME_CLASS) else {
        return JumpOutcome::SendFail("WPS 文件名框未找到".into());
    };
    let original = uia::value_of(&edit).unwrap_or_default();
    let mut folder = target.to_string();
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    if !uia::set_value(&edit, &folder) {
        return JumpOutcome::SendFail("WPS 文件名框写入失败".into());
    }
    unsafe {
        let _ = SetForegroundWindow(dialog);
    }
    key(0x0D);
    std::thread::sleep(std::time::Duration::from_millis(700));

    let landed = read_breadcrumb(uia, dialog);
    if landed.as_deref().map(dialog::norm) == Some(dialog::norm(target)) {
        // WPS 自己会还原文件名；这里兜底写回一次（读不到原值时跳过）
        if !original.is_empty() {
            if let Some(edit) = uia::find_by_class(uia, dialog.0 as isize, FILENAME_CLASS) {
                let _ = uia::set_value(&edit, &original);
            }
        }
        JumpOutcome::Success
    } else if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(dialog)).as_bool() } {
        JumpOutcome::NotConsumed
    } else {
        JumpOutcome::DialogGone
    }
}

/// 云端模式 → 本地模式：点侧边栏可点条目（高 36px 的那几项，第 6 项是「此电脑」）。
fn switch_to_local(uia: &IUIAutomation, dialog: HWND) -> bool {
    let Some(list) = uia::find_by_class(uia, dialog.0 as isize, NAV_LIST_CLASS) else {
        return false;
    };
    let Some(rect) = uia::rect_of(&list) else { return false };
    // 侧边栏条目固定高度 36px；第 6 项（index 5）为「此电脑」（实测）
    let x = rect.left + 40;
    let y = rect.top + 5 * 36 + 18;
    click(x, y);
    std::thread::sleep(std::time::Duration::from_millis(800));
    uia::find_by_class(uia, dialog.0 as isize, BREADCRUMB_CLASS).is_some()
}

/// 点面包屑末端 → 读路径输入框 → 一次 Esc。
fn read_breadcrumb(uia: &IUIAutomation, dialog: HWND) -> Option<String> {
    let crumbs = uia::find_by_class(uia, dialog.0 as isize, BREADCRUMB_CLASS)?;
    let kids = uia::children(&crumbs, uia);
    let last = kids.last()?;
    let rect = uia::rect_of(last)?;
    click(rect.right + 12, (rect.top + rect.bottom) / 2);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let editor = uia::find_by_class(uia, dialog.0 as isize, EDITOR_CLASS)?;
    let value = uia::value_of(&editor);
    key(0x1B);
    std::thread::sleep(std::time::Duration::from_millis(150));
    value
}

fn click(x: i32, y: i32) {
    unsafe {
        let _ = SetCursorPos(x, y);
        mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
    }
}

fn key(vk: u16) {
    unsafe {
        keybd_event(vk as u8, 0, Default::default(), 0);
        keybd_event(vk as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

#[allow(dead_code)]
fn unused(_: PCWSTR) {}
