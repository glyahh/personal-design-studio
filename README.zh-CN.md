<div align="center">

<img src="./src-tauri/icons/app.png" alt="Personal Design Studio" width="76" height="76" />

# Personal Design Studio

**瑞士国际主义风格的 Windows 桌面设计素材工作室壳 —— 聚合索引、沙箱实时预览与 Agent 一键复用。**

[![License: MIT](https://img.shields.io/badge/License-MIT-B85648.svg?style=flat-square)](./LICENSE)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.9-171615.svg?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![React 19](https://img.shields.io/badge/React-19-171615.svg?style=flat-square&logo=react&logoColor=white)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-2021-171615.svg?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-595650.svg?style=flat-square)](#快速开始)

<p>
  <a href="./README.md">English</a> &nbsp;·&nbsp; <strong>简体中文</strong>
</p>

<br />

<img src="./docs/assets/gallery.png" alt="Personal Design Studio — 三栏瑞士画廊与实时预览工作台" width="100%" />

</div>

---

## 核心特性

- **原生透明边框 Windows 桌面壳** — 基于 Tauri 2 与 Windows DWM（`DWMWA_BORDER_COLOR` 透明边框 + Windows 11 原生圆角），融合 Windows 原生最小化/最大化/关闭按钮；底层禁用 WebView2 浏览器右键菜单、缩放、状态栏与网页快捷键，呈现纯粹桌面软件体验。
- **Swiss Style × Creative Studio UI** — 暖白（`#F7F6F2`）、炭黑（`#171615`）、克制细线与低饱和砖红（`#B85648`）唯一强调色，搭配支持折叠与自由调宽的三栏创意工作室布局。
- **交互式 WebGL 欢迎页** — 启动即进入光学居中的瑞士欢迎页，背景运行自定义 GLSL `GlyphBackground` 字符云着色器，支持鼠标墨迹追踪与点击双波纹扩散。
- **零落盘内存沙箱实时预览** — 按需从 GitHub 固定提交拉取素材资源到内存，经 SHA-256 校验后由本地动态环回 Axum 服务提供给隔离 `sandbox="allow-scripts"` iframe 运行，彻底阻断外网请求且不污染磁盘。
- **Notion 索引 + GitHub 固定版本存储** — Notion 仅作为轻量元数据索引，源码、离线预览产物与完整性清单固定在自有 GitHub 仓库的指定 Commit SHA，不硬编码任何个人数据。
- **Agent 复用指令与就地重命名** — 支持桌面/平板/移动三视口切换、动效一键重置、全屏预览、卡片真实封面加载、右键原生菜单、就地手动重命名以及一键复制结构化 Agent 复用指令。

<div align="center">
  <img src="./docs/assets/welcome.png" alt="Personal Design Studio — WebGL 字符云欢迎页" width="100%" />
</div>

---

## 架构概览

项目将 **元数据索引**、**不可变资产仓库** 与 **本地桌面展示壳** 彻底解耦，实现轻量、高安全、零落盘的素材管理体验：

```mermaid
flowchart LR
  subgraph Cloud["用户自有云端存储"]
    Notion["Notion 数据源<br/>(轻量元数据索引)"]
    GitHub["GitHub 资产仓库<br/>(固定 SHA 源码与离线预览)"]
  end

  subgraph Rust["Tauri 2 + Rust 核心"]
    Config["studio-config.json / 环境变量"]
    Keyring["Windows 凭据管理器<br/>(只读令牌隔离)"]
    Axum["内存环回 Axum 服务<br/>(SHA-256 完整性校验)"]
    Guard["WebView2 安全边界防护<br/>(InPrivate / 零外网请求)"]
  end

  subgraph UI["React 19 + TypeScript 界面"]
    Welcome["GlyphBackground 欢迎页"]
    Gallery["三栏编辑式素材画廊"]
    Workbench["沙箱实时预览工作台"]
  end

  Config --> Rust
  Keyring --> Notion
  Keyring --> GitHub
  Notion -->|目录 JSON| Gallery
  GitHub -->|校验后字节流| Axum
  Axum -->|no-store 环回| Guard
  Guard --> Workbench
```

---

## 快速开始

### 环境要求

- **Windows 10 / 11 (x64)**（含系统 Microsoft Edge WebView2 Runtime）
- **Node.js 22+** 与 **pnpm 10+**
- **Rust 工具链**（`x86_64-pc-windows-msvc`）

### 1. 克隆并安装依赖

```bash
git clone https://github.com/<your-username>/personal-design-studio.git
cd personal-design-studio
pnpm install
```

### 2. 配置你的数据源与资产仓库

复制根目录的 `studio-config.example.json` 为 `studio-config.json`（开发模式放项目根目录；安装版放可执行文件 `.exe` 同级目录）：

```json
{
  "notionDataSourceId": "00000000-0000-0000-0000-000000000000",
  "assetsRepository": "your-org/your-design-assets"
}
```

也支持通过环境变量注入：

```powershell
$env:STUDIO_NOTION_DATA_SOURCE_ID = "00000000-0000-0000-0000-000000000000"
$env:STUDIO_ASSETS_REPOSITORY = "your-org/your-design-assets"
```

### 3. 在 Windows 凭据管理器写入只读令牌

客户端绝不在源码或明文配置文件中保存任何密钥。请在 **Windows 凭据管理器 → 普通凭据** 中添加以下两项：

| 凭据目标名（Target） | 用户名 | 密码内容 |
| --- | --- | --- |
| `PersonalDesignStudio.Notion` | `studio` | 具备只读权限的 Notion Integration Token |
| `PersonalDesignStudio.GitHub` | `studio` | 仅限目标资产仓库 `Contents: Read-only` 的 GitHub Fine-grained PAT |

### 4. 开发运行与打包

```bash
# 启动桌面端开发模式
pnpm tauri dev

# 类型检查与前端构建
pnpm build

# 运行浏览器测试与 Rust 单元测试
pnpm test:browser
cargo test --manifest-path src-tauri/Cargo.toml --locked --release

# 构建 Windows NSIS 安装包
pnpm exec tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked
```

---

## 数据与素材入库契约

### Notion 数据库字段规范

| 字段名 | 类型 | 是否必填 | 说明 |
| --- | --- | --- | --- |
| `名称` | Title | 必填 | 素材展示名称 |
| `类型` | Select | 必填 | `动效`、`组件`、`页面`、`设计系统`、`视觉特效`、`外部资源库` |
| `状态` | Select | 必填 | `已验证`、`待核验`、`源码可获取`、`仅参考`、`待整理`、`淘汰` |
| `GitHub 资产路径` | Rich text | 预览必填 | 格式为 `assets/<slug>`（仅限 `a-z`、`0-9`、`-`，最长 80 字符） |
| `GitHub 提交 SHA` | Rich text | 预览必填 | 完整 40 位 Git Commit SHA |
| `技术栈` | Multi-select | 选填 | 如 `React`、`Motion`、`Tailwind`、`WebGL` |
| `标签` | Multi-select | 选填 | 自动汇总为左侧快捷筛选标签 |
| `授权` | Rich text | 选填 | 开源协议说明（如 `MIT`） |
| `原始链接` | URL | 选填 | 上游出处或灵感来源链接 |
| `个人评分` | Number | 选填 | 个人评分（支持排序） |
| `收藏` | Checkbox | 选填 | 收藏标记 |

### GitHub 资产仓库目录规范

每个素材在资产仓库中独立成目录，打包为**零外网依赖**的静态离线预览包：

```text
assets/<slug>/
├── manifest.json          # 清单文件（含每个预览文件的精确字节数与 SHA-256）
├── cover.webp             # 可选：高清封面图（直接渲染在画廊卡片上）
├── LICENSE                # 原始授权文件
├── src/                   # 供 Agent 或开发者直接复用的原始源码
└── preview/               # 离线自包含构建产物（零外链字体/图片/请求）
    ├── index.html
    ├── main.css
    └── main.js
```

`manifest.json` 示例：

```json
{
  "version": 1,
  "entry": "preview/index.html",
  "cover": "cover.webp",
  "files": [
    {
      "path": "preview/index.html",
      "bytes": 286,
      "sha256": "<64位小写SHA-256>"
    },
    {
      "path": "preview/main.css",
      "bytes": 8330,
      "sha256": "<64位小写SHA-256>"
    },
    {
      "path": "preview/main.js",
      "bytes": 124800,
      "sha256": "<64位小写SHA-256>"
    }
  ]
}
```

---

## 安全与隔离设计

- **素材不落盘**：封面与预览资源仅驻留有上限的内存空间（总预算 ≤ 128 MiB），响应头强制 `Cache-Control: no-store`。
- **InPrivate 沙箱 WebView2**：无痕会话运行，禁用宿主对象、下载、浏览器快捷键与默认右键菜单。
- **严格网络围栏**：仅放行应用本体 Origin、Tauri IPC、`data:image/*` 以及当前唯一激活的环回预览路径，其余一切外部请求直接返回 `403 Forbidden`，并在文档创建阶段屏蔽 WebRTC / WebTransport。
- **端到端摘要校验**：每个预览文件进入内存前均校验字节长度与 SHA-256，防止篡改或路径穿越。

---

## 目录结构

```text
├── src/
│   ├── components/
│   │   ├── studio/            # 窗口顶栏、欢迎页、真实封面、预览工作台、原生弹出菜单
│   │   └── ui/                # WebGL GlyphBackground 背景组件
│   ├── features/gallery/      # 画廊主逻辑与 Tauri IPC 封装
│   ├── lib/                   # 通用工具
│   └── studio.css             # Swiss Design Tokens 与样式系统
├── src-tauri/
│   ├── capabilities/          # Tauri v2 最小权限能力配置
│   └── src/                   # Rust 核心：配置、Notion、目录解析、内存预览、WebView2 防护
├── tests/                     # Playwright 浏览器测试、桌面 WebDriver E2E 与预览隔离契约测试
├── studio-config.example.json # 数据源与资产仓库配置模板
└── LICENSE                    # MIT 开源许可证
```

---

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
