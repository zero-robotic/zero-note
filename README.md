# Zero Note

基于 Rust 和 ZUI 的 Markdown 桌面编辑器。

## 编辑方式

- 左侧树状目录切换本地 Markdown 文档，拖动分隔条调整目录宽度。
- 右侧默认渲染 Markdown。点击文字所在块，该块原地显示可编辑源码，光标映射到相应源码位置；无输入框背景和边框，高度仅随实际源码行数变化。
- 点击另一块时，上一块恢复渲染。`Escape` 收起源码；`Tab` / `Shift+Tab` 切换焦点。
- 支持标题、段落、粗体、斜体、删除线、行内代码、代码块、有序/无序列表、引用和链接样式。
- 支持 Markdown 图片：本地路径、`file://` 地址及 HTTP/HTTPS 地址；后台加载、按宽度等比缩小，点击图片编辑源码。
- 支持中文输入、系统纯文本剪贴板以及块内撤销/重做。文档切换保留本次会话中的内容和编辑草稿。

当前采用按块编辑：列表和代码块各作为一个编辑单元。块间分隔换行保留在原文中，不占用源码输入区的空白行。编辑期间新增的段落仍属于当前单元，避免重新分块打断输入或丢失历史。尚不支持跨块选区、全文统一撤销、列表自动续项、表格布局；HTML 显示源码。链接点击用于编辑，不打开浏览器。

## 打开与保存

主界面仅保留目录树、分割条和编辑器，两侧区域随窗口大小伸缩。编辑区顶部显示文件名和未保存标记，标题与正文水平居中，最大宽度为 860 逻辑像素；窄窗口下保留两侧各 16 像素边距。未打开文档时显示欢迎页和快捷键提示。启动后按 `Cmd/Ctrl+Shift+O` 打开文件夹，左侧展示真实目录层级，再点击 `.md` / `.markdown` 文件进行编辑。也可以按 `Cmd/Ctrl+O`直接选文档，它所在的目录会成为工作区。同一工作区内切换文档会保留编辑草稿。

- `Cmd/Ctrl+O`：打开文件；`Cmd/Ctrl+Shift+O`：打开文件夹。
- 按 `Cmd/Ctrl+S` 写入当前文档。
- 切换工作区或关闭窗口时，可以保存全部、放弃更改或取消。
- 保存通过同目录临时文件替换原文件，并检查磁盘版本；遇到外部修改时拒绝覆盖，保留内存中的修改。

工作区默认不显示隐藏项、符号链接和 `.assets` 图片目录。目录树在打开工作区时扫描，文档按需读取；暂未提供目录实时刷新、新建、移动、重命名和自动保存。可以先在本地创建文件，再重新打开工作区。只支持 UTF-8 Markdown，单篇不超过 8 MB。

## 图片

按 `Cmd/Ctrl+Shift+I` 选择本地图片，会复制到文档同级的 `<文档名>.assets` 目录，并在文末追加相对路径引用；原图片不移动，同名导入不覆盖。随后保存 Markdown 文档即可。

```text
笔记/
├── 项目计划.md
└── 项目计划.assets/
    └── image-a1b2c3.png
```

```markdown
![架构图](项目计划.assets/image-a1b2c3.png)
```

搬迁时将文档及其 `.assets` 目录一起带走。放弃文档修改不会删除已经导入的图片；目前不自动清理资源。

```markdown
![本地图片](images/photo.png)
![带空格的路径](<images/my photo.jpg>)
![网络图片](https://example.com/photo.webp)
```

支持 PNG、JPEG、GIF、WebP、BMP；动图显示静态首帧。相对路径以当前 Markdown 文件所在目录为基准，也可使用绝对路径。图片保持比例，宽度不超过编辑区域，不放大小图。图片加载失败时显示描述和失败提示，仍可点击修改地址；修改后按 `Escape` 或点击其他段落显示图片。

已加载结果在当前文档会话中缓存。单个文件限制 16 MB，解码尺寸每边不超过 4096 像素，RGBA 数据不超过 16 MB；网络请求超时为 15 秒。不支持 SVG、data URL、粘贴或拖入图片。

## 运行

需要 Rust 1.95+。Cargo 直接从 [ZUI GitHub 仓库](https://github.com/zero-robotic/zero-ui) 获取依赖，具体提交由 `Cargo.lock` 锁定；首次构建需要联网。中文显示使用系统字体。

```sh
cargo run --locked
```

可以在启动时打开目录或 Markdown 文件：

```sh
cargo run --locked -- --open "/路径/我的笔记"
cargo run --locked -- cpu --open "/路径/我的笔记/项目计划.md"
```

默认使用 GPU，也可选择 CPU 软件渲染：

```sh
cargo run --locked -- cpu
```

只编译 CPU 后端：

```sh
cargo run --locked --no-default-features --features cpu -- cpu
```

## 配色主题

配色集中在 `src/theme.rs`，不读取配置文件或环境变量。默认使用 `AppTheme::dark()`，另提供 `AppTheme::light()`；滚动条使用 ZUI 默认样式，不参与主题设置。

后续配置页面可修改主题对象，再调用 `NoteApp::set_theme(theme)`，将返回的 `ViewAction` 交给应用更新流程即可重建视图。主题更新保留文档内容、编辑草稿和撤销记录。

```rust
let mut theme = AppTheme::light();
theme.ui.set_color(ColorRole::Background, Color::rgb(245, 245, 245));
theme.markdown.link = Color::rgb(0, 92, 184);
let action = app.set_theme(theme);
```

- `ui`：ZUI 语义配色（面板、文字、强调色、分割条等），通过 `set_color` 修改。
- `markdown`：链接、引用、代码块背景、行内代码背景和文字颜色。
- `selection`、`selection_text`、`caret`：选区背景、目录选中文字、编辑光标颜色。预设中有默认值，之后可独立修改。

## 实现

- `src/editor/markdown.rs`：使用 pulldown-cmark 解析 Markdown，生成富文本样式及显示位置到源码位置的映射；保留原始源码，不通过序列化重写。
- `src/editor/block.rs`：持久化块控件。失焦时使用 ZUI 富文本排版，聚焦时通过公开 Widget 接口委托 ZUI TextInput 处理源码编辑、IME、选区、剪贴板和历史。
- `src/editor/images.rs`：后台图片加载、解码及文档级缓存。
- `src/editor/mod.rs`：文档块、编辑草稿及滚动视图。
- `src/theme.rs`：主题对象、深浅色预设和控件样式适配。
- `src/workspace.rs`：工作区扫描、文档会话、冲突检查、原子保存及图片导入。
- `src/main.rs`：文件选择、未保存确认、快捷键及窗口装配。

## 验证

```sh
cargo test --locked --no-default-features --features cpu
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all --check
```

交互和离屏渲染测试需要系统字体，覆盖源码保真、嵌套样式、中文点击映射、块切换、IME 确认回写及撤销，以及图片加载、渲染、缩放和源码切换。自动化输入法事件不替代真实系统候选窗口验收。

可导出预览和源码编辑两种状态的 PNG（目录须已存在）：

```sh
ZERO_NOTE_PREVIEW_DIR=target cargo test --locked --no-default-features --features cpu full_window_layout_and_cpu_render
```
