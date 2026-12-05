// build.rs — 生成并嵌入应用图标及 Per-Monitor DPI V2 清单（无需外部 crate）
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let manifest_path = out_dir.join("app.manifest");
    let ico_path = out_dir.join("app.ico");
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");

    let ico_bytes = generate_prism_ico(64);
    fs::write(&ico_path, ico_bytes).expect("write app.ico failed");

    let manifest_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="1.0.0.0" processorArchitecture="*" name="Antigravity.PrismFence" type="win32"/>
  <description>PrismFence Modern Desktop Organizer</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>
"#;
    fs::write(&manifest_path, manifest_xml).expect("write app.manifest failed");

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
    let manifest_escaped = manifest_path.to_string_lossy().replace('\\', "\\\\");
    let rc_content = format!(
        "1 ICON \"{}\"\n1 24 \"{}\"\n",
        ico_escaped, manifest_escaped
    );
    fs::write(&rc_path, rc_content).expect("write app.rc failed");

    if find_and_run_rc(&rc_path, &res_path) && res_path.exists() {
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
    } else {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest_path.display()
        );
    }
}

fn find_and_run_rc(rc_path: &Path, res_path: &Path) -> bool {
    if let Ok(st) = Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(res_path)
        .arg(rc_path)
        .status()
    {
        if st.success() {
            return true;
        }
    }

    let kits_root = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(&kits_root) {
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("x64").join("rc.exe").exists())
            .collect();
        versions.sort();
        if let Some(best) = versions.pop() {
            let rc_exe = best.join("x64").join("rc.exe");
            if let Ok(st) = Command::new(rc_exe)
                .args(["/nologo", "/fo"])
                .arg(res_path)
                .arg(rc_path)
                .status()
            {
                return st.success();
            }
        }
    }
    false
}

fn generate_prism_ico(size: u32) -> Vec<u8> {
    let mut bgra = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let radius = s * 0.22;

    for y in 0..size {
        for x in 0..size {
            let fy = (size - 1 - y) as f32 + 0.5;
            let fx = x as f32 + 0.5;

            let dist = sd_rounded_box(fx - s * 0.5, fy - s * 0.5, s * 0.45, s * 0.45, radius);
            let alpha = clamp01(0.5 - dist);
            if alpha <= 0.0 {
                continue;
            }

            let t = (fx * 0.6 + fy * 0.4) / s;
            let mut r = lerp(18.0, 59.0, t);
            let mut g = lerp(34.0, 130.0, t);
            let mut b = lerp(68.0, 246.0, t);

            let cells = [
                (0.32, 0.30, 0.12, 0.10, (255.0, 255.0, 255.0, 0.92)),
                (0.66, 0.34, 0.14, 0.14, (125.0, 211.0, 252.0, 0.90)),
                (0.32, 0.64, 0.12, 0.16, (165.0, 243.0, 252.0, 0.85)),
                (0.66, 0.68, 0.14, 0.12, (251.0, 146.0, 60.0, 0.95)),
            ];
            for &(cx, cy, hw, hh, (cr, cg, cb, ca)) in &cells {
                let cd = sd_rounded_box(fx - s * cx, fy - s * cy, s * hw, s * hh, s * 0.045);
                let cov = clamp01(0.5 - cd) * ca;
                if cov > 0.0 {
                    r = lerp(r, cr, cov);
                    g = lerp(g, cg, cov);
                    b = lerp(b, cb, cov);
                }
            }

            if dist > -1.4 && fy < s * 0.55 {
                let rim = clamp01(1.0 - (dist + 0.7).abs()) * 0.45;
                r = lerp(r, 255.0, rim);
                g = lerp(g, 255.0, rim);
                b = lerp(b, 255.0, rim);
            }

            let idx = ((y * size + x) * 4) as usize;
            bgra[idx] = (b.round() as i32).clamp(0, 255) as u8;
            bgra[idx + 1] = (g.round() as i32).clamp(0, 255) as u8;
            bgra[idx + 2] = (r.round() as i32).clamp(0, 255) as u8;
            bgra[idx + 3] = ((alpha * 255.0).round() as i32).clamp(0, 255) as u8;
        }
    }

    let and_row_bytes = size.div_ceil(32) * 4;
    let and_mask = vec![0u8; (and_row_bytes * size) as usize];

    let bi_size: u32 = 40;
    let img_data_size = bi_size + (bgra.len() as u32) + (and_mask.len() as u32);
    let mut out = Vec::with_capacity((22 + img_data_size) as usize);

    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());

    out.push(size as u8);
    out.push(size as u8);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&img_data_size.to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());

    out.extend_from_slice(&bi_size.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(bgra.len() as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    out.extend_from_slice(&bgra);
    out.extend_from_slice(&and_mask);
    out
}

fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - bx + r;
    let qy = py.abs() - by + r;
    let out_d = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    let in_d = qx.max(qy).min(0.0);
    out_d + in_d - r
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
