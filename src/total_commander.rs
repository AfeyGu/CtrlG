//! Total Commander 读取层。用窗口消息读取两栏当前目录，并通过已登记的命令导出后台标签。

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{
    GetLocaleInfoW, MultiByteToWideChar, LOCALE_IDEFAULTANSICODEPAGE, LOCALE_SYSTEM_DEFAULT,
    MB_ERR_INVALID_CHARS,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::WindowsProgramming::GetPrivateProfileStringW;
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsChild, IsWindowVisible, SendMessageTimeoutW,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, WM_COPYDATA, WM_GETTEXT, WM_USER,
};

use crate::dialog::class_of;
use crate::sources::{is_usable_directory, Directory};

pub const WINDOW_CLASS: &str = "TTOTAL_CMD";
const QUERY_INFO: u32 = WM_USER + 50;
const ACTIVE_PANEL: usize = 1000;
// 左、右栏的查询值相邻。位置和列表类型返回 0 时为普通文件系统列表。
const LEFT_PATH_CONTROL: usize = 9;
const LEFT_LIST_TYPE: usize = 1021;
const LEFT_LOCATION_TYPE: usize = 1025;
const EXPORT_COMMAND: &str = "em_CtrlG_ExportTabs";
const WINDOW_TIMEOUT: Duration = Duration::from_millis(150);

pub unsafe fn windows() -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd).as_bool() && class_of(hwnd) == WINDOW_CLASS {
            (*(data.0 as *mut Vec<HWND>)).push(hwnd);
        }
        true.into()
    }
    let mut windows = Vec::new();
    let _ = EnumWindows(Some(visit), LPARAM(&mut windows as *mut Vec<HWND> as isize));
    windows
}

pub unsafe fn collect(hwnd: HWND) -> Vec<Directory> {
    if class_of(hwnd) != WINDOW_CLASS || !IsWindowEnabled(hwnd).as_bool() {
        return Vec::new();
    }
    let window = Window {
        hwnd,
        deadline: Instant::now() + WINDOW_TIMEOUT,
    };
    let Some(active_panel) = window.query(ACTIVE_PANEL) else {
        crate::log::log("降级", "Total Commander 窗口未响应或无权读取");
        return Vec::new();
    };
    let source_side = usize::from(active_panel == 2);
    let source_is_known = matches!(active_panel, 1 | 2);
    let source = window.current_path(source_side);
    let target = window.current_path(1 - source_side);
    // 源栏停在虚拟位置时导出会弹错误，命令未登记时 TC 会播放提示音。
    let tabs = if source_is_known && source.is_some() && export_is_configured(hwnd) {
        let exported = window.export_tabs();
        if exported.is_none() {
            crate::log::log("降级", "Total Commander 标签导出不可用，显示两栏当前目录");
        }
        exported
    } else {
        None
    };
    let [source_tabs, target_tabs] = tabs.unwrap_or_default();

    let mut dirs = Vec::new();
    for (current, tabs, active) in [
        (source, source_tabs, source_is_known),
        (target, target_tabs, false),
    ] {
        if let Some(path) = current {
            dirs.push(Directory {
                hwnd: hwnd.0 as isize,
                path,
                active,
            });
        }
        // 选中的标签用现场路径。允许换目录的锁定标签可能导出锁定根目录。
        dirs.extend(tabs.paths.into_iter().filter_map(|(index, path)| {
            (Some(index) != tabs.selected && is_usable_directory(&path)).then_some(Directory {
                hwnd: hwnd.0 as isize,
                path,
                active: false,
            })
        }));
    }
    dirs
}

fn usercmd_path(hwnd: HWND) -> Option<PathBuf> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
    );
    // 读取目标实例的实际配置位置，支持同一安装启动多个 /I 配置。
    let ini = system.process(pid)?.environ().iter().find_map(|entry| {
        let (key, value) = entry.to_str()?.split_once('=')?;
        key.eq_ignore_ascii_case("COMMANDER_INI")
            .then_some(Path::new(value))
    })?;
    ini.is_absolute().then(|| ini.with_file_name("usercmd.ini"))
}

fn export_is_configured(hwnd: HWND) -> bool {
    let Some(usercmd) = usercmd_path(hwnd).filter(|path| path.is_file()) else {
        return false;
    };
    let section: Vec<u16> = EXPORT_COMMAND.encode_utf16().chain([0]).collect();
    let path: Vec<u16> = usercmd.as_os_str().encode_wide().chain([0]).collect();
    let read_value = |key| {
        let mut text = [0u16; 128];
        let len = unsafe {
            GetPrivateProfileStringW(
                PCWSTR(section.as_ptr()),
                key,
                PCWSTR::null(),
                Some(&mut text),
                PCWSTR(path.as_ptr()),
            )
        };
        String::from_utf16_lossy(&text[..len as usize])
    };
    read_value(w!("cmd"))
        .trim()
        .eq_ignore_ascii_case("SAVETABS2")
        && read_value(w!("param")).trim() == r"%|TEMP|\%A"
}

struct Window {
    hwnd: HWND,
    deadline: Instant,
}

impl Window {
    unsafe fn query(&self, id: usize) -> Option<usize> {
        self.send(self.hwnd, QUERY_INFO, id, 0)
    }

    unsafe fn send(&self, hwnd: HWND, message: u32, wp: usize, lp: isize) -> Option<usize> {
        let timeout = self.deadline.checked_duration_since(Instant::now())?;
        let mut result = 0;
        let sent = SendMessageTimeoutW(
            hwnd,
            message,
            WPARAM(wp),
            LPARAM(lp),
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            (timeout.as_millis() as u32).max(1),
            Some(&mut result),
        );
        (sent.0 != 0).then_some(result)
    }

    unsafe fn current_path(&self, side: usize) -> Option<String> {
        if self.query(LEFT_LIST_TYPE + side)? != 0 || self.query(LEFT_LOCATION_TYPE + side)? != 0 {
            return None;
        }
        let handle = HWND(self.query(LEFT_PATH_CONTROL + side)? as *mut _);
        if !IsChild(self.hwnd, handle).as_bool() {
            return None;
        }
        let mut text = vec![0u16; 32_768];
        let len = self.send(handle, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)?;
        let text = String::from_utf16(text.get(..len)?).ok()?;
        // 路径栏末尾是文件筛选器。例如 C:\Work\*.rs 中的 *.rs。
        let separator = text.rfind('\\')?;
        let path = &text[..=separator];
        is_usable_directory(path).then(|| path.to_owned())
    }

    unsafe fn export_tabs(&self) -> Option<[PanelTabs; 2]> {
        let temp_root = std::env::var_os("TEMP")?;
        let temp = tempfile::Builder::new()
            .prefix("ctrlg-tc-")
            .tempdir_in(temp_root)
            .ok()?;
        let name = temp.path().file_name()?.to_str()?;
        // TC 在参数中展开自己的 TEMP。消息只带本轮临时目录的 ASCII 名。
        let request = format!("{EXPORT_COMMAND} {name}\\tabs.tab\0");
        let data = COPYDATASTRUCT {
            dwData: u16::from_le_bytes(*b"EM") as usize,
            cbData: request.len() as u32,
            lpData: request.as_ptr() as *mut _,
        };
        crate::log::log(
            "TC 标签导出",
            &format!("hwnd={}", crate::dialog::hwnd_str(self.hwnd.0 as isize)),
        );
        self.send(self.hwnd, WM_COPYDATA, 0, &data as *const _ as isize)?;
        // TC 的消息返回值不表示导出成功，以本轮生成的文件为准。
        let bytes = std::fs::read(temp.path().join("tabs.tab")).ok()?;
        parse_tabs(&bytes, ansi_code_page())
    }
}

#[derive(Default)]
struct PanelTabs {
    selected: Option<usize>,
    paths: Vec<(usize, String)>,
}

fn parse_tabs(bytes: &[u8], ansi: Option<u32>) -> Option<[PanelTabs; 2]> {
    let mut panels: [PanelTabs; 2] = Default::default();
    let mut panel = None;
    for line in bytes.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.starts_with(b"[") {
            panel = match line {
                b"[activetabs]" => Some(0),
                b"[inactivetabs]" => Some(1),
                _ => None,
            };
            continue;
        }
        let Some(panel) = panel.map(|index| &mut panels[index]) else {
            continue;
        };
        let Some(equals) = line.iter().position(|byte| *byte == b'=') else {
            continue;
        };
        let (key, value) = (&line[..equals], &line[equals + 1..]);
        if key == b"activetab" {
            panel.selected = std::str::from_utf8(value).ok().and_then(|s| s.parse().ok());
        } else if let Some(index) = key
            .strip_suffix(b"_path")
            .and_then(|raw| std::str::from_utf8(raw).ok())
            .and_then(|number| number.parse().ok())
        {
            if let Some(path) = decode_path(value, ansi) {
                panel.paths.push((index, path));
            }
        }
    }
    // 两栏的选中索引均有值后才消费清单，避免把未写完的选中标签当成后台标签。
    panels
        .iter()
        .all(|panel| panel.selected.is_some())
        .then_some(panels)
}

/// TC 按系统 ANSI 代码页写无 BOM 的路径。本进程清单声明了 UTF-8 活动代码页，
/// `CP_ACP` 已变成 65001，不能用来解 GBK 字节。
fn ansi_code_page() -> Option<u32> {
    let mut text = [0u16; 16];
    let len = unsafe {
        GetLocaleInfoW(
            LOCALE_SYSTEM_DEFAULT,
            LOCALE_IDEFAULTANSICODEPAGE,
            Some(&mut text),
        )
    };
    // 返回值含结尾 NUL，先按 NUL 截断再解析。
    let text = String::from_utf16(&text[..len.max(0) as usize]).ok()?;
    let digits = text.split('\0').next().unwrap_or_default().trim();
    digits.parse().ok().filter(|cp| *cp > 0)
}

fn decode_path(bytes: &[u8], ansi: Option<u32>) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    // 同一 .tab 文件可以混用 ANSI 路径与带 UTF-8 BOM 的路径值。
    if let Some(utf8) = bytes.strip_prefix(b"\xef\xbb\xbf") {
        return String::from_utf8(utf8.to_vec()).ok();
    }
    let mut wide = vec![0; bytes.len()];
    let len = unsafe { MultiByteToWideChar(ansi?, MB_ERR_INVALID_CHARS, bytes, Some(&mut wide)) };
    (len > 0)
        .then(|| String::from_utf16(&wide[..len as usize]).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_panes_and_their_selected_indices_with_mixed_encoding() {
        let bytes = b"[activetabs]\r\n0_path=C:\\Old project\\\r\n2_options=1|0|0|0\r\n\
            2_path=\xef\xbb\xbfC:\\\xe5\x9b\xbe\xe7\x89\x87 \xf0\x9f\x90\x89\\\r\nactivetab=2\r\n\
            [inactivetabs]\r\n0_path=D:\\Photos\\\r\nactivetab=0\r\n";
        let [source, target] = parse_tabs(bytes, Some(936)).unwrap();
        assert_eq!(source.selected, Some(2));
        assert_eq!(
            source.paths,
            vec![(0, r"C:\Old project\".into()), (2, r"C:\图片 🐉\".into())]
        );
        assert_eq!(target.selected, Some(0));
        assert_eq!(target.paths, vec![(0, r"D:\Photos\".into())]);
    }

    #[test]
    fn decodes_ansi_paths_with_the_system_code_page_not_the_process_one() {
        // 「C:\归档资料\」在 GBK 下的字节；进程清单声明 UTF-8 后 CP_ACP 已是 65001，按它解会失败。
        let mut bytes = b"C:\\".to_vec();
        bytes.extend([0xb9, 0xe9, 0xb5, 0xb5, 0xd7, 0xca, 0xc1, 0xcf, b'\\']);
        assert_eq!(decode_path(&bytes, Some(936)), Some(r"C:\归档资料\".into()));
        assert_eq!(decode_path(&bytes, Some(65001)), None);
        assert_eq!(decode_path(&bytes, None), None);
    }

    #[test]
    fn rejects_an_incomplete_export() {
        assert!(parse_tabs(
            b"[activetabs]\n0_path=C:\\Windows\nactivetab=0\n[inactivetabs]\n",
            Some(936)
        )
        .is_none());
    }
}
