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

画廊提供三种预览视口、动效重放、全屏查看、就地重命名，以及可复制的素材复用指令。

<div align="center">
  <img src="./docs/assets/welcome.png" alt="Personal Design Studio — WebGL 字符云欢迎页" width="100%" />
</div>

---

## 快速开始

### 环境要求

- **Windows 10 / 11 (x64)**（含系统 Microsoft Edge WebView2 Runtime）
- 使用 [`.node-version`](./.node-version) 指定的 Node.js 版本和 [`package.json`](./package.json) 指定的 pnpm 版本
- **Rust 工具链**（`x86_64-pc-windows-msvc`）

### 1. 克隆并安装依赖

```bash
git clone https://github.com/glyahh/personal-design-studio.git
cd personal-design-studio
pnpm install
```

### 2. 配置你的数据源与资产仓库

复制 [`studio-config.example.json`](./studio-config.example.json) 为 `studio-config.json`，将其中的值替换为你的 Notion 数据源 ID 和 GitHub 资产仓库。开发时把文件放在项目根目录，安装后放在可执行文件旁。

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
| `类型` | Select | 选填 | `动效`、`组件`、`页面`、`设计系统`、`视觉特效`、`外部资源库` |
| `状态` | Select | 选填 | `已验证`、`待核验`、`源码可获取`、`仅参考`、`待整理`、`淘汰` |
| `GitHub 资产路径` | Rich text | 预览必填 | 格式为 `assets/<slug>`（仅限 `a-z`、`0-9`、`-`，最长 80 字符） |
| `GitHub 提交 SHA` | Rich text | 预览必填 | 完整 40 位 Git Commit SHA |
| `技术栈` | Multi-select | 选填 | 如 `React`、`Motion`、`Tailwind`、`WebGL` |
| `标签` | Multi-select | 选填 | 自动汇总为左侧快捷筛选标签 |
| `授权` | Rich text | 选填 | 开源协议说明（如 `MIT`） |
| `原始链接` | URL | 选填 | 上游出处或灵感来源链接 |
| `个人评分` | Number | 选填 | 个人评分（支持排序） |
| `收藏` | Checkbox | 选填 | 收藏标记 |

### GitHub 资产仓库目录规范

每项素材在 GitHub 资产仓库的 `assets/<slug>/` 下占用一个目录。把可离线运行的页面放进 `preview/`，把需要复用的文件和授权放在 `src/` 和 `LICENSE`。有封面时，在清单中填写它的相对路径。

[可运行的预览示例](./examples/asset)和[对应清单](./examples/asset/manifest.json)由 Windows CI 校验。编辑预览文件后，更新清单中的字节数和 SHA-256，再把新的完整提交 SHA 写入 Notion。

## 开源协议

本项目基于 [MIT License](./LICENSE) 开源。
