// src/control_wnd.rs — PrismFence 现代化深色控制中心主窗口 & 系统托盘管理
use crate::classifier::capture_current_layout_profile;
use crate::fence_wnd::*;
use crate::model::{AppConfig, IconScaleMode, SnowDensity, SnowThemeMode, ThemePreset};
use crate::renderer::*;
use crate::win_api::*;
use core::ffi::c_void;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::time::Instant;

pub const CONTROL_WND_CLASS: &str = "PrismFenceControlCenterWnd";
pub const CONTROL_WND_TITLE: &str = "PrismFence 控制中心";
pub const WM_APP_POPUP_TRAY_MENU: u32 = WM_APP + 10;
pub const WM_APP_DISPLAY_TOPOLOGY_DIRTY: u32 = WM_APP + 13;
pub const WM_APP_SYNC_TRAY_ICON: u32 = WM_APP + 14;

const TRAY_ICON_ID: u32 = 1;
const HOTKEY_ID_SPOTLIGHT: i32 = 9001;
const HOTKEY_ID_TOGGLE_HIDE: i32 = 9002;
const TIMER_FS_DEBOUNCE: usize = 3001;
const TIMER_PEEK_WATCHDOG: usize = 3002;
const TIMER_DESKTOP_Z_WATCHDOG: usize = 3003;
const TIMER_DESKTOP_Z_SETTLE: usize = 3004;
const TIMER_DISPLAY_TOPOLOGY_DEBOUNCE: usize = 3005;
const TIMER_DISPLAY_TOPOLOGY_SETTLE: usize = 3006;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsTab {
    General,
    TaskbarSnow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitZone {
    ActionAbsorbDesktop,
    ActionRestoreAllToDesktop,
    ActionAutoArrange,
    ActionNewFence,
    ActionNewPortal,
    ActionSpotlight,
    ActionToggleHideAll,
    ActionSnapshotMenu,
    SettingsTabChip(SettingsTab),
    ThemeChip(ThemePreset),
    OpacitySlider,
    ScaleChip(IconScaleMode),
    ToggleSnap,
    ToggleHoverExpand,
    ToggleSingleClick,
    ToggleTrayIcon,
    ToggleTaskbarBtn,
    ToggleAutorun,
    SnowToggleEnabled,
    SnowDensityChip(SnowDensity),
    SnowThemeChip(SnowThemeMode),
    SnowFpsChip(u32),
    SnowToggleFrostRim,
    SnowToggleCursorBreeze,
    SnowToggleAllMonitors,
    FenceLocate(u32),
    FenceRoll(u32),
    FenceLock(u32),
    FenceDelete(u32),
    HideToTray,
}

struct ControlState {
    hwnd: HWND,
    dpi: u32,
    taskbar_created_msg: u32,
    settings_tab: SettingsTab,
    hotzones: Vec<(HitZone, RECT)>,
    slider_track_rect: RECT,
    dragging_opacity: bool,
    hovered_zone: Option<HitZone>,
    list_scroll_y: i32,
    list_max_scroll: i32,
    list_area_rect: RECT,
    status_banner: String,
    autorun_cached: bool,
    tray_icon_added: bool,
    shutting_down: bool,
    keep_containers_event: Option<OwnedHandle>,
    fs_debounce_started: Option<Instant>,
    watchers: Vec<DirectoryWatcherGuard>,
    win_event_hooks: Vec<HWINEVENTHOOK>,
    last_vdesk_sig: (i32, i32, i32, i32, i32),
    vdesk_poll_tick: u32,
}

thread_local! {
    static CTRL_STATE: RefCell<Option<ControlState>> = const { RefCell::new(None) };
    static DESKTOP_Z_SYNC_QUEUED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe extern "system" fn desktop_z_win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // 合并批量最小化/切换瞬间产生的连续 WinEvent 风暴，每批只投递一条同步消息
    let already_queued = DESKTOP_Z_SYNC_QUEUED.with(|q| {
        let prev = q.get();
        if !prev {
            q.set(true);
        }
        prev
    });
    if already_queued {
        return;
    }
    let ctrl_hw = CTRL_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.hwnd))
            .unwrap_or(0)
    });
    if ctrl_hw == 0 || PostMessageW(ctrl_hw, WM_APP_SYNC_DESKTOP_Z, 0, 0) == 0 {
        DESKTOP_Z_SYNC_QUEUED.with(|q| q.set(false));
    }
}

pub fn attach_watchers_to_control(watchers: Vec<DirectoryWatcherGuard>) {
    CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.watchers = watchers;
            }
        }
    });
}

pub fn attach_guard_keep_event_to_control(keep_ev: OwnedHandle) {
    CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.keep_containers_event = Some(keep_ev);
            }
        }
    });
}

pub fn refresh_control_autorun_state() {
    let hwnd = CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.autorun_cached = is_autorun_enabled();
                return st.hwnd;
            }
        }
        0
    });
    if hwnd != 0 {
        unsafe {
            let _ = InvalidateRect(hwnd, null(), 0);
        }
    }
}

pub fn set_control_banner_message(msg: impl Into<String>) {
    let hwnd = CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.status_banner = msg.into();
                return st.hwnd;
            }
        }
        0
    });
    if hwnd != 0 {
        unsafe {
            let _ = InvalidateRect(hwnd, null(), 0);
        }
    }
}

pub fn create_control_and_tray_window(show_initially: bool) -> Result<HWND, String> {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = to_wide(CONTROL_WND_CLASS);
        let cursor = LoadCursorW(0, std::ptr::without_provenance(IDC_ARROW));
        let hicon = LoadIconW(hinst, std::ptr::without_provenance(1));
        let bg_brush = CreateSolidBrush(0x0020_110B);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(control_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: hicon,
            hCursor: cursor,
            hbrBackground: bg_brush,
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: hicon,
        };
        if RegisterClassExW(&wc) == 0 {
            let err = GetLastError();
            // 无论 1410（窗口类已存在，旧类已持有原画刷）还是其他错误，本次新建的 bg_brush 均必须释放防 GDI 泄漏
            if bg_brush != 0 {
                let _ = DeleteObject(bg_brush);
            }
            if err != 1410 {
                return Err(format!("注册控制中心窗口类失败 (err={})", err));
            }
        }

        let mons = enumerate_monitors();
        let primary = &mons[0];
        let s = primary.scale();
        let w = (920.0 * s).round().min((primary.work_w - 40).max(680) as f32) as i32;
        let h = (680.0 * s).round().min((primary.work_h - 40).max(540) as f32) as i32;
        let x = primary.work_x + (primary.work_w - w) / 2;
        let y = primary.work_y + (primary.work_h - h) / 2;

        let title = to_wide(CONTROL_WND_TITLE);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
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
            return Err(format!("创建控制中心窗口失败 (err={})", GetLastError()));
        }

        apply_win11_dark_round_window(hwnd, false);

        let tb_msg = RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr());
        CTRL_STATE.with(|cell| {
            *cell.borrow_mut() = Some(ControlState {
                hwnd,
                dpi: GetDpiForWindow(hwnd).max(96),
                taskbar_created_msg: tb_msg,
                settings_tab: SettingsTab::General,
                hotzones: Vec::with_capacity(64),
                slider_track_rect: RECT::default(),
                dragging_opacity: false,
                hovered_zone: None,
                list_scroll_y: 0,
                list_max_scroll: 0,
                list_area_rect: RECT::default(),
                status_banner:
                    "系统常驻守护中 · 关掉此窗口不影响桌面栅栏，退出程序时图标将自动无损归还桌面"
                        .to_string(),
                autorun_cached: is_autorun_enabled(),
                tray_icon_added: false,
                shutting_down: false,
                keep_containers_event: None,
                fs_debounce_started: None,
                watchers: Vec::new(),
                win_event_hooks: Vec::new(),
                last_vdesk_sig: current_virtual_desktop_metrics_sig(),
                vdesk_poll_tick: 0,
            });
        });

        // 托盘图标延迟到 init_desktop_engine 加载配置后通过 sync_tray_icon_visibility 同步，避免设为隐藏时启动闪烁
        // 挂接零注入 WinEvent 监听（捕获右下角“显示桌面”/Win+D 前景与最小化切换）+ 150ms 轻量 Z 序守卫
        let mut hooks = Vec::new();
        let h_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            0,
            desktop_z_win_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if h_fg != 0 {
            hooks.push(h_fg);
        }
        let h_min = SetWinEventHook(
            EVENT_SYSTEM_SWITCHEND,
            EVENT_SYSTEM_MINIMIZEEND,
            0,
            desktop_z_win_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if h_min != 0 {
            hooks.push(h_min);
        }
        CTRL_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    st.win_event_hooks = hooks;
                }
            }
        });
        // 由常驻控制窗口统一承担 1 分钟置顶悬浮自动沉底看门狗与桌面 Z 序守卫
        let _ = SetTimer(hwnd, TIMER_PEEK_WATCHDOG, 1000, 0);
        let _ = SetTimer(hwnd, TIMER_DESKTOP_Z_WATCHDOG, 150, 0);

        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_ID_SPOTLIGHT,
            MOD_ALT | MOD_NOREPEAT,
            b'F' as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_ID_TOGGLE_HIDE,
            MOD_ALT | MOD_NOREPEAT,
            b'Z' as u32,
        );

        if show_initially {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }

        Ok(hwnd)
    }
}

unsafe fn add_or_restore_tray_icon(hwnd: HWND) {
    let already_added = CTRL_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.tray_icon_added))
            .unwrap_or(false)
    });
    if already_added {
        return;
    }
    let hinst = GetModuleHandleW(null());
    let mut hicon = LoadIconW(hinst, std::ptr::without_provenance(1));
    if hicon == 0 {
        hicon = LoadIconW(0, std::ptr::without_provenance(32512));
    }
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = hicon;

    let tip = to_wide("PrismFence · 棱镜桌面栅栏 (左键控制台 / 右键菜单)");
    for (i, &ch) in tip.iter().take(nid.szTip.len() - 1).enumerate() {
        nid.szTip[i] = ch;
    }
    if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
        CTRL_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    st.tray_icon_added = true;
                }
            }
        });
    }
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                st.tray_icon_added = false;
            }
        }
    });
}

pub unsafe fn sync_tray_icon_visibility(hwnd: HWND) {
    if hwnd == 0 {
        return;
    }
    let show = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.config.show_tray_icon))
            .unwrap_or(true)
    });
    if show {
        add_or_restore_tray_icon(hwnd);
    } else {
        remove_tray_icon(hwnd);
    }
}

pub unsafe fn perform_graceful_shutdown(hwnd: HWND, evacuate_to_desktop: bool) {
    let already = CTRL_STATE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(st) = b.as_mut() {
                if st.shutting_down {
                    return true;
                }
                st.shutting_down = true;
            }
        }
        false
    });
    if already {
        return;
    }

    // 主动退出时取消 Windows 异常自动重启守护，避免主动退出后被系统再次拉起
    let _ = UnregisterApplicationRestart();
    let _ = KillTimer(hwnd, TIMER_PEEK_WATCHDOG);
    let _ = KillTimer(hwnd, TIMER_FS_DEBOUNCE);
    let _ = KillTimer(hwnd, TIMER_DESKTOP_Z_WATCHDOG);
    let _ = KillTimer(hwnd, TIMER_DESKTOP_Z_SETTLE);
    let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_DEBOUNCE);
    let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE);
    let hooks = CTRL_STATE.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut b| b.as_mut().map(|s| std::mem::take(&mut s.win_event_hooks)))
            .unwrap_or_default()
    });
    for hk in hooks {
        if hk != 0 {
            let _ = UnhookWinEvent(hk);
        }
    }

    // 若本次退出保留容器（如热替换升级或正常关机），提前通知外部强杀恢复守卫无需撤离容器
    if !evacuate_to_desktop {
        CTRL_STATE.with(|cell| {
            if let Ok(b) = cell.try_borrow() {
                if let Some(st) = b.as_ref() {
                    if let Some(ref ev) = st.keep_containers_event {
                        let _ = SetEvent(ev.raw());
                    }
                }
            }
        });
    }

    crate::taskbar_btn::destroy_taskbar_peek_button();
    crate::taskbar_snow::shutdown();

    // 1. 先停止并回收所有后台目录监控线程，避免归还桌面文件时触发多余重扫消息
    let dropped_watchers = CTRL_STATE.with(|cell| {
        cell.try_borrow_mut()
            .ok()
            .and_then(|mut b| b.as_mut().map(|s| std::mem::take(&mut s.watchers)))
            .unwrap_or_default()
    });
    drop(dropped_watchers);

    // 2. 保存配置；若为用户主动退出程序，自动将全部栅栏容器图标无损归还回原生桌面
    let clean_settled = crate::fence_wnd::shutdown_and_finalize_containers(evacuate_to_desktop);

    // 若主动退出时主进程已 100% 干净归还完全部容器文件，置位 keep 事件让伴随守卫零开销静默退出（避免重复跑收尾）
    if clean_settled {
        CTRL_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    if let Some(ref ev) = st.keep_containers_event {
                        let _ = SetEvent(ev.raw());
                    }
                    st.keep_containers_event = None;
                }
            }
        });
    }

    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_SPOTLIGHT);
    let _ = UnregisterHotKey(hwnd, HOTKEY_ID_TOGGLE_HIDE);
    remove_tray_icon(hwnd);
    PostQuitMessage(0);
}

unsafe extern "system" fn control_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    let tb_msg = CTRL_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|s| s.taskbar_created_msg))
            .unwrap_or(0)
    });
    if tb_msg != 0 && msg == tb_msg {
        CTRL_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    st.tray_icon_added = false;
                }
            }
        });
        sync_tray_icon_visibility(hwnd);
        // Explorer 重启后自动重新接管隐藏原生桌面散乱图标并重绑宿主，并重建状态栏飘雪层与浮出按钮
        ensure_native_desktop_container_takeover();
        crate::taskbar_btn::sync_taskbar_peek_button_after_display_change();
        crate::taskbar_snow::notify_environment_changed();
        return 0;
    }

    match msg {
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            let mmi = lp as *mut MINMAXINFO;
            if !mmi.is_null() {
                let dpi = GetDpiForWindow(hwnd).max(96);
                let s = (dpi as f32) / 96.0;
                (*mmi).ptMinTrackSize.x = (740.0 * s).round() as i32;
                (*mmi).ptMinTrackSize.y = (560.0 * s).round() as i32;
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF).max(96) as u32;
            let suggested = *(lp as *const RECT);
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.dpi = new_dpi;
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
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let mut save = false;
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.dragging_opacity {
                            st.dragging_opacity = false;
                            save = true;
                        }
                    }
                }
            });
            if save {
                ENGINE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(eng) = b.as_ref() {
                            let _ = eng.config.save_atomic();
                        }
                    }
                });
            }
            0
        }
        WM_SYSCOMMAND => {
            if (wp & 0xFFF0) == SC_MINIMIZE {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wp != 0 {
                // Windows 正常关机或注销：置位保留信号并保存配置，保持栅栏物理容器文件原位不动，下次开机常驻自启直接秒开
                CTRL_STATE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(st) = b.as_ref() {
                            if let Some(ref ev) = st.keep_containers_event {
                                let _ = SetEvent(ev.raw());
                            }
                        }
                    }
                });
                let _ = crate::fence_wnd::shutdown_and_finalize_containers(false);
            }
            0
        }
        WM_APP_POPUP_TRAY_MENU => {
            show_tray_popup_menu(hwnd);
            0
        }
        WM_APP_SYNC_TRAY_ICON => {
            sync_tray_icon_visibility(hwnd);
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_DESTROY => {
            perform_graceful_shutdown(hwnd, false);
            0
        }
        WM_APP_GRACEFUL_QUIT => {
            perform_graceful_shutdown(hwnd, true);
            0
        }
        WM_APP_QUIT_KEEP_CONTAINERS => {
            perform_graceful_shutdown(hwnd, false);
            0
        }
        WM_APP_SHOW_CONTROL => {
            if IsIconic(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetForegroundWindow(hwnd);
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_APP_SHOW_SPOTLIGHT => {
            open_global_spotlight(true);
            0
        }
        WM_APP_CAPTURE_UI => {
            let out_dir = get_app_data_dir().join("ui_verify");
            let _ = std::fs::create_dir_all(&out_dir);
            let prev_tab = CTRL_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| s.settings_tab))
                    .unwrap_or(SettingsTab::General)
            });
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = InvalidateRect(hwnd, null(), 0);
            let _ = UpdateWindow(hwnd);
            let _ = capture_hwnd_to_png(hwnd, &out_dir.join("control_center_live.png"));

            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.settings_tab = SettingsTab::TaskbarSnow;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
            let _ = UpdateWindow(hwnd);
            let _ = capture_hwnd_to_png(hwnd, &out_dir.join("control_center_snow_live.png"));

            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.settings_tab = prev_tab;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
            let _ = UpdateWindow(hwnd);
            let _ = export_primary_fences_snapshot_png(&out_dir.join("primary_fences_live.png"));
            0
        }
        WM_APP_SYNC_DESKTOP_Z => {
            DESKTOP_Z_SYNC_QUEUED.with(|q| q.set(false));
            reconcile_fence_z_order_with_desktop(false);
            // Windows 11 显示桌面动画期间 Progman 抬升可能晚于 FOREGROUND 几十毫秒，60ms 后二次复核确保零遗漏
            let _ = SetTimer(hwnd, TIMER_DESKTOP_Z_SETTLE, 60, 0);
            0
        }
        WM_APP_FS_CHANGED => {
            // 带 1500ms 最大等待上限的 350ms 防抖合并
            let mut flush_now = false;
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        let now = Instant::now();
                        match st.fs_debounce_started {
                            Some(t0) if now.duration_since(t0).as_millis() >= 1500 => {
                                st.fs_debounce_started = None;
                                flush_now = true;
                            }
                            Some(_) => {}
                            None => {
                                st.fs_debounce_started = Some(now);
                            }
                        }
                    }
                }
            });
            if flush_now {
                let _ = KillTimer(hwnd, TIMER_FS_DEBOUNCE);
                rescan_desktop_and_refresh();
            } else {
                let _ = SetTimer(hwnd, TIMER_FS_DEBOUNCE, 350, 0);
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_FS_DEBOUNCE {
                let _ = KillTimer(hwnd, TIMER_FS_DEBOUNCE);
                CTRL_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.fs_debounce_started = None;
                        }
                    }
                });
                rescan_desktop_and_refresh();
            } else if wp == TIMER_PEEK_WATCHDOG {
                let (_, flipped) = tick_peek_topmost_watchdog();
                if flipped {
                    crate::taskbar_btn::repaint_taskbar_peek_button();
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
            } else if wp == TIMER_DESKTOP_Z_SETTLE {
                let _ = KillTimer(hwnd, TIMER_DESKTOP_Z_SETTLE);
                reconcile_fence_z_order_with_desktop(false);
            } else if wp == TIMER_DESKTOP_Z_WATCHDOG {
                reconcile_fence_z_order_with_desktop(false);
                // 每 10 拍（约 1.5s）零开销检查虚拟桌面度量签名，兜底捕获偶发未送达 WM_DISPLAYCHANGE 的屏幕切换
                let need_schedule_topology = CTRL_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.vdesk_poll_tick = st.vdesk_poll_tick.wrapping_add(1);
                            if st.vdesk_poll_tick % 10 == 0 {
                                let sig = current_virtual_desktop_metrics_sig();
                                if sig != st.last_vdesk_sig {
                                    st.last_vdesk_sig = sig;
                                    return true;
                                }
                            }
                        }
                    }
                    false
                });
                if need_schedule_topology {
                    let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE);
                    let _ = SetTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_DEBOUNCE, 350, 0);
                }
            } else if wp == TIMER_DISPLAY_TOPOLOGY_DEBOUNCE {
                let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_DEBOUNCE);
                CTRL_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.last_vdesk_sig = current_virtual_desktop_metrics_sig();
                        }
                    }
                });
                if let Some(msg) = handle_display_topology_changed() {
                    set_control_banner_message(msg);
                }
                ensure_control_window_on_screen(hwnd);
                let _ = InvalidateRect(hwnd, null(), 0);
                // 扩展坞/任务栏工作区有时比 WM_DISPLAYCHANGE 晚几百毫秒才稳定，900ms 后静置二次复查
                let _ = SetTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE, 900, 0);
            } else if wp == TIMER_DISPLAY_TOPOLOGY_SETTLE {
                let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE);
                CTRL_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.last_vdesk_sig = current_virtual_desktop_metrics_sig();
                        }
                    }
                });
                if let Some(msg) = handle_display_topology_changed() {
                    set_control_banner_message(msg);
                }
                ensure_control_window_on_screen(hwnd);
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_DISPLAYCHANGE | WM_APP_DISPLAY_TOPOLOGY_DIRTY => {
            let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE);
            let _ = SetTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_DEBOUNCE, 350, 0);
            crate::taskbar_snow::notify_environment_changed();
            0
        }
        WM_SETTINGCHANGE => {
            if wp == SPI_SETWORKAREA {
                let _ = KillTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_SETTLE);
                let _ = SetTimer(hwnd, TIMER_DISPLAY_TOPOLOGY_DEBOUNCE, 350, 0);
            }
            crate::taskbar_snow::notify_environment_changed();
            0
        }
        WM_HOTKEY => {
            let id = wp as i32;
            if id == HOTKEY_ID_SPOTLIGHT {
                open_global_spotlight(false);
            } else if id == HOTKEY_ID_TOGGLE_HIDE {
                let hidden = toggle_all_fences_visibility();
                set_control_banner_message(if hidden {
                    "已隐藏全部桌面栅栏 (再次按 Alt+Z 立即恢复)"
                } else {
                    "已唤醒显示全部桌面栅栏"
                });
            }
            0
        }
        WM_APP_TRAY => {
            let ev = (lp & 0xFFFF) as u32;
            match ev {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    let _ = PostMessageW(hwnd, WM_APP_SHOW_CONTROL, 0, 0);
                }
                WM_MBUTTONUP => {
                    open_global_spotlight(false);
                }
                WM_RBUTTONUP => {
                    show_tray_popup_menu(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_SETCURSOR => {
            if (lp & 0xFFFF) == HTCLIENT {
                let is_hand = CTRL_STATE.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|b| {
                            b.as_ref()
                                .map(|s| s.hovered_zone.is_some() || s.dragging_opacity)
                        })
                        .unwrap_or(false)
                });
                let cid = if is_hand { IDC_HAND } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(0, std::ptr::without_provenance(cid)));
                return 1;
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            let mx = get_x_lparam(lp);
            let my = get_y_lparam(lp);
            let mut dragging_slider_rect: Option<RECT> = None;
            let mut need_repaint = false;

            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.dragging_opacity {
                            dragging_slider_rect = Some(st.slider_track_rect);
                        } else {
                            let hit = st
                                .hotzones
                                .iter()
                                .find(|(_, rc)| rc.contains(mx, my))
                                .map(|(z, _)| *z);
                            if hit != st.hovered_zone {
                                st.hovered_zone = hit;
                                need_repaint = true;
                            }
                        }
                    }
                }
            });

            if let Some(track) = dragging_slider_rect {
                update_opacity_from_mouse_x(mx, track);
                let _ = InvalidateRect(hwnd, null(), 0);
            } else if need_repaint {
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let mx = get_x_lparam(lp);
            let my = get_y_lparam(lp);
            let mut start_slider_track: Option<RECT> = None;
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.slider_track_rect.contains(mx, my) {
                            st.dragging_opacity = true;
                            start_slider_track = Some(st.slider_track_rect);
                        }
                    }
                }
            });
            if let Some(track) = start_slider_track {
                let _ = SetCapture(hwnd);
                update_opacity_from_mouse_x(mx, track);
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let mx = get_x_lparam(lp);
            let my = get_y_lparam(lp);
            let mut was_dragging_slider = false;
            let mut clicked_zone: Option<HitZone> = None;

            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.dragging_opacity {
                            st.dragging_opacity = false;
                            was_dragging_slider = true;
                        } else {
                            clicked_zone = st
                                .hotzones
                                .iter()
                                .find(|(_, rc)| rc.contains(mx, my))
                                .map(|(z, _)| *z);
                        }
                    }
                }
            });

            if was_dragging_slider {
                let _ = ReleaseCapture();
                ENGINE.with(|cell| {
                    if let Ok(b) = cell.try_borrow() {
                        if let Some(eng) = b.as_ref() {
                            let _ = eng.config.save_atomic();
                        }
                    }
                });
                let _ = InvalidateRect(hwnd, null(), 0);
            } else if let Some(zone) = clicked_zone {
                dispatch_control_click(hwnd, zone);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = get_wheel_delta(wp) as i32;
            let mut pt = POINT {
                x: get_x_lparam(lp),
                y: get_y_lparam(lp),
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let mut scrolled = false;
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        if st.list_area_rect.contains(pt.x, pt.y) && st.list_max_scroll > 0 {
                            let step = (44.0 * (st.dpi as f32 / 96.0)).round() as i32;
                            st.list_scroll_y = (st.list_scroll_y - (delta * step) / 120)
                                .clamp(0, st.list_max_scroll);
                            scrolled = true;
                        }
                    }
                }
            });
            if scrolled {
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            if hdc != 0 {
                paint_control_center(hwnd, hdc);
            }
            let _ = EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn update_opacity_from_mouse_x(mx: i32, track: RECT) {
    let w = track.width().max(1) as f32;
    let ratio = ((mx - track.left) as f32 / w).clamp(0.0, 1.0);
    let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;

    let mut fids = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if eng.config.opacity_pct != pct {
                    eng.config.opacity_pct = pct;
                    fids = eng.config.fences.iter().map(|f| f.id).collect();
                }
            }
        }
    });
    for fid in fids {
        repaint_single_fence(fid);
    }
}

unsafe fn dispatch_control_click(hwnd: HWND, zone: HitZone) {
    match zone {
        HitZone::ActionAbsorbDesktop => match absorb_loose_desktop_icons_command() {
            Ok((moved, skipped)) => {
                if moved > 0 {
                    let tail = if skipped > 0 {
                        format!("（另有 {} 个被占用文件保留在桌面）", skipped)
                    } else {
                        String::new()
                    };
                    set_control_banner_message(format!(
                        "已将 {} 个桌面散落图标真实移入分类栅栏容器{}",
                        moved, tail
                    ));
                } else {
                    set_control_banner_message("当前原生桌面已无可收纳的散落快捷方式或文件");
                }
            }
            Err(e) => set_control_banner_message(e),
        },
        HitZone::ActionRestoreAllToDesktop => match restore_all_containers_to_desktop() {
            Ok((moved, failed)) => {
                if moved > 0 {
                    let tail = if failed > 0 {
                        format!("（另有 {} 个项目正被占用未能移动，仍保留在栅栏中）", failed)
                    } else {
                        String::new()
                    };
                    set_control_banner_message(format!(
                        "已将 {} 个图标从栅栏容器完整退回原生桌面{}",
                        moved, tail
                    ));
                } else if failed > 0 {
                    set_control_banner_message(format!(
                        "退回未完成：当前有 {} 个项目正被占用或受限，仍安全保留在栅栏容器中",
                        failed
                    ));
                } else {
                    set_control_banner_message("当前各栅栏容器已为空，无需退回");
                }
            }
            Err(e) => set_control_banner_message(e),
        },
        HitZone::ActionAutoArrange => match trigger_smart_auto_arrange() {
            Ok(()) => set_control_banner_message("已汇总栅栏与桌面图标并完成多屏智能分类重排"),
            Err(e) => set_control_banner_message(e),
        },
        HitZone::ActionNewFence => match create_new_normal_fence(hwnd) {
            Ok(true) => set_control_banner_message("已创建新的桌面分类栅栏（可直接将桌面图标拖入其中）"),
            Ok(false) => {}
            Err(e) => set_control_banner_message(e),
        },
        HitZone::ActionNewPortal => match create_new_folder_portal(hwnd) {
            Ok(true) => set_control_banner_message("已映射文件夹门户至桌面"),
            Ok(false) => {}
            Err(e) => set_control_banner_message(e),
        },
        HitZone::ActionSpotlight => {
            open_global_spotlight(true);
        }
        HitZone::ActionToggleHideAll => {
            let hidden = toggle_all_fences_visibility();
            set_control_banner_message(if hidden {
                "已隐藏全部栅栏，还您纯净壁纸 (按 Alt+Z 唤醒)"
            } else {
                "已显示全部桌面栅栏"
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ActionSnapshotMenu => {
            show_snapshot_menu(hwnd);
        }
        HitZone::SettingsTabChip(tab) => {
            CTRL_STATE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(st) = b.as_mut() {
                        st.settings_tab = tab;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowToggleEnabled => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.enabled = !eng.config.taskbar_snow.enabled;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(if sc.enabled {
                    "已开启任务栏飘雪特效（Antigravity Frost & Snow Dust）"
                } else {
                    "已关闭任务栏飘雪特效（后台渲染已完全休眠）"
                });
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowDensityChip(density) => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.density = density;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(format!("状态栏飘雪密度已切换为「{}」", density.label()));
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowThemeChip(mode) => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.theme_mode = mode;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(format!("状态栏雪花配色已切换为「{}」", mode.label()));
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowFpsChip(fps) => {
            let norm = if fps <= 35 { 30 } else { 60 };
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.target_fps = norm;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(format!("状态栏飘雪流畅度已切换为 {} FPS", norm));
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowToggleFrostRim => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.frost_rim = !eng.config.taskbar_snow.frost_rim;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(if sc.frost_rim {
                    "已开启任务栏顶部寒霜与微积雪边"
                } else {
                    "已关闭任务栏顶部寒霜边（仅保留飘雪粒子）"
                });
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowToggleCursorBreeze => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.cursor_breeze =
                            !eng.config.taskbar_snow.cursor_breeze;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::SnowToggleAllMonitors => {
            let mut next_cfg = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.taskbar_snow.all_monitors =
                            !eng.config.taskbar_snow.all_monitors;
                        let _ = eng.config.save_atomic();
                        next_cfg = Some(eng.config.taskbar_snow.clone());
                    }
                }
            });
            if let Some(sc) = next_cfg {
                crate::taskbar_snow::apply_config(&sc);
                set_control_banner_message(if sc.all_monitors {
                    "任务栏飘雪已同步覆盖全部主副显示器"
                } else {
                    "任务栏飘雪已切换为仅覆盖主屏任务栏"
                });
            }
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ThemeChip(preset) => {
            let mut fids = Vec::new();
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.theme = preset;
                        let _ = eng.config.save_atomic();
                        fids = eng.config.fences.iter().map(|f| f.id).collect();
                    }
                }
            });
            for fid in fids {
                repaint_single_fence(fid);
            }
            set_control_banner_message(format!("已切换视觉主题为「{}」", preset.label()));
        }
        HitZone::OpacitySlider => {}
        HitZone::ScaleChip(scale) => {
            let mut fids = Vec::new();
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.icon_scale = scale;
                        let _ = eng.config.save_atomic();
                        fids = eng.config.fences.iter().map(|f| f.id).collect();
                    }
                }
            });
            for fid in fids {
                repaint_single_fence(fid);
            }
            set_control_banner_message(format!("图标密度已切换为「{}」档位", scale.label()));
        }
        HitZone::ToggleSnap => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.snap_enabled = !eng.config.snap_enabled;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ToggleHoverExpand => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.hover_expand_rollup = !eng.config.hover_expand_rollup;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ToggleSingleClick => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.single_click_open = !eng.config.single_click_open;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ToggleTrayIcon => {
            let mut next_show = true;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.show_tray_icon = !eng.config.show_tray_icon;
                        next_show = eng.config.show_tray_icon;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            sync_tray_icon_visibility(hwnd);
            set_control_banner_message(if next_show {
                "已显示任务栏右下角托盘图标"
            } else {
                "已隐藏任务栏托盘图标（右键任意栅栏或再次运行 PrismFence 可随时重新显示）"
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ToggleTaskbarBtn => {
            let mut next_show = true;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.show_taskbar_btn = !eng.config.show_taskbar_btn;
                        next_show = eng.config.show_taskbar_btn;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            crate::taskbar_btn::sync_taskbar_peek_button_after_display_change();
            set_control_banner_message(if next_show {
                "已显示任务栏左侧悬浮浮出按钮"
            } else {
                "已隐藏任务栏左侧悬浮浮出按钮"
            });
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::ToggleAutorun => {
            let next = CTRL_STATE.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|b| b.as_ref().map(|s| !s.autorun_cached))
                    .unwrap_or(true)
            });
            if set_autorun_enabled(next) {
                CTRL_STATE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(st) = b.as_mut() {
                            st.autorun_cached = is_autorun_enabled();
                        }
                    }
                });
                set_control_banner_message(if next {
                    "已开启登录 Windows 时后台自动运行 PrismFence"
                } else {
                    "已关闭开机自启"
                });
            }
        }
        HitZone::FenceLocate(fid) => {
            flash_locate_fence(fid);
            set_control_banner_message(format!("已在屏幕上高亮闪烁定位栅栏 #{}", fid));
        }
        HitZone::FenceRoll(fid) => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fid) {
                            f.rolled_up = !f.rolled_up;
                        }
                        if let Some(rt) = eng.runtimes.get_mut(&fid) {
                            rt.hover_expanded = false;
                        }
                        let mons = enumerate_monitors();
                        capture_current_layout_profile(&mut eng.config, &mons, true);
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            repaint_single_fence(fid);
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::FenceLock(fid) => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fid) {
                            f.locked = !f.locked;
                            let _ = eng.config.save_atomic();
                        }
                    }
                }
            });
            repaint_single_fence(fid);
            let _ = InvalidateRect(hwnd, null(), 0);
        }
        HitZone::FenceDelete(fid) => match delete_fence_by_id(fid) {
            Ok(()) => set_control_banner_message("已移除选定栅栏，该栅栏内的图标已完整退回原生桌面"),
            Err(e) => set_control_banner_message(e),
        },
        HitZone::HideToTray => {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

unsafe fn ensure_control_window_on_screen(hwnd: HWND) {
    if hwnd == 0 || IsWindowVisible(hwnd) == 0 {
        return;
    }
    let mons = enumerate_monitors();
    if mons.is_empty() {
        return;
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc) == 0 {
        return;
    }
    let cx = (rc.left + rc.right) / 2;
    let cy = (rc.top + rc.bottom) / 2;
    if mons.iter().any(|m| m.work_contains_point(cx, cy)) {
        return;
    }
    let primary = &mons[0];
    let w = rc.width().min((primary.work_w - 40).max(480));
    let h = rc.height().min((primary.work_h - 40).max(360));
    let nx = primary.work_x + (primary.work_w - w) / 2;
    let ny = primary.work_y + (primary.work_h - h) / 2;
    let _ = SetWindowPos(
        hwnd,
        0,
        nx,
        ny,
        w,
        h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
}

unsafe fn show_snapshot_menu(hwnd: HWND) {
    let snaps = AppConfig::list_snapshots();
    let hmenu = CreatePopupMenu();
    if hmenu == 0 {
        return;
    }
    let w_align = to_wide("对齐当前屏幕布局 (保留全部图标与分类)");
    let _ = AppendMenuW(hmenu, MF_STRING, 998, w_align.as_ptr());
    let w_save = to_wide("+ 保存当前布局快照");
    let _ = AppendMenuW(hmenu, MF_STRING, 999, w_save.as_ptr());
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

    if snaps.is_empty() {
        let w_empty = to_wide("(暂无历史快照备份)");
        let _ = AppendMenuW(hmenu, MF_STRING | MF_GRAYED, 0, w_empty.as_ptr());
    } else {
        for (idx, p) in snaps.iter().take(20).enumerate() {
            let name = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("快照 #{}", idx + 1));
            let label = format!("恢复: {}", name);
            let w = to_wide(&label);
            let _ = AppendMenuW(hmenu, MF_STRING, 1000 + idx, w.as_ptr());
        }
    }

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    ) as usize;
    let _ = DestroyMenu(hmenu);

    if cmd == 998 {
        match align_current_display_layout_command() {
            Ok(msg) => set_control_banner_message(msg),
            Err(e) => set_control_banner_message(e),
        }
    } else if cmd == 999 {
        let mut res = Err("引擎未初始化".to_string());
        ENGINE.with(|cell| {
            if let Ok(b) = cell.try_borrow() {
                if let Some(eng) = b.as_ref() {
                    res = eng.config.create_snapshot("manual");
                }
            }
        });
        match res {
            Ok(p) => {
                let fname = p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                set_control_banner_message(format!("布局快照已保存：{}", fname));
            }
            Err(e) => set_control_banner_message(e),
        }
    } else if (1000..1020).contains(&cmd) {
        if let Some(chosen) = snaps.get(cmd - 1000) {
            match AppConfig::load_from_file(chosen).and_then(apply_restored_config) {
                Ok(()) => {
                    sync_tray_icon_visibility(hwnd);
                    crate::taskbar_btn::sync_taskbar_peek_button_after_display_change();
                    set_control_banner_message(format!("已成功回滚至快照：{}", chosen.display()));
                }
                Err(e) => set_control_banner_message(format!("恢复快照失败（已保留当前布局）：{}", e)),
            }
        }
    }
}

unsafe fn show_tray_popup_menu(hwnd: HWND) {
    let hmenu = CreatePopupMenu();
    if hmenu == 0 {
        return;
    }
    let (all_hidden, snow_enabled, show_tray_icon, show_taskbar_btn) = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| {
                b.as_ref().map(|e| {
                    (
                        e.config.all_fences_hidden,
                        e.config.taskbar_snow.enabled,
                        e.config.show_tray_icon,
                        e.config.show_taskbar_btn,
                    )
                })
            })
            .unwrap_or((false, true, true, true))
    });

    let add = |id: usize, flags: u32, s: &str| {
        let w = to_wide(s);
        let _ = AppendMenuW(hmenu, MF_STRING | flags, id, w.as_ptr());
    };

    let autorun_on = is_autorun_enabled();
    let peek_top = is_peek_topmost_active();
    add(1, 0, "打开 PrismFence 控制中心");
    add(2, 0, "全局闪电搜索 (Alt+F)");
    add(
        13,
        if peek_top { MF_CHECKED } else { 0 },
        "悬浮全部栅栏到最顶层 (80%不透明 · 1分钟沉底)",
    );
    add(
        3,
        if all_hidden { MF_CHECKED } else { 0 },
        "隐藏全部桌面栅栏 (Alt+Z)",
    );
    add(
        15,
        if snow_enabled { MF_CHECKED } else { 0 },
        "状态栏飘雪特效 (Frost & Snow)",
    );
    add(
        16,
        if show_tray_icon { MF_CHECKED } else { 0 },
        "显示任务栏托盘图标 (右下角通知区)",
    );
    add(
        17,
        if show_taskbar_btn { MF_CHECKED } else { 0 },
        "显示任务栏浮出按钮 (任务栏左侧)",
    );
    add(
        8,
        if autorun_on { MF_CHECKED } else { 0 },
        "登录 Windows 时自动常驻",
    );
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    add(10, 0, "一键收纳桌面散落图标");
    add(11, 0, "将全部栅栏图标退回桌面");
    add(4, 0, "新建普通分类栅栏...");
    add(5, 0, "新建文件夹门户...");
    add(14, 0, "对齐当前屏幕布局 (保留全部图标)");
    add(6, 0, "一键智能归类重排");
    add(7, 0, "立即重新扫描刷新");
    let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
    add(9, 0, "退出 PrismFence (图标自动归还桌面)");

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    ) as usize;
    let _ = DestroyMenu(hmenu);

    match cmd {
        1 => {
            let _ = PostMessageW(hwnd, WM_APP_SHOW_CONTROL, 0, 0);
        }
        2 => open_global_spotlight(true),
        13 => {
            let _ = toggle_peek_fences_topmost();
            crate::taskbar_btn::repaint_taskbar_peek_button();
        }
        3 => {
            let _ = toggle_all_fences_visibility();
        }
        15 => {
            dispatch_control_click(hwnd, HitZone::SnowToggleEnabled);
        }
        16 => {
            dispatch_control_click(hwnd, HitZone::ToggleTrayIcon);
        }
        17 => {
            dispatch_control_click(hwnd, HitZone::ToggleTaskbarBtn);
        }
        8 => {
            if set_autorun_enabled(!autorun_on) {
                refresh_control_autorun_state();
            }
        }
        4 => {
            let _ = create_new_normal_fence(0);
        }
        5 => {
            let _ = create_new_folder_portal(0);
        }
        14 => {
            if let Ok(msg) = align_current_display_layout_command() {
                set_control_banner_message(msg);
            }
        }
        6 => {
            let _ = trigger_smart_auto_arrange();
        }
        7 => rescan_desktop_and_refresh(),
        10 => {
            let _ = absorb_loose_desktop_icons_command();
        }
        11 => {
            let _ = restore_all_containers_to_desktop();
        }
        9 => perform_graceful_shutdown(hwnd, true),
        _ => {}
    }
}

// ======================= 控制中心双缓冲高质感现代 UI 渲染 =======================

unsafe fn paint_control_center(hwnd: HWND, hdc: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w = rc.width();
    let h = rc.height();
    if w <= 10 || h <= 10 {
        return;
    }

    struct FenceSummary {
        id: u32,
        title: String,
        accent_rgb: u32,
        is_portal: bool,
        rolled_up: bool,
        locked: bool,
        item_count: usize,
        monitor: String,
    }

    let mut cfg_snap = AppConfig::default();
    let mut total_items = 0usize;
    let mut portal_count = 0usize;
    let mut normal_count = 0usize;
    let mut summaries: Vec<FenceSummary> = Vec::new();

    ENGINE.with(|cell| {
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                cfg_snap = eng.config.clone();
                for f in &eng.config.fences {
                    let cnt = eng
                        .runtimes
                        .get(&f.id)
                        .map(|r| r.items.len())
                        .unwrap_or(0);
                    if f.kind.is_portal() {
                        portal_count += 1;
                    } else {
                        normal_count += 1;
                        total_items += cnt;
                    }
                    summaries.push(FenceSummary {
                        id: f.id,
                        title: f.title.clone(),
                        accent_rgb: f.accent_rgb,
                        is_portal: f.kind.is_portal(),
                        rolled_up: f.rolled_up,
                        locked: f.locked,
                        item_count: cnt,
                        monitor: f.monitor_device.replace("\\\\.\\", ""),
                    });
                }
            }
        }
    });

    let mem_mb = current_working_set_mb();

    // 短借用提取控制中心状态快照，绘制全程不持有 CTRL_STATE 借用
    let ctrl_snap = CTRL_STATE.with(|cell| {
        cell.try_borrow().ok().and_then(|b| {
            b.as_ref().map(|s| {
                (
                    s.dpi,
                    s.settings_tab,
                    s.hovered_zone,
                    s.list_scroll_y,
                    s.status_banner.clone(),
                    s.autorun_cached,
                )
            })
        })
    });
    let Some((dpi, settings_tab, hovered_zone, mut list_scroll_y, status_banner, autorun_cached)) =
        ctrl_snap
    else {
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
        let _ = GdipSetPixelOffsetMode(g, PIXEL_OFFSET_MODE_HALF);
        let _ = GdipSetTextRenderingHint(g, TEXT_HINT_CLEAR_TYPE_GRID_FIT);
        let _ = GdipGraphicsClear(g, argb(255, 0x0B1120));

        let mut new_hotzones: Vec<(HitZone, RECT)> = Vec::with_capacity(64);
        let mut new_slider_rect: RECT = RECT::default();
        let new_list_rect: RECT;
        let new_list_max_scroll: i32;

        {
            let s = (dpi.max(96) as f32) / 96.0;
            let fonts = GpFontSet::new();
            let fw = w as f32;
            let fh = h as f32;
            let pad = 22.0 * s;

            let hero_box = RoundBox::new(pad, 16.0 * s, fw - pad * 2.0, 74.0 * s, 14.0 * s);
            fill_round_rect_gradient(g, hero_box, argb(255, 0x132038), argb(255, 0x0F172A));
            stroke_round_rect(g, hero_box, rgba(56, 189, 248, 55), 1.0 * s);

            let logo_box = RoundBox::new(pad + 16.0 * s, 31.0 * s, 44.0 * s, 44.0 * s, 11.0 * s);
            fill_round_rect_gradient(g, logo_box, argb(255, 0x2563EB), argb(255, 0x06B6D4));
            fill_round_rect(
                g,
                pad + 24.0 * s,
                39.0 * s,
                12.0 * s,
                12.0 * s,
                3.0 * s,
                rgba(255, 255, 255, 235),
            );
            fill_round_rect(
                g,
                pad + 40.0 * s,
                39.0 * s,
                12.0 * s,
                28.0 * s,
                3.0 * s,
                rgba(255, 255, 255, 185),
            );
            fill_round_rect(
                g,
                pad + 24.0 * s,
                55.0 * s,
                12.0 * s,
                12.0 * s,
                3.0 * s,
                argb(245, 0xF97316),
            );

            fonts.draw_text(
                g,
                "PrismFence · 棱镜桌面栅栏",
                RectF {
                    X: pad + 72.0 * s,
                    Y: 26.0 * s,
                    Width: 320.0 * s,
                    Height: 26.0 * s,
                },
                TextSpec {
                    px_size: 17.5 * s,
                    bold: true,
                    color: argb(255, 0xF8FAFC),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
            fonts.draw_text(
                g,
                "纯 Rust 零依赖静态原生引擎  ·  0% 静止 CPU  ·  多屏高 DPI 自适应",
                RectF {
                    X: pad + 72.0 * s,
                    Y: 53.0 * s,
                    Width: 380.0 * s,
                    Height: 20.0 * s,
                },
                TextSpec {
                    px_size: 11.5 * s,
                    bold: false,
                    color: argb(210, 0x94A3B8),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );

            let metrics_cards = [
                ("栅栏已收纳", format!("{} 项", total_items), 0x38BDF8u32),
                (
                    "活跃栅栏 / 门户",
                    format!("{} / {}", summaries.len(), portal_count),
                    0x34D399,
                ),
                ("实时物理内存", format!("{:.1} MB", mem_mb), 0xF97316),
            ];
            let card_mw = 114.0 * s;
            let mut m_right = fw - pad - 16.0 * s;
            for (label, val, col) in metrics_cards.iter().rev() {
                let mx = m_right - card_mw;
                if mx > pad + 390.0 * s {
                    let mbox = RoundBox::new(mx, 26.0 * s, card_mw, 54.0 * s, 10.0 * s);
                    fill_round_rect(g, mx, 26.0 * s, card_mw, 54.0 * s, 10.0 * s, rgba(15, 23, 42, 200));
                    stroke_round_rect(g, mbox, argb(65, *col), 1.0 * s);
                    fonts.draw_text(
                        g,
                        val,
                        RectF {
                            X: mx,
                            Y: 30.0 * s,
                            Width: card_mw,
                            Height: 26.0 * s,
                        },
                        TextSpec {
                            px_size: 15.0 * s,
                            bold: true,
                            color: argb(250, *col),
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    fonts.draw_text(
                        g,
                        label,
                        RectF {
                            X: mx,
                            Y: 55.0 * s,
                            Width: card_mw,
                            Height: 18.0 * s,
                        },
                        TextSpec {
                            px_size: 10.5 * s,
                            bold: false,
                            color: argb(190, 0x94A3B8),
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                }
                m_right -= card_mw + 10.0 * s;
            }

            let act_y = 102.0 * s;
            let act_h = 36.0 * s;
            let actions: &[(HitZone, &str, bool)] = &[
                (HitZone::ActionAbsorbDesktop, "收纳桌面图标", true),
                (HitZone::ActionRestoreAllToDesktop, "全部退回桌面", false),
                (HitZone::ActionNewFence, "+ 新建栅栏", false),
                (HitZone::ActionNewPortal, "+ 文件夹门户", false),
                (HitZone::ActionAutoArrange, "智能重排", false),
                (HitZone::ActionSpotlight, "闪电搜索 (Alt+F)", false),
                (HitZone::ActionSnapshotMenu, "快照备份/恢复", false),
            ];
            let gap_a = 8.0 * s;
            let btn_w =
                (fw - pad * 2.0 - gap_a * ((actions.len() - 1) as f32)) / (actions.len() as f32);
            for (i, &(zone, text, primary)) in actions.iter().enumerate() {
                let bx = pad + (i as f32) * (btn_w + gap_a);
                let rc_i = RECT {
                    left: bx.round() as i32,
                    top: act_y.round() as i32,
                    right: (bx + btn_w).round() as i32,
                    bottom: (act_y + act_h).round() as i32,
                };
                let is_hov = hovered_zone == Some(zone);
                let fill = if primary {
                    if is_hov {
                        argb(255, 0x3B82F6)
                    } else {
                        argb(255, 0x2563EB)
                    }
                } else if is_hov {
                    argb(255, 0x1E293B)
                } else {
                    argb(255, 0x131C2E)
                };
                let abox = RoundBox::new(bx, act_y, btn_w, act_h, 8.5 * s);
                fill_round_rect(g, bx, act_y, btn_w, act_h, 8.5 * s, fill);
                stroke_round_rect(
                    g,
                    abox,
                    if primary {
                        rgba(147, 197, 253, 120)
                    } else {
                        rgba(148, 163, 184, 52)
                    },
                    1.0 * s,
                );
                fonts.draw_text(
                    g,
                    text,
                    RectF {
                        X: bx + 4.0 * s,
                        Y: act_y,
                        Width: btn_w - 8.0 * s,
                        Height: act_h,
                    },
                    TextSpec {
                        px_size: 12.0 * s,
                        bold: primary,
                        color: argb(250, 0xF8FAFC),
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                new_hotzones.push((zone, rc_i));
            }

            let body_top = 152.0 * s;
            let footer_h = 38.0 * s;
            let body_h = (fh - body_top - footer_h - 10.0 * s).max(200.0);
            let left_w = ((fw - pad * 2.0 - 16.0 * s) * 0.46).max(310.0 * s);
            let right_x = pad + left_w + 16.0 * s;
            let right_w = (fw - pad - right_x).max(260.0 * s);

            let lbox = RoundBox::new(pad, body_top, left_w, body_h, 12.0 * s);
            fill_round_rect(g, pad, body_top, left_w, body_h, 12.0 * s, argb(255, 0x111827));
            stroke_round_rect(g, lbox, rgba(148, 163, 184, 38), 1.0 * s);

            let lx = pad + 16.0 * s;
            let lw = left_w - 32.0 * s;
            let mut cy = body_top + 12.0 * s;

            // 左栏顶部分段页签：常规与外观 / 状态栏飘雪
            let tab_bar_h = 32.0 * s;
            fill_round_rect(g, lx, cy, lw, tab_bar_h, 9.0 * s, argb(255, 0x0B1221));
            stroke_round_rect(
                g,
                RoundBox::new(lx, cy, lw, tab_bar_h, 9.0 * s),
                rgba(148, 163, 184, 38),
                1.0 * s,
            );
            let tab_pad = 3.0 * s;
            let tab_w = (lw - tab_pad * 3.0) * 0.5;
            let tab_h = tab_bar_h - tab_pad * 2.0;
            let tabs = [
                (SettingsTab::General, "常规与外观", false),
                (SettingsTab::TaskbarSnow, "状态栏飘雪", true),
            ];
            for (idx, (tab, label, show_dot)) in tabs.iter().enumerate() {
                let tx = lx + tab_pad + (idx as f32) * (tab_w + tab_pad);
                let ty = cy + tab_pad;
                let active = settings_tab == *tab;
                let zone = HitZone::SettingsTabChip(*tab);
                let is_hov = hovered_zone == Some(zone);
                if active {
                    fill_round_rect(g, tx, ty, tab_w, tab_h, 7.0 * s, argb(255, 0x2563EB));
                } else if is_hov {
                    fill_round_rect(g, tx, ty, tab_w, tab_h, 7.0 * s, argb(255, 0x172033));
                }
                fonts.draw_text(
                    g,
                    label,
                    RectF {
                        X: tx,
                        Y: ty,
                        Width: tab_w,
                        Height: tab_h,
                    },
                    TextSpec {
                        px_size: 12.0 * s,
                        bold: active,
                        color: if active {
                            argb(255, 0xFFFFFF)
                        } else {
                            argb(215, 0xCBD5E1)
                        },
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                if *show_dot {
                    let dot_col = if cfg_snap.taskbar_snow.enabled {
                        argb(255, 0x34D399)
                    } else {
                        argb(200, 0x64748B)
                    };
                    fill_circle(g, tx + tab_w - 16.0 * s, ty + tab_h * 0.5, 3.6 * s, dot_col);
                }
                new_hotzones.push((
                    zone,
                    RECT {
                        left: tx.round() as i32,
                        top: ty.round() as i32,
                        right: (tx + tab_w).round() as i32,
                        bottom: (ty + tab_h).round() as i32,
                    },
                ));
            }
            cy += tab_bar_h + 12.0 * s;

            if settings_tab == SettingsTab::General {
            fonts.draw_text(
                g,
                "视觉主题与磨砂质感",
                RectF {
                    X: lx,
                    Y: cy,
                    Width: lw,
                    Height: 20.0 * s,
                },
                TextSpec {
                    px_size: 13.0 * s,
                    bold: true,
                    color: argb(250, 0xF8FAFC),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
            cy += 24.0 * s;

            let t_gap = 6.0 * s;
            let t_w = (lw - t_gap * 4.0) / 5.0;
            let t_h = 26.0 * s;
            for (i, preset) in ThemePreset::ALL.iter().enumerate() {
                let tx = lx + (i as f32) * (t_w + t_gap);
                let active = cfg_snap.theme == *preset;
                let zone = HitZone::ThemeChip(*preset);
                let is_hov = hovered_zone == Some(zone);
                let accent = preset.palette().default_accent_rgb;
                let tbox = RoundBox::new(tx, cy, t_w, t_h, 7.0 * s);
                fill_round_rect(
                    g,
                    tx,
                    cy,
                    t_w,
                    t_h,
                    7.0 * s,
                    if active {
                        argb(55, accent)
                    } else if is_hov {
                        argb(255, 0x1E293B)
                    } else {
                        argb(255, 0x172033)
                    },
                );
                stroke_round_rect(
                    g,
                    tbox,
                    if active {
                        argb(230, accent)
                    } else {
                        rgba(148, 163, 184, 45)
                    },
                    1.1 * s,
                );
                fonts.draw_text(
                    g,
                    preset.label(),
                    RectF {
                        X: tx,
                        Y: cy,
                        Width: t_w,
                        Height: t_h,
                    },
                    TextSpec {
                        px_size: 11.0 * s,
                        bold: active,
                        color: if active {
                            argb(255, 0xFFFFFF)
                        } else {
                            argb(215, 0xCBD5E1)
                        },
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                new_hotzones.push((
                    zone,
                    RECT {
                        left: tx.round() as i32,
                        top: cy.round() as i32,
                        right: (tx + t_w).round() as i32,
                        bottom: (cy + t_h).round() as i32,
                    },
                ));
            }
            cy += t_h + 12.0 * s;

            fonts.draw_text(
                g,
                &format!("玻璃底板不透明度：{}%", cfg_snap.opacity_pct),
                RectF {
                    X: lx,
                    Y: cy,
                    Width: lw,
                    Height: 18.0 * s,
                },
                TextSpec {
                    px_size: 12.0 * s,
                    bold: false,
                    color: argb(230, 0xCBD5E1),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
            cy += 21.0 * s;

            let sl_h = 18.0 * s;
            let track_y = cy + 6.0 * s;
            fill_round_rect(g, lx, track_y, lw, 6.0 * s, 3.0 * s, argb(255, 0x1E293B));
            let ratio = (cfg_snap.opacity_pct.min(100) as f32 / 100.0).clamp(0.0, 1.0);
            if ratio > 0.0 {
                let fill_w = (lw * ratio).max(6.0 * s);
                fill_round_rect(g, lx, track_y, fill_w, 6.0 * s, 3.0 * s, argb(255, 0x38BDF8));
            }
            fill_circle(
                g,
                lx + lw * ratio,
                track_y + 3.0 * s,
                7.2 * s,
                argb(255, 0xF8FAFC),
            );
            fill_circle(
                g,
                lx + lw * ratio,
                track_y + 3.0 * s,
                3.8 * s,
                argb(255, 0x2563EB),
            );
            let slider_rc = RECT {
                left: lx.round() as i32,
                top: cy.round() as i32,
                right: (lx + lw).round() as i32,
                bottom: (cy + sl_h).round() as i32,
            };
            new_slider_rect = slider_rc;
            new_hotzones.push((HitZone::OpacitySlider, slider_rc));
            cy += sl_h + 11.0 * s;

            fonts.draw_text(
                g,
                "栅栏图标网格密度：",
                RectF {
                    X: lx,
                    Y: cy,
                    Width: 130.0 * s,
                    Height: 25.0 * s,
                },
                TextSpec {
                    px_size: 12.0 * s,
                    bold: false,
                    color: argb(230, 0xCBD5E1),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
            let sc_left = lx + 132.0 * s;
            let sc_w = (lw - 132.0 * s - 12.0 * s) / 3.0;
            for (i, mode) in IconScaleMode::ALL.iter().enumerate() {
                let sx = sc_left + (i as f32) * (sc_w + 6.0 * s);
                let active = cfg_snap.icon_scale == *mode;
                let zone = HitZone::ScaleChip(*mode);
                fill_round_rect(
                    g,
                    sx,
                    cy,
                    sc_w,
                    25.0 * s,
                    6.5 * s,
                    if active {
                        argb(255, 0x2563EB)
                    } else {
                        argb(255, 0x172033)
                    },
                );
                fonts.draw_text(
                    g,
                    mode.label(),
                    RectF {
                        X: sx,
                        Y: cy,
                        Width: sc_w,
                        Height: 25.0 * s,
                    },
                    TextSpec {
                        px_size: 11.5 * s,
                        bold: active,
                        color: argb(250, 0xF8FAFC),
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                new_hotzones.push((
                    zone,
                    RECT {
                        left: sx.round() as i32,
                        top: cy.round() as i32,
                        right: (sx + sc_w).round() as i32,
                        bottom: (cy + 25.0 * s).round() as i32,
                    },
                ));
            }
            cy += 34.0 * s;

            draw_line_aa(g, lx, cy, lx + lw, cy, rgba(148, 163, 184, 30), 1.0 * s);
            cy += 10.0 * s;

            let switches = [
                (
                    HitZone::ToggleSnap,
                    "边缘与栅栏间 12px 磁吸对齐",
                    cfg_snap.snap_enabled,
                ),
                (
                    HitZone::ToggleHoverExpand,
                    "卷起胶囊态下鼠标悬停自动展开",
                    cfg_snap.hover_expand_rollup,
                ),
                (
                    HitZone::ToggleSingleClick,
                    "单击图标直接启动 (默认双击启动)",
                    cfg_snap.single_click_open,
                ),
                (
                    HitZone::ActionToggleHideAll,
                    "临时隐藏全部栅栏卡片 (Alt+Z)",
                    cfg_snap.all_fences_hidden,
                ),
                (
                    HitZone::ToggleTrayIcon,
                    "显示任务栏托盘图标 (右下角通知区)",
                    cfg_snap.show_tray_icon,
                ),
                (
                    HitZone::ToggleTaskbarBtn,
                    "显示任务栏浮出按钮 (任务栏左侧)",
                    cfg_snap.show_taskbar_btn,
                ),
                (
                    HitZone::ToggleAutorun,
                    "登录 Windows 时后台自动启动",
                    autorun_cached,
                ),
            ];
            let sw_row_h = ((body_top + body_h - cy - 10.0 * s) / (switches.len() as f32))
                .clamp(22.0 * s, 32.0 * s);
            for &(zone, label, on) in &switches {
                fonts.draw_text(
                    g,
                    label,
                    RectF {
                        X: lx,
                        Y: cy,
                        Width: lw - 52.0 * s,
                        Height: sw_row_h,
                    },
                    TextSpec {
                        px_size: 11.8 * s,
                        bold: false,
                        color: argb(235, 0xE2E8F0),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                let pill_w = 38.0 * s;
                let pill_h = 20.0 * s;
                let px = lx + lw - pill_w;
                let py = cy + (sw_row_h - pill_h) * 0.5;
                fill_round_rect(
                    g,
                    px,
                    py,
                    pill_w,
                    pill_h,
                    pill_h * 0.5,
                    if on {
                        argb(255, 0x2563EB)
                    } else {
                        argb(255, 0x334155)
                    },
                );
                let knob_x = if on {
                    px + pill_w - pill_h * 0.5
                } else {
                    px + pill_h * 0.5
                };
                fill_circle(g, knob_x, py + pill_h * 0.5, 7.4 * s, argb(255, 0xFFFFFF));
                new_hotzones.push((
                    zone,
                    RECT {
                        left: lx.round() as i32,
                        top: cy.round() as i32,
                        right: (lx + lw).round() as i32,
                        bottom: (cy + sw_row_h).round() as i32,
                    },
                ));
                cy += sw_row_h;
            }
            } else {
                // =================== 状态栏飘雪系统设置页 ===================
                let sc = &cfg_snap.taskbar_snow;
                let hero_h = 54.0 * s;
                let sbox = RoundBox::new(lx, cy, lw, hero_h, 10.0 * s);
                fill_round_rect(
                    g,
                    lx,
                    cy,
                    lw,
                    hero_h,
                    10.0 * s,
                    if sc.enabled {
                        rgba(37, 99, 235, 36)
                    } else {
                        argb(255, 0x172033)
                    },
                );
                stroke_round_rect(
                    g,
                    sbox,
                    if sc.enabled {
                        rgba(56, 189, 248, 125)
                    } else {
                        rgba(148, 163, 184, 42)
                    },
                    1.1 * s,
                );
                fonts.draw_text(
                    g,
                    "任务栏飘雪特效 (Antigravity 风格)",
                    RectF {
                        X: lx + 12.0 * s,
                        Y: cy + 7.0 * s,
                        Width: lw - 70.0 * s,
                        Height: 20.0 * s,
                    },
                    TextSpec {
                        px_size: 13.0 * s,
                        bold: true,
                        color: argb(252, 0xF8FAFC),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                fonts.draw_text(
                    g,
                    "寒霜顶缘与三景深雪尘 · 点击完全穿透零焦点抢占",
                    RectF {
                        X: lx + 12.0 * s,
                        Y: cy + 28.0 * s,
                        Width: lw - 70.0 * s,
                        Height: 18.0 * s,
                    },
                    TextSpec {
                        px_size: 10.8 * s,
                        bold: false,
                        color: argb(205, 0x94A3B8),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                let mpill_w = 42.0 * s;
                let mpill_h = 22.0 * s;
                let mpx = lx + lw - mpill_w - 12.0 * s;
                let mpy = cy + (hero_h - mpill_h) * 0.5;
                fill_round_rect(
                    g,
                    mpx,
                    mpy,
                    mpill_w,
                    mpill_h,
                    mpill_h * 0.5,
                    if sc.enabled {
                        argb(255, 0x38BDF8)
                    } else {
                        argb(255, 0x334155)
                    },
                );
                let mknob_x = if sc.enabled {
                    mpx + mpill_w - mpill_h * 0.5
                } else {
                    mpx + mpill_h * 0.5
                };
                fill_circle(g, mknob_x, mpy + mpill_h * 0.5, 8.2 * s, argb(255, 0xFFFFFF));
                new_hotzones.push((
                    HitZone::SnowToggleEnabled,
                    RECT {
                        left: lx.round() as i32,
                        top: cy.round() as i32,
                        right: (lx + lw).round() as i32,
                        bottom: (cy + hero_h).round() as i32,
                    },
                ));
                cy += hero_h + 12.0 * s;

                // 雪量密度（4 档）
                fonts.draw_text(
                    g,
                    &format!("雪量密度：{}", sc.density.label()),
                    RectF {
                        X: lx,
                        Y: cy,
                        Width: lw,
                        Height: 19.0 * s,
                    },
                    TextSpec {
                        px_size: 12.0 * s,
                        bold: false,
                        color: argb(232, 0xCBD5E1),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                cy += 22.0 * s;
                let d_gap = 6.0 * s;
                let d_w = (lw - d_gap * 3.0) / 4.0;
                let chip_h = 27.0 * s;
                for (i, d_mode) in SnowDensity::ALL.iter().enumerate() {
                    let dx = lx + (i as f32) * (d_w + d_gap);
                    let active = sc.density == *d_mode;
                    let zone = HitZone::SnowDensityChip(*d_mode);
                    let is_hov = hovered_zone == Some(zone);
                    let dbox = RoundBox::new(dx, cy, d_w, chip_h, 6.5 * s);
                    fill_round_rect(
                        g,
                        dx,
                        cy,
                        d_w,
                        chip_h,
                        6.5 * s,
                        if active {
                            argb(255, 0x2563EB)
                        } else if is_hov {
                            argb(255, 0x1E293B)
                        } else {
                            argb(255, 0x172033)
                        },
                    );
                    stroke_round_rect(
                        g,
                        dbox,
                        if active {
                            rgba(147, 197, 253, 180)
                        } else {
                            rgba(148, 163, 184, 40)
                        },
                        1.0 * s,
                    );
                    fonts.draw_text(
                        g,
                        d_mode.short_label(),
                        RectF {
                            X: dx,
                            Y: cy,
                            Width: d_w,
                            Height: chip_h,
                        },
                        TextSpec {
                            px_size: 11.5 * s,
                            bold: active,
                            color: if active {
                                argb(255, 0xFFFFFF)
                            } else {
                                argb(220, 0xCBD5E1)
                            },
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    new_hotzones.push((
                        zone,
                        RECT {
                            left: dx.round() as i32,
                            top: cy.round() as i32,
                            right: (dx + d_w).round() as i32,
                            bottom: (cy + chip_h).round() as i32,
                        },
                    ));
                }
                cy += chip_h + 11.0 * s;

                // 雪花配色（3 档）
                fonts.draw_text(
                    g,
                    "雪花配色（适配浅色云白 / 深色任务栏）：",
                    RectF {
                        X: lx,
                        Y: cy,
                        Width: lw,
                        Height: 19.0 * s,
                    },
                    TextSpec {
                        px_size: 12.0 * s,
                        bold: false,
                        color: argb(232, 0xCBD5E1),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                cy += 22.0 * s;
                let th_gap = 6.0 * s;
                let th_w = (lw - th_gap * 2.0) / 3.0;
                for (i, t_mode) in SnowThemeMode::ALL.iter().enumerate() {
                    let tx = lx + (i as f32) * (th_w + th_gap);
                    let active = sc.theme_mode == *t_mode;
                    let zone = HitZone::SnowThemeChip(*t_mode);
                    let is_hov = hovered_zone == Some(zone);
                    let tbox = RoundBox::new(tx, cy, th_w, chip_h, 6.5 * s);
                    fill_round_rect(
                        g,
                        tx,
                        cy,
                        th_w,
                        chip_h,
                        6.5 * s,
                        if active {
                            argb(255, 0x2563EB)
                        } else if is_hov {
                            argb(255, 0x1E293B)
                        } else {
                            argb(255, 0x172033)
                        },
                    );
                    stroke_round_rect(
                        g,
                        tbox,
                        if active {
                            rgba(147, 197, 253, 180)
                        } else {
                            rgba(148, 163, 184, 40)
                        },
                        1.0 * s,
                    );
                    fonts.draw_text(
                        g,
                        t_mode.label(),
                        RectF {
                            X: tx,
                            Y: cy,
                            Width: th_w,
                            Height: chip_h,
                        },
                        TextSpec {
                            px_size: 11.5 * s,
                            bold: active,
                            color: if active {
                                argb(255, 0xFFFFFF)
                            } else {
                                argb(220, 0xCBD5E1)
                            },
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    new_hotzones.push((
                        zone,
                        RECT {
                            left: tx.round() as i32,
                            top: cy.round() as i32,
                            right: (tx + th_w).round() as i32,
                            bottom: (cy + chip_h).round() as i32,
                        },
                    ));
                }
                cy += chip_h + 11.0 * s;

                // 动画流畅度（2 档）
                fonts.draw_text(
                    g,
                    "动画流畅度：",
                    RectF {
                        X: lx,
                        Y: cy,
                        Width: 96.0 * s,
                        Height: 26.0 * s,
                    },
                    TextSpec {
                        px_size: 12.0 * s,
                        bold: false,
                        color: argb(232, 0xCBD5E1),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                let fps_left = lx + 98.0 * s;
                let fps_w = (lw - 98.0 * s - 6.0 * s) * 0.5;
                let fps_opts = [(60u32, "丝滑 60 FPS"), (30u32, "省电 30 FPS")];
                for (i, (fps_val, fps_lbl)) in fps_opts.iter().enumerate() {
                    let fx = fps_left + (i as f32) * (fps_w + 6.0 * s);
                    let active = (sc.target_fps >= 60 && *fps_val == 60)
                        || (sc.target_fps < 60 && *fps_val == 30);
                    let zone = HitZone::SnowFpsChip(*fps_val);
                    let is_hov = hovered_zone == Some(zone);
                    fill_round_rect(
                        g,
                        fx,
                        cy,
                        fps_w,
                        26.0 * s,
                        6.5 * s,
                        if active {
                            argb(255, 0x2563EB)
                        } else if is_hov {
                            argb(255, 0x1E293B)
                        } else {
                            argb(255, 0x172033)
                        },
                    );
                    fonts.draw_text(
                        g,
                        fps_lbl,
                        RectF {
                            X: fx,
                            Y: cy,
                            Width: fps_w,
                            Height: 26.0 * s,
                        },
                        TextSpec {
                            px_size: 11.5 * s,
                            bold: active,
                            color: argb(250, 0xF8FAFC),
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    new_hotzones.push((
                        zone,
                        RECT {
                            left: fx.round() as i32,
                            top: cy.round() as i32,
                            right: (fx + fps_w).round() as i32,
                            bottom: (cy + 26.0 * s).round() as i32,
                        },
                    ));
                }
                cy += 34.0 * s;

                draw_line_aa(g, lx, cy, lx + lw, cy, rgba(148, 163, 184, 30), 1.0 * s);
                cy += 8.0 * s;

                let snow_switches = [
                    (
                        HitZone::SnowToggleFrostRim,
                        "顶部寒霜与微积雪边（顶缘流光冰雾）",
                        sc.frost_rim,
                    ),
                    (
                        HitZone::SnowToggleCursorBreeze,
                        "鼠标划过任务栏微风散雪互动",
                        sc.cursor_breeze,
                    ),
                    (
                        HitZone::SnowToggleAllMonitors,
                        "同步覆盖全部副屏任务栏",
                        sc.all_monitors,
                    ),
                ];
                let foot_card_h = 30.0 * s;
                let sw_row_h = ((body_top + body_h - cy - foot_card_h - 14.0 * s) / 3.0)
                    .clamp(24.0 * s, 35.0 * s);
                for &(zone, label, on) in &snow_switches {
                    fonts.draw_text(
                        g,
                        label,
                        RectF {
                            X: lx,
                            Y: cy,
                            Width: lw - 52.0 * s,
                            Height: sw_row_h,
                        },
                        TextSpec {
                            px_size: 12.0 * s,
                            bold: false,
                            color: argb(235, 0xE2E8F0),
                            h_align: STRING_ALIGN_NEAR,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    let pill_w = 40.0 * s;
                    let pill_h = 21.0 * s;
                    let px = lx + lw - pill_w;
                    let py = cy + (sw_row_h - pill_h) * 0.5;
                    fill_round_rect(
                        g,
                        px,
                        py,
                        pill_w,
                        pill_h,
                        pill_h * 0.5,
                        if on {
                            argb(255, 0x2563EB)
                        } else {
                            argb(255, 0x334155)
                        },
                    );
                    let knob_x = if on {
                        px + pill_w - pill_h * 0.5
                    } else {
                        px + pill_h * 0.5
                    };
                    fill_circle(g, knob_x, py + pill_h * 0.5, 7.8 * s, argb(255, 0xFFFFFF));
                    new_hotzones.push((
                        zone,
                        RECT {
                            left: lx.round() as i32,
                            top: cy.round() as i32,
                            right: (lx + lw).round() as i32,
                            bottom: (cy + sw_row_h).round() as i32,
                        },
                    ));
                    cy += sw_row_h;
                }

                // 底部实时运行状态条
                let info_y = (body_top + body_h - foot_card_h - 10.0 * s).max(cy + 4.0 * s);
                fill_round_rect(
                    g,
                    lx,
                    info_y,
                    lw,
                    foot_card_h,
                    7.5 * s,
                    argb(255, 0x0B1221),
                );
                let live_cnt = crate::taskbar_snow::active_overlay_count();
                let info_text = if sc.enabled {
                    format!(
                        "运行中 · 正覆盖 {} 块屏幕任务栏（全屏应用自动避让）",
                        live_cnt.max(1)
                    )
                } else {
                    "已关闭 · 渲染线程零资源休眠（0% CPU）".to_string()
                };
                fonts.draw_text(
                    g,
                    &info_text,
                    RectF {
                        X: lx + 10.0 * s,
                        Y: info_y,
                        Width: lw - 20.0 * s,
                        Height: foot_card_h,
                    },
                    TextSpec {
                        px_size: 10.8 * s,
                        bold: false,
                        color: if sc.enabled {
                            argb(235, 0x7DD3FC)
                        } else {
                            argb(190, 0x94A3B8)
                        },
                        h_align: STRING_ALIGN_CENTER,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
            }

            let rbox = RoundBox::new(right_x, body_top, right_w, body_h, 12.0 * s);
            fill_round_rect(
                g,
                right_x,
                body_top,
                right_w,
                body_h,
                12.0 * s,
                argb(255, 0x111827),
            );
            stroke_round_rect(g, rbox, rgba(148, 163, 184, 38), 1.0 * s);

            fonts.draw_text(
                g,
                &format!("桌面栅栏与门户列表 ({})  ·  滚轮上下浏览", summaries.len()),
                RectF {
                    X: right_x + 16.0 * s,
                    Y: body_top + 12.0 * s,
                    Width: right_w - 32.0 * s,
                    Height: 24.0 * s,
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

            let list_x = right_x + 12.0 * s;
            let list_y = body_top + 42.0 * s;
            let list_w = right_w - 24.0 * s;
            let list_h = (body_h - 52.0 * s).max(80.0);
            new_list_rect = RECT {
                left: list_x.round() as i32,
                top: list_y.round() as i32,
                right: (list_x + list_w).round() as i32,
                bottom: (list_y + list_h).round() as i32,
            };

            let row_h = (44.0 * s).round();
            let total_list_h = (summaries.len() as f32) * row_h;
            new_list_max_scroll = (total_list_h - list_h).max(0.0).round() as i32;
            list_scroll_y = list_scroll_y.clamp(0, new_list_max_scroll);

            let _ = GdipSetClipRect(g, list_x, list_y, list_w, list_h, 0);

            for (idx, sum) in summaries.iter().enumerate() {
                let ry = list_y + (idx as f32) * row_h - (list_scroll_y as f32);
                if ry + row_h < list_y || ry > list_y + list_h {
                    continue;
                }
                fill_round_rect(
                    g,
                    list_x,
                    ry + 2.0 * s,
                    list_w - 8.0 * s,
                    row_h - 5.0 * s,
                    8.0 * s,
                    argb(255, 0x172033),
                );
                fill_circle(
                    g,
                    list_x + 13.0 * s,
                    ry + row_h * 0.5 - 1.5 * s,
                    4.8 * s,
                    argb(250, sum.accent_rgb),
                );

                let tag = if sum.is_portal { " [门户]" } else { "" };
                let title_line = format!("{}{}", sum.title, tag);
                let sub_line = format!("{} · {} 项", sum.monitor, sum.item_count);

                let btns_total_w = 186.0 * s;
                fonts.draw_text(
                    g,
                    &title_line,
                    RectF {
                        X: list_x + 25.0 * s,
                        Y: ry + 4.0 * s,
                        Width: (list_w - btns_total_w - 34.0 * s).max(60.0),
                        Height: 20.0 * s,
                    },
                    TextSpec {
                        px_size: 12.2 * s,
                        bold: true,
                        color: argb(248, 0xF8FAFC),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );
                fonts.draw_text(
                    g,
                    &sub_line,
                    RectF {
                        X: list_x + 25.0 * s,
                        Y: ry + 22.0 * s,
                        Width: (list_w - btns_total_w - 34.0 * s).max(60.0),
                        Height: 16.0 * s,
                    },
                    TextSpec {
                        px_size: 10.2 * s,
                        bold: false,
                        color: argb(180, 0x94A3B8),
                        h_align: STRING_ALIGN_NEAR,
                        v_align: STRING_ALIGN_CENTER,
                        nowrap: true,
                    },
                );

                let allow_del = sum.is_portal || normal_count > 1;
                let mini_btns = [
                    (HitZone::FenceLocate(sum.id), "定位", false, false),
                    (
                        HitZone::FenceRoll(sum.id),
                        if sum.rolled_up { "展开" } else { "卷起" },
                        sum.rolled_up,
                        false,
                    ),
                    (
                        HitZone::FenceLock(sum.id),
                        if sum.locked { "已锁" } else { "锁定" },
                        sum.locked,
                        false,
                    ),
                    (HitZone::FenceDelete(sum.id), "删除", false, true),
                ];
                let mw = 40.0 * s;
                let mh = 24.0 * s;
                let my_btn = ry + (row_h - 3.0 * s - mh) * 0.5;
                let mut mx_cur = list_x + list_w - 14.0 * s - (mw * 4.0 + 15.0 * s);
                for (mzone, mtxt, active, danger) in mini_btns {
                    if danger && !allow_del {
                        mx_cur += mw + 5.0 * s;
                        continue;
                    }
                    let is_hov = hovered_zone == Some(mzone);
                    let mfill = if danger {
                        if is_hov {
                            argb(220, 0xDC2626)
                        } else {
                            rgba(220, 38, 38, 42)
                        }
                    } else if active {
                        argb(190, 0x2563EB)
                    } else if is_hov {
                        argb(255, 0x334155)
                    } else {
                        argb(255, 0x1E293B)
                    };
                    fill_round_rect(g, mx_cur, my_btn, mw, mh, 5.5 * s, mfill);
                    fonts.draw_text(
                        g,
                        mtxt,
                        RectF {
                            X: mx_cur,
                            Y: my_btn,
                            Width: mw,
                            Height: mh,
                        },
                        TextSpec {
                            px_size: 10.5 * s,
                            bold: active,
                            color: if danger && !is_hov {
                                argb(240, 0xFCA5A5)
                            } else {
                                argb(245, 0xF1F5F9)
                            },
                            h_align: STRING_ALIGN_CENTER,
                            v_align: STRING_ALIGN_CENTER,
                            nowrap: true,
                        },
                    );
                    if my_btn >= list_y - 4.0 && my_btn + mh <= list_y + list_h + 4.0 {
                        new_hotzones.push((
                            mzone,
                            RECT {
                                left: mx_cur.round() as i32,
                                top: my_btn.round() as i32,
                                right: (mx_cur + mw).round() as i32,
                                bottom: (my_btn + mh).round() as i32,
                            },
                        ));
                    }
                    mx_cur += mw + 5.0 * s;
                }
            }

            let _ = GdipResetClip(g);

            if new_list_max_scroll > 0 {
                let ratio = (list_h / total_list_h).clamp(0.15, 0.9);
                let th = (list_h * ratio).max(24.0 * s);
                let prog = (list_scroll_y as f32) / (new_list_max_scroll as f32);
                let ty = list_y + (list_h - th) * prog;
                fill_round_rect(
                    g,
                    list_x + list_w - 4.0 * s,
                    ty,
                    3.2 * s,
                    th,
                    1.6 * s,
                    argb(180, 0x38BDF8),
                );
            }

            let foot_y = fh - footer_h;
            fonts.draw_text(
                g,
                &status_banner,
                RectF {
                    X: pad,
                    Y: foot_y,
                    Width: fw - pad * 2.0 - 110.0 * s,
                    Height: footer_h - 6.0 * s,
                },
                TextSpec {
                    px_size: 11.5 * s,
                    bold: false,
                    color: argb(215, 0x94A3B8),
                    h_align: STRING_ALIGN_NEAR,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );

            let qw = 122.0 * s;
            let qh = 26.0 * s;
            let qx = fw - pad - qw;
            let qy = foot_y + (footer_h - 6.0 * s - qh) * 0.5;
            let q_hov = hovered_zone == Some(HitZone::HideToTray);
            let qbox = RoundBox::new(qx, qy, qw, qh, 6.5 * s);
            fill_round_rect(
                g,
                qx,
                qy,
                qw,
                qh,
                6.5 * s,
                if q_hov {
                    argb(235, 0x2563EB)
                } else {
                    rgba(37, 99, 235, 48)
                },
            );
            stroke_round_rect(g, qbox, rgba(96, 165, 250, 110), 1.0 * s);
            fonts.draw_text(
                g,
                if cfg_snap.show_tray_icon {
                    "收起至托盘常驻"
                } else {
                    "隐藏到后台常驻"
                },
                RectF {
                    X: qx,
                    Y: qy,
                    Width: qw,
                    Height: qh,
                },
                TextSpec {
                    px_size: 11.0 * s,
                    bold: false,
                    color: argb(248, 0xEFF6FF),
                    h_align: STRING_ALIGN_CENTER,
                    v_align: STRING_ALIGN_CENTER,
                    nowrap: true,
                },
            );
            new_hotzones.push((
                HitZone::HideToTray,
                RECT {
                    left: qx.round() as i32,
                    top: qy.round() as i32,
                    right: (qx + qw).round() as i32,
                    bottom: (qy + qh).round() as i32,
                },
            ));
        }

        CTRL_STATE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(st) = b.as_mut() {
                    st.hotzones = new_hotzones;
                    st.slider_track_rect = new_slider_rect;
                    st.list_area_rect = new_list_rect;
                    st.list_max_scroll = new_list_max_scroll;
                    st.list_scroll_y = list_scroll_y;
                }
            }
        });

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
