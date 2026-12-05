#![cfg_attr(not(test), windows_subsystem = "windows")]

mod classifier;
mod control_wnd;
mod fence_wnd;
mod icon_cache;
mod json;
mod model;
mod renderer;
mod spotlight_wnd;
mod taskbar_btn;
mod taskbar_snow;
mod win_api;

use crate::classifier::{
    build_auto_layout_fences, scan_desktop_entries, scan_fence_container_directory,
    scan_loose_desktop_files,
};
use crate::control_wnd::{
    attach_guard_keep_event_to_control, attach_watchers_to_control, create_control_and_tray_window,
    refresh_control_autorun_state, set_control_banner_message, sync_tray_icon_visibility,
    CONTROL_WND_CLASS,
};
use crate::fence_wnd::init_desktop_engine;
use crate::json::JsonVal;
use crate::model::AppConfig;
use crate::renderer::GdiplusSession;
use crate::taskbar_btn::create_taskbar_peek_button;
use crate::win_api::*;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::Path;
use std::ptr::null;

const SINGLE_INSTANCE_MUTEX: &str = "Local\\AntigravityPrismFenceSingleInstanceMutex";
const ERROR_ALREADY_EXISTS: u32 = 183;

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = env::args().skip(1).collect();

    // 0. 独立强杀恢复守卫模式 (--crash-guard <h_parent> <h_keep> <h_ready>)：
    //    在 OLE 初始化前优先分派，保证守卫进程必定完成就绪握手且内部按需独立初始化 COM
    if let Some(pos) = args.iter().position(|a| a == "--crash-guard") {
        if let (Some(hp), Some(hk), Some(hr)) = (
            args.get(pos + 1).and_then(|s| s.parse::<usize>().ok()),
            args.get(pos + 2).and_then(|s| s.parse::<usize>().ok()),
            args.get(pos + 3).and_then(|s| s.parse::<usize>().ok()),
        ) {
            run_crash_guard_worker(hp, hk, hr);
        }
        return;
    }

    let Ok(_ole_guard) = OleApartmentGuard::init() else {
        return;
    };

    // 1. 平滑热替换退出已有实例 (--quit / --quit-for-update) 或触发无黑框实机 UI 截图导出 (--capture-ui)
    if args.iter().any(|a| a == "--capture-ui") {
        unsafe {
            let cls = to_wide(CONTROL_WND_CLASS);
            let existing = FindWindowW(cls.as_ptr(), null());
            if existing != 0 {
                let _ = PostMessageW(existing, WM_APP_CAPTURE_UI, 0, 0);
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--quit-for-update") {
        if !send_quit_and_wait_existing_exit(WM_APP_QUIT_KEEP_CONTAINERS, 5000) {
            std::process::exit(1);
        }
        return;
    }

    if args.iter().any(|a| a == "--quit") {
        if !send_quit_and_wait_existing_exit(WM_APP_GRACEFUL_QUIT, 5000) {
            std::process::exit(1);
        }
        return;
    }

    // 2. 无侵入自检报告导出 (--dump-status <file.json>)
    if let Some(pos) = args.iter().position(|a| a == "--dump-status") {
        if let Some(out_path) = args.get(pos + 1) {
            dump_diagnostic_status(Path::new(out_path));
        }
        return;
    }

    // 3. 严格单实例互斥锁检查（含空句柄校验）
    let wmutex = to_wide(SINGLE_INSTANCE_MUTEX);
    let hmutex = unsafe { CreateMutexW(null(), 1, wmutex.as_ptr()) };
    if hmutex == 0 {
        return;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            let cls = to_wide(CONTROL_WND_CLASS);
            let existing = FindWindowW(cls.as_ptr(), null());
            if existing != 0 {
                let _ = PostMessageW(existing, WM_APP_SHOW_CONTROL, 0, 0);
            }
            let _ = CloseHandle(hmutex);
        }
        return;
    }

    // 注册 Windows 系统级异常重启守护（当遭遇系统更新重启或意外异常终止时由系统自动在桌面重新拉起常驻）
    unsafe {
        let wrestart = to_wide("--silent");
        let _ = RegisterApplicationRestart(wrestart.as_ptr(), 0);
    }

    // 默认静默融入桌面（直接接管整理桌面图标而不弹大窗遮挡壁纸）；传 --control 或再次运行单实例时打开控制中心
    let show_panel = args.iter().any(|a| a == "--control" || a == "--show-control");

    // 4. 启动 GDI+ 渲染管线、控制中心、独立恢复守卫与桌面栅栏引擎
    if let Ok(_gdip) = GdiplusSession::init() {
        if let Ok(ctrl_hwnd) = create_control_and_tray_window(show_panel) {
            let mut guard_warn = None;
            let guard_ready = match spawn_crash_restore_guard() {
                Ok(keep_ev) => {
                    attach_guard_keep_event_to_control(keep_ev);
                    true
                }
                Err(e) => {
                    guard_warn = Some(format!("强杀恢复守卫未就绪，本次启动暂不自动迁入新图标 ({})", e));
                    false
                }
            };
            let startup_warn = init_desktop_engine(ctrl_hwnd, guard_ready);
            unsafe {
                sync_tray_icon_visibility(ctrl_hwnd);
            }
            refresh_control_autorun_state();
            let _ = create_taskbar_peek_button(ctrl_hwnd);
            if let Some(warn) = startup_warn.or(guard_warn) {
                set_control_banner_message(warn);
            }

            let (user_desk, pub_desk) = get_known_desktop_dirs();
            let containers_root = get_containers_root_dir();
            let mut watchers = Vec::new();
            if containers_root.is_absolute() && containers_root.is_dir() {
                if let Some(wc) = DirectoryWatcherGuard::spawn(containers_root, ctrl_hwnd, true) {
                    watchers.push(wc);
                }
            }
            if user_desk.is_absolute() && user_desk.is_dir() {
                if let Some(w1) = DirectoryWatcherGuard::spawn(user_desk, ctrl_hwnd, false) {
                    watchers.push(w1);
                }
            }
            if let Some(pd) = pub_desk.filter(|p| p.is_absolute() && p.is_dir()) {
                if let Some(w2) = DirectoryWatcherGuard::spawn(pd, ctrl_hwnd, false) {
                    watchers.push(w2);
                }
            }
            attach_watchers_to_control(watchers);

            unsafe {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
            }
        }
    }

    unsafe {
        let _ = CloseHandle(hmutex);
    }
}

/// 向运行中的主实例发送退出指令并同步等待其真正释放单实例互斥锁（确保热更新覆盖与脚本调用零竞态）
fn send_quit_and_wait_existing_exit(quit_msg: u32, timeout_ms: u32) -> bool {
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_ABANDONED: u32 = 0x0000_0080;
    unsafe {
        let cls = to_wide(CONTROL_WND_CLASS);
        let existing = FindWindowW(cls.as_ptr(), null());
        if existing == 0 {
            return true;
        }
        if PostMessageW(existing, quit_msg, 0, 0) == 0 {
            return false;
        }
        let wmutex = to_wide(SINGLE_INSTANCE_MUTEX);
        let hm = CreateMutexW(null(), 0, wmutex.as_ptr());
        if hm != 0 {
            let rc = WaitForSingleObject(hm, timeout_ms);
            if rc == WAIT_OBJECT_0 || rc == WAIT_ABANDONED {
                let _ = ReleaseMutex(hm);
                let _ = CloseHandle(hm);
                return true;
            }
            let _ = CloseHandle(hm);
            return false;
        }
        let loops = (timeout_ms / 25).max(1);
        for _ in 0..loops {
            if FindWindowW(cls.as_ptr(), null()) == 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        FindWindowW(cls.as_ptr(), null()) == 0
    }
}

fn dump_diagnostic_status(out_file: &Path) {
    let monitors = enumerate_monitors();
    let entries = scan_desktop_entries();
    let loose_files = scan_loose_desktop_files();
    let container_total: usize = list_existing_container_dirs()
        .into_iter()
        .map(|(cid, _)| scan_fence_container_directory(cid).len())
        .sum();
    let (mut cfg, warn) = AppConfig::load_safe();
    if cfg.fences.is_empty() {
        cfg.fences = build_auto_layout_fences(&monitors, &entries, &[]);
    }

    let mut root = BTreeMap::new();
    root.insert("monitor_count".into(), JsonVal::Num(monitors.len() as f64));
    root.insert(
        "desktop_entry_count".into(),
        JsonVal::Num(entries.len() as f64),
    );
    root.insert(
        "loose_desktop_file_count".into(),
        JsonVal::Num(loose_files.len() as f64),
    );
    root.insert(
        "container_item_count".into(),
        JsonVal::Num(container_total as f64),
    );
    root.insert(
        "fence_count".into(),
        JsonVal::Num(cfg.fences.len() as f64),
    );
    root.insert(
        "working_set_mb".into(),
        JsonVal::Num(current_working_set_mb()),
    );
    if let Some(w) = warn {
        root.insert("warning".into(), JsonVal::Str(w));
    }
    root.insert(
        "monitors".into(),
        JsonVal::Arr(
            monitors
                .iter()
                .map(|m| {
                    let mut mo = BTreeMap::new();
                    mo.insert("device".into(), JsonVal::Str(m.device.clone()));
                    mo.insert("w".into(), JsonVal::Num(m.w as f64));
                    mo.insert("h".into(), JsonVal::Num(m.h as f64));
                    mo.insert("dpi".into(), JsonVal::Num(m.dpi as f64));
                    mo.insert("primary".into(), JsonVal::Bool(m.is_primary));
                    JsonVal::Obj(mo)
                })
                .collect(),
        ),
    );
    if let Some(chain) = find_verified_desktop_chain() {
        root.insert(
            "explorer_pid".into(),
            JsonVal::Num(chain.explorer_pid as f64),
        );
        root.insert(
            "desktop_host_hwnd".into(),
            JsonVal::Str(chain.host_hwnd.to_string()),
        );
        root.insert(
            "defview_visible".into(),
            JsonVal::Bool(is_listview_style_visible(chain.defview_hwnd)),
        );
        root.insert(
            "native_listview_visible".into(),
            JsonVal::Bool(is_listview_style_visible(chain.listview_hwnd)),
        );
    }

    let mut live_fence_cnt = 0usize;
    unsafe {
        let cls = to_wide(crate::fence_wnd::FENCE_WND_CLASS);
        let mut cur = FindWindowExW(0, 0, cls.as_ptr(), null());
        while cur != 0 && live_fence_cnt < 512 {
            if IsWindowVisible(cur) != 0 {
                live_fence_cnt += 1;
            }
            cur = FindWindowExW(0, cur, cls.as_ptr(), null());
        }
    }
    root.insert(
        "live_visible_fence_windows".into(),
        JsonVal::Num(live_fence_cnt as f64),
    );
    root.insert("config".into(), cfg.to_json());
    let _ = fs::write(out_file, JsonVal::Obj(root).to_string_pretty());
}
