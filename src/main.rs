//! CtrlG 最小原型：文件对话框出现 → 吸附目录浮层 → 点击跳转。
//! 分层对应 DESIGN.md 5.1：L0 触发（前台事件 + 40ms 重试识别）在 main，L1 sources，L2 popup，
//! L3/L4 dialog，L5 log。全程单线程 STA，零注入，写入走 Win32 消息。

// 常驻托盘工具：Windows 子系统，双击不弹控制台；日志走文件（log.rs）。
#![windows_subsystem = "windows"]

mod dialog;
mod log;
mod popup;
mod sources;
mod uia;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IDC_ARROW, IDI_APPLICATION,
    IsWindow, KillTimer, LoadCursorW, LoadIconW, MF_STRING, MSG, PeekMessageW, PM_REMOVE,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WNDCLASSW, WNDPROC,
    WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_TIMER, WINDOW_STYLE, WS_OVERLAPPED,
};

use dialog::{DlgControls, ResolveOutcome};

const WM_APP_TRAY: u32 = 0x8001;
const TIMER_DETECT: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HideReason {
    Esc,
    FocusLost,
    DialogGone,
}

pub struct Session {
    pub hwnd: isize,
    pub pid: u32,
    pub tid: u32,
    pub controls: DlgControls,
}

struct Pending {
    hwnd: isize,
    deadline: Instant,
}

pub struct App {
    pub host: HWND,
    pub uia: Option<windows::Win32::UI::Accessibility::IUIAutomation>,
    pub seq: u64,
    pub mru: HashMap<isize, u64>,
    pub closed: HashSet<isize>,
    pub session: Option<Session>,
    pub(crate) pending: Option<Pending>,
    pub popup: Option<popup::Popup>,
    pub busy: bool,
    /// 跳转进行期间用户切到了别的进程（同进程 owner 焦点抖动不算），
    /// 用于决定跳转收尾时浮层是否重显
    pub away: bool,
    pub fg_hook: Option<HWINEVENTHOOK>,
    pub destroy_hook: Option<HWINEVENTHOOK>,
    pub nid: NOTIFYICONDATAW,
}

static APP: AtomicPtr<App> = AtomicPtr::new(std::ptr::null_mut());

pub unsafe fn app() -> &'static mut App {
    &mut *APP.load(Ordering::Relaxed)
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP_TRAY => {
            if lp.0 as u32 == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wp.0 == TIMER_DETECT {
                tick_detect();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let _ = SetForegroundWindow(hwnd);
    let Ok(m) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(m, MF_STRING, 1, w!("退出"));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let cmd = TrackPopupMenu(
        m,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        None,
        hwnd,
        None,
    );
    let _ = DestroyMenu(m);
    if cmd.0 == 1 {
        PostQuitMessage(0);
    }
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
}

// ---------- L0 触发 ----------

unsafe extern "system" fn on_foreground(
    _h: HWINEVENTHOOK,
    _e: u32,
    hwnd: HWND,
    idobj: i32,
    _idchild: i32,
    _tid: u32,
    _t: u32,
) {
    if idobj == 0 {
        handle_foreground(hwnd);
    }
}

unsafe extern "system" fn on_destroy(
    _h: HWINEVENTHOOK,
    _e: u32,
    hwnd: HWND,
    idobj: i32,
    idchild: i32,
    _tid: u32,
    _t: u32,
) {
    if idobj != 0 || idchild != 0 {
        return;
    }
    let app = app();
    let h = hwnd.0 as isize;
    if !IsWindow(Some(hwnd)).as_bool() {
        app.closed.remove(&h);
        app.mru.remove(&h);
    }
    if let Some(p) = &app.pending {
        if p.hwnd == h {
            app.pending = None;
            let _ = KillTimer(Some(app.host), TIMER_DETECT);
        }
    }
    if let Some(s) = &app.session {
        if s.hwnd == h {
            crate::popup::hide(app, HideReason::DialogGone);
            app.session = None;
            log::log("隐藏", "对话框销毁，会话结束");
        }
    }
}

unsafe fn handle_foreground(hwnd: HWND) {
    if hwnd.is_invalid() || hwnd.0 as isize == 0 {
        return;
    }
    let app = app();
    if hwnd == app.host {
        return;
    }
    let h = hwnd.0 as isize;
    // 非本会话对话框成为前台：真·别的进程才算「用户切走」（用于跳转收尾的重显判定；
    // 宿主 owner 的焦点抖动与对话框同 pid，不算）
    if app.session.as_ref().map(|s| s.hwnd == h).unwrap_or(false) {
        app.away = false;
    } else if let Some(s) = app.session.as_ref() {
        let mut fpid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut fpid));
        if fpid != 0 && fpid != s.pid {
            app.away = true;
        }
    }
    let name = dialog::class_of(hwnd);
    // Explorer 前台激活：记录 MRU 序
    if name == "CabinetWClass" || name == "ExploreWClass" {
        app.seq += 1;
        app.mru.insert(h, app.seq);
    }
    // 检测中的对话框失去了前台：撤销检测
    if let Some(p) = &app.pending {
        if p.hwnd != h {
            app.pending = None;
            let _ = KillTimer(Some(app.host), TIMER_DETECT);
        }
    }
    // 浮层可见而前台已离开对话框：先收浮层（不标记 closed，重聚焦可再弹）
    if let Some(s) = &app.session {
        if let Some(p) = &app.popup {
            if p.visible && s.hwnd != h {
                crate::popup::hide(app, HideReason::FocusLost);
            }
        }
    }
    if app.busy {
        return;
    }
    if name != "#32770" {
        return;
    }
    if app.pending.is_some() {
        return;
    }
    if app.closed.contains(&h) {
        return;
    }
    // 会话已服务同一对话框：浮层被收起过就重新取列表再弹（对话框活着列表就活着）
    let resume = if app.session.as_ref().map(|s| s.hwnd == h).unwrap_or(false) {
        let visible = app.popup.as_ref().map(|p| p.visible).unwrap_or(false);
        if !visible {
            app.session.as_ref().map(|s| (s.pid, s.tid, s.controls.clone()))
        } else {
            None
        }
    } else {
        None
    };
    if app.session.as_ref().map(|s| s.hwnd == h).unwrap_or(false) {
        if let Some((pid, tid, fc)) = resume {
            let uia = app.uia.clone().unwrap();
            let mru = app.mru.clone();
            let cur = dialog::read_current_dir(&uia, &fc.toolbars);
            let dirs = match &cur {
                Some(_) => sources::collect(&mru),
                None => Vec::new(),
            };
            // 重聚焦自动跳转（用户决策）：切走期间 Explorer 到达的最新位置直接应用，
            // 不再要求手动点列表。队列首项是实时枚举的最近交互位置（非缓存）。
            let auto_target = match (dirs.first(), &cur) {
                (Some(t), Some(c)) if dialog::norm(t) != dialog::norm(c) => Some(t.clone()),
                _ => None,
            };
            if let Some(t) = auto_target {
                drop(uia);
                jump_and_refresh(h, &t, true);
            } else {
                popup::show(app, h, pid, tid, dirs);
            }
        }
        return;
    }
    // 新对话框：等子控件树就绪（40ms 步进，2s 上限）
    app.pending = Some(Pending { hwnd: h, deadline: Instant::now() + Duration::from_millis(2000) });
    let _ = SetTimer(Some(app.host), TIMER_DETECT, 40, None);
}

// ---------- 识别重试（40ms 定时） ----------

unsafe fn tick_detect() {
    let (ph, deadline) = {
        let a = app();
        let Some(p) = &a.pending else {
            let _ = KillTimer(Some(a.host), TIMER_DETECT);
            return;
        };
        (p.hwnd, p.deadline)
    };
    let hwnd = HWND(ph as *mut _);
    if !IsWindow(Some(hwnd)).as_bool() || dialog::class_of(hwnd) != "#32770" {
        cancel_detect();
        return;
    }
    match dialog::resolve(hwnd) {
        ResolveOutcome::FileDialog(c) => {
            cancel_detect();
            serve_dialog(hwnd, c);
        }
        ResolveOutcome::DialogNoFilename => {
            if Instant::now() > deadline {
                cancel_detect();
                log::log("未识别", &format!("hwnd={} DefView+IDOK 但无文件名框（选文件夹型？不接管）", dialog::hwnd_str(ph)));
                app().closed.insert(ph);
            }
        }
        ResolveOutcome::NotDialog => {
            if Instant::now() > deadline {
                cancel_detect();
                log::log("未识别", &format!("hwnd={} #32770 但签名不完整，跳过", dialog::hwnd_str(ph)));
            }
        }
    }
}

unsafe fn cancel_detect() {
    let app = app();
    app.pending = None;
    let _ = KillTimer(Some(app.host), TIMER_DETECT);
}

unsafe fn serve_dialog(hwnd: HWND, c: DlgControls) {
    let h = hwnd.0 as isize;
    let app = app();
    let mut pid = 0u32;
    let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    // 权限边界：打不开目标进程即视为不可访问（DESIGN.md 5.6 保守口径）
    match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
        Ok(p) => {
            let _ = CloseHandle(p);
        }
        Err(_) => {
            log::log("权限不足", &format!("pid={} hwnd={}，不服务", pid, dialog::hwnd_str(h)));
            app.closed.insert(h);
            return;
        }
    }
    let Some(uia) = app.uia.clone() else {
        log::log("失败", "UIA 未初始化");
        app.closed.insert(h);
        return;
    };
    // 能力探测：读不回地址栏就不弹浮层（读不回 → 后续也无法校验）
    let Some(current) = dialog::read_current_dir(&uia, &c.toolbars) else {
        log::log("能力不全", &format!("hwnd={} 地址栏读不回，不服务", dialog::hwnd_str(h)));
        app.closed.insert(h);
        return;
    };
    // 取目录列表（不排除当前目录：点当前所在目录为原地幂等跳转；空列表空态显示）
    let mru = app.mru.clone();
    let dirs = sources::collect(&mru);
    if dirs.is_empty() {
        log::log("无目录", &format!("hwnd={} 当前在 {}，空态显示", dialog::hwnd_str(h), current));
    }
    // 旧会话让位
    if let Some(old) = &app.session {
        if old.hwnd != h {
            app.closed.insert(old.hwnd);
        }
    }
    app.session = Some(Session { hwnd: h, pid, tid, controls: c });
    log::log("识别", &format!("hwnd={} pid={} 当前目录 {}", dialog::hwnd_str(h), pid, current));
    popup::show(app, h, pid, tid, dirs);
}

// ---------- 点击跳转 ----------

/// 取当前会话的候选目录列表（读不回地址 = 空列表 → 空态显示；不排除当前目录，用户决策）。
unsafe fn collect_for(controls: &DlgControls) -> Vec<String> {
    let Some(uia) = app().uia.clone() else { return Vec::new() };
    let Some(_current) = dialog::read_current_dir(&uia, &controls.toolbars) else { return Vec::new() };
    let mru = app().mru.clone();
    sources::collect(&mru)
}

pub unsafe fn on_item_click(idx: usize) {
    let app = app();
    if app.busy {
        return; // 跳转进行中，忽略连点
    }
    let (path, dlg) = {
        let Some(p) = app.popup.as_ref() else { return };
        let Some(path) = p.items.get(idx) else { return }; // 空态行 idx 越界 → 忽略
        let Some(s) = app.session.as_ref() else { return };
        if s.hwnd != p.dialog {
            return;
        }
        (path.clone(), p.dialog)
    };
    jump_and_refresh(dlg, &path, false);
}

/// 执行一次跳转并收尾（用户点击与重聚焦自动跳转共用链路）。
/// `auto=true` 表示来自重聚焦自动跳转（日志/来源区分）。
unsafe fn jump_and_refresh(dlg: isize, path: &str, auto: bool) {
    let app = app();
    if app.busy {
        return;
    }
    let (uia, controls) = {
        let Some(s) = app.session.as_ref() else { return };
        if s.hwnd != dlg {
            return;
        }
        (app.uia.clone().unwrap(), s.controls.clone())
    };
    // 发起跳转时对话框必然是前台（点击浮层 / 重聚焦自动跳）；
    // 跳转期间 away 置位表示用户真切去了别的进程
    app.away = false;
    app.busy = true;
    let out = dialog::jump(&uia, HWND(dlg as *mut _), &controls, path);
    app.busy = false;
    match &out {
        dialog::JumpOutcome::Success => {
            let tag = if auto { "自动成功" } else { "成功" };
            log::log(tag, &format!("hwnd={} -> {}", dialog::hwnd_str(dlg), path));
        }
        dialog::JumpOutcome::NotConsumed => {
            let m = format!("hwnd={} -> {} 对话框未消费输入（2s）{}", dialog::hwnd_str(dlg), path, if auto { "（自动跳转）" } else { "" });
            log::log("失败", &m);
            balloon(&m);
        }
        dialog::JumpOutcome::SendFail(s) => {
            let m = format!("hwnd={} -> {} 发送失败：{}", dialog::hwnd_str(dlg), path, s);
            log::log("失败", &m);
            balloon(&m);
        }
        dialog::JumpOutcome::DialogGone => {
            log::log("疑似成功", &format!("hwnd={} 跳转中对话框已关闭", dialog::hwnd_str(dlg)));
        }
    }
    // 会话延续：对话框还活着 → 刷新列表；用户没切走（away=false）则浮层常驻重显
    // （用户语义：对话框活着列表就活着；owner 焦点抖动由 away 按 pid 排除）
    if IsWindow(Some(HWND(dlg as *mut _))).as_bool() {
        let dirs = match dialog::resolve(HWND(dlg as *mut _)) {
            ResolveOutcome::FileDialog(fc) => collect_for(&fc),
            _ => Vec::new(),
        };
        let (pid, tid) = app.session.as_ref().map(|s| (s.pid, s.tid)).unwrap_or((0, 0));
        if app.away {
            popup::refresh_items(app, dirs);
        } else {
            popup::show(app, dlg, pid, tid, dirs);
        }
        app.away = false;
    }
}

unsafe fn balloon(text: &str) {
    let app = app();
    let mut nid = app.nid.clone();
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    write_wstr(&mut nid.szInfo, text);
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

fn write_wstr(buf: &mut [u16], s: &str) {
    for (i, ch) in s.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[i] = ch;
    }
}

// ---------- 消息循环 ----------

pub unsafe fn pump() {
    let mut msg = MSG::default();
    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
        if msg.message == WM_QUIT {
            app().busy = false;
            PostQuitMessage(0); // 重新排队，外层 GetMessage 再取
            return;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe fn register_class(name: &[u16], proc: WNDPROC) -> u16 {
    let inst = GetModuleHandleW(None).unwrap_or_default();
    let wc = WNDCLASSW {
        style: Default::default(),
        lpfnWndProc: proc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: HINSTANCE(inst.0),
        hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR(name.as_ptr()),
    };
    RegisterClassW(&wc)
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            eprintln!("COM init failed");
            return;
        }
        let uia = uia::init();
        log::log("启动", &format!("ctrlg 0.1.0 MVP，UIA={}", uia.is_some()));

        // 注册窗口类：宿主 + 浮层（宽字符串须带 NUL 终止符）
        let host_name: Vec<u16> = "CtrlGHostWnd".encode_utf16().chain([0]).collect();
        let popup_name: Vec<u16> = popup::POPUP_CLASS.encode_utf16().chain([0]).collect();
        register_class(&host_name, Some(host_proc));
        register_class(&popup_name, Some(popup::popup_proc));

        let inst = GetModuleHandleW(None).unwrap_or_default();
        let host = CreateWindowExW(
            Default::default(),
            PCWSTR(host_name.as_ptr()),
            w!("CtrlG"),
            WINDOW_STYLE(WS_OVERLAPPED.0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(HINSTANCE(inst.0)),
            None,
        )
        .unwrap_or_default();

        // 托盘图标
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = host;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
        write_wstr(&mut nid.szTip, "CtrlG 目录浮层（MVP）");
        let tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();

        let mut app = App {
            host,
            uia,
            seq: 0,
            mru: HashMap::new(),
            closed: HashSet::new(),
            session: None,
            pending: None,
            popup: None,
            busy: false,
            away: false,
            fg_hook: None,
            destroy_hook: None,
            nid: nid.clone(),
        };
        APP.store(&mut app as *mut App, Ordering::Relaxed);

        app.fg_hook = {
            let h = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_foreground),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if h.0 as isize == 0 {
                None
            } else {
                Some(h)
            }
        };
        app.destroy_hook = {
            let h = SetWinEventHook(
                EVENT_OBJECT_DESTROY,
                EVENT_OBJECT_DESTROY,
                None,
                Some(on_destroy),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if h.0 as isize == 0 {
                None
            } else {
                Some(h)
            }
        };
        if !tray_added {
            log::log("失败", "托盘图标添加失败（仍可运行）");
        }

        // 启动即扫当前前台（对话框先于本程序出现的情况）
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && fg.0 as isize != 0 {
            handle_foreground(fg);
        }

        // 主循环
        let mut msg = MSG::default();
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // 清理
        popup::hide(&mut app, HideReason::DialogGone);
        if let Some(hook) = app.fg_hook.take() {
            let _ = UnhookWinEvent(hook);
        }
        if let Some(hook) = app.destroy_hook.take() {
            let _ = UnhookWinEvent(hook);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &app.nid);
        log::log("退出", "bye");
        CoUninitialize();
    }
}
