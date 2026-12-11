# Personal Design Studio

Windows 桌面素材库，支持离线预览、复制组件和按需同步。

## 下载与使用

在本项目的 [Releases](https://github.com/glyahh/personal-design-studio/releases/latest) 页面下载 Windows x64 安装程序。使用 Windows 10 或 11，并安装 Microsoft Edge WebView2 Runtime。本地使用无需云端账号。

## 从源码构建

准备 Node.js 24、pnpm 10.28.0、Rust MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。在源码根目录运行以下命令。

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
```

如需生成安装程序，运行 `pnpm tauri build --target x86_64-pc-windows-msvc --bundles nsis -- --locked`。默认输出目录为 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis`。
