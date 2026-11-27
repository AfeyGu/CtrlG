//! 吸附在文件对话框旁的原生列表。绘制与滚动留在浮层内，点选交给主流程跳转。

mod appearance;

use appearance::{px, Appearance, Palette, INSET, PANEL_RADIUS, ROW_HEIGHT};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, InvalidateRect, MonitorFromWindow,
    ScreenToClient, SetWindowRgn, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetWindowTheme, DRAWITEMSTRUCT, ICC_LISTVIEW_CLASSES,
    INITCOMMONCONTROLSEX, LVCF_WIDTH, LVCOLUMNW, LVHITTESTINFO, LVIF_TEXT, LVITEMW,
    LVM_DELETEALLITEMS, LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_REDRAWITEMS, LVM_SETBKCOLOR,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETTEXTBKCOLOR, LVM_SUBITEMHITTEST,
    LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT, LVS_EX_INFOTIP, LVS_NOCOLUMNHEADER,
    LVS_OWNERDRAWFIXED, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, MEASUREITEMSTRUCT, NMHDR,
    NMITEMACTIVATE, NM_CLICK, ODT_LISTVIEW, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetDlgItem,
    GetParent, GetWindowLongPtrW, GetWindowRect, IsIconic, SendMessageW, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx,
    EVENT_OBJECT_LOCATIONCHANGE, GWLP_USERDATA, HMENU, KBDLLHOOKSTRUCT, MA_NOACTIVATE, STYLESTRUCT,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE, WHEEL_DELTA, WH_KEYBOARD_LL,
    WINDOW_STYLE, WINEVENT_OUTOFCONTEXT, WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN, WM_MEASUREITEM,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NOTIFY, WM_PAINT, WM_SETREDRAW,
    WM_SETTINGCHANGE, WM_STYLECHANGING, WM_SYSCOLORCHANGE, WM_SYSKEYDOWN, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    WS_VSCROLL,
};

use crate::{app, HideReason};

pub const POPUP_CLASS: &str = "CtrlGListWnd";
const LIST_ID: i32 = 1;
const MAX_VISIBLE_ROWS: usize = 5;
const PANEL_WIDTH: i32 = 440;
const GAP: i32 = 8;

pub struct Popup {
    pub hwnd: HWND,
    lv: HWND,
    size: (i32, i32),
    /// 当前窗口首行在完整目录列表中的位置。
    pub top: usize,
    pub items: Vec<String>,
    pub dialog: isize,
    pub pid: u32,
    pub tid: u32,
    follow: Option<HWINEVENTHOOK>,
    llk: Option<windows::Win32::UI::WindowsAndMessaging::HHOOK>,
    pub visible: bool,
}

impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

// 布局和重绘会同步发回窗口消息。绘制数据由 HWND 持有，回调不借用 App。
unsafe fn appearance(hwnd: HWND) -> *mut Appearance {
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Appearance
}

pub unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let style = appearance(hwnd);
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MEASUREITEM if !style.is_null() && wp.0 == LIST_ID as usize => {
            let measure = &mut *(lp.0 as *mut MEASUREITEMSTRUCT);
            measure.itemHeight = px(ROW_HEIGHT, (*style).dpi) as u32;
            return LRESULT(1);
        }
        WM_DRAWITEM if !style.is_null() && wp.0 == LIST_ID as usize => {
            let draw = &*(lp.0 as *const DRAWITEMSTRUCT);
            if draw.CtlType == ODT_LISTVIEW {
                (*style).paint_row(draw);
                return LRESULT(1);
            }
        }
        WM_PAINT if !style.is_null() => {
            (*style).paint_panel(hwnd);
            return LRESULT(0);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE if !style.is_null() => {
            let colors = Palette::system();
            (*style).colors = colors;
            if let Ok(lv) = GetDlgItem(Some(hwnd), LIST_ID) {
                apply_palette(lv, colors);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        WM_NOTIFY if lp.0 != 0 => {
            let notification = &*(lp.0 as *const NMHDR);
            if notification.idFrom == LIST_ID as usize && notification.code == NM_CLICK {
                let click = &*(lp.0 as *const NMITEMACTIVATE);
                if let Some(row) = row_at(notification.hwndFrom, click.ptAction) {
                    crate::on_item_click((*style).top + row);
                }
                return LRESULT(0);
            }
        }
        WM_NCDESTROY if !style.is_null() => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(style));
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe fn row_at(lv: HWND, point: POINT) -> Option<usize> {
    let mut hit = LVHITTESTINFO {
        pt: point,
        ..Default::default()
    };
    let result = SendMessageW(
        lv,
        LVM_SUBITEMHITTEST,
        None,
        Some(LPARAM(&mut hit as *mut _ as isize)),
    );
    usize::try_from(result.0).ok()
}

unsafe extern "system" fn list_proc(
    lv: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    parent: usize,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(lv, Some(list_proc), id);
    }
    if msg == WM_STYLECHANGING && lp.0 != 0 {
        // 列表在内容超出时会自己加回纵向滚动条样式，这里直接拦下。
        let change = &mut *(lp.0 as *mut STYLESTRUCT);
        change.styleNew &= !WS_VSCROLL.0;
    }
    if msg == WM_MOUSEWHEEL {
        let style = appearance(HWND(parent as *mut _));
        if !style.is_null() {
            let notches = ((wp.0 >> 16) as i16) as i32 / WHEEL_DELTA as i32;
            let max_top = (*style).items.len().saturating_sub((*style).rows);
            let top = ((*style).top as i32 - notches).clamp(0, max_top as i32) as usize;
            if top != (*style).top {
                (*style).top = top;
                show_window(lv, style);
                crate::log::log(
                    "滚动",
                    &format!("顶部={} 共{}项", (*style).top, (*style).items.len()),
                );
            }
            return LRESULT(1); // 自己滚动，不再让列表处理滚轮
        }
    }
    let result = DefSubclassProc(lv, msg, wp, lp);
    if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) {
        let style = appearance(HWND(parent as *mut _));
        if style.is_null() {
            return result;
        }
        let mut pointer = POINT::default();
        let hover = if msg != WM_MOUSELEAVE
            && GetCursorPos(&mut pointer).is_ok()
            && ScreenToClient(lv, &mut pointer).as_bool()
        {
            row_at(lv, pointer).filter(|&row| row < (*style).paths.len())
        } else {
            None
        };
        if msg == WM_MOUSEMOVE {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: lv,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tracking);
        }
        if hover != (*style).hover {
            let previous = std::mem::replace(&mut (*style).hover, hover);
            for row in [previous, hover].into_iter().flatten() {
                SendMessageW(
                    lv,
                    LVM_REDRAWITEMS,
                    Some(WPARAM(row)),
                    Some(LPARAM(row as isize)),
                );
            }
        }
    }
    result
}

unsafe fn ensure(app: &mut crate::App) {
    if app.popup.is_some() {
        return;
    }
    let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES,
    });
    let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let class: Vec<u16> = POPUP_CLASS.encode_utf16().chain([0]).collect();
    let Ok(hwnd) = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        PCWSTR(class.as_ptr()),
        w!("CtrlG"),
        WS_POPUP | WS_CLIPCHILDREN,
        0,
        0,
        100,
        100,
        None,
        None,
        Some(HINSTANCE(inst.0)),
        None,
    ) else {
        crate::log::log("失败", "浮层窗口创建失败");
        return;
    };
    let style = Box::new(Appearance::new(GetDpiForWindow(hwnd).max(96)));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(style) as isize);
    app.popup = Some(Popup {
        hwnd,
        lv: HWND::default(),
        size: (0, 0),
        top: 0,
        items: Vec::new(),
        dialog: 0,
        pid: 0,
        tid: 0,
        follow: None,
        llk: None,
        visible: false,
    });
}

unsafe fn create_list(parent: HWND) -> windows::core::Result<HWND> {
    let inst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let style = WS_CHILD.0
        | WS_VISIBLE.0
        | LVS_REPORT
        | LVS_SINGLESEL
        | LVS_SHOWSELALWAYS
        | LVS_NOCOLUMNHEADER
        | LVS_OWNERDRAWFIXED;
    let lv = CreateWindowExW(
        Default::default(),
        w!("SysListView32"),
        w!("目录"),
        WINDOW_STYLE(style),
        0,
        0,
        100,
        100,
        Some(parent),
        Some(HMENU(LIST_ID as usize as *mut _)),
        Some(HINSTANCE(inst.0)),
        None,
    )?;
    let flags = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_INFOTIP;
    SendMessageW(
        lv,
        LVM_SETEXTENDEDLISTVIEWSTYLE,
        Some(WPARAM(flags as usize)),
        Some(LPARAM(flags as isize)),
    );
    let mut column = LVCOLUMNW {
        mask: LVCF_WIDTH,
        cx: 100,
        ..Default::default()
    };
    SendMessageW(
        lv,
        LVM_INSERTCOLUMNW,
        None,
        Some(LPARAM(&mut column as *mut _ as isize)),
    );
    apply_palette(lv, (*appearance(parent)).colors);
    let _ = SetWindowSubclass(lv, Some(list_proc), 0, parent.0 as usize);
    Ok(lv)
}

unsafe fn apply_palette(lv: HWND, colors: Palette) {
    let theme = if colors.dark {
        w!("DarkMode_Explorer")
    } else {
        PCWSTR::null()
    };
    let _ = SetWindowTheme(lv, theme, PCWSTR::null());
    SendMessageW(
        lv,
        LVM_SETBKCOLOR,
        None,
        Some(LPARAM(colors.surface.0 as isize)),
    );
    SendMessageW(
        lv,
        LVM_SETTEXTBKCOLOR,
        None,
        Some(LPARAM(colors.surface.0 as isize)),
    );
    let _ = InvalidateRect(Some(lv), None, true);
}

unsafe fn install_hooks(p: &mut Popup) {
    // 收起只由两件事驱动：Esc（低级键盘钩子吞掉）与前台切换（on_foreground → FocusLost）。
    // 不装低级鼠标钩子：点对话框内部不算「外面」，浮层只要对话框在前台就一直显示（用户决策）。
    if p.llk.is_none() {
        p.llk = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_kbd), None, 0).ok();
    }
    if p.follow.is_none() {
        let h = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_loc),
            p.pid,
            p.tid,
            WINEVENT_OUTOFCONTEXT,
        );
        if h.0 as isize != 0 {
            p.follow = Some(h);
        }
    }
}

pub unsafe fn show(app: &mut crate::App, dialog: isize, pid: u32, tid: u32, items: Vec<String>) {
    ensure(app);
    let Some(p) = app.popup.as_mut() else { return };
    if p.pid != pid || p.tid != tid {
        if let Some(h) = p.follow.take() {
            let _ = UnhookWinEvent(h);
        }
    }
    let changed = !p.visible || p.dialog != dialog || p.items != items;
    if p.items != items || p.dialog != dialog {
        p.top = 0;
    }
    p.dialog = dialog;
    p.pid = pid;
    p.tid = tid;
    p.items = items;
    if !place(p, changed) {
        return;
    }
    let _ = ShowWindow(p.hwnd, SW_SHOWNOACTIVATE);
    p.visible = true;
    install_hooks(p);
    let dpi = (*appearance(p.hwnd)).dpi;
    let listed = p.items.join(" | ");
    crate::log::log(
        "弹出",
        &format!(
            "{} 项 [{}]，行高 {}，DPI {}",
            p.items.len(),
            listed,
            px(ROW_HEIGHT, dpi),
            dpi
        ),
    );
}

/// 按当前滚动位置把窗口内的行写进列表。
unsafe fn show_window(lv: HWND, style: *mut Appearance) {
    let style = &mut *style;
    let end = (style.top + style.rows).min(style.items.len());
    let visible = style.items.get(style.top..end).unwrap_or_default();
    style.paths = visible.to_vec();
    style.hover = None;
    fill_items(lv, visible);
    let _ = InvalidateRect(Some(lv), None, true);
    publish_state(GetParent(lv).unwrap_or_default(), style);
}

/// 把顶部位置和窗口行数写进窗口标题，便于验收在不碰内部状态的情况下核对。
unsafe fn publish_state(hwnd: HWND, style: &Appearance) {
    let text: Vec<u16> = format!(
        "CtrlG top={} rows={} total={}",
        style.top,
        style.rows,
        style.items.len()
    )
    .encode_utf16()
    .chain([0])
    .collect();
    let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr()));
}

unsafe fn fill_items(lv: HWND, items: &[String]) {
    SendMessageW(lv, LVM_DELETEALLITEMS, Some(WPARAM(0)), Some(LPARAM(0)));
    if items.is_empty() {
        let mut b: Vec<u16> = "没有打开的文件夹窗口".encode_utf16().collect();
        b.push(0);
        let mut it = LVITEMW::default();
        it.mask = LVIF_TEXT;
        it.iItem = 0;
        it.pszText = PWSTR(b.as_mut_ptr());
        SendMessageW(
            lv,
            LVM_INSERTITEMW,
            Some(WPARAM(0)),
            Some(LPARAM(&mut it as *mut _ as isize)),
        );
        return;
    }
    for (i, s) in items.iter().enumerate() {
        let mut b: Vec<u16> = s.encode_utf16().collect();
        b.push(0);
        let mut it = LVITEMW::default();
        it.mask = LVIF_TEXT;
        it.iItem = i as i32;
        it.pszText = PWSTR(b.as_mut_ptr());
        SendMessageW(
            lv,
            LVM_INSERTITEMW,
            Some(WPARAM(0)),
            Some(LPARAM(&mut it as *mut _ as isize)),
        );
    }
}

pub unsafe fn hide(app: &mut crate::App, reason: HideReason) {
    crate::cancel_directory_query(app);
    {
        let Some(p) = app.popup.as_mut() else { return };
        if p.visible {
            let _ = ShowWindow(p.hwnd, SW_HIDE);
        }
        p.visible = false;
        if let Some(h) = p.follow.take() {
            let _ = UnhookWinEvent(h);
        }
        if let Some(h) = p.llk.take() {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    // Esc / 点外面 / 失焦只是收起：重聚焦对话框会重新取列表再弹
    crate::log::log("隐藏", &format!("{:?}", reason));
}

fn placement(frame: RECT, work: RECT, dpi: u32, items: usize) -> (RECT, usize) {
    let gap = px(GAP, dpi);
    let padding = 2 * px(INSET, dpi);
    let row = px(ROW_HEIGHT, dpi);
    let limit = items.clamp(1, MAX_VISIBLE_ROWS) as i32;
    let width = px(PANEL_WIDTH, dpi).min(work.right - work.left);
    let below = (work.bottom - frame.bottom - gap).max(0);
    let above = (frame.top - work.top - gap).max(0);
    // 优先选能完整放下全部可见行的一侧，避免对话框贴边时只露出两三行。
    let needed = padding + row * limit;
    let opens_below = if below >= needed {
        true
    } else if above >= needed {
        false
    } else {
        below >= above
    };
    let available = if opens_below { below } else { above };
    let rows = ((available - padding) / row).clamp(1, limit);
    let height = (padding + rows * row).min(work.bottom - work.top);
    // 右边缘对齐对话框右边缘，不动对话框左下的文件名区域。
    let x = (frame.right - width).clamp(work.left, work.right - width);
    // 最大化的对话框上下可能都只剩间隙，把最小浮层放到工作区上方，避开底部文件名。
    let anchor = if available < padding + row {
        work.top
    } else if opens_below {
        frame.bottom + gap
    } else {
        frame.top - gap - height
    };
    let y = anchor.clamp(work.top, work.bottom - height);
    let bounds = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    (bounds, rows as usize)
}

/// 放置浮层并同步列表视口。跨屏时重建列表，以便重新量出对应 DPI 的固定行高。
unsafe fn place(popup: &mut Popup, content_changed: bool) -> bool {
    let dialog = HWND(popup.dialog as *mut _);
    let mut frame = RECT::default();
    if DwmGetWindowAttribute(
        dialog,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut frame as *mut RECT).cast(),
        std::mem::size_of::<RECT>() as u32,
    )
    .is_err()
        && GetWindowRect(dialog, &mut frame).is_err()
    {
        return false;
    }
    let monitor = MonitorFromWindow(dialog, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
        return false;
    }
    let dpi = GetDpiForWindow(dialog).max(96);
    let (bounds, rows) = placement(frame, info.rcWork, dpi, popup.items.len());
    let max_top = popup.items.len().saturating_sub(rows);
    let size = (bounds.right - bounds.left, bounds.bottom - bounds.top);
    let style = appearance(popup.hwnd);
    let dpi_changed = (*style).dpi != dpi;
    let resized = popup.size != size || dpi_changed;
    let hwnd = popup.hwnd;
    let move_flags = SWP_NOACTIVATE | SWP_NOZORDER;
    let _ = SetWindowPos(
        hwnd,
        None,
        bounds.left,
        bounds.top,
        size.0,
        size.1,
        move_flags,
    );
    if resized {
        let diameter = px(2 * PANEL_RADIUS, dpi);
        let clip = CreateRoundRectRgn(0, 0, size.0 + 1, size.1 + 1, diameter, diameter);
        if SetWindowRgn(hwnd, Some(clip), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(clip.0));
        }
        popup.size = size;
    }
    if dpi_changed {
        *style = Appearance::new(dpi);
        if !popup.lv.is_invalid() {
            let _ = DestroyWindow(popup.lv);
            popup.lv = HWND::default();
        }
    }
    let new_list = popup.lv.is_invalid();
    if new_list {
        let Ok(lv) = create_list(hwnd) else {
            crate::log::log("失败", "浮层列表创建失败");
            return false;
        };
        popup.lv = lv;
    }
    if resized || new_list || content_changed || popup.top.min(max_top) != popup.top {
        let lv = popup.lv;
        let inset = px(INSET, dpi);
        let width = (size.0 - 2 * inset).max(1);
        let height = (size.1 - 2 * inset).max(1);
        popup.top = popup.top.min(max_top);
        if new_list || content_changed {
            (*style).items.clone_from(&popup.items);
        }
        (*style).top = popup.top;
        (*style).rows = rows.max(1);
        SendMessageW(lv, WM_SETREDRAW, Some(WPARAM(0)), None);
        let _ = SetWindowPos(lv, None, inset, inset, width, height, move_flags);
        // 只显示窗口内的若干行，靠滚轮换页，列表自身永远不需要滚动条。
        show_window(lv, style);
        SendMessageW(lv, LVM_SETCOLUMNWIDTH, None, Some(LPARAM(width as isize)));
        SendMessageW(lv, WM_SETREDRAW, Some(WPARAM(1)), None);
        let _ = InvalidateRect(Some(lv), None, true);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    true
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
    let Some(p) = app.popup.as_mut() else { return };
    if !p.visible || hwnd.0 as isize != p.dialog {
        return;
    }
    if IsIconic(hwnd).as_bool() {
        crate::popup::hide(app, HideReason::FocusLost);
    } else {
        place(p, false);
    }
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
