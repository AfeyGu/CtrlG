//! L3 归一化 + L4 执行层（最小版）：
//! 识别：#32770 + 可见 SHELLDLL_DefView + 可见 IDOK + 文件名框三规则（判据照 Pane FolderJumpPolicy.h，零注入）。
//! 跳转：WM_SETTEXT(带尾斜杠) → CBN_EDITCHANGE(发往 ComboBox 的父窗口) → WM_COMMAND(IDOK)
//!       → 轮询「文件名框文本已变 && 视图就绪」→ 地址栏读回比对 → 恢复原文件名。
//! 消息全部走 SendMessageTimeoutW(SMTO_ABORTIFHUNG|SMTO_BLOCK, 1.5s) 定向发送。

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use std::os::windows::ffi::OsStrExt;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Shell::{
    FOLDERID_Contacts, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
    FOLDERID_Favorites, FOLDERID_Links, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_RoamingAppData, FOLDERID_SavedGames, FOLDERID_SavedPictures, FOLDERID_Videos,
    PathIsDirectoryW, SHGetFileInfoW, SHGetKnownFolderPath, SHFILEINFOW, SHGFI_DISPLAYNAME,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, GetDlgCtrlID, GetDlgItem, GetParent, IsWindow,
    IsWindowVisible, SendMessageTimeoutW, SetForegroundWindow, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    WM_GETTEXT, WM_GETTEXTLENGTH, WM_SETTEXT,
};

use crate::{pump, uia};

pub const IDOK: i32 = 1;
const CBN_EDITCHANGE: u32 = 5;
const WM_COMMAND: u32 = 0x0111;

#[derive(Clone)]
pub struct DlgControls {
    /// WPS 这类 Qt 自绘对话框：没有 HWND 控件，读写全走 UIA
    pub wps: bool,
    pub defview: HWND,
    pub ok: HWND,
    pub edit: HWND,
    /// 文件名框 Edit 的父 ComboBox（新式对话框存在；FloatNotifySink 规则下为 None）
    pub combo: Option<HWND>,
    /// ToolbarWindow32 (ID 1001) 候选，地址栏在其中
    pub toolbars: Vec<HWND>,
    /// 「保存于/查找范围」组合框（AutoCAD 式面包屑），地址栏读不到时用它还原目录
    pub breadcrumb: Option<HWND>,
}

pub enum ResolveOutcome {
    /// 签名完整的文件对话框（可服务）
    FileDialog(DlgControls),
    /// 有 DefView+IDOK 但没有可唯一定位的文件名框（如选文件夹型，或文件名框歧义）——不接管
    DialogNoFilename,
    /// 不是本工具认识的对话框
    NotDialog,
}

struct CtrlInfo {
    hwnd: HWND,
    parent: HWND,
    cls: String,
    id: i32,
    vis: bool,
}

/// 窗口标题（规则匹配用）。
pub fn title_of(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

pub fn class_of(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

unsafe fn children_of(hwnd: HWND) -> Vec<CtrlInfo> {
    unsafe extern "system" fn proc(h: HWND, lp: LPARAM) -> windows::Win32::Foundation::BOOL {
        let list = &mut *(lp.0 as *mut Vec<CtrlInfo>);
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        list.push(CtrlInfo {
            hwnd: h,
            parent: GetParent(h).unwrap_or_default(),
            cls: String::from_utf16_lossy(&buf[..n.max(0) as usize]),
            id: GetDlgCtrlID(h),
            vis: IsWindowVisible(h).as_bool(),
        });
        windows::Win32::Foundation::BOOL(1)
    }
    let mut list: Vec<CtrlInfo> = Vec::new();
    let lp = LPARAM(&mut list as *mut Vec<CtrlInfo> as isize);
    let cb: unsafe extern "system" fn(HWND, LPARAM) -> windows::Win32::Foundation::BOOL = proc;
    let _ = EnumChildWindows(Some(hwnd), Some(cb), lp);
    list
}

/// 控件树快照（给规则引擎用）。
pub(crate) unsafe fn ctrl_snapshot(hwnd: HWND) -> Vec<crate::rules::Ctrl> {
    children_of(hwnd)
        .into_iter()
        .map(|c| crate::rules::Ctrl {
            hwnd: c.hwnd,
            parent: c.parent,
            class: c.cls,
            id: c.id,
            visible: c.vis,
        })
        .collect()
}

/// 规则引擎兜底：内置规则匹配成功时，用规则里的定位器解析控件。
fn from_rules(hwnd: HWND, cs: &[CtrlInfo]) -> Option<DlgControls> {
    let ctrls: Vec<crate::rules::Ctrl> = cs
        .iter()
        .map(|c| crate::rules::Ctrl {
            hwnd: c.hwnd,
            parent: c.parent,
            class: c.cls.clone(),
            id: c.id,
            visible: c.vis,
        })
        .collect();
    let class = class_of(hwnd);
    if let Some(rule) = crate::rules::most_specific(crate::rules::effective_rules(), &class, &ctrls)
    {
        let pick = |name: &str| -> Vec<HWND> {
            rule.targets
                .get(name)
                .map(|spec| {
                    spec.locators()
                        .iter()
                        .flat_map(|loc| crate::rules::resolve_target(loc, &ctrls))
                        .collect()
                })
                .unwrap_or_default()
        };
        let filename = pick("filenameEdit");
        let Some(&edit) = filename.first() else {
            return None;
        };
        let ok = pick("submit")
            .first()
            .copied()
            .unwrap_or_else(|| unsafe { GetDlgItem(Some(hwnd), IDOK).unwrap_or_default() });
        let parent = unsafe { GetParent(edit).unwrap_or_default() };
        let combo = (class_of(parent) == "ComboBox").then_some(parent);
        let toolbars = pick("addressBar");
        let defview = ctrls
            .iter()
            .find(|c| c.visible && c.class == "SHELLDLL_DefView")
            .map(|c| c.hwnd)
            .unwrap_or_default();
        crate::log::log(
            "规则",
            &format!("{} 接管 hwnd={:#x}", rule.id, hwnd.0 as isize),
        );
        let breadcrumb = pick("breadcrumb").first().copied();
        return Some(DlgControls {
            wps: false,
            defview,
            ok,
            edit,
            combo,
            toolbars,
            breadcrumb,
        });
    }
    None
}

/// 文件对话框识别（Pane FolderJumpPolicy.h 三条文件名框规则的逐句移植，歧义不接管）。
pub fn resolve(hwnd: HWND) -> ResolveOutcome {
    unsafe {
        if class_of(hwnd) != "#32770" {
            if crate::rules::matched(hwnd).is_some_and(|rule| crate::rules::is_uia(&rule)) {
                return ResolveOutcome::FileDialog(DlgControls {
                    wps: true,
                    defview: HWND::default(),
                    ok: HWND::default(),
                    edit: HWND::default(),
                    combo: None,
                    toolbars: Vec::new(),
                    breadcrumb: None,
                });
            }
            return ResolveOutcome::NotDialog;
        }
        let cs = children_of(hwnd);
        let shell = cs.iter().any(|c| c.vis && c.cls == "SHELLDLL_DefView");
        let accept = cs
            .iter()
            .any(|c| c.vis && c.cls == "Button" && c.id == IDOK);
        if !shell || !accept {
            return ResolveOutcome::NotDialog;
        }
        // 规则一：可见 Edit (id 0x480)
        let mut edit: Option<HWND> = None;
        for c in &cs {
            if c.vis && c.cls == "Edit" && c.id == 0x480 {
                edit = Some(c.hwnd);
                break;
            }
        }
        // 规则二：可见 Edit，父为可见 ComboBox (id 0x47c)
        if edit.is_none() {
            'outer: for c in &cs {
                if c.vis && c.cls == "Edit" {
                    for p in &cs {
                        if p.vis && p.hwnd == c.parent && p.cls == "ComboBox" && p.id == 0x47c {
                            edit = Some(c.hwnd);
                            break 'outer;
                        }
                    }
                }
            }
        }
        // 规则三：FloatNotifySink 下唯一可见 Edit(1001)/ComboBox(0) 候选，歧义不接管
        if edit.is_none() {
            let mut cand: Option<HWND> = None;
            for c in &cs {
                if c.vis && c.cls == "Edit" && c.id == 1001 {
                    for p in &cs {
                        if p.vis && p.hwnd == c.parent && p.cls == "ComboBox" && p.id == 0 {
                            for s in &cs {
                                if s.vis && s.hwnd == p.parent && s.cls == "FloatNotifySink" {
                                    if cand.is_some() {
                                        return ResolveOutcome::DialogNoFilename;
                                    }
                                    cand = Some(c.hwnd);
                                }
                            }
                        }
                    }
                }
            }
            edit = cand;
        }
        // 内置规则兜底：三条硬判据都不命中时，交给规则引擎（docs/adapters.md）
        if edit.is_none() {
            if let Some(controls) = from_rules(hwnd, &cs) {
                return ResolveOutcome::FileDialog(controls);
            }
        }
        let Some(edit) = edit else {
            return ResolveOutcome::DialogNoFilename;
        };
        let parent = GetParent(edit).unwrap_or_default();
        let combo = if class_of(parent) == "ComboBox" {
            Some(parent)
        } else {
            None
        };
        let toolbars = cs
            .iter()
            .filter(|c| c.vis && c.cls == "ToolbarWindow32" && c.id == 1001)
            .map(|c| c.hwnd)
            .collect();
        let defview = cs
            .iter()
            .find(|c| c.vis && c.cls == "SHELLDLL_DefView")
            .map(|c| c.hwnd)
            .unwrap_or_default();
        let ok = GetDlgItem(Some(hwnd), IDOK).unwrap_or_default();
        ResolveOutcome::FileDialog(DlgControls {
            wps: false,
            defview,
            ok,
            edit,
            combo,
            toolbars,
            breadcrumb: None,
        })
    }
}

// ---------- 跳转 ----------

pub enum JumpOutcome {
    Success,
    /// IDOK 后 2s 内地址栏未到达目标（导航未发生）
    NotConsumed,
    /// 发送失败（UIPI / 窗口失效等），附带原因
    SendFail(String),
    /// 跳转过程中对话框关闭
    DialogGone,
}

/// 解析失败/窗口失效时用旧的
pub(crate) fn fresh_controls(dialog: HWND) -> Option<DlgControls> {
    match resolve(dialog) {
        ResolveOutcome::FileDialog(c) => Some(c),
        _ => None,
    }
}

/// 手动点击跳转：写入 → 触发 → 地址栏读回比对（每 tick 重解析控件树，容忍对话框导航时重建控件）
/// → 等对话框自身回填落定 → 用当前 Edit 恢复原文件名。
/// 失败路径同样恢复原文件名（防目录路径残留在文件名框）。
pub unsafe fn jump(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    dialog: HWND,
    c: &DlgControls,
    target: &str,
) -> JumpOutcome {
    let mut tw: Vec<u16> = target.encode_utf16().collect();
    tw.push(0);
    if !PathIsDirectoryW(PCWSTR::from_raw(tw.as_ptr())).as_bool() {
        return JumpOutcome::SendFail("目标不是目录".into());
    }
    if !IsWindow(Some(dialog)).as_bool() || !IsWindowEnabled(dialog).as_bool() {
        return JumpOutcome::SendFail("对话框不可用".into());
    }
    // 原地短路：目标 == 对话框当前目录时不做任何写入（用户决策：列表不去重当前目录，
    // 点当前所在目录视为幂等成功）
    if let Some(cur) = read_current_dir(uia, &c.toolbars, c.breadcrumb) {
        if norm(&cur) == norm(target) {
            return JumpOutcome::Success;
        }
    }
    // 规则引擎接管：内置规则定义了步骤时按规则执行（docs/adapters.md）
    if let Some(rule) = crate::rules::matched(dialog) {
        if let Some(out) = crate::rules::run(uia, dialog, c, &rule, target) {
            crate::log::log(
                "规则",
                &format!("{} 执行跳转 hwnd={:#x}", rule.id, dialog.0 as isize),
            );
            return out;
        }
    }
    if c.wps {
        // 有规则就走规则（WPS 的步骤写在 wps-save-as.json 里），没有则退回内置实现
        if let Some(rule) = crate::rules::matched(dialog) {
            if let Some(out) = crate::rules::run(uia, dialog, c, &rule, target) {
                crate::log::log(
                    "规则",
                    &format!("{} 执行跳转 hwnd={:#x}", rule.id, dialog.0 as isize),
                );
                return out;
            }
        }
        return crate::wps::jump(uia, dialog, target);
    }
    let Some(original) = get_text(c.edit) else {
        return JumpOutcome::SendFail("读原文件名失败".into());
    };
    let mut folder = target.to_string();
    if !folder.ends_with('\\') {
        folder.push('\\');
    }
    if !set_text(c.edit, &folder) {
        return JumpOutcome::SendFail("写入文件名框失败(权限?)".into());
    }
    // WM_SETTEXT 不产生编辑通知，补 CBN_EDITCHANGE：发给 ComboBox 的父窗口（Pane WriteFilename）
    if let Some(combo) = c.combo {
        let id = GetDlgCtrlID(combo);
        let gp = GetParent(combo).unwrap_or_default();
        let wp = WPARAM(((id as usize) & 0xFFFF) | ((CBN_EDITCHANGE as usize) << 16));
        if send(gp, WM_COMMAND, wp, LPARAM(combo.0 as isize)).is_none() {
            return JumpOutcome::SendFail("CBN_EDITCHANGE 发送失败".into());
        }
    }
    // 触发导航：WM_COMMAND(IDOK, BN_CLICKED)，lParam=真实按钮句柄
    let ok = if c.ok.0 as isize == 0 {
        GetDlgItem(Some(dialog), IDOK).unwrap_or_default()
    } else {
        c.ok
    };
    let wp = WPARAM((IDOK as usize) & 0xFFFF);
    if send(dialog, WM_COMMAND, wp, LPARAM(ok.0 as isize)).is_none() {
        return JumpOutcome::SendFail("IDOK 发送失败".into());
    }
    // 阶段一：轮询地址栏读回 == 目标。原句柄优先（保存型实测跨导航存活），
    // 失效/读不回时重解析控件树（打开型对话框导航时会重建 Edit/工具栏）。
    let target_norm = norm(target);
    let deadline = Instant::now() + Duration::from_millis(2000);
    let mut navigated = false;
    while Instant::now() < deadline {
        if !IsWindow(Some(dialog)).as_bool() {
            break;
        }
        let mut matched = false;
        if let Some(a) = read_current_dir(uia, &c.toolbars, c.breadcrumb) {
            if norm(&a) == target_norm {
                matched = true;
            }
        }
        if !matched {
            if let Some(fc) = fresh_controls(dialog) {
                if let Some(a) = read_current_dir(uia, &fc.toolbars, fc.breadcrumb) {
                    if norm(&a) == target_norm {
                        matched = true;
                    }
                }
            }
        }
        if matched {
            navigated = true;
            break;
        }
        pump();
        windows::Win32::System::Threading::Sleep(30);
    }
    if !navigated {
        return if IsWindow(Some(dialog)).as_bool() {
            JumpOutcome::NotConsumed
        } else {
            JumpOutcome::DialogGone
        };
    }
    // 阶段二：等对话框自身的回填落定（文本脱离写入值；另存为会回填 SetFileName 预填值），
    // 再恢复原文件名，避免被回填覆盖。原句柄优先，失效则用重解析的新 Edit。超时也照常恢复。
    let deadline2 = Instant::now() + Duration::from_millis(600);
    let mut restore_edit = None;
    while Instant::now() < deadline2 {
        if !IsWindow(Some(dialog)).as_bool() {
            break;
        }
        let edit = if IsWindow(Some(c.edit)).as_bool() {
            c.edit
        } else {
            match fresh_controls(dialog) {
                Some(fc) => fc.edit,
                None => {
                    pump();
                    windows::Win32::System::Threading::Sleep(30);
                    continue;
                }
            }
        };
        if let Some(t) = get_text(edit) {
            if t != folder {
                restore_edit = Some(edit);
                break;
            }
        }
        pump();
        windows::Win32::System::Threading::Sleep(30);
    }
    // 恢复原文件名（成功路径必做；原句柄存活时优先用原句柄——保存型实测有效）
    if IsWindow(Some(dialog)).as_bool() {
        let edit = if IsWindow(Some(c.edit)).as_bool() {
            c.edit
        } else {
            restore_edit
                .or_else(|| fresh_controls(dialog).map(|fc| fc.edit))
                .unwrap_or(c.edit)
        };
        if !set_text(edit, &original) {
            return JumpOutcome::SendFail("恢复原文件名失败".into());
        }
    }
    // 恢复对话框前台（Pane Jump 同款）：点击浮层会把激活沿 owner 链转移走，
    // 不拉回则用户点完浮层无法直接继续输入文件名，浮层也无法常驻重显
    let _ = SetForegroundWindow(dialog);
    // 落点校验已在阶段一完成（地址栏读回比对，DESIGN.md 5.3）
    JumpOutcome::Success
}

// ---------- 消息收发 ----------

pub unsafe fn send(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<usize> {
    let mut r: usize = 0;
    let ok = SendMessageTimeoutW(
        h,
        msg,
        w,
        l,
        SMTO_ABORTIFHUNG | SMTO_BLOCK,
        1500,
        Some(&mut r),
    );
    if ok.0 != 0 {
        Some(r)
    } else {
        None
    }
}

pub unsafe fn get_text(h: HWND) -> Option<String> {
    let len = send(h, WM_GETTEXTLENGTH, WPARAM(0), LPARAM(0))? as usize;
    if len > 32767 {
        return None;
    }
    let mut buf = vec![0u16; len + 1];
    let r = send(
        h,
        WM_GETTEXT,
        WPARAM(len + 1),
        LPARAM(buf.as_mut_ptr() as isize),
    )?;
    let used = r.min(len);
    Some(String::from_utf16_lossy(&buf[..used]))
}

pub unsafe fn set_text(h: HWND, s: &str) -> bool {
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    wide.push(0);
    matches!(send(h, WM_SETTEXT, WPARAM(0), LPARAM(wide.as_ptr() as isize)), Some(x) if x != 0)
}

// ---------- 地址栏 ----------

/// 已知文件夹「显示名 → 路径」反查表。
/// Win11 的对话框地址栏对已知文件夹只显示本地化名（「地址: 文档」），UIA 树里无完整路径；
/// 显示名经 Shell 动态获取（SHGetFileInfoW），随系统语言自适应，不硬编码。
fn known_folder_map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(|| unsafe {
        let mut m = HashMap::new();
        for id in [
            FOLDERID_Desktop,
            FOLDERID_Documents,
            FOLDERID_Downloads,
            FOLDERID_Pictures,
            FOLDERID_Music,
            FOLDERID_Videos,
            FOLDERID_Favorites,
            FOLDERID_Contacts,
            FOLDERID_Links,
            FOLDERID_SavedGames,
            FOLDERID_SavedPictures,
            FOLDERID_Profile,
            FOLDERID_RoamingAppData,
        ] {
            let Ok(pw) = SHGetKnownFolderPath(&id, Default::default(), None) else {
                continue;
            };
            let path = pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
            if path.is_empty() {
                continue;
            }
            let mut wide: Vec<u16> = path.encode_utf16().collect();
            wide.push(0);
            let mut fi = SHFILEINFOW::default();
            let r = SHGetFileInfoW(
                PCWSTR::from_raw(wide.as_ptr()),
                Default::default(),
                Some(&mut fi as *mut SHFILEINFOW),
                core::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_DISPLAYNAME,
            );
            if r == 0 {
                continue;
            }
            let len = fi
                .szDisplayName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(fi.szDisplayName.len());
            let display = String::from_utf16_lossy(&fi.szDisplayName[..len]);
            if !display.is_empty() {
                m.insert(display.to_lowercase(), path);
            }
        }
        m
    })
}

/// 已知文件夹显示名 → 真实路径（如「文档」→ C:\Users\…\Documents）。
fn resolve_display_name(name: &str) -> Option<String> {
    known_folder_map().get(&name.trim().to_lowercase()).cloned()
}

/// 从地址栏工具栏的 UIA Name 剥出路径：「地址: C:\\x」/「Address: C:\\x」/裸路径，
/// 以及已知文件夹显示名（「地址: 文档」）。
pub fn parse_address(name: &str) -> Option<String> {
    let t = name.trim();
    if let Some(p) = as_abs(t) {
        return Some(p);
    }
    for sep in ['：', ':'] {
        if let Some(pos) = t.find(sep) {
            let rest = t[pos + sep.len_utf8()..].trim_start();
            if let Some(p) = as_abs(rest) {
                return Some(p);
            }
            if let Some(p) = resolve_display_name(rest) {
                return Some(p);
            }
        }
    }
    None
}

fn as_abs(s: &str) -> Option<String> {
    if is_abs_path(s) {
        Some(s.to_string())
    } else {
        None
    }
}

pub fn is_abs_path(s: &str) -> bool {
    let b: Vec<char> = s.chars().collect();
    (b.len() > 2 && b[1] == ':' && b[2] == '\\') || s.starts_with("\\\\")
}

/// 去重键（Pane Key()）：正斜杠归一、根以上去尾斜杠、小写。
pub fn norm(p: &str) -> String {
    let mut s = p.replace('/', "\\");
    while s.chars().count() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

/// 当前目录：逐个尝试 ToolbarWindow32(1001) 候选，读回并解析为绝对路径。
pub unsafe fn read_current_dir(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    toolbars: &[HWND],
    breadcrumb: Option<HWND>,
) -> Option<String> {
    for tb in toolbars {
        if let Some(name) = uia::element_name(uia, tb.0 as isize) {
            if let Some(p) = parse_address(&name) {
                return Some(p);
            }
        }
    }
    breadcrumb.and_then(|combo| read_breadcrumb(combo))
}

/// 面包屑还原（AutoCAD 式对话框）：「保存于」组合框的条目是路径片段，
/// 先找含 `(X:)` 的项定位盘符根，其后逐段按 Shell 显示名在子目录中查找。
pub unsafe fn read_breadcrumb(combo: HWND) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{CB_GETCOUNT, CB_GETLBTEXT, CB_GETLBTEXTLEN};
    let count = send(combo, CB_GETCOUNT, WPARAM(0), LPARAM(0))? as i32;
    if count <= 0 {
        return None;
    }
    let mut segments: Vec<String> = Vec::new();
    for i in 0..count {
        let len = send(combo, CB_GETLBTEXTLEN, WPARAM(i as usize), LPARAM(0))? as usize;
        let mut buf = vec![0u16; len + 1];
        send(
            combo,
            CB_GETLBTEXT,
            WPARAM(i as usize),
            LPARAM(buf.as_mut_ptr() as isize),
        )?;
        segments.push(String::from_utf16_lossy(&buf[..len]));
    }
    let mut current: Option<std::path::PathBuf> = None;
    for seg in segments {
        if current.is_none() {
            if let Some(letter) = drive_letter(&seg) {
                current = Some(std::path::PathBuf::from(format!("{letter}:\\")));
            }
            continue;
        }
        if seg.is_empty() {
            continue;
        }
        let parent = current.unwrap();
        current = child_by_display_name(&parent, &seg);
        if current.is_none() {
            return None;
        }
    }
    let path = current?;
    let text = path.to_string_lossy().to_string();
    crate::sources::is_usable_directory(&text).then_some(text)
}

/// 从「本地磁盘 (C:)」这类条目里取出盘符。
fn drive_letter(segment: &str) -> Option<char> {
    let bytes: Vec<char> = segment.chars().collect();
    for i in 0..bytes.len() {
        if bytes[i] != '(' {
            continue;
        }
        let letter = *bytes.get(i + 1)?;
        if bytes.get(i + 2) == Some(&':')
            && bytes.get(i + 3) == Some(&')')
            && letter.is_ascii_alphabetic()
        {
            return Some(letter.to_ascii_uppercase());
        }
    }
    None
}

/// 在 parent 下按 Shell 显示名找子目录；显示名取不到时退回真实文件名比较。
fn child_by_display_name(parent: &std::path::Path, want: &str) -> Option<std::path::PathBuf> {
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if display_name(&path).as_deref() == Some(want) {
            return Some(path);
        }
    }
    for entry in std::fs::read_dir(parent).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir()
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(want))
        {
            return Some(path);
        }
    }
    None
}

fn display_name(path: &std::path::Path) -> Option<String> {
    unsafe {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR::from_raw(wide.as_ptr()),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        );
        (ok != 0).then(|| {
            String::from_utf16_lossy(info.szDisplayName.split(|&c| c == 0).next().unwrap_or(&[]))
        })
    }
}

pub fn hwnd_str(h: isize) -> String {
    format!("0x{:X}", h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_absolute_with_prefix() {
        assert_eq!(
            parse_address("地址: C:\\Users\\Afey").as_deref(),
            Some("C:\\Users\\Afey")
        );
        assert_eq!(
            parse_address("Address: D:\\a\\b").as_deref(),
            Some("D:\\a\\b")
        );
        assert_eq!(
            parse_address("C:\\直接路径").as_deref(),
            Some("C:\\直接路径")
        );
        assert_eq!(parse_address("地址: 不存在的位置名"), None);
    }

    /// 已知文件夹显示名反查自洽：任一语言系统下，「地址: <Documents 显示名>」
    /// 都必须解析回 Documents 的真实路径（本机实测补的是「文档」场景）。
    #[test]
    fn parse_known_folder_display_name() {
        unsafe {
            let pw = windows::Win32::UI::Shell::SHGetKnownFolderPath(
                &windows::Win32::UI::Shell::FOLDERID_Documents,
                Default::default(),
                None,
            )
            .expect("SHGetKnownFolderPath(Documents)");
            let docs_path = pw.to_string().expect("Documents 路径 UTF-16 解码");
            windows::Win32::System::Com::CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
            assert!(!docs_path.is_empty());

            let map = known_folder_map();
            let Some((display, _)) = map.iter().find(|(_, p)| **p == docs_path) else {
                panic!("known_folder_map 未包含 Documents: {docs_path}");
            };
            let display = display.clone();
            let parsed = parse_address(&format!("地址: {display}")).expect("应解析出完整路径");
            assert_eq!(norm(&parsed), norm(&docs_path));
        }
    }
}

#[cfg(test)]
mod breadcrumb_tests {
    use super::*;

    #[test]
    fn drive_letter_parses_localized_drive_segments() {
        assert_eq!(drive_letter("本地磁盘 (C:)"), Some('C'));
        assert_eq!(drive_letter("Local Disk (D:)"), Some('D'));
        assert_eq!(drive_letter("此电脑"), None);
        assert_eq!(drive_letter("(1:)"), None);
    }

    #[test]
    fn child_by_display_name_walks_a_real_directory() {
        let root = std::env::temp_dir().join(format!("ctrlg-crumb-{}", std::process::id()));
        let child = root.join("alpha");
        std::fs::create_dir_all(&child).expect("mkdir");
        let hit = child_by_display_name(&root, "alpha").expect("hit");
        assert_eq!(hit, child);
        assert!(child_by_display_name(&root, "missing").is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
