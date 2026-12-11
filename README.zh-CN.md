# Personal Design Studio

[English](./README.md) · **简体中文** · [MIT 许可](./LICENSE)

在 Windows 上收藏前端组件和动效，离线预览，按款式复制代码。可以直接导入现成的 HTML，也可以在独立的 Agent 页面里对照参考素材微调。

**[下载 0.2.4 · Windows x64](https://github.com/glyahh/personal-design-studio/releases/download/v0.2.4/Personal-Design-Studio-0.2.4-Windows-x64-setup.exe)**　[SHA-256 校验文件](https://github.com/glyahh/personal-design-studio/releases/download/v0.2.4/Personal-Design-Studio-0.2.4-Windows-x64-setup.exe.sha256)　[版本说明](https://github.com/glyahh/personal-design-studio/releases/tag/v0.2.4)

![0.2.4 欢迎页，展示搜索框与八个分类入口](./docs/assets/welcome.png)

## 安装与升级

支持 Windows 10 / 11 x64，需要 Microsoft Edge WebView2 运行时。缺少运行时时，安装程序需联网下载。日常使用无需安装 Node.js、Rust 或配置云端服务。

- **首次安装**　运行上方的安装包。新建的本地库为空，点击「进入」后，用底部的 **＋** 收集第一项素材。
- **从旧版升级**　关闭客户端，运行新版安装包，选择原安装目录。可从 0.2.0 直接升级。建议先备份程序旁的 `studio-config.json`、`studio-names.json`（如有）和整个 `%LOCALAPPDATA%\com.personal-design-studio.desktop\library` 文件夹。
- **校验下载**　将安装包和校验文件放在同一目录，在该目录打开 PowerShell 并运行以下命令。返回 `True` 表示匹配。

```powershell
$file = 'Personal-Design-Studio-0.2.4-Windows-x64-setup.exe'
$expected = ((Get-Content -Raw "$file.sha256").Trim() -split '\s+')[0]
(Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -eq $expected
```

## 从收藏到复用

1. **收集**　点击 **＋**，选择「代码」粘贴 HTML，或选择 HTML 文件、静态文件夹、ZIP。保存链接或图片会创建参考条目。要获得可运行的组件，可以在 Agent 页附上参考和制作要求。
2. **预览**　鼠标停在支持预览的卡片上约一秒即可播放。移开鼠标停止。开启系统的减少动态效果选项时，使用「试用」按钮。已下载的素材包可离线预览。
3. **复制**　打开集合详情，悬停或点击具体款式，再点「复制此样式」。要更换封面或导出素材包，打开卡片的 **…** 菜单。
4. **查找**　按 `Ctrl+K` 搜索名称、标签或技术栈。每次启动都先显示欢迎页，进入组件库时左栏默认展开。手动收起只在本次运行生效。

左栏收起后，悬停右上角箭头可临时展开八个分类，点击箭头可保持展开。选中分类、点击空白处或按 `Esc` 即可收起。鼠标贴近窗口左边缘时，左栏会临时出现，右上角分类同步隐藏。

## Agent 与离线编辑

在 Agent 页选择「添加组件」，或从已有素材的菜单进入「微调组件」。通过「编辑 HTML」可以离线预览自包含代码。调整色相、饱和度和亮度后，点击「应用微调」。切换历史版本时，滑块会恢复该版本的数值。

需要生成时，默认使用已安装并登录的 Codex CLI。也可在模型设置中选择本机 Ollama 或 OpenAI API。远端生成前请核对发送内容和额度提示。对照参考检查画面、交互和复制结果，确认后另存到组件库，原件保留。

## 可选的 Notion 导入与 GitHub 同步

本机素材和草稿保存在本地。增删素材、更换封面无需重新安装客户端。通过标题栏的云朵按钮管理导入和同步。

- **Notion**　用于导入旧目录。配置后首次导入需要网络，带有 GitHub 路径和完整提交 SHA 的条目可以下载对应版本的素材包。
- **GitHub**　默认只拉取。要上传，在「后台同步」中选择双向同步，再对目标素材选择「加入同步」。客户端启动后、重新联网时、每隔 15 分钟以及共享素材修改后会尝试同步。远端记录位于素材仓库默认分支的 `studio-library/v1/`。建议使用私有素材仓库。

将 [配置模板](./studio-config.example.json) 复制为 `studio-config.json`，安装版放在程序旁，开发版可放在项目根目录。把示例值替换为你的数据源 ID 和素材仓库名。只使用 GitHub 时，删除 `notionDataSourceId` 字段。环境变量 `STUDIO_NOTION_DATA_SOURCE_ID` 和 `STUDIO_ASSETS_REPOSITORY` 可分别覆盖以下两项。

```json
{
  "notionDataSourceId": "00000000-0000-0000-0000-000000000000",
  "assetsRepository": "your-org/your-design-assets"
}
```

在 Windows 凭据管理器中按需添加普通凭据，用户名可填 `studio`。请勿将令牌、个人配置或素材库提交到客户端仓库。

| 凭据目标 | 所需权限 |
| --- | --- |
| `PersonalDesignStudio.Notion` | 可读取该数据源的 Notion 集成令牌 |
| `PersonalDesignStudio.GitHub` | 仅授权目标素材仓库。拉取需要 Contents 只读，双向同步需要读写 |
| `PersonalDesignStudio.OpenAI` | 使用 OpenAI API 时从模型设置保存密钥 |

## 从源码构建

应用基于 Tauri 2、Rust、React 19 和 TypeScript。[组件库](./src/features/gallery/Gallery.tsx)和 [Agent 页面](./src/features/gallery/AgentPage.tsx)共用本地素材库。

开发时使用 [项目指定的 Node.js 版本](./.node-version)、pnpm 10.28.0、Rust 的 `x86_64-pc-windows-msvc` 工具链、MSVC C++ 构建工具和 Windows SDK。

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

开发时运行 `pnpm tauri dev`。构建前端后再运行浏览器测试。Windows 桌面验收会收起左栏并重启客户端，检查新进程是否默认展开。[查看 Windows CI](https://github.com/glyahh/personal-design-studio/actions/workflows/windows-p0.yml)

## 旧目录和素材包格式

以下约定适用于维护 Notion 数据源或手工制作素材包的用户。日常使用 **＋** 导入自包含 HTML 时，客户端会生成清单。

### Notion 数据库字段规范

| 字段名 | 类型 | 是否必填 | 说明 |
| --- | --- | --- | --- |
| `名称` | Title | 必填 | 素材展示名称 |
| `类型` | Select | 建议 | `动效`、`组件`、`页面`、`设计系统`、`视觉特效`、`外部资源库` |
| `状态` | Select | 建议 | `已验证`、`待核验`、`源码可获取`、`仅参考`、`待整理`、`淘汰` |
| `GitHub 资产路径` | Rich text | 预览必填 | `assets/<slug>`（仅限 `a-z`、`0-9`、`-`，最长 80 字符） |
| `GitHub 提交 SHA` | Rich text | 预览必填 | 完整 40 位 Git Commit SHA |
| `技术栈` | Multi-select | 选填 | 如 `React`、`Motion`、`Tailwind`、`WebGL` |
| `标签` | Multi-select | 选填 | 可用于搜索，不增加左栏分类 |
| `授权` | Rich text | 选填 | 开源协议说明（如 `MIT`） |
| `原始链接` | URL | 选填 | 上游出处或灵感来源链接 |
| `个人评分` | Number | 选填 | 个人评分（支持排序） |
| `收藏` | Checkbox | 选填 | 收藏标记 |

标记为「淘汰」的条目会跳过导入。「仅参考」和「外部资源库」条目不会播放代码预览。

### 离线素材包

普通静态文件夹或 ZIP 应在根目录放置 `index.html` 和全部本地依赖。使用 Notion 引用的 GitHub 素材包时，目录结构如下。

```text
assets/<slug>/
├── manifest.json
├── cover.webp          # 可选
├── src/variants/       # 集合的可复制片段
└── preview/
    ├── index.html
    └── main.css        # 如有样式表
```

以下最小示例假定 `preview/index.html` 的内容恰好是 `<button>Save</button>`，以 UTF-8 保存，不含 BOM 或末尾换行。文件内容变化后，要重新计算字节数和 SHA-256。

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

集合可以在清单中增加 `variants`。每一款都需要唯一的 `id`、名称 `label`、独立的 HTML 入口 `entry` 和可复制的 `snippet`。入口必须出现在 `files` 中，片段路径为 `src/variants/<id>.html`，并附带 `bytes` 和 `sha256`。单款片段最大 256 KiB，清单列出的预览文件合计最大 128 MiB。详见[清单校验规则](./src-tauri/src/preview_manifest.rs)。

### 数据流与预览隔离

```mermaid
flowchart LR
  N[Notion] -->|导入| L[本地素材库]
  G[GitHub] <--> L
  L --> C[组件库]
  C --> P[离线预览]
  A[Agent] --> D[草稿]
  D -->|确认后另存| L
```

[本地库](./src-tauri/src/library.rs)用 SQLite 保存目录，按内容哈希存放素材包。[预览服务](./src-tauri/src/asset_preview.rs)校验清单、字节数和哈希，使用本机回环地址向隔离的预览框提供文件。预览不应依赖外部 CDN。导入、[后台同步](./src-tauri/src/github_sync.rs)和[模型请求](./src-tauri/src/authoring.rs)各自处理所需的网络访问。

客户端按 [MIT 许可](./LICENSE) 发布。导入的素材沿用各自的授权条款。
