//! L1 取路径层：枚举 Explorer 目录并按窗口激活顺序合并各来源。

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Shell::{
    IShellWindows, IWebBrowserApp, PathCreateFromUrlW, PathIsDirectoryW,
};

use crate::dialog::{class_of, is_abs_path, norm};

/// CLSID_ShellWindows（exdisp.h DECLSPEC_UUID 实值；windows crate 0.59 未导出，手工等值）
const CLSID_SHELL_WINDOWS: GUID = GUID::from_values(
    0x9BA05972,
    0xF6A8,
    0x11CF,
    [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39],
);

pub struct Directory {
    pub hwnd: isize,
    pub path: String,
    /// 窗口当前操作的目录。双栏管理器取源栏的活动标签，用于置顶和切回时自动跳转。
    pub active: bool,
}

pub fn is_explorer_class(class: &str) -> bool {
    matches!(class, "CabinetWClass" | "ExploreWClass")
}

pub unsafe fn collect_explorer() -> Vec<Directory> {
    let mut out = Vec::new();
    let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL)
    else {
        crate::log::log("降级", "IShellWindows 创建失败");
        return Vec::new();
    };
    let count = sw.Count().unwrap_or(0).max(0);
    for i in 0..count {
        // VT_I4 索引（0.59 无 VARIANT::from 辅助，手工置位；ManuallyDrop 需显式解引用）
        let mut v: VARIANT = std::mem::zeroed();
        {
            let inner = &mut *v.Anonymous.Anonymous;
            inner.vt = VT_I4;
            inner.Anonymous.lVal = i;
        }
        let Ok(disp) = sw.Item(&v) else { continue };
        // Win11 26100 实测：窗口项 QI 不到 IWebBrowser2，只暴露 IWebBrowser(IWebBrowserApp 的基类)
        let Ok(bw) = disp.cast::<IWebBrowserApp>() else {
            continue;
        };
        // 桌面项 HWND=0；非文件窗口类不符
        let hv = match bw.HWND() {
            Ok(h) => h.0 as isize,
            Err(_) => continue,
        };
        if hv == 0 {
            continue;
        }
        let hwnd = HWND(hv as *mut _);
        if !is_explorer_class(&class_of(hwnd)) {
            continue;
        }
        let Ok(url) = bw.LocationURL() else { continue };
        let urls = url.to_string();
        if urls.is_empty() {
            continue;
        }
        let Some(path) = url_to_path(&urls) else {
            continue;
        };
        if is_usable_directory(&path) {
            out.push(Directory {
                hwnd: hv,
                path,
                active: true,
            });
        }
    }
    out
}

pub fn is_usable_directory(path: &str) -> bool {
    if !is_abs_path(path) {
        return false;
    }
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    unsafe { PathIsDirectoryW(PCWSTR::from_raw(wide.as_ptr())).as_bool() }
}

/// 列表按「窗口最近获焦倒序 → 同窗口内激活标签在前」排列，按规范化路径去重（首次出现者留下）；
/// 自动跳转只认最近获焦窗口的激活标签，取不到就放弃，不拿列表首项兜底。
pub fn sort_and_dedup(
    mut directories: Vec<Directory>,
    mru: &HashMap<isize, u64>,
    latest: Option<isize>,
) -> (Vec<String>, Option<String>) {
    let automatic = latest
        .filter(|hwnd| mru.contains_key(hwnd))
        .and_then(|hwnd| {
            directories
                .iter()
                .find(|dir| dir.hwnd == hwnd && dir.active)
                .map(|dir| dir.path.clone())
        });
    // 稳定排序：同序号的目录保持枚举顺序（Opus 侧即「激活标签打头、其余按 XML顺序」）。
    directories.sort_by_key(|dir| {
        (
            Reverse(mru.get(&dir.hwnd).copied().unwrap_or(0)),
            !dir.active,
        )
    });
    let mut seen = HashSet::new();
    let list = directories
        .into_iter()
        .map(|dir| dir.path)
        .filter(|path| seen.insert(norm(path)))
        .collect();
    (list, automatic)
}

fn url_to_path(url: &str) -> Option<String> {
    unsafe {
        let mut wide: Vec<u16> = url.encode_utf16().collect();
        wide.push(0);
        let mut buf = [0u16; 2048];
        let mut len = buf.len() as u32;
        let hr = PathCreateFromUrlW(
            PCWSTR::from_raw(wide.as_ptr()),
            PWSTR::from_raw(buf.as_mut_ptr()),
            &mut len,
            0,
        );
        hr.is_ok()
            .then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    /// CLSID_ShellWindows 尾段曾凭记忆写错（00A008A90DC5 → REGDB_E_CLASSNOTREG，真值
    /// 00A0C90A8F39）：此测试钉住 coclass 必须可激活，写错立即红。
    #[test]
    fn shell_windows_coclass_activates() {
        unsafe {
            assert!(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
            let sw = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL);
            let ok = sw.is_ok();
            CoUninitialize();
            assert!(
                ok,
                "IShellWindows 创建失败——检查 CLSID_SHELL_WINDOWS 是否仍为 exdisp.h 实值"
            );
        }
    }

    /// Win11 26100 实测：Shell 窗口项只暴露 IWebBrowserApp（QI IWebBrowser2 一律
    /// E_NOINTERFACE）。有任何窗口项时至少一项必须 QI 成 IWebBrowserApp；
    /// 枚举为空（无 explorer 窗口）则跳过。
    #[test]
    fn shell_item_casts_to_webbrowserapp() {
        unsafe {
            assert!(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
            let sw = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL)
                .expect("IShellWindows 创建失败");
            let count = sw.Count().unwrap_or(0);
            let mut cast_ok = false;
            let mut checked = 0;
            for i in 0..count {
                let mut v: VARIANT = std::mem::zeroed();
                {
                    let inner = &mut *v.Anonymous.Anonymous;
                    inner.vt = VT_I4;
                    inner.Anonymous.lVal = i;
                }
                let Ok(disp) = sw.Item(&v) else { continue };
                checked += 1;
                if disp.cast::<IWebBrowserApp>().is_ok() {
                    cast_ok = true;
                    break;
                }
            }
            CoUninitialize();
            if checked == 0 {
                println!("skip: 当前无 Shell 窗口项（无 explorer 窗口打开）");
                return;
            }
            assert!(
                cast_ok,
                "Shell 窗口项 QI IWebBrowserApp 全部失败（26100 须用基类接口）"
            );
        }
    }

    fn dir(hwnd: isize, path: &str, active: bool) -> Directory {
        Directory {
            hwnd,
            path: path.to_string(),
            active,
        }
    }

    /// 列表顺序：窗口按最近获焦倒序，同窗口内激活标签（最近点过的那个）打头。
    #[test]
    fn list_orders_by_window_mru_with_the_active_tab_first() {
        let mru = HashMap::from([(0x10isize, 5u64), (0x20isize, 9u64)]);
        let dirs = vec![
            dir(0x10, r"C:\old-active", true),
            dir(0x10, r"C:\old-background", false),
            dir(0x20, r"C:\new-background", false),
            dir(0x20, r"C:\new-active", true),
        ];
        let (list, automatic) = sort_and_dedup(dirs, &mru, Some(0x20));
        assert_eq!(
            list,
            vec![
                r"C:\new-active",
                r"C:\new-background",
                r"C:\old-active",
                r"C:\old-background"
            ]
        );
        assert_eq!(automatic.as_deref(), Some(r"C:\new-active"));
    }

    /// 同一路径出现在多个窗口时只留最近获焦那份（尾斜杠、大小写、斜杠方向都算同一路径）。
    #[test]
    fn list_dedups_keeping_the_newest_copy() {
        let mru = HashMap::from([(0x10isize, 5u64), (0x20isize, 9u64)]);
        let dirs = vec![
            dir(0x10, r"C:\Work", true),
            dir(0x20, r"c:/work/", true),
            dir(0x20, r"C:\Other", false),
        ];
        let (list, automatic) = sort_and_dedup(dirs, &mru, Some(0x20));
        assert_eq!(list, vec![r"c:/work/", r"C:\Other"]);
        assert_eq!(automatic.as_deref(), Some(r"c:/work/"));
    }

    /// 最近获焦窗口判不出激活标签（双栏源栏不唯一）时，不得拿列表首项兜底自动跳转。
    #[test]
    fn automatic_never_falls_back_to_the_list_head() {
        let mru = HashMap::from([(0x10isize, 5u64), (0x20isize, 9u64)]);
        let dirs = vec![dir(0x10, r"C:\older", true), dir(0x20, r"C:\newer", false)];
        let (list, automatic) = sort_and_dedup(dirs, &mru, Some(0x20));
        assert_eq!(list, vec![r"C:\newer", r"C:\older"]);
        assert_eq!(automatic, None);
    }
}
