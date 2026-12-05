// src/spotlight_wnd.rs — Alt+F 全局闪电搜索悬浮启动器 & 安全模态中文输入小框
use crate::icon_cache::get_or_load_icon;
use crate::model::{resolve_portal_entry_for_open, DesktopEntry};
use crate::renderer::*;
use crate::win_api::*;
use core::ffi::c_void;
use std::cell::RefCell;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Once;

const SPOTLIGHT_CLASS: &str = "PrismFenceSpotlightWnd";
const PROMPT_CLASS: &str = "PrismFencePromptModalWnd";
const EDIT_ORIG_PROC_PROP: &str = "PrismFenceEditOrigWndProc";
const ID_EDIT_SEARCH: isize = 1001;
const ID_EDIT_PROMPT: isize = 1002;

#[derive(Clone)]
pub struct SearchCandidate {
    pub entry: DesktopEntry,
    pub fence_title: String,
    pub fence_accent: u32,
    pub portal_root: Option<String>,
}

fn launch_spotlight_candidate(owner: HWND, cand: &SearchCandidate) {
    if let Some(ref root) = cand.portal_root {
        if let Some(vp) = resolve_portal_entry_for_open(root, Path::new(&cand.entry.raw_os_path)) {
            shell_open_path(owner, vp.as_os_str(), false, false);
        } else {
            show_warning_box(
                owner,
                "门户边界保护",
                "已拦截打开操作：该搜索条目已超出所属文件夹门户范围或不可访问",
            );
        }
    } else {
        shell_open_path(
            owner,
            &cand.entry.raw_os_path,
            cand.entry.is_clsid,
            false,
        );
    }
}

struct SpotlightState {
    hwnd: HWND,
    edit_hwnd: HWND,
    edit_bg_brush: HBRUSH,
    edit_font: HFONT,
    dpi: u32,
    query: String,
    all_candidates: Vec<SearchCandidate>,
    filtered: Vec<SearchCandidate>,
    selected_idx: usize,
    hovered_idx: Option<usize>,
}

thread_local! {
    static SPOTLIGHT: RefCell<Option<SpotlightState>> = const { RefCell::new(None) };
    static PROMPT_MODAL: RefCell<Option<PromptModalState>> = const { RefCell::new(None) };
}

static REGISTER_CLASSES: Once = Once::new();

fn ensure_classes_registered() {
    REGISTER_CLASSES.call_once(|| unsafe {
        let hinst = GetModuleHandleW(null());
        let cursor = LoadCursorW(0, std::ptr::without_provenance(IDC_ARROW));
        let app_icon = LoadIconW(hinst, std::ptr::without_provenance(1));

        let cls_spot = to_wide(SPOTLIGHT_CLASS);
        let wc_spot = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(spotlight_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: app_icon,
            hCursor: cursor,
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: cls_spot.as_ptr(),
            hIconSm: app_icon,
        };
        let _ = RegisterClassExW(&wc_spot);

        let cls_prompt = to_wide(PROMPT_CLASS);
        let wc_prompt = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(prompt_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: app_icon,
            hCursor: cursor,
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: cls_prompt.as_ptr(),
            hIconSm: app_icon,
        };
        let _ = RegisterClassExW(&wc_prompt);
    });
}

/// 将子类化前的原窗口过程直接绑定在 EDIT 控件自身窗口属性上，彻底摆脱对 RefCell 的依赖
unsafe fn attach_edit_subclass(edit_hwnd: HWND, new_proc: WNDPROC) {
    if edit_hwnd == 0 {
        return;
    }
    let prev = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, new_proc as *const () as isize);
    if prev != 0 {
        let wprop = to_wide(EDIT_ORIG_PROC_PROP);
        if SetPropW(edit_hwnd, wprop.as_ptr(), prev) == 0 {
            // 若属性写入失败则立即回滚子类化，绝不丢失原窗口过程
            let _ = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, prev);
        }
    }
}

unsafe fn call_orig_edit_proc(edit_hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    let wprop = to_wide(EDIT_ORIG_PROC_PROP);
    let raw = if msg == WM_NCDESTROY {
        RemovePropW(edit_hwnd, wprop.as_ptr())
    } else {
        GetPropW(edit_hwnd, wprop.as_ptr())
    };
    if raw != 0 {
        let orig: WNDPROC = std::mem::transmute(raw);
        CallWindowProcW(orig, edit_hwnd, msg, wp, lp)
    } else {
        DefWindowProcW(edit_hwnd, msg, wp, lp)
    }
}

unsafe fn create_ui_font(px_height: i32) -> HFONT {
    let face = to_wide("Microsoft YaHei UI");
    CreateFontW(
        -px_height.max(10),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        face.as_ptr(),
    )
}

fn monitor_under_cursor() -> MonitorInfo {
    let mons = enumerate_monitors();
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    mons.iter()
        .find(|m| pt.x >= m.x && pt.x < m.x + m.w && pt.y >= m.y && pt.y < m.y + m.h)
        .cloned()
        .unwrap_or_else(|| mons[0].clone())
}

pub fn toggle_or_show_spotlight(candidates: Vec<SearchCandidate>, force_show: bool) {
    ensure_classes_registered();

    let existing_hwnd = SPOTLIGHT.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.hwnd))
            .unwrap_or(0)
    });

    if existing_hwnd != 0 {
        let visible = unsafe { IsWindowVisible(existing_hwnd) != 0 };
        if visible && !force_show {
            unsafe {
                let _ = ShowWindow(existing_hwnd, SW_HIDE);
            }
            return;
        }
        position_and_populate_spotlight(existing_hwnd, candidates);
        return;
    }

    unsafe {
        let hinst = GetModuleHandleW(null());
        let mon = monitor_under_cursor();
        let s = mon.scale();
        let w = (600.0 * s).round() as i32;
        let h = (430.0 * s).round() as i32;
        let x = mon.work_x + (mon.work_w - w) / 2;
        let y = mon.work_y + ((mon.work_h - h) as f32 * 0.28).round() as i32;

        let cls = to_wide(SPOTLIGHT_CLASS);
        let title = to_wide("PrismFence 闪电搜索");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            0,
            0,
            hinst,
            null_mut(),
        );
        if hwnd == 0 {
            return;
        }
        apply_win11_dark_round_window(hwnd, false);

        let dpi = GetDpiForWindow(hwnd).max(96);
        let s_actual = (dpi as f32) / 96.0;
        let edit_cls = to_wide("EDIT");
        let edit_x = (50.0 * s_actual).round() as i32;
        let edit_y = (18.0 * s_actual).round() as i32;
        let edit_w = (w - edit_x - (24.0 * s_actual).round() as i32).max(80);
        let edit_h = (30.0 * s_actual).round() as i32;
        let edit_hwnd = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL,
            edit_x,
            edit_y,
            edit_w,
            edit_h,
            hwnd,
            ID_EDIT_SEARCH as HMENU,
            hinst,
            null_mut(),
        );

        let hfont = create_ui_font((16.0 * s_actual).round() as i32);
        if edit_hwnd != 0 && hfont != 0 {
            let _ = SendMessageW(edit_hwnd, WM_SETFONT, hfont as usize, 1);
            let cue = to_wide("搜索桌面应用、快捷方式、文档或门户目录... (Enter 启动 / Esc 关闭)");
            let _ = SendMessageW(edit_hwnd, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
        }

        attach_edit_subclass(edit_hwnd, spotlight_edit_subclass_proc);

        let bg_brush = CreateSolidBrush(0x0033_2017);

        let mut st = SpotlightState {
            hwnd,
            edit_hwnd,
            edit_bg_brush: bg_brush,
            edit_font: hfont,
            dpi,
            query: String::new(),
            all_candidates: candidates,
            filtered: Vec::new(),
            selected_idx: 0,
            hovered_idx: None,
        };
        recompute_spotlight_filter(&mut st);

        SPOTLIGHT.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = Some(st);
            }
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if edit_hwnd != 0 {
            let _ = SetFocus(edit_hwnd);
        }
        let _ = InvalidateRect(hwnd, null(), 0);
    }
}

fn position_and_populate_spotlight(hwnd: HWND, candidates: Vec<SearchCandidate>) {
    let mon = monitor_under_cursor();
    let s = mon.scale();
    let w = (600.0 * s).round() as i32;
    let h = (430.0 * s).round() as i32;
    let x = mon.work_x + (mon.work_w - w) / 2;
    let y = mon.work_y + ((mon.work_h - h) as f32 * 0.28).round() as i32;

    let mut edit_hwnd = 0;
    let mut old_font_to_free = 0;
    let new_font = unsafe { create_ui_font((16.0 * s).round() as i32) };

    SPOTLIGHT.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                if st.dpi != mon.dpi && new_font != 0 {
                    old_font_to_free = st.edit_font;
                    st.edit_font = new_font;
                } else if new_font != 0 {
                    old_font_to_free = new_font;
                }
                st.dpi = mon.dpi;
                st.all_candidates = candidates;
                st.query.clear();
                st.selected_idx = 0;
                st.hovered_idx = None;
                recompute_spotlight_filter(st);
                edit_hwnd = st.edit_hwnd;
            }
        }
    });

    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        if edit_hwnd != 0 {
            let cur_font = SPOTLIGHT.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.edit_font))
                    .unwrap_or(0)
            });
            if cur_font != 0 {
                let _ = SendMessageW(edit_hwnd, WM_SETFONT, cur_font as usize, 1);
            }
            let edit_x = (50.0 * s).round() as i32;
            let edit_y = (18.0 * s).round() as i32;
            let edit_w = (w - edit_x - (24.0 * s).round() as i32).max(80);
            let edit_h = (30.0 * s).round() as i32;
            let _ = SetWindowPos(edit_hwnd, 0, edit_x, edit_y, edit_w, edit_h, SWP_NOZORDER);
            let empty = [0u16];
            let _ = SetWindowTextW(edit_hwnd, empty.as_ptr());
        }
        if old_font_to_free != 0 {
            let _ = DeleteObject(old_font_to_free);
        }
        let _ = SetForegroundWindow(hwnd);
        if edit_hwnd != 0 {
            let _ = SetFocus(edit_hwnd);
        }
        let _ = InvalidateRect(hwnd, null(), 0);
    }
}

fn recompute_spotlight_filter(st: &mut SpotlightState) {
    let q = st.query.trim().to_lowercase();
    let terms: Vec<&str> = q.split_whitespace().filter(|t| !t.is_empty()).collect();
    let mut scored: Vec<(i32, SearchCandidate)> = Vec::new();

    for c in &st.all_candidates {
        if terms.is_empty() {
            let base = if c.entry.is_system { 50 } else { 100 };
            scored.push((base, c.clone()));
            continue;
        }
        let name_l = c.entry.display_name.to_lowercase();
        let fence_l = c.fence_title.to_lowercase();
        let target_l = c.entry.target_path.to_lowercase();
        let ext_l = c.entry.ext.to_lowercase();

        let mut all_match = true;
        let mut score = 0i32;
        for &t in &terms {
            if name_l == t {
                score += 500;
            } else if name_l.starts_with(t) {
                score += 260;
            } else if name_l.contains(t) {
                score += 150;
            } else if fence_l.contains(t) {
                score += 70;
            } else if ext_l.contains(t) || target_l.contains(t) {
                score += 45;
            } else {
                all_match = false;
                break;
            }
        }
        if all_match {
            scored.push((score, c.clone()));
        }
    }

    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.entry.display_name.cmp(&b.1.entry.display_name))
    });
    st.filtered = scored.into_iter().take(7).map(|(_, c)| c).collect();
    if st.selected_idx >= st.filtered.len() {
        st.selected_idx = 0;
    }
}

unsafe extern "system" fn spotlight_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    if msg == WM_KEYDOWN && matches!(wp, VK_UP | VK_DOWN | VK_RETURN | VK_ESCAPE) {
        let parent = SPOTLIGHT.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|b| b.as_ref().map(|s| s.hwnd))
                .unwrap_or(0)
        });
        if parent != 0 {
            let _ = PostMessageW(parent, WM_APP_SPOTLIGHT_NAV, wp, 0);
        }
        return 0;
    }
    if msg == WM_CHAR && (wp == 0x0D || wp == 0x1B) {
        return 0;
    }
    call_orig_edit_proc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn spotlight_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_NCDESTROY => {
            let mut free_brush = 0;
            let mut free_font = 0;
            SPOTLIGHT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if b.as_ref().map(|s| s.hwnd) == Some(hwnd) {
                        if let Some(st) = b.take() {
                            free_brush = st.edit_bg_brush;
                            free_font = st.edit_font;
                        }
                    }
                }
            });
            if free_brush != 0 {
                let _ = DeleteObject(free_brush);
            }
            if free_font != 0 {
                let _ = DeleteObject(free_font);
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF).max(96) as u32;
            let suggested = *(lp as *const RECT);
            let s = (new_dpi as f32) / 96.0;
            let new_font = create_ui_font((16.0 * s).round() as i32);
            let mut edit_hwnd = 0;
            let mut old_font = 0;

            SPOTLIGHT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.dpi = new_dpi;
                        edit_hwnd = st.edit_hwnd;
                        if new_font != 0 {
                            old_font = st.edit_font;
                            st.edit_font = new_font;
                        }
                    }
                }
            });

            let _ = SetWindowPos(
                hwnd,
                0,
                suggested.left,
                suggested.top,
                suggested.width(),
                suggested.height(),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if edit_hwnd != 0 {
                if new_font != 0 {
                    let _ = SendMessageW(edit_hwnd, WM_SETFONT, new_font as usize, 1);
                }
                let edit_x = (50.0 * s).round() as i32;
                let edit_y = (18.0 * s).round() as i32;
                let edit_w = (suggested.width() - edit_x - (24.0 * s).round() as i32).max(80);
                let edit_h = (30.0 * s).round() as i32;
                let _ = SetWindowPos(edit_hwnd, 0, edit_x, edit_y, edit_w, edit_h, SWP_NOZORDER);
            }
            if old_font != 0 {
                let _ = DeleteObject(old_font);
            }
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            SetTextColor(hdc, 0x00FC_FAF8);
            SetBkColor(hdc, 0x0033_2017);
            SPOTLIGHT.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.edit_bg_brush))
                    .unwrap_or(0)
            })
        }
        WM_COMMAND => {
            let code = ((wp >> 16) & 0xFFFF) as u16;
            let id = (wp & 0xFFFF) as isize;
            if id == ID_EDIT_SEARCH && code == EN_CHANGE {
                let edit_hwnd = SPOTLIGHT.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| b.as_ref().map(|s| s.edit_hwnd))
                        .unwrap_or(0)
                });
                if edit_hwnd != 0 {
                    let len = GetWindowTextLengthW(edit_hwnd);
                    let mut buf = vec![0u16; (len.max(0) as usize) + 2];
                    if len > 0 {
                        let _ = GetWindowTextW(edit_hwnd, buf.as_mut_ptr(), len + 1);
                    }
                    let txt = from_wide_nul(&buf);
                    SPOTLIGHT.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(st) = b.as_mut() {
                                st.query = txt;
                                st.selected_idx = 0;
                                recompute_spotlight_filter(st);
                            }
                        }
                    });
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            }
            0
        }
        WM_APP_SPOTLIGHT_NAV => {
            let mut launch_cand: Option<SearchCandidate> = None;
            let mut should_hide = false;
            SPOTLIGHT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        match wp {
                            VK_DOWN => {
                                if !st.filtered.is_empty() {
                                    st.selected_idx = (st.selected_idx + 1) % st.filtered.len();
                                }
                            }
                            VK_UP => {
                                if !st.filtered.is_empty() {
                                    st.selected_idx = if st.selected_idx == 0 {
                                        st.filtered.len() - 1
                                    } else {
                                        st.selected_idx - 1
                                    };
                                }
                            }
                            VK_RETURN => {
                                if let Some(cand) = st.filtered.get(st.selected_idx) {
                                    launch_cand = Some(cand.clone());
                                    should_hide = true;
                                }
                            }
                            VK_ESCAPE => {
                                should_hide = true;
                            }
                            _ => {}
                        }
                    }
                }
            });
            if should_hide {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else {
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            if let Some(cand) = launch_cand {
                launch_spotlight_candidate(hwnd, &cand);
            }
            0
        }
        WM_ACTIVATE => {
            if (wp & 0xFFFF) == WA_INACTIVE {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_MOUSEMOVE => {
            let my = get_y_lparam(lp);
            let mut changed = false;
            SPOTLIGHT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        let s = (st.dpi.max(96) as f32) / 96.0;
                        let list_top = (68.0 * s).round() as i32;
                        let row_h = (48.0 * s).round() as i32;
                        let new_hov = if my >= list_top {
                            let idx = ((my - list_top) / row_h) as usize;
                            if idx < st.filtered.len() {
                                Some(idx)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        if new_hov != st.hovered_idx {
                            st.hovered_idx = new_hov;
                            if let Some(i) = new_hov {
                                st.selected_idx = i;
                            }
                            changed = true;
                        }
                    }
                }
            });
            if changed {
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let my = get_y_lparam(lp);
            let mut launch_cand: Option<SearchCandidate> = None;
            SPOTLIGHT.with(|cell| {
                if let Ok(b) = cell.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        let s = (st.dpi.max(96) as f32) / 96.0;
                        let list_top = (68.0 * s).round() as i32;
                        let row_h = (48.0 * s).round() as i32;
                        if my >= list_top {
                            let idx = ((my - list_top) / row_h) as usize;
                            if let Some(cand) = st.filtered.get(idx) {
                                launch_cand = Some(cand.clone());
                            }
                        }
                    }
                }
            });
            if let Some(cand) = launch_cand {
                let _ = ShowWindow(hwnd, SW_HIDE);
                launch_spotlight_candidate(hwnd, &cand);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if hdc != 0 {
                paint_spotlight(hwnd, hdc);
            }
            let _ = EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn paint_spotlight(hwnd: HWND, hdc: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w = rc.width();
    let h = rc.height();
    if w <= 4 || h <= 4 {
        return;
    }

    // 先在极短借用内复制只读渲染快照，立即释放借用以彻底避免绘制期 Shell COM 重入冲突
    let snap = SPOTLIGHT.with(|cell| {
        cell.try_borrow().ok().and_then(|b| {
            b.as_ref()
                .map(|st| (st.dpi, st.filtered.clone(), st.selected_idx))
        })
    });
    let Some((dpi, filtered, selected_idx)) = snap else {
        return;
    };

    let mem_dc = CreateCompatibleDC(hdc);
    if mem_dc == 0 {
        return;
    }
    let mem_bm = CreateCompatibleBitmap(hdc, w, h);
    if mem_bm == 0 {
        let _ = DeleteDC(mem_dc);
        return;
    }
    let old_bm = SelectObject(mem_dc, mem_bm);
    if old_bm == 0 {
        let _ = DeleteObject(mem_bm);
        let _ = DeleteDC(mem_dc);
        return;
    }

    let mut drew = false;
    let mut g: *mut c_void = null_mut();
    if GdipCreateFromHDC(mem_dc, &mut g) == 0 && !g.is_null() {
        let _ = GdipSetSmoothingMode(g, SMOOTHING_MODE_ANTI_ALIAS);
        let _ = GdipSetInterpolationMode(g, INTERPOLATION_HIGH_QUALITY_BICUBIC);
        let _ = GdipSetTextRenderingHint(g, TEXT_HINT_CLEAR_TYPE_GRID_FIT);
        let _ = GdipGraphicsClear(g, argb(255, 0x0F172A));

        let s = (dpi.max(96) as f32) / 96.0;
        let fonts = GpFontSet::new();

        let ibox = RoundBox::new(12.0 * s, 12.0 * s, (w as f32) - 24.0 * s, 42.0 * s, 10.0 * s);
        fill_round_rect(g, ibox.x, ibox.y, ibox.w, ibox.h, ibox.r, argb(255, 0x172033));
        stroke_round_rect(g, ibox, argb(180, 0x38BDF8), 1.2 * s);

        let scx = 29.0 * s;
        let scy = 32.0 * s;
        let mut pen: *mut c_void = null_mut();
        if GdipCreatePen1(argb(235, 0x38BDF8), 1.8 * s, UNIT_PIXEL, &mut pen) == 0
            && !pen.is_null()
        {
            let _ = GdipDrawEllipse(g, pen, scx - 6.5 * s, scy - 6.5 * s, 11.0 * s, 11.0 * s);
            let _ = GdipDrawLine(
                g,
                pen,
                scx + 3.0 * s,
                scy + 3.0 * s,
                scx + 7.5 * s,
                scy + 7.5 * s,
            );
            let _ = GdipDeletePen(pen);
        }

        let list_top = (68.0 * s).round() as i32;
        let row_h = (48.0 * s).round() as i32;

        if filtered.is_empty() {
            fonts.draw_text(
                g,
                "未找到匹配的桌面图标或门户文件",
                RectF {
                    X: 20.0 * s,
                    Y: list_top as f32 + 40.0 * s,
                    Width: (w as f32) - 40.0 * s,
                    Height: 40.0 * s,
                },
                TextSpec {
                    px_size: 14.0 * s,
                    bold: false,
                    color: argb(180, 0x94A3B8),
                    h_align: STRING_ALIGN_CENTER,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
        } else {
            for (idx, cand) in filtered.iter().enumerate() {
                let ry = list_top + (idx as i32) * row_h;
                let is_sel = idx == selected_idx;

                if is_sel {
                    let rbox = RoundBox::new(
                        12.0 * s,
                        ry as f32 + 2.0 * s,
                        (w as f32) - 24.0 * s,
                        (row_h as f32) - 4.0 * s,
                        8.0 * s,
                    );
                    fill_round_rect(g, rbox.x, rbox.y, rbox.w, rbox.h, rbox.r, rgba(56, 189, 248, 38));
                    stroke_round_rect(g, rbox, rgba(56, 189, 248, 125), 1.0 * s);
                }

                let ic_sz = (32.0 * s).round() as i32;
                let cached = get_or_load_icon(
                    &cand.entry.raw_os_path,
                    &cand.entry.key_id,
                    cand.entry.is_clsid,
                    ic_sz,
                    cand.entry.modified_secs,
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
                    let ix = (24.0 * s).round() as i32;
                    let iy = ry + (row_h - ic_sz) / 2;
                    let _ = GdipDrawImageRectI(g, ibmp, ix, iy, ic_sz, ic_sz);
                    let _ = GdipDisposeImage(ibmp);
                }

                let text_x = 68.0 * s;
                let badge_w = 138.0 * s;
                fonts.draw_text(
                    g,
                    &cand.entry.display_name,
                    RectF {
                        X: text_x,
                        Y: ry as f32 + 5.0 * s,
                        Width: (w as f32) - text_x - badge_w - 24.0 * s,
                        Height: 22.0 * s,
                    },
                    TextSpec {
                        px_size: 13.5 * s,
                        bold: true,
                        color: argb(250, 0xF8FAFC),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );

                fonts.draw_text(
                    g,
                    &cand.entry.subtitle_path,
                    RectF {
                        X: text_x,
                        Y: ry as f32 + 25.0 * s,
                        Width: (w as f32) - text_x - badge_w - 24.0 * s,
                        Height: 18.0 * s,
                    },
                    TextSpec {
                        px_size: 11.0 * s,
                        bold: false,
                        color: argb(175, 0x94A3B8),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );

                let bx = (w as f32) - badge_w - 20.0 * s;
                let by = ry as f32 + 12.0 * s;
                fill_round_rect(g, bx, by, badge_w, 24.0 * s, 12.0 * s, argb(42, cand.fence_accent));
                fonts.draw_text(
                    g,
                    &cand.fence_title,
                    RectF {
                        X: bx + 8.0 * s,
                        Y: by,
                        Width: badge_w - 16.0 * s,
                        Height: 24.0 * s,
                    },
                    TextSpec {
                        px_size: 11.0 * s,
                        bold: false,
                        color: argb(240, cand.fence_accent),
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
            }
        }

        fonts.draw_text(
            g,
            "↑↓ 导航  ·  Enter 立即打开  ·  Esc 收起  ·  全局快捷键 Alt+F",
            RectF {
                X: 16.0 * s,
                Y: (h as f32) - 26.0 * s,
                Width: (w as f32) - 32.0 * s,
                Height: 22.0 * s,
            },
            TextSpec {
                px_size: 11.0 * s,
                bold: false,
                color: argb(150, 0x64748B),
                h_align: STRING_ALIGN_CENTER,
                v_align: STRING_ALIGN_CENTER,
                nowrap: true,
            },
        );

        let _ = GdipDeleteGraphics(g);
        drew = true;
    }

    if drew {
        let _ = BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
    }
    let _ = SelectObject(mem_dc, old_bm);
    let _ = DeleteObject(mem_bm);
    let _ = DeleteDC(mem_dc);
}

// ======================= 安全防挂死原生中文输入模态小框 =======================

struct PromptModalState {
    hwnd: HWND,
    edit_hwnd: HWND,
    bg_brush: HBRUSH,
    font: HFONT,
    dpi: u32,
    caption: String,
    result: Option<String>,
    done: bool,
    ok_rect: RECT,
    cancel_rect: RECT,
}

impl PromptModalState {
    fn recompute_buttons(&mut self, w: i32, h: i32) {
        let s = (self.dpi.max(96) as f32) / 96.0;
        let btn_w = (84.0 * s).round() as i32;
        let btn_h = (32.0 * s).round() as i32;
        let btn_y = h - btn_h - (18.0 * s).round() as i32;
        self.ok_rect = RECT {
            left: w - (20.0 * s).round() as i32 - btn_w,
            top: btn_y,
            right: w - (20.0 * s).round() as i32,
            bottom: btn_y + btn_h,
        };
        self.cancel_rect = RECT {
            left: self.ok_rect.left - (10.0 * s).round() as i32 - btn_w,
            top: btn_y,
            right: self.ok_rect.left - (10.0 * s).round() as i32,
            bottom: btn_y + btn_h,
        };
    }
}

pub fn prompt_text_modal(owner: HWND, caption: &str, initial_text: &str) -> Option<String> {
    ensure_classes_registered();

    // 防止重入覆盖已有模态窗口
    let busy_hwnd = PROMPT_MODAL.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.hwnd))
            .unwrap_or(0)
    });
    if busy_hwnd != 0 {
        unsafe {
            let _ = SetForegroundWindow(busy_hwnd);
        }
        return None;
    }

    unsafe {
        let hinst = GetModuleHandleW(null());
        let mon = monitor_under_cursor();
        let s = mon.scale();
        let w = (400.0 * s).round() as i32;
        let h = (176.0 * s).round() as i32;
        let x = mon.work_x + (mon.work_w - w) / 2;
        let y = mon.work_y + (mon.work_h - h) / 2;

        // 不将栅栏窗口作为 Win32 owner，避免后台重排销毁栅栏时连带销毁弹窗
        let cls = to_wide(PROMPT_CLASS);
        let wcap = to_wide(caption);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            wcap.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            w,
            h,
            0,
            0,
            hinst,
            null_mut(),
        );
        if hwnd == 0 {
            return None;
        }
        apply_win11_dark_round_window(hwnd, false);

        let dpi = GetDpiForWindow(hwnd).max(96);
        let s_actual = (dpi as f32) / 96.0;
        let edit_cls = to_wide("EDIT");
        let winit = to_wide(initial_text);
        let edit_hwnd = CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            winit.as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL,
            (24.0 * s_actual).round() as i32,
            (62.0 * s_actual).round() as i32,
            (w - (48.0 * s_actual).round() as i32).max(80),
            (28.0 * s_actual).round() as i32,
            hwnd,
            ID_EDIT_PROMPT as HMENU,
            hinst,
            null_mut(),
        );

        let hfont = create_ui_font((15.0 * s_actual).round() as i32);
        if edit_hwnd != 0 && hfont != 0 {
            let _ = SendMessageW(edit_hwnd, WM_SETFONT, hfont as usize, 1);
            let _ = SendMessageW(edit_hwnd, EM_SETSEL, 0, -1);
        }

        attach_edit_subclass(edit_hwnd, prompt_edit_subclass_proc);

        let bg_brush = CreateSolidBrush(0x0033_2017);
        let mut state = PromptModalState {
            hwnd,
            edit_hwnd,
            bg_brush,
            font: hfont,
            dpi,
            caption: caption.to_string(),
            result: None,
            done: false,
            ok_rect: RECT::default(),
            cancel_rect: RECT::default(),
        };
        state.recompute_buttons(w, h);

        PROMPT_MODAL.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                *b = Some(state);
            }
        });

        let owner_was_enabled = owner != 0 && IsWindowEnabled(owner) != 0;
        if owner_was_enabled {
            let _ = EnableWindow(owner, 0);
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if edit_hwnd != 0 {
            let _ = SetFocus(edit_hwnd);
        }

        let mut msg = MSG::default();
        loop {
            let is_done = PROMPT_MODAL.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.done))
                    .unwrap_or(true)
            });
            if is_done {
                break;
            }
            let r = GetMessageW(&mut msg, 0, 0, 0);
            if r <= 0 {
                if r == 0 {
                    PostQuitMessage(msg.wParam as i32);
                }
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }

        if owner_was_enabled {
            let _ = EnableWindow(owner, 1);
        }

        // 先在 RefCell 借用外销毁窗口（让子 EDIT 仍持有有效字体和原窗口过程完成清理），最后再回收 GDI 句柄
        let (wnd_to_destroy, brush_to_free, font_to_free, out_res) = PROMPT_MODAL.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.take() {
                    return (st.hwnd, st.bg_brush, st.font, st.result);
                }
            }
            (0, 0, 0, None)
        });

        if wnd_to_destroy != 0 && IsWindow(wnd_to_destroy) != 0 {
            let _ = DestroyWindow(wnd_to_destroy);
        }
        if brush_to_free != 0 {
            let _ = DeleteObject(brush_to_free);
        }
        if font_to_free != 0 {
            let _ = DeleteObject(font_to_free);
        }

        out_res.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

unsafe extern "system" fn prompt_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    if msg == WM_KEYDOWN && (wp == VK_RETURN || wp == VK_ESCAPE) {
        let parent = PROMPT_MODAL.with(|cell| {
            cell.try_borrow()
                .ok()
                .and_then(|b| b.as_ref().map(|s| s.hwnd))
                .unwrap_or(0)
        });
        if parent != 0 {
            let _ = PostMessageW(parent, WM_KEYDOWN, wp, 0);
        }
        return 0;
    }
    if msg == WM_CHAR && (wp == 0x0D || wp == 0x1B) {
        return 0;
    }
    call_orig_edit_proc(hwnd, msg, wp, lp)
}

unsafe fn finish_prompt_modal(accept: bool) {
    let edit_hwnd = PROMPT_MODAL.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.edit_hwnd))
            .unwrap_or(0)
    });
    let text = if accept && edit_hwnd != 0 {
        let len = GetWindowTextLengthW(edit_hwnd);
        let mut buf = vec![0u16; (len.max(0) as usize) + 2];
        if len > 0 {
            let _ = GetWindowTextW(edit_hwnd, buf.as_mut_ptr(), len + 1);
        }
        Some(from_wide_nul(&buf))
    } else {
        None
    };

    PROMPT_MODAL.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.result = text;
                st.done = true;
            }
        }
    });
    // 投递空线程消息确保 GetMessageW 立即返回退出局部循环
    let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0);
}

unsafe extern "system" fn prompt_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF).max(96) as u32;
            let suggested = *(lp as *const RECT);
            let s = (new_dpi as f32) / 96.0;
            let new_font = create_ui_font((15.0 * s).round() as i32);
            let mut edit_hwnd = 0;
            let mut old_font = 0;

            PROMPT_MODAL.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.dpi = new_dpi;
                        st.recompute_buttons(suggested.width(), suggested.height());
                        edit_hwnd = st.edit_hwnd;
                        if new_font != 0 {
                            old_font = st.font;
                            st.font = new_font;
                        }
                    }
                }
            });

            let _ = SetWindowPos(
                hwnd,
                0,
                suggested.left,
                suggested.top,
                suggested.width(),
                suggested.height(),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if edit_hwnd != 0 {
                if new_font != 0 {
                    let _ = SendMessageW(edit_hwnd, WM_SETFONT, new_font as usize, 1);
                }
                let _ = SetWindowPos(
                    edit_hwnd,
                    0,
                    (24.0 * s).round() as i32,
                    (62.0 * s).round() as i32,
                    (suggested.width() - (48.0 * s).round() as i32).max(80),
                    (28.0 * s).round() as i32,
                    SWP_NOZORDER,
                );
            }
            if old_font != 0 {
                let _ = DeleteObject(old_font);
            }
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wp as HDC;
            SetTextColor(hdc, 0x00FC_FAF8);
            SetBkColor(hdc, 0x0033_2017);
            PROMPT_MODAL.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.bg_brush))
                    .unwrap_or(0)
            })
        }
        WM_KEYDOWN => {
            if wp == VK_RETURN {
                finish_prompt_modal(true);
            } else if wp == VK_ESCAPE {
                finish_prompt_modal(false);
            }
            0
        }
        WM_LBUTTONUP => {
            let x = get_x_lparam(lp);
            let y = get_y_lparam(lp);
            let mut act: Option<bool> = None;
            PROMPT_MODAL.with(|cell| {
                if let Ok(b) = cell.try_borrow() {
                    if let Some(st) = b.as_ref() {
                        if st.ok_rect.contains(x, y) {
                            act = Some(true);
                        } else if st.cancel_rect.contains(x, y) {
                            act = Some(false);
                        }
                    }
                }
            });
            if let Some(accept) = act {
                finish_prompt_modal(accept);
            }
            0
        }
        WM_CLOSE => {
            finish_prompt_modal(false);
            0
        }
        WM_DESTROY | WM_NCDESTROY => {
            PROMPT_MODAL.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.hwnd == hwnd {
                            st.done = true;
                            if msg == WM_NCDESTROY {
                                st.hwnd = 0;
                            }
                        }
                    }
                }
            });
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, 0, 0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = rc.width();
            let h = rc.height();
            let snap = PROMPT_MODAL.with(|cell| {
                cell.try_borrow().ok().and_then(|b| {
                    b.as_ref()
                        .map(|s| (s.dpi, s.caption.clone(), s.ok_rect, s.cancel_rect))
                })
            });

            if hdc != 0 && w > 4 && h > 4 {
                if let Some((dpi, caption, ok_rect, cancel_rect)) = snap {
                    let mem_dc = CreateCompatibleDC(hdc);
                    let mem_bm = if mem_dc != 0 {
                        CreateCompatibleBitmap(hdc, w, h)
                    } else {
                        0
                    };
                    let old = if mem_bm != 0 {
                        SelectObject(mem_dc, mem_bm)
                    } else {
                        0
                    };
                    if old != 0 {
                        let mut g: *mut c_void = null_mut();
                        if GdipCreateFromHDC(mem_dc, &mut g) == 0 && !g.is_null() {
                            let _ = GdipSetSmoothingMode(g, SMOOTHING_MODE_ANTI_ALIAS);
                            let _ = GdipSetTextRenderingHint(g, TEXT_HINT_CLEAR_TYPE_GRID_FIT);
                            let _ = GdipGraphicsClear(g, argb(255, 0x0F172A));

                            let s = (dpi.max(96) as f32) / 96.0;
                            let fonts = GpFontSet::new();
                            fonts.draw_text(
                                g,
                                &caption,
                                RectF {
                                    X: 18.0 * s,
                                    Y: 16.0 * s,
                                    Width: (w as f32) - 36.0 * s,
                                    Height: 26.0 * s,
                                },
                                TextSpec {
                                    px_size: 14.5 * s,
                                    bold: true,
                                    color: argb(250, 0xF8FAFC),
                                    h_align: STRING_ALIGN_NEAR,
                                    v_align: STRING_ALIGN_CENTER,
                                    nowrap: true,
                                },
                            );
                            let ebox = RoundBox::new(
                                18.0 * s,
                                54.0 * s,
                                (w as f32) - 36.0 * s,
                                42.0 * s,
                                8.0 * s,
                            );
                            fill_round_rect(
                                g,
                                ebox.x,
                                ebox.y,
                                ebox.w,
                                ebox.h,
                                ebox.r,
                                argb(255, 0x172033),
                            );
                            stroke_round_rect(g, ebox, argb(190, 0x38BDF8), 1.2 * s);

                            fill_round_rect(
                                g,
                                cancel_rect.left as f32,
                                cancel_rect.top as f32,
                                cancel_rect.width() as f32,
                                cancel_rect.height() as f32,
                                7.0 * s,
                                argb(255, 0x1E293B),
                            );
                            fonts.draw_text(
                                g,
                                "取消",
                                RectF {
                                    X: cancel_rect.left as f32,
                                    Y: cancel_rect.top as f32,
                                    Width: cancel_rect.width() as f32,
                                    Height: cancel_rect.height() as f32,
                                },
                                TextSpec {
                                    px_size: 12.5 * s,
                                    bold: false,
                                    color: argb(235, 0xCBD5E1),
                                    h_align: STRING_ALIGN_CENTER,
                                    v_align: STRING_ALIGN_CENTER,
                                    nowrap: true,
                                },
                            );

                            fill_round_rect(
                                g,
                                ok_rect.left as f32,
                                ok_rect.top as f32,
                                ok_rect.width() as f32,
                                ok_rect.height() as f32,
                                7.0 * s,
                                argb(255, 0x2563EB),
                            );
                            fonts.draw_text(
                                g,
                                "确定",
                                RectF {
                                    X: ok_rect.left as f32,
                                    Y: ok_rect.top as f32,
                                    Width: ok_rect.width() as f32,
                                    Height: ok_rect.height() as f32,
                                },
                                TextSpec {
                                    px_size: 12.5 * s,
                                    bold: true,
                                    color: argb(255, 0xFFFFFF),
                                    h_align: STRING_ALIGN_CENTER,
                                    v_align: STRING_ALIGN_CENTER,
                                    nowrap: true,
                                },
                            );
                            let _ = GdipDeleteGraphics(g);
                            let _ = BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                        }
                        let _ = SelectObject(mem_dc, old);
                    }
                    if mem_bm != 0 {
                        let _ = DeleteObject(mem_bm);
                    }
                    if mem_dc != 0 {
                        let _ = DeleteDC(mem_dc);
                    }
                }
            }
            let _ = EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
