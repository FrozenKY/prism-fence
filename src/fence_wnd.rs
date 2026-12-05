// src/fence_wnd.rs — 零重入锁绘制、门户沙箱、防漂移拖拽与桌面栅栏交互状态机
use crate::classifier::{
    apply_display_topology_transition, build_auto_layout_fences, capture_current_layout_profile,
    clamp_fence_to_monitors, make_stable_key_id, relayout_all_fences_aligned_for_current_monitors,
    scan_desktop_entries, scan_fence_container_directory, scan_loose_desktop_files,
    scan_portal_directory, try_find_monitor_for_fence, TopologySwitchKind,
};
use crate::control_wnd::{WM_APP_DISPLAY_TOPOLOGY_DIRTY, WM_APP_SYNC_TRAY_ICON};
use crate::model::{
    clamp_portal_subpath, is_portal_at_root, lock_portal_write_dir, next_accent_color,
    resolve_portal_entry_for_mutation, resolve_portal_entry_for_open,
    resolve_verified_portal_item, AppConfig, DesktopEntry, FenceGroup, FenceKind, IconScaleMode,
    SortMode, SystemIconKind,
};
use crate::renderer::*;
use crate::spotlight_wnd::{prompt_text_modal, toggle_or_show_spotlight, SearchCandidate};
use crate::win_api::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Once;
use std::time::{Duration, Instant};

pub fn is_taskbar_btn_enabled() -> bool {
    ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.config.show_taskbar_btn))
            .unwrap_or(true)
    })
}

pub const FENCE_WND_CLASS: &str = "PrismFenceCardWnd";
const GHOST_WND_CLASS: &str = "PrismFenceDragGhostWnd";

const TIMER_ROLL_HOVER_GUARD: usize = 2001;
const TIMER_FLASH_CLEAR: usize = 2002;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone)]
enum ActiveGesture {
    None,
    MovingCard {
        owner_hwnd: HWND,
        start_cursor: POINT,
        orig_x: i32,
        orig_y: i32,
    },
    ResizingCard {
        owner_hwnd: HWND,
        edge: ResizeEdge,
        start_cursor: POINT,
        orig_rc: RECT,
    },
    PendingItemDrag {
        owner_hwnd: HWND,
        item_key_id: String,
        start_cursor: POINT,
        collapse_to_single_on_click: bool,
        modifier_click: bool,
    },
    DraggingItem {
        owner_hwnd: HWND,
        src_fence_id: u32,
        lead_entry: DesktopEntry,
        entries: Vec<DesktopEntry>,
        preview_target: Option<(u32, usize)>,
    },
    MarqueeSelecting {
        owner_hwnd: HWND,
        fence_id: u32,
        start_cx: i32,
        start_content_y: i32,
        ctrl_toggle: bool,
        shift_add: bool,
        base_selected: HashSet<String>,
    },
}

impl ActiveGesture {
    fn owner_hwnd(&self) -> HWND {
        match self {
            Self::None => 0,
            Self::MovingCard { owner_hwnd, .. }
            | Self::ResizingCard { owner_hwnd, .. }
            | Self::PendingItemDrag { owner_hwnd, .. }
            | Self::DraggingItem { owner_hwnd, .. }
            | Self::MarqueeSelecting { owner_hwnd, .. } => *owner_hwnd,
        }
    }
}

pub struct FenceRuntime {
    pub hwnd: HWND,
    pub dpi: u32,
    pub items: Vec<DesktopEntry>,
    pub portal_missing: bool,
    pub scroll_y: i32,
    pub hover_expanded: bool,
    pub hovered_item: Option<usize>,
    pub selected_keys: HashSet<String>,
    pub anchor_item_key: Option<String>,
    pub marquee_rect: Option<RECT>,
    pub pressed_item_key: Option<String>,
    pub pressed_header_btn: Option<HeaderBtn>,
    pub last_click_key: Option<(String, Instant)>,
    pub hovered_header_btn: Option<HeaderBtn>,
    pub drop_slot: Option<usize>,
    pub flash_highlight: bool,
    pub tracking_leave: bool,
    pub last_present_ok: bool,
}

pub struct SharedDesktopEngine {
    pub config: AppConfig,
    /// 记录由本程序实例确认隐藏的 `(explorer_pid, listview_hwnd)`，跨 Explorer 重启不串用
    pub native_takeover: Option<(u32, HWND)>,
    pub desktop_entries: Vec<DesktopEntry>,
    pub runtimes: HashMap<u32, FenceRuntime>,
    pub hwnd_to_id: HashMap<HWND, u32>,
    pub ghost_hwnd: HWND,
    pub control_notify_hwnd: HWND,
    /// 当用户点击任务栏「浮出栅栏」按钮时，记录置顶悬浮截止时刻（纯运行时状态，绝不篡改持久化 `all_fences_hidden`）
    pub peek_topmost_until: Option<Instant>,
    gesture: ActiveGesture,
}

thread_local! {
    pub static ENGINE: RefCell<Option<SharedDesktopEngine>> = const { RefCell::new(None) };
    /// 独立于 `ENGINE` 借用的延迟 DPI 变更队列，防止重入期间 `WM_DPICHANGED` 丢失载荷
    static DEFERRED_DPI_QUEUE: RefCell<HashMap<HWND, (u32, RECT)>> = RefCell::new(HashMap::new());
    /// 独立于 `ENGINE` 借用的异步 OLE 拖放载荷队列（避免在 COM `Drop` 回调栈内重入或阻塞 Explorer）
    static PENDING_OLE_DROPS: RefCell<HashMap<HWND, Vec<ExternalDropPayload>>> =
        RefCell::new(HashMap::new());
    /// 内部 Z 序锚定同步重入深度计数器（大于 0 时允许 `WM_WINDOWPOSCHANGING` 放行我方精准锚定调整）
    static INTERNAL_Z_SYNC_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

struct InternalZSyncGuard;
impl InternalZSyncGuard {
    fn enter() -> Self {
        INTERNAL_Z_SYNC_DEPTH.with(|d| d.set(d.get().saturating_add(1)));
        Self
    }
}
impl Drop for InternalZSyncGuard {
    fn drop(&mut self) {
        INTERNAL_Z_SYNC_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

fn is_internal_z_sync_active() -> bool {
    INTERNAL_Z_SYNC_DEPTH.with(|d| d.get() > 0)
}

#[derive(Clone, Copy, Debug)]
struct ZOrderNode {
    hwnd: HWND,
    is_fence: bool,
    is_topmost: bool,
    is_visible_normal_app: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DesktopZPlan {
    needs_reorder: bool,
    has_stray_topmost_fence: bool,
    insert_after: HWND,
    desk_found: bool,
}

/// 纯函数分析当前顶层窗口 Z 序快照，计算是否需要将栅栏重新锚定到桌面宿主 `desk_host` 正上方：
/// - 若任意栅栏在非置顶常态下仍残留 `WS_EX_TOPMOST` -> 立即标记需降级重排；
/// - 当点击右下角「显示桌面」或按 `Win+D` 时，`desk_host` 被抬升到普通软件之上，栅栏落到 `desk_host` 下方 -> 立即提至 `desk_host` 正上方（`HWND_TOP` 或紧挨其上的锚点）；
/// - 当切回普通软件时，`desk_host` 沉回底层、普通软件夹在栅栏与 `desk_host` 之间 -> 立即将栅栏锚定回普通软件下方、`desk_host` 正上方；
/// - 已经处于正确位置时返回 `needs_reorder = false`，零重排、零闪烁。
fn plan_desktop_z_reconcile(snapshot: &[ZOrderNode], desk_host: HWND) -> DesktopZPlan {
    let mut seen_desk = false;
    let mut seen_fence_before_desk = false;
    let mut any_fence_after_desk = false;
    let mut has_stray_topmost_fence = false;
    let mut visible_app_between_fence_and_desk = false;
    let mut anchor_above_desk: HWND = HWND_TOP;

    for node in snapshot {
        if desk_host != 0 && node.hwnd == desk_host {
            seen_desk = true;
            continue;
        }
        if node.is_fence {
            if node.is_topmost {
                has_stray_topmost_fence = true;
            }
            if seen_desk {
                any_fence_after_desk = true;
            } else {
                seen_fence_before_desk = true;
            }
            continue;
        }
        if !seen_desk && !node.is_topmost {
            anchor_above_desk = node.hwnd;
            if seen_fence_before_desk && node.is_visible_normal_app {
                visible_app_between_fence_and_desk = true;
            }
        }
    }

    let needs_reorder = if seen_desk {
        has_stray_topmost_fence || any_fence_after_desk || visible_app_between_fence_and_desk
    } else {
        has_stray_topmost_fence
    };
    DesktopZPlan {
        needs_reorder,
        has_stray_topmost_fence,
        insert_after: anchor_above_desk,
        desk_found: seen_desk,
    }
}

/// 将全部可见栅栏精准锚定在当前桌面宿主窗口 (`Progman` / 带 `SHELLDLL_DefView` 的 `WorkerW`) 的正上方：
/// - 正常办公态：始终停留在所有普通应用窗口之下、壁纸之上；
/// - 点击右下角「显示桌面」或按 `Win+D` 时：随桌面宿主同步呈现在桌面上方，不再被壁纸盖住消失！
pub fn reconcile_fence_z_order_with_desktop(force: bool) {
    const GWL_EXSTYLE: i32 = -20;

    let mut fence_hwnds: Vec<HWND> = Vec::new();
    let mut ghost_hwnd: HWND = 0;
    let mut should_show = false;
    let mut peek_topmost = false;

    ENGINE.with(|cell| {
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                should_show = are_fences_effectively_visible(eng);
                peek_topmost = eng
                    .peek_topmost_until
                    .map(|dl| Instant::now() < dl)
                    .unwrap_or(false);
                ghost_hwnd = eng.ghost_hwnd;
                for f in &eng.config.fences {
                    if let Some(rt) = eng.runtimes.get(&f.id) {
                        if rt.hwnd != 0 {
                            fence_hwnds.push(rt.hwnd);
                        }
                    }
                }
            }
        }
    });

    if !should_show || peek_topmost || fence_hwnds.is_empty() {
        return;
    }

    let fence_set: HashSet<HWND> = fence_hwnds.iter().copied().collect();
    let desk_host = find_desktop_host_hwnd();

    unsafe {
        let mut any_hidden_or_iconic = false;
        for &hw in &fence_hwnds {
            if IsWindowVisible(hw) == 0 || IsIconic(hw) != 0 {
                any_hidden_or_iconic = true;
                break;
            }
        }

        let mut snapshot: Vec<ZOrderNode> = Vec::with_capacity(256);
        let mut cur = GetTopWindow(0);
        let mut steps = 0usize;
        while cur != 0 && steps < 4096 {
            steps += 1;
            if cur == ghost_hwnd {
                cur = GetWindow(cur, GW_HWNDNEXT);
                continue;
            }
            let is_fence = fence_set.contains(&cur);
            let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
            let is_topmost = (ex & WS_EX_TOPMOST) != 0;
            let is_visible_normal_app = if is_fence || is_topmost || cur == desk_host {
                false
            } else if IsWindowVisible(cur) != 0
                && IsIconic(cur) == 0
                && (ex & WS_EX_TRANSPARENT) == 0
                && !is_window_dwm_cloaked(cur)
            {
                let mut rc = RECT::default();
                GetWindowRect(cur, &mut rc) != 0 && rc.width() > 4 && rc.height() > 4
            } else {
                false
            };

            snapshot.push(ZOrderNode {
                hwnd: cur,
                is_fence,
                is_topmost,
                is_visible_normal_app,
            });
            cur = GetWindow(cur, GW_HWNDNEXT);
        }

        let plan = plan_desktop_z_reconcile(&snapshot, desk_host);
        if !force && !any_hidden_or_iconic && !plan.needs_reorder {
            return;
        }

        let _z_guard = InternalZSyncGuard::enter();

        // 若检测到任何栅栏在常态下残留 WS_EX_TOPMOST（例如临时置顶退出遗留），先显式降级退出置顶带
        if plan.has_stray_topmost_fence {
            for &hw in &fence_hwnds {
                let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_TOPMOST) != 0 {
                    let _ = SetWindowPos(
                        hw,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }

        // 若此刻找不到可信桌面宿主（如 Explorer 重启瞬间），仅恢复最小化/隐藏与降级置顶，绝不盲目打回 HWND_BOTTOM
        if !plan.desk_found {
            for &hw in &fence_hwnds {
                if IsIconic(hw) != 0 || IsWindowVisible(hw) == 0 {
                    let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
                }
            }
            return;
        }

        let mut cur_after = plan.insert_after;
        for &hw in &fence_hwnds {
            if IsIconic(hw) != 0 || IsWindowVisible(hw) == 0 {
                let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
            }
            let mut ok = SetWindowPos(
                hw,
                cur_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            );
            if ok == 0 && cur_after != HWND_TOP {
                // 若首选锚点刚好失效，当场尝试回到桌面层顶部或底部；仅定位成功才更新下一窗口的锚点
                let fallback = if plan.insert_after == HWND_TOP {
                    HWND_TOP
                } else {
                    HWND_BOTTOM
                };
                ok = SetWindowPos(
                    hw,
                    fallback,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            }
            if ok != 0 {
                cur_after = hw;
            }
        }
    }
}

/// 同步配置中已收纳进普通栅栏的五大系统图标到注册表显隐状态（启动或一键恢复时调用）：
/// - 恢复写入失败时保留在 `hidden_system_icons_by_us` 中以便下次重试；
/// - 隐藏写入失败时绝不误记为由本程序隐藏。
fn sync_managed_system_icons_hidden_state(cfg: &mut AppConfig) {
    let mut in_fences: HashSet<SystemIconKind> = HashSet::new();
    for f in &cfg.fences {
        if !f.kind.is_portal() {
            for s in &f.system_icons {
                if let Some(k) = SystemIconKind::from_clsid_or_key(s) {
                    in_fences.insert(k);
                }
            }
        }
    }

    let mut changed = false;
    let mut next_hidden: Vec<String> = Vec::new();
    let push_unique = |list: &mut Vec<String>, val: String| {
        if !list.iter().any(|x| x.eq_ignore_ascii_case(&val)) {
            list.push(val);
        }
    };

    // 1. 恢复曾经由我们隐藏但已不再位于任何栅栏里的系统图标（恢复失败则保留在表内待重试）
    for s in &cfg.hidden_system_icons_by_us {
        if let Some(k) = SystemIconKind::from_clsid_or_key(s) {
            let lower = k.clsid_braced_lower().to_string();
            if !in_fences.contains(&k) {
                if set_system_icon_hidden_in_reg(k.clsid_braced_upper(), false) {
                    changed = true;
                } else {
                    push_unique(&mut next_hidden, lower);
                }
            }
        }
    }

    // 2. 隐藏当前位于栅栏内的系统图标（仅当注册表写入实际成功，或原已登记为本程序隐藏时才记入表内）
    for k in SystemIconKind::ALL {
        if in_fences.contains(&k) {
            let lower = k.clsid_braced_lower().to_string();
            let already_tracked = cfg
                .hidden_system_icons_by_us
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&lower));
            if !is_system_icon_hidden_in_reg(k.clsid_braced_lower()) {
                if set_system_icon_hidden_in_reg(k.clsid_braced_upper(), true) {
                    changed = true;
                    push_unique(&mut next_hidden, lower);
                }
            } else if already_tracked {
                push_unique(&mut next_hidden, lower);
            }
        }
    }

    cfg.hidden_system_icons_by_us = next_hidden;
    if changed {
        refresh_native_desktop_view();
    }
}

/// 将确由本程序隐藏的系统虚拟图标归还原生桌面（严格只恢复 `hidden_system_icons_by_us` 记录项，
/// 恢复失败项予以保留以供后续重试，绝不改动用户原生隐藏配置）；`clear_from_fences=true` 时同步清空栅栏收录
fn restore_managed_system_icons_to_desktop(cfg: &mut AppConfig, clear_from_fences: bool) -> usize {
    let mut remaining_hidden: Vec<String> = Vec::new();
    let mut restored_cnt = 0usize;

    for s in &cfg.hidden_system_icons_by_us {
        if let Some(k) = SystemIconKind::from_clsid_or_key(s) {
            if set_system_icon_hidden_in_reg(k.clsid_braced_upper(), false) {
                restored_cnt += 1;
            } else {
                let lower = k.clsid_braced_lower().to_string();
                if !remaining_hidden
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&lower))
                {
                    remaining_hidden.push(lower);
                }
            }
        }
    }
    cfg.hidden_system_icons_by_us = remaining_hidden;

    if clear_from_fences {
        let mut sys_keys: HashSet<String> = HashSet::new();
        for f in &mut cfg.fences {
            for s in f.system_icons.drain(..) {
                if let Some(k) = SystemIconKind::from_clsid_or_key(&s) {
                    sys_keys.insert(k.key_id());
                }
            }
        }
        for sk in &sys_keys {
            cfg.manual_assignments.remove(sk);
            cfg.pinned_items.remove(sk);
            for f in &mut cfg.fences {
                f.custom_order.retain(|k| k != sk);
            }
        }
    }

    if restored_cnt > 0 {
        refresh_native_desktop_view();
    }
    restored_cnt
}

fn are_fences_effectively_visible(eng: &SharedDesktopEngine) -> bool {
    let peek_active = eng
        .peek_topmost_until
        .map(|dl| Instant::now() < dl)
        .unwrap_or(false);
    !eng.config.all_fences_hidden || peek_active
}

static REGISTER_FENCE_CLASS: Once = Once::new();

fn ensure_fence_classes_registered() {
    REGISTER_FENCE_CLASS.call_once(|| unsafe {
        let hinst = GetModuleHandleW(null());
        let cursor = LoadCursorW(0, std::ptr::without_provenance(IDC_ARROW));

        let cls = to_wide(FENCE_WND_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(fence_wnd_proc),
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

        let gcls = to_wide(GHOST_WND_CLASS);
        let gwc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: 0,
            hCursor: cursor,
            hbrBackground: 0,
            lpszMenuName: null(),
            lpszClassName: gcls.as_ptr(),
            hIconSm: 0,
        };
        let _ = RegisterClassExW(&gwc);
    });
}

pub fn init_desktop_engine(control_notify_hwnd: HWND, guard_ready: bool) -> Option<String> {
    ensure_fence_classes_registered();
    // 先获取跨进程容器仓写锁完成与上一代崩溃守卫的同步交接，再加载最新 config.json！
    let ops_lock = ContainerOpsLockGuard::acquire(12_000).ok();

    let monitors = enumerate_monitors();
    let mut entries = scan_desktop_entries();
    let (mut config, startup_warning) = AppConfig::load_safe();

    if config.fences.is_empty() {
        let loose = scan_loose_desktop_files();
        let seed = if loose.is_empty() { &entries } else { &loose };
        config.fences = build_auto_layout_fences(&monitors, seed, &[]);
        capture_current_layout_profile(&mut config, &monitors, false);
    } else {
        let _ = ensure_at_least_one_normal_fence(&mut config, &monitors);
        let init_counts = estimate_fence_item_counts_from_entries(&config, &entries);
        let _ = apply_display_topology_transition(&mut config, &monitors, &init_counts, true);
    }

    // v3 物理容器仓模式：确保启动时若未开启隐藏原生图标，立即恢复此前可能被旧版隐藏的原生桌面图标层
    if !config.hide_native_icons {
        if let Some(chain) = find_verified_desktop_chain() {
            if !is_listview_style_visible(chain.listview_hwnd) {
                let _ = set_verified_listview_visible(chain, true);
            }
        }
        let _ = save_takeover_state_file(None);
    }

    // 默认启用登录 Windows 系统常驻自启（仅在正常配置模式下初始化）
    if startup_warning.is_none() && !config.save_blocked {
        if !config.autorun_initialized {
            let _ = set_autorun_enabled(true);
            config.autorun_initialized = true;
        } else if is_autorun_enabled() {
            let _ = set_autorun_enabled(true);
        }
    }

    // 安全门控：仅当跨进程锁已持有、强杀恢复守卫已握手就绪、且配置文件完好无损时，才允许自动搬运收纳与归并容器！
    if ops_lock.is_some() && guard_ready && startup_warning.is_none() && !config.save_blocked {
        if !config.containers_migrated_v3 || config.evacuated_on_exit {
            let (_, skipped) = absorb_loose_desktop_icons_into_cfg(&mut config);
            config.containers_migrated_v3 = true;
            if skipped == 0 {
                config.evacuated_on_exit = false;
            }
        }
        reconcile_orphan_containers(&mut config);
        sync_managed_system_icons_hidden_state(&mut config);
        let _ = config.save_atomic();
    }
    drop(ops_lock);
    entries = scan_desktop_entries();

    // 启动时先检查是否存在上次异常退出遗留且与当前 Explorer 实例完全匹配的隐藏记录
    let inherited_takeover = find_verified_desktop_chain().and_then(|chain| {
        if config.hide_native_icons && load_matching_takeover_state(chain) {
            Some((chain.explorer_pid, chain.listview_hwnd))
        } else {
            None
        }
    });

    let ghost_hwnd = unsafe {
        let hinst = GetModuleHandleW(null());
        let gcls = to_wide(GHOST_WND_CLASS);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            gcls.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            64,
            64,
            0,
            0,
            hinst,
            null_mut(),
        )
    };

    ENGINE.with(|cell| {
        *cell.borrow_mut() = Some(SharedDesktopEngine {
            config,
            native_takeover: inherited_takeover,
            desktop_entries: entries,
            runtimes: HashMap::new(),
            hwnd_to_id: HashMap::new(),
            ghost_hwnd,
            control_notify_hwnd,
            peek_topmost_until: None,
            gesture: ActiveGesture::None,
        });
    });

    // 先创建栅栏窗口并确认首帧 UpdateLayeredWindow 提交成功，随后才执行原生桌面图标隐藏（若首帧失败则自动回滚恢复）
    let fences_ready = sync_windows_and_items_and_repaint(true);
    let _ = reconcile_native_icons_with_engine(fences_ready, false);
    let snow_cfg = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.config.taskbar_snow.clone()))
            .unwrap_or_default()
    });
    crate::taskbar_snow::start_or_update(&snow_cfg);
    startup_warning
}

fn estimate_fence_item_counts_from_entries(
    cfg: &AppConfig,
    entries: &[DesktopEntry],
) -> HashMap<u32, usize> {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for f in &cfg.fences {
        if !f.system_icons.is_empty() {
            *counts.entry(f.id).or_insert(0) += f.system_icons.len();
        }
    }
    for e in entries {
        if let Some(cid) = extract_fence_id_from_container_key(&e.key_id) {
            *counts.entry(cid).or_insert(0) += 1;
        } else if let Some(&mid) = cfg.manual_assignments.get(&e.key_id) {
            *counts.entry(mid).or_insert(0) += 1;
        }
    }
    counts
}

/// 响应系统显示器热插拔 / 主屏切换 / 工作区变更（由控制窗口防抖调用）：
/// - 接回副屏或切回原主屏：毫秒级自动精准复位原布局；
/// - 仅切换主屏且物理屏未拔：各物理屏栅栏按相对坐标原位跟随，绝不乱飞挤进主屏；
/// - 拔掉副屏进入新屏幕组合：自动重新设计一版完全在存活屏幕内、左右齐边、顶底齐平、零重叠的新布局并存档。
pub fn handle_display_topology_changed() -> Option<String> {
    cancel_active_gesture_for(None);
    let monitors = enumerate_monitors();

    let (switch_kind, had_geom_change, fence_count) = ENGINE.with(|cell| {
        let Ok(mut b) = cell.try_borrow_mut() else {
            return (TopologySwitchKind::AlreadyActive, false, 0usize);
        };
        let Some(eng) = b.as_mut() else {
            return (TopologySwitchKind::AlreadyActive, false, 0usize);
        };

        let before: Vec<(u32, i32, i32, i32, i32, bool)> = eng
            .config
            .fences
            .iter()
            .map(|f| (f.id, f.x, f.y, f.w, f.h, f.rolled_up))
            .collect();

        let mut item_counts: HashMap<u32, usize> = HashMap::with_capacity(eng.config.fences.len());
        for f in &eng.config.fences {
            let cnt = eng
                .runtimes
                .get(&f.id)
                .map(|rt| rt.items.len())
                .unwrap_or_else(|| {
                    f.custom_order
                        .len()
                        .max(f.system_icons.len())
                        .max(3)
                });
            item_counts.insert(f.id, cnt);
        }

        let kind = apply_display_topology_transition(
            &mut eng.config,
            &monitors,
            &item_counts,
            false,
        );

        let mut changed = !matches!(kind, TopologySwitchKind::AlreadyActive);
        if !changed {
            for (f, prev) in eng.config.fences.iter().zip(before.iter()) {
                if (f.id, f.x, f.y, f.w, f.h, f.rolled_up) != *prev {
                    changed = true;
                    break;
                }
            }
        }

        // 同步刷新所有已创建栅栏窗口的目标屏幕 DPI，避免跨 DPI 屏切换/复位时出现首帧比例错位
        for f in &eng.config.fences {
            let target_dpi = try_find_monitor_for_fence(f, &monitors)
                .map(|m| m.dpi.max(96))
                .unwrap_or(96);
            if let Some(rt) = eng.runtimes.get_mut(&f.id) {
                if rt.dpi != target_dpi {
                    rt.dpi = target_dpi;
                    changed = true;
                }
            }
        }

        if changed && !eng.config.save_blocked {
            let _ = eng.config.save_atomic();
        }
        (kind, changed, eng.config.fences.len())
    });

    crate::taskbar_btn::sync_taskbar_peek_button_after_display_change();
    if !had_geom_change {
        return None;
    }

    let _ = sync_windows_and_items_and_repaint(true);
    let banner = match switch_kind {
        TopologySwitchKind::RestoredExactProfile(label) => {
            format!("检测到显示器切换至 {}，已自动复位原有布局", label)
        }
        TopologySwitchKind::RestoredGeometryProfile(label) => {
            format!("检测到显示器切换至 {}，已自动恢复匹配布局", label)
        }
        TopologySwitchKind::PreservedPerPhysicalMonitor(label) => {
            format!("检测到主屏/屏序变更（{}），各屏栅栏已保持原物理屏位置", label)
        }
        TopologySwitchKind::AutoAlignedNewTopology(label) => {
            format!(
                "检测到显示器切换至 {}，已自动重新排版并对齐 {} 个栅栏",
                label, fence_count
            )
        }
        TopologySwitchKind::InitializedFromExisting(label) => {
            format!("已记录当前 {} 桌面布局方案", label)
        }
        TopologySwitchKind::AlreadyActive => return None,
    };
    Some(banner)
}

/// 手动一键对齐当前连接的屏幕布局（完全保留所有图标归属、标题、排序与门户，绝不移动任何磁盘文件）
pub fn align_current_display_layout_command() -> Result<String, String> {
    cancel_active_gesture_for(None);
    let monitors = enumerate_monitors();
    let (_, _, label) = compute_display_topology_keys(&monitors);
    let mut err_opt: Option<String> = None;
    let mut count = 0usize;

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if eng.config.save_blocked {
                    err_opt = Some("当前处于原配置保护只读模式，无法保存对齐结果".to_string());
                    return;
                }
                let mut item_counts: HashMap<u32, usize> =
                    HashMap::with_capacity(eng.config.fences.len());
                for f in &eng.config.fences {
                    let cnt = eng
                        .runtimes
                        .get(&f.id)
                        .map(|rt| rt.items.len())
                        .unwrap_or(3);
                    item_counts.insert(f.id, cnt);
                }
                relayout_all_fences_aligned_for_current_monitors(
                    &mut eng.config,
                    &monitors,
                    &item_counts,
                );
                for f in &eng.config.fences {
                    let target_dpi = try_find_monitor_for_fence(f, &monitors)
                .map(|m| m.dpi.max(96))
                .unwrap_or(96);
                    if let Some(rt) = eng.runtimes.get_mut(&f.id) {
                        rt.dpi = target_dpi;
                        rt.hover_expanded = false;
                    }
                }
                count = eng.config.fences.len();
                if let Err(e) = eng.config.save_atomic() {
                    err_opt = Some(e);
                }
            } else {
                err_opt = Some("引擎尚未初始化".to_string());
            }
        }
    });

    if let Some(e) = err_opt {
        return Err(e);
    }
    let _ = sync_windows_and_items_and_repaint(true);
    notify_control_panel_refresh();
    Ok(format!(
        "已按当前 {} 重新对齐全部 {} 个栅栏（已保留全部图标与分类）",
        label, count
    ))
}

fn ensure_at_least_one_normal_fence(cfg: &mut AppConfig, monitors: &[MonitorInfo]) -> Result<(), String> {
    if cfg.fences.iter().any(|f| !f.kind.is_portal()) {
        return Ok(());
    }
    let mon = &monitors[0];
    let s = mon.scale();
    let id = cfg.next_fence_id()?;
    cfg.fences.insert(
        0,
        FenceGroup {
            id,
            title: "桌面常用与收件箱".to_string(),
            kind: FenceKind::Normal { category_id: id },
            accent_rgb: 0x38BDF8,
            x: mon.work_x + (80.0 * s).round() as i32,
            y: mon.work_y + (80.0 * s).round() as i32,
            w: (480.0 * s).round() as i32,
            h: (320.0 * s).round() as i32,
            monitor_device: mon.device.clone(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: Vec::new(),
            system_icons: Vec::new(),
        },
    );
    Ok(())
}

/// 从容器路径键（如 `...\containers\fence_26\app.lnk`）提取原所属普通栅栏 ID
fn extract_fence_id_from_container_key(container_key: &str) -> Option<u32> {
    let clean = container_key.split("#id:").next().unwrap_or(container_key);
    let clean = clean.split("#u16:").next().unwrap_or(clean);
    let par = Path::new(clean).parent()?.file_name()?.to_str()?;
    par.strip_prefix("fence_")?.parse::<u32>().ok()
}

fn pick_target_normal_fence_for_entry(cfg: &AppConfig, entry: &DesktopEntry) -> Option<u32> {
    let normal_ids: Vec<(u32, u32)> = cfg
        .fences
        .iter()
        .filter_map(|f| match f.kind {
            FenceKind::Normal { category_id } => Some((f.id, category_id)),
            _ => None,
        })
        .collect();
    if normal_ids.is_empty() {
        return None;
    }

    // 1. 优先检查精确路径归属记录
    if let Some(&fid) = cfg.manual_assignments.get(&entry.key_id) {
        if normal_ids.iter().any(|(id, _)| *id == fid) {
            return Some(fid);
        }
    }

    // 2. 检查退出/强杀撤离时记录的精确还原映射（完美支持同名冲突改名后的 `xxx (2).lnk` 原位归还）
    if let Some(orig_ckey) = cfg.evacuated_restore_map.get(&entry.key_id) {
        if let Some(&fid) = cfg.manual_assignments.get(orig_ckey) {
            if normal_ids.iter().any(|(id, _)| *id == fid) {
                return Some(fid);
            }
        }
        if let Some(fid) = extract_fence_id_from_container_key(orig_ckey) {
            if normal_ids.iter().any(|(id, _)| *id == fid) {
                return Some(fid);
            }
        }
    }

    // 3. 兼容旧记录时仅当全局存在**唯一无歧义**的同名归属栅栏才参考（若多栏有同名文件绝不串改）
    if let Some(leaf) = Path::new(&entry.raw_os_path)
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
    {
        let suffix = format!("\\{}", leaf);
        let mut matched_fids: HashSet<u32> = HashSet::new();
        for (k, &fid) in &cfg.manual_assignments {
            if k.ends_with(&suffix) && normal_ids.iter().any(|(id, _)| *id == fid) {
                matched_fids.insert(fid);
            }
        }
        if matched_fids.len() == 1 {
            return matched_fids.into_iter().next();
        }
    }

    // 4. 智能领域语义分类
    if let Some((fid, _)) = normal_ids
        .iter()
        .find(|(_, cat)| *cat == entry.default_cat_id)
    {
        return Some(*fid);
    }

    normal_ids.last().map(|x| x.0)
}

/// 严格按精确旧键迁移配置归属、置顶与自定义排序（绝不跨目录按文件名后缀清除其他栅栏的同名文件记录！）
fn migrate_item_keys_in_config(
    cfg: &mut AppConfig,
    old_key: &str,
    new_key: &str,
    dst_fence_id: Option<u32>,
) {
    cfg.manual_assignments.remove(old_key);
    if let Some(fid) = dst_fence_id {
        cfg.manual_assignments.insert(new_key.to_string(), fid);
    }

    let was_pinned = cfg.pinned_items.remove(old_key);
    if was_pinned && dst_fence_id.is_some() {
        cfg.pinned_items.insert(new_key.to_string());
    }

    for fg in &mut cfg.fences {
        if dst_fence_id == Some(fg.id) {
            for k in &mut fg.custom_order {
                if k == old_key {
                    *k = new_key.to_string();
                }
            }
        } else {
            fg.custom_order.retain(|k| k != old_key);
        }
    }
}

/// 将当前个人桌面上散落的快捷方式与普通文件在锁定目录保护下原子移入各普通栅栏物理容器
fn absorb_loose_desktop_icons_into_cfg(cfg: &mut AppConfig) -> (usize, usize) {
    let Ok(user_desk) = get_verified_user_desktop_dir() else {
        return (0, 0);
    };
    let Ok(desk_pin) = PinnedDirGuard::open_no_reparse(&user_desk) else {
        return (0, 0);
    };

    let loose = scan_loose_desktop_files();
    let mut moved_cnt = 0usize;
    let mut skipped_cnt = 0usize;

    for entry in loose {
        let Some(fid) = pick_target_normal_fence_for_entry(cfg, &entry) else {
            skipped_cnt += 1;
            continue;
        };
        let Some(leaf) = Path::new(&entry.raw_os_path).file_name() else {
            skipped_cnt += 1;
            continue;
        };
        let src_path = desk_pin.final_path().join(leaf);
        if let Some(exp_id) = entry.file_id {
            if get_file_identity(&src_path, false) != Some(exp_id) {
                skipped_cnt += 1;
                continue;
            }
        }

        let raw_dst_dir = get_fence_container_dir(fid);
        let Ok(dst_pin) = PinnedDirGuard::open_strict_no_reparse(&raw_dst_dir) else {
            skipped_cnt += 1;
            continue;
        };

        let orig_ckey_opt = cfg.evacuated_restore_map.get(&entry.key_id).cloned();

        // 若存在精确撤离记录且目标容器内原叶名空闲，优先无覆盖原子恢复原叶名（彻底解决退出冲突改名 `xxx (2).lnk` 后还原失配）
        let mut preferred_restored: Option<PathBuf> = None;
        if let Some(ref ock) = orig_ckey_opt {
            if extract_fence_id_from_container_key(ock) == Some(fid) {
                let clean_ock = ock.split("#id:").next().unwrap_or(ock);
                if let Some(orig_leaf) = Path::new(clean_ock).file_name() {
                    let cand_orig = dst_pin.final_path().join(orig_leaf);
                    if !cand_orig.exists() {
                        let wsrc = os_to_wide(src_path.as_os_str());
                        let wdst = os_to_wide(cand_orig.as_os_str());
                        if unsafe { MoveFileExW(wsrc.as_ptr(), wdst.as_ptr(), 0) } != 0 {
                            preferred_restored = Some(cand_orig);
                        }
                    }
                }
            }
        }

        let xfer_res = match preferred_restored {
            Some(p) => Ok(p),
            None => transfer_file_into_container_dir(&src_path, dst_pin.final_path(), true),
        };
        drop(dst_pin);

        match xfer_res {
            Ok(moved_path) => {
                let new_key = make_stable_key_id(moved_path.as_os_str());
                cfg.evacuated_restore_map.remove(&entry.key_id);
                if let Some(ock) = orig_ckey_opt {
                    migrate_item_keys_in_config(cfg, &ock, &new_key, Some(fid));
                } else {
                    // 兼容首次从桌面直接移入容器：若该目标栅栏内存在唯一下辖旧桌面键则一并升级
                    migrate_item_keys_in_config(cfg, &entry.key_id, &new_key, Some(fid));
                }
                notify_shell_fs_change(Some(&src_path), None);
                moved_cnt += 1;
            }
            Err(_) => {
                skipped_cnt += 1;
            }
        }
    }
    drop(desk_pin);
    (moved_cnt, skipped_cnt)
}

/// 扫描 `%APPDATA%\PrismFence\Containers` 下的孤儿容器目录：按**完整物理库存**（含隐藏文件）迁移并仅在严格确认目录为空后移除
fn reconcile_orphan_containers(cfg: &mut AppConfig) {
    let active_normals: HashSet<u32> = cfg
        .fences
        .iter()
        .filter(|f| !f.kind.is_portal())
        .map(|f| f.id)
        .collect();

    let fallback_desk_pin = get_verified_user_desktop_dir()
        .ok()
        .and_then(|d| PinnedDirGuard::open_no_reparse(&d).ok());

    for (cid, _) in list_existing_container_dirs() {
        if active_normals.contains(&cid) {
            continue;
        }
        let Ok(Some((src_pin, full_items))) = enumerate_existing_container_inventory(cid) else {
            continue;
        };
        let mut all_evacuated = true;
        for src_path in full_items {
            let old_key = make_stable_key_id(src_path.as_os_str());
            let disp = src_path
                .file_stem()
                .or_else(|| src_path.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let is_dir = std::fs::symlink_metadata(&src_path)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            let ext = if is_dir {
                String::new()
            } else {
                src_path
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                    .unwrap_or_default()
            };
            let target_p = if ext == ".lnk" {
                resolve_lnk_target(&src_path)
            } else {
                String::new()
            };
            let (cat_id, prio) = crate::classifier::classify_entry(&disp, &ext, &target_p, is_dir);
            let temp_entry = DesktopEntry {
                raw_os_path: src_path.as_os_str().to_os_string(),
                key_id: old_key.clone(),
                file_id: get_file_identity(&src_path, false),
                display_name: disp,
                subtitle_path: String::new(),
                ext,
                target_path: target_p,
                is_dir,
                is_system: false,
                is_clsid: false,
                modified_secs: 0,
                default_cat_id: cat_id,
                default_priority: prio,
            };

            let mut moved_ok = false;
            if let Some(dst_fid) = pick_target_normal_fence_for_entry(cfg, &temp_entry) {
                let raw_dst = get_fence_container_dir(dst_fid);
                if let Ok(dst_pin) = PinnedDirGuard::open_strict_no_reparse(&raw_dst) {
                    if let Ok(moved) =
                        transfer_file_into_container_dir(&src_path, dst_pin.final_path(), true)
                    {
                        let nk = make_stable_key_id(moved.as_os_str());
                        migrate_item_keys_in_config(cfg, &old_key, &nk, Some(dst_fid));
                        moved_ok = true;
                    }
                }
            }
            if !moved_ok {
                if let Some(ref desk_pin) = fallback_desk_pin {
                    if let Ok(restored) =
                        transfer_file_into_container_dir(&src_path, desk_pin.final_path(), true)
                    {
                        let nk = make_stable_key_id(restored.as_os_str());
                        migrate_item_keys_in_config(cfg, &old_key, &nk, None);
                        notify_shell_fs_change(None, Some(&restored));
                        moved_ok = true;
                    }
                }
            }
            if !moved_ok {
                all_evacuated = false;
            }
        }
        drop(src_pin);
        if all_evacuated {
            let _ = remove_verified_empty_container_dir(cid);
        }
    }
}

/// 手动触发一键收纳：把当前个人桌面上散落的快捷方式与文件批量收进分类栅栏容器
pub fn absorb_loose_desktop_icons_command() -> Result<(usize, usize), String> {
    cancel_active_gesture_for(None);
    let _ops_lock = ContainerOpsLockGuard::acquire(10_000)?;
    let mut counts = (0usize, 0usize);
    let mut save_err = None;

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if eng.config.save_blocked {
                    save_err = Some("当前处于原配置保护只读模式，已禁止自动搬运桌面文件".to_string());
                    return;
                }
                counts = absorb_loose_desktop_icons_into_cfg(&mut eng.config);
                eng.config.containers_migrated_v3 = true;
                if counts.1 == 0 {
                    eng.config.evacuated_on_exit = false;
                }
                if let Err(e) = eng.config.save_atomic() {
                    save_err = Some(e);
                }
            }
        }
    });

    rescan_desktop_and_refresh();
    if let Some(e) = save_err {
        Err(e)
    } else {
        Ok(counts)
    }
}

/// 一键将全部普通栅栏物理容器内的所有真实条目（含隐藏文件）移回用户原生桌面
pub fn restore_all_containers_to_desktop() -> Result<(usize, usize), String> {
    cancel_active_gesture_for(None);
    let _ops_lock = ContainerOpsLockGuard::acquire(10_000)?;
    let user_desk = get_verified_user_desktop_dir()?;
    let desk_pin = PinnedDirGuard::open_no_reparse(&user_desk)?;

    let mut moved_cnt = 0usize;
    let mut failed_cnt = 0usize;
    let mut evacuated_keys: Vec<String> = Vec::new();

    for (cid, _) in list_existing_container_dirs() {
        match enumerate_existing_container_inventory(cid) {
            Ok(Some((_cpin, items))) => {
                for src_path in items {
                    let old_key = make_stable_key_id(src_path.as_os_str());
                    match transfer_file_into_container_dir(&src_path, desk_pin.final_path(), true) {
                        Ok(restored) => {
                            evacuated_keys.push(old_key);
                            notify_shell_fs_change(None, Some(&restored));
                            moved_cnt += 1;
                        }
                        Err(_) => {
                            failed_cnt += 1;
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(_) => {
                failed_cnt += 1;
            }
        }
    }
    drop(desk_pin);

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                for k in &evacuated_keys {
                    eng.config.manual_assignments.remove(k);
                    eng.config.pinned_items.remove(k);
                    for fg in &mut eng.config.fences {
                        fg.custom_order.retain(|x| x != k);
                    }
                }
                let restored_sys = restore_managed_system_icons_to_desktop(&mut eng.config, true);
                moved_cnt += restored_sys;
                eng.config.evacuated_restore_map.clear();
                eng.config.evacuated_on_exit = false;
                eng.config.hide_native_icons = false;
                let _ = eng.config.save_atomic();
            }
        }
    });

    if let Some(chain) = find_verified_desktop_chain() {
        let _ = set_verified_listview_visible(chain, true);
    }
    let _ = save_takeover_state_file(None);
    rescan_desktop_and_refresh();
    Ok((moved_cnt, failed_cnt))
}

/// 幂等取消当前正在进行的任何拖拽/缩放/按钮按下手势，同步释放鼠标捕获并清理幽灵浮窗
pub fn cancel_active_gesture_for(match_hwnd: Option<HWND>) {
    let mut hide_ghost = 0;
    let mut release_cap = false;
    let mut repaint_ids = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                let owner = eng.gesture.owner_hwnd();
                if let Some(hw) = match_hwnd {
                    if owner != 0 && owner != hw {
                        return;
                    }
                }
                let cur_cap = unsafe { GetCapture() };
                if cur_cap != 0
                    && (match_hwnd == Some(cur_cap)
                        || (match_hwnd.is_none() && eng.hwnd_to_id.contains_key(&cur_cap))
                        || cur_cap == owner)
                {
                    release_cap = true;
                }
                if !matches!(eng.gesture, ActiveGesture::None) {
                    eng.gesture = ActiveGesture::None;
                    hide_ghost = eng.ghost_hwnd;
                }
                for (&fid, rt) in eng.runtimes.iter_mut() {
                    if (match_hwnd.is_none() || match_hwnd == Some(rt.hwnd))
                        && (rt.drop_slot.is_some()
                            || rt.pressed_item_key.is_some()
                            || rt.pressed_header_btn.is_some()
                            || rt.marquee_rect.is_some())
                    {
                        rt.drop_slot = None;
                        rt.pressed_item_key = None;
                        rt.pressed_header_btn = None;
                        rt.marquee_rect = None;
                        repaint_ids.push(fid);
                    }
                }
            }
        }
    });
    unsafe {
        if release_cap {
            let _ = ReleaseCapture();
        }
        if hide_ghost != 0 {
            let _ = ShowWindow(hide_ghost, SW_HIDE);
        }
    }
    for fid in repaint_ids {
        repaint_single_fence(fid);
    }
}

/// Explorer 重启 (TaskbarCreated) 后：先按新桌面宿主重建栅栏并确认首帧呈现成功，再对新 Explorer 实例按需隐藏原生图标
pub fn ensure_native_desktop_container_takeover() {
    let mut old_hwnds = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                for (_, rt) in eng.runtimes.drain() {
                    old_hwnds.push(rt.hwnd);
                }
                eng.hwnd_to_id.clear();
            }
        }
    });
    for hw in old_hwnds {
        if hw != 0 {
            unsafe {
                let _ = DestroyWindow(hw);
            }
        }
    }
    let fences_ready = sync_windows_and_items_and_repaint(true);
    let _ = reconcile_native_icons_with_engine(fences_ready, false);
}

/// 程序退出或系统关机时的收尾清理（全程持有跨进程容器仓写锁 `ContainerOpsLockGuard`）：
/// - `evacuate_to_desktop = true`（用户在运行中主动退出程序）：按完整物理库存将全部容器图标 100% 归还回个人桌面并记录 `evacuated_restore_map`；
/// - `evacuate_to_desktop = false`（Windows 关机/注销或内部无缝热更新替换）：保持容器内图标原位不动，配合开机常驻自启秒开；
/// - 返回 `true` 表示所有物理容器文件与配置均已 100% 干净结算落盘，可安全置位 `keep_ev` 让外部守卫静默退出。
pub fn shutdown_and_finalize_containers(evacuate_to_desktop: bool) -> bool {
    let ops_lock = ContainerOpsLockGuard::acquire(12_000).ok();

    let takeover = ENGINE.with(|cell| {
        let mut rec = None;
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                rec = eng.native_takeover;
            }
        }
        rec
    });

    if let Some((rec_pid, rec_lv)) = takeover {
        if let Some(chain) = find_verified_desktop_chain() {
            if chain.explorer_pid == rec_pid && chain.listview_hwnd == rec_lv {
                if set_verified_listview_visible(chain, true) {
                    let _ = save_takeover_state_file(None);
                    ENGINE.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(eng) = b.as_mut() {
                                eng.native_takeover = None;
                            }
                        }
                    });
                }
            } else {
                let _ = save_takeover_state_file(None);
            }
        }
    } else {
        let _ = save_takeover_state_file(None);
    }

    if evacuate_to_desktop {
        let mut restored_pairs: Vec<(String, String)> = Vec::new();
        let mut any_failed = ops_lock.is_none();

        if let Ok(user_desk) = get_verified_user_desktop_dir() {
            if let Ok(desk_pin) = PinnedDirGuard::open_no_reparse(&user_desk) {
                for (cid, _) in list_existing_container_dirs() {
                    match enumerate_existing_container_inventory(cid) {
                        Ok(Some((_cpin, items))) => {
                            for src_path in items {
                                let orig_key = make_stable_key_id(src_path.as_os_str());
                                match transfer_file_into_container_dir(
                                    &src_path,
                                    desk_pin.final_path(),
                                    true,
                                ) {
                                    Ok(restored_path) => {
                                        let desk_key =
                                            make_stable_key_id(restored_path.as_os_str());
                                        restored_pairs.push((desk_key, orig_key));
                                    }
                                    Err(_) => {
                                        any_failed = true;
                                    }
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(_) => {
                            any_failed = true;
                        }
                    }
                }
                let final_desk = desk_pin.final_path().to_path_buf();
                drop(desk_pin);
                if !restored_pairs.is_empty() {
                    flush_shell_desktop_updated(&final_desk);
                }
            } else {
                any_failed = true;
            }
        } else {
            any_failed = true;
        }

        if let Some(chain) = find_verified_desktop_chain() {
            let _ = set_verified_listview_visible(chain, true);
        }

        let mut saved_ok = false;
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    let restored_sys =
                        restore_managed_system_icons_to_desktop(&mut eng.config, false);
                    for (dk, ck) in &restored_pairs {
                        eng.config.evacuated_restore_map.insert(dk.clone(), ck.clone());
                    }
                    if !restored_pairs.is_empty() || restored_sys > 0 {
                        eng.config.evacuated_on_exit = true;
                    }
                    eng.config.hide_native_icons = false;
                    saved_ok = eng.config.save_atomic().is_ok();
                }
            }
        });
        !any_failed && saved_ok
    } else {
        let mut saved_ok = true;
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    if !eng.config.save_blocked {
                        saved_ok = eng.config.save_atomic().is_ok();
                    }
                }
            }
        });
        saved_ok
    }
}

pub fn rescan_desktop_and_refresh() {
    let entries = scan_desktop_entries();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                eng.desktop_entries = entries;
            }
        }
    });
    sync_windows_and_items_and_repaint(false);
    notify_control_panel_refresh();
}

pub fn trigger_smart_auto_arrange() -> Result<(), String> {
    cancel_active_gesture_for(None);
    let _ops_lock = ContainerOpsLockGuard::acquire(10_000)?;
    let monitors = enumerate_monitors();

    // 汇总全部现有栅栏物理容器内的条目 + 当前个人桌面上散落的条目，重新构建分类栅栏并物理重分配
    let mut pooled_items: Vec<DesktopEntry> = Vec::new();
    for (cid, _) in list_existing_container_dirs() {
        pooled_items.extend(scan_fence_container_directory(cid));
    }
    pooled_items.extend(scan_loose_desktop_files());

    let mut save_err = None;
    let old_hwnds: Vec<HWND> = ENGINE.with(|cell| {
        let mut out = Vec::new();
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if eng.config.save_blocked {
                    save_err = Some("当前处于原配置保护只读模式，无法重排落盘".to_string());
                    return out;
                }
                let portals: Vec<FenceGroup> = eng
                    .config
                    .fences
                    .iter()
                    .filter(|f| f.kind.is_portal())
                    .cloned()
                    .collect();
                let mut preserved_sys_icons: Vec<String> = Vec::new();
                for f in &eng.config.fences {
                    for s in &f.system_icons {
                        if let Some(k) = SystemIconKind::from_clsid_or_key(s) {
                            let canon = k.clsid_braced_lower().to_string();
                            if !preserved_sys_icons.contains(&canon) {
                                preserved_sys_icons.push(canon);
                            }
                        }
                    }
                }
                eng.config.manual_assignments.clear();
                eng.config.evacuated_restore_map.clear();
                let seed_entries = if pooled_items.is_empty() {
                    scan_desktop_entries()
                } else {
                    pooled_items.clone()
                };
                eng.config.fences = build_auto_layout_fences(&monitors, &seed_entries, &portals);
                let _ = ensure_at_least_one_normal_fence(&mut eng.config, &monitors);
                capture_current_layout_profile(&mut eng.config, &monitors, true);
                if !preserved_sys_icons.is_empty() {
                    let target_idx = eng
                        .config
                        .fences
                        .iter()
                        .position(|f| matches!(f.kind, FenceKind::Normal { category_id: 30 }))
                        .or_else(|| eng.config.fences.iter().position(|f| !f.kind.is_portal()));
                    if let Some(idx) = target_idx {
                        eng.config.fences[idx].system_icons = preserved_sys_icons;
                    }
                }
                eng.config.all_fences_hidden = false;
                eng.config.containers_migrated_v3 = true;

                let user_desk_id = get_verified_user_desktop_dir()
                    .ok()
                    .and_then(|d| get_file_identity(&d, false));

                for item in &pooled_items {
                    if let Some(dst_fid) = pick_target_normal_fence_for_entry(&eng.config, item) {
                        let raw_dst = get_fence_container_dir(dst_fid);
                        let Ok(dst_pin) = PinnedDirGuard::open_strict_no_reparse(&raw_dst) else {
                            continue;
                        };
                        let src_path = PathBuf::from(&item.raw_os_path);
                        let from_desktop = src_path
                            .parent()
                            .and_then(|par| get_file_identity(par, false))
                            .map(|pid| Some(pid) == user_desk_id)
                            .unwrap_or(false);
                        if let Ok(moved) =
                            transfer_file_into_container_dir(&src_path, dst_pin.final_path(), true)
                        {
                            let nk = make_stable_key_id(moved.as_os_str());
                            migrate_item_keys_in_config(
                                &mut eng.config,
                                &item.key_id,
                                &nk,
                                Some(dst_fid),
                            );
                            if from_desktop {
                                notify_shell_fs_change(Some(&src_path), None);
                            }
                        }
                    }
                }

                reconcile_orphan_containers(&mut eng.config);
                eng.desktop_entries = scan_desktop_entries();

                if let Err(e) = eng.config.save_atomic() {
                    save_err = Some(e);
                }
                for (_, rt) in eng.runtimes.drain() {
                    out.push(rt.hwnd);
                }
                eng.hwnd_to_id.clear();
            }
        }
        out
    });

    if let Some(e) = save_err {
        if old_hwnds.is_empty() {
            return Err(e);
        }
        unsafe {
            for hw in old_hwnds {
                if hw != 0 {
                    let _ = DestroyWindow(hw);
                }
            }
        }
        let _ = sync_windows_and_items_and_repaint(true);
        notify_control_panel_refresh();
        return Err(e);
    }

    unsafe {
        for hw in old_hwnds {
            if hw != 0 {
                let _ = DestroyWindow(hw);
            }
        }
    }

    let fences_ready = sync_windows_and_items_and_repaint(true);
    let sync_ok = reconcile_native_icons_with_engine(fences_ready, false);
    notify_control_panel_refresh();
    if !fences_ready || !sync_ok {
        Err("桌面栅栏已重排，但部分栅栏渲染同步未就绪".to_string())
    } else {
        Ok(())
    }
}

/// 恢复快照：严格持锁，**先验证目标配置能够成功原子写入磁盘**，随后才执行孤儿容器物理归并并提交最终状态（彻底消除保存失败却已搬动文件的隐患）
pub fn apply_restored_config(mut new_cfg: AppConfig) -> Result<(), String> {
    cancel_active_gesture_for(None);
    let _ops_lock = ContainerOpsLockGuard::acquire(10_000)?;

    let blocked = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.config.save_blocked))
            .unwrap_or(false)
    });
    if blocked || new_cfg.save_blocked {
        return Err("当前会话处于原配置保护只读模式，无法执行快照恢复".to_string());
    }

    let monitors = enumerate_monitors();
    ensure_at_least_one_normal_fence(&mut new_cfg, &monitors)?;
    let restore_counts = estimate_fence_item_counts_from_entries(&new_cfg, &scan_desktop_entries());
    let _ = apply_display_topology_transition(&mut new_cfg, &monitors, &restore_counts, true);
    new_cfg.containers_migrated_v3 = true;
    new_cfg.hide_native_icons = false;

    // 第一步：在移动任何物理容器文件前，先原子落盘新配置，若写盘失败直接无副作用中止！
    new_cfg.save_atomic()?;

    // 第二步：配置已确认持久化成功，执行孤儿容器归并并提交更新后的文件映射
    reconcile_orphan_containers(&mut new_cfg);
    let _ = new_cfg.save_atomic();

    let old_hwnds: Vec<HWND> = ENGINE.with(|cell| {
        let mut out = Vec::new();
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                eng.config = new_cfg;
                for (_, rt) in eng.runtimes.drain() {
                    out.push(rt.hwnd);
                }
                eng.hwnd_to_id.clear();
            }
        }
        out
    });

    unsafe {
        for hw in old_hwnds {
            if hw != 0 {
                let _ = DestroyWindow(hw);
            }
        }
    }

    let fences_ready = sync_windows_and_items_and_repaint(true);
    let sync_ok = reconcile_native_icons_with_engine(fences_ready, false);
    let snow_cfg = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.config.taskbar_snow.clone()))
            .unwrap_or_default()
    });
    crate::taskbar_snow::apply_config(&snow_cfg);
    notify_control_panel_refresh();
    if !fences_ready || !sync_ok {
        Err("快照布局已载入，但部分栅栏呈现或系统桌面图标状态同步未完成".to_string())
    } else {
        Ok(())
    }
}

/// 根据当前栅栏就绪状态与用户配置协调原生 `SysListView32` 显隐，采用预写恢复凭证 (WAL) 确保异常崩溃或迟到隐藏均有恢复兜底
fn reconcile_native_icons_with_engine(fences_ready: bool, explicit_user_show: bool) -> bool {
    let Some((want_hide, prev_takeover)) = ENGINE.with(|cell| {
        cell.try_borrow().ok().and_then(|b| {
            b.as_ref()
                .map(|eng| (eng.config.hide_native_icons, eng.native_takeover))
        })
    }) else {
        return false;
    };

    let Some(chain) = find_verified_desktop_chain() else {
        return false;
    };

    // 若普通栅栏未全部创建并成功上屏：严禁隐藏原生图标，且若此前由我们隐藏了当前实例则立即回滚恢复！
    if !fences_ready {
        if prev_takeover == Some((chain.explorer_pid, chain.listview_hwnd))
            && set_verified_listview_visible(chain, true)
        {
            let _ = save_takeover_state_file(None);
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.native_takeover = None;
                    }
                }
            });
        }
        return false;
    }

    let mut next_takeover = prev_takeover.filter(|&(pid, lv)| {
        pid == chain.explorer_pid && lv == chain.listview_hwnd
    });
    // 若 Explorer 已经重启更替过，清理旧 PID 的过时持久化凭证
    if prev_takeover.is_some() && next_takeover.is_none() {
        let _ = save_takeover_state_file(None);
    }

    let ok = if want_hide {
        if is_listview_style_visible(chain.listview_hwnd) {
            let pending_rec = Some((chain.explorer_pid, chain.listview_hwnd));
            // 预写日志 (WAL)：在发出隐藏请求前先强制落盘恢复凭证；若凭证无法落盘则拒绝隐藏！
            if save_takeover_state_file(pending_rec).is_err() {
                false
            } else {
                // 一旦发出异步隐藏请求，全程保留内存与磁盘恢复凭证（绝不因轮询超时提前删除凭证，根除迟到隐藏丢失恢复责任的风险）
                next_takeover = pending_rec;
                set_verified_listview_visible(chain, false)
            }
        } else {
            true
        }
    } else if next_takeover.is_some() || explicit_user_show {
        if set_verified_listview_visible(chain, true) {
            next_takeover = None;
            let _ = save_takeover_state_file(None);
            true
        } else {
            false
        }
    } else {
        true
    };

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                eng.native_takeover = next_takeover;
            }
        }
    });
    ok
}

/// 查询当前是否处于“全部栅栏悬浮在所有窗口最上方”模式
pub fn is_peek_topmost_active() -> bool {
    ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().and_then(|e| e.peek_topmost_until))
            .map(|dl| Instant::now() < dl)
            .unwrap_or(false)
    })
}

/// 查询置顶悬浮剩余秒数（未开启或已到期返回 `None`）
pub fn peek_remaining_seconds() -> Option<u32> {
    ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().and_then(|e| e.peek_topmost_until))
            .and_then(|dl| {
                let now = Instant::now();
                if now < dl {
                    Some((dl.duration_since(now).as_secs() as u32).saturating_add(1).min(60))
                } else {
                    None
                }
            })
    })
}

/// 切换「全部栅栏悬浮在所有窗口最上方 (1分钟自动沉底)」与「回到所有窗口最下面」
pub fn toggle_peek_fences_topmost() -> Option<u32> {
    let currently_active = is_peek_topmost_active();
    set_peek_fences_topmost(!currently_active);
    peek_remaining_seconds()
}

/// 定时巡检 1 分钟置顶悬浮是否到期：若已满 60 秒则自动将全部栅栏沉回所有窗口最下面，返回 `(当前剩余秒数, 是否发生了到期自动沉底)`
pub fn tick_peek_topmost_watchdog() -> (Option<u32>, bool) {
    let expired = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().and_then(|e| e.peek_topmost_until))
            .map(|dl| Instant::now() >= dl)
            .unwrap_or(false)
    });
    if expired {
        set_peek_fences_topmost(false);
        (None, true)
    } else {
        (peek_remaining_seconds(), false)
    }
}

/// 置顶浮出模式临时覆盖使用的固定底板不透明度（80%）：清晰隔离底层浏览器/应用文字，再次点击或 1 分钟沉底后自动还原用户原配置
const PEEK_TOPMOST_OPACITY_PCT: u8 = 80;

fn effective_fence_opacity_pct(base_opacity_pct: u8, peek_until: Option<Instant>) -> u8 {
    let peek_active = peek_until.map(|dl| Instant::now() < dl).unwrap_or(false);
    if peek_active {
        PEEK_TOPMOST_OPACITY_PCT
    } else {
        base_opacity_pct
    }
}

pub fn set_peek_fences_topmost(enable_topmost: bool) {
    let mut fids = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                eng.peek_topmost_until = if enable_topmost {
                    Some(Instant::now() + Duration::from_secs(60))
                } else {
                    None
                };
                fids = eng.config.fences.iter().map(|f| f.id).collect();
            }
        }
    });
    if enable_topmost {
        // 浮出前先全部重绘为 80% 清晰磨砂底板，再提顶到所有窗口上方（零透明闪帧）
        for fid in fids {
            repaint_single_fence(fid);
        }
        sync_all_hwnds_visibility();
    } else {
        // 沉底或 1 分钟到期后先压回最底层，再立刻全部重绘还原用户原来的不透明度
        sync_all_hwnds_visibility();
        for fid in fids {
            repaint_single_fence(fid);
        }
    }
    notify_control_panel_refresh();
}

pub fn toggle_all_fences_visibility() -> bool {
    cancel_active_gesture_for(None);
    let mut now_hidden = false;
    let mut was_peeking = false;
    let mut fids = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                was_peeking = eng.peek_topmost_until.take().is_some();
                eng.config.all_fences_hidden = !eng.config.all_fences_hidden;
                now_hidden = eng.config.all_fences_hidden;
                fids = eng.config.fences.iter().map(|f| f.id).collect();
                let _ = eng.config.save_atomic();
            }
        }
    });
    sync_all_hwnds_visibility();
    if was_peeking && !now_hidden {
        for fid in fids {
            repaint_single_fence(fid);
        }
    }
    crate::taskbar_btn::repaint_taskbar_peek_button();
    notify_control_panel_refresh();
    now_hidden
}

fn sync_all_hwnds_visibility() {
    let mut show = true;
    let mut topmost = false;
    let mut hwnds = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                show = are_fences_effectively_visible(eng);
                topmost = eng
                    .peek_topmost_until
                    .map(|dl| Instant::now() < dl)
                    .unwrap_or(false);
                for f in &eng.config.fences {
                    if let Some(rt) = eng.runtimes.get(&f.id) {
                        hwnds.push(rt.hwnd);
                    }
                }
            }
        }
    });
    unsafe {
        let _z_guard = InternalZSyncGuard::enter();
        for hw in &hwnds {
            let _ = ShowWindow(*hw, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            if show {
                if topmost {
                    let _ = SetWindowPos(
                        *hw,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                } else {
                    let _ = SetWindowPos(
                        *hw,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }
    if show && !topmost {
        reconcile_fence_z_order_with_desktop(true);
    }
}

pub fn create_new_normal_fence(owner: HWND) -> Result<bool, String> {
    let Some(title) = prompt_text_modal(owner, "新建桌面分类栅栏", "新建分类专区") else {
        return Ok(false);
    };
    let monitors = enumerate_monitors();
    let mon = &monitors[0];
    let s = mon.scale();
    let w = (460.0 * s).round() as i32;
    let h = (310.0 * s).round() as i32;

    let mut err_opt = None;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                match eng.config.next_fence_id() {
                    Ok(id) => {
                        let offset =
                            ((eng.config.fences.len() % 5) as i32) * (28.0 * s).round() as i32;
                        let mut fg = FenceGroup {
                            id,
                            title,
                            kind: FenceKind::Normal { category_id: id },
                            accent_rgb: next_accent_color(id.wrapping_mul(0x1357)),
                            x: mon.work_x + (120.0 * s).round() as i32 + offset,
                            y: mon.work_y + (120.0 * s).round() as i32 + offset,
                            w,
                            h,
                            monitor_device: mon.device.clone(),
                            rolled_up: false,
                            locked: false,
                            sort_mode: SortMode::SmartPriority,
                            custom_order: Vec::new(),
                            system_icons: Vec::new(),
                        };
                        clamp_fence_to_monitors(&mut fg, &monitors);
                        eng.config.fences.push(fg);
                        eng.config.all_fences_hidden = false;
                        capture_current_layout_profile(&mut eng.config, &monitors, true);
                        if let Err(e) = eng.config.save_atomic() {
                            err_opt = Some(e);
                        }
                    }
                    Err(e) => err_opt = Some(e),
                }
            }
        }
    });

    sync_windows_and_items_and_repaint(true);
    sync_all_hwnds_visibility();
    notify_control_panel_refresh();
    match err_opt {
        Some(e) => Err(e),
        None => Ok(true),
    }
}

pub fn create_new_folder_portal(owner: HWND) -> Result<bool, String> {
    let Some(folder) = pick_folder_dialog(owner, "选择要映射到桌面的文件夹门户") else {
        return Ok(false);
    };
    let folder_str = folder.to_string_lossy().into_owned();
    let title = folder
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| folder_str.clone());

    let monitors = enumerate_monitors();
    let mon = &monitors[0];
    let s = mon.scale();
    let w = (500.0 * s).round() as i32;
    let h = (340.0 * s).round() as i32;

    let mut err_opt = None;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                match eng.config.next_fence_id() {
                    Ok(id) => {
                        let offset =
                            ((eng.config.fences.len() % 5) as i32) * (28.0 * s).round() as i32;
                        let mut fg = FenceGroup {
                            id,
                            title,
                            kind: FenceKind::FolderPortal {
                                root_path: folder_str.clone(),
                                current_path: folder_str,
                            },
                            accent_rgb: 0x2DD4BF,
                            x: mon.work_x + (160.0 * s).round() as i32 + offset,
                            y: mon.work_y + (150.0 * s).round() as i32 + offset,
                            w,
                            h,
                            monitor_device: mon.device.clone(),
                            rolled_up: false,
                            locked: false,
                            sort_mode: SortMode::NameAsc,
                            custom_order: Vec::new(),
                            system_icons: Vec::new(),
                        };
                        clamp_fence_to_monitors(&mut fg, &monitors);
                        eng.config.fences.push(fg);
                        eng.config.all_fences_hidden = false;
                        capture_current_layout_profile(&mut eng.config, &monitors, true);
                        if let Err(e) = eng.config.save_atomic() {
                            err_opt = Some(e);
                        }
                    }
                    Err(e) => err_opt = Some(e),
                }
            }
        }
    });

    sync_windows_and_items_and_repaint(true);
    sync_all_hwnds_visibility();
    notify_control_panel_refresh();
    match err_opt {
        Some(e) => Err(e),
        None => Ok(true),
    }
}

/// 删除栅栏：普通分类栅栏删除前严格持锁并基于**完整物理库存**（含隐藏文件）将全部条目退回个人桌面，确认容器目录已安全清空并移除后才移除配置
pub fn delete_fence_by_id(fence_id: u32) -> Result<(), String> {
    cancel_active_gesture_for(None);
    let _ops_lock = ContainerOpsLockGuard::acquire(8_000)?;

    let check = ENGINE.with(|cell| {
        let b = cell.try_borrow().ok()?;
        let eng = b.as_ref()?;
        let target = eng.config.fences.iter().find(|f| f.id == fence_id)?;
        let is_portal = target.kind.is_portal();
        let normal_cnt = eng
            .config
            .fences
            .iter()
            .filter(|f| !f.kind.is_portal())
            .count();
        Some((is_portal, normal_cnt))
    });

    let Some((is_portal, normal_cnt)) = check else {
        return Ok(());
    };
    if !is_portal && normal_cnt <= 1 {
        return Err(
            "至少需要保留 1 个普通分类栅栏（若需清空栅栏还原桌面，请点击「全部退回桌面」）"
                .to_string(),
        );
    }

    let mut evacuated_keys: Vec<String> = Vec::new();
    if !is_portal {
        if let Some((cpin, full_items)) = enumerate_existing_container_inventory(fence_id)? {
            if !full_items.is_empty() {
                let user_desk = get_verified_user_desktop_dir()?;
                let desk_pin = PinnedDirGuard::open_no_reparse(&user_desk)?;
                for src_path in full_items {
                    let old_key = make_stable_key_id(src_path.as_os_str());
                    match transfer_file_into_container_dir(&src_path, desk_pin.final_path(), true) {
                        Ok(restored) => {
                            evacuated_keys.push(old_key);
                            notify_shell_fs_change(None, Some(&restored));
                        }
                        Err(e) => {
                            drop(desk_pin);
                            drop(cpin);
                            rescan_desktop_and_refresh();
                            return Err(format!(
                                "部分图标正在被占用无法退回桌面，已中止删除栅栏以保护文件 ({})",
                                e
                            ));
                        }
                    }
                }
                drop(desk_pin);
            }
            drop(cpin);
        }
        // 严格验证容器已为空且非重解析点并成功删除空目录；绝不盲删任何 desktop.ini！
        if let Err(e) = remove_verified_empty_container_dir(fence_id) {
            rescan_desktop_and_refresh();
            return Err(format!("无法安全清理栅栏容器目录，已保留该栅栏配置 ({})", e));
        }
    }

    let mut destroy_hw = 0;
    let mut restored_any_sys = false;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if let Some(target_f) = eng.config.fences.iter().find(|f| f.id == fence_id) {
                    let sys_to_check: Vec<String> = target_f.system_icons.clone();
                    for s in &sys_to_check {
                        if let Some(k) = SystemIconKind::from_clsid_or_key(s) {
                            let lower = k.clsid_braced_lower().to_string();
                            evacuated_keys.push(k.key_id());
                            let tracked_by_us = eng
                                .config
                                .hidden_system_icons_by_us
                                .iter()
                                .any(|x| x.eq_ignore_ascii_case(&lower));
                            // 严格只还原由本程序隐藏的系统图标；且仅当写回成功时才移除归还记录
                            if tracked_by_us
                                && set_system_icon_hidden_in_reg(k.clsid_braced_upper(), false)
                            {
                                restored_any_sys = true;
                                eng.config
                                    .hidden_system_icons_by_us
                                    .retain(|x| !x.eq_ignore_ascii_case(&lower));
                            }
                        }
                    }
                }
                eng.config.fences.retain(|f| f.id != fence_id);
                eng.config
                    .manual_assignments
                    .retain(|_, &mut dst| dst != fence_id);
                for k in &evacuated_keys {
                    eng.config.manual_assignments.remove(k);
                    eng.config.pinned_items.remove(k);
                }
                if let Some(rt) = eng.runtimes.remove(&fence_id) {
                    eng.hwnd_to_id.remove(&rt.hwnd);
                    destroy_hw = rt.hwnd;
                }
                for prof in eng.config.layout_profiles.values_mut() {
                    prof.fences.remove(&fence_id);
                }
                let mons = enumerate_monitors();
                capture_current_layout_profile(&mut eng.config, &mons, true);
                let _ = eng.config.save_atomic();
            }
        }
    });

    if destroy_hw != 0 {
        unsafe {
            let _ = DestroyWindow(destroy_hw);
        }
    }
    if restored_any_sys {
        refresh_native_desktop_view();
    }
    rescan_desktop_and_refresh();
    Ok(())
}

pub fn flash_locate_fence(fence_id: u32) {
    let mut target_hw = 0;
    let mut was_all_hidden = false;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if eng.config.all_fences_hidden {
                    eng.config.all_fences_hidden = false;
                    was_all_hidden = true;
                    let _ = eng.config.save_atomic();
                }
                if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                    rt.flash_highlight = true;
                    rt.hover_expanded = true;
                    target_hw = rt.hwnd;
                }
            }
        }
    });
    if was_all_hidden {
        sync_all_hwnds_visibility();
    }
    if target_hw != 0 {
        unsafe {
            let _ = SetTimer(target_hw, TIMER_FLASH_CLEAR, 1400, 0);
        }
        repaint_single_fence(fence_id);
        notify_control_panel_refresh();
    }
}

pub fn open_global_spotlight(force_show: bool) {
    let mut cands = Vec::new();
    ENGINE.with(|cell| {
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                for f in &eng.config.fences {
                    let portal_root = match &f.kind {
                        FenceKind::FolderPortal { root_path, .. } => Some(root_path.clone()),
                        FenceKind::Normal { .. } => None,
                    };
                    if let Some(rt) = eng.runtimes.get(&f.id) {
                        for item in &rt.items {
                            cands.push(SearchCandidate {
                                entry: item.clone(),
                                fence_title: f.title.clone(),
                                fence_accent: f.accent_rgb,
                                portal_root: portal_root.clone(),
                            });
                        }
                    }
                }
                for desk_item in &eng.desktop_entries {
                    cands.push(SearchCandidate {
                        entry: desk_item.clone(),
                        fence_title: "原生桌面".to_string(),
                        fence_accent: 0x64748B,
                        portal_root: None,
                    });
                }
            }
        }
    });
    toggle_or_show_spotlight(cands, force_show);
}

/// 导出主屏全部活跃磨砂栅栏的无遮挡实机合成快照 PNG
pub fn export_primary_fences_snapshot_png(out_path: &Path) -> bool {
    let mons = enumerate_monitors();
    let primary = &mons[0];

    let data = ENGINE.with(|cell| {
        let b = cell.try_borrow().ok()?;
        let eng = b.as_ref()?;
        let mut list = Vec::new();
        for f in &eng.config.fences {
            let cx = f.x + f.w / 2;
            let cy = f.y + 40;
            if cx >= primary.x
                && cx < primary.x + primary.w
                && cy >= primary.y
                && cy < primary.y + primary.h
            {
                if let Some(rt) = eng.runtimes.get(&f.id) {
                    let is_col = f.rolled_up && !rt.hover_expanded;
                    let m = compute_fence_metrics(f, rt, eng.config.icon_scale, is_col);
                    list.push((
                        f.clone(),
                        rt.items.clone(),
                        rt.portal_missing,
                        m,
                        is_col,
                        rt.scroll_y,
                    ));
                }
            }
        }
        Some((
            eng.config.pinned_items.clone(),
            eng.config.theme,
            effective_fence_opacity_pct(eng.config.opacity_pct, eng.peek_topmost_until),
            list,
        ))
    });

    let Some((pinned_set, theme, opacity_pct, list)) = data else {
        return false;
    };

    let empty_sel: HashSet<usize> = HashSet::new();
    let inputs: Vec<FenceRenderInput<'_>> = list
        .iter()
        .map(|(f, items, pm, m, is_col, sc_y)| FenceRenderInput {
            fence: f,
            items,
            portal_missing: *pm,
            pinned_set: &pinned_set,
            theme,
            opacity_pct,
            metrics: m,
            is_collapsed_visual: *is_col,
            scroll_y: *sc_y,
            hovered_item: None,
            selected_indices: &empty_sel,
            pressed_item: None,
            marquee_rect: None,
            hovered_header_btn: None,
            drop_highlight_slot: None,
            flash_highlight: false,
        })
        .collect();

    export_monitor_fences_composite_png(primary, &inputs, out_path)
}

pub fn notify_control_panel_refresh() {
    let ctrl = ENGINE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().map(|e| e.control_notify_hwnd))
            .unwrap_or(0)
    });
    if ctrl != 0 {
        unsafe {
            let _ = InvalidateRect(ctrl, null(), 0);
        }
    }
}

/// 同步创建栅栏窗口并提交分层位图，返回桌面栅栏容器是否已具备至少一个成功上屏的普通栅栏（或用户主动全局隐藏）
pub fn sync_windows_and_items_and_repaint(ensure_z_bottom: bool) -> bool {
    let to_create: Vec<(u32, String, i32, i32, i32, i32, bool)> = ENGINE.with(|cell| {
        let mut list = Vec::new();
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                let eff_show = are_fences_effectively_visible(eng);
                for f in &eng.config.fences {
                    if !eng.runtimes.contains_key(&f.id) {
                        list.push((
                            f.id,
                            f.title.clone(),
                            f.x,
                            f.y,
                            f.w,
                            f.h,
                            eff_show,
                        ));
                    }
                }
            }
        }
        list
    });

    let peek_top = is_peek_topmost_active();
    let z_target = if peek_top { HWND_TOPMOST } else { HWND_BOTTOM };
    for (fid, title, x, y, w, h, show) in to_create {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let cls = to_wide(FENCE_WND_CLASS);
            let wtitle = to_wide(&title);
            // hWndParent = 0（独立无主工具窗口），配合 WM_WINDOWPOSCHANGING 严格锁定常态 HWND_BOTTOM，彻底杜绝点击栅栏或桌面时上浮压住普通软件窗口
            let hw = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_ACCEPTFILES,
                cls.as_ptr(),
                wtitle.as_ptr(),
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
            if hw != 0 {
                if !register_fence_ole_drop_target(
                    hw,
                    FenceOleDropCallbacks {
                        on_drag_over: handle_ole_drag_over_callback,
                        on_drag_leave: handle_ole_drag_leave_callback,
                        on_drop: handle_ole_drop_callback,
                    },
                ) {
                    allow_window_drop_messages(hw);
                    DragAcceptFiles(hw, 1);
                }
                let dpi = GetDpiForWindow(hw).max(96);
                ENGINE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(eng) = b.as_mut() {
                            eng.hwnd_to_id.insert(hw, fid);
                            eng.runtimes.insert(
                                fid,
                                FenceRuntime {
                                    hwnd: hw,
                                    dpi,
                                    items: Vec::new(),
                                    portal_missing: false,
                                    scroll_y: 0,
                                    hover_expanded: false,
                                    hovered_item: None,
                                    selected_keys: HashSet::new(),
                                    anchor_item_key: None,
                                    marquee_rect: None,
                                    pressed_item_key: None,
                                    pressed_header_btn: None,
                                    last_click_key: None,
                                    hovered_header_btn: None,
                                    drop_slot: None,
                                    flash_highlight: false,
                                    tracking_leave: false,
                                    last_present_ok: false,
                                },
                            );
                        }
                    }
                });
                if show {
                    let _z_guard = InternalZSyncGuard::enter();
                    let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(
                        hw,
                        z_target,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
                    );
                }
            }
        }
    }

    let monitors_for_dpi = enumerate_monitors();
    let mut fence_meta = Vec::new();
    let mut hwnds_for_z = Vec::new();
    let mut all_hidden = false;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                distribute_entries_to_runtimes(eng);
                all_hidden = !are_fences_effectively_visible(eng);
                for f in &eng.config.fences {
                    let target_dpi = try_find_monitor_for_fence(f, &monitors_for_dpi)
                        .map(|m| m.dpi.max(96))
                        .unwrap_or(96);
                    if let Some(rt) = eng.runtimes.get_mut(&f.id) {
                        rt.dpi = target_dpi;
                        if ensure_z_bottom && !all_hidden {
                            hwnds_for_z.push(rt.hwnd);
                        }
                    }
                    fence_meta.push((f.id, f.kind.is_portal()));
                }
            }
        }
    });

    let mut total_normals = 0usize;
    let mut presented_normals = 0usize;
    for (fid, is_portal) in fence_meta {
        if !is_portal {
            total_normals += 1;
        }
        if repaint_single_fence(fid) && !is_portal {
            presented_normals += 1;
        }
    }

    if ensure_z_bottom {
        if peek_top {
            unsafe {
                let _z_guard = InternalZSyncGuard::enter();
                for hw in hwnds_for_z {
                    let _ = SetWindowPos(
                        hw,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                }
            }
        } else {
            reconcile_fence_z_order_with_desktop(true);
        }
    }

    // 仅当全部普通分类栅栏（100%）均成功创建且完成分层位图上屏时，才判定桌面容器就绪（防止部分栅栏失败导致图标无处可见）
    all_hidden || (total_normals > 0 && presented_normals == total_normals)
}

fn distribute_entries_to_runtimes(eng: &mut SharedDesktopEngine) {
    for f in &mut eng.config.fences {
        let mut portal_missing = false;
        let mut items = match &mut f.kind {
            // 普通分类栅栏直接读取自身专属物理容器目录 (`%APPDATA%\PrismFence\Containers\fence_<id>`)，
            // 并叠加本栅栏收纳的五大 Windows 系统虚拟图标（此电脑/用户文件夹/回收站/控制面板/网络）
            FenceKind::Normal { .. } => {
                let mut list = scan_fence_container_directory(f.id);
                let mut seen_sys = HashSet::new();
                for clsid in &f.system_icons {
                    if let Some(kind) = SystemIconKind::from_clsid_or_key(clsid) {
                        if seen_sys.insert(kind) {
                            list.push(kind.to_desktop_entry());
                        }
                    }
                }
                list
            }
            FenceKind::FolderPortal {
                root_path,
                current_path,
            } => {
                // 刷新时不静默篡改用户停留的 `current_path`：若子目录离线、越界或变成重解析点，直接标记 `portal_missing` 阻止误写门户根
                match lock_portal_write_dir(root_path, current_path) {
                    Ok(dir_pin) => scan_portal_directory(dir_pin.final_path()),
                    Err(_) => {
                        portal_missing = true;
                        Vec::new()
                    }
                }
            }
        };

        sort_fence_items(&mut items, f, &eng.config.pinned_items);

        if let Some(rt) = eng.runtimes.get_mut(&f.id) {
            let valid_keys: HashSet<&str> = items.iter().map(|x| x.key_id.as_str()).collect();
            rt.selected_keys.retain(|k| valid_keys.contains(k.as_str()));
            if rt
                .anchor_item_key
                .as_deref()
                .map(|k| !valid_keys.contains(k))
                .unwrap_or(false)
            {
                rt.anchor_item_key = None;
            }
            rt.items = items;
            rt.portal_missing = portal_missing;
        }
    }
}

fn sort_fence_items(
    items: &mut [DesktopEntry],
    fence: &FenceGroup,
    pinned: &std::collections::HashSet<String>,
) {
    let order_map: HashMap<&str, usize> = fence
        .custom_order
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();

    items.sort_by(|a, b| {
        let pin_a = pinned.contains(&a.key_id);
        let pin_b = pinned.contains(&b.key_id);
        if pin_a != pin_b {
            return pin_b.cmp(&pin_a);
        }
        match fence.sort_mode {
            SortMode::SmartPriority => {
                let oa = order_map.get(a.key_id.as_str()).copied();
                let ob = order_map.get(b.key_id.as_str()).copied();
                match (oa, ob) {
                    (Some(ia), Some(ib)) => ia.cmp(&ib),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.default_priority.cmp(&b.default_priority).then_with(|| {
                        a.display_name
                            .to_lowercase()
                            .cmp(&b.display_name.to_lowercase())
                    }),
                }
            }
            SortMode::NameAsc => b
                .is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase())),
            SortMode::ExtType => a
                .ext
                .cmp(&b.ext)
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase())),
            SortMode::ModifiedDesc => b.modified_secs.cmp(&a.modified_secs),
        }
    });
}

/// 完全释放 ENGINE 借用后再执行图标提取、GDI+ 渲染与 UpdateLayeredWindow 上屏，返回是否真实上屏成功
pub fn repaint_single_fence(fence_id: u32) -> bool {
    let snapshot = ENGINE.with(|cell| {
        let mut b = cell.try_borrow_mut().ok()?;
        let eng = b.as_mut()?;
        let f_idx = eng.config.fences.iter().position(|f| f.id == fence_id)?;
        let fence = eng.config.fences[f_idx].clone();
        let rt = eng.runtimes.get_mut(&fence_id)?;

        let has_portal_back = match &fence.kind {
            FenceKind::FolderPortal {
                root_path,
                current_path,
            } => !is_portal_at_root(root_path, current_path),
            _ => false,
        };

        let is_collapsed_visual = fence.rolled_up && !rt.hover_expanded;
        let prelim_metrics = FenceLayoutMetrics::compute(
            fence.w,
            fence.h,
            rt.dpi,
            eng.config.icon_scale,
            rt.items.len(),
            has_portal_back,
        );
        let actual_win_h = if is_collapsed_visual {
            prelim_metrics.rolled_win_h
        } else {
            fence.h
        };
        let metrics = if is_collapsed_visual {
            FenceLayoutMetrics::compute(
                fence.w,
                actual_win_h,
                rt.dpi,
                eng.config.icon_scale,
                rt.items.len(),
                has_portal_back,
            )
        } else {
            prelim_metrics
        };

        rt.scroll_y = rt.scroll_y.clamp(0, metrics.max_scroll);
        let selected_indices: HashSet<usize> = rt
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| {
                if rt.selected_keys.contains(&it.key_id) {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        let pressed_idx = rt
            .pressed_item_key
            .as_ref()
            .and_then(|k| rt.items.iter().position(|it| &it.key_id == k));

        Some((
            rt.hwnd,
            fence,
            rt.items.clone(),
            rt.portal_missing,
            eng.config.pinned_items.clone(),
            eng.config.theme,
            effective_fence_opacity_pct(eng.config.opacity_pct, eng.peek_topmost_until),
            metrics,
            actual_win_h,
            is_collapsed_visual,
            rt.scroll_y,
            rt.hovered_item,
            selected_indices,
            pressed_idx,
            rt.marquee_rect,
            rt.hovered_header_btn,
            rt.drop_slot,
            rt.flash_highlight,
        ))
    });

    if let Some((
        hwnd,
        fence,
        items,
        portal_missing,
        pinned_set,
        theme,
        opacity_pct,
        metrics,
        actual_win_h,
        is_collapsed_visual,
        scroll_y,
        hovered_item,
        selected_indices,
        pressed_item,
        marquee_rect,
        hovered_header_btn,
        drop_highlight_slot,
        flash_highlight,
    )) = snapshot
    {
        let inp = FenceRenderInput {
            fence: &fence,
            items: &items,
            portal_missing,
            pinned_set: &pinned_set,
            theme,
            opacity_pct,
            metrics: &metrics,
            is_collapsed_visual,
            scroll_y,
            hovered_item,
            selected_indices: &selected_indices,
            pressed_item,
            marquee_rect,
            hovered_header_btn,
            drop_highlight_slot,
            flash_highlight,
        };
        let ok = render_and_present_fence(hwnd, fence.x, fence.y, fence.w, actual_win_h, &inp);
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                        rt.last_present_ok = ok;
                    }
                }
            }
        });
        ok
    } else {
        false
    }
}

fn compute_fence_metrics(
    f: &FenceGroup,
    rt: &FenceRuntime,
    icon_scale: IconScaleMode,
    is_collapsed_visual: bool,
) -> FenceLayoutMetrics {
    let has_back = match &f.kind {
        FenceKind::FolderPortal {
            root_path,
            current_path,
        } => !is_portal_at_root(root_path, current_path),
        _ => false,
    };
    let prelim = FenceLayoutMetrics::compute(f.w, f.h, rt.dpi, icon_scale, rt.items.len(), has_back);
    if is_collapsed_visual {
        FenceLayoutMetrics::compute(
            f.w,
            prelim.rolled_win_h,
            rt.dpi,
            icon_scale,
            rt.items.len(),
            has_back,
        )
    } else {
        prelim
    }
}

/// 按系统真实顶层窗口 Z-Order 判定屏幕坐标点命中的可见普通栅栏及目标插槽：
/// - 兼容无主栅栏窗口处于全局 `HWND_BOTTOM`（可能排在 `desk_host` 之前或之后）；
/// - 遇到 `desk_host` 时记录 `saw_desk_host = true` 并继续向下查找我方可见栅栏，而排在 `desk_host` 下方的非我方系统背景层不再算作遮挡。
fn resolve_drop_target_in_engine(eng: &SharedDesktopEngine, scr_pt: POINT) -> Option<(u32, usize, u32)> {
    const GWL_EXSTYLE: i32 = -20;
    if !are_fences_effectively_visible(eng) {
        return None;
    }
    let desk_host = find_desktop_host_hwnd();
    let mut saw_desk_host = false;
    unsafe {
        let mut cur = GetTopWindow(0);
        let mut steps = 0usize;
        while cur != 0 && steps < 4096 {
            steps += 1;
            if cur == eng.ghost_hwnd {
                cur = GetWindow(cur, GW_HWNDNEXT);
                continue;
            }
            if desk_host != 0 && cur == desk_host {
                saw_desk_host = true;
                cur = GetWindow(cur, GW_HWNDNEXT);
                continue;
            }
            if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                if let Some(&fid) = eng.hwnd_to_id.get(&cur) {
                    if let (Some(f), Some(rt)) = (
                        eng.config.fences.iter().find(|f| f.id == fid),
                        eng.runtimes.get(&fid),
                    ) {
                        let is_col = f.rolled_up && !rt.hover_expanded;
                        let m = compute_fence_metrics(f, rt, eng.config.icon_scale, is_col);
                        let lx = scr_pt.x - f.x;
                        let ly = scr_pt.y - f.y;
                        if m.card_rect.contains(lx, ly) {
                            if f.kind.is_portal() {
                                return None;
                            }
                            let slot = if is_col {
                                rt.items.len()
                            } else {
                                m.hit_drop_slot(lx, ly, rt.scroll_y, rt.items.len())
                            };
                            return Some((f.id, slot, rt.dpi));
                        }
                    }
                } else if !saw_desk_host {
                    let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                    if (ex & WS_EX_TRANSPARENT) == 0 && !is_window_dwm_cloaked(cur) {
                        let mut wrc = RECT::default();
                        if GetWindowRect(cur, &mut wrc) != 0 && wrc.contains(scr_pt.x, scr_pt.y) {
                            // 被排在桌面宿主之上的普通应用窗口或任务栏遮挡，停止向下命中
                            return None;
                        }
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
        }
    }
    None
}

/// 判定屏幕坐标 `scr_pt` 是否落在未被任何栅栏卡片（无论排在 `desk_host` 前后）及任何前台窗口遮挡的真实桌面宿主壁纸区域
fn is_point_on_exposed_desktop_surface(eng: &SharedDesktopEngine, scr_pt: POINT) -> bool {
    const GWL_EXSTYLE: i32 = -20;
    let mons = enumerate_monitors();
    let in_work_area = mons.iter().any(|m| {
        scr_pt.x >= m.work_x
            && scr_pt.x < m.work_x + m.work_w
            && scr_pt.y >= m.work_y
            && scr_pt.y < m.work_y + m.work_h
    });
    if !in_work_area {
        return false;
    }

    let desk_host = find_desktop_host_hwnd();
    if desk_host == 0 {
        return false;
    }
    let fences_vis = are_fences_effectively_visible(eng);
    let mut saw_desk_host = false;

    unsafe {
        let mut cur = GetTopWindow(0);
        let mut steps = 0usize;
        while cur != 0 && steps < 4096 {
            steps += 1;
            if cur == eng.ghost_hwnd {
                cur = GetWindow(cur, GW_HWNDNEXT);
                continue;
            }
            if cur == desk_host {
                saw_desk_host = true;
                cur = GetWindow(cur, GW_HWNDNEXT);
                continue;
            }
            if IsWindowVisible(cur) != 0 && IsIconic(cur) == 0 {
                if let Some(&fid) = eng.hwnd_to_id.get(&cur) {
                    if fences_vis {
                        if let (Some(f), Some(rt)) = (
                            eng.config.fences.iter().find(|f| f.id == fid),
                            eng.runtimes.get(&fid),
                        ) {
                            let is_col = f.rolled_up && !rt.hover_expanded;
                            let m = compute_fence_metrics(f, rt, eng.config.icon_scale, is_col);
                            let lx = scr_pt.x - f.x;
                            let ly = scr_pt.y - f.y;
                            if m.card_rect.contains(lx, ly) {
                                return false;
                            }
                        }
                    }
                } else if !saw_desk_host {
                    let ex = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                    if (ex & WS_EX_TRANSPARENT) == 0 && !is_window_dwm_cloaked(cur) {
                        let mut wrc = RECT::default();
                        if GetWindowRect(cur, &mut wrc) != 0 && wrc.contains(scr_pt.x, scr_pt.y) {
                            return false;
                        }
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
        }
    }
    saw_desk_host
}

fn hit_test_resize_edge(
    x: i32,
    y: i32,
    m: &FenceLayoutMetrics,
    locked: bool,
    collapsed: bool,
) -> Option<ResizeEdge> {
    if locked || collapsed {
        return None;
    }
    let b = (6.0 * m.scale).round() as i32;
    let c = &m.card_rect;
    if x < c.left - b || x > c.right + b || y < c.top - b || y > c.bottom + b {
        return None;
    }
    let on_l = (x - c.left).abs() <= b;
    let on_r = (x - c.right).abs() <= b;
    let on_t = (y - c.top).abs() <= b;
    let on_b = (y - c.bottom).abs() <= b;

    match (on_l, on_r, on_t, on_b) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (_, true, true, _) => Some(ResizeEdge::TopRight),
        (true, _, _, true) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Left),
        (_, true, _, _) => Some(ResizeEdge::Right),
        (_, _, true, _) => Some(ResizeEdge::Top),
        (_, _, _, true) => Some(ResizeEdge::Bottom),
        _ => None,
    }
}

fn apply_magnetic_snap(
    moving_id: u32,
    cand_rc: RECT,
    scale: f32,
    others: &[(u32, RECT)],
    monitors: &[MonitorInfo],
) -> (i32, i32) {
    let mut x = cand_rc.left;
    let mut y = cand_rc.top;
    let w = cand_rc.width();
    let vis_h = cand_rc.height();
    let thresh = (12.0 * scale).round() as i32;
    let gap = (12.0 * scale).round() as i32;

    if let Some(mon) = monitors.iter().find(|m| {
        let cx = x + w / 2;
        let cy = y + vis_h / 2;
        cx >= m.x && cx < m.x + m.w && cy >= m.y && cy < m.y + m.h
    }) {
        let margin = (18.0 * mon.scale()).round() as i32;
        if (x - (mon.work_x + margin)).abs() <= thresh {
            x = mon.work_x + margin;
        } else if ((x + w) - (mon.work_x + mon.work_w - margin)).abs() <= thresh {
            x = mon.work_x + mon.work_w - margin - w;
        }
        if (y - (mon.work_y + margin)).abs() <= thresh {
            y = mon.work_y + margin;
        } else if ((y + vis_h) - (mon.work_y + mon.work_h - margin)).abs() <= thresh {
            y = mon.work_y + mon.work_h - margin - vis_h;
        }
    }

    for &(oid, orc) in others {
        if oid == moving_id {
            continue;
        }
        if (x - orc.left).abs() <= thresh {
            x = orc.left;
        } else if ((x + w) - orc.right).abs() <= thresh {
            x = orc.right - w;
        } else if (x - (orc.right + gap)).abs() <= thresh {
            x = orc.right + gap;
        } else if ((x + w) - (orc.left - gap)).abs() <= thresh {
            x = orc.left - gap - w;
        }

        if (y - orc.top).abs() <= thresh {
            y = orc.top;
        } else if ((y + vis_h) - orc.bottom).abs() <= thresh {
            y = orc.bottom - vis_h;
        } else if (y - (orc.bottom + gap)).abs() <= thresh {
            y = orc.bottom + gap;
        } else if ((y + vis_h) - (orc.top - gap)).abs() <= thresh {
            y = orc.top - gap - vis_h;
        }
    }

    (x, y)
}

unsafe extern "system" fn fence_wnd_proc(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_WINDOWPOSCHANGING => {
            // 核心铁锁：
            // 1) 1分钟置顶悬浮态锁定在 HWND_TOPMOST；
            // 2) 内部桌面宿主 Z 序同步函数 (`reconcile_fence_z_order_with_desktop`) 精准放行；
            // 3) 其余常态下直接置位 SWP_NOZORDER：平时点栅栏不上浮压住浏览器/IDE，
            //    点击右下角“显示桌面”/Win+D 后点栅栏也不会被打回壁纸下方！
            let wpos = lp as *mut WINDOWPOS;
            if !wpos.is_null() && ((*wpos).flags & SWP_NOZORDER) == 0 {
                if is_peek_topmost_active() {
                    (*wpos).hwndInsertAfter = HWND_TOPMOST;
                } else if !is_internal_z_sync_active() {
                    (*wpos).flags |= SWP_NOZORDER;
                }
            }
            0
        }
        WM_SYSCOMMAND => {
            // 防止系统“全部最小化 (Win+M)”等命令把桌面栅栏最小化消失
            if (wp & 0xFFF0) == SC_MINIMIZE {
                0
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_KEYDOWN => {
            handle_fence_keydown(hwnd, wp);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            cancel_active_gesture_for(Some(hwnd));
            0
        }
        WM_NCDESTROY => {
            revoke_fence_ole_drop_target(hwnd);
            cancel_active_gesture_for(Some(hwnd));
            DEFERRED_DPI_QUEUE.with(|q| {
                if let Ok(mut map) = q.try_borrow_mut() {
                    map.remove(&hwnd);
                }
            });
            PENDING_OLE_DROPS.with(|q| {
                if let Ok(mut map) = q.try_borrow_mut() {
                    map.remove(&hwnd);
                }
            });
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(fid) = eng.hwnd_to_id.remove(&hwnd) {
                            if eng.runtimes.get(&fid).map(|r| r.hwnd) == Some(hwnd) {
                                eng.runtimes.remove(&fid);
                            }
                        }
                    }
                }
            });
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF).max(96) as u32;
            let suggested = *(lp as *const RECT);
            apply_or_defer_fence_dpi(hwnd, new_dpi, suggested);
            0
        }
        WM_APP_DEFERRED_DPI => {
            let deferred = DEFERRED_DPI_QUEUE.with(|q| {
                q.try_borrow_mut()
                    .ok()
                    .and_then(|mut map| map.remove(&hwnd))
            });
            if let Some((dpi, rc)) = deferred {
                apply_or_defer_fence_dpi(hwnd, dpi, rc);
            }
            0
        }
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
            let mut cursor_id = IDC_ARROW;

            ENGINE.with(|cell| {
                if let Ok(b) = cell.try_borrow() {
                    if let Some(eng) = b.as_ref() {
                        if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                            if let (Some(f), Some(rt)) = (
                                eng.config.fences.iter().find(|f| f.id == fid),
                                eng.runtimes.get(&fid),
                            ) {
                                let is_col = f.rolled_up && !rt.hover_expanded;
                                let m = compute_fence_metrics(f, rt, eng.config.icon_scale, is_col);
                                if let Some(edge) =
                                    hit_test_resize_edge(pt.x, pt.y, &m, f.locked, is_col)
                                {
                                    cursor_id = match edge {
                                        ResizeEdge::Left | ResizeEdge::Right => IDC_SIZEWE,
                                        ResizeEdge::Top | ResizeEdge::Bottom => IDC_SIZENS,
                                        ResizeEdge::TopLeft | ResizeEdge::BottomRight => {
                                            IDC_SIZENWSE
                                        }
                                        ResizeEdge::TopRight | ResizeEdge::BottomLeft => {
                                            IDC_SIZENESW
                                        }
                                    };
                                } else if rt.hovered_header_btn.is_some()
                                    || rt.hovered_item.is_some()
                                {
                                    cursor_id = IDC_HAND;
                                }
                            }
                        }
                    }
                }
            });
            let _ = SetCursor(LoadCursorW(0, std::ptr::without_provenance(cursor_id)));
            1
        }
        WM_MOUSEMOVE => {
            handle_fence_mouse_move(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            0
        }
        WM_MOUSELEAVE => {
            let mut repaint_id = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                            if let Some(rt) = eng.runtimes.get_mut(&fid) {
                                rt.tracking_leave = false;
                                if rt.hovered_item.is_some() || rt.hovered_header_btn.is_some() {
                                    rt.hovered_item = None;
                                    rt.hovered_header_btn = None;
                                    repaint_id = Some(fid);
                                }
                            }
                        }
                    }
                }
            });
            if let Some(fid) = repaint_id {
                repaint_single_fence(fid);
            }
            0
        }
        WM_LBUTTONDOWN => {
            handle_fence_lbutton_down(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            0
        }
        WM_LBUTTONUP => {
            handle_fence_lbutton_up(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            0
        }
        WM_LBUTTONDBLCLK => {
            handle_fence_lbutton_dblclk(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            0
        }
        WM_RBUTTONUP => {
            handle_fence_rbutton_up(hwnd, get_x_lparam(lp), get_y_lparam(lp));
            0
        }
        WM_MOUSEWHEEL => {
            let delta = get_wheel_delta(wp) as i32;
            let mut repaint_id = None;
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                            if let (Some(f), Some(rt)) = (
                                eng.config.fences.iter().find(|f| f.id == fid),
                                eng.runtimes.get_mut(&fid),
                            ) {
                                if !(f.rolled_up && !rt.hover_expanded) {
                                    let step = (46.0 * (rt.dpi as f32 / 96.0)).round() as i32;
                                    rt.scroll_y = (rt.scroll_y - (delta * step) / 120).max(0);
                                    repaint_id = Some(fid);
                                }
                            }
                        }
                    }
                }
            });
            if let Some(fid) = repaint_id {
                repaint_single_fence(fid);
            }
            0
        }
        WM_DROPFILES => {
            handle_external_drop_files(hwnd, wp as HDROP);
            0
        }
        WM_APP_EXTERNAL_OLE_DROP => {
            let queued = PENDING_OLE_DROPS.with(|q| {
                q.try_borrow_mut()
                    .ok()
                    .and_then(|mut map| map.remove(&hwnd))
                    .unwrap_or_default()
            });
            for payload in queued {
                handle_external_ole_drop_payload(hwnd, payload);
            }
            0
        }
        WM_TIMER => {
            if wp == TIMER_ROLL_HOVER_GUARD {
                let mut collapse_fid = None;
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let mut wrc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wrc);
                if !wrc.contains(cur.x, cur.y) {
                    ENGINE.with(|cell| {
                        if let Ok(mut b) = cell.try_borrow_mut() {
                            if let Some(eng) = b.as_mut() {
                                if matches!(eng.gesture, ActiveGesture::None) {
                                    if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                                        if let Some(rt) = eng.runtimes.get_mut(&fid) {
                                            rt.hover_expanded = false;
                                            rt.hovered_item = None;
                                            collapse_fid = Some(fid);
                                        }
                                    }
                                }
                            }
                        }
                    });
                    if let Some(fid) = collapse_fid {
                        let _ = KillTimer(hwnd, TIMER_ROLL_HOVER_GUARD);
                        repaint_single_fence(fid);
                    }
                }
            } else if wp == TIMER_FLASH_CLEAR {
                let _ = KillTimer(hwnd, TIMER_FLASH_CLEAR);
                let mut fid_opt = None;
                ENGINE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(eng) = b.as_mut() {
                            if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                                if let Some(rt) = eng.runtimes.get_mut(&fid) {
                                    rt.flash_highlight = false;
                                    rt.hover_expanded = false;
                                    fid_opt = Some(fid);
                                }
                            }
                        }
                    }
                });
                if let Some(fid) = fid_opt {
                    repaint_single_fence(fid);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe fn apply_or_defer_fence_dpi(hwnd: HWND, new_dpi: u32, suggested: RECT) {
    let monitors = enumerate_monitors();
    let (cur_exact_key, _, _) = compute_display_topology_keys(&monitors);
    let mut fid_opt = None;
    let mut need_repaint = false;
    let mut notify_topology_ctrl: HWND = 0;
    let applied = ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                let topology_changed = !eng.config.active_layout_key.is_empty()
                    && eng.config.active_layout_key != cur_exact_key;
                if topology_changed {
                    notify_topology_ctrl = eng.control_notify_hwnd;
                }
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    fid_opt = Some(fid);
                    // 栅栏位置与宽高 (f.x, f.y, f.w, f.h) 始终以本程序维护的物理像素拓扑档案为唯一权威，
                    // 严禁采信系统在窗口跨 DPI 屏切换/复位时下发的 suggested 缩放矩形（否则会被双重乘以 0.8x/1.25x 导致尺寸错乱）！
                    if let Some(rt) = eng.runtimes.get_mut(&fid) {
                        if rt.dpi != new_dpi {
                            rt.dpi = new_dpi;
                            need_repaint = true;
                        }
                    }
                    if !need_repaint {
                        if let (Some(f), Some(rt)) = (
                            eng.config.fences.iter().find(|f| f.id == fid),
                            eng.runtimes.get(&fid),
                        ) {
                            let is_col = f.rolled_up && !rt.hover_expanded;
                            let exp_h = if is_col {
                                compute_fence_metrics(f, rt, eng.config.icon_scale, true).rolled_win_h
                            } else {
                                f.h
                            };
                            let mut wrc = RECT::default();
                            if GetWindowRect(hwnd, &mut wrc) != 0
                                && (wrc.left != f.x
                                    || wrc.top != f.y
                                    || wrc.width() != f.w
                                    || wrc.height() != exp_h)
                            {
                                need_repaint = true;
                            }
                        }
                    }
                }
            }
            true
        } else {
            false
        }
    });

    if !applied {
        DEFERRED_DPI_QUEUE.with(|q| {
            if let Ok(mut map) = q.try_borrow_mut() {
                map.insert(hwnd, (new_dpi, suggested));
            }
        });
        let _ = PostMessageW(hwnd, WM_APP_DEFERRED_DPI, 0, 0);
        return;
    }
    if notify_topology_ctrl != 0 {
        let _ = PostMessageW(notify_topology_ctrl, WM_APP_DISPLAY_TOPOLOGY_DIRTY, 0, 0);
        return;
    }
    if need_repaint {
        if let Some(fid) = fid_opt {
            repaint_single_fence(fid);
        }
    }
}

unsafe fn handle_fence_mouse_move(hwnd: HWND, cx: i32, cy: i32) {
    let mut scr_pt = POINT { x: cx, y: cy };
    let _ = ClientToScreen(hwnd, &mut scr_pt);

    let mut to_repaint: Vec<u32> = Vec::new();
    let mut ghost_draw: Option<(HWND, DesktopEntry, usize, u32, i32)> = None;
    let mut start_hover_timer = false;

    ENGINE.with(|cell| {
        let Ok(mut b) = cell.try_borrow_mut() else {
            return;
        };
        let Some(eng) = b.as_mut() else {
            return;
        };

        match eng.gesture.clone() {
            ActiveGesture::MovingCard {
                start_cursor,
                orig_x,
                orig_y,
                ..
            } => {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    let dx = scr_pt.x - start_cursor.x;
                    let dy = scr_pt.y - start_cursor.y;
                    let mut nx = orig_x + dx;
                    let mut ny = orig_y + dy;

                    let dpi = eng.runtimes.get(&fid).map(|r| r.dpi).unwrap_or(96);
                    let scale = (dpi as f32) / 96.0;
                    let (w, vis_h) = eng
                        .config
                        .fences
                        .iter()
                        .find(|f| f.id == fid)
                        .map(|f| {
                            let vh = if f.rolled_up {
                                (42.0 * scale).round() as i32
                            } else {
                                f.h
                            };
                            (f.w, vh)
                        })
                        .unwrap_or((300, 200));

                    if eng.config.snap_enabled {
                        let others: Vec<(u32, RECT)> = eng
                            .config
                            .fences
                            .iter()
                            .map(|f| {
                                let odpi = eng.runtimes.get(&f.id).map(|r| r.dpi).unwrap_or(96);
                                let ovh = if f.rolled_up {
                                    (42.0 * (odpi as f32 / 96.0)).round() as i32
                                } else {
                                    f.h
                                };
                                (
                                    f.id,
                                    RECT {
                                        left: f.x,
                                        top: f.y,
                                        right: f.x + f.w,
                                        bottom: f.y + ovh,
                                    },
                                )
                            })
                            .collect();
                        let mons = enumerate_monitors();
                        let cand_rc = RECT {
                            left: nx,
                            top: ny,
                            right: nx + w,
                            bottom: ny + vis_h,
                        };
                        let (sx, sy) =
                            apply_magnetic_snap(fid, cand_rc, scale, &others, &mons);
                        nx = sx;
                        ny = sy;
                    }

                    if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fid) {
                        if f.x != nx || f.y != ny {
                            f.x = nx;
                            f.y = ny;
                            to_repaint.push(fid);
                        }
                    }
                }
                return;
            }
            ActiveGesture::ResizingCard {
                edge,
                start_cursor,
                orig_rc,
                ..
            } => {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    let dpi = eng.runtimes.get(&fid).map(|r| r.dpi).unwrap_or(96);
                    let s = (dpi as f32) / 96.0;
                    let min_w = (220.0 * s).round() as i32;
                    let min_h = (140.0 * s).round() as i32;
                    let max_w = 4096;
                    let max_h = 3072;
                    let dx = scr_pt.x - start_cursor.x;
                    let dy = scr_pt.y - start_cursor.y;
                    let mut l = orig_rc.left;
                    let mut t = orig_rc.top;
                    let mut r = orig_rc.right;
                    let mut btm = orig_rc.bottom;

                    if matches!(
                        edge,
                        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
                    ) {
                        l = (orig_rc.left + dx).clamp(orig_rc.right - max_w, orig_rc.right - min_w);
                    }
                    if matches!(
                        edge,
                        ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight
                    ) {
                        r = (orig_rc.right + dx).clamp(orig_rc.left + min_w, orig_rc.left + max_w);
                    }
                    if matches!(
                        edge,
                        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
                    ) {
                        t = (orig_rc.top + dy)
                            .clamp(orig_rc.bottom - max_h, orig_rc.bottom - min_h);
                    }
                    if matches!(
                        edge,
                        ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight
                    ) {
                        btm = (orig_rc.bottom + dy).clamp(orig_rc.top + min_h, orig_rc.top + max_h);
                    }

                    if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fid) {
                        f.x = l;
                        f.y = t;
                        f.w = r - l;
                        f.h = btm - t;
                        to_repaint.push(fid);
                    }
                }
                return;
            }
            ActiveGesture::MarqueeSelecting {
                fence_id,
                start_cx,
                start_content_y,
                ctrl_toggle,
                shift_add,
                base_selected,
                ..
            } => {
                if let (Some(f), Some(rt)) = (
                    eng.config.fences.iter().find(|f| f.id == fence_id).cloned(),
                    eng.runtimes.get_mut(&fence_id),
                ) {
                    let is_col = f.rolled_up && !rt.hover_expanded;
                    if !is_col {
                        let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, false);
                        // 鼠标拖到上下边缘外侧时支持平滑滚屏跨页框选
                        let edge_step = (18.0 * m.scale).round() as i32;
                        if cy > m.content_rect.bottom && m.max_scroll > 0 {
                            rt.scroll_y = (rt.scroll_y + edge_step).min(m.max_scroll);
                        } else if cy < m.content_rect.top && rt.scroll_y > 0 {
                            rt.scroll_y = (rt.scroll_y - edge_step).max(0);
                        }

                        let anchor_cy = start_content_y - rt.scroll_y;
                        let cur_cx = cx.clamp(m.content_rect.left, m.content_rect.right);
                        let cur_cy = cy.clamp(m.content_rect.top, m.content_rect.bottom);
                        let mq_raw = RECT {
                            left: start_cx,
                            top: anchor_cy,
                            right: cur_cx,
                            bottom: cur_cy,
                        };
                        let hits = m.hit_test_marquee(mq_raw, rt.scroll_y, rt.items.len());
                        let mut next_sel = if ctrl_toggle || shift_add {
                            base_selected
                        } else {
                            HashSet::new()
                        };
                        for idx in hits {
                            if let Some(it) = rt.items.get(idx) {
                                if ctrl_toggle {
                                    if !next_sel.remove(&it.key_id) {
                                        next_sel.insert(it.key_id.clone());
                                    }
                                } else {
                                    next_sel.insert(it.key_id.clone());
                                }
                            }
                        }
                        rt.selected_keys = next_sel;
                        rt.marquee_rect = Some(mq_raw);
                        to_repaint.push(fence_id);
                    }
                }
                return;
            }
            ActiveGesture::PendingItemDrag {
                owner_hwnd,
                item_key_id,
                start_cursor,
                ..
            } => {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    let s = eng
                        .runtimes
                        .get(&fid)
                        .map(|r| r.dpi as f32 / 96.0)
                        .unwrap_or(1.0);
                    let thresh_sq = ((7.0 * s).round() as i32).pow(2).max(36);
                    let dist_sq =
                        (scr_pt.x - start_cursor.x).pow(2) + (scr_pt.y - start_cursor.y).pow(2);
                    if dist_sq >= thresh_sq {
                        let can_drag = eng
                            .config
                            .fences
                            .iter()
                            .find(|f| f.id == fid)
                            .map(|f| !f.kind.is_portal())
                            .unwrap_or(false);
                        if can_drag {
                            let drag_pack = eng.runtimes.get_mut(&fid).and_then(|rt| {
                                rt.pressed_item_key = None;
                                let lead = rt
                                    .items
                                    .iter()
                                    .find(|it| it.key_id == item_key_id)
                                    .cloned()?;
                                let mut batch: Vec<DesktopEntry> = if rt.selected_keys.contains(&item_key_id)
                                {
                                    rt.items
                                        .iter()
                                        .filter(|it| rt.selected_keys.contains(&it.key_id))
                                        .cloned()
                                        .collect()
                                } else {
                                    rt.selected_keys.clear();
                                    rt.selected_keys.insert(lead.key_id.clone());
                                    vec![lead.clone()]
                                };
                                if batch.is_empty() {
                                    batch.push(lead.clone());
                                }
                                Some((lead, batch))
                            });
                            if let Some((lead_entry, entries)) = drag_pack {
                                let hit = resolve_drop_target_in_engine(eng, scr_pt)
                                    .map(|(tid, slot, _)| (tid, slot));
                                eng.gesture = ActiveGesture::DraggingItem {
                                    owner_hwnd,
                                    src_fence_id: fid,
                                    lead_entry,
                                    entries,
                                    preview_target: hit,
                                };
                                to_repaint.push(fid);
                            } else {
                                eng.gesture = ActiveGesture::None;
                            }
                        }
                    }
                }
            }
            ActiveGesture::DraggingItem {
                owner_hwnd,
                src_fence_id,
                lead_entry,
                entries,
                preview_target: prev_target,
            } => {
                let resolved = resolve_drop_target_in_engine(eng, scr_pt);
                let new_target = resolved.map(|(tid, slot, _)| (tid, slot));
                let dpi = resolved
                    .map(|(_, _, d)| d)
                    .or_else(|| eng.runtimes.get(&src_fence_id).map(|r| r.dpi))
                    .unwrap_or(96);
                let accent = eng
                    .config
                    .fences
                    .iter()
                    .find(|f| f.id == src_fence_id)
                    .map(|f| f.accent_rgb)
                    .unwrap_or(0x38BDF8);

                if prev_target.map(|x| x.0) != new_target.map(|x| x.0) {
                    if let Some((old_id, _)) = prev_target {
                        if let Some(rt) = eng.runtimes.get_mut(&old_id) {
                            rt.drop_slot = None;
                            to_repaint.push(old_id);
                        }
                    }
                }
                if let Some((tid, slot)) = new_target {
                    if let Some(rt) = eng.runtimes.get_mut(&tid) {
                        if rt.drop_slot != Some(slot) {
                            rt.drop_slot = Some(slot);
                            to_repaint.push(tid);
                        }
                    }
                }

                let drag_cnt = entries.len().max(1);
                eng.gesture = ActiveGesture::DraggingItem {
                    owner_hwnd,
                    src_fence_id,
                    lead_entry: lead_entry.clone(),
                    entries,
                    preview_target: new_target,
                };
                let gsz = (68.0 * (dpi.max(96) as f32 / 96.0)).round() as i32;
                ghost_draw = Some((eng.ghost_hwnd, lead_entry, drag_cnt, accent, gsz));
                return;
            }
            ActiveGesture::None => {}
        }

        let Some(&fid) = eng.hwnd_to_id.get(&hwnd) else {
            return;
        };
        let Some(f) = eng.config.fences.iter().find(|f| f.id == fid).cloned() else {
            return;
        };
        let Some(rt) = eng.runtimes.get_mut(&fid) else {
            return;
        };

        if !rt.tracking_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            rt.tracking_leave = true;
        }

        if f.rolled_up && eng.config.hover_expand_rollup && !rt.hover_expanded {
            rt.hover_expanded = true;
            start_hover_timer = true;
            to_repaint.push(fid);
        }

        let is_col = f.rolled_up && !rt.hover_expanded;
        let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, is_col);
        let new_hbtn = m
            .header_buttons
            .iter()
            .find(|(_, rc)| rc.contains(cx, cy))
            .map(|(k, _)| *k);
        let new_item = if !is_col && new_hbtn.is_none() {
            m.hit_test_item(cx, cy, rt.scroll_y, rt.items.len())
        } else {
            None
        };

        if new_hbtn != rt.hovered_header_btn || new_item != rt.hovered_item {
            rt.hovered_header_btn = new_hbtn;
            rt.hovered_item = new_item;
            if !to_repaint.contains(&fid) {
                to_repaint.push(fid);
            }
        }
    });

    if start_hover_timer {
        let _ = SetTimer(hwnd, TIMER_ROLL_HOVER_GUARD, 140, 0);
    }

    if let Some((ghw, entry, drag_cnt, accent, gsz)) = ghost_draw {
        if ghw != 0 {
            let _ = ShowWindow(ghw, SW_SHOWNOACTIVATE);
            render_and_present_drag_ghost(ghw, scr_pt.x, scr_pt.y, gsz, &entry, drag_cnt, accent);
        }
    }

    for fid in to_repaint {
        repaint_single_fence(fid);
    }
}

unsafe fn handle_fence_lbutton_down(hwnd: HWND, cx: i32, cy: i32) {
    let mut scr_pt = POINT { x: cx, y: cy };
    let _ = ClientToScreen(hwnd, &mut scr_pt);
    let ctrl_down = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
    let shift_down = (GetKeyState(VK_SHIFT) as u16 & 0x8000) != 0;
    let mut capture = false;
    let mut repaint_ids = Vec::new();

    ENGINE.with(|cell| {
        let Ok(mut b) = cell.try_borrow_mut() else {
            return;
        };
        let Some(eng) = b.as_mut() else {
            return;
        };
        let Some(&fid) = eng.hwnd_to_id.get(&hwnd) else {
            return;
        };
        // 清除其他栅栏的旧选中项与选框
        for (&oid, ort) in eng.runtimes.iter_mut() {
            if oid != fid && (!ort.selected_keys.is_empty() || ort.marquee_rect.is_some()) {
                ort.selected_keys.clear();
                ort.marquee_rect = None;
                repaint_ids.push(oid);
            }
        }
        let Some(f) = eng.config.fences.iter().find(|f| f.id == fid).cloned() else {
            return;
        };
        let Some(rt) = eng.runtimes.get_mut(&fid) else {
            return;
        };

        let is_col = f.rolled_up && !rt.hover_expanded;
        let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, is_col);

        if let Some(edge) = hit_test_resize_edge(cx, cy, &m, f.locked, is_col) {
            eng.gesture = ActiveGesture::ResizingCard {
                owner_hwnd: hwnd,
                edge,
                start_cursor: scr_pt,
                orig_rc: RECT {
                    left: f.x,
                    top: f.y,
                    right: f.x + f.w,
                    bottom: f.y + f.h,
                },
            };
            capture = true;
            return;
        }

        if let Some((btn, _)) = m
            .header_buttons
            .iter()
            .find(|(_, rc)| rc.contains(cx, cy))
        {
            rt.pressed_header_btn = Some(*btn);
            capture = true;
            return;
        }
        rt.pressed_header_btn = None;

        if cy >= m.card_rect.top && cy <= m.card_rect.top + m.header_h {
            if !f.locked {
                eng.gesture = ActiveGesture::MovingCard {
                    owner_hwnd: hwnd,
                    start_cursor: scr_pt,
                    orig_x: f.x,
                    orig_y: f.y,
                };
                capture = true;
            }
            return;
        }

        if !is_col {
            if let Some(idx) = m.hit_test_item(cx, cy, rt.scroll_y, rt.items.len()) {
                if let Some(it) = rt.items.get(idx) {
                    let kid = it.key_id.clone();
                    let modifier_click = ctrl_down || shift_down;
                    let mut collapse_to_single_on_click = false;

                    if shift_down {
                        let anchor_idx = rt
                            .anchor_item_key
                            .as_ref()
                            .and_then(|ak| rt.items.iter().position(|x| &x.key_id == ak))
                            .unwrap_or(idx);
                        if !ctrl_down {
                            rt.selected_keys.clear();
                        }
                        let lo = anchor_idx.min(idx);
                        let hi = anchor_idx.max(idx);
                        for r_it in &rt.items[lo..=hi] {
                            rt.selected_keys.insert(r_it.key_id.clone());
                        }
                        if rt.anchor_item_key.is_none() {
                            rt.anchor_item_key = Some(kid.clone());
                        }
                    } else if ctrl_down {
                        if !rt.selected_keys.remove(&kid) {
                            rt.selected_keys.insert(kid.clone());
                        }
                        rt.anchor_item_key = Some(kid.clone());
                    } else if rt.selected_keys.contains(&kid) && rt.selected_keys.len() > 1 {
                        // 在已多选组中的某项上按下左键：保留多选组以便直接整体拖走；若仅单击原地松开再收敛为单选
                        collapse_to_single_on_click = true;
                        rt.anchor_item_key = Some(kid.clone());
                    } else {
                        rt.selected_keys.clear();
                        rt.selected_keys.insert(kid.clone());
                        rt.anchor_item_key = Some(kid.clone());
                    }

                    rt.pressed_item_key = Some(kid.clone());
                    if !modifier_click {
                        rt.last_click_key = Some((kid.clone(), Instant::now()));
                    } else {
                        rt.last_click_key = None;
                    }
                    eng.gesture = ActiveGesture::PendingItemDrag {
                        owner_hwnd: hwnd,
                        item_key_id: kid,
                        start_cursor: scr_pt,
                        collapse_to_single_on_click,
                        modifier_click,
                    };
                    capture = true;
                    repaint_ids.push(fid);
                }
            } else if m.card_rect.contains(cx, cy)
                && cy > m.card_rect.top + m.header_h
                && m.content_rect.width() > 0
                && m.content_rect.height() > 0
            {
                // 点击在有效非零高度卡片内容区或图标间隙处：启动橡皮筋拉框多选！
                let base_selected = if ctrl_down || shift_down {
                    rt.selected_keys.clone()
                } else {
                    rt.selected_keys.clear();
                    HashSet::new()
                };
                let start_cx = cx.clamp(m.content_rect.left, m.content_rect.right);
                let start_cy = cy.clamp(m.content_rect.top, m.content_rect.bottom);
                rt.marquee_rect = Some(RECT {
                    left: start_cx,
                    top: start_cy,
                    right: start_cx,
                    bottom: start_cy,
                });
                eng.gesture = ActiveGesture::MarqueeSelecting {
                    owner_hwnd: hwnd,
                    fence_id: fid,
                    start_cx,
                    start_content_y: start_cy + rt.scroll_y,
                    ctrl_toggle: ctrl_down,
                    shift_add: shift_down && !ctrl_down,
                    base_selected,
                };
                capture = true;
                repaint_ids.push(fid);
            } else if !rt.selected_keys.is_empty() {
                rt.selected_keys.clear();
                repaint_ids.push(fid);
            }
        }
    });

    let _ = SetFocus(hwnd);
    if capture {
        let _ = SetCapture(hwnd);
    }
    for fid in repaint_ids {
        repaint_single_fence(fid);
    }
}

unsafe fn handle_fence_lbutton_up(hwnd: HWND, cx: i32, cy: i32) {
    let mut scr_pt = POINT { x: cx, y: cy };
    let _ = ClientToScreen(hwnd, &mut scr_pt);

    enum DeferredClick {
        None,
        OpenItem(Box<(u32, FenceGroup, DesktopEntry)>),
        OpenMoreMenu(u32, POINT),
        MoveBetweenFences(Box<(u32, u32, usize, Vec<DesktopEntry>)>),
        MoveToNativeDesktop(Box<(u32, Vec<DesktopEntry>, POINT)>),
    }

    let mut deferred = DeferredClick::None;
    let mut full_resync = false;
    let mut notify_ctrl = false;
    let mut repaint_ids: Vec<u32> = Vec::new();
    let mut hide_ghost = 0;

    // 重要：先在借用内提取并提交当前手势，随后再调用 ReleaseCapture()，防止 WM_CAPTURECHANGED 吃掉正常提交
    ENGINE.with(|cell| {
        let Ok(mut b) = cell.try_borrow_mut() else {
            return;
        };
        let Some(eng) = b.as_mut() else {
            return;
        };

        let prev_gesture = std::mem::replace(&mut eng.gesture, ActiveGesture::None);
        match prev_gesture {
            ActiveGesture::MovingCard { .. } | ActiveGesture::ResizingCard { .. } => {
                let mons = enumerate_monitors();
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fid) {
                        clamp_fence_to_monitors(f, &mons);
                        let target_dpi = try_find_monitor_for_fence(f, &mons)
                            .map(|m| m.dpi.max(96))
                            .unwrap_or(96);
                        if let Some(rt) = eng.runtimes.get_mut(&fid) {
                            rt.dpi = target_dpi;
                        }
                    }
                    repaint_ids.push(fid);
                }
                capture_current_layout_profile(&mut eng.config, &mons, true);
                let _ = eng.config.save_atomic();
                notify_ctrl = true;
                return;
            }
            ActiveGesture::MarqueeSelecting { fence_id, .. } => {
                if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                    rt.marquee_rect = None;
                    if rt.selected_keys.len() == 1 {
                        rt.anchor_item_key = rt.selected_keys.iter().next().cloned();
                    }
                }
                repaint_ids.push(fence_id);
                return;
            }
            ActiveGesture::DraggingItem {
                src_fence_id,
                entries,
                ..
            } => {
                hide_ghost = eng.ghost_hwnd;
                for rt in eng.runtimes.values_mut() {
                    rt.drop_slot = None;
                }
                if entries.is_empty() {
                    repaint_ids.push(src_fence_id);
                    return;
                }
                // 按释放瞬间的真实屏幕坐标复算目标栅栏与插槽，或判定是否拖回裸露原生桌面
                let final_drop = resolve_drop_target_in_engine(eng, scr_pt);
                if let Some((dst_fid, slot, _)) = final_drop {
                    if src_fence_id == dst_fid {
                        if let (Some(dst_f), Some(dst_rt)) = (
                            eng.config.fences.iter_mut().find(|f| f.id == dst_fid),
                            eng.runtimes.get(&dst_fid),
                        ) {
                            dst_f.sort_mode = SortMode::SmartPriority;
                            let orig_keys: Vec<String> =
                                dst_rt.items.iter().map(|it| it.key_id.clone()).collect();
                            let dragged_keys: Vec<String> =
                                entries.iter().map(|e| e.key_id.clone()).collect();
                            let dragged_set: HashSet<&str> =
                                dragged_keys.iter().map(|s| s.as_str()).collect();
                            // 计算目标插槽之前有多少个未被拖动的保留项，精确兼容单选与任意非连续多选调序
                            let insert_pos = orig_keys[..slot.min(orig_keys.len())]
                                .iter()
                                .filter(|k| !dragged_set.contains(k.as_str()))
                                .count();
                            let mut keys: Vec<String> = orig_keys
                                .into_iter()
                                .filter(|k| !dragged_set.contains(k.as_str()))
                                .collect();
                            let ins = insert_pos.min(keys.len());
                            for (off, dk) in dragged_keys.into_iter().enumerate() {
                                keys.insert(ins + off, dk);
                            }
                            dst_f.custom_order = keys;
                        }
                        let _ = eng.config.save_atomic();
                        full_resync = true;
                        notify_ctrl = true;
                    } else {
                        deferred = DeferredClick::MoveBetweenFences(Box::new((
                            src_fence_id,
                            dst_fid,
                            slot,
                            entries,
                        )));
                    }
                } else if is_point_on_exposed_desktop_surface(eng, scr_pt) {
                    deferred =
                        DeferredClick::MoveToNativeDesktop(Box::new((src_fence_id, entries, scr_pt)));
                } else {
                    repaint_ids.push(src_fence_id);
                }
                return;
            }
            ActiveGesture::PendingItemDrag {
                item_key_id,
                collapse_to_single_on_click,
                modifier_click,
                ..
            } => {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    let single_click = eng.config.single_click_open;
                    if let (Some(f), Some(rt)) = (
                        eng.config.fences.iter().find(|f| f.id == fid).cloned(),
                        eng.runtimes.get_mut(&fid),
                    ) {
                        rt.pressed_item_key = None;
                        if collapse_to_single_on_click {
                            rt.selected_keys.clear();
                            rt.selected_keys.insert(item_key_id.clone());
                        }
                        // 仅在开启“单击打开”且非修饰键多选点击时在 LButtonUp 触发打开
                        if single_click && !modifier_click {
                            let is_col = f.rolled_up && !rt.hover_expanded;
                            let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, is_col);
                            if let Some(hit_idx) = m.hit_test_item(cx, cy, rt.scroll_y, rt.items.len()) {
                                if let Some(item) = rt.items.get(hit_idx) {
                                    if item.key_id == item_key_id {
                                        deferred = DeferredClick::OpenItem(Box::new((
                                            fid,
                                            f,
                                            item.clone(),
                                        )));
                                    }
                                }
                            }
                        }
                        repaint_ids.push(fid);
                    }
                }
                return;
            }
            ActiveGesture::None => {}
        }

        let Some(&fid) = eng.hwnd_to_id.get(&hwnd) else {
            return;
        };
        let (btn_hit, fence_idx) = {
            let Some(idx) = eng.config.fences.iter().position(|f| f.id == fid) else {
                return;
            };
            let Some(rt) = eng.runtimes.get_mut(&fid) else {
                return;
            };
            let pressed_btn = rt.pressed_header_btn.take();
            let f = &eng.config.fences[idx];
            let is_col = f.rolled_up && !rt.hover_expanded;
            let m = compute_fence_metrics(f, rt, eng.config.icon_scale, is_col);
            let hit = m
                .header_buttons
                .iter()
                .find(|(_, rc)| rc.contains(cx, cy))
                .map(|(k, _)| *k)
                .filter(|k| Some(*k) == pressed_btn);
            (hit, idx)
        };

        if let Some(btn) = btn_hit {
            match btn {
                HeaderBtn::ColorSwatch => {
                    let f = &mut eng.config.fences[fence_idx];
                    f.accent_rgb = next_accent_color(f.accent_rgb);
                    let _ = eng.config.save_atomic();
                    repaint_ids.push(fid);
                    notify_ctrl = true;
                }
                HeaderBtn::PortalBack => {
                    let f = &mut eng.config.fences[fence_idx];
                    if let FenceKind::FolderPortal {
                        root_path,
                        current_path,
                    } = &mut f.kind
                    {
                        if let Some(parent) = Path::new(current_path).parent() {
                            let p_str = parent.to_string_lossy();
                            *current_path = clamp_portal_subpath(root_path, &p_str);
                        }
                    }
                    if let Some(rt) = eng.runtimes.get_mut(&fid) {
                        rt.scroll_y = 0;
                    }
                    let _ = eng.config.save_atomic();
                    full_resync = true;
                }
                HeaderBtn::SortToggle => {
                    let f = &mut eng.config.fences[fence_idx];
                    f.sort_mode = f.sort_mode.next();
                    let _ = eng.config.save_atomic();
                    full_resync = true;
                }
                HeaderBtn::LockToggle => {
                    let f = &mut eng.config.fences[fence_idx];
                    f.locked = !f.locked;
                    let _ = eng.config.save_atomic();
                    repaint_ids.push(fid);
                    notify_ctrl = true;
                }
                HeaderBtn::RollToggle => {
                    let f = &mut eng.config.fences[fence_idx];
                    f.rolled_up = !f.rolled_up;
                    if let Some(rt) = eng.runtimes.get_mut(&fid) {
                        rt.hover_expanded = false;
                    }
                    let mons = enumerate_monitors();
                    capture_current_layout_profile(&mut eng.config, &mons, true);
                    let _ = eng.config.save_atomic();
                    repaint_ids.push(fid);
                    notify_ctrl = true;
                }
                HeaderBtn::MoreMenu => {
                    deferred = DeferredClick::OpenMoreMenu(fid, scr_pt);
                }
            }
        }
    });

    let _ = ReleaseCapture();

    if hide_ghost != 0 {
        let _ = ShowWindow(hide_ghost, SW_HIDE);
    }
    if full_resync {
        sync_windows_and_items_and_repaint(false);
    } else {
        for fid in repaint_ids {
            repaint_single_fence(fid);
        }
    }
    if notify_ctrl {
        notify_control_panel_refresh();
    }

    match deferred {
        DeferredClick::None => {}
        DeferredClick::OpenItem(boxed) => {
            let (fid, f, ent) = *boxed;
            execute_fence_item_open(hwnd, fid, &f, &ent, false);
        }
        DeferredClick::OpenMoreMenu(fid, pt) => {
            show_fence_context_menu(hwnd, fid, None, Vec::new(), pt)
        }
        DeferredClick::MoveBetweenFences(boxed) => {
            let (src_fid, dst_fid, slot, ents) = *boxed;
            move_items_between_normal_fences(hwnd, src_fid, dst_fid, &ents, Some(slot));
        }
        DeferredClick::MoveToNativeDesktop(boxed) => {
            let (src_fid, ents, drop_pt) = *boxed;
            move_fence_items_to_native_desktop(hwnd, src_fid, &ents, Some(drop_pt));
        }
    }
}

unsafe fn handle_fence_lbutton_dblclk(hwnd: HWND, cx: i32, cy: i32) {
    let mut open_req: Option<(u32, FenceGroup, DesktopEntry)> = None;
    let mut toggle_roll_fid: Option<u32> = None;

    ENGINE.with(|cell| {
        let Ok(mut b) = cell.try_borrow_mut() else {
            return;
        };
        let Some(eng) = b.as_mut() else {
            return;
        };
        eng.gesture = ActiveGesture::None;
        let single_click = eng.config.single_click_open;
        let Some(&fid) = eng.hwnd_to_id.get(&hwnd) else {
            return;
        };
        let Some(idx) = eng.config.fences.iter().position(|f| f.id == fid) else {
            return;
        };
        let Some(rt) = eng.runtimes.get_mut(&fid) else {
            return;
        };
        rt.pressed_item_key = None;

        let f_snap = eng.config.fences[idx].clone();
        let is_col = f_snap.rolled_up && !rt.hover_expanded;
        let m = compute_fence_metrics(&f_snap, rt, eng.config.icon_scale, is_col);

        if m.header_buttons.iter().any(|(_, rc)| rc.contains(cx, cy)) {
            return;
        }

        // 双击标题栏 -> 切换卷起/展开胶囊态
        if cy >= m.card_rect.top && cy <= m.card_rect.top + m.header_h {
            let f_mut = &mut eng.config.fences[idx];
            f_mut.rolled_up = !f_mut.rolled_up;
            rt.hover_expanded = false;
            let mons = enumerate_monitors();
            capture_current_layout_profile(&mut eng.config, &mons, true);
            let _ = eng.config.save_atomic();
            toggle_roll_fid = Some(fid);
            return;
        }

        // 仅在非单击打开模式下由双击激活，严格核对首击与次击命中同一项目身份并进入统一打开解析
        if !is_col && !single_click {
            let valid_first_key = rt
                .last_click_key
                .take()
                .filter(|(_, ts)| ts.elapsed().as_millis() <= 900)
                .map(|(k, _)| k);
            if let (Some(first_key), Some(item_idx)) = (
                valid_first_key,
                m.hit_test_item(cx, cy, rt.scroll_y, rt.items.len()),
            ) {
                if let Some(item) = rt.items.get(item_idx).filter(|it| it.key_id == first_key) {
                    open_req = Some((fid, f_snap, item.clone()));
                }
            }
        }
    });

    let _ = ReleaseCapture();

    if let Some(fid) = toggle_roll_fid {
        let _ = KillTimer(hwnd, TIMER_ROLL_HOVER_GUARD);
        repaint_single_fence(fid);
        notify_control_panel_refresh();
    } else if let Some((fid, f, ent)) = open_req {
        execute_fence_item_open(hwnd, fid, &f, &ent, false);
    }
}

unsafe fn handle_fence_rbutton_up(hwnd: HWND, cx: i32, cy: i32) {
    let mut scr_pt = POINT { x: cx, y: cy };
    let _ = ClientToScreen(hwnd, &mut scr_pt);

    let mut menu_ctx: Option<(u32, Option<DesktopEntry>, Vec<DesktopEntry>)> = None;
    let mut repaint_ids = Vec::new();

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    for (&oid, ort) in eng.runtimes.iter_mut() {
                        if oid != fid && !ort.selected_keys.is_empty() {
                            ort.selected_keys.clear();
                            repaint_ids.push(oid);
                        }
                    }
                    if let (Some(f), Some(rt)) = (
                        eng.config.fences.iter().find(|f| f.id == fid).cloned(),
                        eng.runtimes.get_mut(&fid),
                    ) {
                        let is_col = f.rolled_up && !rt.hover_expanded;
                        let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, is_col);
                        let hit_entry = if !is_col {
                            m.hit_test_item(cx, cy, rt.scroll_y, rt.items.len())
                                .and_then(|i| rt.items.get(i).cloned())
                        } else {
                            None
                        };
                        let sel_list = if let Some(ref he) = hit_entry {
                            if !rt.selected_keys.contains(&he.key_id) {
                                rt.selected_keys.clear();
                                rt.selected_keys.insert(he.key_id.clone());
                                rt.anchor_item_key = Some(he.key_id.clone());
                                repaint_ids.push(fid);
                            }
                            rt.items
                                .iter()
                                .filter(|it| rt.selected_keys.contains(&it.key_id))
                                .cloned()
                                .collect()
                        } else {
                            Vec::new()
                        };
                        menu_ctx = Some((fid, hit_entry, sel_list));
                    }
                }
            }
        }
    });

    let _ = SetFocus(hwnd);
    for r_id in repaint_ids {
        repaint_single_fence(r_id);
    }
    if let Some((fid, hit_entry, sel_list)) = menu_ctx {
        show_fence_context_menu(hwnd, fid, hit_entry, sel_list, scr_pt);
    }
}

unsafe fn show_fence_context_menu(
    hwnd: HWND,
    fence_id: u32,
    item_opt: Option<DesktopEntry>,
    selected_entries: Vec<DesktopEntry>,
    scr_pt: POINT,
) {
    let mut fence_snapshot: Option<FenceGroup> = None;
    let mut other_normal_fences: Vec<(u32, String)> = Vec::new();
    let mut all_pinned = false;
    let mut can_delete_fence = false;
    let mut has_any_items = false;
    let mut ctrl_hwnd = 0;
    let mut show_tray_icon = true;
    let mut show_taskbar_btn = true;

    let batch_items: Vec<DesktopEntry> = if !selected_entries.is_empty() {
        selected_entries
    } else if let Some(ref single) = item_opt {
        vec![single.clone()]
    } else {
        Vec::new()
    };

    ENGINE.with(|cell| {
        if let Ok(b) = cell.try_borrow() {
            if let Some(eng) = b.as_ref() {
                ctrl_hwnd = eng.control_notify_hwnd;
                show_tray_icon = eng.config.show_tray_icon;
                show_taskbar_btn = eng.config.show_taskbar_btn;
                fence_snapshot = eng.config.fences.iter().find(|f| f.id == fence_id).cloned();
                if let Some(rt) = eng.runtimes.get(&fence_id) {
                    has_any_items = !rt.items.is_empty();
                }
                if let Some(ref fs) = fence_snapshot {
                    if fs.kind.is_portal() {
                        can_delete_fence = true;
                    } else {
                        let normal_cnt = eng
                            .config
                            .fences
                            .iter()
                            .filter(|x| !x.kind.is_portal())
                            .count();
                        can_delete_fence = normal_cnt > 1;
                    }
                }
                for f in &eng.config.fences {
                    if f.id != fence_id && !f.kind.is_portal() {
                        other_normal_fences.push((f.id, f.title.clone()));
                    }
                }
                if !batch_items.is_empty() {
                    all_pinned = batch_items
                        .iter()
                        .all(|it| eng.config.pinned_items.contains(&it.key_id));
                }
            }
        }
    });

    let Some(fence) = fence_snapshot else {
        return;
    };

    let hmenu = CreatePopupMenu();
    if hmenu == 0 {
        return;
    }

    let append_str = |menu: HMENU, flags: u32, id: usize, text: &str| {
        let w = to_wide(text);
        let _ = AppendMenuW(menu, MF_STRING | flags, id, w.as_ptr());
    };

    let mut unowned_sub_move: HMENU = 0;
    let mut unowned_sub_sort: HMENU = 0;
    let sel_cnt = batch_items.len();
    let real_cnt = batch_items
        .iter()
        .filter(|it| !it.is_system && !it.is_clsid)
        .count();

    if let Some(ref item) = item_opt {
        if sel_cnt <= 1 {
            append_str(hmenu, 0, 101, "打开 (Enter)");
            if !item.is_dir && !item.is_system {
                append_str(hmenu, 0, 102, "以管理员身份运行");
            }
            if !item.is_system {
                append_str(hmenu, 0, 107, "复制文件 (Ctrl+C)");
                append_str(hmenu, 0, 108, "重命名真实文件... (F2)");
            }
            append_str(hmenu, 0, 103, "打开文件所在位置");
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

            append_str(
                hmenu,
                if all_pinned { MF_CHECKED } else { 0 },
                104,
                "在此栅栏置顶该图标",
            );

            if !fence.kind.is_portal() {
                append_str(hmenu, 0, 109, "移回原生桌面");
            }

            if !fence.kind.is_portal() && !other_normal_fences.is_empty() {
                let sub = CreatePopupMenu();
                if sub != 0 {
                    for (idx, (_, title)) in other_normal_fences.iter().enumerate().take(50) {
                        append_str(sub, 0, 500 + idx, title);
                    }
                    let wmv = to_wide("移动到其他栅栏");
                    if AppendMenuW(hmenu, MF_POPUP, sub as usize, wmv.as_ptr()) == 0 {
                        unowned_sub_move = sub;
                    }
                }
            }

            if !item.is_system {
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
                append_str(hmenu, 0, 105, "移入回收站... (Del)");
                append_str(hmenu, 0, 106, "查看系统属性");
            }
        } else {
            append_str(hmenu, 0, 101, &format!("打开选中的 {} 项 (Enter)", sel_cnt));
            if real_cnt > 0 {
                append_str(
                    hmenu,
                    0,
                    107,
                    &format!("复制选中的 {} 个项目 (Ctrl+C)", real_cnt),
                );
            }
            let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
            append_str(
                hmenu,
                if all_pinned { MF_CHECKED } else { 0 },
                104,
                &format!("在此栅栏批量置顶这 {} 项", sel_cnt),
            );
            if !fence.kind.is_portal() && sel_cnt > 0 {
                append_str(
                    hmenu,
                    0,
                    109,
                    &format!("将选中的 {} 项移回原生桌面", sel_cnt),
                );
                if !other_normal_fences.is_empty() {
                    let sub = CreatePopupMenu();
                    if sub != 0 {
                        for (idx, (_, title)) in other_normal_fences.iter().enumerate().take(50) {
                            append_str(sub, 0, 500 + idx, title);
                        }
                        let wmv = to_wide(&format!("将选中的 {} 项移动到其他栅栏", sel_cnt));
                        if AppendMenuW(hmenu, MF_POPUP, sub as usize, wmv.as_ptr()) == 0 {
                            unowned_sub_move = sub;
                        }
                    }
                }
            }
            if real_cnt > 0 {
                let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
                append_str(
                    hmenu,
                    0,
                    105,
                    &format!("将选中的 {} 项移入回收站... (Del)", real_cnt),
                );
            }
        }
    } else {
        let has_clip_files = IsClipboardFormatAvailable(CF_HDROP) != 0;
        append_str(
            hmenu,
            if has_any_items { 0 } else { MF_GRAYED },
            214,
            "全选此栅栏内图标 (Ctrl+A)",
        );
        append_str(hmenu, 0, 210, "在此容器新建文件夹...");
        append_str(hmenu, 0, 211, "在此容器新建文本文档...");
        append_str(
            hmenu,
            if has_clip_files { 0 } else { MF_GRAYED },
            212,
            "粘贴文件到此容器 (Ctrl+V)",
        );
        if !fence.kind.is_portal() {
            append_str(hmenu, 0, 213, "收纳桌面散落图标");
        }
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());

        append_str(hmenu, 0, 201, "重命名此栅栏标题...");
        append_str(hmenu, 0, 202, "切换栅栏强调色");

        let sub = CreatePopupMenu();
        if sub != 0 {
            for (sid, mode) in [
                (301usize, SortMode::SmartPriority),
                (302, SortMode::NameAsc),
                (303, SortMode::ExtType),
                (304, SortMode::ModifiedDesc),
            ] {
                append_str(
                    sub,
                    if fence.sort_mode == mode {
                        MF_CHECKED
                    } else {
                        0
                    },
                    sid,
                    mode.label(),
                );
            }
            let wsort = to_wide("图标排序方式");
            if AppendMenuW(hmenu, MF_POPUP, sub as usize, wsort.as_ptr()) == 0 {
                unowned_sub_sort = sub;
            }
        }

        append_str(
            hmenu,
            if fence.rolled_up { MF_CHECKED } else { 0 },
            203,
            "卷起此栅栏 (双击标题栏)",
        );
        append_str(
            hmenu,
            if fence.locked { MF_CHECKED } else { 0 },
            204,
            "锁定此栅栏位置与尺寸",
        );

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        append_str(hmenu, 0, 205, "新建普通分类栅栏...");
        append_str(hmenu, 0, 206, "新建文件夹门户...");
        append_str(hmenu, 0, 207, "全局闪电搜索 (Alt+F)");
        append_str(hmenu, 0, 208, "打开 PrismFence 控制中心");
        append_str(
            hmenu,
            if show_tray_icon { MF_CHECKED } else { 0 },
            220,
            "显示任务栏托盘图标 (右下角通知区)",
        );
        append_str(
            hmenu,
            if show_taskbar_btn { MF_CHECKED } else { 0 },
            221,
            "显示任务栏浮出按钮 (任务栏左侧)",
        );

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, null());
        append_str(
            hmenu,
            if can_delete_fence { 0 } else { MF_GRAYED },
            209,
            if fence.kind.is_portal() {
                "移除此文件夹门户 (保留原目录文件)"
            } else {
                "删除此栅栏 (图标自动退回桌面)"
            },
        );
    }

    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        scr_pt.x,
        scr_pt.y,
        0,
        hwnd,
        null(),
    ) as usize;

    // 仅销毁挂接失败的子菜单；挂接成功的子菜单由 DestroyMenu(hmenu) 递归释放（避免双重释放）
    if unowned_sub_move != 0 {
        let _ = DestroyMenu(unowned_sub_move);
    }
    if unowned_sub_sort != 0 {
        let _ = DestroyMenu(unowned_sub_sort);
    }
    let _ = DestroyMenu(hmenu);

    if cmd == 0 {
        return;
    }

    match cmd {
        101 => {
            for it in batch_items.iter().take(12) {
                execute_fence_item_open(hwnd, fence_id, &fence, it, false);
            }
        }
        102 => {
            if let Some(it) = item_opt {
                execute_fence_item_open(hwnd, fence_id, &fence, &it, true);
            }
        }
        103 => {
            if let Some(it) = item_opt {
                if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
                    if let Some(vp) =
                        resolve_portal_entry_for_open(root_path, Path::new(&it.raw_os_path))
                    {
                        shell_reveal_in_explorer(vp.as_os_str(), false);
                    } else {
                        show_warning_box(hwnd, "门户边界保护", "该条目目标超出门户范围或不可访问");
                    }
                } else {
                    shell_reveal_in_explorer(&it.raw_os_path, it.is_clsid);
                }
            }
        }
        104 => {
            if !batch_items.is_empty() {
                ENGINE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(eng) = b.as_mut() {
                            if all_pinned {
                                for it in &batch_items {
                                    eng.config.pinned_items.remove(&it.key_id);
                                }
                            } else {
                                for it in &batch_items {
                                    eng.config.pinned_items.insert(it.key_id.clone());
                                }
                            }
                            let _ = eng.config.save_atomic();
                        }
                    }
                });
                sync_windows_and_items_and_repaint(false);
            }
        }
        105 => {
            if !batch_items.is_empty() {
                recycle_fence_items_safely(hwnd, &fence, &batch_items);
            }
        }
        106 => {
            if let Some(it) = item_opt {
                if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
                    if let Some(vp) =
                        resolve_portal_entry_for_open(root_path, Path::new(&it.raw_os_path))
                    {
                        shell_show_properties(hwnd, vp.as_os_str(), false);
                    } else {
                        show_warning_box(hwnd, "门户边界保护", "该条目目标超出门户范围或不可访问");
                    }
                } else {
                    shell_show_properties(hwnd, &it.raw_os_path, it.is_clsid);
                }
            }
        }
        107 => {
            if !batch_items.is_empty() {
                copy_fence_items_to_clipboard(hwnd, &fence, &batch_items);
            }
        }
        108 => {
            if let Some(it) = item_opt {
                prompt_and_rename_desktop_entry(hwnd, fence_id, &fence, &it);
            }
        }
        109 => {
            if !batch_items.is_empty() {
                move_fence_items_to_native_desktop(hwnd, fence_id, &batch_items, None);
            }
        }
        210 => create_item_inside_fence(hwnd, fence_id, &fence, true),
        211 => create_item_inside_fence(hwnd, fence_id, &fence, false),
        212 => paste_clipboard_files_into_fence(hwnd, fence_id, &fence),
        213 => {
            let _ = absorb_loose_desktop_icons_command();
        }
        214 => {
            select_all_in_fence(fence_id);
        }
        500..=549 => {
            let idx = cmd - 500;
            if let Some((dst_fid, _)) = other_normal_fences.get(idx) {
                if !batch_items.is_empty() {
                    move_items_between_normal_fences(hwnd, fence_id, *dst_fid, &batch_items, None);
                }
            }
        }
        201 => {
            if let Some(new_name) = prompt_text_modal(0, "重命名桌面栅栏", &fence.title) {
                ENGINE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(eng) = b.as_mut() {
                            if let Some(f) =
                                eng.config.fences.iter_mut().find(|f| f.id == fence_id)
                            {
                                f.title = new_name;
                                let _ = eng.config.save_atomic();
                            }
                        }
                    }
                });
                repaint_single_fence(fence_id);
                notify_control_panel_refresh();
            }
        }
        202 => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fence_id) {
                            f.accent_rgb = next_accent_color(f.accent_rgb);
                            let _ = eng.config.save_atomic();
                        }
                    }
                }
            });
            repaint_single_fence(fence_id);
            notify_control_panel_refresh();
        }
        203 => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fence_id) {
                            f.rolled_up = !f.rolled_up;
                        }
                        if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                            rt.hover_expanded = false;
                        }
                        let mons = enumerate_monitors();
                        capture_current_layout_profile(&mut eng.config, &mons, true);
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            repaint_single_fence(fence_id);
            notify_control_panel_refresh();
        }
        204 => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fence_id) {
                            f.locked = !f.locked;
                            let _ = eng.config.save_atomic();
                        }
                    }
                }
            });
            repaint_single_fence(fence_id);
            notify_control_panel_refresh();
        }
        205 => {
            let _ = create_new_normal_fence(0);
        }
        206 => {
            let _ = create_new_folder_portal(0);
        }
        207 => open_global_spotlight(true),
        208 => {
            if ctrl_hwnd != 0 {
                let _ = PostMessageW(ctrl_hwnd, WM_APP_SHOW_CONTROL, 0, 0);
            }
        }
        220 => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.show_tray_icon = !eng.config.show_tray_icon;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            if ctrl_hwnd != 0 {
                let _ = PostMessageW(ctrl_hwnd, WM_APP_SYNC_TRAY_ICON, 0, 0);
            }
            notify_control_panel_refresh();
        }
        221 => {
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.show_taskbar_btn = !eng.config.show_taskbar_btn;
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            crate::taskbar_btn::sync_taskbar_peek_button_after_display_change();
            notify_control_panel_refresh();
        }
        209 => {
            if let Err(e) = delete_fence_by_id(fence_id) {
                show_warning_box(hwnd, "删除栅栏提示", &e);
            }
        }
        301..=304 => {
            let mode = match cmd {
                302 => SortMode::NameAsc,
                303 => SortMode::ExtType,
                304 => SortMode::ModifiedDesc,
                _ => SortMode::SmartPriority,
            };
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if let Some(f) = eng.config.fences.iter_mut().find(|f| f.id == fence_id) {
                            f.sort_mode = mode;
                            let _ = eng.config.save_atomic();
                        }
                    }
                }
            });
            sync_windows_and_items_and_repaint(false);
        }
        _ => {}
    }
}

fn select_all_in_fence(fence_id: u32) {
    let mut repaint = false;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                for (&oid, ort) in eng.runtimes.iter_mut() {
                    if oid != fence_id && !ort.selected_keys.is_empty() {
                        ort.selected_keys.clear();
                    }
                }
                if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                    rt.selected_keys = rt.items.iter().map(|it| it.key_id.clone()).collect();
                    rt.anchor_item_key = rt.items.first().map(|it| it.key_id.clone());
                    repaint = true;
                }
            }
        }
    });
    if repaint {
        sync_windows_and_items_and_repaint(false);
    }
}

unsafe fn handle_fence_keydown(hwnd: HWND, vk: usize) {
    let ctrl_down = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;

    if vk == VK_ESCAPE {
        cancel_active_gesture_for(Some(hwnd));
        let mut cleared_fid = None;
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                        if let Some(rt) = eng.runtimes.get_mut(&fid) {
                            if !rt.selected_keys.is_empty() {
                                rt.selected_keys.clear();
                                cleared_fid = Some(fid);
                            }
                        }
                    }
                }
            }
        });
        if let Some(fid) = cleared_fid {
            repaint_single_fence(fid);
        }
        return;
    }

    let ctx = ENGINE.with(|cell| {
        let b = cell.try_borrow().ok()?;
        let eng = b.as_ref()?;
        let &fid = eng.hwnd_to_id.get(&hwnd)?;
        let f = eng.config.fences.iter().find(|f| f.id == fid)?.clone();
        let rt = eng.runtimes.get(&fid)?;
        let sel_items: Vec<DesktopEntry> = rt
            .items
            .iter()
            .filter(|it| rt.selected_keys.contains(&it.key_id))
            .cloned()
            .collect();
        Some((fid, f, sel_items))
    });

    let Some((fid, fence, sel_items)) = ctx else {
        return;
    };

    if ctrl_down && vk == (b'A' as usize) {
        select_all_in_fence(fid);
        return;
    }

    if ctrl_down && vk == (b'V' as usize) {
        paste_clipboard_files_into_fence(hwnd, fid, &fence);
        return;
    }

    if sel_items.is_empty() {
        return;
    }

    if ctrl_down && vk == (b'C' as usize) {
        copy_fence_items_to_clipboard(hwnd, &fence, &sel_items);
    } else if vk == VK_RETURN {
        for it in sel_items.iter().take(12) {
            execute_fence_item_open(hwnd, fid, &fence, it, false);
        }
    } else if vk == VK_F2 {
        if let Some(first) = sel_items.first() {
            prompt_and_rename_desktop_entry(hwnd, fid, &fence, first);
        }
    } else if vk == VK_DELETE {
        recycle_fence_items_safely(hwnd, &fence, &sel_items);
    }
}

/// 统一所有打开入口（单击、双击、Enter 键、右键“打开 / 以管理员身份运行”）的门户边界解析与授权逻辑
fn execute_fence_item_open(
    hwnd: HWND,
    fence_id: u32,
    fence: &FenceGroup,
    it: &DesktopEntry,
    run_as_admin: bool,
) {
    if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
        if it.is_dir && !run_as_admin {
            if let Some(vdir) = resolve_verified_portal_item(root_path, Path::new(&it.raw_os_path))
            {
                let sdir = vdir.to_string_lossy().into_owned();
                ENGINE.with(|cell| {
                    if let Ok(mut b) = cell.try_borrow_mut() {
                        if let Some(eng) = b.as_mut() {
                            if let Some(f) = eng.config.fences.iter_mut().find(|x| x.id == fence_id)
                            {
                                if let FenceKind::FolderPortal { current_path, .. } = &mut f.kind {
                                    *current_path = sdir;
                                }
                            }
                            if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                                rt.scroll_y = 0;
                                rt.selected_keys.clear();
                                rt.anchor_item_key = None;
                            }
                            let _ = eng.config.save_atomic();
                        }
                    }
                });
                sync_windows_and_items_and_repaint(false);
            } else {
                show_warning_box(
                    hwnd,
                    "门户边界保护",
                    "无法进入该目录：目标已超出文件夹门户范围或已离线",
                );
            }
            return;
        }
        if let Some(verified_path) =
            resolve_portal_entry_for_open(root_path, Path::new(&it.raw_os_path))
        {
            shell_open_path(hwnd, verified_path.as_os_str(), false, run_as_admin);
        } else {
            show_warning_box(
                hwnd,
                "门户边界保护",
                "已拦截打开操作：该条目指向门户范围之外或目标不可访问",
            );
        }
    } else {
        shell_open_path(hwnd, &it.raw_os_path, it.is_clsid, run_as_admin);
    }
}

fn copy_fence_items_to_clipboard(hwnd: HWND, fence: &FenceGroup, items: &[DesktopEntry]) {
    let mut target_paths = Vec::with_capacity(items.len());
    for it in items {
        if it.is_system || it.is_clsid {
            continue;
        }
        let tp = if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
            let Some(vp) = resolve_portal_entry_for_open(root_path, Path::new(&it.raw_os_path))
            else {
                show_warning_box(hwnd, "门户边界保护", "无法复制：部分条目超出门户范围或不可访问");
                return;
            };
            vp
        } else {
            PathBuf::from(&it.raw_os_path)
        };
        target_paths.push(tp);
    }
    if target_paths.is_empty() {
        return;
    }
    if let Err(err) = copy_files_to_clipboard_hdrop(hwnd, &target_paths) {
        show_warning_box(hwnd, "复制文件失败", &err);
    }
}

fn recycle_fence_items_safely(hwnd: HWND, fence: &FenceGroup, items: &[DesktopEntry]) {
    let mut parent_pins: Vec<PinnedDirGuard> = Vec::new();
    let mut targets: Vec<(PathBuf, Option<(u32, u64)>)> = Vec::new();

    for it in items {
        if it.is_system || it.is_clsid {
            continue;
        }
        if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
            match resolve_portal_entry_for_mutation(root_path, Path::new(&it.raw_os_path)) {
                Ok((pin, literal, id)) => {
                    if let Some(exp_id) = it.file_id {
                        if id != exp_id {
                            show_warning_box(
                                hwnd,
                                "安全保护",
                                "选中条目在操作前已被外部替换，已取消删除以保护新文件",
                            );
                            return;
                        }
                    }
                    parent_pins.push(pin);
                    targets.push((literal, Some(id)));
                }
                Err(e) => {
                    show_warning_box(hwnd, "无法删除门户条目", &e);
                    return;
                }
            }
        } else {
            let p = PathBuf::from(&it.raw_os_path);
            let (Some(par), Some(leaf)) = (p.parent(), p.file_name()) else {
                continue;
            };
            let pin = match PinnedDirGuard::open_strict_no_reparse(par) {
                Ok(g) => g,
                Err(e) => {
                    show_warning_box(hwnd, "无法锁定容器目录", &e);
                    return;
                }
            };
            let literal = pin.final_path().join(leaf);
            match is_reparse_point(&literal) {
                Ok(true) => {
                    show_warning_box(
                        hwnd,
                        "安全保护",
                        "暂不支持在栅栏内直接删除符号链接或目录联接，请在资源管理器中处理以防误删原件",
                    );
                    return;
                }
                Ok(false) => {}
                Err(e) => {
                    show_warning_box(hwnd, "无法读取文件状态", &e);
                    return;
                }
            }
            let Some(id) = get_file_identity(&literal, false) else {
                continue;
            };
            if let Some(exp_id) = it.file_id {
                if id != exp_id {
                    show_warning_box(
                        hwnd,
                        "安全保护",
                        "选中条目在操作前已被外部替换，已取消删除以保护新文件",
                    );
                    return;
                }
            }
            parent_pins.push(pin);
            targets.push((literal, Some(id)));
        }
    }

    if targets.is_empty() {
        return;
    }

    let res = shell_move_multiple_to_recycle_bin(hwnd, &targets);
    drop(parent_pins);
    match res {
        Ok(true) => rescan_desktop_and_refresh(),
        Ok(false) => {}
        Err(e) => {
            rescan_desktop_and_refresh();
            show_warning_box(hwnd, "移入回收站未完成", &e);
        }
    }
}

fn prompt_and_rename_desktop_entry(
    hwnd: HWND,
    fence_id: u32,
    fence: &FenceGroup,
    it: &DesktopEntry,
) {
    if it.is_system || it.is_clsid {
        return;
    }
    // 弹窗前先快照选中对象的初始文件身份（立即释放锁，避免输入期间阻塞用户操作）
    let orig_id = if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
        match resolve_portal_entry_for_mutation(root_path, Path::new(&it.raw_os_path)) {
            Ok((_pin, _, id)) => id,
            Err(e) => {
                show_warning_box(hwnd, "无法重命名门户条目", &e);
                return;
            }
        }
    } else {
        let p = PathBuf::from(&it.raw_os_path);
        if is_reparse_point(&p).unwrap_or(true) {
            show_warning_box(
                hwnd,
                "安全保护",
                "不支持在栅栏内直接重命名符号链接或目录联接或文件不可访问",
            );
            return;
        }
        let Some(fid) = get_file_identity(&p, false) else {
            show_warning_box(hwnd, "重命名失败", "目标文件不存在或已被移走");
            return;
        };
        fid
    };

    let Some(new_name) = prompt_text_modal(hwnd, "重命名真实文件", &it.display_name) else {
        return;
    };

    // 弹窗确认后：重新获取不带 FILE_SHARE_DELETE 的父目录锁，在锁定父目录的作用域内执行句柄级 SetFileInformationByHandle 改名
    let (_parent_pin, locked_old_path) =
        if let FenceKind::FolderPortal { root_path, .. } = &fence.kind {
            match resolve_portal_entry_for_mutation(root_path, Path::new(&it.raw_os_path)) {
                Ok((pin, verified_path, rechecked_id)) if rechecked_id == orig_id => {
                    (pin, verified_path)
                }
                Ok(_) => {
                    show_warning_box(
                        hwnd,
                        "重命名已中止",
                        "原条目在输入期间已被修改或替换，已取消操作",
                    );
                    return;
                }
                Err(e) => {
                    show_warning_box(hwnd, "重命名已中止", &e);
                    return;
                }
            }
        } else {
            let p = PathBuf::from(&it.raw_os_path);
            let (Some(par), Some(leaf)) = (p.parent(), p.file_name()) else {
                return;
            };
            let pin = match PinnedDirGuard::open_no_reparse(par) {
                Ok(g) => g,
                Err(e) => {
                    show_warning_box(hwnd, "重命名已中止", &e);
                    return;
                }
            };
            let literal = pin.final_path().join(leaf);
            (pin, literal)
        };

    match rename_real_desktop_file(&locked_old_path, Some(orig_id), &new_name) {
        Ok(new_path) => {
            let new_key = make_stable_key_id(new_path.as_os_str());
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        eng.config.manual_assignments.remove(&it.key_id);
                        if !fence.kind.is_portal() {
                            eng.config
                                .manual_assignments
                                .insert(new_key.clone(), fence_id);
                        }
                        if eng.config.pinned_items.remove(&it.key_id) {
                            eng.config.pinned_items.insert(new_key.clone());
                        }
                        for fg in &mut eng.config.fences {
                            for k in &mut fg.custom_order {
                                if *k == it.key_id {
                                    *k = new_key.clone();
                                }
                            }
                        }
                        if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                            rt.selected_keys.remove(&it.key_id);
                            rt.selected_keys.insert(new_key.clone());
                            rt.anchor_item_key = Some(new_key);
                        }
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            drop(_parent_pin);
            rescan_desktop_and_refresh();
        }
        Err(e) => {
            drop(_parent_pin);
            show_warning_box(hwnd, "重命名文件失败", &e);
        }
    }
}

fn lock_fence_write_destination(fence: &FenceGroup) -> Result<PinnedDirGuard, String> {
    match &fence.kind {
        FenceKind::Normal { .. } => {
            let dir = get_fence_container_dir(fence.id);
            PinnedDirGuard::open_no_reparse(&dir)
        }
        FenceKind::FolderPortal {
            root_path,
            current_path,
        } => lock_portal_write_dir(root_path, current_path),
    }
}

/// 在两个普通分类栅栏之间执行单个或批量物理容器文件转移，并同步更新插槽顺序、多选与置顶状态
fn move_items_between_normal_fences(
    hwnd: HWND,
    src_fence_id: u32,
    dst_fence_id: u32,
    entries: &[DesktopEntry],
    insert_slot: Option<usize>,
) {
    if src_fence_id == dst_fence_id || entries.is_empty() {
        return;
    }
    let has_real_files = entries.iter().any(|e| !e.is_system && !e.is_clsid);
    let _ops_lock = match ContainerOpsLockGuard::acquire(8_000) {
        Ok(g) => g,
        Err(e) => {
            show_warning_box(hwnd, "移动失败", &e);
            return;
        }
    };

    let (src_pin_opt, dst_pin_opt) = if has_real_files {
        let src_dir = get_fence_container_dir(src_fence_id);
        let Ok(src_pin) = PinnedDirGuard::open_strict_no_reparse(&src_dir) else {
            show_warning_box(hwnd, "移动失败", "无法安全锁定源栅栏容器目录");
            return;
        };
        let dst_dir = get_fence_container_dir(dst_fence_id);
        let Ok(dst_pin) = PinnedDirGuard::open_strict_no_reparse(&dst_dir) else {
            show_warning_box(hwnd, "移动失败", "无法安全锁定目标栅栏容器目录");
            return;
        };
        (Some(src_pin), Some(dst_pin))
    } else {
        (None, None)
    };

    let mut moved_pairs: Vec<(String, String)> = Vec::new();
    let mut moved_sys_icons: Vec<SystemIconKind> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for entry in entries {
        if entry.is_system || entry.is_clsid {
            if let Some(kind) = SystemIconKind::from_clsid_or_key(&entry.key_id) {
                if !moved_sys_icons.contains(&kind) {
                    moved_sys_icons.push(kind);
                    let k = kind.key_id();
                    moved_pairs.push((k.clone(), k));
                }
            }
            continue;
        }
        let (Some(src_pin), Some(dst_pin)) = (src_pin_opt.as_ref(), dst_pin_opt.as_ref()) else {
            continue;
        };
        let Some(leaf) = Path::new(&entry.raw_os_path).file_name() else {
            continue;
        };
        let src_path = src_pin.final_path().join(leaf);
        if let Some(exp_id) = entry.file_id {
            if get_file_identity(&src_path, false) != Some(exp_id) {
                errors.push(format!("{}: 条目在移动前已被修改或替换", entry.display_name));
                continue;
            }
        }
        match transfer_file_into_container_dir(&src_path, dst_pin.final_path(), true) {
            Ok(moved_path) => {
                let new_key = make_stable_key_id(moved_path.as_os_str());
                moved_pairs.push((entry.key_id.clone(), new_key));
            }
            Err(e) => errors.push(format!("{}: {}", entry.display_name, e)),
        }
    }
    drop(dst_pin_opt);
    drop(src_pin_opt);

    if !moved_pairs.is_empty() {
        let new_keys_vec: Vec<String> = moved_pairs.iter().map(|(_, nk)| nk.clone()).collect();
        let old_keys_set: HashSet<&str> = moved_pairs.iter().map(|(ok, _)| ok.as_str()).collect();
        let new_keys_set: HashSet<&str> = new_keys_vec.iter().map(|nk| nk.as_str()).collect();

        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    // 先校验目标普通栅栏仍存在，避免先删源栏归属后因目标已删导致系统图标悬空丢失
                    let dst_valid = eng
                        .config
                        .fences
                        .iter()
                        .any(|f| f.id == dst_fence_id && !f.kind.is_portal());
                    if !dst_valid {
                        return;
                    }
                    if !moved_sys_icons.is_empty() {
                        let moved_clsids: HashSet<&str> = moved_sys_icons
                            .iter()
                            .map(|k| k.clsid_braced_lower())
                            .collect();
                        for f in &mut eng.config.fences {
                            if f.id != dst_fence_id {
                                f.system_icons.retain(|s| {
                                    SystemIconKind::from_clsid_or_key(s)
                                        .map(|k| !moved_clsids.contains(k.clsid_braced_lower()))
                                        .unwrap_or(true)
                                });
                            }
                        }
                        if let Some(dst_f) =
                            eng.config.fences.iter_mut().find(|f| f.id == dst_fence_id)
                        {
                            for k in &moved_sys_icons {
                                let canon = k.clsid_braced_lower().to_string();
                                if !dst_f
                                    .system_icons
                                    .iter()
                                    .any(|x| x.eq_ignore_ascii_case(&canon))
                                {
                                    dst_f.system_icons.push(canon);
                                }
                            }
                        }
                    }

                    for (old_k, new_k) in &moved_pairs {
                        if eng.config.pinned_items.remove(old_k) {
                            eng.config.pinned_items.insert(new_k.clone());
                        }
                        eng.config.manual_assignments.remove(old_k);
                        eng.config
                            .manual_assignments
                            .insert(new_k.clone(), dst_fence_id);
                    }

                    if let Some(src_f) = eng.config.fences.iter_mut().find(|f| f.id == src_fence_id)
                    {
                        src_f
                            .custom_order
                            .retain(|k| !old_keys_set.contains(k.as_str()));
                    }
                    if let Some(src_rt) = eng.runtimes.get_mut(&src_fence_id) {
                        src_rt
                            .selected_keys
                            .retain(|k| !old_keys_set.contains(k.as_str()));
                    }

                    if let Some(slot) = insert_slot {
                        let mut keys: Vec<String> = eng
                            .runtimes
                            .get(&dst_fence_id)
                            .map(|rt| {
                                rt.items
                                    .iter()
                                    .map(|it| it.key_id.clone())
                                    .filter(|k| {
                                        !new_keys_set.contains(k.as_str())
                                            && !old_keys_set.contains(k.as_str())
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let ins = slot.min(keys.len());
                        for (off, nk) in new_keys_vec.iter().enumerate() {
                            keys.insert(ins + off, nk.clone());
                        }
                        if let Some(dst_f) =
                            eng.config.fences.iter_mut().find(|f| f.id == dst_fence_id)
                        {
                            dst_f.sort_mode = SortMode::SmartPriority;
                            dst_f.custom_order = keys;
                        }
                    }

                    if let Some(dst_rt) = eng.runtimes.get_mut(&dst_fence_id) {
                        dst_rt.selected_keys = new_keys_vec.iter().cloned().collect();
                        dst_rt.anchor_item_key = new_keys_vec.first().cloned();
                    }
                    let _ = eng.config.save_atomic();
                }
            }
        });
        sync_windows_and_items_and_repaint(false);
        notify_control_panel_refresh();
    } else {
        repaint_single_fence(src_fence_id);
    }

    if !errors.is_empty() {
        let preview: Vec<&str> = errors.iter().take(4).map(|s| s.as_str()).collect();
        show_warning_box(
            hwnd,
            "部分项目移动未完成",
            &format!("以下项目未能移动：\n{}", preview.join("\n")),
        );
    }
}

/// 将普通栅栏内的单个或批量选中文件真实原子移回用户原生桌面，并在鼠标释放时精准排阵定位
fn move_fence_items_to_native_desktop(
    hwnd: HWND,
    src_fence_id: u32,
    entries: &[DesktopEntry],
    drop_scr_pt: Option<POINT>,
) {
    if entries.is_empty() {
        return;
    }
    let _ops_lock = match ContainerOpsLockGuard::acquire(8_000) {
        Ok(g) => g,
        Err(e) => {
            show_warning_box(hwnd, "移回桌面失败", &e);
            return;
        }
    };
    let src_dir = get_fence_container_dir(src_fence_id);
    let src_pin = match PinnedDirGuard::open_strict_no_reparse(&src_dir) {
        Ok(p) => p,
        Err(e) => {
            show_warning_box(hwnd, "移回桌面失败", &e);
            return;
        }
    };
    let user_desk = match get_verified_user_desktop_dir() {
        Ok(d) => d,
        Err(e) => {
            show_warning_box(hwnd, "移回桌面失败", &e);
            return;
        }
    };
    let desk_pin = match PinnedDirGuard::open_no_reparse(&user_desk) {
        Ok(p) => p,
        Err(e) => {
            show_warning_box(hwnd, "移回桌面失败", &e);
            return;
        }
    };

    let mut moved_desk_paths: Vec<PathBuf> = Vec::new();
    let mut restored_sys_icons: Vec<SystemIconKind> = Vec::new();
    let mut removed_keys: HashSet<String> = HashSet::new();
    let mut errors: Vec<String> = Vec::new();

    for entry in entries {
        if entry.is_system || entry.is_clsid {
            if let Some(kind) = SystemIconKind::from_clsid_or_key(&entry.key_id) {
                if !restored_sys_icons.contains(&kind) {
                    restored_sys_icons.push(kind);
                    removed_keys.insert(kind.key_id());
                }
            }
            continue;
        }
        let Some(leaf) = Path::new(&entry.raw_os_path).file_name() else {
            continue;
        };
        let src_path = src_pin.final_path().join(leaf);
        if let Some(exp_id) = entry.file_id {
            if get_file_identity(&src_path, false) != Some(exp_id) {
                errors.push(format!("{}: 条目在拖动期间已被替换", entry.display_name));
                continue;
            }
        }
        match transfer_file_into_container_dir(&src_path, desk_pin.final_path(), true) {
            Ok(desk_file_path) => {
                moved_desk_paths.push(desk_file_path);
                removed_keys.insert(entry.key_id.clone());
            }
            Err(e) => errors.push(format!("{}: {}", entry.display_name, e)),
        }
    }
    drop(desk_pin);
    drop(src_pin);

    let mut sys_restored_any = false;
    let mut sys_restored_ok: HashSet<String> = HashSet::new();
    for kind in &restored_sys_icons {
        if set_system_icon_hidden_in_reg(kind.clsid_braced_upper(), false) {
            sys_restored_any = true;
            sys_restored_ok.insert(kind.clsid_braced_lower().to_string());
        }
    }

    if !moved_desk_paths.is_empty() || !restored_sys_icons.is_empty() {
        let mut unhide_native = false;
        let restored_clsids: HashSet<&str> = restored_sys_icons
            .iter()
            .map(|k| k.clsid_braced_lower())
            .collect();
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    for rk in &removed_keys {
                        eng.config.manual_assignments.remove(rk);
                        eng.config.pinned_items.remove(rk);
                    }
                    if !restored_clsids.is_empty() {
                        // 仅当写回注册表实际成功后才移除归还追踪记录，失败项保留以便下次恢复
                        eng.config.hidden_system_icons_by_us.retain(|s| {
                            SystemIconKind::from_clsid_or_key(s)
                                .map(|k| !sys_restored_ok.contains(k.clsid_braced_lower()))
                                .unwrap_or(true)
                        });
                        for f in &mut eng.config.fences {
                            f.system_icons.retain(|s| {
                                SystemIconKind::from_clsid_or_key(s)
                                    .map(|k| !restored_clsids.contains(k.clsid_braced_lower()))
                                    .unwrap_or(true)
                            });
                        }
                    }
                    if let Some(src_f) = eng.config.fences.iter_mut().find(|f| f.id == src_fence_id)
                    {
                        src_f.custom_order.retain(|k| !removed_keys.contains(k));
                    }
                    if let Some(src_rt) = eng.runtimes.get_mut(&src_fence_id) {
                        src_rt.selected_keys.retain(|k| !removed_keys.contains(k));
                    }
                    if eng.config.hide_native_icons {
                        eng.config.hide_native_icons = false;
                        unhide_native = true;
                    }
                    let _ = eng.config.save_atomic();
                }
            }
        });

        if unhide_native {
            if let Some(chain) = find_verified_desktop_chain() {
                let _ = set_verified_listview_visible(chain, true);
            }
            let _ = save_takeover_state_file(None);
        }

        if !moved_desk_paths.is_empty() {
            if let Some(scr_pt) = drop_scr_pt {
                spawn_position_desktop_items_at_screen_pt(moved_desk_paths, scr_pt);
            } else {
                for dp in &moved_desk_paths {
                    notify_shell_fs_change(None, Some(dp));
                }
            }
        }
        if sys_restored_any {
            refresh_native_desktop_view();
        }
        rescan_desktop_and_refresh();
    } else {
        repaint_single_fence(src_fence_id);
    }

    if !errors.is_empty() {
        let preview: Vec<&str> = errors.iter().take(4).map(|s| s.as_str()).collect();
        show_warning_box(
            hwnd,
            "部分项目移回桌面未完成",
            &format!("以下项目未能移回桌面：\n{}", preview.join("\n")),
        );
    }
}

fn create_item_inside_fence(hwnd: HWND, fence_id: u32, fence: &FenceGroup, is_folder: bool) {
    let orig_dir_id = match lock_fence_write_destination(fence) {
        Ok(pin) => pin.dir_id(),
        Err(e) => {
            show_warning_box(hwnd, "目标容器目录不可写", &e);
            return;
        }
    };
    let caption = if is_folder {
        "在此容器新建文件夹"
    } else {
        "在此容器新建文本文档"
    };
    let init = if is_folder {
        "新建文件夹"
    } else {
        "新建文本文档.txt"
    };
    let Some(name) = prompt_text_modal(hwnd, caption, init) else {
        return;
    };

    // 弹窗确认后重新锁定目标目录句柄（无 FILE_SHARE_DELETE）并核验目录身份未变，在持有锁期间完成创建
    let dir_pin = match lock_fence_write_destination(fence) {
        Ok(pin) if pin.dir_id() == orig_dir_id => pin,
        Ok(_) => {
            show_warning_box(
                hwnd,
                "新建已中止",
                "目标容器目录在输入期间已发生变化，已取消写入",
            );
            return;
        }
        Err(e) => {
            show_warning_box(hwnd, "新建已中止", &e);
            return;
        }
    };

    let create_res = create_new_real_item_in_dir(dir_pin.final_path(), &name, is_folder);
    drop(dir_pin);

    match create_res {
        Ok(created) => {
            let new_key = make_stable_key_id(created.as_os_str());
            ENGINE.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(eng) = b.as_mut() {
                        if !fence.kind.is_portal() {
                            eng.config
                                .manual_assignments
                                .insert(new_key.clone(), fence_id);
                        }
                        if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                            rt.selected_keys.clear();
                            rt.selected_keys.insert(new_key.clone());
                            rt.anchor_item_key = Some(new_key);
                        }
                        let _ = eng.config.save_atomic();
                    }
                }
            });
            rescan_desktop_and_refresh();
        }
        Err(e) => {
            show_warning_box(hwnd, "新建条目失败", &e);
        }
    }
}

fn paste_clipboard_files_into_fence(hwnd: HWND, fence_id: u32, fence: &FenceGroup) {
    let (files, truncated) = read_clipboard_hdrop_files_checked(hwnd);
    if files.is_empty() {
        if truncated {
            show_warning_box(
                hwnd,
                "粘贴受限提示",
                "剪贴板中的文件数量或路径长度超出安全上限，未能读取粘贴列表",
            );
        }
        return;
    }
    // 全程持有不带 FILE_SHARE_DELETE 的可信目录锁，阻止批量粘贴途中目录及其祖先被替换成 Junction
    let dir_pin = match lock_fence_write_destination(fence) {
        Ok(pin) => pin,
        Err(e) => {
            show_warning_box(hwnd, "粘贴目标不可用", &e);
            return;
        }
    };
    let mut new_keys = Vec::new();
    let mut errors = Vec::new();
    if truncated {
        errors.push(format!(
            "注意：剪贴板项目超出单次 {} 项或路径上限，部分超限项未粘贴",
            MAX_HDROP_FILES
        ));
    }
    for src in files {
        match transfer_file_into_container_dir(&src, dir_pin.final_path(), false) {
            Ok(dst) => new_keys.push(make_stable_key_id(dst.as_os_str())),
            Err(e) => errors.push(format!("{}: {}", src.display(), e)),
        }
    }
    drop(dir_pin);

    if !new_keys.is_empty() {
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    if !fence.kind.is_portal() {
                        for k in &new_keys {
                            eng.config.manual_assignments.insert(k.clone(), fence_id);
                        }
                        let _ = eng.config.save_atomic();
                    }
                    if let Some(rt) = eng.runtimes.get_mut(&fence_id) {
                        rt.selected_keys = new_keys.iter().cloned().collect();
                        rt.anchor_item_key = new_keys.first().cloned();
                    }
                }
            }
        });
        rescan_desktop_and_refresh();
    }
    if !errors.is_empty() {
        let preview: Vec<&str> = errors.iter().take(4).map(|s| s.as_str()).collect();
        show_warning_box(
            hwnd,
            "部分粘贴文件未完成",
            &format!("以下项目未能粘贴：\n{}", preview.join("\n")),
        );
    }
}

fn handle_ole_drag_over_callback(
    hwnd: HWND,
    scr_pt: POINT,
    key_state: u32,
    allowed: u32,
    has_files: bool,
    has_sys_icons: bool,
) -> u32 {
    const MK_CONTROL: u32 = 0x0008;
    let mut repaint_fid: Option<u32> = None;
    let mut start_hover_timer = false;
    let mut accepted = false;

    let mut client_pt = scr_pt;
    unsafe {
        let _ = ScreenToClient(hwnd, &mut client_pt);
    }

    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    if let (Some(f), Some(rt)) = (
                        eng.config.fences.iter().find(|f| f.id == fid).cloned(),
                        eng.runtimes.get_mut(&fid),
                    ) {
                        let is_portal = f.kind.is_portal();
                        // 门户栅栏对应真实物理文件夹，不接收纯虚拟系统图标；普通栅栏全部接收
                        let can_accept = if is_portal {
                            has_files
                        } else {
                            has_files || has_sys_icons
                        };
                        if !can_accept {
                            if rt.drop_slot.is_some() {
                                rt.drop_slot = None;
                                repaint_fid = Some(fid);
                            }
                            return;
                        }
                        accepted = true;
                        if f.rolled_up && !rt.hover_expanded {
                            rt.hover_expanded = true;
                            start_hover_timer = true;
                            repaint_fid = Some(fid);
                        }
                        let is_col = f.rolled_up && !rt.hover_expanded;
                        let slot = if is_col {
                            rt.items.len()
                        } else {
                            let m = compute_fence_metrics(&f, rt, eng.config.icon_scale, false);
                            m.hit_drop_slot(client_pt.x, client_pt.y, rt.scroll_y, rt.items.len())
                        };
                        if rt.drop_slot != Some(slot) {
                            rt.drop_slot = Some(slot);
                            repaint_fid = Some(fid);
                        }
                    }
                }
            }
        }
    });

    if start_hover_timer {
        unsafe {
            let _ = SetTimer(hwnd, TIMER_ROLL_HOVER_GUARD, 180, 0);
        }
    }
    if let Some(fid) = repaint_fid {
        repaint_single_fence(fid);
    }
    if !accepted {
        return DROPEFFECT_NONE;
    }

    // 严格遵守源端 `allowed` 掩码且只返回单一标准操作效果（绝不透传辅助位）
    if (key_state & MK_CONTROL) != 0 && (allowed & DROPEFFECT_COPY) != 0 {
        DROPEFFECT_COPY
    } else if (allowed & DROPEFFECT_MOVE) != 0 {
        DROPEFFECT_MOVE
    } else if (allowed & DROPEFFECT_COPY) != 0 {
        DROPEFFECT_COPY
    } else if (allowed & DROPEFFECT_LINK) != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

fn handle_ole_drag_leave_callback(hwnd: HWND) {
    let mut repaint_fid: Option<u32> = None;
    ENGINE.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(eng) = b.as_mut() {
                if let Some(&fid) = eng.hwnd_to_id.get(&hwnd) {
                    if let Some(rt) = eng.runtimes.get_mut(&fid) {
                        if rt.drop_slot.is_some() {
                            rt.drop_slot = None;
                            repaint_fid = Some(fid);
                        }
                    }
                }
            }
        }
    });
    if let Some(fid) = repaint_fid {
        repaint_single_fence(fid);
    }
}

fn handle_ole_drop_callback(hwnd: HWND, payload: ExternalDropPayload) -> bool {
    let pushed = PENDING_OLE_DROPS.with(|q| {
        if let Ok(mut map) = q.try_borrow_mut() {
            map.entry(hwnd).or_default().push(payload);
            true
        } else {
            false
        }
    });
    if !pushed {
        return false;
    }
    let posted = unsafe { PostMessageW(hwnd, WM_APP_EXTERNAL_OLE_DROP, 0, 0) != 0 };
    if !posted {
        PENDING_OLE_DROPS.with(|q| {
            if let Ok(mut map) = q.try_borrow_mut() {
                if let Some(vec) = map.get_mut(&hwnd) {
                    let _ = vec.pop();
                }
            }
        });
    }
    posted
}

unsafe fn handle_external_drop_files(hwnd: HWND, hdrop: HDROP) {
    let drop_client_pt = query_hdrop_client_point(hdrop).unwrap_or_default();
    let (paths, truncated) = extract_bounded_hdrop_paths_checked(hdrop);
    DragFinish(hdrop);

    let mut items = Vec::with_capacity(paths.len());
    for p in paths {
        if let Some(sys_kind) = SystemIconKind::from_fs_path(&p) {
            items.push(ExternalDropItem::SystemIcon(sys_kind));
        } else {
            items.push(ExternalDropItem::FilePath(p));
        }
    }
    handle_external_ole_drop_payload(
        hwnd,
        ExternalDropPayload {
            items,
            client_pt: drop_client_pt,
            screen_pt: drop_client_pt,
            truncated,
            force_copy: false,
        },
    );
}

fn handle_external_ole_drop_payload(hwnd: HWND, payload: ExternalDropPayload) {
    let ExternalDropPayload {
        items,
        client_pt,
        truncated,
        force_copy,
        ..
    } = payload;

    if items.is_empty() {
        if truncated {
            show_warning_box(
                hwnd,
                "拖入受限提示",
                "拖入的文件数量或路径长度超出安全上限，已取消本次拖入",
            );
        }
        return;
    }

    let _ops_lock = match ContainerOpsLockGuard::acquire(8_000) {
        Ok(g) => g,
        Err(e) => {
            show_warning_box(hwnd, "拖入目标容器繁忙", &e);
            return;
        }
    };

    let target_ctx = ENGINE.with(|cell| {
        let b = cell.try_borrow().ok()?;
        let eng = b.as_ref()?;
        let &fid = eng.hwnd_to_id.get(&hwnd)?;
        let fence = eng.config.fences.iter().find(|f| f.id == fid)?.clone();
        let drop_slot = eng.runtimes.get(&fid).map(|rt| {
            let is_col = fence.rolled_up && !rt.hover_expanded;
            if is_col {
                rt.items.len()
            } else {
                let m = compute_fence_metrics(&fence, rt, eng.config.icon_scale, false);
                m.hit_drop_slot(client_pt.x, client_pt.y, rt.scroll_y, rt.items.len())
            }
        });
        Some((fence, drop_slot))
    });

    let Some((fence, drop_slot)) = target_ctx else {
        return;
    };

    let is_portal = fence.kind.is_portal();
    let mut sys_icons_to_add: Vec<SystemIconKind> = Vec::new();
    let mut file_paths: Vec<PathBuf> = Vec::new();

    for it in items {
        match it {
            ExternalDropItem::SystemIcon(k) => {
                if !is_portal && !sys_icons_to_add.contains(&k) {
                    sys_icons_to_add.push(k);
                }
            }
            ExternalDropItem::FilePath(p) => {
                if let Some(k) = SystemIconKind::from_fs_path(&p) {
                    if !is_portal && !sys_icons_to_add.contains(&k) {
                        sys_icons_to_add.push(k);
                    }
                } else {
                    file_paths.push(p);
                }
            }
        }
    }

    let mut assigned_keys = Vec::new();
    let mut any_changed = false;
    let mut errors = Vec::new();
    if truncated {
        errors.push(format!(
            "注意：拖入项目数超过单次 {} 项安全上限，超出部分未移入",
            MAX_HDROP_FILES
        ));
    }

    // 1. 优先处理拖入的真实文件/快捷方式/文件夹
    if !file_paths.is_empty() {
        let dir_pin = match lock_fence_write_destination(&fence) {
            Ok(pin) => pin,
            Err(e) => {
                show_warning_box(hwnd, "拖入目标容器不可用", &e);
                return;
            }
        };
        let dst_dir_id = dir_pin.dir_id();
        let (user_desk, pub_desk) = get_known_desktop_dirs();
        let user_desk_id = get_file_identity(&user_desk, true);
        let pub_desk_id = pub_desk.as_ref().and_then(|p| get_file_identity(p, true));

        for p in file_paths {
            if !p.is_absolute() || std::fs::symlink_metadata(&p).is_err() {
                continue;
            }
            // 安全防呆：禁止直接移动盘符根目录或桌面根目录本身
            if p.parent().is_none() {
                errors.push(format!("{}: 不可直接移入磁盘根目录", p.display()));
                continue;
            }
            let self_id = get_file_identity(&p, true);
            if self_id.is_some() && (self_id == user_desk_id || self_id == pub_desk_id) {
                errors.push(format!("{}: 不可直接移入桌面根目录本身", p.display()));
                continue;
            }

            let parent_id = p.parent().and_then(|par| get_file_identity(par, true));
            let already_in_this_container = parent_id == Some(dst_dir_id);
            let from_native_desktop =
                parent_id.is_some() && (parent_id == user_desk_id || parent_id == pub_desk_id);

            if already_in_this_container {
                if !is_portal {
                    assigned_keys.push(make_stable_key_id(p.as_os_str()));
                    any_changed = true;
                }
            } else if !force_copy && should_create_shortcut_instead_of_move(&p) {
                match create_desktop_shortcut(&p, dir_pin.final_path()) {
                    Ok(lnk) => {
                        if !is_portal {
                            assigned_keys.push(make_stable_key_id(lnk.as_os_str()));
                        }
                        any_changed = true;
                    }
                    Err(e) => errors.push(format!("{}: {}", p.display(), e)),
                }
            } else {
                let is_move = !force_copy;
                match transfer_file_into_container_dir(&p, dir_pin.final_path(), is_move) {
                    Ok(moved) => {
                        if is_move && from_native_desktop {
                            notify_shell_fs_change(Some(&p), None);
                        }
                        if !is_portal {
                            assigned_keys.push(make_stable_key_id(moved.as_os_str()));
                        }
                        any_changed = true;
                    }
                    Err(e) => errors.push(format!("{}: {}", p.display(), e)),
                }
            }
        }
        drop(dir_pin);
    }

    // 2. 处理拖入的五大 Windows 桌面系统虚拟图标（此电脑/用户文件夹/回收站/控制面板/网络）
    let mut sys_hidden_changed = false;
    if !is_portal && !sys_icons_to_add.is_empty() {
        for kind in &sys_icons_to_add {
            assigned_keys.push(kind.key_id());
            any_changed = true;
        }
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    let add_clsids: HashSet<&str> = sys_icons_to_add
                        .iter()
                        .map(|k| k.clsid_braced_lower())
                        .collect();
                    let add_keys: HashSet<String> =
                        sys_icons_to_add.iter().map(|k| k.key_id()).collect();
                    for f in &mut eng.config.fences {
                        if f.id != fence.id {
                            f.system_icons.retain(|s| {
                                SystemIconKind::from_clsid_or_key(s)
                                    .map(|k| !add_clsids.contains(k.clsid_braced_lower()))
                                    .unwrap_or(true)
                            });
                            f.custom_order.retain(|k| !add_keys.contains(k));
                        }
                    }
                    if let Some(fg) = eng.config.fences.iter_mut().find(|f| f.id == fence.id) {
                        let mut to_hide_now: Vec<SystemIconKind> = Vec::new();
                        for k in &sys_icons_to_add {
                            let lower = k.clsid_braced_lower().to_string();
                            if !fg.system_icons.iter().any(|x| x.eq_ignore_ascii_case(&lower)) {
                                fg.system_icons.push(lower.clone());
                            }
                            if !is_system_icon_hidden_in_reg(k.clsid_braced_lower()) {
                                to_hide_now.push(*k);
                            }
                        }
                        if !to_hide_now.is_empty() {
                            // 写前日志顺序：先将归还意图落盘到 config.json，再改注册表；写注册表失败则安全回滚记录
                            let mut newly_recorded: Vec<String> = Vec::new();
                            for k in &to_hide_now {
                                let lower = k.clsid_braced_lower().to_string();
                                if !eng
                                    .config
                                    .hidden_system_icons_by_us
                                    .iter()
                                    .any(|x| x.eq_ignore_ascii_case(&lower))
                                {
                                    eng.config.hidden_system_icons_by_us.push(lower.clone());
                                    newly_recorded.push(lower);
                                }
                            }
                            let _ = eng.config.save_atomic();
                            for k in &to_hide_now {
                                let lower = k.clsid_braced_lower();
                                if set_system_icon_hidden_in_reg(k.clsid_braced_upper(), true) {
                                    sys_hidden_changed = true;
                                } else if newly_recorded
                                    .iter()
                                    .any(|x| x.eq_ignore_ascii_case(lower))
                                {
                                    eng.config
                                        .hidden_system_icons_by_us
                                        .retain(|x| !x.eq_ignore_ascii_case(lower));
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    if !assigned_keys.is_empty() {
        ENGINE.with(|cell| {
            if let Ok(mut b) = cell.try_borrow_mut() {
                if let Some(eng) = b.as_mut() {
                    for k in &assigned_keys {
                        eng.config.manual_assignments.insert(k.clone(), fence.id);
                    }
                    if let Some(slot) = drop_slot {
                        let orig_keys: Vec<String> = eng
                            .runtimes
                            .get(&fence.id)
                            .map(|rt| rt.items.iter().map(|it| it.key_id.clone()).collect())
                            .unwrap_or_default();
                        let assigned_set: HashSet<&str> =
                            assigned_keys.iter().map(|s| s.as_str()).collect();
                        // 扣除原插槽前被重新排序项的数量，避免同栏外部拖放调序向后多移一位
                        let ins_pos = orig_keys[..slot.min(orig_keys.len())]
                            .iter()
                            .filter(|k| !assigned_set.contains(k.as_str()))
                            .count();
                        let mut existing: Vec<String> = orig_keys
                            .into_iter()
                            .filter(|k| !assigned_set.contains(k.as_str()))
                            .collect();
                        let ins = ins_pos.min(existing.len());
                        for (offset, k) in assigned_keys.iter().enumerate() {
                            existing.insert(ins + offset, k.clone());
                        }
                        if let Some(fg) = eng.config.fences.iter_mut().find(|f| f.id == fence.id) {
                            fg.sort_mode = SortMode::SmartPriority;
                            fg.custom_order = existing;
                        }
                    }
                    if let Some(rt) = eng.runtimes.get_mut(&fence.id) {
                        rt.selected_keys = assigned_keys.iter().cloned().collect();
                        rt.anchor_item_key = assigned_keys.first().cloned();
                    }
                    let _ = eng.config.save_atomic();
                }
            }
        });
    }
    if sys_hidden_changed {
        refresh_native_desktop_view();
    }
    if any_changed {
        rescan_desktop_and_refresh();
    }
    if !errors.is_empty() {
        let preview: Vec<&str> = errors.iter().take(4).map(|s| s.as_str()).collect();
        show_warning_box(
            hwnd,
            "部分拖入项目未完成",
            &format!("以下项目未能移入容器：\n{}", preview.join("\n")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exact_key_migration_preserves_same_filename_in_other_fences() {
        let mut cfg = AppConfig::default();
        cfg.fences.push(FenceGroup {
            id: 21,
            title: "栏A".into(),
            kind: FenceKind::Normal { category_id: 21 },
            accent_rgb: 0x38BDF8,
            x: 0,
            y: 0,
            w: 320,
            h: 240,
            monitor_device: String::new(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: vec![r"c:\appdata\prismfence\containers\fence_21\report.pdf".into()],
            system_icons: vec![],
        });
        cfg.fences.push(FenceGroup {
            id: 22,
            title: "栏B".into(),
            kind: FenceKind::Normal { category_id: 22 },
            accent_rgb: 0x2DD4BF,
            x: 340,
            y: 0,
            w: 320,
            h: 240,
            monitor_device: String::new(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: vec![r"c:\appdata\prismfence\containers\fence_22\report.pdf".into()],
            system_icons: vec![],
        });

        let k21 = r"c:\appdata\prismfence\containers\fence_21\report.pdf".to_string();
        let k22 = r"c:\appdata\prismfence\containers\fence_22\report.pdf".to_string();
        cfg.manual_assignments.insert(k21.clone(), 21);
        cfg.manual_assignments.insert(k22.clone(), 22);
        cfg.pinned_items.insert(k22.clone());

        // 迁移栏 21 内的 report.pdf，绝不能串改或清除栏 22 内同名的 report.pdf！
        let k21_new = r"c:\users\demo\desktop\report.pdf";
        migrate_item_keys_in_config(&mut cfg, &k21, k21_new, None);

        assert_eq!(cfg.manual_assignments.get(&k22), Some(&22));
        assert!(cfg.pinned_items.contains(&k22));
        assert_eq!(cfg.fences[1].custom_order, vec![k22]);
        assert!(cfg.fences[0].custom_order.is_empty());

        // 验证容器路径键提取栅栏 ID
        assert_eq!(
            extract_fence_id_from_container_key(
                r"c:\users\demo\appdata\roaming\prismfence\containers\fence_26\app.lnk"
            ),
            Some(26)
        );
    }

    #[test]
    fn test_peek_topmost_uses_80_opacity_and_restores_original() {
        let cfg = AppConfig {
            opacity_pct: 0,
            ..Default::default()
        };
        let mut eng = SharedDesktopEngine {
            config: cfg,
            native_takeover: None,
            desktop_entries: Vec::new(),
            runtimes: HashMap::new(),
            hwnd_to_id: HashMap::new(),
            ghost_hwnd: 0,
            control_notify_hwnd: 0,
            peek_topmost_until: None,
            gesture: ActiveGesture::None,
        };
        // 常态下严格遵守用户设置的 0%
        assert_eq!(
            effective_fence_opacity_pct(eng.config.opacity_pct, eng.peek_topmost_until),
            0
        );
        // 浮出置顶时临时采用 80% 不透明度，不修改原配置
        eng.peek_topmost_until = Some(Instant::now() + Duration::from_secs(60));
        assert_eq!(
            effective_fence_opacity_pct(eng.config.opacity_pct, eng.peek_topmost_until),
            80
        );
        assert_eq!(eng.config.opacity_pct, 0);
        // 再次点击或 1 分钟沉底后自动还原为原配置 0%
        eng.peek_topmost_until = None;
        assert_eq!(
            effective_fence_opacity_pct(eng.config.opacity_pct, eng.peek_topmost_until),
            0
        );
    }

    #[test]
    fn test_desktop_z_order_reconcile_for_show_desktop_and_restore() {
        let desk: HWND = 0x100;
        let chrome: HWND = 0x200;
        let f1: HWND = 0x301;
        let f2: HWND = 0x302;
        let tray: HWND = 0x400;
        let cloaked_uwp: HWND = 0x500;

        // 1. 正常办公态：[Tray(topmost), Chrome, F1, F2, CloakedUWP(不可见), Progman] -> 零重排
        let normal = vec![
            ZOrderNode { hwnd: tray, is_fence: false, is_topmost: true, is_visible_normal_app: false },
            ZOrderNode { hwnd: chrome, is_fence: false, is_topmost: false, is_visible_normal_app: true },
            ZOrderNode { hwnd: f1, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: f2, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: cloaked_uwp, is_fence: false, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: desk, is_fence: false, is_topmost: false, is_visible_normal_app: false },
        ];
        assert!(!plan_desktop_z_reconcile(&normal, desk).needs_reorder);

        // 2. 点击右下角「显示桌面」/ Win+D：[Tray(topmost), Progman, Chrome, F1, F2] -> 必须立刻提到 HWND_TOP（Progman 正上方）
        let show_desktop = vec![
            ZOrderNode { hwnd: tray, is_fence: false, is_topmost: true, is_visible_normal_app: false },
            ZOrderNode { hwnd: desk, is_fence: false, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: chrome, is_fence: false, is_topmost: false, is_visible_normal_app: true },
            ZOrderNode { hwnd: f1, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: f2, is_fence: true, is_topmost: false, is_visible_normal_app: false },
        ];
        let p_show = plan_desktop_z_reconcile(&show_desktop, desk);
        assert!(p_show.needs_reorder);
        assert_eq!(p_show.insert_after, HWND_TOP);

        // 3. 「显示桌面」归位后：[Tray(topmost), F1, F2, Progman, Chrome] -> 保持稳定零重排
        let show_desktop_settled = vec![
            ZOrderNode { hwnd: tray, is_fence: false, is_topmost: true, is_visible_normal_app: false },
            ZOrderNode { hwnd: f1, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: f2, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: desk, is_fence: false, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: chrome, is_fence: false, is_topmost: false, is_visible_normal_app: true },
        ];
        assert!(!plan_desktop_z_reconcile(&show_desktop_settled, desk).needs_reorder);

        // 4. 切回普通软件：[Tray(topmost), F1, F2, Chrome, Progman] -> 立刻沉回 Chrome 下方、Progman 上方
        let back_to_work = vec![
            ZOrderNode { hwnd: tray, is_fence: false, is_topmost: true, is_visible_normal_app: false },
            ZOrderNode { hwnd: f1, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: f2, is_fence: true, is_topmost: false, is_visible_normal_app: false },
            ZOrderNode { hwnd: chrome, is_fence: false, is_topmost: false, is_visible_normal_app: true },
            ZOrderNode { hwnd: desk, is_fence: false, is_topmost: false, is_visible_normal_app: false },
        ];
        let p_back = plan_desktop_z_reconcile(&back_to_work, desk);
        assert!(p_back.needs_reorder);
        assert_eq!(p_back.insert_after, chrome);

        // 5. 回归验证：常态下若任何栅栏残留 WS_EX_TOPMOST（即使排在 Progman 之上），必须识别并触发降级重排
        let stray_topmost = vec![
            ZOrderNode { hwnd: f1, is_fence: true, is_topmost: true, is_visible_normal_app: false },
            ZOrderNode { hwnd: desk, is_fence: false, is_topmost: false, is_visible_normal_app: false },
        ];
        let p_stray = plan_desktop_z_reconcile(&stray_topmost, desk);
        assert!(p_stray.needs_reorder);
        assert!(p_stray.has_stray_topmost_fence);
    }
}
