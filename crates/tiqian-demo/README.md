# Tiqian 桌面演示程序

桌面演示程序用于展示 tiqian 的排版能力与编辑接入方式。

## 运行

```shell
cargo run -p tiqian-demo
```

窗口启动后默认进入 **RichDocument 编辑模式**，显示完整富文本排版样张；点击可编辑段落进入该段落的编辑状态。

### 行尾省略样张

```shell
cargo run -p tiqian-demo --release -- --ellipsis
```

此参数只替换富文本文档。窗口内依次展示单行省略、两行摘要、混排标记继承字号和颜色、负偏移越界、给「展开」预留空间。红线标出版心右边界，浅绿色区域表示预留的 60 个逻辑像素。样张只展示预留效果，不提供展开操作。

拖动窗口边缘可观察截断位置变化。点击省略标记时，光标应落在可见正文末尾；拖选时，标记和预留区不应高亮。按 `F1` 切换纯文本模式，再按一次返回样张。

## 两种参考模式

### 1. PlainEditor 参考模式

按 `F1` 切换到纯文本输入演示。该模式直接使用核心 `tiqian::editing::PlainEditor`：

- `PlainEditor` 管理文本缓冲、样式、宽度、选区和 IME preedit；
- `editor.layout(&mut engine)` 返回只读 `EditorLayout`，渲染使用 `result()`；
- 选区、光标和 IME 候选区来自 `EditorLayout` 的几何查询；
- 文本编辑、删除、选择、复制粘贴与 IME 事件映射到 `PlainEditor` 方法。

### 2. RichDocument 编辑模式

富文本样张由 demo 级文档模型驱动，不使用 `PlainEditor`：

- `rich_document.rs`：持久文档模型（`DemoRichDocument` / `DemoRichParagraph` / `DemoStyleRun` / `DemoAnnotation`）与到 `LayoutInput` 的投影；
- `rich_editor.rs`：active block、`Selection`、编辑命令、页面布局缓存与 IME preedit overlay；
- `renderer.rs`：通用的 Vello 绘制；
- `app.rs`：窗口、事件路由与模式切换。

核心交互仍由 tiqian 提供：`LayoutInteractionIndex`、`Cursor`、`Selection` 与 `Selection::refresh`。富文本编辑器只在调用方维护文档与范围语义，每次投影生成 `LayoutInput`，由外部 `ParagraphLayoutEngine` 完成排版。

## 可编辑范围

- 可编辑：`Paragraph`、`NarrowParagraph`、`ListItem.body`；
- 不可编辑：`ListItem.marker`、`Section`；
- 同一时刻只有一个 active block；
- Enter 在当前段落内插入换行，不拆分或合并 block；
- 不支持跨 block 选择、undo/redo、样式命令编辑与富文本粘贴解析；
- 粘贴按纯文本插入；ruby 与装饰等标注属于文档范围数据，编辑文字时保留并随范围调整，不会自动删除。

## 交互

| 输入 | 行为 |
| --- | --- |
| 点击段落 | 进入/切换 active block 与光标位置 |
| 拖动 | 扩展选区 |
| 双击 | 选词 |
| 三击 | 选逻辑行 |
| Shift + 点击 | 从原选区扩展 |
| 方向键 / Shift+方向键 | 移动 / 扩展光标 |
| Ctrl/Cmd + 左右 | 按词移动 |
| Home / End | 行首 / 行尾 |
| Ctrl/Cmd + Home / End | 块首 / 块尾 |
| Backspace / Delete | 删除字素 |
| Ctrl/Cmd + Backspace / Delete | 按词删除 |
| Enter | 插入换行 |
| Ctrl/Cmd + A | 选中当前 block |
| Ctrl/Cmd + C / X / V | 复制 / 剪切 / 纯文本粘贴 |
| 鼠标滚轮 | 滚动页面并保持光标可见 |
| `F1` | 切换 RichDocument / PlainEditor 模式 |
| `Esc` | 取消编辑焦点或清除 IME preedit |

## 基准兼容

`sample::build_document_demo(width, scale)` 保留为兼容封装，内部由持久文档模型投影生成，保证
`tiqian-bench` 使用的样张 workload 保持一致（47 次布局、82 行、1890 clusters、2579 glyphs）。
