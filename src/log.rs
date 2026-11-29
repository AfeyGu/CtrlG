//! L5 反馈层（最小版）：一行一条追加日志，控制台 + %LOCALAPPDATA%\CtrlG\ctrlg.log。
//! 原型阶段记录路径以便排查；正式收敛时按 DESIGN.md 5.4 脱敏。

use std::io::Write;
use std::path::PathBuf;

use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn log(tag: &str, msg: &str) {
    let ts = local_timestamp();
    let line = format!("[{}] [{}] {}", ts, tag, msg);
    // GUI 子系统无控制台，stderr 写失败必须忽略（不能用 eprintln!，写失败会 panic）
    let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
    let _ = std::io::Write::write_all(&mut std::io::stderr(), b"\n");
    let _ = append_to_file(&line);
}

fn append_to_file(line: &str) -> std::io::Result<()> {
    let base = std::env::var("LOCALAPPDATA").map_err(|e| std::io::Error::other(e))?;
    let dir = PathBuf::from(base).join("CtrlG");
    std::fs::create_dir_all(&dir)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("ctrlg.log"))?;
    f.write_all(line.as_bytes())?;
    f.write_all(b"\n")?;
    Ok(())
}

fn local_timestamp() -> String {
    unsafe {
        let st = GetLocalTime();
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
        )
    }
}
