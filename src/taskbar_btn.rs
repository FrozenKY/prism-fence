// src/taskbar_btn.rs — 底部任务栏最左侧「浮出栅栏 / 1分钟自动沉底」悬浮胶囊按钮
use crate::control_wnd::WM_APP_POPUP_TRAY_MENU;
use crate::fence_wnd::{is_taskbar_btn_enabled, peek_remaining_seconds, toggle_peek_fences_topmost};
use crate::renderer::render_and_present_taskbar_pill;
use crate::win_api::*;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Once;

pub const TASKBAR_BTN_CLASS: &str = "PrismFenceTaskbarPeekBtn";
const TIMER_TASKBAR_PILL: usize = 4101;

struct TaskbarBtnState {
    hwnd: HWND,
    control_hwnd: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: u32,
    hovered: bool,
    tracking_leave: bool,
    last_active: bool,
    currently_hidden: bool,
}

thread_local! {
    static TB_BTN: RefCell<Option<TaskbarBtnState>> = const { RefCell::new(None) };
}

static REGISTER_TB_BTN_CLASS: Once = Once::new();

fn ensure_tb_btn_class_registered() {
    REGISTER_TB_BTN_CLASS.call_once(|| unsafe {
        let hinst = GetModuleHandleW(null());
        let cursor = LoadCursorW(0, std::ptr::without_provenance(IDC_HAND));
        let cls = to_wide(TASKBAR_BTN_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(taskbar_btn_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: 0,
            hCursor: cursor,
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: 0,
        };
        let _ = RegisterClassExW(&wc);
    });
}

/// 检查 Windows 11 任务栏是否被用户显式配置为“开始按钮左对齐” (`TaskbarAl == 0`)
unsafe fn is_win11_taskbar_left_aligned() -> bool {
    let sub = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let val = to_wide("TaskbarAl");
    let mut hk: HKEY = 0;
    if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hk) != 0 || hk == 0 {
        return false;
    }
    let mut data: u32 = 1;
    let mut cb: u32 = 4;
    let mut ty: u32 = 0;
    let st = RegQueryValueExW(
        hk,
        val.as_ptr(),
        null_mut(),
        &mut ty,
        &mut data as *mut u32 as *mut u8,
        &mut cb,
    );
    let _ = RegCloseKey(hk);
    st == 0 && ty == REG_DWORD && data == 0
}

/// 精准计算主屏幕横向任务栏 (`Shell_TrayWnd`) 的空闲胶囊按钮几何：
/// - 默认停靠在任务栏最左侧（居中开始按钮布局下左侧空闲区）；
/// - 若检测到左对齐开始按钮占据最左端，自动尝试停靠在右侧系统托盘通知区 (`TrayNotifyWnd`) 左侧空闲槽位；
/// - 若为竖向任务栏或无安全空闲区域，返回 `None` 自动隐藏按钮避让系统控件（用户仍可通过托盘菜单触发）。
fn compute_taskbar_pill_geometry() -> Option<(i32, i32, i32, i32, u32, HWND)> {
    unsafe {
        let tray_cls = to_wide("Shell_TrayWnd");
        let tray_hwnd = FindWindowW(tray_cls.as_ptr(), null());
        if tray_hwnd == 0 || IsWindowVisible(tray_hwnd) == 0 {
            return None;
        }
        let mut trc = RECT::default();
        if GetWindowRect(tray_hwnd, &mut trc) == 0 {
            return None;
        }
        let tw = trc.width();
        let th = trc.height();
        // 仅在标准横向任务栏上嵌入胶囊，竖向任务栏自动避让不遮盖图标
        if tw <= th || tw < 320 || !(24..=220).contains(&th) {
            return None;
        }

        let dpi = GetDpiForWindow(tray_hwnd).max(96);
        let s = (dpi as f32) / 96.0;
        let btn_sz =
            ((26.0 * s).round() as i32).clamp(20, (th - (4.0 * s).round() as i32).max(20));
        let w = btn_sz;
        let h = btn_sz;
        let y = trc.top + (th - h) / 2;
        let margin = (10.0 * s).round() as i32;

        // 检查最左端是否被左对齐的 Start 按钮占据
        let mut left_blocked_by_start = is_win11_taskbar_left_aligned();
        let start_cls = to_wide("Start");
        let start_hwnd = FindWindowExW(tray_hwnd, 0, start_cls.as_ptr(), null());
        if start_hwnd != 0 && IsWindowVisible(start_hwnd) != 0 {
            let mut src = RECT::default();
            if GetWindowRect(start_hwnd, &mut src) != 0 && src.left < trc.left + w + margin * 2 {
                left_blocked_by_start = true;
            }
        }

        if !left_blocked_by_start {
            let x = trc.left + margin;
            return Some((x, y, w, h, dpi, tray_hwnd));
        }

        // 左对齐开始菜单时：尝试停靠在右侧 TrayNotifyWnd 左侧的空闲区，并校验不与任务列表区重叠
        let notify_cls = to_wide("TrayNotifyWnd");
        let notify_hwnd = FindWindowExW(tray_hwnd, 0, notify_cls.as_ptr(), null());
        if notify_hwnd != 0 && IsWindowVisible(notify_hwnd) != 0 {
            let mut nrc = RECT::default();
            if GetWindowRect(notify_hwnd, &mut nrc) != 0 && nrc.left > trc.left + w + margin * 3 {
                let cand_x = nrc.left - w - margin;
                let rebar_cls = to_wide("ReBarWindow32");
                let rebar_hwnd = FindWindowExW(tray_hwnd, 0, rebar_cls.as_ptr(), null());
                let mut overlap_tasks = false;
                if rebar_hwnd != 0 && IsWindowVisible(rebar_hwnd) != 0 {
                    let mut rrc = RECT::default();
                    if GetWindowRect(rebar_hwnd, &mut rrc) != 0 && rrc.right > cand_x - margin {
                        overlap_tasks = true;
                    }
                }
                if !overlap_tasks {
                    return Some((cand_x, y, w, h, dpi, tray_hwnd));
                }
            }
        }

        None
    }
}

/// 检测是否有全屏独占游戏/视频完全盖住了任务栏（若是则临时隐藏按钮避让，退出全屏立即恢复）
unsafe fn is_taskbar_covered_by_fullscreen(tray_hwnd: HWND, self_hwnd: HWND) -> bool {
    let fg = GetForegroundWindow();
    if fg == 0 || fg == self_hwnd || fg == tray_hwnd || fg == find_desktop_host_hwnd() {
        return false;
    }
    if IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
        return false;
    }
    // 若 Shell_TrayWnd 在 Z-Order 中排在 fg 之前（说明任务栏可见，如普通最大化浏览器），绝不隐藏按钮
    if tray_hwnd != 0 {
        let mut cur = GetTopWindow(0);
        let mut steps = 0usize;
        while cur != 0 && steps < 1024 {
            steps += 1;
            if cur == tray_hwnd {
                return false;
            }
            if cur == fg {
                break;
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
        }
    }
    let mut frc = RECT::default();
    if GetWindowRect(fg, &mut frc) == 0 {
        return false;
    }
    let mons = enumerate_monitors();
    let Some(m) = mons.first() else {
        return false;
    };
    frc.left <= m.x && frc.top <= m.y && frc.right >= m.x + m.w && frc.bottom >= m.y + m.h
}

/// 检查 `tray_hwnd` 是否在 Z-Order 上爬到了 `self_hwnd` 前面（点击任务栏时 Windows 会提顶任务栏）
unsafe fn is_tray_above_self(tray_hwnd: HWND, self_hwnd: HWND) -> bool {
    if tray_hwnd == 0 || self_hwnd == 0 {
        return false;
    }
    let mut cur = GetTopWindow(0);
    let mut steps = 0usize;
    while cur != 0 && steps < 512 {
        steps += 1;
        if cur == self_hwnd {
            return false;
        }
        if cur == tray_hwnd {
            return true;
        }
        cur = GetWindow(cur, GW_HWNDNEXT);
    }
    false
}

pub fn create_taskbar_peek_button(control_hwnd: HWND) -> HWND {
    ensure_tb_btn_class_registered();
    let user_enabled = is_taskbar_btn_enabled();
    let init_geo = compute_taskbar_pill_geometry();
    let (x, y, w, h, dpi, init_hidden) = match init_geo {
        Some((gx, gy, gw, gh, gdpi, _)) => (gx, gy, gw, gh, gdpi, !user_enabled),
        None => {
            let mons = enumerate_monitors();
            if let Some(p) = mons.first() {
                let d = p.dpi.max(96);
                let s = d as f32 / 96.0;
                let sz = (26.0 * s).round() as i32;
                (p.x + 10, p.y + p.h - sz - 8, sz, sz, d, true)
            } else {
                (10, 10, 26, 26, 96, true)
            }
        }
    };
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = to_wide(TASKBAR_BTN_CLASS);
        let title = to_wide("PrismFence Peek");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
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
            return 0;
        }
        let is_active = peek_remaining_seconds().is_some();
        TB_BTN.with(|cell| {
            *cell.borrow_mut() = Some(TaskbarBtnState {
                hwnd,
                control_hwnd,
                x,
                y,
                w,
                h,
                dpi,
                hovered: false,
                tracking_leave: false,
                last_active: is_active,
                currently_hidden: init_hidden,
            });
        });
        if !init_hidden {
            repaint_taskbar_peek_button();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
        }
        let _ = SetTimer(hwnd, TIMER_TASKBAR_PILL, 500, 0);
        hwnd
    }
}

pub fn destroy_taskbar_peek_button() {
    let hw = TB_BTN.with(|cell| cell.borrow_mut().take().map(|s| s.hwnd).unwrap_or(0));
    if hw != 0 {
        unsafe {
            let _ = KillTimer(hw, TIMER_TASKBAR_PILL);
            let _ = DestroyWindow(hw);
        }
    }
}

pub fn sync_taskbar_peek_button_after_display_change() {
    let hwnd = TB_BTN.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.hwnd))
            .unwrap_or(0)
    });
    if hwnd == 0 {
        return;
    }
    unsafe {
        let user_enabled = is_taskbar_btn_enabled();
        let is_active = peek_remaining_seconds().is_some();
        let geo_opt = compute_taskbar_pill_geometry();
        let (should_hide, geo_vals) = match geo_opt {
            Some((nx, ny, nw, nh, ndpi, thw)) => {
                let cov = !user_enabled || is_taskbar_covered_by_fullscreen(thw, hwnd);
                (cov, Some((nx, ny, nw, nh, ndpi)))
            }
            None => (true, None),
        };
        let mut sync_pos: Option<(i32, i32, i32, i32)> = None;
        TB_BTN.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    if let Some((nx, ny, nw, nh, ndpi)) = geo_vals {
                        st.x = nx;
                        st.y = ny;
                        st.w = nw;
                        st.h = nh;
                        st.dpi = ndpi;
                        sync_pos = Some((nx, ny, nw, nh));
                    }
                    st.last_active = is_active;
                    st.currently_hidden = should_hide;
                }
            }
        });
        if should_hide {
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            repaint_taskbar_peek_button();
            if let Some((sx, sy, sw, sh)) = sync_pos {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    sx,
                    sy,
                    sw,
                    sh,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                );
            }
        }
    }
}

pub fn repaint_taskbar_peek_button() {
    let snap = TB_BTN.with(|cell| {
        let mut b = cell.try_borrow_mut().ok()?;
        let st = b.as_mut()?;
        let rem = peek_remaining_seconds();
        st.last_active = rem.is_some();
        Some((st.hwnd, st.x, st.y, st.w, st.h, st.dpi, rem, st.hovered))
    });
    if let Some((hwnd, x, y, w, h, dpi, rem, hovered)) = snap {
        let scale = (dpi.max(96) as f32) / 96.0;
        let rc = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        let _ = render_and_present_taskbar_pill(hwnd, rc, scale, rem, hovered);
    }
}

unsafe extern "system" fn taskbar_btn_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_SETCURSOR => {
            let _ = SetCursor(LoadCursorW(0, std::ptr::without_provenance(IDC_HAND)));
            1
        }
        WM_MOUSEMOVE => {
            let mut need_paint = false;
            let mut need_track = false;
            TB_BTN.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if !st.tracking_leave {
                            st.tracking_leave = true;
                            need_track = true;
                        }
                        if !st.hovered {
                            st.hovered = true;
                            need_paint = true;
                        }
                    }
                }
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            if need_paint {
                repaint_taskbar_peek_button();
            }
            0
        }
        WM_MOUSELEAVE => {
            let mut need_paint = false;
            TB_BTN.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.tracking_leave = false;
                        if st.hovered {
                            st.hovered = false;
                            need_paint = true;
                        }
                    }
                }
            });
            if need_paint {
                repaint_taskbar_peek_button();
            }
            0
        }
        WM_LBUTTONUP => {
            let _ = toggle_peek_fences_topmost();
            // 确保按钮自身继续保持在最前层可点击
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
            repaint_taskbar_peek_button();
            0
        }
        WM_RBUTTONUP => {
            let ctrl = TB_BTN.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.control_hwnd))
                    .unwrap_or(0)
            });
            if ctrl != 0 {
                let _ = PostMessageW(ctrl, WM_APP_POPUP_TRAY_MENU, 0, 0);
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_TASKBAR_PILL {
                let user_enabled = is_taskbar_btn_enabled();
                let is_active = peek_remaining_seconds().is_some();
                let geo_opt = compute_taskbar_pill_geometry();
                let (should_hide, tray_hwnd, geo_vals) = match geo_opt {
                    Some((nx, ny, nw, nh, ndpi, thw)) => {
                        let cov = !user_enabled || is_taskbar_covered_by_fullscreen(thw, hwnd);
                        (cov, thw, Some((nx, ny, nw, nh, ndpi)))
                    }
                    None => (true, 0, None),
                };

                let mut need_paint = false;
                let mut visibility_cmd: Option<i32> = None;
                let mut sync_pos: Option<(i32, i32, i32, i32)> = None;

                TB_BTN.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            if let Some((nx, ny, nw, nh, ndpi)) = geo_vals {
                                if st.x != nx
                                    || st.y != ny
                                    || st.w != nw
                                    || st.h != nh
                                    || st.dpi != ndpi
                                {
                                    st.x = nx;
                                    st.y = ny;
                                    st.w = nw;
                                    st.h = nh;
                                    st.dpi = ndpi;
                                    need_paint = true;
                                }
                            }
                            if st.last_active != is_active {
                                st.last_active = is_active;
                                need_paint = true;
                            }
                            if should_hide != st.currently_hidden {
                                st.currently_hidden = should_hide;
                                if should_hide {
                                    visibility_cmd = Some(SW_HIDE);
                                } else {
                                    // 从隐藏态恢复可见时强制重传分层位图并同步窗口位置与置顶层级
                                    visibility_cmd = Some(SW_SHOWNOACTIVATE);
                                    sync_pos = Some((st.x, st.y, st.w, st.h));
                                    need_paint = true;
                                }
                            }
                        }
                    }
                });

                if should_hide {
                    if let Some(cmd) = visibility_cmd {
                        let _ = ShowWindow(hwnd, cmd);
                    }
                } else {
                    if need_paint {
                        repaint_taskbar_peek_button();
                    }
                    if let Some((sx, sy, sw, sh)) = sync_pos {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            sx,
                            sy,
                            sw,
                            sh,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                        );
                    } else if is_tray_above_self(tray_hwnd, hwnd) {
                        let _ = SetWindowPos(
                            hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                        );
                    }
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
