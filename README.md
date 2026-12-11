# Personal Design Studio

**English** · [简体中文](./README.zh-CN.md) · [MIT license](./LICENSE)

Collect front-end components and motion effects on Windows, preview them offline, and copy the code for a single variant. Import existing HTML or use the separate Agent workspace to refine a component against a reference.

**[Download 0.2.4 · Windows x64](https://github.com/glyahh/personal-design-studio/releases/download/v0.2.4/Personal-Design-Studio-0.2.4-Windows-x64-setup.exe)**　[SHA-256 checksum](https://github.com/glyahh/personal-design-studio/releases/download/v0.2.4/Personal-Design-Studio-0.2.4-Windows-x64-setup.exe.sha256)　[Release notes](https://github.com/glyahh/personal-design-studio/releases/tag/v0.2.4)

![The 0.2.4 welcome screen with search and eight category shortcuts](./docs/assets/welcome.png)

## Install or upgrade

Use Windows 10 or 11 on x64 with the Microsoft Edge WebView2 Runtime. The installer needs internet access if it has to download WebView2. The desktop app works without Node.js, Rust or a cloud account. The interface is in Simplified Chinese.

- **First install**　Run the installer above. The library starts empty. Choose **进入** and click **＋** at the bottom to collect your first item.
- **Upgrade**　Close the app and run the new installer in your existing installation directory. You can upgrade directly from 0.2.0. Back up `studio-config.json` and `studio-names.json` beside the executable if present, plus the entire `%LOCALAPPDATA%\com.personal-design-studio.desktop\library` folder.
- **Verify the download**　Save the installer and checksum together. Run this in PowerShell from that directory. A result of `True` means the hashes match.

```powershell
$file = 'Personal-Design-Studio-0.2.4-Windows-x64-setup.exe'
$expected = ((Get-Content -Raw "$file.sha256").Trim() -split '\s+')[0]
(Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -eq $expected
```

## Collect and reuse components

1. **Collect**　Click **＋** and choose **代码** to paste HTML or import an HTML file, static folder or ZIP. Saving a link or image creates a reference. To turn it into a working component, attach the reference and describe the result in Agent.
2. **Preview**　Hover over a playable card for about a second. Move away to stop. If you prefer reduced motion, use the **试用** button. Downloaded packages work offline.
3. **Copy**　Open a collection, hover over or select a variant and click **复制此样式**. The card’s **…** menu lets you replace the cover or export a package.
4. **Find**　Press `Ctrl+K` to search names, tags and technologies. Every launch opens the welcome screen. The sidebar starts expanded when you enter the library. Collapsing it lasts only for that session.

With the sidebar closed, hover over the upper-right arrow to reveal all eight categories or click to keep them open. Select a category, click outside or press `Esc` to dismiss. Moving the pointer to the left edge temporarily shows the sidebar and hides the upper-right controls.

## Agent and offline editing

Choose **添加组件** in Agent or **微调组件** from an existing item. Use **编辑 HTML** to preview self-contained code offline. Adjust hue, saturation and brightness, then click **应用微调**. The sliders follow the selected draft version.

Generation defaults to an installed, signed-in Codex CLI. You can also select a local Ollama model or the OpenAI API. Review the inputs and usage notice before sending a remote request. Compare the result with the reference, test the interaction and check the copied code. Confirm to save a new item and keep the original.

## Optional Notion import and GitHub sync

The app keeps the library and drafts on your computer. You can change covers and add or remove items without reinstalling. Open the cloud menu in the title bar to manage imports and sync.

- **Notion** imports an existing catalog. Initial import needs a connection. Entries with a GitHub path and full commit SHA can download their corresponding asset packages.
- **GitHub** defaults to pull only. To upload, enable two-way sync under **后台同步** and select **加入同步** for each item you want to share. The app checks after startup, on reconnect, every 15 minutes and after edits to shared items. Records live under `studio-library/v1/` on the asset repository’s default branch. Use a private asset repository for private work.

Copy the [configuration template](./studio-config.example.json) to `studio-config.json` beside the installed executable or in the project root for development. Replace the example values with your data source ID and asset repository. For GitHub alone, omit `notionDataSourceId`. The environment variables `STUDIO_NOTION_DATA_SOURCE_ID` and `STUDIO_ASSETS_REPOSITORY` override the respective fields.

```json
{
  "notionDataSourceId": "00000000-0000-0000-0000-000000000000",
  "assetsRepository": "your-org/your-design-assets"
}
```

Add the relevant generic credentials in Windows Credential Manager. You can use `studio` as the username. Keep tokens, personal configuration and library files out of the client repository.

| Credential target | Access |
| --- | --- |
| `PersonalDesignStudio.Notion` | Integration token with read access to the data source |
| `PersonalDesignStudio.GitHub` | Fine-grained token limited to the asset repository. Contents read for pulls, read and write for two-way sync |
| `PersonalDesignStudio.OpenAI` | API key saved from the app’s model settings if you use the OpenAI API |

## Build from source

The app uses Tauri 2, Rust, React 19 and TypeScript. The [gallery](./src/features/gallery/Gallery.tsx) and [Agent workspace](./src/features/gallery/AgentPage.tsx) share a local library.

For development, install the [pinned Node.js version](./.node-version), pnpm 10.28.0, Rust for `x86_64-pc-windows-msvc`, the MSVC C++ build tools and the Windows SDK.

```powershell
git clone https://github.com/glyahh/personal-design-studio.git
cd personal-design-studio
pnpm install --frozen-lockfile
pnpm build
pnpm exec playwright install chromium
pnpm test:browser
cargo test --manifest-path src-tauri/Cargo.toml --locked --release --target x86_64-pc-windows-msvc
node node_modules/@tauri-apps/cli/tauri.js build --target x86_64-pc-windows-msvc --bundles nsis -- --locked
```

Run `pnpm tauri dev` for development. Build the frontend before running browser tests. The Windows desktop check closes the app with the sidebar collapsed and verifies that it opens expanded in the next process. [Windows CI](https://github.com/glyahh/personal-design-studio/actions/workflows/windows-p0.yml)

## Legacy catalog and package formats

These conventions apply when maintaining a Notion catalog or building packages by hand. When you import self-contained HTML via **＋**, the app generates the manifest for you.

### Notion database properties

Use the Chinese field names below.

| Property | Type | Required | Notes |
| --- | --- | --- | --- |
| `名称` | Title | Yes | Display title of the asset |
| `类型` | Select | Recommended | `动效`, `组件`, `页面`, `设计系统`, `视觉特效`, `外部资源库` |
| `状态` | Select | Recommended | `已验证`, `待核验`, `源码可获取`, `仅参考`, `待整理`, `淘汰` |
| `GitHub 资产路径` | Rich text | For preview | `assets/<slug>` (`a-z`, `0-9`, `-`, max 80 chars) |
| `GitHub 提交 SHA` | Rich text | For preview | Full 40-character lowercase/hex Git commit SHA |
| `技术栈` | Multi-select | Optional | e.g. `React`, `Motion`, `Tailwind`, `WebGL` |
| `标签` | Multi-select | Optional | Searchable without adding navigation entries |
| `授权` | Rich text | Optional | License name or summary (e.g. `MIT`) |
| `原始链接` | URL | Optional | Upstream source or reference URL |
| `个人评分` | Number | Optional | Personal rating for sorting |
| `收藏` | Checkbox | Optional | Marks the asset as favorite |

The importer skips entries marked `淘汰`. Items marked `仅参考` or classified as `外部资源库` do not play code previews.

### Offline packages

For a static folder or ZIP, put `index.html` and its local dependencies at the root. GitHub packages referenced by Notion use the following layout.

```text
assets/<slug>/
├── manifest.json
├── cover.webp          # optional
├── src/variants/       # copyable variants for collections
└── preview/
    ├── index.html
    └── main.css        # if needed
```

This minimal example assumes that `preview/index.html` contains exactly `<button>Save</button>` in UTF-8 without a BOM or trailing newline. Recompute the byte count and SHA-256 whenever a file changes.

```json
{
  "version": 1,
  "entry": "preview/index.html",
  "files": [
    {
      "path": "preview/index.html",
      "bytes": 21,
      "sha256": "3abc05b7172927038a961c799ada32ee6a532a3c5b75b6829993a8fbb26c9e8f"
    }
  ]
}
```

For a collection, add a `variants` array. Each variant needs a unique `id`, a `label`, a distinct HTML `entry` listed in `files`, and a copyable `snippet` with `path`, `bytes` and `sha256`. Use `src/variants/<id>.html` for the snippet path. Each snippet can be up to 256 KiB. Listed preview files can total up to 128 MiB. See the [manifest validator](./src-tauri/src/preview_manifest.rs).

### Data flow and preview isolation

```mermaid
flowchart LR
  N[Notion] -->|Import| L[Local library]
  G[GitHub] <--> L
  L --> C[Gallery]
  C --> P[Offline preview]
  A[Agent] --> D[Draft]
  D -->|Save on approval| L
```

The [local library](./src-tauri/src/library.rs) stores metadata in SQLite and identifies packages by content hash. The [preview service](./src-tauri/src/asset_preview.rs) verifies file sizes and hashes, then serves the files to a sandboxed frame over a local loopback address. Bundle dependencies locally instead of loading them from a CDN. Imports, [background sync](./src-tauri/src/github_sync.rs) and [model requests](./src-tauri/src/authoring.rs) handle their own network access.

The client is available under the [MIT license](./LICENSE). Imported assets retain their own license terms.
