<div align="center">

# PrismFence

**A zero-dependency, pure Rust native Windows desktop fence organizer with glassmorphic rendering, multi-monitor hardware topology memory, and crash-safe icon recovery.**

[![Release](https://img.shields.io/github/v/release/FrozenKY/prism-fence?color=38bdf8)](https://github.com/FrozenKY/prism-fence/releases)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0%20crates-f59e0b.svg)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021%20Edition-ea580c.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-22c55e.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0ea5e9.svg)](#build-from-source)

English | [简体中文](README.zh-CN.md)

</div>

---

## Why PrismFence?

Most desktop organizers rely on Electron, WebView2, shell DLL injection, or heavy runtime frameworks. **PrismFence** is written in **100% pure Rust with zero external crates** (`Cargo.toml` has no `[dependencies]` section) directly on top of Win32, COM, OLE, DWM, Shell, and GDI+ APIs—compiling down to a **single static ~1.2 MB executable (`+crt-static`)** with near-zero idle CPU usage.

| Metric | PrismFence |
| :--- | :--- |
| External Cargo crates | **0** (hand-rolled RFC 8259 JSON parser, Win32/COM FFI, GDI+ renderer) |
| Release binary size | **~1.3 MB** single static `.exe` (`x86_64-pc-windows-msvc`, `+crt-static`, LTO, stripped) |
| Shell injection | **None** (zero DLL injection into `explorer.exe`) |
| DPI awareness | **Per-Monitor V2** (mixed 100% / 150% / 200% / 250% 4K multi-monitor) |
| Data safety | **Independent `--crash-guard` watchdog** recovers desktop icons & system-icon registry state even after `TerminateProcess` |

---

## Key Features

### 1. Glassmorphic Layered Fences & Folder Portals
- Pre-multiplied 32bpp ARGB rendering (`UpdateLayeredWindow` + GDI+ antialiasing) with 5 built-in glass themes, 0%–100% opacity control, and compact/standard/large icon density modes.
- Smooth drag-and-snap alignment (12px magnetic snap to screen edges and neighbor fences), 8-way resize, double-click roll-up shade with hover-expand preview, and native **Folder Portals** (`IFileOpenDialog`) that mount arbitrary directories onto the desktop.

### 2. Native COM OLE `IDropTarget` & Windows Virtual System Icons
- Full COM OLE `RegisterDragDrop` implementation with bounds-checked `CFSTR_SHELLIDLIST` (CIDA PIDL) and `CF_HDROP` parsing.
- Supports bidirectional drag-and-drop between native desktop, Explorer, and fences—including all **5 Windows virtual desktop system icons** (**This PC**, **User Files**, **Recycle Bin**, **Control Panel**, **Network**), with write-ahead registry state tracking so only icons hidden by PrismFence are ever touched or restored.
- Native multi-select, marquee rubber-band box selection (with edge auto-scroll), `F2` handle-level atomic rename, `Ctrl+C`/`Ctrl+V` file clipboard interop, and single-session `IFileOperation` recycle bin deletion.

### 3. Multi-Monitor Hardware Topology Profiles & Automatic Alignment
- Identifies physical monitors via `EnumDisplayDevicesW(EDD_GET_DEVICE_INTERFACE_NAME)` rather than volatile `\\.\DISPLAY<N>` GDI names.
- Maintains independent per-topology layout profiles (`active_layout_key` + `layout_profiles`) with two-tier exact hardware + geometry fallback matching:
  - **Unplugging a secondary display**: automatically rebalances and edge-aligns all fences across the surviving screens by logical area (zero overlap, pixel-exact top/bottom/left/right alignment).
  - **Switching primary display**: preserves every fence on its original physical monitor via relative work-area offsets instead of dumping everything onto the new primary screen.
  - **Re-plugging displays**: restores the exact original pixel layout (`0 px` drift) while immunity against Per-Monitor V2 `WM_DPICHANGED` double-scaling prevents `0.8x`/`1.25x` distortion.

### 4. Dynamic Desktop Z-Order Anchoring & One-Click Peek
- Tracks `Progman` / `WorkerW` (`SHELLDLL_DefView`) via zero-injection `SetWinEventHook` + lightweight watchdog so fences remain visible after clicking the bottom-right **Show Desktop** button or pressing `Win+D`, without ever stealing focus or floating over normal apps.
- Minimalist translucent **taskbar peek button** toggles all fences topmost at 80% opacity for 60 seconds (or clicks again to sink back to the desktop layer).

### 5. Crash-Safe Container Architecture & Built-In Utilities
- Uses real physical per-fence container directories (`%APPDATA%\PrismFence\Containers\fence_<id>\`) with cross-process mutex locking and a spawned `--crash-guard` companion process. If PrismFence exits normally or is forcibly killed, all desktop files and system icons are atomically restored to the native desktop.
- Built-in **Global Spotlight Search (`Alt+F`)**, **Quick Hide All (`Alt+Z`)**, JSON layout snapshots, and an optional zero-dependency multi-monitor **Taskbar Frost & Snow Dust** overlay engine (`src/taskbar_snow.rs`).

---

## Architecture Overview

```mermaid
flowchart LR
    Main["main.rs\nSingle-Instance + CLI + Crash-Guard"] --> Control["control_wnd.rs\nControl Center + Tray + WinEventHook + Display Debounce"]
    Main --> Engine["fence_wnd.rs\nOLE IDropTarget + Z-Order Reconciler + Gesture State Machine"]
    Engine --> Classifier["classifier.rs\n13-Category Classifier + Topology Layout Engine"]
    Engine --> Model["model.rs + json.rs\nAtomic Config, Snapshots & Topology Profiles"]
    Engine --> Renderer["renderer.rs + icon_cache.rs\nGDI+ 32bpp PARGB + IShellItemImageFactory"]
    Control --> Taskbar["taskbar_btn.rs + taskbar_snow.rs\nTaskbar Peek Pill & Snow Overlay"]
    Control --> Spotlight["spotlight_wnd.rs\nAlt+F Global Launcher"]
    Engine --> WinAPI["win_api.rs\nPure Win32 / COM / OLE / Shell FFI"]
```

---

## Roadmap & Grok Ecosystem Integration

PrismFence is actively maintained in the open, with the next engineering milestones focused on AI-native desktop workflows powered by **Grok**:

- [ ] **Optional Grok API Semantic Auto-Classifier**: Replace/augment static keyword heuristics in `src/classifier.rs` with an opt-in Grok API classifier that understands unknown executables, `.lnk` targets, and project documents across languages.
- [ ] **Natural-Language Desktop Commands in Spotlight (`Alt+F`)**: Let users type commands such as *"group all CAD drawings into a new fence"* or *"archive desktop PDFs from last month"* powered by structured Grok tool calling.
- [ ] **Grok Build-Assisted Win32/COM Refactoring & Test Harness**: Expand headless unit/integration coverage for multi-monitor DPI transitions, Shell PIDL edge cases, and container crash recovery using **Grok Build**.

---

## Build from Source

Requires Windows 10/11 with the Rust `stable-x86_64-pc-windows-msvc` toolchain (`rustup component add clippy`), Visual Studio **Desktop development with C++** (MSVC linker), and the **Windows 10/11 SDK**. No external crates or internet downloads are required once Rust is installed.

```powershell
# Run all unit tests
cargo test

# Run strict Clippy checks (zero warnings)
cargo clippy --all-targets -- -D warnings

# Build static single-file Release binary (.cargo/config.toml enables +crt-static)
cargo build --release
```

The standalone executable is generated at `target\release\prism-fence.exe`.

---

## License

Licensed under the [MIT License](LICENSE).
