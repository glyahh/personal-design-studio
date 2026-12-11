# Personal Design Studio

以下九条是产品约定。新增功能沿用已有约定。只有用户明确修改某条约定时，才同步更新该条、实现和检查。旧测试如果与新要求冲突，先用新要求在旧版复现问题，再修复实现。不要通过预先点击、清空旧设置或删除断言让测试通过。

| 规则 | 用户可见的行为 | 实现与验收 |
| --- | --- | --- |
| 1. 启动 | 每次正常启动先显示动态欢迎页。进入组件库时左栏默认展开。手动收起仅对本次运行有效，切换 Agent 或欢迎页时不重置。 | `useNavigation` 在本次运行内管理状态。禁止把收起状态存入偏好或素材库。旧 `pinned=false` 保留但不读取。`gallery.spec.ts` 的 `fresh launch`、`sidebar collapse`、Rust 的 `legacy_pinned_setting_is_ignored_on_reopen` 和 `desktop.e2e.mjs` 的收起后重启检查。 |
| 2. 导航 | 左栏固定或贴边展开时隐藏右上箭头和分类。收起后只露箭头，悬停临时展开，点击保持，选择、再次点击、外点或 Esc 收起。两处八类的顺序、数量和选中项一致。标签只用于搜索。 | 共用 `categories`、`categoryRows` 和 `nav.open`。`gallery.spec.ts` 的 `category navigation swaps`、`category arrow`、`tagged assets` 检查互斥、悬停、计数和布局。 |
| 3. 视觉 | 沿用瑞士风格、暖白底、炭黑字、砖红强调色和现有控件。标题栏只保留操作和拖动区，欢迎页保留产品标题。不得自行引入装饰或新主题。 | 使用 `src/studio.css` 的共享变量，素材样式限于隔离预览。`gallery.spec.ts` 检查欢迎页实际配色和 `titlebar omits branding`。排版、留白和风格一致性对照用户确认的画面复核。 |
| 4. 文案 | 优先图形暗示和按需展开，不放常驻教程、功能说明或提示小字。保留操作名称、必要的状态、错误与确认。文本框无拖柄或鼠标点击整圈描边，键盘焦点可见。 | `studio.spec.ts` 的 `text controls` 和 `settings show controls` 检查点击、Tab 和设置面板。新文案由界面评审核对。 |
| 5. 素材 | 只收录用户指定、主动导入或授权同步的内容。空库不填示例。集合内每款都能单独预览和复制。 | `studio.spec.ts` 的 `only explicit approval` 验证空库与入库确认。`gallery.spec.ts` 的 `hovering a collection style` 逐款核对预览和剪贴板。测试素材仅用隔离数据。 |
| 6. 预览 | 本机已有素材不等待网络。普通模式悬停自动预览，移出停止。减少动态效果时保留手动预览。 | `gallery.spec.ts` 的 `local tickets` 在同步未返回时验证本地渲染，另测取消和减少动态效果。Rust 的 `offline_reopen_preview_stale_edit_and_delete` 检查离线重开。 |
| 7. Agent | 独立页面负责添加和微调。参照原图或关键帧核对效果，确认后另存，保留原件。已应用参数和历史版本一致，重复应用不叠加。 | `studio.spec.ts` 检查外发确认、取消、入库和 `applied tone`；`gallery.spec.ts` 验证独立页面和旧草稿保护。还原度须对照原始参考和实际交互人工验收。 |
| 8. 数据 | 本地优先，GitHub 后台同步，Notion 导入失败不阻塞本地使用。升级保留配置、素材、草稿和废纸篓。 | Rust 的 `test_server_publishes_only_shared_records_and_honors_conflicts` 与本地重开测试。升级前备份，`install-checked.ps1` 在首次启动前比对配置、数据库和素材包哈希，启动后复核内容。 |
| 9. 交付 | 先验收候选版本，再覆盖安装并正常启动复验。每次纠错都补能复现该问题的检查。 | `tests/verify-local-windows.ps1` 在安装前运行候选程序，安装后核对主程序哈希、快捷方式和桌面行为。失败先处理，禁止跳过。 |

本地和 Windows CI 使用相同的 `pnpm build`、`pnpm test:browser` 和 `cargo test --manifest-path src-tauri/Cargo.toml --locked --release --target x86_64-pc-windows-msvc`。浏览器测试使用刚构建的文件，不能在运行期间重写 `dist`。桌面验收运行 `node tests/desktop.e2e.mjs <应用路径> <Edge驱动路径>`。
