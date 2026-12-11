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

## Highlights

- **Borderless Native Windows Shell** — Custom frameless window powered by Tauri 2 and Windows DWM (`DWMWA_BORDER_COLOR` transparent border + Windows 11 native rounded corners), seamless native window controls, and hardened WebView2 settings that eliminate browser context menus, zoom, and status bars.
- **Swiss Style × Creative Studio UI** — Warm off-white (`#F7F6F2`), charcoal ink (`#171615`), disciplined hairline borders, and muted brick red (`#B85648`) as the single accent color across a collapsible three-pane workspace.
- **Welcome screen** Search or choose a category to open the library. The sidebar opens on every launch. Collapsing it only affects the current session. Hover over a component to preview it and copy individual variants.
- **Local storage** SQLite holds the catalog in AppData. SHA-256 identifies each immutable package. Import links, images, HTML, static folders, or ZIP files.
- **Migration and sync** A configured Notion catalog supplies the initial pinned GitHub revisions. Use the cloud button to retry migration, manage background sync, and resolve conflicts.
- **Agent workspace** Edit HTML and adjust colors offline, or use an installed and signed-in Codex CLI, local Ollama, or the OpenAI API. Confirm a draft to save it as a new component.

<div align="center">
  <img src="./docs/assets/welcome.png" alt="Personal Design Studio — Interactive WebGL Welcome Screen" width="100%" />
</div>

---

## Architecture

The local library serves installed components. Synchronization runs in the background.

```mermaid
flowchart LR
  subgraph Cloud["User-Owned Cloud Storage"]
    Notion["Notion Data Source<br/>(Metadata Index)"]
    GitHub["GitHub Asset Repo<br/>(Pinned SHA Source & Previews)"]
  end

  subgraph Rust["Tauri 2 + Rust Core"]
    Config["studio-config.json / Env"]
    Keyring["Windows Credential Manager<br/>(Scoped Tokens)"]
    Axum["Ephemeral Loopback Axum<br/>(In-Memory + SHA-256 Verified)"]
    Guard["WebView2 Network & Frame Guard<br/>(InPrivate, Zero Outbound)"]
  end

  subgraph UI["React 19 + TypeScript UI"]
    Welcome["GlyphBackground Welcome"]
    Gallery["Three-Pane Editorial Gallery"]
    Workbench["Sandboxed Live Workbench"]
  end

  Config --> Rust
  Keyring --> Notion
  Keyring --> GitHub
  Notion -->|Initial import| Library[SQLite + local packages]
  Library --> Gallery
  GitHub <--> Library
  Library --> Axum
  Axum -->|Loopback no-store| Guard
  Guard --> Workbench
```

---

## Quick Start

### Prerequisites

- **Windows 10 / 11 (x64)** with Microsoft Edge WebView2 Runtime
- **Node.js 22+** & **pnpm 10+**
- **Rust toolchain** (`msvc` target `x86_64-pc-windows-msvc`)

### 1. Clone & Install

```bash
git clone https://github.com/<your-username>/personal-design-studio.git
cd personal-design-studio
pnpm install
```

### 2. Configure Your Cloud Sources

Copy `studio-config.example.json` to `studio-config.json` in the project root (or next to the installed `.exe` for production builds):

```json
{
  "notionDataSourceId": "00000000-0000-0000-0000-000000000000",
  "assetsRepository": "your-org/your-design-assets"
}
```

Alternatively, provide environment variables:

```powershell
$env:STUDIO_NOTION_DATA_SOURCE_ID = "00000000-0000-0000-0000-000000000000"
$env:STUDIO_ASSETS_REPOSITORY = "your-org/your-design-assets"
```

### 3. Optional cloud credentials in Windows Credential Manager

The desktop client never stores tokens in source code or plaintext config files. Add two Generic Credentials in **Windows Credential Manager** (or via `cmdkey`):

| Target Name | Username | Secret Value |
| --- | --- | --- |
| `PersonalDesignStudio.Notion` | `studio` | Read-only Notion Integration token |
| `PersonalDesignStudio.GitHub` | `studio` | Fine-grained GitHub PAT (`Contents: Read-only for pulls, Read and write for two-way sync` on your asset repo) |

To upload, enable two-way sync and opt each asset in from its menu. Sync runs every 15 minutes, on reconnect, and after shared edits. Versioned records live in studio-library/v1/ on the asset repository’s default branch. Drafts stay local.

Agent defaults to Codex CLI. Choose a local Ollama port or an OpenAI API model in settings. API keys use Windows Credential Manager. Review inputs before remote generation. Use Edit HTML to preview self-contained code offline.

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
| `类型` | Select | Yes | `动效`, `组件`, `页面`, `设计系统`, `视觉特效`, `外部资源库` |
| `状态` | Select | Yes | `已验证`, `待核验`, `源码可获取`, `仅参考`, `待整理`, `淘汰` |
| `GitHub 资产路径` | Rich text | For preview | Format: `assets/<slug>` (`a-z`, `0-9`, `-`, max 80 chars) |
| `GitHub 提交 SHA` | Rich text | For preview | Full 40-character lowercase/hex Git commit SHA |
| `技术栈` | Multi-select | Optional | e.g. `React`, `Motion`, `Tailwind`, `WebGL` |
| `标签` | Multi-select | Optional | Searchable without adding navigation entries |
| `授权` | Rich text | Optional | License name or summary (e.g. `MIT`) |
| `原始链接` | URL | Optional | Upstream source or reference URL |
| `个人评分` | Number | Optional | Personal rating for sorting |
| `收藏` | Checkbox | Optional | Marks the asset as favorite |

### GitHub Asset Repository Structure

Each asset directory in your GitHub asset repository follows a strict, self-contained layout:

```text
assets/<slug>/
├── manifest.json          # Version 1 manifest with exact byte sizes & SHA-256 digests
├── cover.webp             # Optional thumbnail rendered directly on gallery cards
├── LICENSE                # Original license file
├── src/                   # Clean source files for reuse
└── preview/               # Self-contained offline static bundle (zero external requests)
    ├── index.html
    ├── main.css
    └── main.js
```

Example `manifest.json`:

```json
{
  "version": 1,
  "entry": "preview/index.html",
  "cover": "cover.webp",
  "files": [
    {
      "path": "preview/index.html",
      "bytes": 286,
      "sha256": "<64-char-sha256>"
    },
    {
      "path": "preview/main.css",
      "bytes": 8330,
      "sha256": "<64-char-sha256>"
    },
    {
      "path": "preview/main.js",
      "bytes": 124800,
      "sha256": "<64-char-sha256>"
    }
  ]
}
```

---

## Security & Isolation Model

- **Offline previews** Installed packages persist locally. A single sandbox session serves up to 128 MiB of preview files per package.
- **InPrivate WebView2**: Launches WebView2 in incognito mode with host objects, downloads, browser shortcuts, and default context menus disabled.
- **Strict Network Containment**: All WebView2 resource requests outside the app origin, Tauri IPC, `data:image/*`, and the single active loopback preview session are blocked with `403 Forbidden`. WebRTC / WebTransport APIs are removed on document creation.
- **Cryptographic Integrity**: Every preview file is validated against its declared byte length and SHA-256 hash before entering memory.

---

## Project Structure

```text
├── src/
│   ├── components/
│   │   ├── studio/            # WindowTitlebar, StudioHome, AssetCover, PreviewWorkbench, Popovers
│   │   └── ui/                # WebGL GlyphBackground component
│   ├── features/gallery/      # Gallery state, Notion/preview IPC bindings
│   ├── lib/                   # Shared utilities
│   └── studio.css             # Swiss Design Tokens & layout styles
├── src-tauri/
│   ├── capabilities/          # Least-privilege Tauri v2 command & window permissions
│   └── src/                   # Rust core: config, notion, catalog, asset_preview, windows_preview
├── tests/                     # Playwright browser tests, desktop WebDriver E2E & WebView2 boundary checks
├── studio-config.example.json # Template for Notion data source & GitHub asset repository
└── LICENSE                    # MIT License
```

---

## Tech Stack

| Layer | Technologies |
| --- | --- |
| **Desktop Shell** | Tauri 2, Rust, Windows DWM API, WebView2 COM Guards, Axum |
| **Frontend** | React 19, TypeScript 5.9, Vite 7, Tailwind CSS 4 |
| **Motion & Visuals** | Motion (Spring Physics), Custom WebGL GLSL Shaders, Lucide Icons, Variable Inter Font |
| **Verification** | Cargo Test, Clippy, Playwright, WebdriverIO + `tauri-driver` |

---

## License

Released under the [MIT License](./LICENSE).
