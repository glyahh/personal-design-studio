# Personal Design Studio

在 Windows 上收集前端组件和动效，离线预览，复制需要的样式和代码。

**[下载 v0.3.7 · Windows x64](https://github.com/glyahh/personal-design-studio/releases/download/v0.3.7/Personal-Design-Studio-0.3.7-Windows-x64-setup.exe)**　[更新说明](https://github.com/glyahh/personal-design-studio/releases/tag/v0.3.7)　[SHA-256](https://github.com/glyahh/personal-design-studio/releases/download/v0.3.7/Personal-Design-Studio-0.3.7-Windows-x64-setup.exe.sha256)

适用于 Windows 10 / 11 x64，需要 Microsoft Edge WebView2 Runtime。本地使用无需注册云端账号。

## 第一次使用

1. **收集**。点击「进入」，在组件库底部点「＋」。选择「代码」粘贴 HTML，或导入文件、文件夹和 ZIP。也可以保存参考链接和图片。
2. **查找与预览**。按 `Ctrl+K` 搜索名称、标签或技术。鼠标停在卡片上约一秒即可预览，移开后停止。开启减少动态效果时可以点击「试用」。
3. **复用**。点击卡片上的「复制」。如果素材包含多种样式，先选中需要的那一款，再点「复制此样式」。
4. **微调**。在 Agent 中选择「微调组件」，调整色相、饱和度和亮度。确认后另存为新组件，保留原件。

## 可选同步

点击标题栏的云朵，打开「云端同步」。选择一个目标，核对上传、下载和冲突数量后再确认。新安装默认关闭同步。

| 目标 | 连接方式 |
| --- | --- |
| 自定义文件夹 | 选择一个独立的父目录。应用在其中创建 `Personal Design Studio` 子目录。跨设备传输由你使用的网盘或文件同步工具负责。 |
| OneDrive | 使用 Microsoft Entra 桌面应用的客户端 ID 登录。已配置时可留空。 |
| Notion | 将目标页面共享给内部集成，填写页面链接或 ID，使用本机集成或手动填写集成密钥。 |
| GitHub | 填写私有素材仓库的 `所有者/仓库名` 和个人访问令牌。建议只授权该仓库的 Contents 读写权限。 |

同步会传输已保存的素材包、源码和封面。请先确认所选位置适合保存这些内容。同步面板可展开查看每项素材的状态。

## 升级与校验

关闭客户端，备份 `%LOCALAPPDATA%\com.personal-design-studio.desktop\library`，以及安装目录中已有的 `studio-config.json` 和 `studio-names.json`。运行新版安装包，选择原安装目录。

曾用 GitHub 设备授权的用户需要改用个人访问令牌重新连接。旧版「从 Notion 导入」入口已移除，Notion 同步仍然可用。

安装包未做 Windows 代码签名。把安装包和校验文件下载到同一目录，在该目录打开 PowerShell，运行以下命令。返回 `True` 表示文件与发布版本一致。

```powershell
$file = 'Personal-Design-Studio-0.3.7-Windows-x64-setup.exe'
$expected = ((Get-Content -LiteralPath "$file.sha256" -Raw).Trim() -split '\s+')[0]
(Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -eq $expected
```

## 从源码构建

普通用户直接下载安装包即可。开发需要 Node.js 24.13.0、pnpm 10.28.0、Rust MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。在源码根目录运行以下命令。

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
```

生成安装包时，运行 `pnpm tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked`。默认输出目录为 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis`。

[MIT 许可](LICENSE) · [所有版本](https://github.com/glyahh/personal-design-studio/releases)
