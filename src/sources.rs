//! L1 取路径层（最小版）：IShellWindows 枚举 Explorer 打开的目录，
//! 前台激活顺序近似 MRU，绝对目录过滤 + 去重 + 排除对话框当前目录。
//! 只覆盖 Explorer 源（DESIGN.md 5.2 的多源平权在 MVP 只交 Explorer 这一个源）。

use std::collections::{HashMap, HashSet};

use windows::core::{Interface, PCWSTR, PWSTR, GUID};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, PathCreateFromUrlW, PathIsDirectoryW};

use crate::dialog::{class_of, is_abs_path, norm};

/// CLSID_ShellWindows（exdisp.h DECLSPEC_UUID 实值；windows crate 0.59 未导出，手工等值）
const CLSID_SHELL_WINDOWS: GUID = GUID::from_values(
    0x9BA05972,
    0xF6A8,
    0x11CF,
    [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39],
);

/// 返回按 MRU 排序、去重、排除 exclude 后的目录列表。
pub unsafe fn collect(mru: &HashMap<isize, u64>, exclude: Option<&str>) -> Vec<String> {
    let mut out: Vec<(String, u64)> = Vec::new();
    let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL) else {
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
        let Ok(bw) = disp.cast::<IWebBrowserApp>() else { continue };
        // 桌面项 HWND=0；非文件窗口类不符
        let hv = match bw.HWND() {
            Ok(h) => h.0 as isize,
            Err(_) => continue,
        };
        if hv == 0 {
            continue;
        }
        let hwnd = HWND(hv as *mut _);
        let cls = class_of(hwnd);
        if cls != "CabinetWClass" && cls != "ExploreWClass" {
            continue;
        }
        let Ok(url) = bw.LocationURL() else { continue };
        let urls = url.to_string();
        if urls.is_empty() {
            continue;
        }
        let Some(path) = url_to_path(&urls) else { continue };
        if !is_abs_path(&path) {
            continue;
        }
        let mut pw: Vec<u16> = path.encode_utf16().collect();
        pw.push(0);
        if !PathIsDirectoryW(PCWSTR::from_raw(pw.as_ptr())).as_bool() {
            continue;
        }
        let order = mru.get(&hv).copied().unwrap_or(0);
        out.push((path, order));
    }
    // 激活序号大的在前；稳定排序保证同序号按枚举序
    out.sort_by(|a, b| b.1.cmp(&a.1));
    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::new();
    for (p, _) in out {
        let k = norm(&p);
        if !seen.insert(k.clone()) {
            continue;
        }
        if let Some(e) = exclude {
            if norm(e) == k {
                continue;
            }
        }
        result.push(p);
    }
    result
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
        hr.is_ok().then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}
