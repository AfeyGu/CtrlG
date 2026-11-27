//! L2 交互层（最小版）：无边框、不抢焦点、置顶的原生 ListView 浮层。
//! 出现：对话框下缘外 8DIP 居中，下方放不下翻上方；跟随对话框移动（定向 WinEvent 钩子）。
//! 取消：Esc（低级键盘钩子吞掉，保护对话框）/ 点外面（低级鼠标钩子，不拦截点击本身）。
//! 点击行 → main::on_item_click 执行跳转。

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, GetMonitorInfoW, MonitorFromWindow, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
    DEFAULT_CHARSET, DEFAULT_PITCH, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    OUT_DEFAULT_PRECIS, ScreenToClient,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::{
    LVCOLUMNW, LVCF_TEXT, LVCF_WIDTH, LVHITTESTINFO, LVIF_TEXT, LVIR_BOUNDS, LVITEMW, NMHDR,
    LVM_DELETEALLITEMS, LVM_GETITEMRECT, LVM_HITTEST, LVM_INSERTCOLUMNW, LVM_INSERTITEMW,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVS_EX_FULLROWSELECT, LVS_NOCOLUMNHEADER,
    LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, EVENT_OBJECT_LOCATIONCHANGE, GetCursorPos,
    GetSystemMetrics, GetWindowRect, IsIconic, KBDLLHOOKSTRUCT, MSLLHOOKSTRUCT,
    SendMessageW, SetWindowsHookExW, SetWindowPos, ShowWindow, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WINDOW_STYLE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCLBUTTONDOWN, WM_NOTIFY,
    WM_RBUTTONDOWN, WM_SETFONT, WM_SYSKEYDOWN, WINEVENT_OUTOFCONTEXT, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
    SM_CXVSCROLL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW,
};

use crate::{app, HideReason};

pub const POPUP_CLASS: &str = "CtrlGListWnd";
const NM_CLICK_CODE: u32 = 0xFFFF_FFFE; // NM_FIRST-2
const MAX_VISIBLE_ROWS: i32 = 8;

pub struct Popup {
    pub hwnd: HWND,
    pub lv: HWND,
    pub font: HFONT,
    pub items: Vec<String>,
    pub dialog: isize,
    pub pid: u32,
    pub tid: u32,
    follow: Option<HWINEVENTHOOK>,
    llm: Option<windows::Win32::UI::WindowsAndMessaging::HHOOK>,
    llk: Option<windows::Win32::UI::WindowsAndMessaging::HHOOK>,
    pub visible: bool,
}

pub unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NOTIFY {
        let nm = lp.0 as *const NMHDR;
        if !nm.is_null() {
            let p = app();
            let lv = p.popup.as_ref().map(|x| x.lv).unwrap_or_default();
            if (*nm).hwndFrom == lv && (*nm).code == NM_CLICK_CODE {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let mut local = pt;
                let _ = ScreenToClient(lv, &mut local);
                let mut ht = LVHITTESTINFO::default();
                ht.pt = local;
                let r = SendMessageW(lv, LVM_HITTEST, Some(WPARAM(0)), Some(LPARAM(&mut ht as *mut _ as isize)));
                if r.0 >= 0 && ht.iItem >= 0 {
                    crate::on_item_click(ht.iItem as usize);
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// 创建浮层窗口与 ListView（隐藏状态，全局一次）。
pub unsafe fn ensure(app: &mut crate::App) {
    if app.popup.is_some() {
        return;
    }
    // 注册 ListView 公共控件类（不调用则 CreateWindowEx 失败）
    {
        let icc = windows::Win32::UI::Controls::INITCOMMONCONTROLSEX {
            dwSize: core::mem::size_of::<windows::Win32::UI::Controls::INITCOMMONCONTROLSEX>() as u32,
            dwICC: windows::Win32::UI::Controls::ICC_LISTVIEW_CLASSES,
        };
        let _ = windows::Win32::UI::Controls::InitCommonControlsEx(&icc);
    }
    let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let cls: Vec<u16> = POPUP_CLASS.encode_utf16().chain([0]).collect();
    let hwnd = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        PCWSTR(cls.as_ptr()),
        w!("CtrlG"),
        WINDOW_STYLE(WS_POPUP.0),
        0,
        0,
        100,
        100,
        None,
        None,
        Some(HINSTANCE(inst.0)),
        None,
    )
    .unwrap_or_default();
    if hwnd.0 as isize == 0 {
        crate::log::log("失败", "浮层窗口创建失败");
        return;
    }
    let lv_style = WS_CHILD.0
        | windows::Win32::UI::WindowsAndMessaging::WS_VISIBLE.0
        | LVS_REPORT
        | LVS_SINGLESEL
        | LVS_SHOWSELALWAYS
        | LVS_NOCOLUMNHEADER;
    let lv = CreateWindowExW(
        Default::default(),
        w!("SysListView32"),
        PCWSTR::null(),
        WINDOW_STYLE(lv_style),
        0,
        0,
        100,
        100,
        Some(hwnd),
        None,
        Some(HINSTANCE(inst.0)),
        None,
    )
    .unwrap_or_default();
    // 全行选中
    SendMessageW(
        lv,
        LVM_SETEXTENDEDLISTVIEWSTYLE,
        Some(WPARAM(LVS_EX_FULLROWSELECT as usize)),
        Some(LPARAM(LVS_EX_FULLROWSELECT as isize)),
    );
    // 列（隐藏表头，仅决定宽度）
    let mut coltext: Vec<u16> = "目录".encode_utf16().collect();
    coltext.push(0);
    let mut col = LVCOLUMNW::default();
    col.mask = LVCF_TEXT | LVCF_WIDTH;
    col.cx = 460;
    col.pszText = PWSTR(coltext.as_mut_ptr());
    SendMessageW(lv, LVM_INSERTCOLUMNW, Some(WPARAM(0)), Some(LPARAM(&mut col as *mut _ as isize)));
    // 字体（按对话框 DPI 的微调留给重定位，这里先用主显示器 DPI）
    let dpi = GetDpiForWindow(hwnd).max(96);
    let font = CreateFontW(
        -(9 * dpi as i32 / 96),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        DEFAULT_PITCH.0 as u32,
        w!("Segoe UI"),
    );
    SendMessageW(lv, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
    app.popup = Some(Popup {
        hwnd,
        lv,
        font,
        items: Vec::new(),
        dialog: 0,
        pid: 0,
        tid: 0,
        follow: None,
        llm: None,
        llk: None,
        visible: false,
    });
}

unsafe fn install_hooks(p: &mut Popup) {
    p.llm = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse), None, 0).ok();
    p.llk = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd), None, 0).ok();
    p.follow = {
        let h = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_loc),
            p.pid,
            p.tid,
            WINEVENT_OUTOFCONTEXT,
        );
        if h.0 as isize == 0 {
            None
        } else {
            Some(h)
        }
    };
}

pub unsafe fn show(app: &mut crate::App, dialog: isize, pid: u32, tid: u32, items: Vec<String>) {
    ensure(app);
    let n = items.len();
    let lv = {
        let Some(p) = app.popup.as_mut() else { return };
        p.dialog = dialog;
        p.pid = pid;
        p.tid = tid;
        p.items = items;
        p.lv
    };
    // 填充列表
    let texts: Vec<String> = app.popup.as_ref().map(|p| p.items.clone()).unwrap_or_default();
    fill_items(lv, &texts);
    // 行高与窗口尺寸
    let mut rc = RECT::default();
    rc.left = LVIR_BOUNDS as i32;
    SendMessageW(lv, LVM_GETITEMRECT, Some(WPARAM(0)), Some(LPARAM(&mut rc as *mut _ as isize)));
    let row_h = (rc.bottom - rc.top).max(18);
    let dpi = GetDpiForWindow(HWND(dialog as *mut _)).max(96);
    let scale = dpi as f32 / 96.0;
    let w = ((480.0 * scale).round() as i32).clamp((420.0 * scale) as i32, (640.0 * scale) as i32);
    let vis_rows = (n as i32).min(MAX_VISIBLE_ROWS).max(1);
    let h = vis_rows * row_h + 8;
    // 列宽铺满 + ListView 铺满窗口
    SendMessageW(
        lv,
        LVM_SETCOLUMNWIDTH,
        Some(WPARAM(0)),
        Some(LPARAM((w - GetSystemMetrics(SM_CXVSCROLL) - 8) as isize)),
    );
    let phwnd = app.popup.as_ref().map(|p| p.hwnd).unwrap_or_default();
    let _ = SetWindowPos(lv, Some(phwnd), 0, 0, w, h, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    place(app, Some((w, h)));
    let Some(p) = app.popup.as_mut() else { return };
    let _ = ShowWindow(p.hwnd, SW_SHOWNOACTIVATE);
    p.visible = true;
    install_hooks(p);
    let listed = app.popup.as_ref().map(|p| p.items.join(" | ")).unwrap_or_default();
    crate::log::log("弹出", &format!("{} 项 [{}]，行高 {}，DPI {}", n, listed, row_h, dpi));
}

/// 已隐藏但会话仍活：重新定位并显示（前台回到对话框）。
/// 填充列表：空列表时显示单行空态（点击无操作——on_item_click 按 items 长度判定越界）。
unsafe fn fill_items(lv: HWND, items: &[String]) {
    SendMessageW(lv, LVM_DELETEALLITEMS, Some(WPARAM(0)), Some(LPARAM(0)));
    if items.is_empty() {
        let mut b: Vec<u16> = "没有打开的文件夹窗口".encode_utf16().collect();
        b.push(0);
        let mut it = LVITEMW::default();
        it.mask = LVIF_TEXT;
        it.iItem = 0;
        it.pszText = PWSTR(b.as_mut_ptr());
        SendMessageW(lv, LVM_INSERTITEMW, Some(WPARAM(0)), Some(LPARAM(&mut it as *mut _ as isize)));
        return;
    }
    for (i, s) in items.iter().enumerate() {
        let mut b: Vec<u16> = s.encode_utf16().collect();
        b.push(0);
        let mut it = LVITEMW::default();
        it.mask = LVIF_TEXT;
        it.iItem = i as i32;
        it.pszText = PWSTR(b.as_mut_ptr());
        SendMessageW(lv, LVM_INSERTITEMW, Some(WPARAM(0)), Some(LPARAM(&mut it as *mut _ as isize)));
    }
}

/// 会话存活期间的列表刷新（跳转后/重聚焦前调用）：
/// 可见时立即重填并按行数重定位；已被用户收起时只备好数据，不复活。
pub unsafe fn refresh_items(app: &mut crate::App, items: Vec<String>) {
    let (lv, visible, n, dialog_h) = {
        let Some(p) = app.popup.as_mut() else { return };
        let n = items.len();
        p.items = items;
        fill_items(p.lv, &p.items);
        (p.lv, p.visible, n, p.dialog)
    };
    if !visible {
        return;
    }
    let mut rc = RECT::default();
    rc.left = LVIR_BOUNDS as i32;
    SendMessageW(lv, LVM_GETITEMRECT, Some(WPARAM(0)), Some(LPARAM(&mut rc as *mut _ as isize)));
    let row_h = (rc.bottom - rc.top).max(18);
    let dpi = GetDpiForWindow(HWND(dialog_h as *mut _)).max(96);
    let scale = dpi as f32 / 96.0;
    let w = ((480.0 * scale).round() as i32).clamp((420.0 * scale) as i32, (640.0 * scale) as i32);
    let h = (n as i32).min(MAX_VISIBLE_ROWS).max(1) * row_h + 8;
    SendMessageW(
        lv,
        LVM_SETCOLUMNWIDTH,
        Some(WPARAM(0)),
        Some(LPARAM((w - GetSystemMetrics(SM_CXVSCROLL) - 8) as isize)),
    );
    let phwnd = app.popup.as_ref().map(|p| p.hwnd).unwrap_or_default();
    let _ = SetWindowPos(lv, Some(phwnd), 0, 0, w, h, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    place(app, Some((w, h)));
}

pub unsafe fn hide(app: &mut crate::App, reason: HideReason) {
    {
        let Some(p) = app.popup.as_mut() else { return };
        if p.visible {
            let _ = ShowWindow(p.hwnd, SW_HIDE);
        }
        p.visible = false;
        if let Some(h) = p.follow.take() {
            let _ = UnhookWinEvent(h);
        }
        if let Some(h) = p.llm.take() {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Some(h) = p.llk.take() {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    // Esc / 点外面 / 失焦只是收起：重聚焦对话框会重新取列表再弹
    crate::log::log("隐藏", &format!("{:?}", reason));
}

/// 计算并应用位置：对话框下缘外 8DIP 居中，放不下翻上方。size=None 时仅移动。
unsafe fn place(app: &mut crate::App, size: Option<(i32, i32)>) {
    let Some(p) = app.popup.as_ref() else { return };
    let dlg = HWND(p.dialog as *mut _);
    let mut fr = RECT::default();
    if DwmGetWindowAttribute(
        dlg,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut fr as *mut RECT as *mut core::ffi::c_void,
        core::mem::size_of::<RECT>() as u32,
    )
    .is_err()
    {
        let _ = GetWindowRect(dlg, &mut fr);
    }
    let mon = MonitorFromWindow(dlg, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO::default();
    mi.cbSize = core::mem::size_of::<MONITORINFO>() as u32;
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return;
    }
    let dpi = GetDpiForWindow(dlg).max(96);
    let scale = dpi as f32 / 96.0;
    let (w, h) = match size {
        Some(s) => s,
        None => {
            let mut cur = RECT::default();
            let _ = GetWindowRect(p.hwnd, &mut cur);
            (cur.right - cur.left, cur.bottom - cur.top)
        }
    };
    let gap = (8.0 * scale).round() as i32;
    let mut x = fr.left + ((fr.right - fr.left) - w) / 2;
    x = x.clamp(mi.rcWork.left, (mi.rcWork.right - w).max(mi.rcWork.left));
    let mut y = fr.bottom + gap;
    if y + h > mi.rcWork.bottom && fr.top - gap - h >= mi.rcWork.top {
        y = fr.top - gap - h;
    }
    y = y.clamp(mi.rcWork.top, (mi.rcWork.bottom - h).max(mi.rcWork.top));
    let Some(p) = app.popup.as_mut() else { return };
    let mut flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
    if size.is_some() {
        let _ = SetWindowPos(p.lv, Some(p.hwnd), 0, 0, w, h, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    } else {
        flags |= SWP_NOSIZE;
    }
    let _ = SetWindowPos(p.hwnd, None, x, y, w, h, flags);
}

unsafe extern "system" fn on_loc(
    _h: HWINEVENTHOOK,
    _e: u32,
    hwnd: HWND,
    idobj: i32,
    _idchild: i32,
    _tid: u32,
    _t: u32,
) {
    if idobj != 0 {
        return; // OBJID_WINDOW
    }
    let app = app();
    let Some(p) = app.popup.as_ref() else { return };
    if !p.visible || hwnd.0 as isize != p.dialog {
        return;
    }
    if IsIconic(hwnd).as_bool() {
        crate::popup::hide(app, HideReason::FocusLost);
    } else {
        place(app, None);
    }
}

unsafe extern "system" fn ll_mouse(ncode: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if ncode == 0 {
        let msg = wp.0 as u32;
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_NCLBUTTONDOWN {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let app = app();
            if let Some(p) = app.popup.as_ref() {
                if p.visible {
                    let mut r = RECT::default();
                    let _ = GetWindowRect(p.hwnd, &mut r);
                    let inside =
                        m.pt.x >= r.left && m.pt.x < r.right && m.pt.y >= r.top && m.pt.y < r.bottom;
                    if !inside {
                        crate::popup::hide(app, HideReason::Outside);
                    }
                }
            }
        }
    }
    CallNextHookEx(None, ncode, wp, lp)
}

unsafe extern "system" fn ll_kbd(ncode: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if ncode == 0 {
        let msg = wp.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let app = app();
            if let Some(p) = app.popup.as_ref() {
                if p.visible && k.vkCode == VK_ESCAPE.0 as u32 {
                    crate::popup::hide(app, HideReason::Esc);
                    return LRESULT(1); // 吞掉 Esc，保护对话框
                }
            }
        }
    }
    CallNextHookEx(None, ncode, wp, lp)
}
