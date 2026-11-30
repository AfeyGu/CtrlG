//! CtrlG 最小原型：文件对话框出现 → 吸附目录浮层 → 点击跳转。
//! 分层对应 DESIGN.md 5.1：L0 触发（前台事件 + 40ms 重试识别）在 main，L1 sources，L2 popup，
//! L3/L4 dialog，L5 log。全程单线程 STA，零注入，写入走 Win32 消息。

// 常驻托盘工具：Windows 子系统，双击不弹控制台；日志走文件（log.rs）。
#![windows_subsystem = "windows"]

mod arke;
mod dialog;
mod icon;
mod log;
mod opus;
mod popup;
mod rules;
mod sources;
mod total_commander;
mod uia;
mod wps;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsWindow, KillTimer,
    LoadCursorW, LoadIconW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetTimer, TrackPopupMenu, TranslateMessage, CS_DROPSHADOW,
    EVENT_OBJECT_DESTROY, EVENT_SYSTEM_FOREGROUND, HICON, IDC_ARROW, IDI_APPLICATION, MF_STRING,
    MSG, PM_REMOVE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_STYLE,
    WINEVENT_OUTOFCONTEXT, WM_COPYDATA, WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WNDCLASSW, WNDCLASS_STYLES, WNDPROC, WS_OVERLAPPED,
};

use dialog::{DlgControls, ResolveOutcome};

const WM_APP_TRAY: u32 = 0x8001;
const TIMER_DETECT: usize = 1;
const TIMER_FOREGROUND: usize = 2;
const TIMER_DIRECTORIES: usize = 3;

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
    /// 会话内最近核实的实际前台。None 表示尚未看到对话框取得前台。
    foreground: Option<HWND>,
}

struct Pending {
    hwnd: isize,
    deadline: Instant,
}

struct DirectoryQuery {
    dialog: HWND,
    resume: bool,
    started_at: u32,
    opus: Option<opus::Query>,
    /// 待查询的 Arke 窗口（应答里带它的全部窗口，问哪个都一样）。只查一次。
    arke: Option<HWND>,
    total_commander: std::vec::IntoIter<HWND>,
    directories: Vec<sources::Directory>,
}

pub struct App {
    pub host: HWND,
    /// 托盘图标随任务栏深浅切换，退出时释放。
    tray_icon: Option<HICON>,
    pub uia: Option<windows::Win32::UI::Accessibility::IUIAutomation>,
    pub seq: u64,
    pub mru: HashMap<isize, u64>,
    last_manager: Option<isize>,
    pub closed: HashSet<isize>,
    pub session: Option<Session>,
    pub(crate) pending: Option<Pending>,
    directory_query: Option<DirectoryQuery>,
    directory_revision: u64,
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
        // Arke 在自己处理这条消息的过程中把应答发回本窗口；只接它、不碰 App。
        WM_COPYDATA if arke::receive(lp) => LRESULT(0),
        WM_APP_TRAY => {
            if lp.0 as u32 == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // 任务栏切深浅色时换图标：白/近黑字形各自身份不变，只换配色。
            let app = app();
            if let Some(previous) = app.tray_icon.replace(
                icon::tray(icon::taskbar_is_light())
                    .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default()),
            ) {
                let mut nid = app.nid.clone();
                nid.uFlags = NIF_ICON;
                nid.hIcon = app.tray_icon.unwrap_or_default();
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                icon::destroy(previous);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_DETECT => tick_detect(),
                TIMER_FOREGROUND => tick_session_foreground(),
                TIMER_DIRECTORIES => tick_directory_query(),
                _ => {}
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
    event_time: u32,
) {
    if idobj == 0 {
        handle_foreground(hwnd, Some(event_time));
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
            let _ = KillTimer(Some(app.host), TIMER_FOREGROUND);
            log::log("隐藏", "对话框销毁，会话结束");
        }
    }
}

unsafe fn tick_session_foreground() {
    let app = app();
    let Some(s) = &app.session else { return };
    let hwnd = GetForegroundWindow();
    if s.foreground.is_none() && hwnd.0 as isize != s.hwnd {
        return;
    }
    if s.foreground != Some(hwnd) {
        handle_foreground(hwnd, None);
    }
}

unsafe fn handle_foreground(hwnd: HWND, event_time: Option<u32>) {
    if hwnd.is_invalid() || hwnd.0 as isize == 0 {
        return;
    }
    let app = app();
    // 点击浮层时系统可能短暂报告浮层获得前台，仍是同一轮对话框交互。
    if hwnd == app.host || app.popup.as_ref().is_some_and(|p| hwnd == p.hwnd) {
        return;
    }
    let h = hwnd.0 as isize;
    let is_foreground = GetForegroundWindow() == hwnd;
    let name = dialog::class_of(hwnd);
    // 文件管理器共用同一套激活顺序。事件延迟时也保留这次激活。
    if sources::is_explorer_class(&name)
        || matches!(
            name.as_str(),
            opus::LISTER_CLASS | total_commander::WINDOW_CLASS | arke::WINDOW_CLASS
        )
    {
        app.seq += 1;
        app.mru.insert(h, app.seq);
        app.last_manager = Some(h);
    }
    let current_dialog = app.session.as_ref().is_some_and(|s| s.hwnd == h);
    // 用户很快切回时，仍丢弃离开前的查询。早于本次查询的延迟事件不影响它。
    let left_during_query = app.directory_query.as_ref().is_some_and(|query| {
        query.dialog != hwnd
            && event_time.is_some_and(|time| time.wrapping_sub(query.started_at) < (1 << 31))
    });
    if !current_dialog && (is_foreground || left_during_query) {
        cancel_directory_query(app);
    }
    // 已服务的对话框只按实际前台改变浮层状态。新对话框仍由激活事件触发识别。
    if is_foreground {
        if let Some(p) = &app.pending {
            if p.hwnd != h {
                app.pending = None;
                let _ = KillTimer(Some(app.host), TIMER_DETECT);
            }
        }
        if let Some(s) = &mut app.session {
            if current_dialog || s.foreground.is_some() {
                s.foreground = Some(hwnd);
            }
            if current_dialog {
                app.away = false;
            } else {
                let mut switched_away = true;
                if app.busy {
                    let mut pid = 0;
                    let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    // 跳转期间忽略宿主 owner 的焦点抖动。
                    switched_away = pid != 0 && pid != s.pid;
                    app.away |= switched_away;
                }
                if switched_away && app.popup.as_ref().is_some_and(|p| p.visible) {
                    popup::hide(app, HideReason::FocusLost);
                }
            }
        }
    }
    if app.busy {
        return;
    }
    // 只处理两类：系统对话框，以及 WPS 这类自绘对话框（Qt）
    // 非系统对话框只有在规则认领时才继续（WPS 这类自绘对话框由 wps-save-as.json 认领）
    if name != "#32770" && crate::rules::matched(hwnd).is_none() {
        return;
    }
    if app.pending.is_some() {
        return;
    }
    if app.closed.contains(&h) {
        return;
    }
    // 会话已服务同一对话框：切回且浮层已收起时重新取列表。
    if current_dialog {
        let visible = app.popup.as_ref().is_some_and(|p| p.visible);
        if is_foreground && !visible && app.directory_query.is_none() {
            request_directories(hwnd, true);
        }
        return;
    }
    // 新对话框：等子控件树就绪（40ms 步进，2s 上限）
    app.pending = Some(Pending {
        hwnd: h,
        deadline: Instant::now() + Duration::from_millis(2000),
    });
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
    if !IsWindow(Some(hwnd)).as_bool()
        || (dialog::class_of(hwnd) != "#32770" && crate::rules::matched(hwnd).is_none())
    {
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
                log::log(
                    "未识别",
                    &format!(
                        "hwnd={} DefView+IDOK 但无文件名框（选文件夹型？不接管）",
                        dialog::hwnd_str(ph)
                    ),
                );
                app().closed.insert(ph);
            }
        }
        ResolveOutcome::NotDialog => {
            if Instant::now() > deadline {
                cancel_detect();
                log::log(
                    "未识别",
                    &format!("hwnd={} #32770 但签名不完整，跳过", dialog::hwnd_str(ph)),
                );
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
            log::log(
                "权限不足",
                &format!("pid={} hwnd={}，不服务", pid, dialog::hwnd_str(h)),
            );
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
    // WPS：云端模式读不到当前目录属于正常情况（用户可能就是要存云盘），照常服务；
    // 切本地只发生在用户点选本地目录之后。
    let current = if c.wps {
        Some(crate::wps::current_dir(&uia, hwnd).unwrap_or_default())
    } else {
        dialog::read_current_dir(&uia, &c.toolbars, c.breadcrumb)
    };
    let Some(current) = current else {
        log::log(
            "能力不全",
            &format!("hwnd={} 地址栏读不回，不服务", dialog::hwnd_str(h)),
        );
        app.closed.insert(h);
        return;
    };
    cancel_directory_query(app);
    // 旧会话让位
    if let Some(old) = &app.session {
        if old.hwnd != h {
            app.closed.insert(old.hwnd);
        }
    }
    app.session = Some(Session {
        hwnd: h,
        pid,
        tid,
        controls: c,
        foreground: (GetForegroundWindow() == hwnd).then_some(hwnd),
    });
    // 已打开的文件管理器窗口可能获得前台而未收到 WinEvent。会话存续时低频核对。
    let _ = SetTimer(Some(app.host), TIMER_FOREGROUND, 200, None);
    log::log(
        "识别",
        &format!(
            "hwnd={} pid={} 当前目录 {}",
            dialog::hwnd_str(h),
            pid,
            current
        ),
    );
    request_directories(hwnd, false);
}

// ---------- 取目录并显示 ----------

unsafe fn request_directories(dialog: HWND, resume: bool) {
    let app = app();
    cancel_directory_query(app);
    let revision = app.directory_revision;
    let started_at = GetTickCount();
    let opus = opus::Query::start();
    let arke = arke::window();
    if SetTimer(Some(app.host), TIMER_DIRECTORIES, 20, None) != 0 {
        app.directory_query = Some(DirectoryQuery {
            dialog,
            resume,
            started_at,
            opus,
            arke,
            total_commander: total_commander::windows().into_iter(),
            directories: Vec::new(),
        });
    } else {
        show_directories(dialog, resume, revision, Vec::new());
    }
}

unsafe fn cancel_directory_query(app: &mut App) {
    app.directory_revision = app.directory_revision.wrapping_add(1);
    if app.directory_query.take().is_some() {
        let _ = KillTimer(Some(app.host), TIMER_DIRECTORIES);
    }
}

unsafe fn tick_directory_query() {
    let app = app();
    let Some(query) = &mut app.directory_query else {
        return;
    };
    if let Some(dirs) = query.opus.as_mut().and_then(|opus| opus.poll()) {
        query.directories.splice(..0, dirs);
        query.opus = None;
    }
    if let Some(hwnd) = query.total_commander.next() {
        // 每轮处理一个 TC 窗口，留出消息循环处理切走和关闭事件的机会。
        query.directories.extend(total_commander::collect(hwnd));
        return;
    }
    if query.opus.is_some() {
        return;
    }
    // Arke 的应答在本轮发送期间经本窗口过程送回来，会重入本函数：先把查询从 App 里摘出来，
    // 重入的那一次拿不到查询，直接返回。
    let Some(query) = app.directory_query.take() else {
        return;
    };
    let revision = app.directory_revision;
    let _ = KillTimer(Some(app.host), TIMER_DIRECTORIES);
    let mut dirs = query.directories;
    // 一次应答就含 Arke 的全部窗口与标签，问一次即可；超时自行放弃，不拖住其他源。
    if let Some(hwnd) = query.arke {
        dirs.splice(..0, arke::collect(hwnd, app.host));
    }
    show_directories(query.dialog, query.resume, revision, dirs);
}

unsafe fn show_directories(
    hwnd: HWND,
    resume: bool,
    revision: u64,
    mut dirs: Vec<sources::Directory>,
) {
    let h = hwnd.0 as isize;
    let (pid, tid, toolbars, breadcrumb, is_wps, uia) = {
        let state = app();
        let Some(session) = state.session.as_ref().filter(|s| s.hwnd == h) else {
            return;
        };
        let Some(uia) = state.uia.clone() else { return };
        (
            session.pid,
            session.tid,
            session.controls.toolbars.clone(),
            session.controls.breadcrumb,
            session.controls.wps,
            uia,
        )
    };
    let current = if is_wps {
        crate::wps::current_dir(&uia, HWND(h as *mut _))
    } else {
        dialog::read_current_dir(&uia, &toolbars, breadcrumb)
    };
    if is_wps {
        // WPS 云端模式下 current 为 None：保留已有候选，不清空
        if current.is_some() {
            dirs.splice(..0, sources::collect_explorer());
        }
    } else if current.is_some() {
        dirs.splice(..0, sources::collect_explorer());
    } else {
        dirs.clear();
    }
    // UIA 和 Shell COM 可能让消息先被处理。此处确认查询期间没有切走或发起新一轮。
    let state = app();
    if state.directory_revision != revision {
        return;
    }
    let (list, automatic) = sources::sort_and_dedup(dirs, &state.mru, state.last_manager);
    if resume {
        if let (Some(target), Some(current)) = (automatic, current) {
            if dialog::norm(&target) != dialog::norm(&current) {
                jump_and_refresh(h, &target, true);
                return;
            }
        }
    }
    if list.is_empty() {
        log::log("无目录", &format!("hwnd={}，空态显示", dialog::hwnd_str(h)));
    }
    popup::show(state, h, pid, tid, list);
}

// ---------- 点击跳转 ----------

pub unsafe fn on_item_click(idx: usize) {
    let app = app();
    if app.busy {
        return; // 跳转进行中，忽略连点
    }
    let (path, dlg) = {
        let Some(p) = app.popup.as_ref() else { return };
        let Some(path) = p.items.get(idx) else { return }; // 空态行 idx 越界 → 忽略
        let Some(s) = app.session.as_ref() else {
            return;
        };
        if s.hwnd != p.dialog {
            return;
        }
        (path.clone(), p.dialog)
    };
    cancel_directory_query(app);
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
        let Some(s) = app.session.as_ref() else {
            return;
        };
        if s.hwnd != dlg {
            return;
        }
        (app.uia.clone().unwrap(), s.controls.clone())
    };
    // 发起跳转时对话框必然是前台（点击浮层 / 重聚焦自动跳）；
    // 跳转期间 away 置位表示用户真切去了别的进程
    app.away = false;
    app.busy = true;
    let dialog_hwnd = HWND(dlg as *mut _);
    let out = dialog::jump(&uia, dialog_hwnd, &controls, path);
    match &out {
        dialog::JumpOutcome::Success => {
            let tag = if auto { "自动成功" } else { "成功" };
            log::log(tag, &format!("hwnd={} -> {}", dialog::hwnd_str(dlg), path));
        }
        dialog::JumpOutcome::NotConsumed => {
            let m = format!(
                "hwnd={} -> {} 对话框未消费输入（2s）{}",
                dialog::hwnd_str(dlg),
                path,
                if auto { "（自动跳转）" } else { "" }
            );
            log::log("失败", &m);
            balloon(&m);
        }
        dialog::JumpOutcome::SendFail(s) => {
            let m = format!("hwnd={} -> {} 发送失败：{}", dialog::hwnd_str(dlg), path, s);
            log::log("失败", &m);
            balloon(&m);
        }
        dialog::JumpOutcome::DialogGone => {
            log::log(
                "疑似成功",
                &format!("hwnd={} 跳转中对话框已关闭", dialog::hwnd_str(dlg)),
            );
        }
    }
    // 打开型对话框导航后可能重建控件，保存新句柄供下一次切回和点选使用。
    let state = crate::app();
    let controls = IsWindow(Some(dialog_hwnd))
        .as_bool()
        .then(|| dialog::resolve(dialog_hwnd));
    state.away = false;
    state.busy = false;
    let Some(session) = state.session.as_mut().filter(|s| s.hwnd == dlg) else {
        return;
    };
    let Some(controls) = controls else { return };
    match controls {
        ResolveOutcome::FileDialog(controls) => session.controls = controls,
        _ => return,
    }
    // 跳转期间用户切去别的进程：不重取列表、不重显浮层，切回时 resume 分支自己触发。
    if GetForegroundWindow() == dialog_hwnd {
        request_directories(dialog_hwnd, false);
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

unsafe fn register_class(name: &[u16], proc: WNDPROC, style: WNDCLASS_STYLES) -> u16 {
    let inst = GetModuleHandleW(None).unwrap_or_default();
    let wc = WNDCLASSW {
        style,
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
        register_class(&host_name, Some(host_proc), Default::default());
        // 首次运行把内置规则释放到用户目录，方便照着改（docs/adapters.md §1）
        rules::seed_user_rules();
        // 浮层没有边框，用系统投影把它和桌面分开。
        register_class(&popup_name, Some(popup::popup_proc), CS_DROPSHADOW);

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
        nid.hIcon = icon::tray(icon::taskbar_is_light())
            .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());
        write_wstr(&mut nid.szTip, "CtrlG 目录浮层（MVP）");

        let mut app = App {
            host,
            tray_icon: Some(nid.hIcon),
            uia,
            seq: 0,
            mru: HashMap::new(),
            last_manager: None,
            closed: HashSet::new(),
            session: None,
            pending: None,
            directory_query: None,
            directory_revision: 0,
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
        let tray_added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        if !tray_added {
            log::log("失败", "托盘图标添加失败（仍可运行）");
        }

        // 启动即扫当前前台（对话框先于本程序出现的情况）
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && fg.0 as isize != 0 {
            handle_foreground(fg, None);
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
        if let Some(icon) = app.tray_icon.take() {
            icon::destroy(icon);
        }
        log::log("退出", "bye");
        CoUninitialize();
    }
}
