// src/model.rs — 核心领域模型、门户目录边界校验、配置严格验证与安全原子快照系统
use crate::json::{parse_json, JsonVal, MAX_JSON_BYTES};
use crate::win_api::get_app_data_dir;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// 用户自建栅栏/门户起始 ID，与预设智能分类 ID (1..=99) 完全隔离，彻底杜绝撞号
pub const USER_FENCE_ID_START: u32 = 1000;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePreset {
    ObsidianGlass,
    AuroraFrost,
    AmethystNight,
    EmeraldStudio,
    DaylightMist,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 5] = [
        ThemePreset::ObsidianGlass,
        ThemePreset::AuroraFrost,
        ThemePreset::AmethystNight,
        ThemePreset::EmeraldStudio,
        ThemePreset::DaylightMist,
    ];

    pub fn as_id(&self) -> &'static str {
        match self {
            Self::ObsidianGlass => "obsidian_glass",
            Self::AuroraFrost => "aurora_frost",
            Self::AmethystNight => "amethyst_night",
            Self::EmeraldStudio => "emerald_studio",
            Self::DaylightMist => "daylight_mist",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "aurora_frost" => Self::AuroraFrost,
            "amethyst_night" => Self::AmethystNight,
            "emerald_studio" => Self::EmeraldStudio,
            "daylight_mist" => Self::DaylightMist,
            _ => Self::ObsidianGlass,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::ObsidianGlass => "深海曜石",
            Self::AuroraFrost => "极光青璃",
            Self::AmethystNight => "暗夜紫晶",
            Self::EmeraldStudio => "森系翡翠",
            Self::DaylightMist => "浅色晨雾",
        }
    }

    pub fn palette(&self) -> ThemePalette {
        match self {
            Self::ObsidianGlass => ThemePalette {
                is_light: false,
                card_top_rgb: 0x131F33,
                card_bot_rgb: 0x0B1322,
                header_tint_rgb: 0x1B2B45,
                border_top_rgba: (255, 255, 255, 48),
                border_outer_rgba: (148, 163, 184, 34),
                title_rgb: 0xF8FAFC,
                subtitle_rgb: 0x94A3B8,
                item_text_rgb: 0xF1F5F9,
                hover_fill_rgba: (56, 189, 248, 38),
                hover_border_rgba: (56, 189, 248, 110),
                default_accent_rgb: 0x38BDF8,
            },
            Self::AuroraFrost => ThemePalette {
                is_light: false,
                card_top_rgb: 0x0F252E,
                card_bot_rgb: 0x091720,
                header_tint_rgb: 0x153440,
                border_top_rgba: (165, 243, 252, 54),
                border_outer_rgba: (45, 212, 191, 38),
                title_rgb: 0xF0FDFA,
                subtitle_rgb: 0x99F6E4,
                item_text_rgb: 0xECFEFF,
                hover_fill_rgba: (45, 212, 191, 42),
                hover_border_rgba: (45, 212, 191, 120),
                default_accent_rgb: 0x2DD4BF,
            },
            Self::AmethystNight => ThemePalette {
                is_light: false,
                card_top_rgb: 0x1E1633,
                card_bot_rgb: 0x110C1F,
                header_tint_rgb: 0x2A1F47,
                border_top_rgba: (233, 213, 255, 50),
                border_outer_rgba: (192, 132, 252, 36),
                title_rgb: 0xFAF5FF,
                subtitle_rgb: 0xD8B4FE,
                item_text_rgb: 0xF3E8FF,
                hover_fill_rgba: (192, 132, 252, 42),
                hover_border_rgba: (192, 132, 252, 118),
                default_accent_rgb: 0xC084FC,
            },
            Self::EmeraldStudio => ThemePalette {
                is_light: false,
                card_top_rgb: 0x102620,
                card_bot_rgb: 0x091713,
                header_tint_rgb: 0x16352C,
                border_top_rgba: (167, 243, 208, 48),
                border_outer_rgba: (52, 211, 153, 36),
                title_rgb: 0xECFDF5,
                subtitle_rgb: 0xA7F3D0,
                item_text_rgb: 0xECFDF5,
                hover_fill_rgba: (52, 211, 153, 40),
                hover_border_rgba: (52, 211, 153, 115),
                default_accent_rgb: 0x34D399,
            },
            Self::DaylightMist => ThemePalette {
                is_light: true,
                card_top_rgb: 0xF8FAFC,
                card_bot_rgb: 0xEEF2F6,
                header_tint_rgb: 0xE2E8F0,
                border_top_rgba: (255, 255, 255, 210),
                border_outer_rgba: (100, 116, 139, 68),
                title_rgb: 0x0F172A,
                subtitle_rgb: 0x475569,
                item_text_rgb: 0x0F172A,
                hover_fill_rgba: (37, 99, 235, 28),
                hover_border_rgba: (37, 99, 235, 115),
                default_accent_rgb: 0x2563EB,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub is_light: bool,
    pub card_top_rgb: u32,
    pub card_bot_rgb: u32,
    pub header_tint_rgb: u32,
    pub border_top_rgba: (u8, u8, u8, u8),
    pub border_outer_rgba: (u8, u8, u8, u8),
    pub title_rgb: u32,
    pub subtitle_rgb: u32,
    pub item_text_rgb: u32,
    pub hover_fill_rgba: (u8, u8, u8, u8),
    pub hover_border_rgba: (u8, u8, u8, u8),
    pub default_accent_rgb: u32,
}

pub const ACCENT_SWATCHES: [u32; 7] = [
    0x38BDF8, 0x2DD4BF, 0xF97316, 0x34D399, 0xA855F7, 0xFB7185, 0xFBBF24,
];

pub fn next_accent_color(cur: u32) -> u32 {
    let idx = ACCENT_SWATCHES
        .iter()
        .position(|&c| c == cur)
        .map(|i| (i + 1) % ACCENT_SWATCHES.len())
        .unwrap_or(0);
    ACCENT_SWATCHES[idx]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconScaleMode {
    Compact,
    Standard,
    Spacious,
}

impl IconScaleMode {
    pub const ALL: [IconScaleMode; 3] = [
        IconScaleMode::Compact,
        IconScaleMode::Standard,
        IconScaleMode::Spacious,
    ];

    pub fn as_id(&self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Spacious => "spacious",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "compact" => Self::Compact,
            "spacious" => Self::Spacious,
            _ => Self::Standard,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Compact => "紧凑",
            Self::Standard => "标准",
            Self::Spacious => "舒展",
        }
    }

    pub fn metrics_dp(&self) -> (f32, f32, f32, f32) {
        match self {
            Self::Compact => (34.0, 76.0, 78.0, 8.5),
            Self::Standard => (44.0, 88.0, 92.0, 9.2),
            Self::Spacious => (54.0, 104.0, 108.0, 10.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    SmartPriority,
    NameAsc,
    ExtType,
    ModifiedDesc,
}

impl SortMode {
    pub fn as_id(&self) -> &'static str {
        match self {
            Self::SmartPriority => "smart",
            Self::NameAsc => "name",
            Self::ExtType => "type",
            Self::ModifiedDesc => "modified",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "name" => Self::NameAsc,
            "type" => Self::ExtType,
            "modified" => Self::ModifiedDesc,
            _ => Self::SmartPriority,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::SmartPriority => "智能与手动排序",
            Self::NameAsc => "按名称排序 (A→Z)",
            Self::ExtType => "按类型分组排序",
            Self::ModifiedDesc => "按最近修改时间",
        }
    }

    pub fn next(&self) -> Self {
        match self {
            Self::SmartPriority => Self::NameAsc,
            Self::NameAsc => Self::ExtType,
            Self::ExtType => Self::ModifiedDesc,
            Self::ModifiedDesc => Self::SmartPriority,
        }
    }
}

/// 严格基于文件系统 canonicalize 后的真实组件前缀判断（不人为折叠大小写，兼容区分大小写目录）
pub fn clamp_portal_subpath(root_path: &str, candidate_path: &str) -> String {
    let root_p = Path::new(root_path);
    let cand_p = Path::new(candidate_path);
    if let (Ok(canon_root), Ok(canon_cand)) = (fs::canonicalize(root_p), fs::canonicalize(cand_p)) {
        if canon_cand.is_dir() && canon_cand.starts_with(&canon_root) {
            return canon_cand.to_string_lossy().into_owned();
        }
        if canon_root.is_dir() {
            return canon_root.to_string_lossy().into_owned();
        }
    }
    root_path.to_string()
}

pub fn is_portal_at_root(root_path: &str, current_path: &str) -> bool {
    match (
        fs::canonicalize(Path::new(root_path)),
        fs::canonicalize(Path::new(current_path)),
    ) {
        (Ok(r), Ok(c)) => r == c,
        _ => true,
    }
}

pub fn resolve_verified_portal_item(root_path: &str, target: &Path) -> Option<PathBuf> {
    let canon_root = fs::canonicalize(Path::new(root_path)).ok()?;
    let canon_target = fs::canonicalize(target).ok()?;
    if canon_target.starts_with(&canon_root) && canon_target != canon_root {
        Some(canon_target)
    } else {
        None
    }
}

/// 严格校验并锁定门户目标目录句柄（不开放 `FILE_SHARE_DELETE`，存活期间内核级阻止目录及其祖先被重命名或替换为 Junction）
pub fn lock_portal_write_dir(
    root_path: &str,
    current_path: &str,
) -> Result<crate::win_api::PinnedDirGuard, String> {
    let root_pin = crate::win_api::PinnedDirGuard::open_no_reparse(Path::new(root_path))
        .map_err(|_| format!("门户根目录不可访问或已离线: {}", root_path))?;
    let cur_pin = crate::win_api::PinnedDirGuard::open_no_reparse(Path::new(current_path))
        .map_err(|_| format!("门户目标子目录不可访问、已离线或为重解析点: {}", current_path))?;
    if !cur_pin.final_path().starts_with(root_pin.final_path()) {
        return Err(format!(
            "安全拦截：门户目标子目录已超出门户根范围: {}",
            current_path
        ));
    }
    Ok(cur_pin)
}

/// 严格校验门户内破坏性操作（重命名 / 移入回收站）的选中条目，并返回已锁定父目录的 `PinnedDirGuard`（防止提交期间父目录被调包）
pub fn resolve_portal_entry_for_mutation(
    root_path: &str,
    raw_item_path: &Path,
) -> Result<(crate::win_api::PinnedDirGuard, PathBuf, (u32, u64)), String> {
    let leaf = raw_item_path
        .file_name()
        .ok_or_else(|| "无效的门户条目名称".to_string())?;
    let parent = raw_item_path
        .parent()
        .ok_or_else(|| "无法解析门户条目所在父目录".to_string())?;
    let root_pin = crate::win_api::PinnedDirGuard::open_no_reparse(Path::new(root_path))
        .map_err(|_| "门户根目录不可访问或已离线".to_string())?;
    let parent_pin = crate::win_api::PinnedDirGuard::open_no_reparse(parent)
        .map_err(|_| "条目所在父目录不可访问或为重解析点".to_string())?;
    if !parent_pin.final_path().starts_with(root_pin.final_path()) {
        return Err("安全拦截：条目父目录已超出当前门户范围".to_string());
    }
    let literal_item = parent_pin.final_path().join(leaf);
    if crate::win_api::is_reparse_point(&literal_item)? {
        return Err(
            "安全保护：门户内暂不支持直接重命名或删除符号链接/目录联接，以防误改动其指向的原件"
                .to_string(),
        );
    }
    let item_id = crate::win_api::get_file_identity(&literal_item, false)
        .ok_or_else(|| "无法读取选中条目的底层文件身份".to_string())?;
    Ok((parent_pin, literal_item, item_id))
}

/// 统一校验门户内打开/属性/复制的条目路径：允许打开门户内的 `.lnk` 快捷方式本身，其余条目须验证解析目标未越界
pub fn resolve_portal_entry_for_open(root_path: &str, raw_item_path: &Path) -> Option<PathBuf> {
    let leaf = raw_item_path.file_name()?;
    let parent = raw_item_path.parent()?;
    let canon_root = fs::canonicalize(Path::new(root_path)).ok()?;
    let canon_parent = fs::canonicalize(parent).ok()?;
    if !canon_parent.starts_with(&canon_root) {
        return None;
    }
    let literal_item = canon_parent.join(leaf);
    let is_lnk = literal_item
        .extension()
        .map(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url"))
        .unwrap_or(false);
    if is_lnk && !crate::win_api::is_reparse_point(&literal_item).unwrap_or(true) {
        return Some(literal_item);
    }
    resolve_verified_portal_item(root_path, &literal_item)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FenceKind {
    Normal {
        category_id: u32,
    },
    FolderPortal {
        root_path: String,
        current_path: String,
    },
}

impl FenceKind {
    pub fn is_portal(&self) -> bool {
        matches!(self, FenceKind::FolderPortal { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SystemIconKind {
    ThisPc,
    UserFiles,
    RecycleBin,
    ControlPanel,
    Network,
}

impl SystemIconKind {
    pub const ALL: [SystemIconKind; 5] = [
        SystemIconKind::ThisPc,
        SystemIconKind::UserFiles,
        SystemIconKind::RecycleBin,
        SystemIconKind::ControlPanel,
        SystemIconKind::Network,
    ];

    pub fn clsid_braced_lower(self) -> &'static str {
        match self {
            Self::ThisPc => "{20d04fe0-3aea-1069-a2d8-08002b30309d}",
            Self::UserFiles => "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
            Self::RecycleBin => "{645ff040-5081-101b-9f08-00aa002f954e}",
            Self::ControlPanel => "{5399e694-6ce5-4d6c-8fce-1d8870fdcba0}",
            Self::Network => "{f02c1a0d-be21-4350-88b0-7367fc96ef3c}",
        }
    }

    pub fn clsid_braced_upper(self) -> &'static str {
        match self {
            Self::ThisPc => "{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            Self::UserFiles => "{59031A47-3F72-44A7-89C5-5595FE6B30EE}",
            Self::RecycleBin => "{645FF040-5081-101B-9F08-00AA002F954E}",
            Self::ControlPanel => "{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}",
            Self::Network => "{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}",
        }
    }

    pub fn shell_parsing_name(self) -> &'static str {
        match self {
            Self::ThisPc => "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            Self::UserFiles => "::{59031A47-3F72-44A7-89C5-5595FE6B30EE}",
            Self::RecycleBin => "::{645FF040-5081-101B-9F08-00AA002F954E}",
            Self::ControlPanel => "::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}",
            Self::Network => "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}",
        }
    }

    pub fn key_id(self) -> String {
        format!("::{}", self.clsid_braced_lower())
    }

    pub fn default_priority(self) -> usize {
        match self {
            Self::ThisPc => 1,
            Self::UserFiles => 2,
            Self::RecycleBin => 3,
            Self::ControlPanel => 4,
            Self::Network => 5,
        }
    }

    pub fn display_name(self) -> String {
        match self {
            Self::ThisPc => "此电脑".to_string(),
            Self::UserFiles => std::env::var("USERNAME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "个人主目录".to_string()),
            Self::RecycleBin => "回收站".to_string(),
            Self::ControlPanel => "控制面板".to_string(),
            Self::Network => "网络".to_string(),
        }
    }

    /// 识别 `{CLSID}`、`::{CLSID}`、`shell:::{CLSID}` 形式的五大桌面系统图标（兼容控制面板双 CLSID）
    pub fn from_clsid_or_key(raw: &str) -> Option<Self> {
        let low = raw.trim().to_ascii_lowercase();
        let trimmed = low
            .strip_prefix("shell:")
            .unwrap_or(&low)
            .strip_prefix("::")
            .unwrap_or(&low)
            .trim();
        match trimmed {
            "{20d04fe0-3aea-1069-a2d8-08002b30309d}" => Some(Self::ThisPc),
            "{59031a47-3f72-44a7-89c5-5595fe6b30ee}" => Some(Self::UserFiles),
            "{645ff040-5081-101b-9f08-00aa002f954e}" => Some(Self::RecycleBin),
            "{5399e694-6ce5-4d6c-8fce-1d8870fdcba0}"
            | "{26ee0668-a00a-44d7-9371-beb064c98683}" => Some(Self::ControlPanel),
            "{f02c1a0d-be21-4350-88b0-7367fc96ef3c}" => Some(Self::Network),
            _ => None,
        }
    }

    /// 识别拖入的 `%USERPROFILE%` 根目录（Windows 桌面“个人主目录”虚拟图标在 CF_HDROP 中呈现为用户根路径）。
    /// 严格排除重解析点（Junction/符号链接），防止把用户桌面上的指向个人目录的联接点误判为系统虚拟图标！
    pub fn from_fs_path(path: &Path) -> Option<Self> {
        if crate::win_api::is_reparse_point(path).unwrap_or(false) {
            return None;
        }
        let up = std::env::var_os("USERPROFILE")?;
        if up.is_empty() {
            return None;
        }
        let up_path = PathBuf::from(&up);
        let norm = |p: &Path| {
            let s = p.to_string_lossy();
            let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
            s.trim_end_matches(['\\', '/']).to_ascii_lowercase()
        };
        if norm(path) == norm(&up_path) {
            return Some(Self::UserFiles);
        }
        None
    }

    pub fn to_desktop_entry(self) -> DesktopEntry {
        let parsing = self.shell_parsing_name();
        let prio = self.default_priority();
        DesktopEntry {
            raw_os_path: OsString::from(parsing),
            key_id: self.key_id(),
            file_id: None,
            display_name: self.display_name(),
            subtitle_path: parsing.to_string(),
            ext: String::new(),
            target_path: String::new(),
            is_dir: matches!(self, Self::UserFiles),
            is_system: true,
            is_clsid: true,
            modified_secs: u64::MAX - (prio as u64),
            default_cat_id: 30,
            default_priority: prio,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DesktopEntry {
    pub raw_os_path: OsString,     // 无损原始 UTF-16 系统路径身份（供打开、回收、快捷方式解析）
    pub key_id: String,            // 稳定归一化匹配键
    pub file_id: Option<(u32, u64)>, // 扫描时记录的底层卷号与文件索引身份（防同名替换误操作）
    pub display_name: String,      // 界面显示名称
    pub subtitle_path: String,     // 搜索框展示副标题
    pub ext: String,
    pub target_path: String,
    pub is_dir: bool,
    pub is_system: bool,       // ::{CLSID} 特殊系统图标或个人目录
    pub is_clsid: bool,        // 是否以 ::{ 开头
    pub modified_secs: u64,
    pub default_cat_id: u32,
    pub default_priority: usize,
}

#[derive(Clone, Debug)]
pub struct FenceGroup {
    pub id: u32,
    pub title: String,
    pub kind: FenceKind,
    pub accent_rgb: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub monitor_device: String,
    pub rolled_up: bool,
    pub locked: bool,
    pub sort_mode: SortMode,
    pub custom_order: Vec<String>,
    /// 已拖入本普通栅栏管理的五大 Windows 系统虚拟图标规范 CLSID（小写带花括号）
    pub system_icons: Vec<String>,
}

impl FenceGroup {
    pub fn to_json(&self) -> JsonVal {
        let mut m = BTreeMap::new();
        m.insert("id".into(), JsonVal::Num(self.id as f64));
        m.insert("title".into(), JsonVal::Str(self.title.clone()));
        match &self.kind {
            FenceKind::Normal { category_id } => {
                m.insert("kind".into(), JsonVal::Str("normal".into()));
                m.insert("category_id".into(), JsonVal::Num(*category_id as f64));
            }
            FenceKind::FolderPortal {
                root_path,
                current_path,
            } => {
                m.insert("kind".into(), JsonVal::Str("portal".into()));
                m.insert("root_path".into(), JsonVal::Str(root_path.clone()));
                m.insert("current_path".into(), JsonVal::Str(current_path.clone()));
            }
        }
        m.insert("accent_rgb".into(), JsonVal::Num(self.accent_rgb as f64));
        m.insert("x".into(), JsonVal::Num(self.x as f64));
        m.insert("y".into(), JsonVal::Num(self.y as f64));
        m.insert("w".into(), JsonVal::Num(self.w as f64));
        m.insert("h".into(), JsonVal::Num(self.h as f64));
        m.insert(
            "monitor_device".into(),
            JsonVal::Str(self.monitor_device.clone()),
        );
        m.insert("rolled_up".into(), JsonVal::Bool(self.rolled_up));
        m.insert("locked".into(), JsonVal::Bool(self.locked));
        m.insert("sort_mode".into(), JsonVal::Str(self.sort_mode.as_id().into()));
        m.insert(
            "custom_order".into(),
            JsonVal::Arr(
                self.custom_order
                    .iter()
                    .cloned()
                    .map(JsonVal::Str)
                    .collect(),
            ),
        );
        if !self.system_icons.is_empty() {
            m.insert(
                "system_icons".into(),
                JsonVal::Arr(
                    self.system_icons
                        .iter()
                        .cloned()
                        .map(JsonVal::Str)
                        .collect(),
                ),
            );
        }
        JsonVal::Obj(m)
    }

    pub fn from_json(v: &JsonVal) -> Result<Self, String> {
        let obj = v
            .as_obj()
            .ok_or_else(|| "栅栏节点必须是 JSON 对象".to_string())?;
        let id = obj
            .get("id")
            .and_then(|x| x.as_u32_exact())
            .filter(|&id| id > 0)
            .ok_or_else(|| "栅栏 id 必须为正整数".to_string())?;
        let title = obj
            .get("title")
            .and_then(|x| x.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("栅栏 #{} 缺少有效标题", id))?
            .to_string();
        let kind_str = obj.get("kind").and_then(|x| x.as_str()).unwrap_or("normal");
        let kind = match kind_str {
            "portal" => {
                if id < USER_FENCE_ID_START {
                    return Err(format!(
                        "门户栅栏 #{} 的 ID 必须不小于 {}",
                        id, USER_FENCE_ID_START
                    ));
                }
                let root = obj
                    .get("root_path")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| format!("门户栅栏 #{} 缺少 root_path", id))?
                    .to_string();
                let cur_owned = obj
                    .get("current_path")
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| root.clone());
                if !Path::new(&root).is_absolute() || !Path::new(&cur_owned).is_absolute() {
                    return Err(format!("门户栅栏 #{} 路径必须为绝对路径", id));
                }
                if Path::new(&cur_owned)
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    return Err(format!("门户栅栏 #{} 当前路径包含非法上级穿越组件", id));
                }
                // 仅当根目录与当前目录均在线可解析且明确越界时拒绝；若子目录暂时离线，原样保留 `cur_owned`（绝不静默篡改为门户根）
                if let (Ok(cr), Ok(cc)) = (
                    fs::canonicalize(Path::new(&root)),
                    fs::canonicalize(Path::new(&cur_owned)),
                ) {
                    if !cc.starts_with(&cr) {
                        return Err(format!("门户栅栏 #{} 的 current_path 超出门户根范围", id));
                    }
                }
                FenceKind::FolderPortal {
                    root_path: root,
                    current_path: cur_owned,
                }
            }
            "normal" => {
                let cat = obj
                    .get("category_id")
                    .and_then(|x| x.as_u32_exact())
                    .unwrap_or(id);
                FenceKind::Normal { category_id: cat }
            }
            other => return Err(format!("未知的栅栏类型 '{}'", other)),
        };

        let accent_rgb = obj
            .get("accent_rgb")
            .and_then(|x| x.as_u32_exact())
            .unwrap_or(0x38BDF8)
            & 0x00FF_FFFF;
        let x = obj
            .get("x")
            .and_then(|x| x.as_i32_exact())
            .ok_or_else(|| format!("栅栏 #{} 坐标 x 非法", id))?;
        let y = obj
            .get("y")
            .and_then(|x| x.as_i32_exact())
            .ok_or_else(|| format!("栅栏 #{} 坐标 y 非法", id))?;
        let w = obj
            .get("w")
            .and_then(|x| x.as_i32_exact())
            .ok_or_else(|| format!("栅栏 #{} 宽度 w 非法", id))?
            .clamp(200, 7680);
        let h = obj
            .get("h")
            .and_then(|x| x.as_i32_exact())
            .ok_or_else(|| format!("栅栏 #{} 高度 h 非法", id))?
            .clamp(120, 4320);

        let monitor_device = obj
            .get("monitor_device")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let rolled_up = obj
            .get("rolled_up")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let locked = obj.get("locked").and_then(|x| x.as_bool()).unwrap_or(false);
        let sort_mode = obj
            .get("sort_mode")
            .and_then(|x| x.as_str())
            .map(SortMode::from_id)
            .unwrap_or(SortMode::SmartPriority);
        let custom_order = obj
            .get("custom_order")
            .and_then(|x| x.as_arr())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.as_str().map(|x| x.to_lowercase()))
                    .collect()
            })
            .unwrap_or_default();
        let mut system_icons = Vec::new();
        if let Some(arr) = obj.get("system_icons").and_then(|x| x.as_arr()) {
            let mut seen_sys = HashSet::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    if let Some(kind) = SystemIconKind::from_clsid_or_key(s) {
                        let canon = kind.clsid_braced_lower().to_string();
                        if seen_sys.insert(canon.clone()) {
                            system_icons.push(canon);
                        }
                    }
                }
            }
        }

        Ok(Self {
            id,
            title,
            kind,
            accent_rgb,
            x,
            y,
            w,
            h,
            monitor_device,
            rolled_up,
            locked,
            sort_mode,
            custom_order,
            system_icons,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FenceGeometrySnapshot {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rolled_up: bool,
    /// 稳定物理显示器标识（如 `mon_primary#uid1001`），用于切换主屏时精准跟随原物理屏
    pub monitor_id: String,
    /// 相对所属显示器工作区左上角的偏移，主屏切换导致虚拟坐标原点漂移时无损映射
    pub rel_x: i32,
    pub rel_y: i32,
}

impl FenceGeometrySnapshot {
    pub fn to_json(&self) -> JsonVal {
        let mut m = BTreeMap::new();
        m.insert("x".into(), JsonVal::Num(self.x as f64));
        m.insert("y".into(), JsonVal::Num(self.y as f64));
        m.insert("w".into(), JsonVal::Num(self.w as f64));
        m.insert("h".into(), JsonVal::Num(self.h as f64));
        m.insert("rolled_up".into(), JsonVal::Bool(self.rolled_up));
        if !self.monitor_id.is_empty() {
            m.insert("monitor_id".into(), JsonVal::Str(self.monitor_id.clone()));
        }
        m.insert("rel_x".into(), JsonVal::Num(self.rel_x as f64));
        m.insert("rel_y".into(), JsonVal::Num(self.rel_y as f64));
        JsonVal::Obj(m)
    }

    pub fn from_json(v: &JsonVal) -> Option<Self> {
        let obj = v.as_obj()?;
        let x = obj.get("x")?.as_i32_exact()?.clamp(-65536, 65536);
        let y = obj.get("y")?.as_i32_exact()?.clamp(-65536, 65536);
        let w = obj.get("w")?.as_i32_exact()?.clamp(120, 7680);
        let h = obj.get("h")?.as_i32_exact()?.clamp(80, 4320);
        let rolled_up = obj
            .get("rolled_up")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let monitor_id = obj
            .get("monitor_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let rel_x = obj
            .get("rel_x")
            .and_then(|v| v.as_i32_exact())
            .unwrap_or(0)
            .clamp(-65536, 65536);
        let rel_y = obj
            .get("rel_y")
            .and_then(|v| v.as_i32_exact())
            .unwrap_or(0)
            .clamp(-65536, 65536);
        Some(Self {
            x,
            y,
            w,
            h,
            rolled_up,
            monitor_id,
            rel_x,
            rel_y,
        })
    }
}

/// 自动拓扑布局算法版本（用户手动自定义 `user_customized=true` 的档案永不覆盖；旧版自动生成的档案将自动升级重排）
pub const CURRENT_LAYOUT_ALGO_VER: u8 = 2;

#[derive(Clone, Debug)]
pub struct DisplayLayoutProfile {
    pub geometry_key: String,
    pub label: String,
    /// 记录当时拓扑的完整物理显示器稳定 ID 集合（用于准确区分“纯切主屏/换位”与“新增/拔掉空副屏”）
    pub monitor_ids: Vec<String>,
    pub user_customized: bool,
    pub layout_algo_ver: u8,
    pub last_used_secs: u64,
    pub fences: HashMap<u32, FenceGeometrySnapshot>,
}

impl DisplayLayoutProfile {
    pub fn to_json(&self) -> JsonVal {
        let mut m = BTreeMap::new();
        m.insert("geometry_key".into(), JsonVal::Str(self.geometry_key.clone()));
        m.insert("label".into(), JsonVal::Str(self.label.clone()));
        if !self.monitor_ids.is_empty() {
            m.insert(
                "monitor_ids".into(),
                JsonVal::Arr(self.monitor_ids.iter().cloned().map(JsonVal::Str).collect()),
            );
        }
        m.insert("user_customized".into(), JsonVal::Bool(self.user_customized));
        m.insert(
            "layout_algo_ver".into(),
            JsonVal::Num(self.layout_algo_ver as f64),
        );
        m.insert("last_used_secs".into(), JsonVal::Num(self.last_used_secs as f64));
        let mut fobj = BTreeMap::new();
        for (&fid, snap) in &self.fences {
            fobj.insert(fid.to_string(), snap.to_json());
        }
        m.insert("fences".into(), JsonVal::Obj(fobj));
        JsonVal::Obj(m)
    }

    pub fn from_json(v: &JsonVal) -> Option<Self> {
        let obj = v.as_obj()?;
        let geometry_key = obj
            .get("geometry_key")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let label = obj
            .get("label")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut monitor_ids = Vec::new();
        if let Some(arr) = obj.get("monitor_ids").and_then(|x| x.as_arr()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    if !s.is_empty() {
                        monitor_ids.push(s.to_string());
                    }
                }
            }
        }
        let user_customized = obj
            .get("user_customized")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let layout_algo_ver = obj
            .get("layout_algo_ver")
            .and_then(|x| x.as_u32_exact())
            .unwrap_or(0)
            .min(255) as u8;
        let last_used_secs = obj
            .get("last_used_secs")
            .and_then(|x| x.as_f64())
            .filter(|&n| n.is_finite() && n >= 0.0)
            .map(|n| n.trunc() as u64)
            .unwrap_or(0);
        let mut fences = HashMap::new();
        if let Some(fobj) = obj.get("fences").and_then(|x| x.as_obj()) {
            for (k, fv) in fobj {
                if let Ok(fid) = k.parse::<u32>() {
                    if fid > 0 {
                        if let Some(snap) = FenceGeometrySnapshot::from_json(fv) {
                            fences.insert(fid, snap);
                        }
                    }
                }
            }
        }
        if fences.is_empty() {
            return None;
        }
        Some(Self {
            geometry_key,
            label,
            monitor_ids,
            user_customized,
            layout_algo_ver,
            last_used_secs,
            fences,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnowDensity {
    Light,
    Classic,
    Rich,
    Blizzard,
}

impl SnowDensity {
    pub const ALL: [SnowDensity; 4] = [
        SnowDensity::Light,
        SnowDensity::Classic,
        SnowDensity::Rich,
        SnowDensity::Blizzard,
    ];

    pub fn as_id(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Classic => "classic",
            Self::Rich => "rich",
            Self::Blizzard => "blizzard",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "rich" => Self::Rich,
            "blizzard" => Self::Blizzard,
            _ => Self::Classic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "轻柔微雪",
            Self::Classic => "经典雪尘",
            Self::Rich => "浪漫中雪",
            Self::Blizzard => "纷飞大雪",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Light => "微雪",
            Self::Classic => "经典",
            Self::Rich => "中雪",
            Self::Blizzard => "大雪",
        }
    }

    /// 每 1920 逻辑像素宽度的粒子基准数量
    pub fn flakes_per_1920px(self) -> usize {
        match self {
            Self::Light => 54,
            Self::Classic => 96,
            Self::Rich => 148,
            Self::Blizzard => 210,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnowThemeMode {
    Auto,
    LightFrost,
    DarkGlow,
}

impl SnowThemeMode {
    pub const ALL: [SnowThemeMode; 3] = [
        SnowThemeMode::Auto,
        SnowThemeMode::LightFrost,
        SnowThemeMode::DarkGlow,
    ];

    pub fn as_id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::LightFrost => "light",
            Self::DarkGlow => "dark",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => Self::LightFrost,
            "dark" => Self::DarkGlow,
            _ => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动跟随",
            Self::LightFrost => "浅色冰晶",
            Self::DarkGlow => "深色星雪",
        }
    }

    pub fn resolve_is_light(self, system_taskbar_light: bool) -> bool {
        match self {
            Self::Auto => system_taskbar_light,
            Self::LightFrost => true,
            Self::DarkGlow => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskbarSnowConfig {
    pub enabled: bool,
    pub density: SnowDensity,
    pub frost_rim: bool,
    pub cursor_breeze: bool,
    pub theme_mode: SnowThemeMode,
    pub target_fps: u32,
    pub all_monitors: bool,
}

impl Default for TaskbarSnowConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            density: SnowDensity::Classic,
            frost_rim: true,
            cursor_breeze: true,
            theme_mode: SnowThemeMode::Auto,
            target_fps: 60,
            all_monitors: true,
        }
    }
}

impl TaskbarSnowConfig {
    pub fn to_json(&self) -> JsonVal {
        let mut m = BTreeMap::new();
        m.insert("enabled".into(), JsonVal::Bool(self.enabled));
        m.insert("density".into(), JsonVal::Str(self.density.as_id().into()));
        m.insert("frost_rim".into(), JsonVal::Bool(self.frost_rim));
        m.insert("cursor_breeze".into(), JsonVal::Bool(self.cursor_breeze));
        m.insert(
            "theme_mode".into(),
            JsonVal::Str(self.theme_mode.as_id().into()),
        );
        m.insert("target_fps".into(), JsonVal::Num(self.target_fps as f64));
        m.insert("all_monitors".into(), JsonVal::Bool(self.all_monitors));
        JsonVal::Obj(m)
    }

    pub fn from_json(v: &JsonVal) -> Self {
        let mut cfg = Self::default();
        let Some(obj) = v.as_obj() else {
            return cfg;
        };
        if let Some(b) = obj.get("enabled").and_then(|x| x.as_bool()) {
            cfg.enabled = b;
        }
        if let Some(s) = obj.get("density").and_then(|x| x.as_str()) {
            cfg.density = SnowDensity::from_id(s);
        }
        if let Some(b) = obj.get("frost_rim").and_then(|x| x.as_bool()) {
            cfg.frost_rim = b;
        }
        if let Some(b) = obj.get("cursor_breeze").and_then(|x| x.as_bool()) {
            cfg.cursor_breeze = b;
        }
        if let Some(s) = obj.get("theme_mode").and_then(|x| x.as_str()) {
            cfg.theme_mode = SnowThemeMode::from_id(s);
        }
        if let Some(fps) = obj.get("target_fps").and_then(|x| x.as_u32_exact()) {
            cfg.target_fps = if fps <= 35 { 30 } else { 60 };
        }
        if let Some(b) = obj.get("all_monitors").and_then(|x| x.as_bool()) {
            cfg.all_monitors = b;
        }
        cfg
    }
}

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub version: u32,
    pub theme: ThemePreset,
    pub opacity_pct: u8,
    pub icon_scale: IconScaleMode,
    pub snap_enabled: bool,
    pub hover_expand_rollup: bool,
    pub single_click_open: bool,
    pub all_fences_hidden: bool,
    pub show_tray_icon: bool,
    pub show_taskbar_btn: bool,
    pub hide_native_icons: bool,
    pub containers_migrated_v3: bool,
    pub autorun_initialized: bool,
    pub evacuated_on_exit: bool,
    /// 记录主动退出或强杀守卫归还桌面时的精确路径映射 `restored_desktop_key -> original_container_key`
    pub evacuated_restore_map: HashMap<String, String>,
    /// 记录由本程序主动在 `HideDesktopIcons\NewStartPanel` 隐藏的系统图标 CLSID（退出或强杀守卫归还桌面时仅恢复本集合）
    pub hidden_system_icons_by_us: Vec<String>,
    pub manual_assignments: HashMap<String, u32>,
    pub pinned_items: HashSet<String>,
    pub fences: Vec<FenceGroup>,
    /// 当前生效的显示器拓扑主指纹，用于热插拔副屏与切换主屏时的精确切换/自动复位
    pub active_layout_key: String,
    /// 按显示器拓扑档案独立保存的多屏/单屏布局几何，互不污染
    pub layout_profiles: HashMap<String, DisplayLayoutProfile>,
    /// 任务栏 Antigravity Frost & Snow Dust 飘雪系统设置
    pub taskbar_snow: TaskbarSnowConfig,
    pub save_blocked: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 3,
            theme: ThemePreset::ObsidianGlass,
            opacity_pct: 84,
            icon_scale: IconScaleMode::Standard,
            snap_enabled: true,
            hover_expand_rollup: true,
            single_click_open: false,
            all_fences_hidden: false,
            show_tray_icon: true,
            show_taskbar_btn: true,
            hide_native_icons: false,
            containers_migrated_v3: false,
            autorun_initialized: false,
            evacuated_on_exit: false,
            evacuated_restore_map: HashMap::new(),
            hidden_system_icons_by_us: Vec::new(),
            manual_assignments: HashMap::new(),
            pinned_items: HashSet::new(),
            fences: Vec::new(),
            active_layout_key: String::new(),
            layout_profiles: HashMap::new(),
            taskbar_snow: TaskbarSnowConfig::default(),
            save_blocked: false,
        }
    }
}

impl AppConfig {
    pub fn config_file_path() -> PathBuf {
        get_app_data_dir().join("config.json")
    }

    pub fn snapshots_dir() -> PathBuf {
        get_app_data_dir().join("snapshots")
    }

    /// 安全加载配置：仅文件不存在时返回默认；若配置文件损坏则自动备份为 .corrupted.bak 保护原数据
    pub fn load_safe() -> (Self, Option<String>) {
        let p = Self::config_file_path();
        if !p.exists() {
            return (Self::default(), None);
        }
        match Self::load_from_file(&p) {
            Ok(cfg) => (cfg, None),
            Err(err) => {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let bak = p.with_extension(format!("corrupted.{}.bak", ts));
                match fs::copy(&p, &bak) {
                    Ok(_) => (
                        Self::default(),
                        Some(format!(
                            "原配置解析异常，已安全备份至 {} ({})",
                            bak.display(),
                            err
                        )),
                    ),
                    Err(copy_err) => (
                        Self {
                            save_blocked: true,
                            ..Self::default()
                        },
                        Some(format!(
                            "原配置解析异常且备份失败 ({})，为保护原文件已锁定覆盖保存 ({})",
                            copy_err, err
                        )),
                    ),
                }
            }
        }
    }

    pub fn save_atomic(&self) -> Result<(), String> {
        if self.save_blocked {
            return Err("当前会话处于原配置保护只读模式，未覆盖原 config.json".to_string());
        }
        let dst = Self::config_file_path();
        Self::write_json_atomic(&dst, &self.to_json())
    }

    pub fn create_snapshot(&self, tag: &str) -> Result<PathBuf, String> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let safe_tag: String = tag
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let file =
            Self::snapshots_dir().join(format!("snapshot_{}_{}_{}.json", millis, seq, safe_tag));
        Self::write_json_atomic(&file, &self.to_json())?;
        Ok(file)
    }

    pub fn list_snapshots() -> Vec<PathBuf> {
        let dir = Self::snapshots_dir();
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("json"))
                    .unwrap_or(false)
            })
            .collect();
        files.sort();
        files.reverse();
        files
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let meta = fs::metadata(path).map_err(|e| format!("无法访问配置文件: {}", e))?;
        if meta.len() > (MAX_JSON_BYTES as u64) {
            return Err("配置文件体积超过安全限制".to_string());
        }
        let raw = fs::read_to_string(path).map_err(|e| format!("读取配置文件失败: {}", e))?;
        let j = parse_json(&raw)?;
        Self::from_json(&j)
    }

    /// 使用唯一独占临时文件 + sync_all 刷盘 + 原子重命名替换目标文件
    fn write_json_atomic(dst: &Path, val: &JsonVal) -> Result<(), String> {
        let parent = dst.parent().unwrap_or_else(|| Path::new("."));
        let _ = fs::create_dir_all(parent);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(
            ".prism_cfg_tmp_{}_{}.tmp",
            std::process::id(),
            seq
        ));

        let payload = val.to_string_pretty();
        if payload.len() > MAX_JSON_BYTES {
            return Err(format!(
                "配置文件序列化体积 ({} 字节) 超出安全上限 ({} 字节)，已取消写入以保护原配置",
                payload.len(),
                MAX_JSON_BYTES
            ));
        }
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("创建临时配置文件失败: {}", e))?;

        let io_res = f
            .write_all(payload.as_bytes())
            .and_then(|_| f.sync_all());
        drop(f);

        if let Err(e) = io_res {
            let _ = fs::remove_file(&tmp);
            return Err(format!("写入同步配置数据失败: {}", e));
        }

        if let Err(e) = fs::rename(&tmp, dst) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("原子替换配置文件失败: {}", e));
        }
        Ok(())
    }

    /// 在 [USER_FENCE_ID_START, u32::MAX] 区间内寻找第一个未占用的空闲 ID
    pub fn next_fence_id(&self) -> Result<u32, String> {
        let used: HashSet<u32> = self.fences.iter().map(|f| f.id).collect();
        let start = self
            .fences
            .iter()
            .map(|f| f.id)
            .filter(|id| (USER_FENCE_ID_START..u32::MAX).contains(id))
            .max()
            .map(|m| m + 1)
            .unwrap_or(USER_FENCE_ID_START);

        for cand in start..=u32::MAX {
            if !used.contains(&cand) {
                return Ok(cand);
            }
        }
        for cand in USER_FENCE_ID_START..start {
            if !used.contains(&cand) {
                return Ok(cand);
            }
        }
        Err("栅栏 ID 空间已耗尽".to_string())
    }

    pub fn prune_layout_profiles(&mut self, keep_key: &str, max_profiles: usize) {
        let cap = max_profiles.max(4);
        if self.layout_profiles.len() <= cap {
            return;
        }
        let mut keys: Vec<(String, bool, bool, u64)> = self
            .layout_profiles
            .iter()
            .map(|(k, p)| {
                (
                    k.clone(),
                    k == keep_key || k == "__legacy_unmapped__",
                    p.user_customized,
                    p.last_used_secs,
                )
            })
            .collect();
        keys.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| a.0.cmp(&b.0))
        });
        for (k, _, _, _) in keys.into_iter().skip(cap) {
            self.layout_profiles.remove(&k);
        }
    }

    pub fn to_json(&self) -> JsonVal {
        let mut m = BTreeMap::new();
        m.insert("version".into(), JsonVal::Num(self.version as f64));
        m.insert("theme".into(), JsonVal::Str(self.theme.as_id().into()));
        m.insert("opacity_pct".into(), JsonVal::Num(self.opacity_pct as f64));
        m.insert(
            "icon_scale".into(),
            JsonVal::Str(self.icon_scale.as_id().into()),
        );
        m.insert("snap_enabled".into(), JsonVal::Bool(self.snap_enabled));
        m.insert(
            "hover_expand_rollup".into(),
            JsonVal::Bool(self.hover_expand_rollup),
        );
        m.insert(
            "single_click_open".into(),
            JsonVal::Bool(self.single_click_open),
        );
        m.insert(
            "all_fences_hidden".into(),
            JsonVal::Bool(self.all_fences_hidden),
        );
        m.insert(
            "show_tray_icon".into(),
            JsonVal::Bool(self.show_tray_icon),
        );
        m.insert(
            "show_taskbar_btn".into(),
            JsonVal::Bool(self.show_taskbar_btn),
        );
        m.insert(
            "hide_native_icons".into(),
            JsonVal::Bool(self.hide_native_icons),
        );
        m.insert(
            "containers_migrated_v3".into(),
            JsonVal::Bool(self.containers_migrated_v3),
        );
        m.insert(
            "autorun_initialized".into(),
            JsonVal::Bool(self.autorun_initialized),
        );
        m.insert(
            "evacuated_on_exit".into(),
            JsonVal::Bool(self.evacuated_on_exit),
        );

        let mut evac_obj = BTreeMap::new();
        for (dk, ck) in &self.evacuated_restore_map {
            evac_obj.insert(dk.clone(), JsonVal::Str(ck.clone()));
        }
        m.insert("evacuated_restore_map".into(), JsonVal::Obj(evac_obj));

        if !self.hidden_system_icons_by_us.is_empty() {
            m.insert(
                "hidden_system_icons_by_us".into(),
                JsonVal::Arr(
                    self.hidden_system_icons_by_us
                        .iter()
                        .cloned()
                        .map(JsonVal::Str)
                        .collect(),
                ),
            );
        }

        let mut assign_obj = BTreeMap::new();
        for (k, v) in &self.manual_assignments {
            assign_obj.insert(k.clone(), JsonVal::Num(*v as f64));
        }
        m.insert("manual_assignments".into(), JsonVal::Obj(assign_obj));

        let mut pinned_vec: Vec<String> = self.pinned_items.iter().cloned().collect();
        pinned_vec.sort();
        m.insert(
            "pinned_items".into(),
            JsonVal::Arr(pinned_vec.into_iter().map(JsonVal::Str).collect()),
        );

        m.insert(
            "fences".into(),
            JsonVal::Arr(self.fences.iter().map(|f| f.to_json()).collect()),
        );
        if !self.active_layout_key.is_empty() {
            m.insert(
                "active_layout_key".into(),
                JsonVal::Str(self.active_layout_key.clone()),
            );
        }
        if !self.layout_profiles.is_empty() {
            let mut lp_obj = BTreeMap::new();
            for (k, prof) in &self.layout_profiles {
                if !k.is_empty() && !prof.fences.is_empty() {
                    lp_obj.insert(k.clone(), prof.to_json());
                }
            }
            if !lp_obj.is_empty() {
                m.insert("layout_profiles".into(), JsonVal::Obj(lp_obj));
            }
        }
        m.insert("taskbar_snow".into(), self.taskbar_snow.to_json());
        JsonVal::Obj(m)
    }

    pub fn from_json(v: &JsonVal) -> Result<Self, String> {
        let obj = v
            .as_obj()
            .ok_or_else(|| "配置文件根节点必须是 JSON 对象".to_string())?;

        let raw_version = obj
            .get("version")
            .and_then(|x| x.as_u32_exact())
            .ok_or_else(|| "缺少有效的整数 version 字段".to_string())?;
        if raw_version != 1 && raw_version != 2 && raw_version != 3 {
            return Err(format!("不支持的配置文件版本: {}", raw_version));
        }
        let version = 3;

        let theme = obj
            .get("theme")
            .and_then(|x| x.as_str())
            .map(ThemePreset::from_id)
            .unwrap_or(ThemePreset::ObsidianGlass);
        let opacity_pct = obj
            .get("opacity_pct")
            .and_then(|x| x.as_u32_exact())
            .unwrap_or(84)
            .clamp(0, 100) as u8;
        let icon_scale = obj
            .get("icon_scale")
            .and_then(|x| x.as_str())
            .map(IconScaleMode::from_id)
            .unwrap_or(IconScaleMode::Standard);
        let snap_enabled = obj
            .get("snap_enabled")
            .and_then(|x| x.as_bool())
            .unwrap_or(true);
        let hover_expand_rollup = obj
            .get("hover_expand_rollup")
            .and_then(|x| x.as_bool())
            .unwrap_or(true);
        let single_click_open = obj
            .get("single_click_open")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let all_fences_hidden = obj
            .get("all_fences_hidden")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let show_tray_icon = obj
            .get("show_tray_icon")
            .and_then(|x| x.as_bool())
            .unwrap_or(true);
        let show_taskbar_btn = obj
            .get("show_taskbar_btn")
            .and_then(|x| x.as_bool())
            .unwrap_or(true);
        // v3 物理容器仓模式下，原生桌面默认保持 100% 正常可见，方便双向自由拖放快捷方式与文件
        let hide_native_icons = if raw_version < 3 {
            false
        } else {
            obj.get("hide_native_icons")
                .and_then(|x| x.as_bool())
                .unwrap_or(false)
        };
        let containers_migrated_v3 = if raw_version < 3 {
            false
        } else {
            obj.get("containers_migrated_v3")
                .and_then(|x| x.as_bool())
                .unwrap_or(false)
        };
        let autorun_initialized = obj
            .get("autorun_initialized")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let evacuated_on_exit = obj
            .get("evacuated_on_exit")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);

        let arr = obj
            .get("fences")
            .and_then(|x| x.as_arr())
            .ok_or_else(|| "配置缺少有效的 fences 数组".to_string())?;
        if arr.is_empty() {
            return Err("fences 列表不能为空".to_string());
        }
        let mut fences = Vec::with_capacity(arr.len());
        let mut seen_ids = HashSet::new();
        for item in arr {
            let fg = FenceGroup::from_json(item)?;
            if !seen_ids.insert(fg.id) {
                return Err(format!("配置中存在重复的栅栏 ID: {}", fg.id));
            }
            fences.push(fg);
        }
        if !fences.iter().any(|f| !f.kind.is_portal()) {
            return Err("配置至少需要包含 1 个普通桌面分类栅栏".to_string());
        }

        let mut manual_assignments = HashMap::new();
        if let Some(assign_val) = obj.get("manual_assignments") {
            let aobj = assign_val
                .as_obj()
                .ok_or_else(|| "manual_assignments 必须是对象".to_string())?;
            for (k, fv) in aobj {
                let fid = fv
                    .as_u32_exact()
                    .ok_or_else(|| format!("manual_assignments['{}'] 必须为正整数", k))?;
                if seen_ids.is_empty() || seen_ids.contains(&fid) {
                    manual_assignments.insert(k.to_lowercase(), fid);
                }
            }
        }

        let mut evacuated_restore_map = HashMap::new();
        if let Some(ev_val) = obj.get("evacuated_restore_map") {
            if let Some(eobj) = ev_val.as_obj() {
                for (dk, cv) in eobj {
                    if let Some(ck) = cv.as_str() {
                        if !dk.is_empty() && !ck.is_empty() {
                            evacuated_restore_map.insert(dk.to_lowercase(), ck.to_lowercase());
                        }
                    }
                }
            }
        }

        let mut hidden_system_icons_by_us = Vec::new();
        if let Some(arr) = obj.get("hidden_system_icons_by_us").and_then(|x| x.as_arr()) {
            let mut seen_hid = HashSet::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    if let Some(kind) = SystemIconKind::from_clsid_or_key(s) {
                        let canon = kind.clsid_braced_lower().to_string();
                        if seen_hid.insert(canon.clone()) {
                            hidden_system_icons_by_us.push(canon);
                        }
                    }
                }
            }
        }

        let mut pinned_items = HashSet::new();
        if let Some(pin_val) = obj.get("pinned_items") {
            let parr = pin_val
                .as_arr()
                .ok_or_else(|| "pinned_items 必须是数组".to_string())?;
            for p in parr {
                if let Some(s) = p.as_str() {
                    pinned_items.insert(s.to_lowercase());
                }
            }
        }

        let active_layout_key = obj
            .get("active_layout_key")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();

        let mut layout_profiles = HashMap::new();
        if let Some(lp_obj) = obj.get("layout_profiles").and_then(|x| x.as_obj()) {
            for (k, pv) in lp_obj {
                if !k.is_empty() {
                    if let Some(prof) = DisplayLayoutProfile::from_json(pv) {
                        layout_profiles.insert(k.clone(), prof);
                    }
                }
            }
        }

        let taskbar_snow = obj
            .get("taskbar_snow")
            .map(TaskbarSnowConfig::from_json)
            .unwrap_or_default();

        Ok(Self {
            version,
            theme,
            opacity_pct,
            icon_scale,
            snap_enabled,
            hover_expand_rollup,
            single_click_open,
            all_fences_hidden,
            show_tray_icon,
            show_taskbar_btn,
            hide_native_icons,
            containers_migrated_v3,
            autorun_initialized,
            evacuated_on_exit,
            evacuated_restore_map,
            hidden_system_icons_by_us,
            manual_assignments,
            pinned_items,
            fences,
            active_layout_key,
            layout_profiles,
            taskbar_snow,
            save_blocked: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_validation_rejects_invalid_and_duplicate_ids() {
        assert!(AppConfig::from_json(&JsonVal::Null).is_err());

        let mut cfg = AppConfig::default();
        let id1 = cfg.next_fence_id().unwrap();
        assert!(id1 >= USER_FENCE_ID_START);
        cfg.fences.push(FenceGroup {
            id: id1,
            title: "测试A".into(),
            kind: FenceKind::Normal { category_id: id1 },
            accent_rgb: 0x38BDF8,
            x: 100,
            y: 100,
            w: 400,
            h: 300,
            monitor_device: "\\\\.\\DISPLAY1".into(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: vec![],
            system_icons: vec![],
        });
        let j = cfg.to_json();
        let parsed = AppConfig::from_json(&j).expect("valid config");
        assert_eq!(parsed.fences.len(), 1);
        assert_eq!(parsed.fences[0].id, id1);
        assert_eq!(parsed.version, 3);
        assert!(!parsed.hide_native_icons);

        // 验证 0% 全透明与 100% 实色不透明度均可无损序列化往返
        let mut zero_cfg = cfg.clone();
        zero_cfg.opacity_pct = 0;
        assert_eq!(
            AppConfig::from_json(&zero_cfg.to_json()).unwrap().opacity_pct,
            0
        );
        zero_cfg.opacity_pct = 100;
        assert_eq!(
            AppConfig::from_json(&zero_cfg.to_json()).unwrap().opacity_pct,
            100
        );
    }

    #[test]
    fn test_v2_to_v3_migration_and_roundtrip_container_transfer() {
        let mut cfg = AppConfig::default();
        let id1 = cfg.next_fence_id().unwrap();
        cfg.fences.push(FenceGroup {
            id: id1,
            title: "测试升级".into(),
            kind: FenceKind::Normal { category_id: id1 },
            accent_rgb: 0x38BDF8,
            x: 100,
            y: 100,
            w: 400,
            h: 300,
            monitor_device: "\\\\.\\DISPLAY1".into(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: vec![],
            system_icons: vec![],
        });
        // 模拟旧版 v2 配置（曾开启隐藏原生桌面图标）
        let mut raw_obj = match cfg.to_json() {
            JsonVal::Obj(m) => m,
            _ => unreachable!(),
        };
        raw_obj.insert("version".into(), JsonVal::Num(2.0));
        raw_obj.insert("hide_native_icons".into(), JsonVal::Bool(true));
        raw_obj.remove("containers_migrated_v3");

        let upgraded = AppConfig::from_json(&JsonVal::Obj(raw_obj)).expect("v2 upgrade ok");
        assert_eq!(upgraded.version, 3);
        assert!(!upgraded.hide_native_icons);
        assert!(!upgraded.containers_migrated_v3);
        assert!(!upgraded.autorun_initialized);
        assert!(!upgraded.evacuated_on_exit);

        let mut saved_exit = upgraded.clone();
        saved_exit.containers_migrated_v3 = true;
        saved_exit.autorun_initialized = true;
        saved_exit.evacuated_on_exit = true;
        let re_parsed = AppConfig::from_json(&saved_exit.to_json()).unwrap();
        assert!(re_parsed.autorun_initialized);
        assert!(re_parsed.evacuated_on_exit);

        // 模拟模拟桌面目录 <-> 栅栏物理容器目录 双向真实 Move
        let tmp_root = std::env::temp_dir().join(format!(
            "prism_v3_roundtrip_{}_{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mock_desk = tmp_root.join("Desktop");
        let mock_fence = tmp_root.join("Containers").join("fence_21");
        fs::create_dir_all(&mock_desk).unwrap();
        fs::create_dir_all(&mock_fence).unwrap();

        let desk_lnk = mock_desk.join("DemoApp.lnk");
        fs::write(&desk_lnk, b"mock shortcut payload").unwrap();
        assert!(desk_lnk.exists());

        // 1. 桌面 -> 栅栏容器
        let in_fence =
            crate::win_api::transfer_file_into_container_dir(&desk_lnk, &mock_fence, true).unwrap();
        assert!(!desk_lnk.exists());
        assert!(in_fence.exists());
        assert_eq!(in_fence.parent().unwrap(), mock_fence.as_path());

        // 2. 栅栏容器 -> 拖回桌面
        let back_to_desk =
            crate::win_api::transfer_file_into_container_dir(&in_fence, &mock_desk, true).unwrap();
        assert!(!in_fence.exists());
        assert!(back_to_desk.exists());
        assert_eq!(back_to_desk, desk_lnk);

        let _ = fs::remove_dir_all(&tmp_root);
    }

    #[test]
    fn test_system_icon_kind_parsing_and_config_roundtrip() {
        assert_eq!(
            SystemIconKind::from_clsid_or_key("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            Some(SystemIconKind::ThisPc)
        );
        assert_eq!(
            SystemIconKind::from_clsid_or_key("shell:::{645ff040-5081-101b-9f08-00aa002f954e}"),
            Some(SystemIconKind::RecycleBin)
        );
        // 兼容控制面板双 CLSID
        assert_eq!(
            SystemIconKind::from_clsid_or_key("::{26EE0668-A00A-44D7-9371-BEB064C98683}"),
            Some(SystemIconKind::ControlPanel)
        );
        assert_eq!(
            SystemIconKind::from_clsid_or_key("{5399e694-6ce5-4d6c-8fce-1d8870fdcba0}"),
            Some(SystemIconKind::ControlPanel)
        );
        assert_eq!(SystemIconKind::from_clsid_or_key("invalid"), None);

        if let Some(up) = std::env::var_os("USERPROFILE") {
            assert_eq!(
                SystemIconKind::from_fs_path(Path::new(&up)),
                Some(SystemIconKind::UserFiles)
            );
        }

        let mut cfg = AppConfig::default();
        cfg.fences.push(FenceGroup {
            id: 30,
            title: "系统与硬件外设".into(),
            kind: FenceKind::Normal { category_id: 30 },
            accent_rgb: 0x94A3B8,
            x: 0,
            y: 0,
            w: 400,
            h: 300,
            monitor_device: String::new(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: vec![SystemIconKind::ThisPc.key_id()],
            system_icons: vec![
                SystemIconKind::ThisPc.clsid_braced_lower().to_string(),
                SystemIconKind::RecycleBin.clsid_braced_lower().to_string(),
            ],
        });
        cfg.hidden_system_icons_by_us = vec![
            SystemIconKind::ThisPc.clsid_braced_lower().to_string(),
            SystemIconKind::RecycleBin.clsid_braced_lower().to_string(),
        ];

        let parsed = AppConfig::from_json(&cfg.to_json()).expect("roundtrip system_icons");
        assert_eq!(parsed.fences[0].system_icons.len(), 2);
        assert_eq!(parsed.hidden_system_icons_by_us.len(), 2);
    }

    #[test]
    fn test_taskbar_snow_config_roundtrip_and_backward_compat() {
        let mut cfg = AppConfig::default();
        cfg.fences.push(FenceGroup {
            id: 1,
            title: "常规".into(),
            kind: FenceKind::Normal { category_id: 1 },
            accent_rgb: 0x38BDF8,
            x: 0,
            y: 0,
            w: 400,
            h: 300,
            monitor_device: String::new(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: Vec::new(),
            system_icons: Vec::new(),
        });
        cfg.taskbar_snow = TaskbarSnowConfig {
            enabled: false,
            density: SnowDensity::Rich,
            frost_rim: false,
            cursor_breeze: true,
            theme_mode: SnowThemeMode::LightFrost,
            target_fps: 30,
            all_monitors: false,
        };
        let parsed = AppConfig::from_json(&cfg.to_json()).expect("roundtrip taskbar_snow");
        assert_eq!(parsed.taskbar_snow, cfg.taskbar_snow);

        // 旧版配置缺失 taskbar_snow 字段时必须向后兼容并回落默认值
        let mut legacy = cfg.to_json();
        if let JsonVal::Obj(ref mut map) = legacy {
            map.remove("taskbar_snow");
        }
        let compat = AppConfig::from_json(&legacy).expect("compat legacy config");
        assert_eq!(compat.taskbar_snow, TaskbarSnowConfig::default());
        assert!(compat.show_tray_icon);
        assert!(compat.show_taskbar_btn);

        // 显隐开关持久化往返校验
        cfg.show_tray_icon = false;
        cfg.show_taskbar_btn = false;
        let parsed_icons = AppConfig::from_json(&cfg.to_json()).expect("roundtrip taskbar icons");
        assert!(!parsed_icons.show_tray_icon);
        assert!(!parsed_icons.show_taskbar_btn);
    }
}
