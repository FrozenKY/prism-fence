<div align="center">

# PrismFence（棱镜栅栏）

**纯 Rust 零第三方依赖打造的 Windows 现代磨砂玻璃桌面图标分类整理工具，具备多显示器硬件拓扑记忆、原生 OLE 拖放与强杀无损恢复守护。**

[![Release](https://img.shields.io/github/v/release/FrozenKY/prism-fence?color=38bdf8)](https://github.com/FrozenKY/prism-fence/releases)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0%20crates-f59e0b.svg)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021%20Edition-ea580c.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/License-MIT-22c55e.svg)](LICENSE)

[English](README.md) | 简体中文

</div>

---

## 核心亮点

- **零外部 Crate 纯原生 Rust**：不依赖 Electron / WebView2 / 第三方 GUI 框架，直接基于标准库与 Win32 / COM / OLE / DWM / Shell / GDI+ 编写；`x86_64-pc-windows-msvc` + `+crt-static` 单文件静态编译体积约 **1.3 MB**，零 `explorer.exe` 注入。
- **物理容器仓 + 独立强杀恢复守卫（`--crash-guard`）**：真实接管整理桌面快捷方式与文件，支持文件夹门户映射、多选框选、`F2` 原子改名、`Ctrl+C`/`Ctrl+V` 剪贴板互操作与回收站删除；正常退出或进程被强杀时自动将图标无损归还原生桌面。
- **原生 COM OLE `IDropTarget` 拖放**：支持普通快捷方式/文件及 Windows 五大系统虚拟图标（此电脑、用户文件、回收站、控制面板、网络）双向拖入、跨栏转移与退回桌面。
- **多显示器硬件拓扑档案与自动对齐复位**：基于 `EnumDisplayDevicesW` 物理硬件 ID 识别屏幕，独立保存每套屏幕组合的布局档案：
  - 拔掉/关闭副屏：按存活屏幕真实逻辑面积重新均衡分配并严格齐边对齐（左右齐边、顶底齐平、零重叠）；
  - 仅切换主屏：各物理屏栅栏按相对坐标原位跟随，绝不乱飞挤进主屏；
  - 接回副屏：0 像素误差自动精确复位，并免疫跨 DPI 屏 `WM_DPICHANGED` 二次缩放畸变。
- **动态桌面 Z 序锚定与一键浮出**：兼容任务栏右下角「显示桌面」/ `Win+D`，支持任务栏左侧简约四格图标一键将全部栅栏浮出至最顶层（80% 不透明度，1 分钟自动沉底还原）。
- **全局闪电搜索（`Alt+F`）、一键隐藏（`Alt+Z`）与任务栏寒霜飘雪引擎**：内置深色控制中心、配置快照备份回滚及零依赖多屏任务栏飘雪视觉层。

## 后续路线图（Grok 生态集成）

- [ ] **可选 Grok API 智能语义分类**：增强未知软件与文档的跨语言自动归类能力。
- [ ] **全局闪电搜索自然语言整理指令**：结合 Grok 结构化工具调用，支持自然语言批处理桌面文件与栅栏排布。
- [ ] **基于 Grok Build 持续强化系统层测试**：进一步扩充多屏混合 DPI、Shell PIDL 边界与异常恢复自动化测试。

## 从源码构建

仅需 Windows 10/11、Rust 稳定版工具链（`stable-x86_64-pc-windows-msvc` 与 `clippy` 组件）、Visual Studio C++ 构建工具（MSVC 链接器）及 Windows SDK，无需下载任何外部 Crate 依赖：

```powershell
# 运行全量单元测试
cargo test

# 零警告静态检查
cargo clippy --all-targets -- -D warnings

# 编译静态单文件 Release 成品（.cargo/config.toml 已开启 +crt-static）
cargo build --release
```

编译产物位于 `target\release\prism-fence.exe`。

## 开源协议

基于 [MIT License](LICENSE) 开源。
