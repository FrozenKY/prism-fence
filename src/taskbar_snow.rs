// src/taskbar_snow.rs — 原生集成于 PrismFence 的 Antigravity Frost & Snow Dust 状态栏飘雪引擎
// 纯 Rust 零外部依赖：独立低开销渲染线程 + 预烘焙寒霜缓存与 4x 超采样六瓣冰晶精灵 + 多屏点击穿透覆盖层

use crate::model::{SnowDensity, SnowThemeMode, TaskbarSnowConfig};
use crate::win_api::*;
use core::ffi::c_void;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SNOW_OVERLAY_CLASS: &str = "PrismFenceTaskbarSnowOverlay";
const INFINITE_WAIT: u32 = 0xFFFF_FFFF;

static REGISTER_SNOW_CLASS: Once = Once::new();
static ACTIVE_OVERLAY_COUNT: AtomicUsize = AtomicUsize::new(0);
static SNOW_SERVICE: Mutex<Option<SnowServiceHandle>> = Mutex::new(None);

struct SharedSnowControl {
    cfg: TaskbarSnowConfig,
    generation: u64,
    dirty_topology: bool,
    stop: bool,
}

struct SnowServiceHandle {
    shared: Arc<Mutex<SharedSnowControl>>,
    wake_event: OwnedHandle,
    join_handle: Option<JoinHandle<()>>,
}

/// 启动（或热更新）状态栏飘雪后台服务线程
pub fn start_or_update(cfg: &TaskbarSnowConfig) {
    let mut guard = match SNOW_SERVICE.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(ref svc) = *guard {
        if let Ok(mut st) = svc.shared.lock() {
            st.cfg = cfg.clone();
            st.generation = st.generation.wrapping_add(1);
            st.dirty_topology = true;
        }
        unsafe {
            let _ = SetEvent(svc.wake_event.raw());
        }
        return;
    }

    let raw_ev = unsafe { CreateEventW(null(), 0, 0, null()) };
    let Some(wake_event) = OwnedHandle::new(raw_ev) else {
        return;
    };
    let wake_raw_for_thread = wake_event.raw();
    let shared = Arc::new(Mutex::new(SharedSnowControl {
        cfg: cfg.clone(),
        generation: 1,
        dirty_topology: true,
        stop: false,
    }));
    let shared_for_thread = Arc::clone(&shared);

    let builder = thread::Builder::new().name("prism-taskbar-snow".into());
    if let Ok(handle) = builder.spawn(move || {
        snow_worker_thread(shared_for_thread, wake_raw_for_thread);
    }) {
        *guard = Some(SnowServiceHandle {
            shared,
            wake_event,
            join_handle: Some(handle),
        });
    }
}

/// 热应用新的飘雪设置（毫秒级唤醒生效，关闭时自动释放全部覆盖窗口并进入 0% CPU 休眠）
pub fn apply_config(cfg: &TaskbarSnowConfig) {
    start_or_update(cfg);
}

/// 通知飘雪引擎重新同步多屏任务栏几何或系统浅/深主题
pub fn notify_environment_changed() {
    let guard = match SNOW_SERVICE.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(ref svc) = *guard {
        if let Ok(mut st) = svc.shared.lock() {
            st.dirty_topology = true;
        }
        unsafe {
            let _ = SetEvent(svc.wake_event.raw());
        }
    }
}

/// 查询当前正在活跃渲染的任务栏覆盖层数量（用于 PrismFence 控制中心状态提示）
pub fn active_overlay_count() -> usize {
    ACTIVE_OVERLAY_COUNT.load(Ordering::Relaxed)
}

/// 优雅关闭飘雪渲染线程并销毁全部覆盖窗口与 GDI 句柄
pub fn shutdown() {
    let mut svc_opt = {
        let mut guard = match SNOW_SERVICE.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.take()
    };

    if let Some(ref mut svc) = svc_opt {
        if let Ok(mut st) = svc.shared.lock() {
            st.stop = true;
            st.cfg.enabled = false;
        }
        unsafe {
            let _ = SetEvent(svc.wake_event.raw());
        }
        if let Some(jh) = svc.join_handle.take() {
            let _ = jh.join();
        }
    }
    ACTIVE_OVERLAY_COUNT.store(0, Ordering::Relaxed);
}

fn ensure_snow_overlay_class() {
    REGISTER_SNOW_CLASS.call_once(|| unsafe {
        let hinst = GetModuleHandleW(null());
        let cls = to_wide(SNOW_OVERLAY_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(snow_overlay_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: 0,
            hCursor: 0,
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
            hIconSm: 0,
        };
        let _ = RegisterClassExW(&wc);
    });
}

unsafe extern "system" fn snow_overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATEANDEAT,
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn snow_worker_thread(shared: Arc<Mutex<SharedSnowControl>>, wake_event: HANDLE) {
    ensure_snow_overlay_class();

    let mut cfg = TaskbarSnowConfig::default();
    let mut applied_gen = 0u64;
    let mut system_light = is_system_taskbar_light();
    let mut overlays: HashMap<isize, TaskbarOverlay> = HashMap::new();
    let mut seed_counter = 0x2026_1204_534E_4F57u64;

    let mut last_frame = Instant::now();
    let mut last_sync = Instant::now() - Duration::from_secs(10);
    let mut last_theme_check = Instant::now();
    let mut prev_cursor = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut prev_cursor);
    }
    let mut smooth_vx = 0.0f32;
    let mut smooth_vy = 0.0f32;

    loop {
        // 排空本线程拥有的覆盖层消息
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    overlays.clear();
                    ACTIVE_OVERLAY_COUNT.store(0, Ordering::Relaxed);
                    return;
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }

        // 读取最新配置快照与退出/变更信号
        let (stop, force_sync, cfg_changed) = {
            let mut st = match shared.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            let stop = st.stop;
            let force = st.dirty_topology;
            st.dirty_topology = false;
            let changed = st.generation != applied_gen;
            if changed {
                cfg = st.cfg.clone();
                applied_gen = st.generation;
            }
            (stop, force, changed)
        };

        if stop {
            break;
        }

        // 关闭状态下立即释放全部覆盖层并进入 0% CPU 内核等待
        if !cfg.enabled {
            if !overlays.is_empty() {
                overlays.clear();
            }
            ACTIVE_OVERLAY_COUNT.store(0, Ordering::Relaxed);
            let handles = [wake_event];
            unsafe {
                let _ = MsgWaitForMultipleObjects(1, handles.as_ptr(), 0, INFINITE_WAIT, QS_ALLINPUT);
            }
            last_frame = Instant::now();
            continue;
        }

        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f32().clamp(0.001, 0.05);
        last_frame = now;

        if cfg_changed {
            system_light = is_system_taskbar_light();
            let eff_light = cfg.theme_mode.resolve_is_light(system_light);
            for ov in overlays.values_mut() {
                ov.set_theme(eff_light);
                ov.set_density(cfg.density);
            }
        }

        // 定期（450ms）或环境变更时同步多屏任务栏位置、全屏避让与 Z 序保活
        if force_sync || cfg_changed || now.duration_since(last_sync) >= Duration::from_millis(450) {
            if cfg.theme_mode == SnowThemeMode::Auto
                && (force_sync || now.duration_since(last_theme_check) >= Duration::from_secs(3))
            {
                let cur_light = is_system_taskbar_light();
                if cur_light != system_light {
                    system_light = cur_light;
                    for ov in overlays.values_mut() {
                        ov.set_theme(system_light);
                    }
                }
                last_theme_check = now;
            }

            let discovered = discover_taskbars(cfg.all_monitors);
            let active_keys: Vec<isize> = discovered.iter().map(|t| t.hwnd).collect();
            overlays.retain(|k, _| active_keys.contains(k));

            let eff_light = cfg.theme_mode.resolve_is_light(system_light);
            for tb in discovered {
                let key = tb.hwnd;
                if let Some(ov) = overlays.get_mut(&key) {
                    ov.sync_geometry(tb);
                    ov.set_visible(tb.visible);
                    if tb.visible {
                        ov.ensure_above_taskbar();
                    }
                } else {
                    seed_counter = seed_counter.wrapping_add(0x9E37_79B9_7F4A_7C15);
                    if let Some(mut ov) =
                        TaskbarOverlay::create(tb, cfg.density, eff_light, seed_counter)
                    {
                        ov.set_visible(tb.visible);
                        overlays.insert(key, ov);
                    }
                }
            }
            let vis_cnt = overlays.values().filter(|o| o.taskbar.visible).count();
            ACTIVE_OVERLAY_COUNT.store(vis_cnt, Ordering::Relaxed);
            last_sync = now;
        }

        // 估算全局鼠标平滑速度（无需全局钩子）
        let mut cur_pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cur_pt);
        }
        let raw_vx = (cur_pt.x - prev_cursor.x) as f32 / dt;
        let raw_vy = (cur_pt.y - prev_cursor.y) as f32 / dt;
        prev_cursor = cur_pt;
        smooth_vx = smooth_vx * 0.62 + raw_vx * 0.38;
        smooth_vy = smooth_vy * 0.62 + raw_vy * 0.38;

        let mut any_visible = false;
        for ov in overlays.values_mut() {
            if ov.taskbar.visible {
                any_visible = true;
                ov.tick_and_present(
                    dt,
                    cur_pt.x as f32,
                    cur_pt.y as f32,
                    smooth_vx,
                    smooth_vy,
                    cfg.cursor_breeze,
                    cfg.frost_rim,
                );
            }
        }

        let frame_budget_ms = if any_visible {
            1000 / cfg.target_fps.clamp(30, 60)
        } else {
            250
        };
        let spent_ms = now.elapsed().as_millis() as u32;
        let wait_ms = frame_budget_ms.saturating_sub(spent_ms).max(1);
        let handles = [wake_event];
        unsafe {
            let _ = MsgWaitForMultipleObjects(1, handles.as_ptr(), 0, wait_ms, QS_ALLINPUT);
        }
    }

    overlays.clear();
    ACTIVE_OVERLAY_COUNT.store(0, Ordering::Relaxed);
}

// ======================= 多屏任务栏与全屏避让探测 =======================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TaskbarInfo {
    hwnd: HWND,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    dpi: u32,
    visible: bool,
}

fn discover_taskbars(all_monitors: bool) -> Vec<TaskbarInfo> {
    let mut result = Vec::new();
    let fg_fullscreen_mon = detect_fullscreen_monitor();

    unsafe {
        let primary_cls = to_wide("Shell_TrayWnd");
        let primary = FindWindowW(primary_cls.as_ptr(), null());
        if primary != 0 {
            if let Some(info) = inspect_taskbar(primary, fg_fullscreen_mon) {
                result.push(info);
            }
        }

        if all_monitors {
            let sec_cls = to_wide("Shell_SecondaryTrayWnd");
            let mut after: HWND = 0;
            for _ in 0..16 {
                let sec = FindWindowExW(0, after, sec_cls.as_ptr(), null());
                if sec == 0 {
                    break;
                }
                if let Some(info) = inspect_taskbar(sec, fg_fullscreen_mon) {
                    result.push(info);
                }
                after = sec;
            }
        }
    }

    result
}

unsafe fn inspect_taskbar(hwnd: HWND, fullscreen_mon: Option<HMONITOR>) -> Option<TaskbarInfo> {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return None;
    }

    let dpi = GetDpiForWindow(hwnd).max(96);
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut visible = IsWindowVisible(hwnd) != 0 && width >= 32 && height >= 16;

    // 兼容自动隐藏任务栏（缩到屏幕边缘外时暂停渲染）
    if visible && mon != 0 {
        let mut mi: MONITORINFOEXW = zeroed();
        mi.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            let inter_w = rect.right.min(mi.rcMonitor.right) - rect.left.max(mi.rcMonitor.left);
            let inter_h = rect.bottom.min(mi.rcMonitor.bottom) - rect.top.max(mi.rcMonitor.top);
            if inter_w < 32 || inter_h < 16 {
                visible = false;
            }
        }
    }

    // 该显示器若被全屏游戏/视频覆盖，自动隐藏避让
    if visible && fullscreen_mon.is_some_and(|fm| fm == mon) {
        visible = false;
    }

    Some(TaskbarInfo {
        hwnd,
        left: rect.left,
        top: rect.top,
        width,
        height,
        dpi,
        visible,
    })
}

fn detect_fullscreen_monitor() -> Option<HMONITOR> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == 0 || IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
            return None;
        }

        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        if len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "NotifyIconOverflowWindow"
                    | "Windows.UI.Core.CoreWindow"
                    | "XamlExplorerHostIslandWindow"
                    | "PrismFenceTaskbarPeekBtn"
                    | "PrismFenceTaskbarSnowOverlay"
                    | "PrismFenceWindow"
            ) {
                return None;
            }
        }

        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        if mon == 0 {
            return None;
        }
        let mut mi: MONITORINFOEXW = zeroed();
        mi.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return None;
        }

        let mut r = RECT::default();
        let hr = DwmGetWindowAttribute(
            fg,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        );
        if hr != 0 && GetWindowRect(fg, &mut r) == 0 {
            return None;
        }

        let m = mi.rcMonitor;
        if r.left <= m.left + 2
            && r.top <= m.top + 2
            && r.right >= m.right - 2
            && r.bottom >= m.bottom - 2
        {
            Some(mon)
        } else {
            None
        }
    }
}

// ======================= 分层穿透覆盖层窗口与 DIB 缓冲 =======================

struct DibSurface {
    hdc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl DibSurface {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        unsafe {
            let hdc = CreateCompatibleDC(0);
            if hdc == 0 {
                return None;
            }
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width;
            bmi.bmiHeader.biHeight = -height; // Top-Down DIB，y=0 在任务栏最上沿
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = 0; // BI_RGB

            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(hdc, &bmi, 0, &mut bits, 0, 0);
            if bitmap == 0 || bits.is_null() {
                let _ = DeleteDC(hdc);
                return None;
            }
            let old_obj = SelectObject(hdc, bitmap);
            Some(Self {
                hdc,
                bitmap,
                old_obj,
                bits: bits as *mut u8,
                width,
                height,
            })
        }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            if self.hdc != 0 {
                if self.old_obj != 0 {
                    let _ = SelectObject(self.hdc, self.old_obj);
                }
                if self.bitmap != 0 {
                    let _ = DeleteObject(self.bitmap);
                }
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

struct TaskbarOverlay {
    taskbar: TaskbarInfo,
    hwnd: HWND,
    surface: Option<DibSurface>,
    scene: SnowScene,
    shown: bool,
}

impl TaskbarOverlay {
    fn create(
        taskbar: TaskbarInfo,
        density: SnowDensity,
        light_theme: bool,
        seed: u64,
    ) -> Option<Self> {
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(null());
            let cls = to_wide(SNOW_OVERLAY_CLASS);
            let title = to_wide("PrismFence TaskbarSnow");
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                taskbar.left,
                taskbar.top,
                taskbar.width,
                taskbar.height,
                0,
                0,
                hinst,
                null_mut(),
            )
        };
        if hwnd == 0 {
            return None;
        }

        let surface = DibSurface::new(taskbar.width, taskbar.height);
        let dpi_scale = (taskbar.dpi as f32 / 96.0).clamp(1.0, 3.0);
        let scene = SnowScene::new(
            taskbar.width as usize,
            taskbar.height as usize,
            dpi_scale,
            density,
            light_theme,
            seed,
        );

        let mut overlay = Self {
            taskbar,
            hwnd,
            surface,
            scene,
            shown: false,
        };
        overlay.set_visible(taskbar.visible);
        Some(overlay)
    }

    fn sync_geometry(&mut self, info: TaskbarInfo) {
        let size_changed =
            info.width != self.taskbar.width || info.height != self.taskbar.height;
        let dpi_changed = info.dpi != self.taskbar.dpi;
        let pos_changed = info.left != self.taskbar.left || info.top != self.taskbar.top;
        self.taskbar = info;

        if size_changed || dpi_changed {
            self.surface = DibSurface::new(info.width, info.height);
            let dpi_scale = (info.dpi as f32 / 96.0).clamp(1.0, 3.0);
            self.scene
                .resize(info.width as usize, info.height as usize, dpi_scale);
        }

        if size_changed || pos_changed {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    info.left,
                    info.top,
                    info.width,
                    info.height,
                    SWP_NOACTIVATE | SWP_NOSENDCHANGING,
                );
            }
        }
    }

    fn set_visible(&mut self, want_visible: bool) {
        if want_visible == self.shown {
            return;
        }
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if want_visible {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            );
        }
        self.shown = want_visible;
        if want_visible {
            self.ensure_above_taskbar();
        }
    }

    fn ensure_above_taskbar(&self) {
        if !self.shown {
            return;
        }
        if !is_window_above(self.hwnd, self.taskbar.hwnd) {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOSENDCHANGING,
                );
            }
        }
    }

    fn set_theme(&mut self, light_theme: bool) {
        self.scene.set_theme(light_theme);
    }

    fn set_density(&mut self, density: SnowDensity) {
        self.scene.set_density(density);
    }

    #[allow(clippy::too_many_arguments)]
    fn tick_and_present(
        &mut self,
        dt: f32,
        global_cursor_x: f32,
        global_cursor_y: f32,
        cursor_vx: f32,
        cursor_vy: f32,
        enable_breeze: bool,
        enable_frost_rim: bool,
    ) {
        if !self.shown {
            return;
        }
        let Some(surface) = self.surface.as_mut() else {
            return;
        };

        let local_x = global_cursor_x - self.taskbar.left as f32;
        let local_y = global_cursor_y - self.taskbar.top as f32;
        let pad_top = 30.0 * self.scene.dpi_scale;
        let pad_x = 40.0 * self.scene.dpi_scale;
        let active = local_x >= -pad_x
            && local_x <= self.taskbar.width as f32 + pad_x
            && local_y >= -pad_top
            && local_y <= self.taskbar.height as f32 + 12.0;

        let cursor = CursorSample {
            local_x,
            local_y,
            vx: cursor_vx,
            vy: cursor_vy,
            active,
        };

        self.scene.update(dt, cursor, enable_breeze);
        self.scene.render(surface.pixels_mut(), enable_frost_rim);

        let pt_dst = POINT {
            x: self.taskbar.left,
            y: self.taskbar.top,
        };
        let size = SIZE {
            cx: surface.width,
            cy: surface.height,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA,
        };

        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                0,
                &pt_dst,
                &size,
                surface.hdc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for TaskbarOverlay {
    fn drop(&mut self) {
        unsafe {
            if self.hwnd != 0 {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn is_window_above(candidate: HWND, target: HWND) -> bool {
    unsafe {
        let mut cur = GetWindow(target, GW_HWNDPREV);
        for _ in 0..160 {
            if cur == 0 {
                return false;
            }
            if cur == candidate {
                return true;
            }
            cur = GetWindow(cur, GW_HWNDPREV);
        }
        false
    }
}

// ======================= 4x 超采样雪花精灵烘焙引擎 =======================

#[derive(Debug, Clone)]
struct Sprite {
    size: usize,
    pixels: Vec<u8>,
}

#[derive(Debug, Clone)]
struct SpriteAtlas {
    dust: Vec<Sprite>,
    soft: Vec<Sprite>,
    crystals: Vec<Sprite>,
}

#[derive(Debug, Clone, Copy)]
struct Palette {
    core: [f32; 3],
    halo: [f32; 3],
    contour: [f32; 3],
    contour_strength: f32,
    halo_strength: f32,
    core_strength: f32,
}

impl Palette {
    fn for_theme(light_theme: bool) -> Self {
        if light_theme {
            Self {
                core: [1.0, 1.0, 1.0],
                halo: [0.36, 0.66, 0.96],
                contour: [0.22, 0.50, 0.86],
                contour_strength: 0.44,
                halo_strength: 0.78,
                core_strength: 0.98,
            }
        } else {
            Self {
                core: [1.0, 1.0, 1.0],
                halo: [0.76, 0.90, 1.0],
                contour: [0.55, 0.80, 1.0],
                contour_strength: 0.25,
                halo_strength: 0.68,
                core_strength: 1.0,
            }
        }
    }
}

impl SpriteAtlas {
    fn build(light_theme: bool, dpi_scale: f32) -> Self {
        let scale = dpi_scale.clamp(1.0, 3.0);
        let pal = Palette::for_theme(light_theme);

        let dust = vec![
            bake_dust_sprite(scaled_odd(4.0, scale), pal, false),
            bake_dust_sprite(scaled_odd(6.0, scale), pal, true),
            bake_dust_sprite(scaled_odd(8.0, scale), pal, true),
        ];
        let soft = vec![
            bake_soft_flake(scaled_odd(6.0, scale), pal, 0.82),
            bake_soft_flake(scaled_odd(8.5, scale), pal, 0.92),
            bake_soft_flake(scaled_odd(11.0, scale), pal, 0.96),
        ];
        let crystals = vec![
            bake_hex_crystal(scaled_odd(11.0, scale), pal, 0),
            bake_hex_crystal(scaled_odd(13.0, scale), pal, 1),
            bake_hex_crystal(scaled_odd(15.0, scale), pal, 2),
            bake_hex_crystal(scaled_odd(17.0, scale), pal, 3),
        ];

        Self {
            dust,
            soft,
            crystals,
        }
    }
}

fn scaled_odd(base: f32, scale: f32) -> usize {
    let raw = (base * scale).round().max(5.0) as usize;
    raw | 1
}

#[inline]
fn encode_premul_bgra(r: f32, g: f32, b: f32, a: f32) -> [u8; 4] {
    let a = a.clamp(0.0, 1.0);
    let a_u8 = (a * 255.0 + 0.5) as u8;
    let max_c = a_u8 as f32;
    let r_u8 = (r.clamp(0.0, 1.0) * max_c + 0.5).min(max_c) as u8;
    let g_u8 = (g.clamp(0.0, 1.0) * max_c + 0.5).min(max_c) as u8;
    let b_u8 = (b.clamp(0.0, 1.0) * max_c + 0.5).min(max_c) as u8;
    [b_u8, g_u8, r_u8, a_u8]
}

fn bake_dust_sprite(size: usize, pal: Palette, sparkle_cross: bool) -> Sprite {
    let mut pixels = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let inv_r = 1.0 / (size as f32 * 0.5);

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let fx = (x as f32 + (sx as f32 + 0.5) * 0.25 - center) * inv_r;
                    let fy = (y as f32 + (sy as f32 + 0.5) * 0.25 - center) * inv_r;
                    let d = (fx * fx + fy * fy).sqrt();

                    let core = (-d * d * 8.5).exp();
                    let halo = (-d * d * 2.8).exp() * (1.0 - smoothstep(0.62, 1.0, d));
                    let cross = if sparkle_cross {
                        let ax = (-fx.abs() * 9.5).exp() * (-fy.abs() * 2.2).exp();
                        let ay = (-fy.abs() * 9.5).exp() * (-fx.abs() * 2.2).exp();
                        (ax + ay).min(1.0) * (1.0 - smoothstep(0.75, 1.0, d)) * 0.45
                    } else {
                        0.0
                    };

                    let a = (core * pal.core_strength + halo * pal.halo_strength * 0.58 + cross)
                        .clamp(0.0, 1.0);
                    let w_core = (core * 1.35 + cross * 0.8).clamp(0.0, 1.0);
                    let r = lerp(pal.halo[0], pal.core[0], w_core);
                    let g = lerp(pal.halo[1], pal.core[1], w_core);
                    let b = lerp(pal.halo[2], pal.core[2], w_core);

                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let inv = 1.0 / 16.0;
            let a = (acc_a * inv).clamp(0.0, 1.0);
            let bgra = if a > 1e-4 {
                encode_premul_bgra(acc_r * inv / a, acc_g * inv / a, acc_b * inv / a, a)
            } else {
                [0, 0, 0, 0]
            };
            let idx = (y * size + x) * 4;
            pixels[idx..idx + 4].copy_from_slice(&bgra);
        }
    }

    Sprite { size, pixels }
}

fn bake_soft_flake(size: usize, pal: Palette, intensity: f32) -> Sprite {
    let mut pixels = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let inv_r = 1.0 / (size as f32 * 0.5);

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let fx = (x as f32 + (sx as f32 + 0.5) * 0.25 - center) * inv_r;
                    let fy = (y as f32 + (sy as f32 + 0.5) * 0.25 - center) * inv_r;
                    let d = (fx * fx + fy * fy).sqrt();
                    if d >= 1.0 {
                        continue;
                    }

                    let core = 1.0 - smoothstep(0.18, 0.58, d);
                    let halo = (-d * d * 3.1).exp() * (1.0 - smoothstep(0.68, 1.0, d));
                    let ring = (-(d - 0.52).powi(2) * 28.0).exp() * pal.contour_strength;

                    let a = ((core * 0.88 + halo * 0.52 + ring * 0.55) * intensity).clamp(0.0, 1.0);
                    let w_core = (core * 1.15).clamp(0.0, 1.0);
                    let w_ring = (ring * 1.4).clamp(0.0, 1.0);

                    let mut r = lerp(pal.halo[0], pal.core[0], w_core);
                    let mut g = lerp(pal.halo[1], pal.core[1], w_core);
                    let mut b = lerp(pal.halo[2], pal.core[2], w_core);

                    r = lerp(r, pal.contour[0], w_ring * (1.0 - w_core));
                    g = lerp(g, pal.contour[1], w_ring * (1.0 - w_core));
                    b = lerp(b, pal.contour[2], w_ring * (1.0 - w_core));

                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let inv = 1.0 / 16.0;
            let a = (acc_a * inv).clamp(0.0, 1.0);
            let bgra = if a > 1e-4 {
                encode_premul_bgra(acc_r * inv / a, acc_g * inv / a, acc_b * inv / a, a)
            } else {
                [0, 0, 0, 0]
            };
            let idx = (y * size + x) * 4;
            pixels[idx..idx + 4].copy_from_slice(&bgra);
        }
    }

    Sprite { size, pixels }
}

fn bake_hex_crystal(size: usize, pal: Palette, variant: usize) -> Sprite {
    let mut pixels = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let inv_r = 1.0 / (size as f32 * 0.48);

    for y in 0..size {
        for x in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let fx = (x as f32 + (sx as f32 + 0.5) * 0.25 - center) * inv_r;
                    let fy = (y as f32 + (sy as f32 + 0.5) * 0.25 - center) * inv_r;
                    let r_len = (fx * fx + fy * fy).sqrt();
                    if r_len > 1.05 {
                        continue;
                    }

                    let sdf = hex_snowflake_sdf(fx, fy, variant);
                    let body = 1.0 - smoothstep(0.025, 0.095, sdf);
                    let contour = (1.0 - smoothstep(0.055, 0.175, sdf)) * (1.0 - body * 0.85);
                    let glow = (1.0 - smoothstep(0.08, 0.34, sdf))
                        * (1.0 - smoothstep(0.70, 1.02, r_len))
                        * 0.42;

                    let a = (body * 0.96
                        + contour * (0.45 + pal.contour_strength * 0.65)
                        + glow * pal.halo_strength)
                        .clamp(0.0, 1.0);
                    if a <= 1e-4 {
                        continue;
                    }

                    let w_body = body.clamp(0.0, 1.0);
                    let w_contour = (contour * 1.1).clamp(0.0, 1.0);

                    let mut cr = lerp(pal.halo[0], pal.contour[0], w_contour);
                    let mut cg = lerp(pal.halo[1], pal.contour[1], w_contour);
                    let mut cb = lerp(pal.halo[2], pal.contour[2], w_contour);

                    cr = lerp(cr, pal.core[0], w_body);
                    cg = lerp(cg, pal.core[1], w_body);
                    cb = lerp(cb, pal.core[2], w_body);

                    acc_r += cr * a;
                    acc_g += cg * a;
                    acc_b += cb * a;
                    acc_a += a;
                }
            }

            let inv = 1.0 / 16.0;
            let a = (acc_a * inv).clamp(0.0, 1.0);
            let bgra = if a > 1e-4 {
                encode_premul_bgra(acc_r * inv / a, acc_g * inv / a, acc_b * inv / a, a)
            } else {
                [0, 0, 0, 0]
            };
            let idx = (y * size + x) * 4;
            pixels[idx..idx + 4].copy_from_slice(&bgra);
        }
    }

    Sprite { size, pixels }
}

fn hex_snowflake_sdf(x: f32, y: f32, variant: usize) -> f32 {
    let r = (x * x + y * y).sqrt();
    let mut theta = y.atan2(x).abs();
    let sector = PI / 3.0;
    theta %= sector;
    if theta > sector * 0.5 {
        theta = sector - theta;
    }

    let px = r * theta.cos();
    let py = r * theta.sin();

    let mut d = dist_to_segment(px, py, 0.0, 0.0, 0.86, 0.0);
    let core_r = match variant {
        1 => 0.22,
        3 => 0.16,
        _ => 0.14,
    };
    d = d.min((r - core_r).abs().min(r - core_r * 0.55).max(0.0));

    let (b1_pos, b1_len, b2_pos, b2_len) = match variant {
        0 => (0.36, 0.26, 0.62, 0.18),
        1 => (0.32, 0.30, 0.58, 0.22),
        2 => (0.42, 0.22, 0.68, 0.16),
        _ => (0.28, 0.24, 0.54, 0.24),
    };
    let dx = 0.5;
    let dy = 0.866_025_4;

    d = d.min(dist_to_segment(
        px,
        py,
        b1_pos,
        0.0,
        b1_pos + dx * b1_len,
        dy * b1_len,
    ));
    d = d.min(dist_to_segment(
        px,
        py,
        b2_pos,
        0.0,
        b2_pos + dx * b2_len,
        dy * b2_len,
    ));

    if variant == 1 || variant == 3 {
        d = d.min(dist_to_segment(
            px,
            py,
            0.76,
            0.0,
            0.76 + dx * 0.10,
            dy * 0.10,
        ));
    }

    d
}

#[inline]
fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let ab_len2 = abx * abx + aby * aby;
    let t = if ab_len2 > 1e-6 {
        ((apx * abx + apy * aby) / ab_len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + abx * t;
    let cy = ay + aby * t;
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// ======================= 寒霜与三景深雪尘物理引擎 =======================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParticleKind {
    Dust,
    Soft,
    Crystal,
}

#[derive(Debug, Clone)]
struct Snowflake {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    breeze_vx: f32,
    breeze_vy: f32,
    depth: f32,
    kind: ParticleKind,
    sprite_idx: usize,
    angle: f32,
    spin: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    twinkle_freq: f32,
    base_alpha: f32,
    floaty_dust: bool,
}

#[derive(Debug, Clone, Copy)]
struct CursorSample {
    local_x: f32,
    local_y: f32,
    vx: f32,
    vy: f32,
    active: bool,
}

struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    #[inline]
    fn f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u32 << 24) as f32)
    }

    #[inline]
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f32()
    }
}

struct SnowScene {
    width: usize,
    height: usize,
    dpi_scale: f32,
    density: SnowDensity,
    light_theme: bool,
    elapsed: f32,
    flakes: Vec<Snowflake>,
    atlas: SpriteAtlas,
    frost_rim_h: usize,
    frost_base_bgra: Vec<u8>,
    frost_shimmer_y: Vec<f32>,
    rng: XorShift64,
}

impl SnowScene {
    fn new(
        width: usize,
        height: usize,
        dpi_scale: f32,
        density: SnowDensity,
        light_theme: bool,
        seed: u64,
    ) -> Self {
        let scale = dpi_scale.clamp(1.0, 3.0);
        let atlas = SpriteAtlas::build(light_theme, scale);
        let mut scene = Self {
            width: width.max(1),
            height: height.max(1),
            dpi_scale: scale,
            density,
            light_theme,
            elapsed: 0.0,
            flakes: Vec::new(),
            atlas,
            frost_rim_h: 0,
            frost_base_bgra: Vec::new(),
            frost_shimmer_y: Vec::new(),
            rng: XorShift64::new(seed),
        };
        scene.rebuild_frost_cache();
        scene.rebuild_particles(true);
        scene
    }

    fn resize(&mut self, width: usize, height: usize, dpi_scale: f32) {
        let width = width.max(1);
        let height = height.max(1);
        let scale = dpi_scale.clamp(1.0, 3.0);
        let scale_changed = (scale - self.dpi_scale).abs() > 0.05;
        let size_changed = width != self.width || height != self.height;
        self.width = width;
        self.height = height;
        self.dpi_scale = scale;
        if scale_changed {
            self.atlas = SpriteAtlas::build(self.light_theme, self.dpi_scale);
        }
        if size_changed || scale_changed {
            self.rebuild_frost_cache();
            self.rebuild_particles(true);
        }
    }

    fn set_theme(&mut self, light_theme: bool) {
        if self.light_theme != light_theme {
            self.light_theme = light_theme;
            self.atlas = SpriteAtlas::build(light_theme, self.dpi_scale);
            self.rebuild_frost_cache();
        }
    }

    fn set_density(&mut self, density: SnowDensity) {
        if self.density != density {
            self.density = density;
            self.rebuild_particles(false);
        }
    }

    fn target_count(&self) -> usize {
        let logical_w = (self.width as f32 / self.dpi_scale).max(320.0);
        let base = self.density.flakes_per_1920px() as f32;
        ((base * (logical_w / 1920.0)).round() as usize).clamp(24, 360)
    }

    fn rebuild_particles(&mut self, scatter_all: bool) {
        let target = self.target_count();
        if scatter_all {
            self.flakes.clear();
        }
        if self.flakes.len() > target {
            self.flakes.truncate(target);
        }
        while self.flakes.len() < target {
            let f = self.spawn_flake(true);
            self.flakes.push(f);
        }
    }

    fn spawn_flake(&mut self, random_y: bool) -> Snowflake {
        let w = self.width as f32;
        let h = self.height as f32;
        let s = self.dpi_scale;
        let roll = self.rng.f32();

        let (kind, depth, sprite_idx, vy, base_alpha, floaty_dust) = if roll < 0.54 {
            let d = self.rng.range(0.15, 0.45);
            let idx = (self.rng.next_u64() as usize) % self.atlas.dust.len();
            let floaty = self.rng.f32() < 0.28;
            let speed = if floaty {
                self.rng.range(4.0, 9.0) * s
            } else {
                self.rng.range(9.0, 18.0) * s
            };
            let alpha = self.rng.range(0.55, 0.90);
            (ParticleKind::Dust, d, idx, speed, alpha, floaty)
        } else if roll < 0.86 {
            let d = self.rng.range(0.45, 0.78);
            let idx = (self.rng.next_u64() as usize) % self.atlas.soft.len();
            let speed = self.rng.range(15.0, 28.0) * s;
            let alpha = self.rng.range(0.65, 0.92);
            (ParticleKind::Soft, d, idx, speed, alpha, false)
        } else {
            let d = self.rng.range(0.78, 1.0);
            let idx = (self.rng.next_u64() as usize) % self.atlas.crystals.len();
            let speed = self.rng.range(19.0, 34.0) * s;
            let alpha = self.rng.range(0.74, 0.95);
            (ParticleKind::Crystal, d, idx, speed, alpha, false)
        };

        let margin = 10.0 * s;
        let y = if random_y {
            self.rng.range(-margin * 0.5, h + margin * 0.3)
        } else {
            self.rng.range(-margin, -1.0)
        };

        Snowflake {
            x: self.rng.range(-margin, w + margin),
            y,
            vx: self.rng.range(-6.0, 6.0) * s,
            vy,
            breeze_vx: 0.0,
            breeze_vy: 0.0,
            depth,
            kind,
            sprite_idx,
            angle: self.rng.range(0.0, TAU),
            spin: self.rng.range(-1.1, 1.1),
            sway_amp: self.rng.range(5.0, 16.0) * s * (0.45 + depth * 0.65),
            sway_freq: self.rng.range(0.7, 1.8),
            phase: self.rng.range(0.0, TAU),
            twinkle_freq: self.rng.range(1.4, 3.6),
            base_alpha,
            floaty_dust,
        }
    }

    fn update(&mut self, dt: f32, cursor: CursorSample, enable_breeze: bool) {
        let dt = dt.clamp(0.001, 0.05);
        self.elapsed += dt;

        let w = self.width as f32;
        let h = self.height as f32;
        let s = self.dpi_scale;

        let global_wind =
            ((self.elapsed * 0.27).sin() * 11.0 + (self.elapsed * 0.11 + 1.3).cos() * 7.5 + 3.5)
                * s;
        let interact_radius = 96.0 * s;
        let interact_r2 = interact_radius * interact_radius;
        let damping = (-4.2 * dt).exp();
        let wrap_margin = 14.0 * s;

        for i in 0..self.flakes.len() {
            let f = &mut self.flakes[i];

            let sway = (self.elapsed * f.sway_freq + f.phase).sin() * f.sway_amp;
            let float_lift = if f.floaty_dust {
                (self.elapsed * 1.35 + f.phase).cos() * 6.5 * s
            } else {
                0.0
            };

            if enable_breeze && cursor.active {
                let dx = f.x - cursor.local_x;
                let dy = f.y - cursor.local_y;
                let dist2 = dx * dx + dy * dy;
                if dist2 < interact_r2 {
                    let dist = dist2.sqrt().max(1.0);
                    let falloff = 1.0 - (dist / interact_radius);
                    let smooth = falloff * falloff;

                    let nx = dx / dist;
                    let ny = dy / dist;
                    let cursor_speed = (cursor.vx * cursor.vx + cursor.vy * cursor.vy).sqrt();
                    let push = (26.0 * s + cursor_speed * 0.08) * smooth;
                    let drag_x = cursor.vx.clamp(-900.0 * s, 900.0 * s) * 0.24 * smooth;
                    let drag_y = cursor.vy.clamp(-500.0 * s, 500.0 * s) * 0.14 * smooth;
                    let updraft =
                        -22.0 * s * smooth * (0.4 + (cursor_speed / (400.0 * s)).min(1.0));

                    f.breeze_vx = (f.breeze_vx + (nx * push + drag_x) * dt * 8.0)
                        .clamp(-180.0 * s, 180.0 * s);
                    f.breeze_vy = (f.breeze_vy + (ny * push * 0.55 + drag_y + updraft) * dt * 8.0)
                        .clamp(-110.0 * s, 90.0 * s);
                }
            }

            f.breeze_vx *= damping;
            f.breeze_vy *= damping;

            let wind_factor = 0.45 + 0.55 * f.depth;
            f.x += (f.vx + global_wind * wind_factor + sway + f.breeze_vx) * dt;
            f.y += (f.vy + float_lift + f.breeze_vy) * dt;
            f.angle = (f.angle + f.spin * dt).rem_euclid(TAU);

            if f.x < -wrap_margin {
                f.x = w + wrap_margin * 0.8;
            } else if f.x > w + wrap_margin {
                f.x = -wrap_margin * 0.8;
            }

            if f.y > h + wrap_margin * 0.7 {
                let old_x = f.x;
                let mut nf = self.spawn_flake(false);
                nf.x = (old_x + self.rng.range(-40.0 * s, 40.0 * s)).rem_euclid(w);
                self.flakes[i] = nf;
            } else if f.y < -wrap_margin * 1.5 {
                f.y = -wrap_margin * 0.4;
                f.breeze_vy = f.breeze_vy.max(0.0);
            }
        }
    }

    fn render(&self, bgra: &mut [u8], enable_frost_rim: bool) {
        let expected = self.width * self.height * 4;
        if bgra.len() < expected {
            return;
        }
        let buf = &mut bgra[..expected];
        buf.fill(0);

        if enable_frost_rim {
            self.render_frost_rim(buf);
        }

        let h = self.height as f32;
        let fade_top = (6.0 * self.dpi_scale).max(4.0);
        let fade_bottom = (7.5 * self.dpi_scale).max(5.0);

        for f in &self.flakes {
            let sprite = match f.kind {
                ParticleKind::Dust => &self.atlas.dust[f.sprite_idx % self.atlas.dust.len()],
                ParticleKind::Soft => &self.atlas.soft[f.sprite_idx % self.atlas.soft.len()],
                ParticleKind::Crystal => {
                    &self.atlas.crystals[f.sprite_idx % self.atlas.crystals.len()]
                }
            };

            let enter = ((f.y + fade_top * 0.4) / fade_top).clamp(0.0, 1.0);
            let exit = ((h - f.y + fade_bottom * 0.25) / fade_bottom).clamp(0.0, 1.0);
            let twinkle = if f.kind == ParticleKind::Dust {
                0.72 + 0.28 * (self.elapsed * f.twinkle_freq + f.phase).sin()
            } else {
                0.88 + 0.12 * (self.elapsed * f.twinkle_freq * 0.6 + f.phase).sin()
            };
            let opacity = (f.base_alpha * enter * exit * twinkle).clamp(0.0, 1.0);
            if opacity < 0.02 {
                continue;
            }

            if f.kind == ParticleKind::Crystal {
                blit_sprite_rotated(
                    buf,
                    self.width,
                    self.height,
                    sprite,
                    f.x,
                    f.y,
                    f.angle,
                    opacity,
                );
            } else {
                blit_sprite_subpixel(buf, self.width, self.height, sprite, f.x, f.y, opacity);
            }
        }
    }

    fn rebuild_frost_cache(&mut self) {
        let w = self.width;
        let h = self.height;
        let s = self.dpi_scale;
        let rim_h = ((14.0 * s).round() as usize).min(h);
        self.frost_rim_h = rim_h;
        self.frost_base_bgra.clear();
        self.frost_shimmer_y.clear();
        if rim_h == 0 || w == 0 {
            return;
        }

        self.frost_base_bgra.resize(w * rim_h * 4, 0);
        self.frost_shimmer_y.resize(rim_h, 0.0);

        for y in 0..rim_h {
            let yf = y as f32;
            let norm_y = yf / (rim_h as f32);
            let top_line = if yf < 1.3 * s {
                (1.0 - yf / (1.3 * s)) * 0.42
            } else {
                0.0
            };
            self.frost_shimmer_y[y] = (1.0 - norm_y).powf(2.6) * 0.24 + top_line;
        }

        for x in 0..w {
            let xf = x as f32;
            let lx = xf / s;
            let crest = (1.85
                + 0.58 * (lx * 0.017 + 0.4).sin()
                + 0.36 * (lx * 0.043 + 1.9).cos()
                + 0.18 * (lx * 0.105).sin())
                * s;

            let edge_u = (xf / (160.0 * s)).min(1.0);
            let edge_r = ((w as f32 - 1.0 - xf) / (160.0 * s)).min(1.0);
            let corner_boost = (1.0 - edge_u.min(edge_r)).powi(2) * 0.15;

            for y in 0..rim_h {
                let yf = y as f32;
                let norm_y = yf / (rim_h as f32);
                let mist = (1.0 - norm_y).powf(2.5) * (0.22 + corner_boost);

                let snow_mask = if yf < crest {
                    (1.0 - (yf / crest).powf(1.85)) * 0.68
                } else {
                    0.0
                };
                let under_shadow = if yf >= crest * 0.65 && yf < crest + 2.1 * s {
                    (1.0 - (yf - crest).abs() / (1.9 * s)).max(0.0) * 0.22
                } else {
                    0.0
                };
                let top_line = if yf < 1.15 * s {
                    (1.0 - yf / (1.15 * s)) * 0.38
                } else {
                    0.0
                };

                let (r, g, b, a) = if self.light_theme {
                    let a_total = (mist * 0.85 + snow_mask * 0.78 + under_shadow + top_line * 0.52)
                        .clamp(0.0, 0.78);
                    let w_white = (snow_mask * 1.08 + top_line * 0.92).clamp(0.0, 1.0);
                    let w_shadow = (under_shadow * 2.1).clamp(0.0, 0.75);
                    let base_r = 0.64;
                    let base_g = 0.83;
                    let base_b = 0.99;
                    let mut cr = base_r + (1.0 - base_r) * w_white;
                    let mut cg = base_g + (1.0 - base_g) * w_white;
                    let mut cb = base_b + (1.0 - base_b) * w_white;
                    cr = cr * (1.0 - w_shadow * 0.38) + 0.35 * (w_shadow * 0.38);
                    cg = cg * (1.0 - w_shadow * 0.24) + 0.63 * (w_shadow * 0.24);
                    cb = cb * (1.0 - w_shadow * 0.06) + 0.93 * (w_shadow * 0.06);
                    (cr, cg, cb, a_total)
                } else {
                    let a_total =
                        (mist * 0.70 + snow_mask * 0.72 + top_line * 0.48).clamp(0.0, 0.75);
                    let w_white = (snow_mask * 1.1 + top_line).clamp(0.0, 1.0);
                    let cr = 0.74 + 0.26 * w_white;
                    let cg = 0.89 + 0.11 * w_white;
                    let cb = 1.0;
                    (cr, cg, cb, a_total)
                };

                if a > 0.004 {
                    let px = encode_premul_bgra(r, g, b, a);
                    let idx = (y * w + x) * 4;
                    self.frost_base_bgra[idx..idx + 4].copy_from_slice(&px);
                }
            }
        }
    }

    fn render_frost_rim(&self, buf: &mut [u8]) {
        let w = self.width;
        let rim_h = self.frost_rim_h;
        if rim_h == 0 || w == 0 || self.frost_base_bgra.is_empty() {
            return;
        }

        let copy_len = self.frost_base_bgra.len();
        buf[..copy_len].copy_from_slice(&self.frost_base_bgra);

        let s = self.dpi_scale;
        let t = self.elapsed;
        let sigma = (130.0 * s).max(70.0);
        let inv_2sig2 = 1.0 / (2.0 * sigma * sigma);
        let half_span = (sigma * 2.25).ceil() as i32;
        let centers = [
            (((t * 0.052).fract()) * (w as f32), 0.52f32),
            (((t * 0.031 + 0.48).fract()) * (w as f32), 0.34f32),
        ];

        let (sr_col, sg_col, sb_col) = if self.light_theme {
            (255.0f32, 255.0f32, 255.0f32)
        } else {
            (230.0f32, 245.0f32, 255.0f32)
        };

        for (cx, amp) in centers {
            let cx_i = cx.round() as i32;
            for dx in -half_span..=half_span {
                let x = (cx_i + dx).rem_euclid(w as i32) as usize;
                let df = dx as f32;
                let gx = (-df * df * inv_2sig2).exp() * amp;
                if gx < 0.02 {
                    continue;
                }
                for y in 0..rim_h {
                    let sa = (gx * self.frost_shimmer_y[y] * 255.0).min(115.0);
                    if sa < 1.5 {
                        continue;
                    }
                    let factor = sa / 255.0;
                    let idx = (y * w + x) * 4;
                    blend_premul_src_over(
                        &mut buf[idx..idx + 4],
                        sb_col * factor,
                        sg_col * factor,
                        sr_col * factor,
                        sa,
                    );
                }
            }
        }
    }
}

fn blit_sprite_subpixel(
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    sprite: &Sprite,
    cx: f32,
    cy: f32,
    opacity: f32,
) {
    let s = sprite.size as i32;
    let half = (sprite.size as f32 - 1.0) * 0.5;
    let ox = cx - half;
    let oy = cy - half;

    let x0 = (ox.floor() as i32).max(0);
    let y0 = (oy.floor() as i32).max(0);
    let x1 = ((ox + sprite.size as f32).ceil() as i32).min(dst_w as i32 - 1);
    let y1 = ((oy + sprite.size as f32).ceil() as i32).min(dst_h as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let op = opacity.clamp(0.0, 1.0);
    for y in y0..=y1 {
        let sy = y as f32 - oy;
        let iy = sy.floor() as i32;
        let fy = sy - iy as f32;
        let row_off = (y as usize) * dst_w;

        for x in x0..=x1 {
            let sx = x as f32 - ox;
            let ix = sx.floor() as i32;
            let fx = sx - ix as f32;

            let [sb, sg, sr, sa] = sample_bilinear(sprite, s, ix, iy, fx, fy);
            if sa <= 0.5 {
                continue;
            }
            let idx = (row_off + x as usize) * 4;
            blend_premul_src_over(&mut dst[idx..idx + 4], sb * op, sg * op, sr * op, sa * op);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_sprite_rotated(
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    sprite: &Sprite,
    cx: f32,
    cy: f32,
    angle: f32,
    opacity: f32,
) {
    let s = sprite.size as i32;
    let half = (sprite.size as f32 - 1.0) * 0.5;
    let bound = (half * 1.42).ceil() as i32 + 1;

    let x0 = ((cx.floor() as i32) - bound).max(0);
    let y0 = ((cy.floor() as i32) - bound).max(0);
    let x1 = ((cx.ceil() as i32) + bound).min(dst_w as i32 - 1);
    let y1 = ((cy.ceil() as i32) + bound).min(dst_h as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let (sin_a, cos_a) = (-angle).sin_cos();
    let op = opacity.clamp(0.0, 1.0);

    for y in y0..=y1 {
        let dy = y as f32 - cy;
        let row_off = (y as usize) * dst_w;

        for x in x0..=x1 {
            let dx = x as f32 - cx;
            let sx = dx * cos_a - dy * sin_a + half;
            let sy = dx * sin_a + dy * cos_a + half;
            if sx < -1.0 || sy < -1.0 || sx > (s as f32) || sy > (s as f32) {
                continue;
            }
            let ix = sx.floor() as i32;
            let iy = sy.floor() as i32;
            let fx = sx - ix as f32;
            let fy = sy - iy as f32;

            let [sb, sg, sr, sa] = sample_bilinear(sprite, s, ix, iy, fx, fy);
            if sa <= 0.5 {
                continue;
            }
            let idx = (row_off + x as usize) * 4;
            blend_premul_src_over(&mut dst[idx..idx + 4], sb * op, sg * op, sr * op, sa * op);
        }
    }
}

#[inline]
fn fetch_pixel(sprite: &Sprite, size: i32, x: i32, y: i32) -> [f32; 4] {
    if x < 0 || y < 0 || x >= size || y >= size {
        return [0.0; 4];
    }
    let idx = ((y as usize) * (size as usize) + (x as usize)) * 4;
    let p = &sprite.pixels[idx..idx + 4];
    [p[0] as f32, p[1] as f32, p[2] as f32, p[3] as f32]
}

#[inline]
fn sample_bilinear(sprite: &Sprite, size: i32, ix: i32, iy: i32, fx: f32, fy: f32) -> [f32; 4] {
    let p00 = fetch_pixel(sprite, size, ix, iy);
    let p10 = fetch_pixel(sprite, size, ix + 1, iy);
    let p01 = fetch_pixel(sprite, size, ix, iy + 1);
    let p11 = fetch_pixel(sprite, size, ix + 1, iy + 1);

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    [
        p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11,
        p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11,
        p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11,
        p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11,
    ]
}

#[inline]
fn blend_premul_src_over(dst: &mut [u8], sb: f32, sg: f32, sr: f32, sa: f32) {
    let inv_sa = (1.0 - sa / 255.0).clamp(0.0, 1.0);
    let out_a = (sa + (dst[3] as f32) * inv_sa).clamp(0.0, 255.0);
    let a_u8 = (out_a + 0.5).min(255.0) as u8;
    let cap = a_u8 as f32;

    let out_b = (sb + (dst[0] as f32) * inv_sa).clamp(0.0, cap);
    let out_g = (sg + (dst[1] as f32) * inv_sa).clamp(0.0, cap);
    let out_r = (sr + (dst[2] as f32) * inv_sa).clamp(0.0, cap);

    dst[0] = (out_b + 0.5).min(cap) as u8;
    dst[1] = (out_g + 0.5).min(cap) as u8;
    dst[2] = (out_r + 0.5).min(cap) as u8;
    dst[3] = a_u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snow_scene_premultiplied_alpha_and_breeze_invariants() {
        for light in [true, false] {
            let mut scene = SnowScene::new(960, 48, 1.5, SnowDensity::Classic, light, 2026);
            scene.flakes[0].x = 400.0;
            scene.flakes[0].y = 24.0;
            scene.flakes[0].breeze_vx = 0.0;

            let cursor = CursorSample {
                local_x: 385.0,
                local_y: 24.0,
                vx: 360.0,
                vy: 0.0,
                active: true,
            };
            scene.update(1.0 / 60.0, cursor, true);
            assert!(scene.flakes[0].breeze_vx > 1.0);

            let mut buf = vec![0u8; 960 * 48 * 4];
            scene.render(&mut buf, true);
            let mut lit = 0usize;
            for px in buf.as_chunks::<4>().0 {
                assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
                if px[3] > 0 {
                    lit += 1;
                }
            }
            assert!(lit > 1500, "expected visible pixels, got {lit}");
        }
    }
}
