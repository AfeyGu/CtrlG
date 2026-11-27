//! 原生目录浮层的配色、字体和绘制。尺寸以 96 DPI 为基准。

use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, DeleteObject, DrawFocusRect, DrawTextW, EndPaint, EnumFontFamiliesExW,
    FillRect, GetDC, GetStockObject, GetSysColor, Polyline, ReleaseDC, RestoreDC, RoundRect,
    SaveDC, SelectObject, SetBkMode, SetDCBrushColor, SetDCPenColor, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, DC_BRUSH, DC_PEN, DEFAULT_CHARSET, DEFAULT_PITCH, DRAW_TEXT_FORMAT,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC, HFONT,
    HGDIOBJ, HOLLOW_BRUSH, LOGFONTW, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TEXTMETRICW,
    TRANSPARENT,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SystemParametersInfoW, SPI_GETHIGHCONTRAST,
};

pub(super) const INSET: i32 = 4;
pub(super) const ROW_HEIGHT: i32 = 36;
pub(super) const PANEL_RADIUS: i32 = 8;

pub(super) fn px(dip: i32, dpi: u32) -> i32 {
    (dip * dpi as i32 + 48) / 96
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub surface: COLORREF,
    title: COLORREF,
    detail: COLORREF,
    outline: COLORREF,
    hover: COLORREF,
    selected: COLORREF,
    contrast_text: Option<COLORREF>,
    pub dark: bool,
}

impl Palette {
    pub(super) unsafe fn system() -> Self {
        let mut contrast = HIGHCONTRASTW::default();
        contrast.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
            Default::default(),
        )
        .is_ok()
            && contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
        {
            let text = COLORREF(GetSysColor(COLOR_WINDOWTEXT));
            let highlight = COLORREF(GetSysColor(COLOR_HIGHLIGHT));
            return Self {
                surface: COLORREF(GetSysColor(COLOR_WINDOW)),
                title: text,
                detail: text,
                outline: text,
                hover: highlight,
                selected: highlight,
                contrast_text: Some(COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT))),
                dark: false,
            };
        }

        let mut light = 1u32;
        let mut size = std::mem::size_of_val(&light) as u32;
        let dark = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
        .is_ok()
            && light == 0;
        let [surface, title, detail, outline, hover, selected] = if dark {
            [0x1c1c20, 0xf1f1f5, 0xb2b7c5, 0x41434d, 0x2a2c35, 0x323d53]
        } else {
            [0xf6f6f8, 0x1f2027, 0x515b6d, 0xd5d8e0, 0xeceef4, 0xe0e8f7]
        }
        .map(colorref);
        Self {
            surface,
            title,
            detail,
            outline,
            hover,
            selected,
            contrast_text: None,
            dark,
        }
    }
}

const fn colorref(rgb: u32) -> COLORREF {
    COLORREF(((rgb & 0xff) << 16) | (rgb & 0xff00) | (rgb >> 16))
}

pub(super) struct Appearance {
    pub dpi: u32,
    pub colors: Palette,
    /// 完整目录列表与当前窗口首行，供滚轮和点击换算。
    pub items: Vec<String>,
    pub top: usize,
    pub rows: usize,
    pub paths: Vec<String>,
    pub hover: Option<usize>,
    title_font: HFONT,
    detail_font: HFONT,
}

impl Appearance {
    pub(super) unsafe fn new(dpi: u32) -> Self {
        Self {
            dpi,
            colors: Palette::system(),
            items: Vec::new(),
            top: 0,
            rows: 0,
            paths: Vec::new(),
            hover: None,
            title_font: font(px(14, dpi), 400),
            detail_font: font(px(12, dpi), 400),
        }
    }

    pub(super) unsafe fn paint_panel(&self, hwnd: HWND) {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let saved = SaveDC(dc);
        let mut bounds = RECT::default();
        let _ = GetClientRect(hwnd, &mut bounds);
        fill(dc, &bounds, self.colors.surface);
        SelectObject(dc, GetStockObject(DC_PEN));
        SelectObject(dc, GetStockObject(HOLLOW_BRUSH));
        SetDCPenColor(dc, self.colors.outline);
        let diameter = px(2 * PANEL_RADIUS, self.dpi);
        let _ = RoundRect(dc, 0, 0, bounds.right, bounds.bottom, diameter, diameter);
        let _ = RestoreDC(dc, saved);
        let _ = EndPaint(hwnd, &paint);
    }

    pub(super) unsafe fn paint_row(&self, draw: &DRAWITEMSTRUCT) {
        let dc = draw.hDC;
        let saved = SaveDC(dc);
        let bounds = draw.rcItem;
        fill(dc, &bounds, self.colors.surface);
        SetBkMode(dc, TRANSPARENT);
        if let Some(path) = self.paths.get(draw.itemID as usize) {
            let selected = draw.itemState.0 & ODS_SELECTED.0 != 0;
            let hover = self.hover == Some(draw.itemID as usize);
            let (title, detail) = if selected || hover {
                let tint = if selected {
                    self.colors.selected
                } else {
                    self.colors.hover
                };
                SelectObject(dc, GetStockObject(DC_BRUSH));
                SelectObject(dc, GetStockObject(NULL_PEN));
                SetDCBrushColor(dc, tint);
                let diameter = px(2 * (PANEL_RADIUS - INSET), self.dpi);
                let _ = RoundRect(
                    dc,
                    bounds.left,
                    bounds.top,
                    bounds.right,
                    bounds.bottom,
                    diameter,
                    diameter,
                );
                (
                    self.colors.contrast_text.unwrap_or(self.colors.title),
                    self.colors.contrast_text.unwrap_or(self.colors.detail),
                )
            } else {
                (self.colors.title, self.colors.detail)
            };

            let mid_y = (bounds.top + bounds.bottom) / 2;
            let glyph_origin = POINT {
                x: bounds.left + px(8, self.dpi),
                y: mid_y - px(8, self.dpi),
            };
            folder_glyph(dc, glyph_origin, self.dpi, detail);
            let label = std::path::Path::new(path)
                .file_name()
                .and_then(|name| name.to_str());
            let text_bounds = RECT {
                left: bounds.left + px(32, self.dpi),
                right: bounds.right - px(8, self.dpi),
                ..bounds
            };
            if let Some(name) = label {
                let path = path.trim_end_matches(['\\', '/']);
                let name_bounds = RECT {
                    top: bounds.top + px(2, self.dpi),
                    bottom: mid_y + px(3, self.dpi),
                    ..text_bounds
                };
                let path_bounds = RECT {
                    top: mid_y + px(3, self.dpi),
                    bottom: bounds.bottom - px(2, self.dpi),
                    ..text_bounds
                };
                text(
                    dc,
                    name,
                    self.title_font,
                    title,
                    name_bounds,
                    DT_END_ELLIPSIS,
                );
                text(
                    dc,
                    path,
                    self.detail_font,
                    detail,
                    path_bounds,
                    DT_PATH_ELLIPSIS,
                );
            } else {
                text(
                    dc,
                    path,
                    self.title_font,
                    title,
                    text_bounds,
                    DT_PATH_ELLIPSIS,
                );
            }
            if draw.itemState.0 & ODS_FOCUS.0 != 0 {
                let _ = DrawFocusRect(dc, &bounds);
            }
        } else if self.paths.is_empty() {
            let text_bounds = RECT {
                left: bounds.left + px(12, self.dpi),
                right: bounds.right - px(12, self.dpi),
                ..bounds
            };
            text(
                dc,
                "没有打开的文件夹窗口",
                self.title_font,
                self.colors.detail,
                text_bounds,
                DT_END_ELLIPSIS,
            );
        }
        let _ = RestoreDC(dc, saved);
    }
}

impl Drop for Appearance {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.title_font.0));
            let _ = DeleteObject(HGDIOBJ(self.detail_font.0));
        }
    }
}

unsafe fn fill(dc: HDC, bounds: &RECT, color: COLORREF) {
    SetDCBrushColor(dc, color);
    FillRect(dc, bounds, HBRUSH(GetStockObject(DC_BRUSH).0));
}

unsafe fn folder_glyph(dc: HDC, origin: POINT, dpi: u32, color: COLORREF) {
    let points = [(0, 3), (6, 3), (8, 5), (16, 5), (16, 14), (0, 14), (0, 3)].map(|(x, y)| POINT {
        x: origin.x + px(x, dpi),
        y: origin.y + px(y, dpi),
    });
    SelectObject(dc, GetStockObject(DC_PEN));
    SetDCPenColor(dc, color);
    let _ = Polyline(dc, &points);
}

unsafe fn text(
    dc: HDC,
    value: &str,
    font: HFONT,
    color: COLORREF,
    mut bounds: RECT,
    ellipsis: DRAW_TEXT_FORMAT,
) {
    if bounds.right <= bounds.left {
        return;
    }
    SelectObject(dc, HGDIOBJ(font.0));
    SetTextColor(dc, color);
    let mut wide: Vec<u16> = value.encode_utf16().collect();
    DrawTextW(
        dc,
        &mut wide,
        &mut bounds,
        DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | ellipsis,
    );
}

/// 字体优先级：现代无衬线在前，缺字时回退到系统自带字体。
const FAMILIES: [&str; 5] = [
    "HarmonyOS Sans SC",
    "MiSans",
    "Noto Sans SC",
    "Microsoft YaHei UI",
    "Segoe UI",
];

fn installed_families() -> std::collections::HashSet<String> {
    unsafe extern "system" fn visit(
        log: *const LOGFONTW,
        _metrics: *const TEXTMETRICW,
        _kind: u32,
        data: LPARAM,
    ) -> i32 {
        let name = &(*log).lfFaceName;
        let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        if len > 0 {
            let family = String::from_utf16_lossy(&name[..len]).to_lowercase();
            (*(data.0 as *mut std::collections::HashSet<String>)).insert(family);
        }
        1
    }
    let mut families = std::collections::HashSet::new();
    unsafe {
        let dc = GetDC(None);
        let mut filter = LOGFONTW::default();
        filter.lfCharSet = DEFAULT_CHARSET;
        let _ = EnumFontFamiliesExW(
            dc,
            &filter,
            Some(visit),
            LPARAM(&mut families as *mut _ as isize),
            0,
        );
        ReleaseDC(None, dc);
    }
    families
}

fn family() -> &'static [u16] {
    static FAMILY: OnceLock<Vec<u16>> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let installed = installed_families();
        let chosen = FAMILIES
            .iter()
            .find(|candidate| installed.contains(&candidate.to_lowercase()))
            .copied()
            .unwrap_or("Segoe UI");
        crate::log::log("字体", chosen);
        chosen.encode_utf16().chain([0]).collect()
    })
}

unsafe fn font(height: i32, weight: i32) -> HFONT {
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        DEFAULT_PITCH.0 as u32,
        PCWSTR(family().as_ptr()),
    )
}
