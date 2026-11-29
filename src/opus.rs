//! 通过 Directory Opus 自带的 DOpusRT 读取每个文件窗口的当前目录。

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use roxmltree::Document;
use tempfile::TempDir;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, CREATE_NO_WINDOW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

use crate::sources::{is_usable_directory, Directory};

pub const LISTER_CLASS: &str = "dopus.lister";
// 实测中位 47ms、P95 60ms；Opus 刚完成导航时偶尔更慢，留足余量后仍不阻塞浮层。
const QUERY_TIMEOUT: Duration = Duration::from_millis(800);
const OUTPUT_FILE: &str = "paths.xml";

pub struct Query {
    child: Child,
    temp: TempDir,
    pid: u32,
    deadline: Instant,
}

impl Query {
    pub unsafe fn start() -> Option<Self> {
        let hwnd = FindWindowW(w!("dopus.lister"), PCWSTR::null()).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let helper = helper_path(pid)?;
        match Self::spawn(&helper, pid) {
            Ok(query) => Some(query),
            Err(err) => {
                crate::log::log("降级", &format!("Directory Opus 查询启动失败：{err}"));
                None
            }
        }
    }

    fn spawn(helper: &Path, pid: u32) -> std::io::Result<Self> {
        let temp = tempfile::Builder::new().prefix("ctrlg-opus-").tempdir()?;
        let mut argument = OsString::from("\"");
        argument.push(temp.path().join(OUTPUT_FILE));
        argument.push("\",paths");
        // DOpusRT 要求引号仅包输出路径。普通 arg 会把逗号和 paths 一起包起来。
        let child = Command::new(helper)
            .arg("/info")
            .raw_arg(argument)
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self {
            child,
            temp,
            pid,
            deadline: Instant::now() + QUERY_TIMEOUT,
        })
    }

    /// None 表示仍在查询，空列表表示本次无可用目录。
    pub unsafe fn poll(&mut self) -> Option<Vec<Directory>> {
        match self.child.try_wait() {
            Ok(None) if Instant::now() < self.deadline => return None,
            Ok(None) => crate::log::log("降级", "Directory Opus 查询超时"),
            Ok(Some(status)) if status.success() => {
                let folders = std::fs::read_to_string(self.temp.path().join(OUTPUT_FILE))
                    .ok()
                    .and_then(|xml| parse_paths(&xml));
                if let Some(mut folders) = folders {
                    folders.retain(|dir| {
                        let mut pid = 0;
                        let hwnd = HWND(dir.hwnd as *mut _);
                        GetWindowThreadProcessId(hwnd, Some(&mut pid));
                        pid == self.pid && is_usable_directory(&dir.path)
                    });
                    return Some(folders);
                }
                crate::log::log("降级", "Directory Opus 查询未返回有效的目录清单");
            }
            _ => crate::log::log("降级", "Directory Opus 查询失败"),
        }
        Some(Vec::new())
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) && self.child.kill().is_ok() {
            // 只终止本次启动的 dopusrt。等它真正退出并放开 XML 句柄，否则临时目录删不掉会留在 %TEMP%。
            unsafe { WaitForSingleObject(HANDLE(self.child.as_raw_handle()), 500) };
        }
        // TempDir 的 Drop 会再删一次；这里先删一遍，覆盖「子进程退出略晚」的时序。
        let _ = std::fs::remove_dir_all(self.temp.path());
    }
}

unsafe fn helper_path(pid: u32) -> Option<PathBuf> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut name = vec![0u16; 32_768];
    let mut length = name.len() as u32;
    let result = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(name.as_mut_ptr()),
        &mut length,
    );
    let _ = CloseHandle(process);
    result.ok()?;
    let image = PathBuf::from(OsString::from_wide(&name[..length as usize]));
    image
        .file_name()?
        .eq_ignore_ascii_case(OsStr::new("dopus.exe"))
        .then(|| image.with_file_name("dopusrt.exe"))
}

/// 列出所有 Lister 的所有标签路径（含后台标签），并标注每个窗口「当前激活」的那一个：
/// 单栏只有一条带 `active_tab` 的可见标签，直接就是它；双栏取 `tab_state="1"` 的源栏可见标签。
/// 判不出唯一激活标签的窗口（双栏源栏不唯一），候选照列但 active 全为 false。
fn parse_paths(xml: &str) -> Option<Vec<Directory>> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("results")
        || root.attribute("command") != Some("paths")
        || root.attribute("result") != Some("1")
    {
        return None;
    }

    // 每个窗口一行：(该标签是否可见, tab_state, 路径)。可见由 active_tab 标记。
    let mut windows: Vec<(isize, Vec<(bool, Option<&str>, String)>)> = Vec::new();
    for node in root.children().filter(|node| node.has_tag_name("path")) {
        let Some(hwnd) = node
            .attribute("lister")
            .and_then(|id| id.strip_prefix("0x"))
            .and_then(|hex| usize::from_str_radix(hex, 16).ok())
            .filter(|id| *id != 0)
            .map(|id| id as isize)
        else {
            continue;
        };
        let row = (
            matches!(node.attribute("active_tab"), Some("1" | "2")),
            node.attribute("tab_state"),
            node.text().unwrap_or_default().to_string(),
        );
        match windows.iter_mut().find(|(id, _)| *id == hwnd) {
            Some((_, rows)) => rows.push(row),
            None => windows.push((hwnd, vec![row])),
        }
    }

    let mut dirs = Vec::new();
    for (hwnd, rows) in windows {
        let visible: Vec<usize> = (0..rows.len()).filter(|i| rows[*i].0).collect();
        let active = if visible.len() == 1 {
            visible.first().copied()
        } else {
            // 双栏才用源栏标记：单栏的 tab_state 是跨窗口的 source/destination/off 状态，拿它挑栏会选错。
            let mut sources = visible.iter().copied().filter(|i| rows[*i].1 == Some("1"));
            match (sources.next(), sources.next()) {
                (Some(i), None) => Some(i),
                _ => None,
            }
        };
        // 激活标签打头，其余按 XML 顺序（左/上栏自上而下，再右/下栏）。
        if let Some(i) = active {
            dirs.push(Directory {
                hwnd,
                path: rows[i].2.clone(),
                active: true,
            });
        }
        for (i, row) in rows.iter().enumerate() {
            if Some(i) != active {
                dirs.push(Directory {
                    hwnd,
                    path: row.2.clone(),
                    active: false,
                });
            }
        }
    }
    Some(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 列表要展开窗口的全部标签（含后台），最近激活的那一个排在本窗最前。
    #[test]
    fn opus_paths_list_every_tab_and_mark_the_active_one() {
        let xml = concat!(
            "\u{feff}",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<results command="paths" result="1">
  <path lister="0x98" side="1" active_tab="1" tab_state="2">C:\Left active</path>
  <path lister="0x98" side="1">D:\Left background</path>
  <path lister="0x98" side="2" active_tab="2" tab_state="1">C:\资料 &amp; 图片</path>
  <path lister="0x42" active_tab="1" tab_state="2">C:\Single pane</path>
  <path lister="0x42">D:\Single background</path>
</results>"#
        );
        let dirs = parse_paths(xml).unwrap();
        let paths: Vec<_> = dirs.iter().map(|dir| dir.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                r"C:\资料 & 图片", // 0x98 双栏源栏（右栏），排本窗最前
                r"C:\Left active",
                r"D:\Left background",
                r"C:\Single pane", // 0x42 单栏唯一可见标签
                r"D:\Single background",
            ]
        );
        let active: Vec<_> = dirs
            .iter()
            .filter(|dir| dir.active)
            .map(|dir| dir.hwnd)
            .collect();
        assert_eq!(active, vec![0x98, 0x42]);
    }

    /// 双栏源栏判不出来时，标签照列，但没有一个能当「最近激活」用于自动跳转。
    #[test]
    fn opus_paths_drop_the_active_mark_when_no_unique_source() {
        let dirs = parse_paths(
            r#"<results command="paths" result="1">
  <path lister="0x98" active_tab="1" tab_state="2">C:\Left</path>
  <path lister="0x98" active_tab="2" tab_state="2">C:\Right</path>
</results>"#,
        )
        .unwrap();
        assert_eq!(dirs.len(), 2);
        assert!(
            dirs.iter().all(|dir| !dir.active),
            "源栏不唯一时不得猜激活标签"
        );
    }

    /// 虚拟位置（文件集合 / FTP / 压缩包）会被解析出来，但进不了可用目录。
    #[test]
    fn opus_paths_keep_virtual_tabs_out_of_usable_directories() {
        let dirs = parse_paths(
            r#"<results command="paths" result="1">
  <path lister="0x98" side="1" active_tab="1" tab_state="2">C:\Windows</path>
  <path lister="0x98" side="2" active_tab="2" tab_state="1">coll://Results</path>
</results>"#,
        )
        .unwrap();
        assert_eq!(dirs.len(), 2);
        let usable: Vec<_> = dirs
            .iter()
            .filter(|dir| is_usable_directory(&dir.path))
            .collect();
        assert_eq!(usable.len(), 1);
        assert_eq!(usable[0].path, r"C:\Windows");
    }

    #[test]
    fn opus_paths_require_a_successful_paths_response() {
        assert!(parse_paths(r#"<results command="paths" result="0"/>"#).is_none());
        assert!(parse_paths(r#"<results command="list" result="1"/>"#).is_none());
        assert!(parse_paths(r#"<results command="paths" result="1"><path>"#).is_none());
    }
}
