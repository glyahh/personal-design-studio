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
- **欢迎页** 通过搜索或分类进入组件库。每次启动后左栏默认展开，手动收起仅在本次使用期间生效。组件支持悬停预览和逐款复制。
- **本地素材库** 将目录保存在 AppData 下的 SQLite 数据库，素材包按 SHA-256 存储。收集入口支持链接、图片、HTML、静态目录和 ZIP。
- **迁移与同步** 首次读取已配置的 Notion 目录，按固定 GitHub 提交导入素材。云朵按钮可以重新导入、管理后台同步和处理冲突。
- **独立 Agent 页** 支持离线直接编辑 HTML 和调色，也能通过已安装并登录的 Codex CLI、本机 Ollama 或 OpenAI API 制作组件。确认后另存，保留原件。

<div align="center">
  <img src="./docs/assets/welcome.png" alt="Personal Design Studio — WebGL 字符云欢迎页" width="100%" />
</div>

---

## 架构概览

运行时从本地素材库读取组件。后台同步单独运行。

```mermaid
flowchart LR
  subgraph Cloud["用户自有云端存储"]
    Notion["Notion 数据源<br/>(轻量元数据索引)"]
    GitHub["GitHub 资产仓库<br/>(固定 SHA 源码与离线预览)"]
  end

  subgraph Rust["Tauri 2 + Rust 核心"]
    Config["studio-config.json / 环境变量"]
    Keyring["Windows 凭据管理器<br/>(按仓库授权)"]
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
  Notion -->|旧库导入| Library[SQLite 与本地素材包]
  Library --> Gallery
  GitHub <--> Library
  Library --> Axum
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

### 3. 按需配置 Windows 凭据管理器

客户端绝不在源码或明文配置文件中保存任何密钥。请在 **Windows 凭据管理器 → 普通凭据** 中添加以下两项：

| 凭据目标名（Target） | 用户名 | 密码内容 |
| --- | --- | --- |
| `PersonalDesignStudio.Notion` | `studio` | 具备只读权限的 Notion Integration Token |
| `PersonalDesignStudio.GitHub` | `studio` | 限定素材仓库，拉取用 Contents 只读，双向同步用 Contents 读写 |

在云朵菜单选择双向同步，并在目标素材的更多菜单选择「加入同步」。客户端每 15 分钟、联网后或编辑共享条目后检查同步，在素材仓库默认分支的 studio-library/v1/ 下按条目保存版本。原始任务和草稿留在本机。

Agent 默认使用 Codex CLI。模型设置可改用本机 Ollama 端口或 OpenAI API，API 密钥保存在 Windows 凭据管理器。选择远端生成时，确认框会列出本次输入。可通过「编辑 HTML」直接试跑自包含组件。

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
| `标签` | Multi-select | 选填 | 可用于搜索，不增加左栏分类 |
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

- **离线预览** 已收录素材保存在本机。预览继续使用单会话沙箱，每个包的预览文件总量上限为 128 MiB。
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
