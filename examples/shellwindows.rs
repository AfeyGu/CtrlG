//! 诊断样例：列出 IShellWindows 里的窗口，看 AutoCAD 等宿主的 shell 视图是否注册。

use windows::core::{w, Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, PathCreateFromUrlW};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW};

const CLSID_SHELL_WINDOWS: GUID = GUID::from_values(
    0x9BA05972,
    0xF6A8,
    0x11CF,
    [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39],
);

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn url_to_path(url: &str) -> String {
    let mut wide: Vec<u16> = url.encode_utf16().collect();
    wide.push(0);
    let mut buf = [0u16; 2048];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        PathCreateFromUrlW(
            PCWSTR::from_raw(wide.as_ptr()),
            PWSTR::from_raw(buf.as_mut_ptr()),
            &mut len,
            0,
        )
    };
    if ok.is_ok() {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        url.to_string()
    }
}

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL)
        else {
            println!("IShellWindows 创建失败");
            return;
        };
        let count = sw.Count().unwrap_or(0);
        println!("count = {count}");
        for i in 0..count {
            let mut v: VARIANT = std::mem::zeroed();
            {
                let inner = &mut *v.Anonymous.Anonymous;
                inner.vt = VT_I4;
                inner.Anonymous.lVal = i;
            }
            let Ok(disp) = sw.Item(&v) else { continue };
            let Ok(bw) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let hwnd = HWND(bw.HWND().map(|h| h.0 as isize).unwrap_or(0) as *mut _);
            let url = bw.LocationURL().map(|u| u.to_string()).unwrap_or_default();
            println!(
                "{i}: hwnd={:#x} class={} title={:?} url={:?} path={:?}",
                hwnd.0 as isize,
                class_of(hwnd),
                title_of(hwnd),
                url,
                url_to_path(&url)
            );
        }
        let _ = w!("");
    }
}
