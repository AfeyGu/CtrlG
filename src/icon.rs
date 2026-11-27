//! 托盘图标：透明底字形，按任务栏深浅在白/近黑之间切换。

use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, DestroyIcon, GetSystemMetrics, HICON, LR_DEFAULTCOLOR, SM_CXSMICON,
};

/// 浅色任务栏配近黑字形，深色任务栏配白色字形。
const DARK_TASKBAR: &[u8] = include_bytes!("../assets/tray-dark.ico");
const LIGHT_TASKBAR: &[u8] = include_bytes!("../assets/tray-light.ico");

pub fn taskbar_is_light() -> bool {
    let mut light = 1u32;
    let mut size = std::mem::size_of_val(&light) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            windows::core::w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && light != 0
}

/// 在 ICO 里挑与目标像素最接近的一帧：返回 (边长, 数据偏移, 数据长度)。
fn best_frame(bytes: &[u8], target: i32) -> Option<(i32, usize, usize)> {
    let count = u16::from_le_bytes([*bytes.get(4)?, *bytes.get(5)?]) as usize;
    let mut best: Option<(i32, i32, usize, usize)> = None;
    for index in 0..count {
        let base = 6 + index * 16;
        let width = i32::from(*bytes.get(base)?);
        let size = if width == 0 { 256 } else { width };
        let length = u32::from_le_bytes(bytes.get(base + 8..base + 12)?.try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(bytes.get(base + 12..base + 16)?.try_into().ok()?) as usize;
        if offset + length > bytes.len() {
            return None;
        }
        let score = (size - target).abs();
        if best.is_none_or(|(best_score, _, _, _)| score < best_score) {
            best = Some((score, size, offset, length));
        }
    }
    best.map(|(_, size, offset, length)| (size, offset, length))
}

/// 按任务栏深浅选配色，生成目标尺寸的 HICON。
pub fn tray(light: bool) -> Option<HICON> {
    let target = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let bytes = if light { LIGHT_TASKBAR } else { DARK_TASKBAR };
    let (_, offset, length) = best_frame(bytes, target)?;
    unsafe {
        CreateIconFromResourceEx(
            &bytes[offset..offset + length],
            true,
            0x0003_0000,
            target,
            target,
            LR_DEFAULTCOLOR,
        )
    }
    .ok()
}

pub fn destroy(icon: HICON) {
    unsafe {
        let _ = DestroyIcon(icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_frame_closest_to_the_requested_size() {
        for (bytes, target, expected) in [
            (LIGHT_TASKBAR, 16, 16),
            (LIGHT_TASKBAR, 22, 20), // 等距时保留先遇到的小尺寸
            (DARK_TASKBAR, 48, 32),
            (DARK_TASKBAR, 3, 16),
        ] {
            let (size, offset, length) = best_frame(bytes, target).expect("frame");
            assert_eq!(size, expected);
            assert_eq!(offset + length <= bytes.len(), true);
        }
    }

    #[test]
    fn both_taskbar_variants_produce_an_icon() {
        for light in [true, false] {
            let icon = tray(light).expect("tray icon");
            assert!(!icon.is_invalid());
            destroy(icon);
        }
    }
}
