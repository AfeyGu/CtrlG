//! Arke 目录来源：走它自带的集成 API（`docs/integration.md`，格式版本 1）。
//! 向任一 `ArkeWindow` 发一条 `WM_COPYDATA` 请求，Arke 在处理该消息的过程中把应答发回本进程，
//! 内容是一个进程全部窗口、标签与窗格的位置。请求和应答都是 UTF-8 JSON，不注入、不起进程。

use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

use crate::dialog::class_of;
use crate::sources::{is_usable_directory, Directory};

pub const WINDOW_CLASS: &str = "ArkeWindow";
/// 请求方与应答方约定的 dwData（"ARKE" 的小端字节）。
const TAG: usize = 0x454B_5241;
/// 只要目录，不要选中项：选中上千个文件时应答会到兆级（集成文档的建议）。
const REQUEST: &[u8] = br#"{"v":1,"cmd":"state","selection":false}"#;
/// 本机实测应答 0.5ms。给一时无响应的实例留余量，超时即本轮不收这个源。
const TIMEOUT: Duration = Duration::from_millis(150);
/// 应答长度上限，防止异常来源把内存撑爆（只取目录的应答通常不到 1KB）。
const MAX_REPLY: u32 = 4 << 20;

static REPLY: Mutex<Option<String>> = Mutex::new(None);
/// 只有本轮请求正在等待时才收应答：上一轮超时后迟到的应答因此进不来。
static WAITING: AtomicBool = AtomicBool::new(false);

/// 宿主窗口过程里的应答接收。返回 true 表示这条 `WM_COPYDATA` 是本次请求的应答。
/// 直接调用自窗口过程（发送方阻塞在我们自己的消息循环里），不碰 `App`。
pub unsafe fn receive(lp: LPARAM) -> bool {
    if lp.0 == 0 || !WAITING.load(Ordering::Acquire) {
        return false;
    }
    let data = &*(lp.0 as *const COPYDATASTRUCT);
    if data.dwData != TAG || data.lpData.is_null() || data.cbData == 0 || data.cbData > MAX_REPLY {
        return false;
    }
    let bytes = std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize);
    if let Ok(mut slot) = REPLY.lock() {
        // 同一轮里若先到一条迟到的旧应答，后来的这条会覆盖它：取最后一条。
        *slot = Some(String::from_utf8_lossy(bytes).into_owned());
    }
    true
}

/// 最前面的 Arke 主窗口（Z 序第一个类名与进程名都对得上的）。未运行时为 None。
/// 应答里带这个进程的全部窗口，所以向哪一个发都一样。
pub unsafe fn window() -> Option<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, out: LPARAM) -> BOOL {
        if class_of(hwnd) == WINDOW_CLASS && is_arke_process(hwnd) {
            *(out.0 as *mut Option<HWND>) = Some(hwnd);
            return false.into();
        }
        true.into()
    }
    let mut found: Option<HWND> = None;
    let _ = EnumWindows(
        Some(visit),
        LPARAM(&mut found as *mut Option<HWND> as isize),
    );
    found
}

/// 窗口类名谁都能注册，再核对进程可执行文件名，免得把请求发给无关进程。
unsafe fn is_arke_process(hwnd: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return false;
    };
    let mut name = vec![0u16; 1024];
    let mut length = name.len() as u32;
    let result = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(name.as_mut_ptr()),
        &mut length,
    );
    let _ = CloseHandle(process);
    if result.is_err() {
        return false;
    }
    let image = std::ffi::OsString::from_wide(&name[..length as usize]);
    Path::new(&image)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.to_ascii_lowercase().starts_with("arke"))
}

/// 读一次 Arke 的全部窗口与标签目录。`host` 是本进程用来接收应答的窗口。
pub unsafe fn collect(hwnd: HWND, host: HWND) -> Vec<Directory> {
    let Some(reply) = ask(hwnd, host) else {
        return Vec::new();
    };
    match parse_state(&reply) {
        Some(dirs) => dirs,
        None => {
            crate::log::log("降级", "Arke 应答无法解析，本次不收这个源");
            Vec::new()
        }
    }
}

unsafe fn ask(hwnd: HWND, host: HWND) -> Option<String> {
    if let Ok(mut slot) = REPLY.lock() {
        *slot = None;
    }
    let data = COPYDATASTRUCT {
        dwData: TAG,
        cbData: REQUEST.len() as u32,
        lpData: REQUEST.as_ptr() as *mut _,
    };
    let mut result = 0usize;
    // 不能带 SMTO_BLOCK：应答是 Arke 在处理本条消息期间发回本线程的**发送消息**，
    // 只有挂起等待期间仍照常派发发送消息（不带 SMTO_BLOCK 的默认行为）才收得到。
    // 实测带 SMTO_BLOCK 会与 Arke 互相等死，直到超时。
    WAITING.store(true, Ordering::Release);
    let sent = SendMessageTimeoutW(
        hwnd,
        WM_COPYDATA,
        WPARAM(host.0 as usize),
        LPARAM(&data as *const _ as isize),
        SMTO_ABORTIFHUNG,
        TIMEOUT.as_millis() as u32,
        Some(&mut result),
    );
    WAITING.store(false, Ordering::Release);
    let reply = REPLY.lock().ok().and_then(|mut slot| slot.take());
    if sent.0 == 0 && reply.is_none() {
        // 提权进程之间 Windows 不放行 WM_COPYDATA；只记日志，不打扰。
        crate::log::log(
            "降级",
            "Arke 未应答（若以管理员身份运行，跨权限级收不到消息）",
        );
    }
    reply
}

/// `state` 应答 → 候选目录。每个窗口的每个标签、每个窗格各算一条。
/// `active` 标**每个窗口各自**「激活标签的活动窗格」（同 Opus 每窗一个）：后台窗口也要标，
/// 因为切回时用哪个窗口由 CtrlG 的最近获焦顺序决定，不能预先只留一个。
/// `kind` 不是 `folder` 的位置（主页、搜索、回收站、远端）与打不开的路径直接跳过。
fn parse_state(json: &str) -> Option<Vec<Directory>> {
    let root: serde_json::Value = serde_json::from_str(json).ok()?;
    let windows = root.get("windows")?.as_array()?;
    let mut dirs = Vec::new();
    for window in windows {
        let Some(hwnd) = window
            .get("hwnd")
            .and_then(|v| v.as_str())
            .and_then(parse_hwnd)
        else {
            continue;
        };
        let Some(tabs) = window.get("tabs").and_then(|v| v.as_array()) else {
            continue;
        };
        for tab in tabs {
            let tab_active = flag(tab, "active");
            let Some(panes) = tab.get("panes").and_then(|v| v.as_array()) else {
                continue;
            };
            for pane in panes {
                let Some(location) = pane.get("location") else {
                    continue;
                };
                if location.get("kind").and_then(|v| v.as_str()) != Some("folder") {
                    continue;
                }
                let Some(path) = location.get("path").and_then(|v| v.as_str()) else {
                    continue;
                };
                // Arke 用正斜杠写路径（`C:/Users/me`）。先归一成反斜杠再判定：本程序其余环节
                // （is_abs_path、拼尾分隔符、去重键）都按反斜杠写，拿原串验会漏掉这类目录。
                let path = path.replace('/', "\\");
                if !is_usable_directory(&path) {
                    continue;
                }
                dirs.push(Directory {
                    hwnd,
                    path,
                    active: tab_active && flag(pane, "active"),
                });
            }
        }
    }
    Some(dirs)
}

fn flag(value: &serde_json::Value, key: &str) -> bool {
    value.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// `hwnd` 是十六进制串（形如 `"0x1A2B3C"`）。
fn parse_hwnd(text: &str) -> Option<isize> {
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))?;
    isize::from_str_radix(hex, 16)
        .ok()
        .filter(|value| *value != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 用两个真实存在的目录构造应答，避免依赖具体机器路径之外的东西。
    fn dirs() -> (String, String) {
        let first = std::env::temp_dir();
        let second = std::env::current_dir().expect("当前目录");
        (
            first.to_string_lossy().into_owned(),
            second.to_string_lossy().into_owned(),
        )
    }

    /// 全部窗口、全部标签、两栏两个窗格都进列表；每个窗口各标自己「激活标签的活动窗格」。
    #[test]
    fn state_reply_lists_every_tab_and_pane_and_marks_each_window_s_own_active_pane() {
        let (a, b) = dirs();
        let json = serde_json::json!({
            "v": 1,
            "windows": [
                { "hwnd": "0x20", "active": true, "tabs": [
                    { "active": false, "panes": [
                        { "active": true, "location": { "kind": "folder", "path": a } } ] },
                    { "active": true, "panes": [
                        { "active": true, "location": { "kind": "folder", "path": b } },
                        { "active": false, "location": { "kind": "folder", "path": a } } ] } ] },
                { "hwnd": "0x10", "active": false, "tabs": [
                    { "active": true, "panes": [
                        { "active": true, "location": { "kind": "folder", "path": a } } ] } ] }
            ]
        })
        .to_string();
        let dirs = parse_state(&json).unwrap();
        let paths: Vec<_> = dirs.iter().map(|dir| dir.path.as_str()).collect();
        assert_eq!(paths, vec![a.as_str(), b.as_str(), a.as_str(), a.as_str()]);
        // 每个窗口各标一条：0x20 的 b、0x10 的 a。哪个窗口最终决定自动跳转由最近获焦顺序定，
        // 后台窗口同样要标，否则切回那个窗口时就失去了目标。
        let active: Vec<_> = dirs.iter().filter(|dir| dir.active).collect();
        assert_eq!(active.len(), 2);
        assert_eq!(
            (active[0].hwnd, active[0].path.as_str()),
            (0x20, b.as_str())
        );
        assert_eq!(
            (active[1].hwnd, active[1].path.as_str()),
            (0x10, a.as_str())
        );
    }

    /// Arke 用正斜杠写路径；归一成反斜杠后既能通过绝对路径判据，也能正常拼尾分隔符。
    #[test]
    fn state_reply_normalizes_forward_slashes_so_the_folder_survives() {
        let windows_dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let slashed = windows_dir.replace('\\', "/");
        assert!(
            slashed.contains('/'),
            "系统盘根路径应为反斜杠，测试前提不成立"
        );
        let json = serde_json::json!({
            "v": 1,
            "windows": [{ "hwnd": "0x50", "active": true, "tabs": [
                { "active": true, "panes": [
                    { "active": true, "location": { "kind": "folder", "path": slashed } } ] }] }]
        })
        .to_string();
        let dirs = parse_state(&json).unwrap();
        assert_eq!(dirs.len(), 1, "正斜杠路径不该被判成非绝对路径而丢掉");
        assert_eq!(dirs[0].path, windows_dir);
        assert!(crate::dialog::is_abs_path(&dirs[0].path));
        assert!(dirs[0].active);
    }

    /// 激活标签的活动窗格不是普通文件夹时（主页、搜索、回收站、远端），窗口就没有可自动跳转的目录。
    #[test]
    fn state_reply_marks_nothing_active_when_the_active_pane_is_not_a_folder() {
        let (a, _) = dirs();
        let json = serde_json::json!({
            "v": 1,
            "windows": [{ "hwnd": "0x30", "active": true, "tabs": [
                { "active": false, "panes": [
                    { "active": true, "location": { "kind": "folder", "path": a } } ] },
                { "active": true, "panes": [
                    { "active": true, "location": { "kind": "home" } },
                    { "active": false, "location": { "kind": "remote", "url": "sftp://host/home" } } ] } ] }]
        })
        .to_string();
        let dirs = parse_state(&json).unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].path, a);
        assert!(!dirs[0].active);
    }

    /// 主页、搜索、回收站、远端位置和打不开的路径都不进候选。
    #[test]
    fn state_reply_skips_virtual_locations_and_missing_folders() {
        let (a, _) = dirs();
        let missing = std::env::temp_dir().join("ctrlg-arke-no-such-folder");
        let json = serde_json::json!({
            "v": 1,
            "windows": [{ "hwnd": "0x40", "active": true, "tabs": [
                { "active": true, "panes": [
                    { "active": true, "location": { "kind": "search", "query": "x" } },
                    { "active": false, "location": { "kind": "folder", "path": missing } },
                    { "active": false, "location": { "kind": "recycle_bin" } },
                    { "active": false, "location": { "kind": "other" } },
                    { "active": false, "location": { "kind": "folder", "path": a } } ] }] }]
        })
        .to_string();
        let dirs = parse_state(&json).unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].path, a);
    }

    /// 应答不是这份格式（坏 JSON、缺 windows、hwnd 读不出）时整体降级，不猜。
    #[test]
    fn state_reply_gives_up_on_a_reply_that_is_not_the_documented_format() {
        assert!(parse_state("{").is_none());
        assert!(parse_state("[]").is_none());
        assert!(parse_state(r#"{"v":1}"#).is_none());
        let unknown = parse_state(
            r#"{"v":1,"windows":[{"hwnd":"nope","active":true,"tabs":[]},
                {"hwnd":"0x0","active":true,"tabs":[]}]}"#,
        );
        assert_eq!(unknown.unwrap().len(), 0);
        assert_eq!(parse_state(r#"{"v":1,"windows":[]}"#).unwrap().len(), 0);
    }
}
