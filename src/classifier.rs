// src/classifier.rs — 桌面无损路径扫描、13 领域语义自动归类与多屏防越界自适应布局引擎
use crate::model::{
    AppConfig, DesktopEntry, DisplayLayoutProfile, FenceGeometrySnapshot, FenceGroup, FenceKind,
    SortMode, CURRENT_LAYOUT_ALGO_VER, USER_FENCE_ID_START,
};
use crate::win_api::{
    compute_display_topology_keys, get_file_identity, get_known_desktop_dirs,
    get_verified_user_desktop_dir, is_system_icon_hidden_in_reg, resolve_lnk_target, MonitorInfo,
};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;

pub const CAT_AI: u32 = 21;
pub const CAT_DEV: u32 = 22;
pub const CAT_NOTE: u32 = 23;
pub const CAT_COMM: u32 = 24;
pub const CAT_CLOUD: u32 = 25;
pub const CAT_TRADE: u32 = 26;
pub const CAT_QUANT: u32 = 27;
pub const CAT_GAME_HUB: u32 = 28;
pub const CAT_GAMES: u32 = 29;
pub const CAT_SYSTEM: u32 = 30;
pub const CAT_DESIGN: u32 = 31;
pub const CAT_MEDIA: u32 = 32;
pub const CAT_DOCS: u32 = 33;

#[derive(Clone, Copy)]
pub struct CategoryMeta {
    pub id: u32,
    pub title: &'static str,
    pub accent_rgb: u32,
    pub screen_slot: u8,
}

pub const CATEGORY_METAS: [CategoryMeta; 13] = [
    CategoryMeta {
        id: CAT_AI,
        title: "AI智能体与大模型",
        accent_rgb: 0x38BDF8,
        screen_slot: 0,
    },
    CategoryMeta {
        id: CAT_DEV,
        title: "开发与逆向工程",
        accent_rgb: 0x2DD4BF,
        screen_slot: 0,
    },
    CategoryMeta {
        id: CAT_NOTE,
        title: "知识笔记与效率",
        accent_rgb: 0x818CF8,
        screen_slot: 0,
    },
    CategoryMeta {
        id: CAT_COMM,
        title: "浏览器与即时通讯",
        accent_rgb: 0x60A5FA,
        screen_slot: 0,
    },
    CategoryMeta {
        id: CAT_CLOUD,
        title: "网络云盘与跨端协作",
        accent_rgb: 0x34D399,
        screen_slot: 0,
    },
    CategoryMeta {
        id: CAT_TRADE,
        title: "证券期权与期货实盘",
        accent_rgb: 0x10B981,
        screen_slot: 1,
    },
    CategoryMeta {
        id: CAT_QUANT,
        title: "量化研究与行情复盘",
        accent_rgb: 0xF59E0B,
        screen_slot: 1,
    },
    CategoryMeta {
        id: CAT_GAME_HUB,
        title: "游戏平台与模拟器",
        accent_rgb: 0xA855F7,
        screen_slot: 1,
    },
    CategoryMeta {
        id: CAT_GAMES,
        title: "单机与独立游戏",
        accent_rgb: 0xEC4899,
        screen_slot: 1,
    },
    CategoryMeta {
        id: CAT_SYSTEM,
        title: "系统与硬件外设",
        accent_rgb: 0x94A3B8,
        screen_slot: 2,
    },
    CategoryMeta {
        id: CAT_DESIGN,
        title: "办公套件与专业设计",
        accent_rgb: 0xF97316,
        screen_slot: 2,
    },
    CategoryMeta {
        id: CAT_MEDIA,
        title: "影音媒体与创作",
        accent_rgb: 0xFB7185,
        screen_slot: 2,
    },
    CategoryMeta {
        id: CAT_DOCS,
        title: "桌面文档与收件箱",
        accent_rgb: 0xFBBF24,
        screen_slot: 2,
    },
];

/// 基于原始 UTF-16 码元构建无损不区分 ASCII 大小写的稳定身份键（若存在孤立代理对则附加 hex 后缀防碰撞）
pub fn make_stable_key_id(os: &std::ffi::OsStr) -> String {
    match os.to_str() {
        Some(valid) => valid.to_lowercase(),
        None => {
            let mut s = os.to_string_lossy().to_lowercase();
            s.push_str("#u16:");
            for u in os.encode_wide() {
                s.push_str(&format!("{:04x}", u));
            }
            s
        }
    }
}

pub fn scan_desktop_entries() -> Vec<DesktopEntry> {
    let mut entries = Vec::with_capacity(128);
    let mut seen_keys = HashSet::new();

    let user_profile_os = std::env::var_os("USERPROFILE").unwrap_or_default();

    let specials: [(OsString, &str, &str, bool, usize); 5] = [
        (
            OsString::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            "此电脑",
            "{20d04fe0-3aea-1069-a2d8-08002b30309d}",
            true,
            1,
        ),
        (
            user_profile_os,
            "个人主目录",
            "{59031a47-3f72-44a7-89c5-5595fe6b30ee}",
            false,
            2,
        ),
        (
            OsString::from("::{645FF040-5081-101B-9F08-00AA002F954E}"),
            "回收站",
            "{645ff040-5081-101b-9f08-00aa002f954e}",
            true,
            3,
        ),
        (
            OsString::from("::{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}"),
            "控制面板",
            "{5399e694-6ce5-4d6c-8fce-1d8870fdcba0}",
            true,
            4,
        ),
        (
            OsString::from("::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"),
            "网络",
            "{f02c1a0d-be21-4350-88b0-7367fc96ef3c}",
            true,
            5,
        ),
    ];

    for (raw_os, disp, clsid, is_clsid, prio) in specials {
        if raw_os.is_empty() || is_system_icon_hidden_in_reg(clsid) {
            continue;
        }
        let key_id = make_stable_key_id(&raw_os);
        if seen_keys.insert(key_id.clone()) {
            let subtitle_path = raw_os.to_string_lossy().into_owned();
            entries.push(DesktopEntry {
                raw_os_path: raw_os,
                key_id,
                file_id: None,
                display_name: disp.to_string(),
                subtitle_path,
                ext: String::new(),
                target_path: String::new(),
                is_dir: !is_clsid,
                is_system: true,
                is_clsid,
                modified_secs: u64::MAX - (prio as u64),
                default_cat_id: CAT_SYSTEM,
                default_priority: prio,
            });
        }
    }

    let (user_desk, pub_desk) = get_known_desktop_dirs();
    let mut dirs = vec![user_desk];
    if let Some(pd) = pub_desk {
        dirs.push(pd);
    }

    let mut seen_ids = HashSet::new();
    for dir in dirs {
        scan_directory_into(&dir, &mut seen_keys, &mut seen_ids, &mut entries, true);
    }

    entries
}

/// 仅扫描当前用户个人桌面上真实存在的散落文件/快捷方式/文件夹（绝不自动移走多用户共享的 Public\Desktop 项目）
pub fn scan_loose_desktop_files() -> Vec<DesktopEntry> {
    let mut entries = Vec::with_capacity(64);
    let mut seen_keys = HashSet::new();
    let mut seen_ids = HashSet::new();
    let user_desk = get_verified_user_desktop_dir().unwrap_or_else(|_| get_known_desktop_dirs().0);
    scan_directory_into(&user_desk, &mut seen_keys, &mut seen_ids, &mut entries, true);
    entries
}

/// 扫描指定普通栅栏的专属物理容器目录（`%APPDATA%\PrismFence\Containers\fence_<id>`），解析 `.lnk` 目标供分类与副标题展示
pub fn scan_fence_container_directory(fence_id: u32) -> Vec<DesktopEntry> {
    let dir = crate::win_api::container_dir_path_raw(fence_id);
    if !dir.is_dir() || crate::win_api::is_reparse_point(&dir).unwrap_or(true) {
        return Vec::new();
    }
    let mut entries = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut seen_ids = HashSet::new();
    scan_directory_into(&dir, &mut seen_keys, &mut seen_ids, &mut entries, true);
    entries
}

pub fn scan_portal_directory(dir: &Path) -> Vec<DesktopEntry> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut seen_ids = HashSet::new();
    scan_directory_into(dir, &mut seen_keys, &mut seen_ids, &mut entries, false);
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });
    entries
}

fn scan_directory_into(
    dir: &Path,
    seen_keys: &mut HashSet<String>,
    seen_ids: &mut HashSet<(u32, u64)>,
    out: &mut Vec<DesktopEntry>,
    resolve_links: bool,
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let attrs = meta.file_attributes();
        if (attrs & FILE_ATTRIBUTE_HIDDEN) != 0 || (attrs & FILE_ATTRIBUTE_SYSTEM) != 0 {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }

        let file_id = get_file_identity(&path, false);
        if let Some(fid) = file_id {
            if !seen_ids.insert(fid) {
                continue;
            }
        }

        let raw_os = path.as_os_str().to_os_string();
        let mut key_id = make_stable_key_id(&raw_os);
        if !seen_keys.insert(key_id.clone()) {
            // 若在启用大小写敏感的特殊目录内出现仅大小写不同但底层 file_id 不同的两个真实文件，保留两者并附加身份区分后缀
            if let Some((vol, idx)) = file_id {
                key_id = format!("{}#id:{:x}_{:x}", key_id, vol, idx);
                if !seen_keys.insert(key_id.clone()) {
                    continue;
                }
            } else {
                continue;
            }
        }

        let is_dir = meta.is_dir();
        let ext = if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| format!(".{}", e.to_string_lossy().to_lowercase()))
                .unwrap_or_default()
        };
        let display_name = if !is_dir && (ext == ".lnk" || ext == ".url") {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or(file_name)
        } else {
            file_name
        };

        let target_path = if resolve_links && ext == ".lnk" {
            resolve_lnk_target(&path)
        } else {
            String::new()
        };

        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let (cat_id, prio) = classify_entry(&display_name, &ext, &target_path, is_dir);
        let subtitle_path = if !target_path.is_empty() {
            target_path.clone()
        } else {
            path.to_string_lossy().into_owned()
        };

        out.push(DesktopEntry {
            raw_os_path: raw_os,
            key_id,
            file_id,
            display_name,
            subtitle_path,
            ext,
            target_path,
            is_dir,
            is_system: false,
            is_clsid: false,
            modified_secs,
            default_cat_id: cat_id,
            default_priority: prio,
        });
    }
}

pub fn classify_entry(
    display_name: &str,
    ext: &str,
    target_path: &str,
    is_dir: bool,
) -> (u32, usize) {
    if is_dir {
        return (CAT_DOCS, 10);
    }
    if !ext.is_empty() && ext != ".lnk" && ext != ".url" && ext != ".exe" {
        let prio = match ext {
            ".dwg" | ".dxf" => 20,
            ".xls" | ".xlsx" | ".csv" => 30,
            ".doc" | ".docx" | ".pdf" | ".ppt" | ".pptx" | ".md" | ".txt" => 40,
            ".png" | ".jpg" | ".jpeg" | ".webp" | ".svg" | ".mp4" | ".mkv" => 45,
            _ => 55,
        };
        return (CAT_DOCS, prio);
    }

    let n = display_name.to_lowercase();
    let t = target_path.to_lowercase();

    let exact_dict: &[(u32, &[&str])] = &[
        (
            CAT_AI,
            &[
                "antigravity",
                "antigravity tools",
                "claude",
                "claude platform",
                "gemini",
                "opencode",
                "orca",
                "codex 项目工程",
                "codex 视频制作",
                "codex 账号 a",
                "codex 账号 b",
                "codex 账号 b - 设备码登录",
                "t3 code (nightly)",
                "hermes",
                "deepseek harness",
                "workbuddy ai",
                "workbuddy",
                "aistudio-paperclip",
                "promptoptimizer",
                "pinokio",
                "comfyui",
                "locmodel",
                "google flow",
                "muse",
                "cursor",
                "windsurf",
                "cherry studio",
                "lm studio",
                "ollama",
            ],
        ),
        (
            CAT_DEV,
            &[
                "visual studio code",
                "visual studio",
                "android studio",
                "ida64",
                "ida pro",
                "dbeaver",
                "navicat premium 17",
                "wireshark",
                "qtscrcpy",
                "git bash",
                "windows terminal",
                "docker desktop",
                "postman",
                "x64dbg",
            ],
        ),
        (
            CAT_NOTE,
            &[
                "obsidian",
                "notion",
                "ticktick",
                "滴答清单",
                "koodo reader",
                "deepl",
                "中小学·高中知识图谱",
                "anki",
                "typora",
                "logseq",
                "xmind",
            ],
        ),
        (
            CAT_COMM,
            &[
                "google chrome",
                "microsoft edge",
                "firefox",
                "brave",
                "arc",
                "adspower browser",
                "微信",
                "wechat",
                "telegram",
                "qq",
                "千牛工作台",
                "飞书",
                "钉钉",
                "企业微信",
                "discord",
                "slack",
            ],
        ),
        (
            CAT_CLOUD,
            &[
                "clash verge",
                "v2rayn",
                "flclash",
                "todesk",
                "向日葵远程控制",
                "rustdesk",
                "anydesk",
                "internet download manager",
                "百度网盘",
                "阿里云盘",
                "夸克网盘",
                "onedrive",
                "vivo办公套件",
                "lenovo one",
            ],
        ),
        (
            CAT_TRADE,
            &[
                "国信iquant策略交易平台",
                "国信金太阳专业版",
                "国信金太阳智能版",
                "国信证券汇点期权客户端",
                "国泰君安锐智版",
                "锐智版独立交易",
                "国泰海通富易",
                "富易交易",
                "国泰海通股票期权（vip版）",
                "国泰海通证券股票期权专业交易系统",
                "国泰海通证券-期权投资交易系统",
                "华泰网上交易(高级版)",
                "华泰证券网上交易委托系统",
                "委托交易",
                "徽商期货无限易x64",
                "徽商期货无限易(股票期权)",
                "徽商期货-博易大师7",
                "徽商期货-博易云交易版",
                "徽商期货",
            ],
        ),
        (
            CAT_QUANT,
            &[
                "quantlab",
                "quantflow",
                "daily stock analysis",
                "world monitor",
                "tideview 观潮",
                "通达信金融终端64",
                "通达信金融终端",
                "通达信专业研究版",
                "通达信金融终端(量化模拟)",
                "通达信金融终端(测试)",
                "同花顺",
                "同花顺远航版",
                "东方财富",
                "东方财富通达信",
                "新浪财经app",
                "moomoo",
                "富途牛牛",
                "binance",
                "绕云k练宝",
                "爆竹k线训练助手",
                "金k训练营",
                "tradingview",
            ],
        ),
        (
            CAT_GAME_HUB,
            &[
                "steam",
                "epic games launcher",
                "暴雪战网",
                "xbox",
                "wegame",
                "dmm player v2",
                "google play 游戏 beta 版",
                "uu加速器",
                "雷神加速器",
                "乔尔加速器.exe - 快捷方式",
                "openspeedy",
                "mumu模拟器",
                "bluestacks 5",
                "bluestacks multi-instance manager",
                "多多云手机",
                "多多云手机(ios版)",
            ],
        ),
        (
            CAT_GAMES,
            &[
                "frostpunk2",
                "hollow knight silksong.exe - 快捷方式",
                "wolong.exe - 快捷方式",
                "heroesoldenera.exe - 快捷方式",
                "taiko5dx",
                "san8r",
                "jh.exe - 快捷方式",
                "warriorsabyss.exe - 快捷方式",
                "bawang hd-2d.exe - 快捷方式",
                "easternera.exe - 快捷方式",
                "hslr.exe - 快捷方式",
                "sdlpal mod x64.exe - 快捷方式",
                "survivallog.exe - 快捷方式",
                "threekingdom.exe - 快捷方式 (2)",
                "default.exe - 快捷方式",
                "百花杀尽.exe - 快捷方式",
                "群侠集结52.exe - 快捷方式",
                "群雄战歌：妖火纪元.exe - 快捷方式",
            ],
        ),
        (
            CAT_SYSTEM,
            &[
                "图吧工具箱2024",
                "cpuz",
                "cpu-z",
                "gpu-z",
                "furmark",
                "hwinfo64",
                "vgn vhub",
                "v hub",
                "灵犀汇金键盘驱动",
                "winrar",
                "7-zip",
                "bandizip",
                "everything",
                "geek uninstaller",
                "winscript",
                "customize fences",
                "prismfence",
                "tsp",
            ],
        ),
        (
            CAT_DESIGN,
            &[
                "word",
                "excel",
                "powerpoint",
                "onenote",
                "access",
                "publisher",
                "wps office",
                "autocad 2026 - 简体中文 (simplified chinese)",
                "coreldraw 2025",
                "corel photo-paint 2025",
                "corel font manager 2025",
                "corel capture",
                "corel photo-paint 2020 (64-bit)",
                "corel font manager 2020 (64-bit)",
                "corel capture 2020 (64-bit)",
                "adobe photoshop",
                "figma",
                "blender",
                "dicom viewer",
                "dicom to video",
            ],
        ),
        (
            CAT_MEDIA,
            &[
                "potplayer 64 bit",
                "potplayer",
                "vlc media player",
                "obs studio",
                "剪映专业版",
                "davinci resolve",
                "topaz gigapixel ai",
                "whisperjav v1.8.14",
                "whisperjav-1.8.14-windows-x86_64.exe - 快捷方式",
                "qq音乐",
                "网易云音乐",
                "汽水音乐",
                "spotify",
                "抖音",
                "bilibili",
            ],
        ),
    ];

    for (cat, names) in exact_dict {
        for (idx, exact) in names.iter().enumerate() {
            if n == *exact {
                let base = if *cat == CAT_SYSTEM { 20 } else { 1 };
                return (*cat, base + idx);
            }
        }
    }

    if contains_any(
        &n,
        &[
            "codex", "claude", "gemini", "gpt", "deepseek", "llm", "ai", "copilot", "ollama",
        ],
    ) || contains_any(&t, &["program_ai", "aistudio", "comfyui", "pinokio"])
    {
        return (CAT_AI, 400);
    }
    if contains_any(
        &n,
        &[
            "studio", "code", "git", "debug", "ida", "wireshark", "navicat", "dbeaver", "sdk",
            "python", "rust", "terminal",
        ],
    ) || contains_any(&t, &["microsoft vs code", "jetbrains", "git\\"])
    {
        return (CAT_DEV, 400);
    }
    if contains_any(
        &n,
        &["笔记", "思维导图", "词典", "翻译", "阅读", "reader", "note", "obsidian", "notion"],
    ) {
        return (CAT_NOTE, 400);
    }
    if contains_any(
        &n,
        &["chrome", "edge", "browser", "浏览器", "微信", "聊天", "telegram", "discord"],
    ) {
        return (CAT_COMM, 400);
    }
    if contains_any(
        &n,
        &["网盘", "云盘", "远程", "clash", "vpn", "proxy", "download", "todesk", "同步"],
    ) {
        return (CAT_CLOUD, 400);
    }
    if contains_any(&n, &["证券", "期货", "期权", "委托", "实盘", "金太阳", "富易", "无限易"])
        || contains_any(&t, &["xiadan", "hdcx.exe"])
    {
        return (CAT_TRADE, 400);
    }
    if contains_any(
        &n,
        &["通达信", "同花顺", "东方财富", "财经", "行情", "stock", "quant", "k线", "复盘"],
    ) || contains_any(&t, &["tdxw.exe", "hexin.exe"])
    {
        return (CAT_QUANT, 400);
    }
    if contains_any(&n, &["模拟器", "加速器", "steam", "战网", "云手机", "bluestacks", "mumu"])
        || contains_any(&t, &["steam.exe", "battle.net"])
    {
        return (CAT_GAME_HUB, 400);
    }
    if t.contains("\\game") || t.contains("\\steamapps\\") || n.contains(".exe - 快捷方式") {
        return (CAT_GAMES, 450);
    }
    if contains_any(
        &n,
        &["corel", "autocad", "adobe", "photoshop", "word", "excel", "powerpoint", "wps", "cad"],
    ) || t.contains("office16")
    {
        return (CAT_DESIGN, 400);
    }
    if contains_any(&n, &["音乐", "视频", "影音", "播放器", "player", "video", "music", "obs"]) {
        return (CAT_MEDIA, 400);
    }

    (CAT_SYSTEM, 800)
}

fn contains_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|k| hay.contains(k))
}

pub fn build_auto_layout_fences(
    monitors: &[MonitorInfo],
    entries: &[DesktopEntry],
    preserve_portals: &[FenceGroup],
) -> Vec<FenceGroup> {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for e in entries {
        *counts.entry(e.default_cat_id).or_insert(0) += 1;
    }

    let mut active_metas: Vec<CategoryMeta> = CATEGORY_METAS
        .iter()
        .copied()
        .filter(|m| counts.get(&m.id).copied().unwrap_or(0) > 0)
        .collect();
    if active_metas.is_empty() {
        active_metas.push(CATEGORY_METAS[0]);
        active_metas.push(CATEGORY_METAS[9]);
        active_metas.push(CATEGORY_METAS[12]);
    }

    let mut groups = Vec::new();

    if monitors.len() >= 3 {
        let primary = &monitors[0];
        let mut rest: Vec<&MonitorInfo> = monitors.iter().skip(1).collect();
        rest.sort_by_key(|m| -((m.x - primary.x) - (m.y - primary.y)));
        let mon_slot1 = rest[0];
        let mon_slot2 = rest[1];

        let slot0: Vec<CategoryMeta> = active_metas
            .iter()
            .copied()
            .filter(|m| m.screen_slot == 0)
            .collect();
        let slot1: Vec<CategoryMeta> = active_metas
            .iter()
            .copied()
            .filter(|m| m.screen_slot == 1)
            .collect();
        let slot2: Vec<CategoryMeta> = active_metas
            .iter()
            .copied()
            .filter(|m| m.screen_slot == 2)
            .collect();

        place_cards_on_monitor(primary, &slot0, &counts, true, &mut groups);
        place_cards_on_monitor(mon_slot1, &slot1, &counts, false, &mut groups);
        place_cards_on_monitor(mon_slot2, &slot2, &counts, false, &mut groups);
    } else if monitors.len() == 2 {
        let primary = &monitors[0];
        let secondary = &monitors[1];
        let slot_main: Vec<CategoryMeta> = active_metas
            .iter()
            .copied()
            .filter(|m| m.screen_slot == 0)
            .collect();
        let slot_sub: Vec<CategoryMeta> = active_metas
            .iter()
            .copied()
            .filter(|m| m.screen_slot != 0)
            .collect();
        place_cards_on_monitor(primary, &slot_main, &counts, true, &mut groups);
        place_cards_on_monitor(secondary, &slot_sub, &counts, false, &mut groups);
    } else {
        place_cards_on_monitor(&monitors[0], &active_metas, &counts, true, &mut groups);
    }

    // 附加保留的文件夹门户，并确保 ID >= USER_FENCE_ID_START 绝不与预设分类冲突
    let mut used_ids: HashSet<u32> = groups.iter().map(|g| g.id).collect();
    let mut next_portal_id = USER_FENCE_ID_START;
    for p in preserve_portals {
        if p.kind.is_portal() {
            let mut cloned = p.clone();
            if cloned.id < USER_FENCE_ID_START || used_ids.contains(&cloned.id) {
                while used_ids.contains(&next_portal_id) {
                    next_portal_id += 1;
                }
                cloned.id = next_portal_id;
            }
            used_ids.insert(cloned.id);
            clamp_fence_to_monitors(&mut cloned, monitors);
            groups.push(cloned);
        }
    }

    groups
}

/// 严格按真实可用高度比例切分工作区，杜绝 clamp 逆序 panic 与纵向越界
fn place_cards_on_monitor(
    mon: &MonitorInfo,
    metas: &[CategoryMeta],
    counts: &HashMap<u32, usize>,
    keep_left_wallpaper_breathing: bool,
    out: &mut Vec<FenceGroup>,
) {
    if metas.is_empty() {
        return;
    }
    let s = mon.scale();
    let pad_x = ((24.0 * s).round() as i32).min((mon.work_w / 16).max(8));
    let pad_top = ((30.0 * s).round() as i32).min((mon.work_h / 16).max(8));
    let pad_bot = ((24.0 * s).round() as i32).min((mon.work_h / 18).max(8));
    let gap = ((16.0 * s).round() as i32).min(24);

    let mon_right = mon.work_x + mon.work_w;
    let mon_bot = mon.work_y + mon.work_h;
    let work_left = mon.work_x + pad_x;
    let work_top = mon.work_y + pad_top;
    let work_right = (mon_right - pad_x).max(work_left + 200).min(mon_right - 8);
    let work_bot = (mon_bot - pad_bot).max(work_top + 130).min(mon_bot - 8);
    let total_w = (work_right - work_left).max(200);
    let total_h = (work_bot - work_top).max(130);

    let (canvas_left, cols) = if keep_left_wallpaper_breathing
        && metas.len() <= 6
        && total_w >= (1100.0 * s) as i32
    {
        let used_w = ((total_w as f32) * 0.66).round() as i32;
        (work_right - used_w, 2usize)
    } else if metas.len() >= 9 && (total_w >= (1500.0 * s) as i32 || total_w >= 920) {
        let max_c = ((total_w + gap) / (200 + gap)).clamp(1, 4) as usize;
        (work_left, max_c)
    } else if metas.len() >= 5 && (total_w >= (1150.0 * s) as i32 || total_w >= 680) {
        let max_c = ((total_w + gap) / (200 + gap)).clamp(1, 3) as usize;
        (work_left, max_c)
    } else if metas.len() >= 2 && total_w >= 430 {
        (work_left, 2usize)
    } else {
        (work_left, 1usize)
    };

    let avail_w = (work_right - canvas_left).max(200);
    let eff_col_gap = if avail_w - gap * ((cols as i32) - 1) >= (cols as i32) * 200 {
        gap
    } else {
        ((avail_w - (cols as i32) * 200) / ((cols as i32) - 1).max(1)).max(4)
    };
    let card_w = ((avail_w - eff_col_gap * ((cols as i32) - 1)) / (cols as i32))
        .clamp(200.min(avail_w), avail_w);

    let mut col_buckets: Vec<Vec<CategoryMeta>> = vec![Vec::new(); cols];
    let mut col_weights: Vec<f32> = vec![0.0; cols];

    for meta in metas {
        let cnt = counts.get(&meta.id).copied().unwrap_or(1) as f32;
        let weight = (1.2 + (cnt / 6.0).ceil() * 0.85).clamp(1.5, 5.5);
        let target_col = col_weights
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        col_buckets[target_col].push(*meta);
        col_weights[target_col] += weight;
    }

    for (col_idx, bucket) in col_buckets.iter().enumerate() {
        if bucket.is_empty() {
            continue;
        }
        let x = (canvas_left + (col_idx as i32) * (card_w + eff_col_gap))
            .clamp(mon.work_x + 8, (mon_right - card_w - 8).max(mon.work_x + 8));
        let n = bucket.len() as i32;
        let rolled_vis_h = (54.0 * s).round() as i32;
        let min_exp_h = 130.min(total_h);

        // 严格以真实工作区高度 total_h 为上限：若纵向空间充足则全部正常展开；若极端小屏塞入过多分类则自适应紧缩间距/卷起溢出项并层叠夹紧在工作区内
        let eff_row_gap = if n <= 1 {
            0
        } else {
            ((total_h - n * min_exp_h) / (n - 1)).clamp(4, gap)
        };
        let total_gaps = eff_row_gap * (n - 1);
        let can_fit_all_expanded = n * min_exp_h + total_gaps <= total_h;
        let usable_h = (total_h - total_gaps).max(min_exp_h);

        let weights: Vec<f32> = bucket
            .iter()
            .map(|m| {
                let cnt = counts.get(&m.id).copied().unwrap_or(1) as f32;
                (1.2 + (cnt / 5.0).ceil() * 0.9).clamp(1.5, 5.5)
            })
            .collect();
        let sum_w: f32 = weights.iter().sum::<f32>().max(1.0);

        let ideal_min = ((150.0 * s).round() as i32)
            .min((usable_h / n).max(min_exp_h))
            .min(total_h);
        let ideal_max = ((920.0 * s).round() as i32).max(ideal_min).min(total_h);

        let mut cur_y = work_top;
        for (i, meta) in bucket.iter().enumerate() {
            let rem_cards = (n - (i as i32) - 1).max(0);
            let (y_pos, h, rolled_up) = if can_fit_all_expanded {
                let max_allow_here =
                    (work_bot - cur_y - rem_cards * (ideal_min + eff_row_gap)).max(ideal_min);
                let raw_h = if rem_cards == 0 {
                    (work_bot - cur_y).min(ideal_max)
                } else {
                    ((usable_h as f32) * (weights[i] / sum_w)).round() as i32
                };
                let upper = ideal_max.min(max_allow_here).max(ideal_min);
                let ch = raw_h.clamp(ideal_min, upper);
                let cy = cur_y.clamp(mon.work_y + 8, (mon_bot - ch - 8).max(mon.work_y + 8));
                cur_y = cy + ch + eff_row_gap;
                (cy, ch, false)
            } else {
                // 小屏高密度自适应：首张展开，其余卷起为标题胶囊并在工作区高度内均匀步进排布，绝不越出 work_bot
                let is_rolled = i > 0 && (cur_y + min_exp_h > work_bot);
                let ch = ((180.0 * s).round() as i32).clamp(min_exp_h, total_h);
                let vis_h = if is_rolled {
                    rolled_vis_h.min(total_h)
                } else {
                    ch
                };
                let avail_span = (work_bot - work_top - vis_h).max(0);
                let step_y = if n > 1 {
                    (avail_span / (n - 1)).min(vis_h + eff_row_gap)
                } else {
                    0
                };
                let cy = if i == 0 {
                    work_top
                } else {
                    (work_top + (i as i32) * step_y)
                        .clamp(mon.work_y + 8, (mon_bot - vis_h - 8).max(mon.work_y + 8))
                };
                cur_y = cy + vis_h + eff_row_gap;
                (cy, ch, is_rolled)
            };

            let mut fg = FenceGroup {
                id: meta.id,
                title: meta.title.to_string(),
                kind: FenceKind::Normal {
                    category_id: meta.id,
                },
                accent_rgb: meta.accent_rgb,
                x,
                y: y_pos,
                w: card_w,
                h,
                monitor_device: mon.device.clone(),
                rolled_up,
                locked: false,
                sort_mode: SortMode::SmartPriority,
                custom_order: Vec::new(),
                system_icons: Vec::new(),
            };
            clamp_fence_to_monitors(&mut fg, std::slice::from_ref(mon));
            out.push(fg);
        }
    }
}

pub const LEGACY_UNMAPPED_PROFILE_KEY: &str = "__legacy_unmapped__";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopologySwitchKind {
    /// 老版本配置首次接入当前拓扑（全部栅栏原本即在当前屏幕内，已直接保存为基准档案）
    InitializedFromExisting(String),
    /// 精确命中已保存的显示器拓扑档案并完整复位（如接回副屏、切回原主屏）
    RestoredExactProfile(String),
    /// 通过几何拓扑指纹兜底命中并恢复（如更换显卡接口重新接入同一套屏幕）
    RestoredGeometryProfile(String),
    /// 仅切换主屏或调整屏序（物理屏均在线），按每块物理屏的相对坐标无损跟随，不挤回主屏
    PreservedPerPhysicalMonitor(String),
    /// 首次进入少屏/新屏组合（如拔掉副屏），已重新设计并自动对齐全屏/剩余多屏布局
    AutoAlignedNewTopology(String),
    /// 当前显示器拓扑未变化，仅维持工作区安全边界
    AlreadyActive,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn rect_overlap_area(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> i64 {
    let ax1 = a.0 as i64;
    let ay1 = a.1 as i64;
    let ax2 = ax1 + (a.2.max(0) as i64);
    let ay2 = ay1 + (a.3.max(0) as i64);
    let bx1 = b.0 as i64;
    let by1 = b.1 as i64;
    let bx2 = bx1 + (b.2.max(0) as i64);
    let by2 = by1 + (b.3.max(0) as i64);
    let x1 = ax1.max(bx1);
    let y1 = ay1.max(by1);
    let x2 = ax2.min(bx2);
    let y2 = ay2.min(by2);
    if x2 > x1 && y2 > y1 {
        (x2 - x1).saturating_mul(y2 - y1)
    } else {
        0
    }
}

fn estimated_fence_vis_h(fence: &FenceGroup, mon_scale: f32) -> i32 {
    if fence.rolled_up {
        (54.0 * mon_scale.max(1.0)).round() as i32
    } else {
        fence.h.max(1)
    }
}

fn fence_center_i64(fence: &FenceGroup, mon_scale: f32) -> (i64, i64) {
    let vis_h = estimated_fence_vis_h(fence, mon_scale) as i64;
    let cx = (fence.x as i64) + (fence.w.max(0) as i64) / 2;
    let cy = (fence.y as i64) + vis_h / 2;
    (cx, cy)
}

fn i64_point_in_rect(px: i64, py: i64, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    let x0 = rx as i64;
    let y0 = ry as i64;
    px >= x0 && px < x0 + (rw.max(0) as i64) && py >= y0 && py < y0 + (rh.max(0) as i64)
}

/// 空切片安全版本：按中心点、最大交集面积与设备名解析栅栏当前归属的显示器
pub fn try_find_monitor_for_fence<'a>(
    fence: &FenceGroup,
    monitors: &'a [MonitorInfo],
) -> Option<&'a MonitorInfo> {
    if monitors.is_empty() {
        return None;
    }
    if let Some(m) = monitors.iter().find(|m| {
        let (cx, cy) = fence_center_i64(fence, m.scale());
        i64_point_in_rect(cx, cy, m.work_x, m.work_y, m.work_w, m.work_h)
    }) {
        return Some(m);
    }
    if let Some(m) = monitors.iter().find(|m| {
        let (cx, cy) = fence_center_i64(fence, m.scale());
        i64_point_in_rect(cx, cy, m.x, m.y, m.w, m.h)
    }) {
        return Some(m);
    }

    let mut best_overlap: Option<(i64, &'a MonitorInfo)> = None;
    for m in monitors {
        let vis_h = estimated_fence_vis_h(fence, m.scale());
        let ov = rect_overlap_area((fence.x, fence.y, fence.w, vis_h), (m.x, m.y, m.w, m.h));
        if ov > 0 && best_overlap.map(|(a, _)| ov > a).unwrap_or(true) {
            best_overlap = Some((ov, m));
        }
    }
    if let Some((_, m)) = best_overlap {
        return Some(m);
    }

    if let Some(m) = monitors
        .iter()
        .find(|m| m.device == fence.monitor_device || m.stable_key() == fence.monitor_device)
    {
        return Some(m);
    }
    monitors.first()
}

/// 按中心点、最大交集面积与设备名解析栅栏当前归属的显示器（要求 `monitors` 非空）
pub fn find_monitor_for_fence<'a>(fence: &FenceGroup, monitors: &'a [MonitorInfo]) -> &'a MonitorInfo {
    try_find_monitor_for_fence(fence, monitors).expect("monitors must be non-empty")
}

fn fence_center_on_any_monitor(fence: &FenceGroup, monitors: &[MonitorInfo]) -> bool {
    monitors.iter().any(|m| {
        let (cx, cy) = fence_center_i64(fence, m.scale());
        i64_point_in_rect(cx, cy, m.x, m.y, m.w, m.h)
    })
}

fn clamp_fence_to_single_monitor(fence: &mut FenceGroup, best: &MonitorInfo) {
    fence.monitor_device = best.device.clone();
    let work_w = best.work_w.max(64) as i64;
    let work_h = best.work_h.max(48) as i64;
    let pad_x = if work_w >= 232 { 8i64 } else { 0i64 };
    let pad_y = if work_h >= 162 { 8i64 } else { 0i64 };

    let max_w = (work_w - pad_x * 2).max(64);
    let min_w = 200i64.min(max_w);
    let max_h = (work_h - pad_y * 2).max(48);
    let min_h = 130i64.min(max_h);

    let fw = (fence.w as i64).clamp(min_w, max_w);
    let fh = (fence.h as i64).clamp(min_h, max_h);
    fence.w = fw as i32;
    fence.h = fh as i32;

    let min_x = (best.work_x as i64) + pad_x;
    let max_x = ((best.work_x as i64) + work_w - fw - pad_x).max(min_x);
    fence.x = (fence.x as i64).clamp(min_x, max_x) as i32;

    let eff_h = if fence.rolled_up {
        ((54.0 * best.scale()).round() as i64).min(max_h)
    } else {
        fh
    };
    let min_y = (best.work_y as i64) + pad_y;
    let max_y = ((best.work_y as i64) + work_h - eff_h - pad_y).max(min_y);
    fence.y = (fence.y as i64).clamp(min_y, max_y) as i32;
}

pub fn clamp_fence_to_monitors(fence: &mut FenceGroup, monitors: &[MonitorInfo]) {
    let Some(best) = try_find_monitor_for_fence(fence, monitors) else {
        return;
    };
    clamp_fence_to_single_monitor(fence, best);
}

fn fence_visual_weight(fence: &FenceGroup, item_counts: &HashMap<u32, usize>) -> f32 {
    let cnt = item_counts
        .get(&fence.id)
        .copied()
        .unwrap_or_else(|| {
            fence
                .custom_order
                .len()
                .max(fence.system_icons.len())
                .max(3)
        });
    (1.35 + ((cnt.max(1) as f32) / 5.0).ceil() * 0.72).clamp(1.6, 5.2)
}

/// 将指定的一组栅栏在单块目标显示器工作区内严丝合缝整齐对齐排布：
/// - 全部落在工作区内；正常屏幕 0 重叠；
/// - 列宽像素级对齐（左齐 `canvas_left`，右齐 `canvas_right`，等列间距）；
/// - 列高按内容权重均衡分配且顶边齐 `canvas_top`、底边齐 `canvas_bot`（0 像素偏差）。
pub fn layout_fences_on_single_monitor(
    mon: &MonitorInfo,
    indices: &[usize],
    fences: &mut [FenceGroup],
    item_counts: &HashMap<u32, usize>,
    allow_left_breathing: bool,
) {
    if indices.is_empty() {
        return;
    }
    let s = mon.scale();
    let pad_x = ((20.0 * s).round() as i32).clamp(10, (mon.work_w / 18).max(10));
    let pad_top = ((22.0 * s).round() as i32).clamp(10, (mon.work_h / 18).max(10));
    let pad_bot = ((20.0 * s).round() as i32).clamp(10, (mon.work_h / 18).max(10));
    let gap = ((14.0 * s).round() as i32).clamp(8, 28);

    let mon_right = mon.work_x + mon.work_w;
    let mon_bot = mon.work_y + mon.work_h;
    let work_left = mon.work_x + pad_x;
    let work_top = mon.work_y + pad_top;
    let work_right = (mon_right - pad_x).max(work_left + 200).min(mon_right - 8);
    let work_bot = (mon_bot - pad_bot).max(work_top + 130).min(mon_bot - 8);
    let total_w = (work_right - work_left).max(200);
    let total_h = (work_bot - work_top).max(130);
    let logical_w = (total_w as f32) / s;

    let n_total = indices.len();
    let use_breathing = allow_left_breathing && n_total <= 5 && logical_w >= 1300.0;
    let canvas_left = if use_breathing {
        let used_w = ((total_w as f32) * 0.66).round() as i32;
        (work_right - used_w).max(work_left)
    } else {
        work_left
    };
    let canvas_w = (work_right - canvas_left).max(200);
    let canvas_logical_w = (canvas_w as f32) / s;
    let gap_dp = (gap as f32) / s;

    let min_col_dp = if n_total >= 10 {
        310.0
    } else if n_total >= 6 {
        340.0
    } else {
        360.0
    };
    let max_fit_cols =
        (((canvas_logical_w + gap_dp) / (min_col_dp + gap_dp)).floor() as usize).clamp(1, 5);
    let max_phys_cols = ((canvas_w + 4) / 204).max(1) as usize;

    let ideal_cols = if use_breathing {
        if n_total >= 2 { 2 } else { 1 }
    } else if n_total <= 2 {
        n_total
    } else if n_total <= 5 {
        2
    } else if n_total == 6 {
        if canvas_logical_w >= 1320.0 { 3 } else { 2 }
    } else if n_total == 8 {
        if canvas_logical_w >= 1440.0 { 4 } else { 3 }
    } else if n_total <= 9 {
        3
    } else if n_total <= 16 {
        4
    } else {
        5
    };
    let cols = ideal_cols
        .min(max_fit_cols)
        .min(max_phys_cols)
        .min(n_total)
        .max(1);

    // 精确切分每列左坐标与宽度，确保最后一列右边缘严格等于 work_right（0 像素偏差）
    let eff_col_gap = if cols <= 1 {
        0
    } else if canvas_w - gap * ((cols as i32) - 1) >= (cols as i32) * 200 {
        gap
    } else {
        ((canvas_w - (cols as i32) * 200) / ((cols as i32) - 1)).max(4)
    };
    let net_w = (canvas_w - eff_col_gap * ((cols as i32) - 1)).max(cols as i32);
    let base_col_w = (net_w / (cols as i32)).max(200.min(canvas_w));
    let rem_col_w = (net_w - base_col_w * (cols as i32)).max(0);
    let mut col_geom: Vec<(i32, i32)> = Vec::with_capacity(cols);
    let mut cur_x = canvas_left;
    for c in 0..cols {
        let extra = if (c as i32) < rem_col_w { 1 } else { 0 };
        let cw = if c + 1 == cols {
            (work_right - cur_x).max(200.min(canvas_w))
        } else {
            base_col_w + extra
        };
        col_geom.push((cur_x, cw));
        cur_x += cw + eff_col_gap;
    }

    // 限制每列最大卡片数（最多相差 1 张），再按内容权重降序均衡分配，使大栏居少卡列、列高均匀
    let base_per_col = n_total / cols;
    let extra_cols = n_total % cols;
    let col_caps: Vec<usize> = (0..cols)
        .map(|c| {
            // 将多出 1 张的列靠右或靠前均可，这里放右侧使左侧大栏更舒展
            if c >= cols - extra_cols {
                base_per_col + 1
            } else {
                base_per_col
            }
        })
        .collect();

    // 记录原始顺序序号，分配完每列后再按原序稳定排序便于用户查找
    let mut weighted: Vec<(usize, usize, f32)> = indices
        .iter()
        .enumerate()
        .map(|(ord, &idx)| (ord, idx, fence_visual_weight(&fences[idx], item_counts)))
        .collect();
    weighted.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut buckets: Vec<Vec<(usize, usize, f32)>> = vec![Vec::new(); cols];
    let mut col_weights: Vec<f32> = vec![0.0; cols];
    for item in weighted {
        let target_col = (0..cols)
            .filter(|&c| buckets[c].len() < col_caps[c])
            .min_by(|&a, &b| {
                // 优先选择卡片容量剩余更宽裕（大栏进少卡列）且当前权重最轻的列
                let score_a = col_weights[a] + (col_caps[a] as f32) * 0.35;
                let score_b = col_weights[b] + (col_caps[b] as f32) * 0.35;
                score_a
                    .partial_cmp(&score_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.cmp(&b))
            })
            .unwrap_or(0);
        col_weights[target_col] += item.2;
        buckets[target_col].push(item);
    }

    let rolled_vis_h = (54.0 * s).round() as i32;
    let min_exp_h = ((145.0 * s).round() as i32).clamp(130, total_h.max(130)).min(total_h);

    for (col_idx, bucket) in buckets.iter_mut().enumerate() {
        if bucket.is_empty() {
            continue;
        }
        // 列内按原视觉顺序稳定排列
        bucket.sort_by_key(|&(ord, _, _)| ord);

        let (col_x, col_w) = col_geom[col_idx];
        let n = bucket.len() as i32;
        let eff_row_gap = if n <= 1 {
            0
        } else {
            ((total_h - n * min_exp_h) / (n - 1)).clamp(4, gap)
        };
        let total_gaps = eff_row_gap * (n - 1);
        let can_fit_all_expanded = n * min_exp_h + total_gaps <= total_h;
        let usable_h = (total_h - total_gaps).max(min_exp_h);

        let sum_w: f32 = bucket.iter().map(|&(_, _, w)| w).sum::<f32>().max(1.0);
        let mut cur_y = work_top;

        if can_fit_all_expanded {
            for (i, &(_, fidx, weight)) in bucket.iter().enumerate() {
                let rem_cards = (n - (i as i32) - 1).max(0);
                let extra_pool = (usable_h - n * min_exp_h).max(0);
                let ch = if rem_cards == 0 {
                    // 尾张严格吃满到 work_bot，确保各列底边 0 像素齐平
                    (work_bot - cur_y).max(min_exp_h)
                } else {
                    let share = ((extra_pool as f32) * (weight / sum_w)).round() as i32;
                    let max_here = (work_bot - cur_y - rem_cards * (min_exp_h + eff_row_gap))
                        .max(min_exp_h);
                    (min_exp_h + share).clamp(min_exp_h, max_here)
                };
                let cy = cur_y;
                cur_y = cy + ch + eff_row_gap;

                let f = &mut fences[fidx];
                f.x = col_x;
                f.y = cy;
                f.w = col_w;
                f.h = ch;
                f.rolled_up = false;
                f.monitor_device = mon.device.clone();
                clamp_fence_to_single_monitor(f, mon);
            }
        } else {
            // 小屏高密度自适应：先计算卷起后整列无重叠能放下的最大展开张数，再严格按真实可见高度顺序累加 cur_y，杜绝重叠
            let r_vis = rolled_vis_h.min(total_h).max(24);
            let min_gap = 4.min(gap);
            let all_rolled_need = n * r_vis + (n - 1).max(0) * min_gap;
            if all_rolled_need <= total_h {
                // 在保证剩余卡片卷起零重叠前提下，贪心决定从前到后最多可展开几张
                let mut exp_count = 0i32;
                let mut row_gap_f = min_gap;
                for try_exp in (0..=n).rev() {
                    let need = try_exp * min_exp_h + (n - try_exp) * r_vis + (n - 1).max(0) * min_gap;
                    if need <= total_h {
                        exp_count = try_exp;
                        if n > 1 {
                            let slack = total_h - (try_exp * min_exp_h + (n - try_exp) * r_vis);
                            row_gap_f = (slack / (n - 1)).clamp(min_gap, gap);
                        }
                        break;
                    }
                }
                let exp_pool = (total_h - (n - exp_count) * r_vis - (n - 1).max(0) * row_gap_f).max(0);
                let per_exp_h = if exp_count > 0 {
                    (exp_pool / exp_count).clamp(min_exp_h, total_h)
                } else {
                    ((180.0 * s).round() as i32).clamp(min_exp_h, total_h)
                };
                for (i, &(_, fidx, _)) in bucket.iter().enumerate() {
                    let is_rolled = (i as i32) >= exp_count;
                    let ch = if is_rolled {
                        ((180.0 * s).round() as i32).clamp(min_exp_h, total_h)
                    } else if (i as i32) + 1 == exp_count {
                        let rem_rolled = (n - exp_count) * (r_vis + row_gap_f);
                        (work_bot - cur_y - rem_rolled).clamp(min_exp_h, total_h)
                    } else {
                        per_exp_h
                    };
                    let vis_h = if is_rolled { r_vis } else { ch };
                    let cy = cur_y;
                    cur_y = cy + vis_h + row_gap_f;

                    let f = &mut fences[fidx];
                    f.x = col_x;
                    f.y = cy;
                    f.w = col_w;
                    f.h = ch;
                    f.rolled_up = is_rolled;
                    f.monitor_device = mon.device.clone();
                    clamp_fence_to_single_monitor(f, mon);
                }
            } else {
                // 极端超小工作区（连全部卷起标题栏都超出高度）：全部卷起并在工作区内均匀步进兜底，绝不越界
                let avail_span = (work_bot - work_top - r_vis).max(0);
                let step_y = if n > 1 { avail_span / (n - 1) } else { 0 };
                let ch = ((180.0 * s).round() as i32).clamp(min_exp_h.min(total_h), total_h);
                for (i, &(_, fidx, _)) in bucket.iter().enumerate() {
                    let cy = (work_top + (i as i32) * step_y)
                        .clamp(mon.work_y, (mon_bot - r_vis).max(mon.work_y));
                    let f = &mut fences[fidx];
                    f.x = col_x;
                    f.y = cy;
                    f.w = col_w;
                    f.h = ch;
                    f.rolled_up = true;
                    f.monitor_device = mon.device.clone();
                    clamp_fence_to_single_monitor(f, mon);
                }
            }
        }
    }
}

fn sorted_monitor_ids(monitors: &[MonitorInfo]) -> Vec<String> {
    let mut ids: Vec<String> = monitors.iter().map(|m| m.stable_key().to_string()).collect();
    ids.sort();
    ids
}

/// 内部强制落档：仅在已完成拓扑对齐或初始化，确认 `cfg.fences` 属于当前 `monitors` 后写入档案
fn capture_layout_profile_force(
    cfg: &mut AppConfig,
    monitors: &[MonitorInfo],
    user_customized: bool,
) {
    if monitors.is_empty() || cfg.fences.is_empty() {
        return;
    }
    let (exact_key, geom_key, label) = compute_display_topology_keys(monitors);
    let mut map = HashMap::with_capacity(cfg.fences.len());
    for f in &mut cfg.fences {
        let mon = find_monitor_for_fence(f, monitors);
        f.monitor_device = mon.device.clone();
        map.insert(
            f.id,
            FenceGeometrySnapshot {
                x: f.x,
                y: f.y,
                w: f.w,
                h: f.h,
                rolled_up: f.rolled_up,
                monitor_id: mon.stable_key().to_string(),
                rel_x: ((f.x as i64) - (mon.work_x as i64)).clamp(-65536, 65536) as i32,
                rel_y: ((f.y as i64) - (mon.work_y as i64)).clamp(-65536, 65536) as i32,
            },
        );
    }
    let keep_custom = cfg
        .layout_profiles
        .get(&exact_key)
        .map(|p| p.user_customized)
        .unwrap_or(false);
    cfg.layout_profiles.insert(
        exact_key.clone(),
        DisplayLayoutProfile {
            geometry_key: geom_key,
            label,
            monitor_ids: sorted_monitor_ids(monitors),
            user_customized: user_customized || keep_custom,
            layout_algo_ver: CURRENT_LAYOUT_ALGO_VER,
            last_used_secs: now_epoch_secs(),
            fences: map,
        },
    );
    cfg.active_layout_key = exact_key.clone();
    cfg.prune_layout_profiles(&exact_key, 24);
}

/// 仅当当前枚举到的显示器拓扑与 `cfg.active_layout_key` 一致（或尚无活动键）时才捕获更新档案；
/// 若正处于拔插屏 350ms 防抖窗口内（拓扑已变但尚未切换完成），严禁用旧拓扑坐标覆盖目标拓扑档案！
/// 仅把单属性变动（如折叠态 `rolled_up`）安全回写到原活动档案，返回是否成功写入当前拓扑。
pub fn capture_current_layout_profile(
    cfg: &mut AppConfig,
    monitors: &[MonitorInfo],
    user_customized: bool,
) -> bool {
    if monitors.is_empty() || cfg.fences.is_empty() {
        return false;
    }
    let (exact_key, _, _) = compute_display_topology_keys(monitors);
    if !cfg.active_layout_key.is_empty() && cfg.active_layout_key != exact_key {
        // 防抖窗口保护：不同步旧坐标去覆盖新拓扑，仅同步折叠态到旧拓扑档案避免丢失本次切换动作
        if let Some(old_prof) = cfg.layout_profiles.get_mut(&cfg.active_layout_key) {
            for f in &cfg.fences {
                if let Some(snap) = old_prof.fences.get_mut(&f.id) {
                    snap.rolled_up = f.rolled_up;
                }
            }
            if user_customized {
                old_prof.user_customized = true;
            }
        }
        return false;
    }
    capture_layout_profile_force(cfg, monitors, user_customized);
    true
}

/// 当从已保存拓扑恢复时，为离开期间新创建的栅栏寻找一个尽量不遮挡已复位栅栏的安全位置
fn place_new_fence_without_overlap(
    fence: &mut FenceGroup,
    placed_rects: &[(i32, i32, i32, i32)],
    monitors: &[MonitorInfo],
) {
    let Some(mon) = try_find_monitor_for_fence(fence, monitors) else {
        return;
    };
    clamp_fence_to_single_monitor(fence, mon);
    let vis_h = estimated_fence_vis_h(fence, mon.scale());
    let cur_overlap: i64 = placed_rects
        .iter()
        .map(|&r| rect_overlap_area((fence.x, fence.y, fence.w, vis_h), r))
        .sum();
    if cur_overlap == 0 {
        return;
    }

    let step = ((48.0 * mon.scale()).round() as i32).max(24);
    let mut best_cand: Option<(i32, i32, i32, i32, usize, i64)> = None;
    for (mi, m) in monitors.iter().enumerate() {
        let max_w = (m.work_w - 16).max(64);
        let max_h = (m.work_h - 16).max(48);
        let cand_w = fence.w.clamp(200.min(max_w), max_w);
        let cand_h = if fence.rolled_up {
            ((54.0 * m.scale()).round() as i32).min(max_h)
        } else {
            fence.h.clamp(130.min(max_h), max_h)
        };
        let min_x = m.work_x + 16;
        let max_x = (m.work_x + m.work_w - cand_w - 16).max(min_x);
        let min_y = m.work_y + 16;
        let max_y = (m.work_y + m.work_h - cand_h - 16).max(min_y);
        let mut y = min_y;
        while y <= max_y {
            let mut x = min_x;
            while x <= max_x {
                let ov: i64 = placed_rects
                    .iter()
                    .map(|&r| rect_overlap_area((x, y, cand_w, cand_h), r))
                    .sum();
                let is_better = best_cand
                    .map(|(_, _, _, _, _, best_ov)| ov < best_ov)
                    .unwrap_or(ov < cur_overlap);
                if is_better {
                    best_cand = Some((x, y, cand_w, cand_h, mi, ov));
                    if ov == 0 {
                        fence.x = x;
                        fence.y = y;
                        fence.w = cand_w;
                        if !fence.rolled_up {
                            fence.h = cand_h;
                        }
                        fence.monitor_device = m.device.clone();
                        clamp_fence_to_single_monitor(fence, m);
                        return;
                    }
                }
                if x == max_x {
                    break;
                }
                x = x.saturating_add(step).min(max_x);
            }
            if y == max_y {
                break;
            }
            y = y.saturating_add(step).min(max_y);
        }
    }

    if let Some((bx, by, bw, bh, bmi, _)) = best_cand {
        fence.x = bx;
        fence.y = by;
        fence.w = bw;
        if !fence.rolled_up {
            fence.h = bh;
        }
        clamp_fence_to_single_monitor(fence, &monitors[bmi]);
    }
}

/// 拔掉副屏或进入全新屏幕组合时，为所有现有栅栏在当前存活屏幕上重新设计一整版整齐对齐布局：
/// - 单屏：100% 铺满当前屏幕工作区，自动多列等宽、顶底齐平、互不重叠；
/// - 多屏且仅切主屏（所有原物理屏仍在线）：按物理屏相对坐标无损跟随，不把副屏图标砸进主屏；
/// - 多屏且有副屏被拔掉：优先将失去屏幕的栅栏均衡分派至其余存活副屏（保护主屏不被塞爆），
///   并对有迁入的屏幕整屏重新整齐网格对齐，无迁入的存活屏原样保真。
fn auto_align_fences_for_monitors(
    fences: &mut [FenceGroup],
    monitors: &[MonitorInfo],
    item_counts: &HashMap<u32, usize>,
    prev_profile: Option<&DisplayLayoutProfile>,
) -> bool {
    if monitors.is_empty() || fences.is_empty() {
        return false;
    }

    // 单屏模式：按原屏次序稳定排序后，整屏整齐网格对齐铺满
    if monitors.len() == 1 {
        let mut order: Vec<(i32, i32, usize)> = fences
            .iter()
            .enumerate()
            .map(|(idx, f)| {
                if let Some(snap) = prev_profile.and_then(|p| p.fences.get(&f.id)) {
                    (snap.x, snap.y, idx)
                } else {
                    (f.x, f.y, idx)
                }
            })
            .collect();
        order.sort_by_key(|&(x, y, idx)| (x / 400, y, idx));
        let all_indices: Vec<usize> = order.into_iter().map(|(_, _, idx)| idx).collect();
        layout_fences_on_single_monitor(&monitors[0], &all_indices, fences, item_counts, true);
        return false;
    }

    // 多屏模式：按稳定物理标识 `monitor_id` 识别哪些栅栏原屏仍在线、哪些栅栏原屏已被拔掉
    let mon_by_stable: HashMap<&str, usize> = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| (m.stable_key(), i))
        .collect();

    let mut assigned: Vec<Vec<usize>> = vec![Vec::new(); monitors.len()];
    let mut orphans: Vec<usize> = Vec::new();

    for (idx, f) in fences.iter().enumerate() {
        if let Some(snap) = prev_profile.and_then(|p| p.fences.get(&f.id)) {
            if let Some(&mi) = mon_by_stable.get(snap.monitor_id.as_str()) {
                assigned[mi].push(idx);
            } else {
                orphans.push(idx);
            }
        } else {
            // 无历史快照时检查当前坐标中心是否落入某块在线屏
            let vis_h = if f.rolled_up { 56 } else { f.h };
            let cx = f.x + f.w / 2;
            let cy = f.y + vis_h / 2;
            if let Some(mi) = monitors.iter().position(|m| m.contains_point(cx, cy)) {
                assigned[mi].push(idx);
            } else {
                orphans.push(idx);
            }
        }
    }

    // 情况 1：物理显示器集合完全未增减（纯切换主屏 / 调整显示器相对位置 / 同型号屏互换位置）
    let cur_mon_ids = sorted_monitor_ids(monitors);
    let same_physical_set = prev_profile
        .map(|p| {
            if !p.monitor_ids.is_empty() {
                let mut prev_ids = p.monitor_ids.clone();
                prev_ids.sort();
                prev_ids == cur_mon_ids
            } else {
                orphans.is_empty()
            }
        })
        .unwrap_or(false);

    if same_physical_set && orphans.is_empty() {
        if let Some(prev) = prev_profile {
            for (mi, idxs) in assigned.iter().enumerate() {
                let mon = &monitors[mi];
                for &idx in idxs {
                    let f = &mut fences[idx];
                    if let Some(snap) = prev.fences.get(&f.id) {
                        f.x = ((mon.work_x as i64) + (snap.rel_x as i64))
                            .clamp(i32::MIN as i64, i32::MAX as i64)
                            as i32;
                        f.y = ((mon.work_y as i64) + (snap.rel_y as i64))
                            .clamp(i32::MIN as i64, i32::MAX as i64)
                            as i32;
                        f.w = snap.w;
                        f.h = snap.h;
                        f.rolled_up = snap.rolled_up;
                    }
                    clamp_fence_to_single_monitor(f, mon);
                }
            }
            return true;
        }
    }

    // 情况 2：存在失去屏幕的迁移栅栏（拔掉/关闭了 1 块或多块副屏）：
    // 按各存活屏幕的真实逻辑有效面积均衡分配全部迁移栅栏，并对所有存活屏幕统一重新设计栅栏大小与整齐对齐网格，
    // 既避免主屏留大片空白不重排，也避免副屏被硬塞成窄条火柴盒。
    let logical_areas: Vec<f32> = monitors
        .iter()
        .map(|m| {
            let s = m.scale();
            ((m.work_w as f32 / s) * (m.work_h as f32 / s)).max(300_000.0)
        })
        .collect();
    let mut cur_weights: Vec<f32> = assigned
        .iter()
        .map(|idxs| {
            idxs.iter()
                .map(|&idx| fence_visual_weight(&fences[idx], item_counts))
                .sum()
        })
        .collect();

    // 迁移栅栏按重量从大到小依次落户到当前“单位逻辑面积负载最轻”的存活屏幕
    orphans.sort_by(|&a, &b| {
        let wa = fence_visual_weight(&fences[a], item_counts);
        let wb = fence_visual_weight(&fences[b], item_counts);
        wb.partial_cmp(&wa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| fences[a].id.cmp(&fences[b].id))
    });

    for oidx in orphans {
        let dst_mon_idx = (0..monitors.len())
            .min_by(|&a, &b| {
                let density_a = (cur_weights[a] + 1.0) / (logical_areas[a] / 1_000_000.0).max(0.35);
                let density_b = (cur_weights[b] + 1.0) / (logical_areas[b] / 1_000_000.0).max(0.35);
                density_a
                    .partial_cmp(&density_b)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| assigned[a].len().cmp(&assigned[b].len()))
                    .then_with(|| a.cmp(&b))
            })
            .unwrap_or(0);

        cur_weights[dst_mon_idx] += fence_visual_weight(&fences[oidx], item_counts);
        assigned[dst_mon_idx].push(oidx);
    }

    // 二次密度平衡：若某块存活屏原本空着或极轻而另一块过重（例如拔掉一块装了大量图标的屏幕后，
    // 剩余某屏原有 9 个、另一屏只有 2 个），在不超过单次迁移上限前提下做温和再均衡
    let total_area: f32 = logical_areas.iter().sum::<f32>().max(1.0);
    let total_weight: f32 = cur_weights.iter().sum::<f32>().max(1.0);
    for _ in 0..4 {
        let heaviest = (0..monitors.len())
            .filter(|&i| assigned[i].len() > 2)
            .max_by(|&a, &b| {
                let da = cur_weights[a] / logical_areas[a];
                let db = cur_weights[b] / logical_areas[b];
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });
        let lightest = (0..monitors.len()).min_by(|&a, &b| {
            let da = cur_weights[a] / logical_areas[a];
            let db = cur_weights[b] / logical_areas[b];
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
        let (Some(hi), Some(lo)) = (heaviest, lightest) else {
            break;
        };
        if hi == lo {
            break;
        }
        let target_hi = total_weight * (logical_areas[hi] / total_area);
        let target_lo = total_weight * (logical_areas[lo] / total_area);
        if cur_weights[hi] <= target_hi * 1.25 || cur_weights[lo] >= target_lo * 0.85 {
            break;
        }
        // 从最重屏迁出最轻的一张卡片给最轻屏，减小视觉跨度
        if let Some((pos, &fidx)) = assigned[hi].iter().enumerate().min_by(|&(_, &a), &(_, &b)| {
            fence_visual_weight(&fences[a], item_counts)
                .partial_cmp(&fence_visual_weight(&fences[b], item_counts))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            let w = fence_visual_weight(&fences[fidx], item_counts);
            assigned[hi].remove(pos);
            assigned[lo].push(fidx);
            cur_weights[hi] -= w;
            cur_weights[lo] += w;
        } else {
            break;
        }
    }

    // 对所有存活屏幕统一执行全屏整齐对齐重排（全部重新设计最佳宽高与行列，左右齐边、顶底齐平、零重叠）
    for (mi, idxs) in assigned.iter().enumerate() {
        if idxs.is_empty() {
            continue;
        }
        let mon = &monitors[mi];
        let mut sorted = idxs.clone();
        sorted.sort_by_key(|&idx| {
            let (rx, ry) = prev_profile
                .and_then(|p| p.fences.get(&fences[idx].id))
                .map(|s| (s.x, s.y))
                .unwrap_or((fences[idx].x, fences[idx].y));
            (rx / 400, ry, fences[idx].id)
        });
        layout_fences_on_single_monitor(mon, &sorted, fences, item_counts, false);
    }

    false
}

/// 一键对当前连接的全部屏幕重新整齐对齐排版（绝不改动图标归属、标题、排序与门户路径）
pub fn relayout_all_fences_aligned_for_current_monitors(
    cfg: &mut AppConfig,
    monitors: &[MonitorInfo],
    item_counts: &HashMap<u32, usize>,
) {
    if monitors.is_empty() || cfg.fences.is_empty() {
        return;
    }
    if monitors.len() == 1 {
        let mut order: Vec<usize> = (0..cfg.fences.len()).collect();
        order.sort_by_key(|&i| (cfg.fences[i].x / 400, cfg.fences[i].y, cfg.fences[i].id));
        layout_fences_on_single_monitor(&monitors[0], &order, &mut cfg.fences, item_counts, true);
    } else {
        // 先尽量尊重每个栅栏当前所在屏；若某些屏为空则按面积均衡分摊
        let mut per_mon: Vec<Vec<usize>> = vec![Vec::new(); monitors.len()];
        for (idx, f) in cfg.fences.iter().enumerate() {
            let best = find_monitor_for_fence(f, monitors);
            let mi = monitors
                .iter()
                .position(|m| m.stable_key() == best.stable_key() && m.x == best.x && m.y == best.y)
                .unwrap_or(0);
            per_mon[mi].push(idx);
        }
        for (mi, idxs) in per_mon.iter_mut().enumerate() {
            if idxs.is_empty() {
                continue;
            }
            idxs.sort_by_key(|&i| (cfg.fences[i].x / 400, cfg.fences[i].y, cfg.fences[i].id));
            layout_fences_on_single_monitor(
                &monitors[mi],
                idxs,
                &mut cfg.fences,
                item_counts,
                monitors[mi].is_primary,
            );
        }
    }
    capture_layout_profile_force(cfg, monitors, true);
}

/// 辅助：检查两套显示器是否具有完全相同的物理显示器稳定 ID 集合（仅换主屏或互换位置）
fn is_same_physical_monitor_set(
    prev_profile: Option<&DisplayLayoutProfile>,
    monitors: &[MonitorInfo],
    fences: &[FenceGroup],
) -> bool {
    let Some(prev) = prev_profile else {
        return false;
    };
    let cur_ids = sorted_monitor_ids(monitors);
    if !prev.monitor_ids.is_empty() {
        let mut prev_ids = prev.monitor_ids.clone();
        prev_ids.sort();
        if prev_ids != cur_ids {
            return false;
        }
        let mon_set: HashSet<&str> = monitors.iter().map(|m| m.stable_key()).collect();
        return fences.iter().all(|f| {
            prev.fences
                .get(&f.id)
                .map(|s| !s.monitor_id.is_empty() && mon_set.contains(s.monitor_id.as_str()))
                .unwrap_or(false)
        });
    }
    false
}

/// 多显示器拓扑切换状态机（启动与运行期 `WM_DISPLAYCHANGE` / `SPI_SETWORKAREA` 共用）：
/// - 接回副屏 / 切回曾用主屏组合：自动命中拓扑档案并精确复位（保留原档案权威期望几何，不被临时 `rcWork` 覆盖）；
/// - 仅切换主屏或同型号物理屏互换（物理屏集合未增减）：优先按稳定物理屏 ID + 相对坐标无损跟随；
/// - 拔掉副屏进入全新少屏组合：全新设计完全在存活屏幕内、左右齐边、顶底齐平、零重叠的整齐布局并存档。
pub fn apply_display_topology_transition(
    cfg: &mut AppConfig,
    monitors: &[MonitorInfo],
    item_counts: &HashMap<u32, usize>,
    is_startup: bool,
) -> TopologySwitchKind {
    if monitors.is_empty() || cfg.fences.is_empty() {
        return TopologySwitchKind::AlreadyActive;
    }

    let (exact_key, geom_key, label) = compute_display_topology_keys(monitors);

    // 情况 0：从老版本配置首次启动（尚未建立任何 active_layout_key）
    if cfg.active_layout_key.is_empty() {
        let all_on_current = cfg
            .fences
            .iter()
            .all(|f| fence_center_on_any_monitor(f, monitors));
        if all_on_current {
            for f in &mut cfg.fences {
                clamp_fence_to_monitors(f, monitors);
            }
            capture_layout_profile_force(cfg, monitors, true);
            return TopologySwitchKind::InitializedFromExisting(label);
        } else {
            // 老配置里存在明显超出当前屏幕的栅栏（例如拔掉副屏后才启动），先无损抢救原始坐标到兜底档案！
            let mut legacy_map = HashMap::with_capacity(cfg.fences.len());
            for f in &cfg.fences {
                legacy_map.insert(
                    f.id,
                    FenceGeometrySnapshot {
                        x: f.x,
                        y: f.y,
                        w: f.w,
                        h: f.h,
                        rolled_up: f.rolled_up,
                        monitor_id: f.monitor_device.clone(),
                        rel_x: 0,
                        rel_y: 0,
                    },
                );
            }
            cfg.layout_profiles.insert(
                LEGACY_UNMAPPED_PROFILE_KEY.to_string(),
                DisplayLayoutProfile {
                    geometry_key: String::new(),
                    label: "历史多屏原始布局".to_string(),
                    monitor_ids: Vec::new(),
                    user_customized: true,
                    layout_algo_ver: CURRENT_LAYOUT_ALGO_VER,
                    last_used_secs: now_epoch_secs(),
                    fences: legacy_map,
                },
            );
            let _ = auto_align_fences_for_monitors(&mut cfg.fences, monitors, item_counts, None);
            capture_layout_profile_force(cfg, monitors, false);
            return TopologySwitchKind::AutoAlignedNewTopology(label);
        }
    }

    let profile_usable = |p: &DisplayLayoutProfile| -> bool {
        p.user_customized || p.layout_algo_ver >= CURRENT_LAYOUT_ALGO_VER
    };

    // 情况 1：当前显示器拓扑未发生变化（如 900ms settle 复查或仅任务栏工作区微调）
    if cfg.active_layout_key == exact_key {
        if let Some(existing_prof) = cfg.layout_profiles.get(&exact_key).cloned() {
            if !profile_usable(&existing_prof) {
                // 同键下命中旧版非自定义自动档案：升级重排为最新算法版本
                let _ = auto_align_fences_for_monitors(
                    &mut cfg.fences,
                    monitors,
                    item_counts,
                    Some(&existing_prof),
                );
                capture_layout_profile_force(cfg, monitors, false);
                return TopologySwitchKind::AutoAlignedNewTopology(label);
            }
            // 从权威档案中的期望几何重新出发做边界裁剪：若首次防抖时 rcWork 临时偏小，settle 后可 100% 弹回原始完整尺寸！
            for f in &mut cfg.fences {
                if let Some(snap) = existing_prof.fences.get(&f.id) {
                    f.x = snap.x;
                    f.y = snap.y;
                    f.w = snap.w;
                    f.h = snap.h;
                    f.rolled_up = snap.rolled_up;
                    let target_mon = monitors
                        .iter()
                        .find(|m| !snap.monitor_id.is_empty() && m.stable_key() == snap.monitor_id)
                        .unwrap_or_else(|| find_monitor_for_fence(f, monitors));
                    clamp_fence_to_single_monitor(f, target_mon);
                } else {
                    clamp_fence_to_monitors(f, monitors);
                }
            }
            if let Some(prof_mut) = cfg.layout_profiles.get_mut(&exact_key) {
                prof_mut.last_used_secs = now_epoch_secs();
            }
        } else {
            for f in &mut cfg.fences {
                clamp_fence_to_monitors(f, monitors);
            }
            capture_layout_profile_force(cfg, monitors, is_startup);
        }
        return TopologySwitchKind::AlreadyActive;
    }

    // 情况 2：显示器拓扑发生了真实变化！
    // 优先级：1. 精确档案 exact_key -> 2. 同物理屏集合切主屏/互换位置 -> 3. 几何兜底档案 -> 4. 历史未映射档案认领 -> 5. 新拓扑全量重排
    enum MatchedSource {
        Exact(DisplayLayoutProfile),
        Geometry(DisplayLayoutProfile),
        LegacyClaim(DisplayLayoutProfile),
    }

    let prev_profile = cfg.layout_profiles.get(&cfg.active_layout_key).cloned();
    let exact_hit = cfg
        .layout_profiles
        .get(&exact_key)
        .filter(|p| profile_usable(p))
        .cloned();

    // 若未命中精确档案，且物理屏集合完全未变（纯切主屏或同型号双屏互换位置），优先物理屏相对跟随，避免被旧几何档案误劫持
    if exact_hit.is_none()
        && is_same_physical_monitor_set(prev_profile.as_ref(), monitors, &cfg.fences)
    {
        let _ = auto_align_fences_for_monitors(
            &mut cfg.fences,
            monitors,
            item_counts,
            prev_profile.as_ref(),
        );
        capture_layout_profile_force(cfg, monitors, false);
        return TopologySwitchKind::PreservedPerPhysicalMonitor(label);
    }

    let matched = if let Some(p) = exact_hit {
        Some(MatchedSource::Exact(p))
    } else if let Some(p) = cfg
        .layout_profiles
        .iter()
        .filter(|(k, p)| {
            k.as_str() != LEGACY_UNMAPPED_PROFILE_KEY
                && p.geometry_key == geom_key
                && profile_usable(p)
        })
        .max_by(|(ka, pa), (kb, pb)| {
            (pa.user_customized, pa.last_used_secs, ka.as_str())
                .cmp(&(pb.user_customized, pb.last_used_secs, kb.as_str()))
        })
        .map(|(_, p)| p.clone())
    {
        Some(MatchedSource::Geometry(p))
    } else if let Some(legacy) = cfg.layout_profiles.get(LEGACY_UNMAPPED_PROFILE_KEY) {
        let mut shared_count = 0usize;
        let all_legacy_covered = cfg.fences.iter().all(|f| {
            if let Some(s) = legacy.fences.get(&f.id) {
                shared_count += 1;
                monitors.iter().any(|m| {
                    let vis_h = if s.rolled_up {
                        (54.0 * m.scale()).round() as i64
                    } else {
                        s.h.max(1) as i64
                    };
                    let cx = (s.x as i64) + (s.w.max(0) as i64) / 2;
                    let cy = (s.y as i64) + vis_h / 2;
                    i64_point_in_rect(cx, cy, m.x, m.y, m.w, m.h)
                })
            } else {
                true
            }
        });
        if shared_count > 0 && all_legacy_covered {
            Some(MatchedSource::LegacyClaim(legacy.clone()))
        } else {
            None
        }
    } else {
        None
    };

    if let Some(src) = matched {
        let (prof, is_exact, is_geom, is_legacy) = match src {
            MatchedSource::Exact(p) => (p, true, false, false),
            MatchedSource::Geometry(p) => (p, false, true, false),
            MatchedSource::LegacyClaim(p) => (p, true, false, true),
        };

        let mut restored_rects: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(cfg.fences.len());
        let mut new_indices: Vec<usize> = Vec::new();
        let mut next_profile_map: HashMap<u32, FenceGeometrySnapshot> = HashMap::with_capacity(cfg.fences.len());

        for (idx, f) in cfg.fences.iter_mut().enumerate() {
            if let Some(snap) = prof.fences.get(&f.id) {
                f.x = snap.x;
                f.y = snap.y;
                f.w = snap.w;
                f.h = snap.h;
                f.rolled_up = snap.rolled_up;
                // 几何兜底明确按几何坐标槽位匹配屏幕，绝不混用旧 monitor_id 导致换口/换屏错位挤压
                let target_mon = if is_geom {
                    find_monitor_for_fence(f, monitors)
                } else {
                    monitors
                        .iter()
                        .find(|m| !snap.monitor_id.is_empty() && m.stable_key() == snap.monitor_id)
                        .unwrap_or_else(|| find_monitor_for_fence(f, monitors))
                };
                clamp_fence_to_single_monitor(f, target_mon);
                let vis_h = estimated_fence_vis_h(f, target_mon.scale());
                restored_rects.push((f.x, f.y, f.w, vis_h));
                // 保留历史档案中的原始期望几何，不被首次防抖时可能尚未稳定的临时 rcWork 永久篡改！
                next_profile_map.insert(
                    f.id,
                    FenceGeometrySnapshot {
                        x: snap.x,
                        y: snap.y,
                        w: snap.w,
                        h: snap.h,
                        rolled_up: snap.rolled_up,
                        monitor_id: target_mon.stable_key().to_string(),
                        rel_x: if is_geom || is_legacy {
                            ((snap.x as i64) - (target_mon.work_x as i64)).clamp(-65536, 65536) as i32
                        } else {
                            snap.rel_x
                        },
                        rel_y: if is_geom || is_legacy {
                            ((snap.y as i64) - (target_mon.work_y as i64)).clamp(-65536, 65536) as i32
                        } else {
                            snap.rel_y
                        },
                    },
                );
            } else {
                new_indices.push(idx);
            }
        }
        // 在其他拓扑期间新建的栅栏：在不遮挡已复位栅栏的空位安全安放
        for idx in new_indices {
            let f = &mut cfg.fences[idx];
            place_new_fence_without_overlap(f, &restored_rects, monitors);
            let mon = find_monitor_for_fence(f, monitors);
            let vis_h = estimated_fence_vis_h(f, mon.scale());
            restored_rects.push((f.x, f.y, f.w, vis_h));
            next_profile_map.insert(
                f.id,
                FenceGeometrySnapshot {
                    x: f.x,
                    y: f.y,
                    w: f.w,
                    h: f.h,
                    rolled_up: f.rolled_up,
                    monitor_id: mon.stable_key().to_string(),
                    rel_x: ((f.x as i64) - (mon.work_x as i64)).clamp(-65536, 65536) as i32,
                    rel_y: ((f.y as i64) - (mon.work_y as i64)).clamp(-65536, 65536) as i32,
                },
            );
        }

        if is_legacy {
            cfg.layout_profiles.remove(LEGACY_UNMAPPED_PROFILE_KEY);
        }
        cfg.layout_profiles.insert(
            exact_key.clone(),
            DisplayLayoutProfile {
                geometry_key: geom_key,
                label: label.clone(),
                monitor_ids: sorted_monitor_ids(monitors),
                user_customized: prof.user_customized,
                layout_algo_ver: CURRENT_LAYOUT_ALGO_VER,
                last_used_secs: now_epoch_secs(),
                fences: next_profile_map,
            },
        );
        cfg.active_layout_key = exact_key.clone();
        cfg.prune_layout_profiles(&exact_key, 24);
        return if is_exact {
            TopologySwitchKind::RestoredExactProfile(label)
        } else {
            TopologySwitchKind::RestoredGeometryProfile(label)
        };
    }

    // 目标拓扑首次出现：以切换前旧拓扑的权威档案为基准（彻底避免受 WM_DPICHANGED 瞬时污染）
    let preserved_only_primary_switch = auto_align_fences_for_monitors(
        &mut cfg.fences,
        monitors,
        item_counts,
        prev_profile.as_ref(),
    );
    capture_layout_profile_force(cfg, monitors, false);

    if preserved_only_primary_switch {
        TopologySwitchKind::PreservedPerPhysicalMonitor(label)
    } else {
        TopologySwitchKind::AutoAlignedNewTopology(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smart_classifier_and_small_monitor_no_panic() {
        assert_eq!(classify_entry("Antigravity", ".lnk", "", false).0, CAT_AI);
        assert_eq!(
            classify_entry("Visual Studio Code", ".lnk", "", false).0,
            CAT_DEV
        );
        assert_eq!(classify_entry("微信", ".lnk", "", false).0, CAT_COMM);
        assert_eq!(
            classify_entry("季度财报汇总.xlsx", ".xlsx", "", false).0,
            CAT_DOCS
        );

        // 极端小屏幕 + 250% 高 DPI 压力测试，验证永不触发 clamp 逆序 panic 且全在工作区内
        let tiny_mon = MonitorInfo {
            device: "\\\\.\\DISPLAY9".into(),
            stable_id: "tiny_test_mon".into(),
            x: 0,
            y: 0,
            w: 800,
            h: 600,
            work_x: 0,
            work_y: 0,
            work_w: 800,
            work_h: 540,
            dpi: 240,
            is_primary: true,
        };
        let fake_entries: Vec<DesktopEntry> = CATEGORY_METAS
            .iter()
            .map(|m| DesktopEntry {
                raw_os_path: OsString::from(format!("C:\\test_{}.lnk", m.id)),
                key_id: format!("c:\\test_{}.lnk", m.id),
                file_id: None,
                display_name: m.title.into(),
                subtitle_path: String::new(),
                ext: ".lnk".into(),
                target_path: String::new(),
                is_dir: false,
                is_system: false,
                is_clsid: false,
                modified_secs: 0,
                default_cat_id: m.id,
                default_priority: 1,
            })
            .collect();
        let groups = build_auto_layout_fences(std::slice::from_ref(&tiny_mon), &fake_entries, &[]);
        assert_eq!(groups.len(), CATEGORY_METAS.len());
        for g in &groups {
            assert!(g.w >= 200 && g.h >= 130);
            let vis_h = if g.rolled_up {
                (54.0 * tiny_mon.scale()).round() as i32
            } else {
                g.h
            };
            assert!(
                g.x >= tiny_mon.work_x && g.x + g.w <= tiny_mon.work_x + tiny_mon.work_w,
                "card X out of work area: {:?}",
                g
            );
            assert!(
                g.y >= tiny_mon.work_y && g.y + vis_h <= tiny_mon.work_y + tiny_mon.work_h,
                "card Y out of work area: {:?}",
                g
            );
        }
    }

    fn make_test_fence(id: u32, x: i32, y: i32, w: i32, h: i32, dev: &str) -> FenceGroup {
        FenceGroup {
            id,
            title: format!("Fence {}", id),
            kind: FenceKind::Normal { category_id: id },
            accent_rgb: 0x38BDF8,
            x,
            y,
            w,
            h,
            monitor_device: dev.to_string(),
            rolled_up: false,
            locked: false,
            sort_mode: SortMode::SmartPriority,
            custom_order: Vec::new(),
            system_icons: Vec::new(),
        }
    }

    fn assert_fences_in_monitors_and_non_overlapping(fences: &[FenceGroup], monitors: &[MonitorInfo]) {
        for f in fences {
            let mon = find_monitor_for_fence(f, monitors);
            let vh = if f.rolled_up {
                (54.0 * mon.scale()).round() as i32
            } else {
                f.h
            };
            assert!(
                f.x >= mon.work_x && f.x + f.w <= mon.work_x + mon.work_w,
                "fence {} X out of monitor {:?}: ({}, {}, {}, {})",
                f.id,
                mon.stable_id,
                f.x,
                f.y,
                f.w,
                vh
            );
            assert!(
                f.y >= mon.work_y && f.y + vh <= mon.work_y + mon.work_h,
                "fence {} Y out of monitor {:?}: ({}, {}, {}, {})",
                f.id,
                mon.stable_id,
                f.x,
                f.y,
                f.w,
                vh
            );
        }
        for i in 0..fences.len() {
            for j in (i + 1)..fences.len() {
                let a = &fences[i];
                let b = &fences[j];
                let ha = if a.rolled_up { 56 } else { a.h };
                let hb = if b.rolled_up { 56 } else { b.h };
                let ov = rect_overlap_area((a.x, a.y, a.w, ha), (b.x, b.y, b.w, hb));
                assert_eq!(
                    ov, 0,
                    "fences {} and {} overlap by {} px²: ({},{},{},{}) vs ({},{},{},{})",
                    a.id, b.id, ov, a.x, a.y, a.w, ha, b.x, b.y, b.w, hb
                );
            }
        }
    }

    fn sample_three_monitors_and_13_fences() -> (Vec<MonitorInfo>, Vec<FenceGroup>, HashMap<u32, usize>) {
        let mons = vec![
            MonitorInfo {
                device: "\\\\.\\DISPLAY29".into(),
                stable_id: "mon_primary#uid1001".into(),
                x: 0,
                y: 0,
                w: 3840,
                h: 2160,
                work_x: 0,
                work_y: 0,
                work_w: 3840,
                work_h: 2064,
                dpi: 192,
                is_primary: true,
            },
            MonitorInfo {
                device: "\\\\.\\DISPLAY30".into(),
                stable_id: "mon_right#uid1002".into(),
                x: 3840,
                y: 0,
                w: 3840,
                h: 2160,
                work_x: 3840,
                work_y: 0,
                work_w: 3840,
                work_h: 2064,
                dpi: 192,
                is_primary: false,
            },
            MonitorInfo {
                device: "\\\\.\\DISPLAY5".into(),
                stable_id: "mon_bottom#uid1003".into(),
                x: 413,
                y: 2160,
                w: 3840,
                h: 2160,
                work_x: 413,
                work_y: 2160,
                work_w: 3840,
                work_h: 2040,
                dpi: 240,
                is_primary: false,
            },
        ];
        let fences = vec![
            make_test_fence(21, 1277, 60, 1219, 1245, "\\\\.\\DISPLAY2"),
            make_test_fence(24, 1277, 1337, 1219, 679, "\\\\.\\DISPLAY2"),
            make_test_fence(22, 2572, 60, 1219, 631, "\\\\.\\DISPLAY2"),
            make_test_fence(23, 2572, 723, 1219, 631, "\\\\.\\DISPLAY2"),
            make_test_fence(25, 2572, 1386, 1219, 630, "\\\\.\\DISPLAY2"),
            make_test_fence(26, 3896, 60, 1856, 1062, "\\\\.\\DISPLAY1"),
            make_test_fence(28, 3896, 1154, 1856, 862, "\\\\.\\DISPLAY1"),
            make_test_fence(27, 5776, 60, 1856, 962, "\\\\.\\DISPLAY1"),
            make_test_fence(29, 5776, 1054, 1856, 962, "\\\\.\\DISPLAY1"),
            make_test_fence(30, 483, 2235, 1840, 1148, "\\\\.\\DISPLAY5"),
            make_test_fence(32, 473, 3423, 1840, 717, "\\\\.\\DISPLAY5"),
            make_test_fence(31, 2353, 2235, 1840, 1297, "\\\\.\\DISPLAY5"),
            make_test_fence(33, 2353, 3572, 1840, 568, "\\\\.\\DISPLAY5"),
        ];
        let counts: HashMap<u32, usize> = [
            (21, 23),
            (22, 7),
            (23, 6),
            (24, 7),
            (25, 7),
            (26, 19),
            (27, 18),
            (28, 8),
            (29, 10),
            (30, 15),
            (31, 16),
            (32, 6),
            (33, 4),
        ]
        .into_iter()
        .collect();
        (mons, fences, counts)
    }

    #[test]
    fn test_three_monitor_unplug_realign_and_replug_exact_restore() {
        let (mons3, orig_fences, counts) = sample_three_monitors_and_13_fences();
        let orig_coords: HashMap<u32, (i32, i32, i32, i32)> = orig_fences
            .iter()
            .map(|f| (f.id, (f.x, f.y, f.w, f.h)))
            .collect();

        let mut cfg = AppConfig {
            fences: orig_fences,
            ..Default::default()
        };

        // 1. 升级首启：完整捕获三屏原始布局，一像素不动
        let r0 = apply_display_topology_transition(&mut cfg, &mons3, &counts, true);
        assert!(matches!(r0, TopologySwitchKind::InitializedFromExisting(_)));
        for f in &cfg.fences {
            assert_eq!((f.x, f.y, f.w, f.h), orig_coords[&f.id]);
        }

        // 2. 拔掉右副屏 AUS275C，只剩主屏 AUS274B (面积 61%) + 下副屏 BOE2160 (面积 39%)
        // 两块存活屏均应重新设计大小与整齐齐边布局，并按逻辑面积合理分摊全部 13 个框（主屏不再空留大片白区，副屏不再被硬塞成火柴盒）
        let mons2 = vec![mons3[0].clone(), mons3[2].clone()];
        let r1 = apply_display_topology_transition(&mut cfg, &mons2, &counts, false);
        assert!(matches!(r1, TopologySwitchKind::AutoAlignedNewTopology(_)));
        assert_fences_in_monitors_and_non_overlapping(&cfg.fences, &mons2);
        let on_primary_2 = cfg
            .fences
            .iter()
            .filter(|f| find_monitor_for_fence(f, &mons2).stable_id == mons3[0].stable_id)
            .collect::<Vec<_>>();
        let on_sub_2 = cfg
            .fences
            .iter()
            .filter(|f| find_monitor_for_fence(f, &mons2).stable_id == mons3[2].stable_id)
            .collect::<Vec<_>>();
        assert!(
            (6..=9).contains(&on_primary_2.len()) && (4..=7).contains(&on_sub_2.len()),
            "expected balanced area-proportional split across 2 surviving monitors, got primary={} sub={}",
            on_primary_2.len(),
            on_sub_2.len()
        );
        // 验证主屏与副屏均已整屏齐边重新设计尺寸（每屏各列顶边和底边严格齐平）
        for screen_fences in [&on_primary_2, &on_sub_2] {
            let mut by_x: HashMap<i32, Vec<&FenceGroup>> = HashMap::new();
            for f in screen_fences {
                by_x.entry(f.x).or_default().push(*f);
            }
            let top_min = screen_fences.iter().map(|f| f.y).min().unwrap();
            let bot_max = screen_fences.iter().map(|f| f.y + f.h).max().unwrap();
            for col in by_x.values() {
                assert_eq!(col.iter().map(|f| f.y).min().unwrap(), top_min);
                assert_eq!(col.iter().map(|f| f.y + f.h).max().unwrap(), bot_max);
            }
        }

        // 3. 再拔掉两块外接屏，只剩笔记本单屏 BOE2160 (0,0 3840x2160, DPI=240)
        let mut boe_only = mons3[2].clone();
        boe_only.is_primary = true;
        boe_only.x = 0;
        boe_only.y = 0;
        boe_only.work_x = 0;
        boe_only.work_y = 0;
        let mons1 = vec![boe_only.clone()];
        let r2 = apply_display_topology_transition(&mut cfg, &mons1, &counts, false);
        assert!(matches!(r2, TopologySwitchKind::AutoAlignedNewTopology(_)));
        assert_fences_in_monitors_and_non_overlapping(&cfg.fences, &mons1);
        assert!(cfg.fences.iter().all(|f| !f.rolled_up));

        // 校验单屏 13 栅栏严格 4 列整齐对齐：每列顶边与底边严格齐平
        let mut cols_by_x: HashMap<i32, Vec<&FenceGroup>> = HashMap::new();
        for f in &cfg.fences {
            cols_by_x.entry(f.x).or_default().push(f);
        }
        assert_eq!(cols_by_x.len(), 4, "expected 4 aligned columns for 13 fences on 4K single screen");
        let top_min = cfg.fences.iter().map(|f| f.y).min().unwrap();
        let bot_max = cfg.fences.iter().map(|f| f.y + f.h).max().unwrap();
        for col in cols_by_x.values() {
            let col_top = col.iter().map(|f| f.y).min().unwrap();
            let col_bot = col.iter().map(|f| f.y + f.h).max().unwrap();
            assert_eq!(col_top, top_min, "all columns must share exact top edge");
            assert_eq!(col_bot, bot_max, "all columns must share exact bottom edge");
            let first_w = col[0].w;
            assert!(col.iter().all(|f| f.w == first_w), "cards in a column must share exact width");
        }

        // 模拟用户在单屏下手动调整了栅栏 #21 位置并保存
        cfg.fences[0].x += 12;
        let custom_single_x = cfg.fences[0].x;
        capture_current_layout_profile(&mut cfg, &mons1, true);

        // 4. 接回两块外接 4K 屏（即使 Windows 将 GDI 设备号重编号为 DISPLAY88/89！）
        let mut mons3_replugged = mons3.clone();
        mons3_replugged[0].device = "\\\\.\\DISPLAY88".into();
        mons3_replugged[1].device = "\\\\.\\DISPLAY89".into();
        let r3 = apply_display_topology_transition(&mut cfg, &mons3_replugged, &counts, false);
        assert!(matches!(r3, TopologySwitchKind::RestoredExactProfile(_)));
        for f in &cfg.fences {
            assert_eq!(
                (f.x, f.y, f.w, f.h),
                orig_coords[&f.id],
                "fence {} did not restore to exact original 3-monitor geometry",
                f.id
            );
        }

        // 5. 再次拔掉外接屏回到单屏：应自动恢复刚才用户微调过的单屏布局
        let r4 = apply_display_topology_transition(&mut cfg, &mons1, &counts, false);
        assert!(matches!(r4, TopologySwitchKind::RestoredExactProfile(_)));
        assert_eq!(cfg.fences[0].x, custom_single_x);
    }

    #[test]
    fn test_switch_primary_monitor_preserves_physical_screens_and_never_dumps_into_primary() {
        let (mons3, orig_fences, counts) = sample_three_monitors_and_13_fences();
        let orig_coords: HashMap<u32, (i32, i32, i32, i32)> = orig_fences
            .iter()
            .map(|f| (f.id, (f.x, f.y, f.w, f.h)))
            .collect();
        let mut cfg = AppConfig {
            fences: orig_fences,
            ..Default::default()
        };
        let _ = apply_display_topology_transition(&mut cfg, &mons3, &counts, true);

        // 将主屏从 AUS274B 切换为下方 BOE2160（虚拟桌面原点整体平移 -413, -2160）
        let mons3_boe_primary = vec![
            MonitorInfo {
                device: "\\\\.\\DISPLAY5".into(),
                stable_id: "mon_bottom#uid1003".into(),
                x: 0,
                y: 0,
                w: 3840,
                h: 2160,
                work_x: 0,
                work_y: 0,
                work_w: 3840,
                work_h: 2040,
                dpi: 240,
                is_primary: true,
            },
            MonitorInfo {
                device: "\\\\.\\DISPLAY29".into(),
                stable_id: "mon_primary#uid1001".into(),
                x: -413,
                y: -2160,
                w: 3840,
                h: 2160,
                work_x: -413,
                work_y: -2160,
                work_w: 3840,
                work_h: 2064,
                dpi: 192,
                is_primary: false,
            },
            MonitorInfo {
                device: "\\\\.\\DISPLAY30".into(),
                stable_id: "mon_right#uid1002".into(),
                x: 3427,
                y: -2160,
                w: 3840,
                h: 2160,
                work_x: 3427,
                work_y: -2160,
                work_w: 3840,
                work_h: 2064,
                dpi: 192,
                is_primary: false,
            },
        ];

        let r = apply_display_topology_transition(&mut cfg, &mons3_boe_primary, &counts, false);
        assert!(matches!(r, TopologySwitchKind::PreservedPerPhysicalMonitor(_)));
        assert_fences_in_monitors_and_non_overlapping(&cfg.fences, &mons3_boe_primary);

        // 验证三块屏原有栅栏数量严格保持 5 / 4 / 4，一块都没有乱飞到新主屏！
        let cnt_aus1 = cfg
            .fences
            .iter()
            .filter(|f| find_monitor_for_fence(f, &mons3_boe_primary).stable_id == mons3[0].stable_id)
            .count();
        let cnt_aus2 = cfg
            .fences
            .iter()
            .filter(|f| find_monitor_for_fence(f, &mons3_boe_primary).stable_id == mons3[1].stable_id)
            .count();
        let cnt_boe = cfg
            .fences
            .iter()
            .filter(|f| find_monitor_for_fence(f, &mons3_boe_primary).stable_id == mons3[2].stable_id)
            .count();
        assert_eq!((cnt_aus1, cnt_aus2, cnt_boe), (5, 4, 4));

        // 切回原主屏 AUS274B：精确 0 误差复位
        let r_back = apply_display_topology_transition(&mut cfg, &mons3, &counts, false);
        assert!(matches!(r_back, TopologySwitchKind::RestoredExactProfile(_)));
        for f in &cfg.fences {
            assert_eq!((f.x, f.y, f.w, f.h), orig_coords[&f.id]);
        }
    }

    #[test]
    fn test_geometry_fallback_and_profile_json_roundtrip_and_new_fence_placement() {
        let (mons3, orig_fences, counts) = sample_three_monitors_and_13_fences();
        let orig_coords: HashMap<u32, (i32, i32, i32, i32)> = orig_fences
            .iter()
            .map(|f| (f.id, (f.x, f.y, f.w, f.h)))
            .collect();
        let mut cfg = AppConfig {
            fences: orig_fences,
            ..Default::default()
        };
        let _ = apply_display_topology_transition(&mut cfg, &mons3, &counts, true);

        // 拔掉两块副屏进入单屏并新建栅栏 #1000
        let mons1 = vec![mons3[0].clone()];
        let _ = apply_display_topology_transition(&mut cfg, &mons1, &counts, false);
        cfg.fences
            .push(make_test_fence(1000, 100, 100, 460, 310, "\\\\.\\DISPLAY29"));
        capture_current_layout_profile(&mut cfg, &mons1, true);

        // JSON 持久化往返验证
        let json_val = cfg.to_json();
        let mut reloaded = AppConfig::from_json(&json_val).expect("roundtrip config must parse");
        assert_eq!(reloaded.active_layout_key, cfg.active_layout_key);
        assert_eq!(reloaded.layout_profiles.len(), 2);

        // 换显卡接口重插三屏（stable_id 改变但几何一致）-> 走几何兜底精确恢复原 13 框，且新框 #1000 零重叠放置
        let mut mons3_new_ports = mons3.clone();
        mons3_new_ports[0].stable_id = "mon_primary#new_port_1".into();
        mons3_new_ports[1].stable_id = "mon_right#new_port_2".into();
        let r = apply_display_topology_transition(&mut reloaded, &mons3_new_ports, &counts, false);
        assert!(matches!(r, TopologySwitchKind::RestoredGeometryProfile(_)));
        for f in &reloaded.fences {
            if let Some(&orig) = orig_coords.get(&f.id) {
                assert_eq!((f.x, f.y, f.w, f.h), orig);
            }
        }
        assert_fences_in_monitors_and_non_overlapping(&reloaded.fences, &mons3_new_ports);
    }

    #[test]
    fn test_codex_regressions_debounce_guard_temp_rcwork_swap_and_1024x768() {
        let (mons3, orig_fences, counts) = sample_three_monitors_and_13_fences();
        let mut cfg = AppConfig {
            fences: orig_fences,
            ..Default::default()
        };
        let _ = apply_display_topology_transition(&mut cfg, &mons3, &counts, true);

        // 回归 1：拔屏到单屏 B 并保存 B 自定义位置 -> 回到三屏 A -> 再拔到单屏 B 的 350ms 防抖期间用户点“卷起”，
        // capture_current_layout_profile 绝不能把旧 A 坐标写入覆盖 B 的自定义档案！
        let mons1 = vec![mons3[0].clone()];
        let _ = apply_display_topology_transition(&mut cfg, &mons1, &counts, false);
        cfg.fences[0].x += 17;
        let saved_b_x = cfg.fences[0].x;
        assert!(capture_current_layout_profile(&mut cfg, &mons1, true));
        let _ = apply_display_topology_transition(&mut cfg, &mons3, &counts, false);

        // 模拟此时显示器已切回 mons1，但 350ms 防抖尚未触发，用户点了卷起
        cfg.fences[0].rolled_up = true;
        assert!(!capture_current_layout_profile(&mut cfg, &mons1, true));
        let r_b = apply_display_topology_transition(&mut cfg, &mons1, &counts, false);
        assert!(matches!(r_b, TopologySwitchKind::RestoredExactProfile(_)));
        assert_eq!(cfg.fences[0].x, saved_b_x, "B custom profile must survive mid-debounce edit");

        // 回归 2：接回三屏时首次收到临时缩小的 rcWork，900ms settle 恢复正常 rcWork 后必须无损还原完整高度！
        let mut mons3_temp = mons3.clone();
        mons3_temp[1].work_h = 900; // 临时缩小的右屏工作区
        let _ = apply_display_topology_transition(&mut cfg, &mons3_temp, &counts, false);
        let f26_temp = cfg.fences.iter().find(|f| f.id == 26).unwrap();
        assert!(f26_temp.h <= 900);
        // 900ms settle 时 rcWork 恢复正常 2064
        let r_settle = apply_display_topology_transition(&mut cfg, &mons3, &counts, false);
        assert!(matches!(r_settle, TopologySwitchKind::AlreadyActive));
        let f26_final = cfg.fences.iter().find(|f| f.id == 26).unwrap();
        assert_eq!(f26_final.h, 1062, "settle must restore exact full height from authoritative profile");

        // 回归 3：同型号双屏互换物理位置（几何指纹与旧档案相同），优先走物理屏相对跟随而非错配挤压！
        let mut swapped_mons2 = vec![mons3[0].clone(), mons3[1].clone()];
        let mut cfg_swap = AppConfig {
            fences: vec![
                make_test_fence(21, 100, 60, 800, 600, "\\\\.\\DISPLAY29"),
                make_test_fence(22, 1200, 60, 800, 600, "\\\\.\\DISPLAY29"),
                make_test_fence(26, 3940, 60, 900, 700, "\\\\.\\DISPLAY30"),
            ],
            ..Default::default()
        };
        let _ = apply_display_topology_transition(&mut cfg_swap, &swapped_mons2, &counts, true);
        // 互换左右两块同分辨率物理屏的坐标与主副角色
        swapped_mons2[0].is_primary = false;
        swapped_mons2[0].x = 3840;
        swapped_mons2[0].work_x = 3840;
        swapped_mons2[1].is_primary = true;
        swapped_mons2[1].x = 0;
        swapped_mons2[1].work_x = 0;
        let r_sw = apply_display_topology_transition(&mut cfg_swap, &swapped_mons2, &counts, false);
        assert!(matches!(r_sw, TopologySwitchKind::PreservedPerPhysicalMonitor(_)));
        assert_fences_in_monitors_and_non_overlapping(&cfg_swap.fences, &swapped_mons2);
        // 栅栏 #21 和 #22 应跟着原屏移至 x=3840 侧且保持相对偏移 100 和 1200（绝不挤在一条边！）
        assert_eq!(cfg_swap.fences[0].x, 3840 + 100);
        assert_eq!(cfg_swap.fences[1].x, 3840 + 1200);

        // 回归 4：1024×768 / 96 DPI 单屏排 13 个栅栏，所有可见矩形严格 0 重叠且全在工作区内！
        let mon_xga = MonitorInfo {
            device: "\\\\.\\DISPLAY1".into(),
            stable_id: "xga_mon".into(),
            x: 0,
            y: 0,
            w: 1024,
            h: 768,
            work_x: 0,
            work_y: 0,
            work_w: 1024,
            work_h: 728,
            dpi: 96,
            is_primary: true,
        };
        let mut fences_13 = sample_three_monitors_and_13_fences().1;
        let all_idx: Vec<usize> = (0..fences_13.len()).collect();
        layout_fences_on_single_monitor(&mon_xga, &all_idx, &mut fences_13, &counts, true);
        assert_fences_in_monitors_and_non_overlapping(&fences_13, std::slice::from_ref(&mon_xga));
    }
}
