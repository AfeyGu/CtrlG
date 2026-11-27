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

fn parse_paths(xml: &str) -> Option<Vec<Directory>> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("results")
        || root.attribute("command") != Some("paths")
        || root.attribute("result") != Some("1")
    {
        return None;
    }

    // 只有带 active_tab 的标签才是所在栏当前可见的标签，按窗口归组。
    let mut windows: Vec<(isize, Vec<(Option<&str>, String)>)> = Vec::new();
    for node in root.children().filter(|node| node.has_tag_name("path")) {
        if !matches!(node.attribute("active_tab"), Some("1" | "2")) {
            continue;
        }
        let Some(hwnd) = node
            .attribute("lister")
            .and_then(|id| id.strip_prefix("0x"))
            .and_then(|hex| usize::from_str_radix(hex, 16).ok())
            .filter(|id| *id != 0)
            .map(|id| id as isize)
        else {
            continue;
        };
        let row = (node.attribute("tab_state"), node.text().unwrap_or_default().to_string());
        match windows.iter_mut().find(|(id, _)| *id == hwnd) {
            Some((_, rows)) => rows.push(row),
            None => windows.push((hwnd, vec![row])),
        }
    }

    let mut dirs = Vec::new();
    for (hwnd, rows) in windows {
        // 双栏：源栏唯一（tab_state=1）。单栏：只有一个可见标签。
        // 单栏的 tab_state 是跨窗口的 source/destination/off 状态，不能拿它挑栏。
        let picked = if rows.len() == 1 {
            rows.first()
        } else {
            let mut sources = rows.iter().filter(|(state, _)| *state == Some("1"));
            match (sources.next(), sources.next()) {
                (Some(row), None) => Some(row),
                _ => None,
            }
        };
        if let Some((_, path)) = picked {
            dirs.push(Directory { hwnd, path: path.clone() });
        }
    }
    Some(dirs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn opus_paths_choose_one_visible_directory_per_window() {
        let xml = concat!(
            "\u{feff}",
            r#"<?xml version="1.0" encoding="UTF-8"?>
<results command="paths" result="1">
  <path lister="0x98" side="2" active_tab="2" tab_state="2">C:\Other pane</path>
  <path lister="0x98" side="1" active_tab="1" tab_state="1" display_path="Alias">C:\资料 &amp; 图片</path>
  <path lister="0x98" side="1">D:\Other tab</path>
  <path lister="0x42" active_tab="1" tab_state="2">C:\Destination-only window</path>
  <path lister="0x44" active_tab="1" tab_state="1">C:\Source window</path>
</results>"#
        );
        let dirs = parse_paths(xml).unwrap();
        let paths: HashMap<_, _> = dirs
            .iter()
            .map(|dir| (dir.hwnd, dir.path.as_str()))
            .collect();
        assert_eq!(dirs.len(), 3);
        assert_eq!(paths[&0x98], r"C:\资料 & 图片");
        // 单栏窗口即使 tab_state 是 destination，也只有这一个可见标签，照样采用
        assert_eq!(paths[&0x42], r"C:\Destination-only window");
        assert_eq!(paths[&0x44], r"C:\Source window");
    }

    #[test]
    fn opus_paths_drop_a_dual_lister_without_a_unique_source() {
        let dirs = parse_paths(
            r#"<results command="paths" result="1">
  <path lister="0x98" active_tab="1" tab_state="2">C:\Left</path>
  <path lister="0x98" active_tab="2" tab_state="2">C:\Right</path>
  <path lister="0x99" active_tab="1" tab_state="1">C:\Fine</path>
</results>"#,
        )
        .unwrap();
        assert_eq!(dirs.len(), 1);
        assert_eq!(dirs[0].hwnd, 0x99);
    }

    #[test]
    fn opus_paths_never_substitute_another_tab_for_a_virtual_source() {
        let dirs = parse_paths(
            r#"<results command="paths" result="1">
  <path lister="0x98" side="1" active_tab="1" tab_state="2">C:\Other pane</path>
  <path lister="0x98" side="2" active_tab="2" tab_state="1">coll://Results</path>
</results>"#,
        )
        .unwrap();
        assert_eq!(dirs.len(), 1);
        assert!(!is_usable_directory(&dirs[0].path));
    }

    #[test]
    fn opus_paths_require_a_successful_paths_response() {
        assert!(parse_paths(r#"<results command="paths" result="0"/>"#).is_none());
        assert!(parse_paths(r#"<results command="list" result="1"/>"#).is_none());
        assert!(parse_paths(r#"<results command="paths" result="1"><path>"#).is_none());
    }
}
