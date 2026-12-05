// src/renderer.rs — 零溢出校验 32bppPARGB 画布、磨砂玻璃卡片、抗锯齿矢量图标与无锁排版引擎
use crate::icon_cache::get_or_load_icon;
use crate::model::{DesktopEntry, FenceGroup, FenceKind, IconScaleMode, ThemePreset};
use crate::win_api::*;
use core::ffi::c_void;
use std::collections::HashSet;
use std::ptr::null_mut;

pub const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;
pub const SMOOTHING_MODE_ANTI_ALIAS: i32 = 4;
pub const PIXEL_OFFSET_MODE_HALF: i32 = 4;
pub const INTERPOLATION_HIGH_QUALITY_BICUBIC: i32 = 7;
pub const TEXT_HINT_ANTI_ALIAS_GRID_FIT: i32 = 3;
pub const TEXT_HINT_CLEAR_TYPE_GRID_FIT: i32 = 5;
pub const UNIT_PIXEL: i32 = 2;
pub const FONT_STYLE_REGULAR: i32 = 0;
pub const FONT_STYLE_BOLD: i32 = 1;
pub const STRING_ALIGN_NEAR: i32 = 0;
pub const STRING_ALIGN_CENTER: i32 = 1;
pub const STRING_TRIMMING_ELLIPSIS_CHAR: i32 = 3;
pub const STRING_FORMAT_NO_WRAP: i32 = 0x0000_1000;
pub const STRING_FORMAT_LINE_LIMIT: i32 = 0x0000_2000;

const MAX_LAYERED_DIM: i32 = 8192;
const MAX_LAYERED_BYTES: usize = 128 * 1024 * 1024;

pub struct GdiplusSession {
    token: usize,
}

impl GdiplusSession {
    pub fn init() -> Result<Self, String> {
        unsafe {
            let mut token: usize = 0;
            let input = GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            let st = GdiplusStartup(&mut token, &input, null_mut());
            if st != 0 || token == 0 {
                return Err(format!("GdiplusStartup 初始化失败: {}", st));
            }
            Ok(Self { token })
        }
    }
}

impl Drop for GdiplusSession {
    fn drop(&mut self) {
        if self.token != 0 {
            unsafe {
                GdiplusShutdown(self.token);
            }
        }
    }
}

/// 经过严格算术溢出与句柄有效性验证的 32bpp Top-Down DIB 画布 RAII 守卫
struct VerifiedDibCanvas {
    hdc_scr: HDC,
    hdc_mem: HDC,
    hbm: HBITMAP,
    old_bm: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
    stride_i32: i32,
}

impl VerifiedDibCanvas {
    unsafe fn create(width: i32, height: i32) -> Option<Self> {
        if width <= 4 || width > MAX_LAYERED_DIM || height <= 4 || height > MAX_LAYERED_DIM {
            return None;
        }
        let stride_usize = (width as usize).checked_mul(4)?;
        let stride_i32 = i32::try_from(stride_usize).ok()?;
        let total_bytes = stride_usize.checked_mul(height as usize)?;
        if total_bytes == 0 || total_bytes > MAX_LAYERED_BYTES {
            return None;
        }

        let hdc_scr = GetDC(0);
        if hdc_scr == 0 {
            return None;
        }
        let hdc_mem = CreateCompatibleDC(hdc_scr);
        if hdc_mem == 0 {
            let _ = ReleaseDC(0, hdc_scr);
            return None;
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;

        let mut raw_bits: *mut c_void = null_mut();
        let hbm = CreateDIBSection(hdc_scr, &bmi, 0, &mut raw_bits, 0, 0);
        if hbm == 0 || raw_bits.is_null() {
            if hbm != 0 {
                let _ = DeleteObject(hbm);
            }
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(0, hdc_scr);
            return None;
        }

        let old_bm = SelectObject(hdc_mem, hbm);
        if old_bm == 0 {
            let _ = DeleteObject(hbm);
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(0, hdc_scr);
            return None;
        }

        let bits = raw_bits as *mut u8;
        std::ptr::write_bytes(bits, 0, total_bytes);

        Some(Self {
            hdc_scr,
            hdc_mem,
            hbm,
            old_bm,
            bits,
            width,
            height,
            stride_i32,
        })
    }

    unsafe fn draw_with_gdiplus<F: FnOnce(*mut c_void)>(&mut self, text_hint: i32, f: F) -> bool {
        let mut gp_bmp: *mut c_void = null_mut();
        if GdipCreateBitmapFromScan0(
            self.width,
            self.height,
            self.stride_i32,
            PIXEL_FORMAT_32BPP_PARGB,
            self.bits,
            &mut gp_bmp,
        ) != 0
            || gp_bmp.is_null()
        {
            return false;
        }

        let mut ok = false;
        let mut g: *mut c_void = null_mut();
        if GdipGetImageGraphicsContext(gp_bmp, &mut g) == 0 && !g.is_null() {
            let _ = GdipSetSmoothingMode(g, SMOOTHING_MODE_ANTI_ALIAS);
            let _ = GdipSetPixelOffsetMode(g, PIXEL_OFFSET_MODE_HALF);
            let _ = GdipSetInterpolationMode(g, INTERPOLATION_HIGH_QUALITY_BICUBIC);
            let _ = GdipSetTextRenderingHint(g, text_hint);
            f(g);
            let _ = GdipDeleteGraphics(g);
            ok = true;
        }
        let _ = GdipDisposeImage(gp_bmp);
        ok
    }

    unsafe fn present_layered(&self, hwnd: HWND, dst_x: i32, dst_y: i32, global_alpha: u8) -> bool {
        let _ = GdiFlush();
        let dst_pt = POINT { x: dst_x, y: dst_y };
        let sz = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let src_pt = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: global_alpha,
            AlphaFormat: AC_SRC_ALPHA,
        };
        UpdateLayeredWindow(
            hwnd,
            self.hdc_scr,
            &dst_pt,
            &sz,
            self.hdc_mem,
            &src_pt,
            0,
            &blend,
            ULW_ALPHA,
        ) != 0
    }
}

impl Drop for VerifiedDibCanvas {
    fn drop(&mut self) {
        unsafe {
            let _ = SelectObject(self.hdc_mem, self.old_bm);
            let _ = DeleteObject(self.hbm);
            let _ = DeleteDC(self.hdc_mem);
            let _ = ReleaseDC(0, self.hdc_scr);
        }
    }
}

#[inline]
pub fn argb(a: u8, rgb: u32) -> u32 {
    ((a as u32) << 24) | (rgb & 0x00FF_FFFF)
}

#[inline]
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

pub fn blend_rgb(c1: u32, c2: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let r1 = ((c1 >> 16) & 0xFF) as f32;
    let g1 = ((c1 >> 8) & 0xFF) as f32;
    let b1 = (c1 & 0xFF) as f32;
    let r2 = ((c2 >> 16) & 0xFF) as f32;
    let g2 = ((c2 >> 8) & 0xFF) as f32;
    let b2 = (c2 & 0xFF) as f32;
    let r = (r1 + (r2 - r1) * t).round() as u32;
    let g = (g1 + (g2 - g1) * t).round() as u32;
    let b = (b1 + (b2 - b1) * t).round() as u32;
    (r << 16) | (g << 8) | b
}

// ======================= GDI+ 安全绘图原语 =======================

#[derive(Clone, Copy)]
pub struct RoundBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
}

impl RoundBox {
    pub fn new(x: f32, y: f32, w: f32, h: f32, r: f32) -> Self {
        Self { x, y, w, h, r }
    }
}

pub unsafe fn create_round_rect_path(b: RoundBox) -> *mut c_void {
    let mut path: *mut c_void = null_mut();
    if GdipCreatePath(0, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    let max_r = (b.w.min(b.h) * 0.5).max(0.0);
    let r = b.r.clamp(0.0, max_r);
    if r <= 0.5 {
        let _ = GdipStartPathFigure(path);
        let _ = GdipAddPathLine(path, b.x, b.y, b.x + b.w, b.y);
        let _ = GdipAddPathLine(path, b.x + b.w, b.y, b.x + b.w, b.y + b.h);
        let _ = GdipAddPathLine(path, b.x + b.w, b.y + b.h, b.x, b.y + b.h);
        let _ = GdipClosePathFigure(path);
        return path;
    }
    let d = r * 2.0;
    let _ = GdipStartPathFigure(path);
    let _ = GdipAddPathArc(path, b.x, b.y, d, d, 180.0, 90.0);
    let _ = GdipAddPathArc(path, b.x + b.w - d, b.y, d, d, 270.0, 90.0);
    let _ = GdipAddPathArc(path, b.x + b.w - d, b.y + b.h - d, d, d, 0.0, 90.0);
    let _ = GdipAddPathArc(path, b.x, b.y + b.h - d, d, d, 90.0, 90.0);
    let _ = GdipClosePathFigure(path);
    path
}

pub unsafe fn fill_round_rect(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let path = create_round_rect_path(RoundBox::new(x, y, w, h, r));
    if path.is_null() {
        return;
    }
    let mut brush: *mut c_void = null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        let _ = GdipFillPath(g, brush, path);
        let _ = GdipDeleteBrush(brush);
    }
    let _ = GdipDeletePath(path);
}

pub unsafe fn fill_round_rect_gradient(
    g: *mut c_void,
    b: RoundBox,
    top_color: u32,
    bot_color: u32,
) {
    if b.w <= 0.0 || b.h <= 0.0 {
        return;
    }
    let path = create_round_rect_path(b);
    if path.is_null() {
        return;
    }
    let p1 = PointF {
        X: b.x,
        Y: b.y - 1.0,
    };
    let p2 = PointF {
        X: b.x,
        Y: b.y + b.h + 1.0,
    };
    let mut brush: *mut c_void = null_mut();
    if GdipCreateLineBrush(&p1, &p2, top_color, bot_color, 0, &mut brush) == 0 && !brush.is_null()
    {
        let _ = GdipFillPath(g, brush, path);
        let _ = GdipDeleteBrush(brush);
    }
    let _ = GdipDeletePath(path);
}

pub unsafe fn stroke_round_rect(
    g: *mut c_void,
    b: RoundBox,
    color: u32,
    pen_w: f32,
) {
    if b.w <= 0.0 || b.h <= 0.0 {
        return;
    }
    let path = create_round_rect_path(b);
    if path.is_null() {
        return;
    }
    let mut pen: *mut c_void = null_mut();
    if GdipCreatePen1(color, pen_w, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _ = GdipDrawPath(g, pen, path);
        let _ = GdipDeletePen(pen);
    }
    let _ = GdipDeletePath(path);
}

pub unsafe fn fill_circle(g: *mut c_void, cx: f32, cy: f32, radius: f32, color: u32) {
    let mut brush: *mut c_void = null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        let _ = GdipFillEllipse(g, brush, cx - radius, cy - radius, radius * 2.0, radius * 2.0);
        let _ = GdipDeleteBrush(brush);
    }
}

pub unsafe fn draw_line_aa(
    g: *mut c_void,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    color: u32,
    width: f32,
) {
    let mut pen: *mut c_void = null_mut();
    if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let _ = GdipDrawLine(g, pen, x1, y1, x2, y2);
        let _ = GdipDeletePen(pen);
    }
}

#[derive(Clone, Copy)]
pub struct TextSpec {
    pub px_size: f32,
    pub bold: bool,
    pub color: u32,
    pub h_align: i32,
    pub v_align: i32,
    pub nowrap: bool,
}

pub struct GpFontSet {
    family: *mut c_void,
}

impl GpFontSet {
    pub unsafe fn new() -> Self {
        let mut family: *mut c_void = null_mut();
        for name in ["Microsoft YaHei UI", "Segoe UI", "SimHei"] {
            let wname = to_wide(name);
            if GdipCreateFontFamilyFromName(wname.as_ptr(), null_mut(), &mut family) == 0
                && !family.is_null()
            {
                break;
            }
        }
        Self { family }
    }

    pub unsafe fn draw_text(&self, g: *mut c_void, text: &str, rect: RectF, spec: TextSpec) {
        if self.family.is_null() || text.is_empty() || rect.Width <= 1.0 || rect.Height <= 1.0 {
            return;
        }
        let style = if spec.bold {
            FONT_STYLE_BOLD
        } else {
            FONT_STYLE_REGULAR
        };
        let mut font: *mut c_void = null_mut();
        if GdipCreateFont(self.family, spec.px_size, style, UNIT_PIXEL, &mut font) != 0
            || font.is_null()
        {
            return;
        }
        let mut fmt: *mut c_void = null_mut();
        if GdipCreateStringFormat(0, 0, &mut fmt) == 0 && !fmt.is_null() {
            let _ = GdipSetStringFormatAlign(fmt, spec.h_align);
            let _ = GdipSetStringFormatLineAlign(fmt, spec.v_align);
            let _ = GdipSetStringFormatTrimming(fmt, STRING_TRIMMING_ELLIPSIS_CHAR);
            let flags = if spec.nowrap {
                STRING_FORMAT_NO_WRAP | STRING_FORMAT_LINE_LIMIT
            } else {
                STRING_FORMAT_LINE_LIMIT
            };
            let _ = GdipSetStringFormatFlags(fmt, flags);
            let mut brush: *mut c_void = null_mut();
            if GdipCreateSolidFill(spec.color, &mut brush) == 0 && !brush.is_null() {
                let wtxt: Vec<u16> = text.encode_utf16().collect();
                let _ = GdipDrawString(
                    g,
                    wtxt.as_ptr(),
                    wtxt.len() as i32,
                    font,
                    &rect,
                    fmt,
                    brush,
                );
                let _ = GdipDeleteBrush(brush);
            }
            let _ = GdipDeleteStringFormat(fmt);
        }
        let _ = GdipDeleteFont(font);
    }
}

impl Drop for GpFontSet {
    fn drop(&mut self) {
        if !self.family.is_null() {
            unsafe {
                let _ = GdipDeleteFontFamily(self.family);
            }
        }
    }
}

// ======================= 精致抗锯齿矢量控制图标绘制 =======================

unsafe fn draw_icon_back(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let w = (1.6 * s).max(1.2);
    let r = 5.0 * s;
    draw_line_aa(g, cx + r * 0.7, cy, cx - r * 0.7, cy, color, w);
    draw_line_aa(g, cx - r * 0.7, cy, cx - r * 0.1, cy - r * 0.65, color, w);
    draw_line_aa(g, cx - r * 0.7, cy, cx - r * 0.1, cy + r * 0.65, color, w);
}

unsafe fn draw_icon_sort(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let w = (1.5 * s).max(1.2);
    draw_line_aa(g, cx - 5.5 * s, cy - 4.0 * s, cx + 5.5 * s, cy - 4.0 * s, color, w);
    draw_line_aa(g, cx - 5.5 * s, cy, cx + 2.5 * s, cy, color, w);
    draw_line_aa(g, cx - 5.5 * s, cy + 4.0 * s, cx - 0.5 * s, cy + 4.0 * s, color, w);
}

unsafe fn draw_icon_lock(g: *mut c_void, cx: f32, cy: f32, s: f32, locked: bool, color: u32) {
    let pw = (1.5 * s).max(1.2);
    let lb = RoundBox::new(cx - 4.6 * s, cy - 0.5 * s, 9.2 * s, 6.8 * s, 1.8 * s);
    if locked {
        fill_round_rect(g, lb.x, lb.y, lb.w, lb.h, lb.r, color);
    } else {
        stroke_round_rect(g, lb, color, pw);
    }
    let mut pen: *mut c_void = null_mut();
    if GdipCreatePen1(color, pw, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        let mut path: *mut c_void = null_mut();
        if GdipCreatePath(0, &mut path) == 0 && !path.is_null() {
            let sweep = if locked { 180.0 } else { 135.0 };
            let _ = GdipAddPathArc(
                path,
                cx - 3.0 * s,
                cy - 6.0 * s,
                6.0 * s,
                6.2 * s,
                180.0,
                sweep,
            );
            let _ = GdipDrawPath(g, pen, path);
            let _ = GdipDeletePath(path);
        }
        let _ = GdipDeletePen(pen);
    }
}

unsafe fn draw_icon_chevron(g: *mut c_void, cx: f32, cy: f32, s: f32, collapsed: bool, color: u32) {
    let pw = (1.7 * s).max(1.3);
    if collapsed {
        draw_line_aa(g, cx - 4.5 * s, cy - 1.8 * s, cx, cy + 2.6 * s, color, pw);
        draw_line_aa(g, cx, cy + 2.6 * s, cx + 4.5 * s, cy - 1.8 * s, color, pw);
    } else {
        draw_line_aa(g, cx - 4.5 * s, cy + 2.2 * s, cx, cy - 2.2 * s, color, pw);
        draw_line_aa(g, cx, cy - 2.2 * s, cx + 4.5 * s, cy + 2.2 * s, color, pw);
    }
}

unsafe fn draw_icon_more(g: *mut c_void, cx: f32, cy: f32, s: f32, color: u32) {
    let r = (1.35 * s).max(1.1);
    fill_circle(g, cx - 4.2 * s, cy, r, color);
    fill_circle(g, cx, cy, r, color);
    fill_circle(g, cx + 4.2 * s, cy, r, color);
}

// ======================= 栅栏布局几何与命中计算 =======================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderBtn {
    ColorSwatch,
    PortalBack,
    SortToggle,
    LockToggle,
    RollToggle,
    MoreMenu,
}

#[derive(Clone, Debug)]
pub struct FenceLayoutMetrics {
    pub scale: f32,
    pub card_rect: RECT,
    pub header_h: i32,
    pub rolled_win_h: i32,
    pub content_rect: RECT,
    pub cols: i32,
    pub cell_w: i32,
    pub cell_h: i32,
    pub icon_px: i32,
    pub font_px: f32,
    pub total_content_h: i32,
    pub max_scroll: i32,
    pub header_buttons: Vec<(HeaderBtn, RECT)>,
}

impl FenceLayoutMetrics {
    pub fn compute(
        win_w: i32,
        win_h: i32,
        dpi: u32,
        icon_scale: IconScaleMode,
        item_count: usize,
        has_portal_back: bool,
    ) -> Self {
        let s = (dpi.max(96) as f32) / 96.0;
        let pad_shadow = (2.0 * s).round().max(2.0) as i32;
        let header_h = (38.0 * s).round() as i32;
        let rolled_win_h = header_h + pad_shadow * 2;

        let card_rect = RECT {
            left: pad_shadow,
            top: pad_shadow,
            right: (win_w - pad_shadow).max(pad_shadow + 120),
            bottom: (win_h - pad_shadow).max(pad_shadow + header_h),
        };

        let inner_pad_x = (10.0 * s).round() as i32;
        let inner_pad_y = (8.0 * s).round() as i32;
        let scrollbar_reserve = (8.0 * s).round() as i32;

        let content_left = card_rect.left + inner_pad_x;
        let content_top = (card_rect.top + header_h + inner_pad_y).min(card_rect.bottom);
        let content_right =
            (card_rect.right - inner_pad_x - scrollbar_reserve).max(content_left);
        let content_bottom = (card_rect.bottom - inner_pad_y).max(content_top);
        let content_rect = RECT {
            left: content_left,
            top: content_top,
            right: content_right,
            bottom: content_bottom,
        };

        let (icon_dp, cell_w_dp, cell_h_dp, font_pt) = icon_scale.metrics_dp();
        let icon_px = (icon_dp * s).round() as i32;
        let min_cell_w = (cell_w_dp * s).round().max(48.0) as i32;
        let cell_h = (cell_h_dp * s).round().max(52.0) as i32;
        let font_px = (font_pt * 1.333 * s).max(11.0);

        let avail_w = content_rect.width().max(min_cell_w);
        let cols = (avail_w / min_cell_w).max(1);
        let cell_w = avail_w / cols;

        let rows = if item_count == 0 {
            1
        } else {
            ((item_count as i32) + cols - 1) / cols
        };
        let total_content_h = rows * cell_h;
        let view_h = content_rect.height().max(0);
        let max_scroll = (total_content_h - view_h).max(0);

        let mut header_buttons = Vec::with_capacity(6);
        let btn_size = (24.0 * s).round() as i32;
        let btn_gap = (4.0 * s).round() as i32;
        let header_cy = card_rect.top + header_h / 2;

        let swatch_left = card_rect.left + (11.0 * s).round() as i32;
        let swatch_sz = (16.0 * s).round() as i32;
        header_buttons.push((
            HeaderBtn::ColorSwatch,
            RECT {
                left: swatch_left,
                top: header_cy - swatch_sz / 2,
                right: swatch_left + swatch_sz,
                bottom: header_cy + swatch_sz / 2,
            },
        ));

        if has_portal_back {
            let back_left = swatch_left + swatch_sz + (6.0 * s).round() as i32;
            header_buttons.push((
                HeaderBtn::PortalBack,
                RECT {
                    left: back_left,
                    top: header_cy - btn_size / 2,
                    right: back_left + btn_size,
                    bottom: header_cy + btn_size / 2,
                },
            ));
        }

        let mut cur_right = card_rect.right - (8.0 * s).round() as i32;
        for kind in [
            HeaderBtn::MoreMenu,
            HeaderBtn::RollToggle,
            HeaderBtn::LockToggle,
            HeaderBtn::SortToggle,
        ] {
            let rc = RECT {
                left: cur_right - btn_size,
                top: header_cy - btn_size / 2,
                right: cur_right,
                bottom: header_cy + btn_size / 2,
            };
            if rc.left > swatch_left + (80.0 * s) as i32 {
                header_buttons.push((kind, rc));
            }
            cur_right -= btn_size + btn_gap;
        }

        Self {
            scale: s,
            card_rect,
            header_h,
            rolled_win_h,
            content_rect,
            cols,
            cell_w,
            cell_h,
            icon_px,
            font_px,
            total_content_h,
            max_scroll,
            header_buttons,
        }
    }

    pub fn item_rect(&self, index: usize, scroll_y: i32) -> RECT {
        let col = (index as i32) % self.cols;
        let row = (index as i32) / self.cols;
        let left = self.content_rect.left + col * self.cell_w;
        let top = self.content_rect.top + row * self.cell_h - scroll_y;
        RECT {
            left,
            top,
            right: left + self.cell_w,
            bottom: top + self.cell_h,
        }
    }

    pub fn hit_test_item(&self, x: i32, y: i32, scroll_y: i32, item_count: usize) -> Option<usize> {
        if !self.content_rect.contains(x, y) {
            return None;
        }
        let rel_x = x - self.content_rect.left;
        let rel_y = y - self.content_rect.top + scroll_y;
        if rel_x < 0 || rel_y < 0 {
            return None;
        }
        let col = rel_x / self.cell_w;
        let row = rel_y / self.cell_h;
        if col >= self.cols {
            return None;
        }
        let idx = (row * self.cols + col) as usize;
        if idx >= item_count {
            return None;
        }
        // 在相邻图标格子边缘保留细微缝隙通道，方便在满排栅栏中也能直接从图标间隙按下起手框选
        let rc = self.item_rect(idx, scroll_y);
        let max_pad_x = ((self.cell_w - self.icon_px - (14.0 * self.scale) as i32) / 2).max(0);
        let pad_x = ((5.0 * self.scale).round() as i32).min(max_pad_x);
        let pad_y = ((2.5 * self.scale).round() as i32).min((self.cell_h / 8).max(0));
        if x >= rc.left + pad_x
            && x < rc.right - pad_x
            && y >= rc.top + pad_y
            && y < rc.bottom - pad_y
        {
            Some(idx)
        } else {
            None
        }
    }

    /// 计算与客户区橡皮筋矩形 `mq_raw` 相交的全部条目索引
    pub fn hit_test_marquee(
        &self,
        mq_raw: RECT,
        scroll_y: i32,
        item_count: usize,
    ) -> Vec<usize> {
        let mq = RECT {
            left: mq_raw.left.min(mq_raw.right),
            top: mq_raw.top.min(mq_raw.bottom),
            right: mq_raw.left.max(mq_raw.right),
            bottom: mq_raw.top.max(mq_raw.bottom),
        };
        if mq.width() < 2 && mq.height() < 2 {
            return Vec::new();
        }
        let inset_x = ((5.0 * self.scale).round() as i32).min((self.cell_w / 5).max(0));
        let inset_y = ((4.0 * self.scale).round() as i32).min((self.cell_h / 6).max(0));
        let mut hits = Vec::new();
        for idx in 0..item_count {
            let rc = self.item_rect(idx, scroll_y);
            let core = RECT {
                left: rc.left + inset_x,
                top: rc.top + inset_y,
                right: (rc.right - inset_x).max(rc.left + 4),
                bottom: (rc.bottom - inset_y).max(rc.top + 4),
            };
            if mq.left < core.right
                && mq.right > core.left
                && mq.top < core.bottom
                && mq.bottom > core.top
            {
                hits.push(idx);
            }
        }
        hits
    }

    pub fn hit_drop_slot(&self, x: i32, y: i32, scroll_y: i32, item_count: usize) -> usize {
        if item_count == 0 || y < self.content_rect.top {
            return 0;
        }
        let rel_x = (x - self.content_rect.left).max(0);
        let rel_y = (y - self.content_rect.top + scroll_y).max(0);
        let col = (rel_x / self.cell_w).min(self.cols - 1);
        let row = rel_y / self.cell_h;
        ((row * self.cols + col) as usize).min(item_count)
    }
}

pub struct FenceRenderInput<'a> {
    pub fence: &'a FenceGroup,
    pub items: &'a [DesktopEntry],
    pub portal_missing: bool,
    pub pinned_set: &'a HashSet<String>,
    pub theme: ThemePreset,
    pub opacity_pct: u8,
    pub metrics: &'a FenceLayoutMetrics,
    pub is_collapsed_visual: bool,
    pub scroll_y: i32,
    pub hovered_item: Option<usize>,
    pub selected_indices: &'a HashSet<usize>,
    pub pressed_item: Option<usize>,
    pub marquee_rect: Option<RECT>,
    pub hovered_header_btn: Option<HeaderBtn>,
    pub drop_highlight_slot: Option<usize>,
    pub flash_highlight: bool,
}

/// 在不持有任何 ENGINE RefCell 借用的状态下完成绘制与 UpdateLayeredWindow 上屏，返回是否真实提交成功
pub fn render_and_present_fence(
    hwnd: HWND,
    win_x: i32,
    win_y: i32,
    win_w: i32,
    win_h: i32,
    inp: &FenceRenderInput<'_>,
) -> bool {
    unsafe {
        let Some(mut canvas) = VerifiedDibCanvas::create(win_w, win_h) else {
            return false;
        };
        if canvas.draw_with_gdiplus(TEXT_HINT_ANTI_ALIAS_GRID_FIT, |g| {
            draw_fence_scene(g, inp);
        }) {
            if inp.opacity_pct < 5 {
                let _ = GdiFlush();
                // 0%~4% 极低或全透明底板下，仅在卡片矩形内部将 Alpha==0 的透明背景像素补为 Alpha=1（0.39% 肉眼 100% 不可见），
                // 防止 Win32 分层窗口鼠标点击/拖动标题栏/框选/文件拖放穿透到底层壁纸
                let rc = inp.metrics.card_rect;
                let x0 = rc.left.clamp(0, win_w);
                let y0 = rc.top.clamp(0, win_h);
                let x1 = rc.right.clamp(0, win_w);
                let y1 = rc.bottom.clamp(0, win_h);
                let stride = canvas.stride_i32 as usize;
                for py in y0..y1 {
                    let row_off = (py as usize) * stride;
                    for px in x0..x1 {
                        let a_ptr = canvas.bits.add(row_off + (px as usize) * 4 + 3);
                        if *a_ptr == 0 {
                            *a_ptr = 1;
                        }
                    }
                }
            }
            canvas.present_layered(hwnd, win_x, win_y, 255)
        } else {
            false
        }
    }
}

unsafe fn draw_fence_scene(g: *mut c_void, inp: &FenceRenderInput<'_>) {
    let m = inp.metrics;
    let s = m.scale;
    let pal = inp.theme.palette();
    let fonts = GpFontSet::new();

    let cx = m.card_rect.left as f32;
    let cy = m.card_rect.top as f32;
    let cw = m.card_rect.width() as f32;
    let ch = m.card_rect.height() as f32;
    let radius = (13.0 * s).min(ch * 0.46);
    let card_box = RoundBox::new(cx, cy, cw, ch, radius);

    let pct = inp.opacity_pct.min(100);
    let alpha_ratio = (pct as f32) / 100.0;
    let base_alpha = ((pct as u32 * 255) / 100) as u8;

    // 极克制锐利贴边微阴影：彻底移除厚重外扩虚化黑影，随不透明度等比缩放，低透明度/0% 时完全无阴影
    if pct >= 10 {
        let shadow_alpha = (18.0 * alpha_ratio).round().clamp(1.0, 18.0) as u8;
        let spread = (1.0 * s).max(1.0);
        fill_round_rect(
            g,
            cx - spread * 0.5,
            cy + spread * 0.8,
            cw + spread,
            ch + spread,
            radius + spread * 0.5,
            rgba(0, 0, 0, shadow_alpha),
        );
    }

    if base_alpha > 0 {
        let bot_alpha = (base_alpha as u16 + (8.0 * alpha_ratio).round() as u16).min(255) as u8;
        let tinted_top = blend_rgb(pal.card_top_rgb, inp.fence.accent_rgb, 0.08);
        fill_round_rect_gradient(
            g,
            card_box,
            argb(base_alpha, tinted_top),
            argb(bot_alpha, pal.card_bot_rgb),
        );
    }

    let hdr_h = (m.header_h as f32).min(ch);
    let hdr_color = blend_rgb(pal.header_tint_rgb, inp.fence.accent_rgb, 0.14);
    let hdr_alpha = (if inp.is_collapsed_visual { 42.0 } else { 48.0 } * alpha_ratio).round() as u8;
    if inp.is_collapsed_visual {
        if hdr_alpha > 0 {
            fill_round_rect(g, cx, cy, cw, ch, radius, argb(hdr_alpha, hdr_color));
        }
    } else {
        if hdr_alpha > 0 {
            let _ = GdipSetClipRect(g, cx, cy, cw, hdr_h, 0);
            fill_round_rect(g, cx, cy, cw, ch, radius, argb(hdr_alpha, hdr_color));
            let _ = GdipResetClip(g);
        }
        let div_alpha = ((if pal.is_light { 34.0 } else { 28.0 }) * alpha_ratio).round() as u8;
        if div_alpha > 0 {
            draw_line_aa(
                g,
                cx + 12.0 * s,
                cy + hdr_h,
                cx + cw - 12.0 * s,
                cy + hdr_h,
                argb(div_alpha, inp.fence.accent_rgb),
                1.0 * s,
            );
        }
    }

    let inner_stroke_box = RoundBox::new(cx + 0.5, cy + 0.5, cw - 1.0, ch - 1.0, radius);
    if inp.drop_highlight_slot.is_some() || inp.flash_highlight {
        stroke_round_rect(g, inner_stroke_box, argb(235, inp.fence.accent_rgb), 2.0 * s);
    } else if pct > 0 {
        let (or, og, ob, oa) = pal.border_outer_rgba;
        let scaled_oa = ((oa as f32) * alpha_ratio).round() as u8;
        if scaled_oa > 0 {
            stroke_round_rect(g, inner_stroke_box, rgba(or, og, ob, scaled_oa), 1.0 * s);
        }
        let (tr, tg, tb, ta) = pal.border_top_rgba;
        let scaled_ta = ((ta as f32) * alpha_ratio).round() as u8;
        if scaled_ta > 0 {
            draw_line_aa(
                g,
                cx + radius,
                cy + 1.0,
                cx + cw - radius,
                cy + 1.0,
                rgba(tr, tg, tb, scaled_ta),
                1.0 * s,
            );
        }
    }

    let mut title_left = cx + 32.0 * s;
    let mut title_right = cx + cw - 12.0 * s;

    for (kind, rc) in &m.header_buttons {
        let bx = rc.left as f32;
        let by = rc.top as f32;
        let bw = rc.width() as f32;
        let bh = rc.height() as f32;
        let bcx = bx + bw * 0.5;
        let bcy = by + bh * 0.5;
        let is_hov = inp.hovered_header_btn == Some(*kind);

        match kind {
            HeaderBtn::ColorSwatch => {
                if is_hov {
                    fill_circle(g, bcx, bcy, 8.2 * s, argb(65, inp.fence.accent_rgb));
                }
                fill_circle(g, bcx, bcy, 5.2 * s, argb(245, inp.fence.accent_rgb));
                title_left = (rc.right as f32) + 8.0 * s;
            }
            HeaderBtn::PortalBack => {
                if is_hov {
                    fill_round_rect(g, bx, by, bw, bh, 6.0 * s, argb(48, inp.fence.accent_rgb));
                }
                draw_icon_back(g, bcx, bcy, s, argb(235, inp.fence.accent_rgb));
                title_left = (rc.right as f32) + 6.0 * s;
            }
            other => {
                title_right = title_right.min(bx - 6.0 * s);
                if is_hov {
                    let bg = if pal.is_light {
                        rgba(15, 23, 42, 24)
                    } else {
                        rgba(255, 255, 255, 32)
                    };
                    fill_round_rect(g, bx, by, bw, bh, 6.0 * s, bg);
                }
                let ic_col = if is_hov {
                    argb(245, pal.title_rgb)
                } else {
                    argb(185, pal.subtitle_rgb)
                };
                match other {
                    HeaderBtn::SortToggle => draw_icon_sort(g, bcx, bcy, s, ic_col),
                    HeaderBtn::LockToggle => {
                        let lk_col = if inp.fence.locked {
                            argb(245, inp.fence.accent_rgb)
                        } else {
                            ic_col
                        };
                        draw_icon_lock(g, bcx, bcy, s, inp.fence.locked, lk_col);
                    }
                    HeaderBtn::RollToggle => {
                        draw_icon_chevron(g, bcx, bcy, s, inp.is_collapsed_visual, ic_col)
                    }
                    HeaderBtn::MoreMenu => draw_icon_more(g, bcx, bcy, s, ic_col),
                    _ => {}
                }
            }
        }
    }

    let sel_cnt = inp.selected_indices.len();
    let sel_suffix = if sel_cnt > 1 {
        format!("  (已选 {})", sel_cnt)
    } else {
        String::new()
    };
    let header_label = match &inp.fence.kind {
        FenceKind::Normal { .. } => {
            format!("{}  ·  {}{}", inp.fence.title, inp.items.len(), sel_suffix)
        }
        FenceKind::FolderPortal {
            root_path,
            current_path,
        } => {
            if !crate::model::is_portal_at_root(root_path, current_path) {
                let sub = std::path::Path::new(current_path)
                    .file_name()
                    .map(|x| x.to_string_lossy().into_owned())
                    .unwrap_or_else(|| inp.fence.title.clone());
                format!(
                    "{} / {}  ·  {}{}",
                    inp.fence.title,
                    sub,
                    inp.items.len(),
                    sel_suffix
                )
            } else {
                format!(
                    "{} [门户]  ·  {}{}",
                    inp.fence.title,
                    inp.items.len(),
                    sel_suffix
                )
            }
        }
    };

    if title_right > title_left + 20.0 {
        let title_rc = RectF {
            X: title_left,
            Y: cy,
            Width: title_right - title_left,
            Height: hdr_h,
        };
        if !pal.is_light {
            let shadow_rc = RectF {
                X: title_rc.X + 0.8 * s,
                Y: title_rc.Y + 1.0 * s,
                ..title_rc
            };
            fonts.draw_text(
                g,
                &header_label,
                shadow_rc,
                TextSpec {
                    px_size: 13.5 * s,
                    bold: true,
                    color: rgba(0, 0, 0, 150),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
        }
        fonts.draw_text(
            g,
            &header_label,
            title_rc,
            TextSpec {
                px_size: 13.5 * s,
                bold: true,
                color: argb(248, pal.title_rgb),
                h_align: STRING_ALIGN_NEAR,
                v_align: STRING_ALIGN_CENTER,
                nowrap: true,
            },
        );
    }

    if inp.is_collapsed_visual {
        return;
    }

    let clip_x = m.content_rect.left as f32;
    let clip_y = m.content_rect.top as f32;
    let clip_w = m.content_rect.width() as f32;
    let clip_h = m.content_rect.height() as f32;
    if clip_w <= 4.0 || clip_h <= 4.0 {
        return;
    }

    let _ = GdipSetClipRect(g, clip_x, clip_y, clip_w, clip_h, 0);

    if inp.portal_missing {
        fonts.draw_text(
            g,
            "门户目标文件夹当前不可用或已离线",
            RectF {
                X: clip_x,
                Y: clip_y,
                Width: clip_w,
                Height: clip_h,
            },
            TextSpec {
                px_size: 12.0 * s,
                bold: false,
                color: argb(200, 0xFCA5A5),
                h_align: STRING_ALIGN_CENTER,
                v_align: STRING_ALIGN_CENTER,
                nowrap: false,
            },
        );
    } else if inp.items.is_empty() {
        let hint = if inp.fence.kind.is_portal() {
            "此文件夹当前为空"
        } else {
            "拖拽桌面图标或外部文件至此栅栏"
        };
        fonts.draw_text(
            g,
            hint,
            RectF {
                X: clip_x,
                Y: clip_y,
                Width: clip_w,
                Height: clip_h,
            },
            TextSpec {
                px_size: 12.0 * s,
                bold: false,
                color: argb(140, pal.subtitle_rgb),
                h_align: STRING_ALIGN_CENTER,
                v_align: STRING_ALIGN_CENTER,
                nowrap: false,
            },
        );
    } else {
        for (idx, item) in inp.items.iter().enumerate() {
            let rc = m.item_rect(idx, inp.scroll_y);
            if rc.bottom < m.content_rect.top || rc.top > m.content_rect.bottom {
                continue;
            }
            let ix = rc.left as f32 + 2.0 * s;
            let iy = rc.top as f32 + 2.0 * s;
            let iw = (rc.width() as f32 - 4.0 * s).max(10.0);
            let ih = (rc.height() as f32 - 4.0 * s).max(10.0);

            let is_hov = inp.hovered_item == Some(idx);
            let is_sel = inp.selected_indices.contains(&idx);
            let is_prs = inp.pressed_item == Some(idx);

            if is_prs || is_sel || is_hov {
                let cell_box = RoundBox::new(ix, iy, iw, ih, 8.0 * s);
                if is_sel {
                    fill_round_rect(g, ix, iy, iw, ih, 8.0 * s, argb(58, inp.fence.accent_rgb));
                } else {
                    let (hr, hg, hb, ha) = pal.hover_fill_rgba;
                    let fill_a = if is_prs { ha.saturating_add(36) } else { ha };
                    fill_round_rect(g, ix, iy, iw, ih, 8.0 * s, rgba(hr, hg, hb, fill_a));
                }
                let border_col = if is_sel {
                    argb(230, inp.fence.accent_rgb)
                } else {
                    let (br, bg_c, bb, ba) = pal.hover_border_rgba;
                    rgba(br, bg_c, bb, ba)
                };
                let pen_w = if is_sel { 1.6 * s } else { 1.0 * s };
                stroke_round_rect(g, cell_box, border_col, pen_w);
            }

            if inp.drop_highlight_slot == Some(idx) {
                draw_line_aa(
                    g,
                    ix,
                    iy + 4.0 * s,
                    ix,
                    iy + ih - 4.0 * s,
                    argb(240, inp.fence.accent_rgb),
                    2.6 * s,
                );
            }

            let cached = get_or_load_icon(
                &item.raw_os_path,
                &item.key_id,
                item.is_clsid,
                m.icon_px,
                item.modified_secs,
            );
            let shrink = if is_prs { (2.0 * s).round() as i32 } else { 0 };
            let draw_sz = (m.icon_px - shrink * 2).max(16);
            let icon_x = rc.left + (rc.width() - draw_sz) / 2;
            let icon_y = rc.top + (6.0 * s).round() as i32 + shrink;

            let mut icon_bmp: *mut c_void = null_mut();
            if GdipCreateBitmapFromScan0(
                cached.width,
                cached.height,
                cached.width * 4,
                PIXEL_FORMAT_32BPP_PARGB,
                cached.pargb.as_ptr(),
                &mut icon_bmp,
            ) == 0
                && !icon_bmp.is_null()
            {
                let _ = GdipDrawImageRectI(g, icon_bmp, icon_x, icon_y, draw_sz, draw_sz);
                let _ = GdipDisposeImage(icon_bmp);
            }

            if inp.pinned_set.contains(&item.key_id) {
                fill_circle(
                    g,
                    (icon_x + draw_sz) as f32 - 2.0 * s,
                    icon_y as f32 + 3.0 * s,
                    3.5 * s,
                    argb(245, inp.fence.accent_rgb),
                );
            }

            let text_top = (rc.top + (8.0 * s).round() as i32 + m.icon_px) as f32;
            let text_h = (rc.bottom as f32 - text_top - 2.0 * s).max(14.0);
            let label_rc = RectF {
                X: rc.left as f32 + 3.0 * s,
                Y: text_top,
                Width: (rc.width() as f32 - 6.0 * s).max(16.0),
                Height: text_h,
            };
            if !pal.is_light {
                let sh_rc = RectF {
                    X: label_rc.X + 0.8 * s,
                    Y: label_rc.Y + 1.0 * s,
                    ..label_rc
                };
                fonts.draw_text(
                    g,
                    &item.display_name,
                    sh_rc,
                    TextSpec {
                        px_size: m.font_px,
                        bold: false,
                        color: rgba(0, 0, 0, 185),
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_NEAR,
                        nowrap: false,
                    },
                );
            }
            fonts.draw_text(
                g,
                &item.display_name,
                label_rc,
                TextSpec {
                    px_size: m.font_px,
                    bold: false,
                    color: argb(245, pal.item_text_rgb),
                    h_align: STRING_ALIGN_CENTER,
                    v_align: STRING_ALIGN_NEAR,
                    nowrap: false,
                },
            );
        }

        if inp.drop_highlight_slot == Some(inp.items.len()) {
            let last_rc = m.item_rect(inp.items.len() - 1, inp.scroll_y);
            draw_line_aa(
                g,
                last_rc.right as f32 - 2.0 * s,
                last_rc.top as f32 + 6.0 * s,
                last_rc.right as f32 - 2.0 * s,
                last_rc.bottom as f32 - 6.0 * s,
                argb(240, inp.fence.accent_rgb),
                2.6 * s,
            );
        }
    }

    // 绘制现代化半透明橡皮筋框选矩形（裁剪在卡片内容区内）
    if let Some(mq_raw) = inp.marquee_rect {
        let l = mq_raw.left.min(mq_raw.right).max(m.content_rect.left) as f32;
        let t = mq_raw.top.min(mq_raw.bottom).max(m.content_rect.top) as f32;
        let r = mq_raw.left.max(mq_raw.right).min(m.content_rect.right) as f32;
        let b = mq_raw.top.max(mq_raw.bottom).min(m.content_rect.bottom) as f32;
        if r > l + 1.5 && b > t + 1.5 {
            let mbox = RoundBox::new(l, t, r - l, b - t, 4.0 * s);
            fill_round_rect(g, l, t, r - l, b - t, 4.0 * s, argb(48, inp.fence.accent_rgb));
            stroke_round_rect(g, mbox, argb(235, inp.fence.accent_rgb), (1.4 * s).max(1.1));
        }
    }

    let _ = GdipResetClip(g);

    if m.max_scroll > 0 {
        let track_x = (m.card_rect.right as f32) - 7.5 * s;
        let track_y = clip_y + 2.0 * s;
        let track_h = (clip_h - 4.0 * s).max(20.0);
        let ratio = (clip_h / (m.total_content_h as f32)).clamp(0.12, 0.92);
        let thumb_h = (track_h * ratio).max(22.0 * s);
        let progress = (inp.scroll_y as f32) / (m.max_scroll as f32);
        let thumb_y = track_y + (track_h - thumb_h) * progress.clamp(0.0, 1.0);

        fill_round_rect(
            g,
            track_x,
            track_y,
            3.6 * s,
            track_h,
            1.8 * s,
            rgba(148, 163, 184, 32),
        );
        fill_round_rect(
            g,
            track_x,
            thumb_y,
            3.6 * s,
            thumb_h,
            1.8 * s,
            argb(175, inp.fence.accent_rgb),
        );
    }

    if !inp.fence.locked {
        let gx = cx + cw - 6.0 * s;
        let gy = cy + ch - 6.0 * s;
        let gc = rgba(148, 163, 184, 85);
        draw_line_aa(g, gx - 6.0 * s, gy, gx, gy - 6.0 * s, gc, 1.2 * s);
        draw_line_aa(g, gx - 2.5 * s, gy, gx, gy - 2.5 * s, gc, 1.2 * s);
    }
}

pub fn render_and_present_drag_ghost(
    hwnd: HWND,
    scr_x: i32,
    scr_y: i32,
    size_px: i32,
    item: &DesktopEntry,
    drag_count: usize,
    accent_rgb: u32,
) {
    let clamped_sz = size_px.clamp(32, 256);
    unsafe {
        let Some(mut canvas) = VerifiedDibCanvas::create(clamped_sz, clamped_sz) else {
            return;
        };
        let ok = canvas.draw_with_gdiplus(TEXT_HINT_ANTI_ALIAS_GRID_FIT, |g| {
            let fsz = clamped_sz as f32;
            let pad = if drag_count > 1 { 6.0 } else { 2.0 };
            if drag_count > 1 {
                let back_box = RoundBox::new(pad + 4.0, pad + 4.0, fsz - pad * 2.0, fsz - pad * 2.0, 12.0);
                fill_round_rect(
                    g,
                    back_box.x,
                    back_box.y,
                    back_box.w,
                    back_box.h,
                    12.0,
                    rgba(15, 23, 42, 145),
                );
                stroke_round_rect(g, back_box, argb(140, accent_rgb), 1.3);
            }
            let gbox = RoundBox::new(pad, pad, fsz - pad * 2.0, fsz - pad * 2.0, 12.0);
            fill_round_rect(g, gbox.x, gbox.y, gbox.w, gbox.h, 12.0, rgba(15, 23, 42, 205));
            stroke_round_rect(g, gbox, argb(225, accent_rgb), 1.8);

            let ic_sz = (clamped_sz * 58) / 100;
            let cached = get_or_load_icon(
                &item.raw_os_path,
                &item.key_id,
                item.is_clsid,
                ic_sz,
                item.modified_secs,
            );
            let mut ibmp: *mut c_void = null_mut();
            if GdipCreateBitmapFromScan0(
                cached.width,
                cached.height,
                cached.width * 4,
                PIXEL_FORMAT_32BPP_PARGB,
                cached.pargb.as_ptr(),
                &mut ibmp,
            ) == 0
                && !ibmp.is_null()
            {
                let ix = (clamped_sz - ic_sz) / 2;
                let iy = (clamped_sz - ic_sz) / 2;
                let _ = GdipDrawImageRectI(g, ibmp, ix, iy, ic_sz, ic_sz);
                let _ = GdipDisposeImage(ibmp);
            }

            if drag_count > 1 {
                let fonts = GpFontSet::new();
                let badge_txt = if drag_count > 99 {
                    "99+".to_string()
                } else {
                    drag_count.to_string()
                };
                let bh = (fsz * 0.30).clamp(18.0, 28.0);
                let bw = if badge_txt.len() >= 3 {
                    bh * 1.45
                } else if badge_txt.len() == 2 {
                    bh * 1.2
                } else {
                    bh
                };
                let bx = (fsz - bw - 1.5).max(0.0);
                let by = 1.5;
                fill_round_rect(g, bx, by, bw, bh, bh * 0.5, argb(250, accent_rgb));
                stroke_round_rect(
                    g,
                    RoundBox::new(bx, by, bw, bh, bh * 0.5),
                    rgba(255, 255, 255, 220),
                    1.3,
                );
                fonts.draw_text(
                    g,
                    &badge_txt,
                    RectF {
                        X: bx,
                        Y: by,
                        Width: bw,
                        Height: bh,
                    },
                    TextSpec {
                        px_size: (bh * 0.58).max(10.5),
                        bold: true,
                        color: rgba(255, 255, 255, 255),
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
            }
        });
        if ok {
            canvas.present_layered(hwnd, scr_x - clamped_sz / 2, scr_y - clamped_sz / 2, 232);
        }
    }
}

/// 绘制并呈现底部任务栏最左侧的极简四宫格方框图标按钮（无任何文字、周边 100% 视觉透明，仅保留 4 个圆角方框）
pub fn render_and_present_taskbar_pill(
    hwnd: HWND,
    win_rc: RECT,
    scale: f32,
    active_rem_secs: Option<u32>,
    hovered: bool,
) -> bool {
    let win_w = win_rc.width();
    let win_h = win_rc.height();
    unsafe {
        let Some(mut canvas) = VerifiedDibCanvas::create(win_w, win_h) else {
            return false;
        };
        let is_active = active_rem_secs.is_some();
        let fw = win_w as f32;
        let fh = win_h as f32;

        // 悬停或置顶激活时四宫格轻微呼吸舒展，完全不绘制任何背景底框与文字
        let cell = if hovered {
            7.8 * scale
        } else {
            7.2 * scale
        };
        let gap = 2.6 * scale;
        let total = cell * 2.0 + gap;
        let gx = (fw - total) * 0.5;
        let gy = (fh - total) * 0.5;
        let r = (1.9 * scale).max(1.2);

        let drew = canvas.draw_with_gdiplus(TEXT_HINT_ANTI_ALIAS_GRID_FIT, |g| {
            let colors: [u32; 4] = if is_active {
                // 置顶浮出激活态：高明度冰青电光色系 + 亮白描边提示
                [0x38BDF8, 0x22D3EE, 0x34D399, 0x60A5FA]
            } else {
                // 常态：经典四色圆角方框（天蓝、靛紫、翠绿、琥珀金）
                [0x38BDF8, 0x818CF8, 0x34D399, 0xFBBF24]
            };
            let alpha: u8 = if hovered || is_active { 255 } else { 246 };
            let coords = [
                (gx, gy, colors[0]),
                (gx + cell + gap, gy, colors[1]),
                (gx, gy + cell + gap, colors[2]),
                (gx + cell + gap, gy + cell + gap, colors[3]),
            ];

            for (cx, cy, rgb) in coords {
                let box_rc = RoundBox::new(cx, cy, cell, cell, r);
                fill_round_rect(g, cx, cy, cell, cell, r, argb(alpha, rgb));
                if is_active {
                    stroke_round_rect(
                        g,
                        box_rc,
                        rgba(255, 255, 255, 235),
                        (1.15 * scale).max(1.0),
                    );
                } else if hovered {
                    stroke_round_rect(
                        g,
                        box_rc,
                        rgba(255, 255, 255, 165),
                        (1.0 * scale).max(0.9),
                    );
                }
            }
        });

        if drew {
            let _ = GdiFlush();
            // 仅在 4 个方框外接包围盒内的十字透明间隙补 Alpha = 1（0.39% 透明度肉眼 100% 全透明无痕迹，防止鼠标点在十字缝隙穿透落空）
            let x0 = (gx.floor() as i32).clamp(0, win_w);
            let y0 = (gy.floor() as i32).clamp(0, win_h);
            let x1 = ((gx + total).ceil() as i32).clamp(0, win_w);
            let y1 = ((gy + total).ceil() as i32).clamp(0, win_h);
            let stride = canvas.stride_i32 as usize;
            for py in y0..y1 {
                let row_off = (py as usize) * stride;
                for px in x0..x1 {
                    let a_ptr = canvas.bits.add(row_off + (px as usize) * 4 + 3);
                    if *a_ptr == 0 {
                        *a_ptr = 1;
                    }
                }
            }
            canvas.present_layered(hwnd, win_rc.left, win_rc.top, 255)
        } else {
            false
        }
    }
}

/// 将指定窗口通过 PrintWindow(PW_RENDERFULLCONTENT) 无遮挡捕获保存为 PNG，或将离屏 BGRA 缓冲编码保存为 PNG
pub fn save_bgra_buffer_as_png(width: i32, height: i32, bgra: &[u8], out_path: &std::path::Path) -> bool {
    const PNG_CLSID: GUID = GUID {
        Data1: 0x557CF406,
        Data2: 0x1A04,
        Data3: 0x11D3,
        Data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E],
    };
    const PIXEL_FORMAT_32BPP_RGB: i32 = 0x0002_2009;
    if width <= 0 || height <= 0 {
        return false;
    }
    let Some(expected) = (width as usize).checked_mul(height as usize).and_then(|n| n.checked_mul(4)) else {
        return false;
    };
    if bgra.len() < expected {
        return false;
    }
    unsafe {
        let mut gp_bmp: *mut c_void = null_mut();
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PIXEL_FORMAT_32BPP_RGB,
            bgra.as_ptr(),
            &mut gp_bmp,
        ) != 0
            || gp_bmp.is_null()
        {
            return false;
        }
        let wfile = os_to_wide(out_path.as_os_str());
        let ok = GdipSaveImageToFile(gp_bmp, wfile.as_ptr(), &PNG_CLSID, null_mut()) == 0;
        let _ = GdipDisposeImage(gp_bmp);
        ok
    }
}

pub fn capture_hwnd_to_png(hwnd: HWND, out_path: &std::path::Path) -> bool {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc) == 0 {
            return false;
        }
        let w = rc.width();
        let h = rc.height();
        let Some(canvas) = VerifiedDibCanvas::create(w, h) else {
            return false;
        };
        let _ = UpdateWindow(hwnd);
        // PW_RENDERFULLCONTENT = 2 (支持 DWM 合成窗口无遮挡截取)
        if PrintWindow(hwnd, canvas.hdc_mem, 2) == 0 && PrintWindow(hwnd, canvas.hdc_mem, 0) == 0 {
            return false;
        }
        let _ = GdiFlush();
        let total = (w as usize) * (h as usize) * 4;
        let slice = std::slice::from_raw_parts(canvas.bits, total);
        save_bgra_buffer_as_png(w, h, slice, out_path)
    }
}

/// 在模拟桌面深色极光壁纸画布上合成导出指定显示器的全部活跃磨砂栅栏预览图（零前台窗口干扰）
pub fn export_monitor_fences_composite_png(
    mon: &MonitorInfo,
    scenes: &[FenceRenderInput<'_>],
    out_path: &std::path::Path,
) -> bool {
    unsafe {
        let Some(mut canvas) = VerifiedDibCanvas::create(mon.w, mon.h) else {
            return false;
        };
        let drew = canvas.draw_with_gdiplus(TEXT_HINT_ANTI_ALIAS_GRID_FIT, |g| {
            // 绘制优雅的深色桌面壁纸底衬以便清晰检验磨砂半透明、柔光阴影与文字对比度
            let bg_box = RoundBox::new(0.0, 0.0, mon.w as f32, mon.h as f32, 0.0);
            fill_round_rect_gradient(g, bg_box, argb(255, 0x1E293B), argb(255, 0x0F172A));
            fill_circle(
                g,
                (mon.w as f32) * 0.25,
                (mon.h as f32) * 0.35,
                (mon.h as f32) * 0.42,
                rgba(37, 99, 235, 38),
            );
            for sc in scenes {
                let Some(mut sub) = VerifiedDibCanvas::create(
                    sc.fence.w,
                    if sc.is_collapsed_visual {
                        sc.metrics.rolled_win_h
                    } else {
                        sc.fence.h
                    },
                ) else {
                    continue;
                };
                if sub.draw_with_gdiplus(TEXT_HINT_ANTI_ALIAS_GRID_FIT, |sg| {
                    draw_fence_scene(sg, sc);
                }) {
                    let mut sub_bmp: *mut c_void = null_mut();
                    if GdipCreateBitmapFromScan0(
                        sub.width,
                        sub.height,
                        sub.stride_i32,
                        PIXEL_FORMAT_32BPP_PARGB,
                        sub.bits,
                        &mut sub_bmp,
                    ) == 0
                        && !sub_bmp.is_null()
                    {
                        let rx = sc.fence.x - mon.x;
                        let ry = sc.fence.y - mon.y;
                        let _ = GdipDrawImageRectI(g, sub_bmp, rx, ry, sub.width, sub.height);
                        let _ = GdipDisposeImage(sub_bmp);
                    }
                }
            }
        });
        if !drew {
            return false;
        }
        let _ = GdiFlush();
        let total = (mon.w as usize) * (mon.h as usize) * 4;
        let slice = std::slice::from_raw_parts(canvas.bits, total);
        save_bgra_buffer_as_png(mon.w, mon.h, slice, out_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_marquee_hit_test_and_gap_channel() {
        let m = FenceLayoutMetrics::compute(520, 380, 96, IconScaleMode::Standard, 10, false);
        assert!(m.cols >= 3);
        let r0 = m.item_rect(0, 0);
        let r1 = m.item_rect(1, 0);
        // 跨越前两个格子的橡皮筋框选矩形必须准确选中 [0, 1]
        let mq = RECT {
            left: r0.left + 8,
            top: r0.top + 8,
            right: r1.right - 8,
            bottom: r1.bottom - 8,
        };
        let hits = m.hit_test_marquee(mq, 0, 10);
        assert_eq!(hits, vec![0, 1]);

        // 反向拖动（从右下往左上拉框）同样准确选中 [0, 1]
        let mq_rev = RECT {
            left: r1.right - 8,
            top: r1.bottom - 8,
            right: r0.left + 8,
            bottom: r0.top + 8,
        };
        assert_eq!(m.hit_test_marquee(mq_rev, 0, 10), vec![0, 1]);

        // 相邻两格子交界线正中属于框选起手缝隙通道，不误判为点中图标
        assert_eq!(m.hit_test_item(r0.right, (r0.top + r0.bottom) / 2, 0, 10), None);
    }

    #[test]
    fn test_high_dpi_short_card_metrics_never_inverted() {
        for dpi in [96u32, 144, 192, 240, 288] {
            for win_h in [80i32, 120, 140, 150, 165, 220] {
                for win_w in [160i32, 220, 320] {
                    let m = FenceLayoutMetrics::compute(
                        win_w,
                        win_h,
                        dpi,
                        IconScaleMode::Standard,
                        8,
                        true,
                    );
                    assert!(
                        m.card_rect.right >= m.card_rect.left
                            && m.card_rect.bottom >= m.card_rect.top
                    );
                    assert!(
                        m.content_rect.right >= m.content_rect.left,
                        "content_rect X inverted at dpi={} w={} h={}: {:?}",
                        dpi,
                        win_w,
                        win_h,
                        m.content_rect
                    );
                    assert!(
                        m.content_rect.bottom >= m.content_rect.top,
                        "content_rect Y inverted at dpi={} w={} h={}: {:?}",
                        dpi,
                        win_w,
                        win_h,
                        m.content_rect
                    );
                    let clamped_x = 150.clamp(m.content_rect.left, m.content_rect.right);
                    let clamped_y = 140.clamp(m.content_rect.top, m.content_rect.bottom);
                    assert!(clamped_x >= m.content_rect.left && clamped_x <= m.content_rect.right);
                    assert!(clamped_y >= m.content_rect.top && clamped_y <= m.content_rect.bottom);
                }
            }
        }
    }
}
