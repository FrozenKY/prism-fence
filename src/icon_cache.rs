// src/icon_cache.rs — 无重入锁持有、带容量淘汰与精确 Alpha 处理的 32bpp 系统图标缓存引擎
use crate::win_api::*;
use core::ffi::c_void;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::ptr::null_mut;
use std::sync::Arc;

const MAX_CACHED_ICONS: usize = 384;

pub struct CachedIcon {
    pub width: i32,
    pub height: i32,
    pub pargb: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    path_key: String,
    px_size: i32,
    modified_secs: u64,
}

struct GlobalIconStore {
    map: HashMap<CacheKey, Arc<CachedIcon>>,
}

thread_local! {
    static ICON_STORE: RefCell<GlobalIconStore> = RefCell::new(GlobalIconStore {
        map: HashMap::with_capacity(192),
    });
}

/// 无全局借用持有地获取或提取高清图标：命中时秒回 Arc，未命中时在借用之外调用 Shell COM
pub fn get_or_load_icon(
    os_path: &OsStr,
    path_key: &str,
    is_clsid: bool,
    px_size: i32,
    modified_secs: u64,
) -> Arc<CachedIcon> {
    let clamped_px = px_size.clamp(20, 128);
    let key = CacheKey {
        path_key: path_key.to_string(),
        px_size: clamped_px,
        modified_secs,
    };

    if let Some(hit) = ICON_STORE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|s| s.map.get(&key).cloned())
    }) {
        return hit;
    }

    // 在任何 RefCell 借用之外执行可能触发 COM / I/O 的图标提取
    let extracted = Arc::new(
        extract_shell_icon_pargb(os_path, path_key, is_clsid, clamped_px)
            .unwrap_or_else(|| fallback_vector_icon(clamped_px)),
    );

    ICON_STORE.with(|cell| {
        if let Ok(mut s) = cell.try_borrow_mut() {
            if s.map.len() >= MAX_CACHED_ICONS {
                s.map.clear();
            }
            s.map.insert(key, Arc::clone(&extracted));
        }
    });

    extracted
}

fn extract_shell_icon_pargb(
    os_path: &OsStr,
    path_key: &str,
    is_clsid: bool,
    px: i32,
) -> Option<CachedIcon> {
    // COM STA 守卫覆盖首选 IShellItemImageFactory 与降级 SHParseDisplayName/SHGetFileInfo 全路径
    let _com = ComApartmentGuard::init_sta().ok();
    if let Some(hbm) = extract_via_image_factory(os_path, path_key, is_clsid, px) {
        let res = hbitmap_straight_argb_to_pargb(hbm);
        unsafe {
            let _ = DeleteObject(hbm);
        }
        if res.is_some() {
            return res;
        }
    }
    extract_via_shgetfileinfo(os_path, is_clsid, px)
}

fn extract_via_image_factory(
    os_path: &OsStr,
    path_key: &str,
    is_clsid: bool,
    px: i32,
) -> Option<HBITMAP> {
    #[repr(C)]
    struct IShellItemImageFactoryVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_image: unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> HRESULT,
    }
    #[repr(C)]
    struct IShellItemImageFactoryObj {
        lp_vtbl: *const IShellItemImageFactoryVtbl,
    }

    const IID_IMAGE_FACTORY: GUID = GUID {
        Data1: 0xBCC18B79,
        Data2: 0xBA16,
        Data3: 0x442F,
        Data4: [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B],
    };
    const SIIGBF_FLAGS: i32 = 0x01 | 0x04; // BIGGERSIZEOK | ICONONLY

    unsafe {
        let mut pfac: *mut c_void = null_mut();
        let direct_w = os_to_wide(os_path);
        let mut hr = SHCreateItemFromParsingName(
            direct_w.as_ptr(),
            null_mut(),
            &IID_IMAGE_FACTORY,
            &mut pfac,
        );
        if (hr < 0 || pfac.is_null()) && is_clsid {
            let shell_w = to_wide(&format!("shell:{}", path_key));
            hr = SHCreateItemFromParsingName(
                shell_w.as_ptr(),
                null_mut(),
                &IID_IMAGE_FACTORY,
                &mut pfac,
            );
        }
        if hr < 0 || pfac.is_null() {
            return None;
        }
        let fac = pfac as *mut IShellItemImageFactoryObj;
        let mut hbm: HBITMAP = 0;
        let hr_img = ((*(*fac).lp_vtbl).get_image)(
            pfac,
            SIZE { cx: px, cy: px },
            SIIGBF_FLAGS,
            &mut hbm,
        );
        ((*(*fac).lp_vtbl).release)(pfac);
        if hr_img >= 0 && hbm != 0 {
            Some(hbm)
        } else {
            None
        }
    }
}

/// IShellItemImageFactory 返回标准未预乘 32bpp ARGB HBITMAP（或全 0 alpha 的传统图标），精确单次转换至 PARGB
fn hbitmap_straight_argb_to_pargb(hbm: HBITMAP) -> Option<CachedIcon> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            hbm,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut _ as *mut c_void,
        ) == 0
        {
            return None;
        }
        let w = bm.bmWidth;
        let h = bm.bmHeight.abs();
        if w <= 0 || h <= 0 || w > 512 || h > 512 {
            return None;
        }
        let total = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;

        let hdc = GetDC(0);
        if hdc == 0 {
            return None;
        }
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;

        let mut raw = vec![0u8; total];
        let lines = GetDIBits(hdc, hbm, 0, h as u32, raw.as_mut_ptr(), &mut bmi, 0);
        let _ = ReleaseDC(0, hdc);
        if lines != h {
            return None;
        }

        let (pixels, _) = raw.as_chunks_mut::<4>();
        let has_alpha = pixels.iter().any(|p| p[3] != 0);
        if has_alpha {
            for p in pixels {
                let a = p[3] as u32;
                p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
            }
        } else {
            for p in pixels {
                p[3] = 255;
            }
        }

        Some(CachedIcon {
            width: w,
            height: h,
            pargb: raw,
        })
    }
}

/// 降级路径：使用双底色差分技术完美还原任意新旧 HICON（含纯黑前景像素与半透明阴影，零二次预乘）
fn extract_via_shgetfileinfo(os_path: &OsStr, is_clsid: bool, px: i32) -> Option<CachedIcon> {
    const SHGFI_PIDL: u32 = 0x0000_0008;
    const SHGFI_ICON: u32 = 0x0000_0100;
    const SHGFI_LARGEICON: u32 = 0x0000_0000;
    const DI_NORMAL: u32 = 0x0003;

    let total = (px as usize).checked_mul(px as usize)?.checked_mul(4)?;
    unsafe {
        let wpath = os_to_wide(os_path);
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        let ok = if is_clsid {
            let mut pidl: *mut c_void = null_mut();
            let mut sfgao: u32 = 0;
            if SHParseDisplayName(wpath.as_ptr(), null_mut(), &mut pidl, 0, &mut sfgao) >= 0
                && !pidl.is_null()
            {
                let res = SHGetFileInfoW(
                    pidl as *const u16,
                    0,
                    &mut sfi,
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
                );
                CoTaskMemFree(pidl);
                res
            } else {
                0
            }
        } else {
            SHGetFileInfoW(
                wpath.as_ptr(),
                0,
                &mut sfi,
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if ok == 0 || sfi.hIcon == 0 {
            return None;
        }

        // 分别在纯黑底 (0,0,0) 与纯白底 (255,255,255) 上调用 DrawIconEx，
        // 利用 C_white - C_black = 255 - Alpha 精确求解真实 Alpha 与预乘色彩（完美保留纯黑像素！）
        let render_on_bg = |bg_byte: u8| -> Option<Vec<u8>> {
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
            bmi.bmiHeader.biWidth = px;
            bmi.bmiHeader.biHeight = -px;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;

            let mut bits: *mut c_void = null_mut();
            let hbm = CreateDIBSection(hdc_scr, &bmi, 0, &mut bits, 0, 0);
            let mut out = None;
            if hbm != 0 {
                if !bits.is_null() {
                    let old = SelectObject(hdc_mem, hbm);
                    if old != 0 {
                        std::ptr::write_bytes(bits as *mut u8, bg_byte, total);
                        if DrawIconEx(hdc_mem, 0, 0, sfi.hIcon, px, px, 0, 0, DI_NORMAL) != 0 {
                            let _ = GdiFlush();
                            out =
                                Some(std::slice::from_raw_parts(bits as *const u8, total).to_vec());
                        }
                        let _ = SelectObject(hdc_mem, old);
                    }
                }
                let _ = DeleteObject(hbm);
            }
            let _ = DeleteDC(hdc_mem);
            let _ = ReleaseDC(0, hdc_scr);
            out
        };

        let on_black = render_on_bg(0);
        let on_white = render_on_bg(255);
        let _ = DestroyIcon(sfi.hIcon);

        let (blk, wht) = (on_black?, on_white?);
        let mut pargb = vec![0u8; total];
        let (blk_px, _) = blk.as_chunks::<4>();
        let (wht_px, _) = wht.as_chunks::<4>();
        let (out_px, _) = pargb.as_chunks_mut::<4>();
        for ((pb, pw), po) in blk_px.iter().zip(wht_px.iter()).zip(out_px.iter_mut()) {
            let diff_b = (pw[0] as i32 - pb[0] as i32).clamp(0, 255);
            let diff_g = (pw[1] as i32 - pb[1] as i32).clamp(0, 255);
            let diff_r = (pw[2] as i32 - pb[2] as i32).clamp(0, 255);
            let alpha = (255 - ((diff_b + diff_g + diff_r) / 3)).clamp(0, 255) as u8;
            if alpha == 0 {
                po[0] = 0;
                po[1] = 0;
                po[2] = 0;
                po[3] = 0;
            } else {
                // 在纯黑底上合成得到的 pb 恰好天然等于预乘后的色彩 C_src * Alpha！
                po[0] = pb[0].min(alpha);
                po[1] = pb[1].min(alpha);
                po[2] = pb[2].min(alpha);
                po[3] = alpha;
            }
        }

        Some(CachedIcon {
            width: px,
            height: px,
            pargb,
        })
    }
}

fn fallback_vector_icon(px: i32) -> CachedIcon {
    let total = (px as usize)
        .saturating_mul(px as usize)
        .saturating_mul(4);
    let mut pargb = vec![0u8; total];
    let s = px as f32;
    for y in 0..px {
        for x in 0..px {
            let fx = (x as f32 + 0.5) - s * 0.5;
            let fy = (y as f32 + 0.5) - s * 0.5;
            let r = s * 0.16;
            let qx = fx.abs() - s * 0.34 + r;
            let qy = fy.abs() - s * 0.40 + r;
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let a = (cov * 235.0) as u32;
                let idx = ((y * px + x) * 4) as usize;
                pargb[idx] = ((235 * a) / 255) as u8;
                pargb[idx + 1] = ((145 * a) / 255) as u8;
                pargb[idx + 2] = ((72 * a) / 255) as u8;
                pargb[idx + 3] = a as u8;
            }
        }
    }
    CachedIcon {
        width: px,
        height: px,
        pargb,
    }
}
