<div align="center">

<img src="./src-tauri/icons/app.png" alt="Personal Design Studio" width="76" height="76" />

# Personal Design Studio

**A Swiss-style Windows desktop shell for curating, previewing, and reusing UI/UX design assets.**

[![License: MIT](https://img.shields.io/badge/License-MIT-B85648.svg?style=flat-square)](./LICENSE)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.9-171615.svg?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![React 19](https://img.shields.io/badge/React-19-171615.svg?style=flat-square&logo=react&logoColor=white)](https://react.dev/)
[![Rust](https://img.shields.io/badge/Rust-2021-171615.svg?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Platform-Windows%20x64-595650.svg?style=flat-square)](#quick-start)

<p>
  <strong>English</strong> &nbsp;·&nbsp; <a href="./README.zh-CN.md">简体中文</a>
</p>

<br />

<img src="./docs/assets/gallery.png" alt="Personal Design Studio — Three-Pane Gallery & Preview Workbench" width="100%" />

</div>

---

Use the gallery to inspect assets at three viewport sizes, replay animations, go fullscreen, rename assets, or copy reuse instructions.

<div align="center">
  <img src="./docs/assets/welcome.png" alt="Personal Design Studio — Interactive WebGL Welcome Screen" width="100%" />
</div>

---

## Quick Start

### Prerequisites

- **Windows 10 / 11 (x64)** with Microsoft Edge WebView2 Runtime
- The Node.js version in [`.node-version`](./.node-version) and the pnpm version in [`package.json`](./package.json)
- **Rust toolchain** (`msvc` target `x86_64-pc-windows-msvc`)

### 1. Clone & Install

```bash
git clone https://github.com/glyahh/personal-design-studio.git
cd personal-design-studio
pnpm install
```

### 2. Configure Your Cloud Sources

Copy [`studio-config.example.json`](./studio-config.example.json) to `studio-config.json` and fill in your Notion data source ID and GitHub asset repository. Place it in the project root for development or next to the installed executable.

Alternatively, provide environment variables:

```powershell
$env:STUDIO_NOTION_DATA_SOURCE_ID = "00000000-0000-0000-0000-000000000000"
$env:STUDIO_ASSETS_REPOSITORY = "your-org/your-design-assets"
```

### 3. Store Read-Only Credentials in Windows Credential Manager

The desktop client never stores tokens in source code or plaintext config files. Add two Generic Credentials in **Windows Credential Manager** (or via `cmdkey`):

| Target Name | Username | Secret Value |
| --- | --- | --- |
| `PersonalDesignStudio.Notion` | `studio` | Read-only Notion Integration token |
| `PersonalDesignStudio.GitHub` | `studio` | Fine-grained GitHub PAT (`Contents: Read-only` on your asset repo) |

### 4. Run or Build

```bash
# Start desktop app in development mode
pnpm tauri dev

# Typecheck & build frontend bundle
pnpm build

# Run browser tests & Rust unit tests
pnpm test:browser
cargo test --manifest-path src-tauri/Cargo.toml --locked --release

# Build Windows NSIS installer
pnpm exec tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked
```

---

## Data & Asset Contract

### Notion Database Properties

Create a Notion database (data source) with the following properties:

| Property | Type | Required | Notes |
| --- | --- | --- | --- |
| `名称` | Title | Yes | Display title of the asset |
| `类型` | Select | Optional | `动效`, `组件`, `页面`, `设计系统`, `视觉特效`, `外部资源库` |
| `状态` | Select | Optional | `已验证`, `待核验`, `源码可获取`, `仅参考`, `待整理`, `淘汰` |
| `GitHub 资产路径` | Rich text | For preview | Format: `assets/<slug>` (`a-z`, `0-9`, `-`, max 80 chars) |
| `GitHub 提交 SHA` | Rich text | For preview | Full 40-character hexadecimal Git commit SHA |
| `技术栈` | Multi-select | Optional | e.g. `React`, `Motion`, `Tailwind`, `WebGL` |
| `标签` | Multi-select | Optional | Shown as sidebar filter collections |
| `授权` | Rich text | Optional | License name or summary (e.g. `MIT`) |
| `原始链接` | URL | Optional | Upstream source or reference URL |
| `个人评分` | Number | Optional | Personal rating for sorting |
| `收藏` | Checkbox | Optional | Marks the asset as favorite |

### GitHub Asset Repository Structure

Give each asset a directory at `assets/<slug>/` in the GitHub asset repository. Place the offline page in `preview/`. Put files for reuse in `src/` and keep their license in `LICENSE`. To supply a cover, set its relative path in the manifest.

Windows CI checks the [working preview example](./examples/asset) against its [manifest](./examples/asset/manifest.json). After editing a preview file, update its byte count and SHA-256 in the manifest. Record the new full commit SHA in Notion.

## License

Released under the [MIT License](./LICENSE).
