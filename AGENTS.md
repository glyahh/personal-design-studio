# Personal Design Studio

修改界面时沿用现有瑞士风格、色彩变量和控件。新素材的样式只作用于素材预览。界面保留名称、操作和状态，错误及外发确认在对应操作时出现。

| 用户可见的行为 | 实现与检查 |
| --- | --- |
| 普通启动打开欢迎页，搜索和八个分类都能进入组件库。 | `Gallery.tsx` 统一选择视图。`tests/gallery.spec.ts` 验证启动、搜索和直接访问。`tests/desktop.e2e.mjs` 从 Windows 欢迎页进入组件库。 |
| 左栏默认展开，保留用户主动收起的选择。素材标签只用于搜索，不增加导航项。 | 欢迎页和左栏共用 `categories`。`library.rs` 的 `navigation_starts_pinned_and_remembers_unpinning`、`tests/gallery.spec.ts` 的侧栏和标签测试。 |
| 左栏固定或贴边展开时隐藏右上箭头和分类。左栏收起后只显示箭头。悬停临时展开，点击保持展开，选择分类、再次点击、外点或 Esc 收起。 | 两处共用 `categoryRows`。只在 `!nav.open` 时挂载 `CategorySwitcher`，由它区分收起、悬停和点击三种状态。`tests/gallery.spec.ts` 的 `category navigation swaps` 和 `category arrow` 检查互斥、数量、选择、关闭和布局。 |
| 标题栏只保留控件和拖动区，产品大标题留在欢迎页。 | `tests/gallery.spec.ts` 的 `titlebar omits branding` 检查标题栏和欢迎页。 |
| 文本框无拖柄，鼠标点击不出现整圈描边，键盘操作保留焦点反馈。设置页不常驻使用教程。 | 共用 `src/studio.css`。`tests/studio.spec.ts` 验证鼠标、键盘、模型设置和同步面板。 |
| 应用微调后，数值、当前预览和历史版本一致。重复应用不叠加。 | `AgentPage.tsx` 的 `ToneControls` 从当前版本的 HTML 读取参数。`tests/studio.spec.ts` 比对滑块输出与实际滤镜，并验证重新打开、切换版本和恢复原色。 |

Windows 本地和 CI 都先运行 `pnpm build` 再运行 `pnpm test:browser`。Rust 检查运行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --release --target x86_64-pc-windows-msvc`。
