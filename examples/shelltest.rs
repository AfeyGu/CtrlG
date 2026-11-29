// 诊断：Win11 26100 上 IShellWindows::Item 返回的对象暴露哪些类型化接口
use windows::core::{Interface, GUID};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersist, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellWindows, IWebBrowser, IWebBrowser2, IWebBrowserApp,
};

const CLSID_SHELL_WINDOWS: GUID = GUID::from_values(
    0x9BA05972,
    0xF6A8,
    0x11CF,
    [0xA4, 0x42, 0x00, 0xA0, 0xC9, 0x0A, 0x8F, 0x39],
);

fn main() {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        println!("CoInitializeEx = {:#x}", hr.0 as u32);
        let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&CLSID_SHELL_WINDOWS, None, CLSCTX_ALL)
        else {
            println!("IShellWindows 创建失败");
            return;
        };
        println!("Count={:?}", sw.Count());
        for i in 0..sw.Count().unwrap_or(0) {
            let mut v: VARIANT = std::mem::zeroed();
            {
                let inner = &mut *v.Anonymous.Anonymous;
                inner.vt = VT_I4;
                inner.Anonymous.lVal = i;
            }
            let Ok(disp) = sw.Item(&v) else {
                println!("item {i}: Item ERR");
                continue;
            };
            macro_rules! probe {
                ($t:ty, $name:expr) => {{
                    match disp.cast::<$t>() {
                        Ok(_) => println!("  item {i}: QI {} OK", $name),
                        Err(_) => println!("  item {i}: QI {} no", $name),
                    }
                }};
            }
            probe!(IWebBrowser, "IWebBrowser");
            probe!(IWebBrowserApp, "IWebBrowserApp");
            probe!(IWebBrowser2, "IWebBrowser2");
            probe!(IShellBrowser, "IShellBrowser");
            probe!(IPersist, "IPersist");
            // GetTypeInfo 探型名
            if let Ok(ti) = disp.GetTypeInfo(0, 0) {
                let mut name = windows::core::BSTR::new();
                let mut doc = windows::core::BSTR::new();
                let mut ctx = 0u32;
                let mut help = windows::core::BSTR::new();
                if ti
                    .GetDocumentation(
                        -1,
                        Some(&mut name),
                        Some(&mut doc),
                        &mut ctx as *mut u32,
                        Some(&mut help),
                    )
                    .is_ok()
                {
                    println!("  item {i}: TypeInfo name={}", name.to_string());
                }
            }
            if i >= 1 {
                break; // 探前两个就够
            }
        }
    }
}
