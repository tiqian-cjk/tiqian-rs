# 可编辑富文本 Demo 设计基线

> 状态：已完成
>
> 日期：2026-12-20
>
> 关联任务：[editable-demo-tasks.md](editable-demo-tasks.md)

本文档保存桌面 demo 可编辑化改造的设计、交互规则与实现边界，后续上下文丢失时以本文档为入口。
实现过程中如改变设计，先更新本文档再改代码。本文档与上游同步无关，不更新 `docs/tracking*`。

## 1. 背景与目标

`crates/tiqian-demo` 当前展示富文本排版样张（标题、列表、段落样式、ruby、着重号、示亡号、
专名号、书名号、颜色、背景、下划线、删除线、行内代码、多语言文本等），但内容不可编辑。核心编辑层
`PlainEditor` 是纯文本模型，不能承载现有富文本样张。

目标：

1. 在不牺牲当前富文本排版展示效果的前提下，让 demo 支持交互式编辑；
2. 按 parley 实践展示两条不同的参考路径：
   - 纯文本输入使用核心 `PlainEditor`；
   - 富文本编辑由 demo 自建文档模型，并复用核心布局、`LayoutInteractionIndex`、`Cursor` / `Selection`
     与 `LayoutInput` 投影；
3. demo 代码本身可作为外部调用方的参考实现，明确哪些属于 tiqian 核心、哪些属于调用方；
4. 初始样张的排版工作量与视觉结果保持不变，确保 `tiqian-bench` 的 benchmark workload 不变。

## 2. 已确认的范围与约束

### 包含

- `PlainEditor` 参考输入区；
- 富文本块内编辑演示（active block 编辑模式）；
- 现有样张的语义文档模型化与到 `LayoutInput` 的投影；
- 光标、选区、鼠标选择、键盘移动、删除、换行、纯文本粘贴、复制/剪切；
- 富文本块 IME preedit overlay；
- 核心 `Selection::refresh(result, index)` 小能力；
- 参考文档、单元测试与基准 workload 不变验证。

### 明确不做

- 跨 block 选择/删除、block 合并或拆分、列表重新编号；
- 富文本粘贴解析、样式编辑命令（加粗/改色等按钮）、ruby 编辑命令；
- 自动删除或自动改写任何样式/标注数据（用户输入内容或删除文本除外）；
- 撤销/重做；
- 核心 `PlainEditor` 支持富文本；
- 平台事件解释、窗口控件系统等抽象封装。

## 3. 已确认的交互与产品决策

### D1. 两种模式

- **RichDocument 编辑模式（默认）**：完整保留当前样张外观；启动时没有 active block，初始视觉与当前
  只读样张一致。点击可编辑 block 进入该 block 编辑状态，显示光标/选区。
- **PlainEditor 参考模式**：展示核心 `PlainEditor` 的纯文本输入、选区、光标、IME、复制粘贴、绘制与
  `Generation`。
- `F1` 在两种模式之间切换，窗口标题显示当前模式。
- `Esc` 清除当前 block 的编辑焦点（隐藏光标与选区）；PlainEditor 模式可按需折叠选区。
- 可选待定：`Ctrl+R` 重置初始样张；如需实现，重置文档模型并清除焦点。

### D2. 富文本编辑范围

- 可编辑 block：`Paragraph`、`NarrowParagraph`、`ListItem.body`；
- 不可编辑：`ListItem.marker`、`Section`；
- 同一时刻只有一个 active block；
- Enter 在当前 block 内插入 `\n`，不新建 block，不改变 block 的 `ParagraphStyle`；
- 点击其他可编辑 block 切换焦点；跨 block 行为不做。

### D3. 样式与标注不做自动删除

- 富文本样式与标注属于用户文档数据，编辑操作只做范围平移、拆分、合并或保留；
- **禁止**因为用户修改了 base 文本就主动移除 ruby/装饰等标注；
- 只有 base 范围因删除而变为空时，相应范围数据随范围消失；这是范围为空的结果；
- 用户无法在 demo 中“加回来”的样式数据，更不能被 demo 自动丢掉。

### D4. 文档模型与投影

- 使用持久、与窗口宽高/缩放无关的 demo 级文档模型；
- 窗口 resize / scale 变化只重新投影与布局，不丢失编辑内容；
- 文档模型投影到 `LayoutInput`，复用现有 `ParagraphBuilder` / scope 行为，保证初始样张布局不变；
- 保留 `sample::build_document_demo(width, scale)` 兼容入口，确保 `tiqian-bench` 使用的样张工作量不变。

### D5. 核心扩展

- 为核心 `Selection` 增加公开 `refresh(result, index)`，用于布局或文本变化后约束选区；
- demo 不复制核心的选区规范化逻辑。

## 4. 文档模型设计

### 4.1 块结构

```rust
pub struct DemoRichDocument {
    pub blocks: Vec<DemoRichBlock>,
}

pub enum DemoRichBlock {
    Paragraph(DemoRichParagraph),
    NarrowParagraph {
        paragraph: DemoRichParagraph,
        max_width_ems: f32,
    },
    ListItem {
        marker: String,
        body: DemoRichParagraph,
    },
    Section {
        height_ems: f32,
    },
}
```

- `Section` 与列表 marker 的尺寸/文本保持逻辑单位，投影时按 `physical_scale` 换算；
- `ListItem` 的 marker 仍沿用现有逻辑：先用无宽度限制测 marker 宽度得到 gutter，再在 gutter 内
  布局 marker，body 在剩余宽度内布局；
- `NarrowParagraph` 宽度为 `max_width_ems * 投影字号`，保持当前样张行为。

### 4.2 段落数据

```rust
pub struct DemoRichParagraph {
    pub base_text_style: TextStyle,
    pub paragraph_style: ParagraphStyle,
    pub text: String,
    /// 非重叠、按范围起点排序的字符样式分段；未覆盖部分使用 base_text_style。
    pub style_runs: Vec<DemoStyleRun>,
    /// 独立范围标注，允许各自维护范围；按范围起点排序。
    pub annotations: Vec<DemoAnnotation>,
}

pub struct DemoStyleRun {
    pub range: TextRange,
    pub style: DemoStyle,
}

pub struct DemoStyle {
    pub text_style: Option<DemoTextStyle>, // 字体族/字号/字重/斜体等
    pub foreground: Option<i32>,
    pub background: Option<DemoBackground>,
    pub underline: Option<DemoLineStyle>,
    pub line_through: Option<DemoLineStyle>,
    pub inline_code: bool,
}

pub struct DemoAnnotation {
    pub range: TextRange,
    pub kind: DemoAnnotationKind,
}

pub enum DemoAnnotationKind {
    Ruby { kind: RubyKind, text: String },
    Emphasis,
    Mourning,
    ProperNoun,
    BookTitle,
}
```

说明：

- `range` 全部使用 tiqian 的 `ScalarOffset` / `TextRange`（R0001），不使用 byte/UTF-16 坐标；
- 字符串样式属性使用逻辑单位或语义值（如 `DemoTextStyle` 内字号逻辑 em、字体族），投影时乘以
  `physical_scale` 并按需生成 `RichTextPaint`、虚线下划线 pattern、背景 padding 等；
- ruby/装饰不放进 `DemoStyleRun`，避免 run 拆分时复制或分裂标注；`DemoAnnotation` 只保存一份
  ruby 文本；
- 初始样张中组合使用的样式（如颜色 + 斜体 + 字号字重、背景 + text paint、inline code 等）需在
  `DemoStyle` / `DemoAnnotation` 中完整表达，直到初始样张投影与原样张一致。

### 4.3 编辑范围变换

所有编辑统一走范围替换操作（scalar range）：

1. 在 `text` 中执行范围替换；
2. 对每个 `DemoStyleRun` 和 `DemoAnnotation` 做范围映射：
   - 与替换范围完全无关：保留；
   - 完全位于替换范围内：删除；
   - 与替换范围相交：裁剪；
   - 包含替换范围且插入文本位于范围内：扩张/收缩；
   - 插入发生在范围边界：按 D5 样式继承规则确定是否扩张；
3. 删除所有空范围；
4. 合并相邻且 `DemoStyle` 相同的 style run，避免碎片；
5. 标注范围不为空时保留，不因内容修改主动删除。

### 4.4 插入样式继承规则

- 折叠光标处插入：继承光标前一个字符对应的 style run 与 annotations；光标在段落开头时继承后一个
  字符；空段落使用 `base_text_style`；
- 有选区时插入：新文本继承选区起点处的 style run 与 annotations；
- 同一位置的样式继承规则对 `DemoStyleRun` 和 `DemoAnnotation` 同时生效；
- 删除/退格/按词删除使用核心纯文本交互单元边界（`TextInteractionIndex`），删除后选区刷新到
  有效交互边界。

### 4.5 投影到 `LayoutInput`

建议提供：

```rust
pub fn project_block(
    block: &DemoRichBlock,
    physical_content_width: f32,
    physical_scale: f32,
) -> DemoBlockInput;
```

- 通过 `ParagraphBuilder` 或其等价的 span/scope 组合，将 `base_text_style`、`style_runs`、
  `annotations` 按顺序写入 builder；
- 保持每个 run/annotation 的 source range 精确进入 `source_boundaries`（由 builder 维护或显式声明）；
- `NarrowParagraph` 使用 `max_width_ems * font_size`；`ListItem` 保持 marker 测量与 body 宽度逻辑；
- 初始样张经新模型投影后，布局结果、行数、cluster 数、glyph 数与当前实现保持一致；
- 保留 `sample::build_document_demo(width, scale)` 作为兼容封装，bench 继续使用相同 workload。

## 5. 富文本编辑交互设计

### 5.1 状态

- 全局编辑模式与 active block 索引；
- 每个可编辑 block 缓存：
  - 投影得到的 `LayoutResult` 与 `LayoutInteractionIndex`；
  - 当前 `Selection`；
  - 该 block 的文档 revision / 失效标记；
- Active block 还可能持有 IME preedit overlay 状态（见第 6 节）。

### 5.2 指针交互

- 点击可编辑 block：
  - 命中 active block 内位置：`Selection::from_point`；
  - 点击其他可编辑 block：切换 active block，并用该 block 的布局做 `Selection::from_point`；
  - 点击不可编辑区域（marker/Section/空白）：按实现阶段确认是忽略还是清除焦点（实现时记录）；
- 按住拖动：`extend_selection_to_point`；
- 双击：`Selection::word_from_point`；
- 三击：`Selection::hard_line_from_point`；
- Shift + 点击：`shift_click_extension`。

### 5.3 键盘与剪贴板

- 左右移动、按词移动（Ctrl/Command + 左右）、上下移动（保持 `h_pos`）、行首尾、块首尾；
- Shift 组合键扩展选区；
- Backspace / Delete、按词删除；
- Enter 插入 `\n`，不拆分 block；
- Ctrl/Command + A 选中当前 block 全部文本；
- Ctrl/Command + C 复制：`get_text_for_copy`；
- Ctrl/Command + X 剪切：复制后删除选区；
- Ctrl/Command + V 粘贴：替换选区，按纯文本插入并遵循 D5 继承规则，不解析富文本；
- `F1` 切换 PlainEditor 参考模式；`Esc` 清除 active block 焦点。

### 5.4 渲染

- 沿用现有 `DemoRenderer` 绘制富文本背景、正文、富文本线条、装饰与注记；
- 在正文绘制前绘制选区高亮矩形（来自 `Selection::geometry`）；
- 在正文/装饰之后绘制光标（来自 `Cursor::geometry(width)`，宽度按 `physical_scale`）；
- 光标显示受 active block 与 IME preedit `cursor=None` 控制；
- 无 active block 时完全不绘制选区/光标，视觉与当前只读样张一致。

### 5.5 布局缓存与滚动

- 页级缓存键保持 `(physical_content_width, scale_factor)`；resize/scale 变化时全量重排；
- 每个 block 保存自己的布局结果、replay index、paint overhang、revision；
- 编辑只使当前 block 失效，重排该 block 后重新计算页面 block y 坐标、页面高度与 overhang；
- 鼠标/键盘移动或编辑后，若光标超出视口，调整 `scroll_y` 保证可见；
- 不在每次按键时重排整页（除 resize/scale 外）。

## 6. IME Preedit Overlay

富文本编辑不修改文档 run 保存临时 preedit，采用 **overlay 投影**：

1. 文档模型只保存已提交文本与样式/标注；
2. 组合期间，在投影副本中把 preedit 临时插入当前选区位置，使用插入位置继承的样式；
3. 投影 `LayoutInput` 为 preedit 范围加入 `LayoutInput::rich_text` 下划线 layer 与 compose
   source boundaries；
4. 组合期间禁用手动编辑、移动与鼠标选择（只接受 preedit 更新/提交/取消）；
5. `Ime::Preedit(text, cursor)`：
   - 文本为空：清除 overlay；
   - 否则更新 overlay 文本，并把选区放在 preedit 内的平台 byte offset 对应 scalar 位置；
   - `cursor = None` 时隐藏光标；
6. `Ime::Commit(text)`：将 `text` 通过普通替换选区操作提交到文档，在提交前后保持样式继承规则；
   清除 overlay；
7. `Ime::Disabled` 或 `Esc` 清除 overlay，不修改文档；
8. 根据 `ime_cursor_area` 更新窗口 IME 候选区（winit `set_ime_cursor_area`），并保证光标可见滚动。

文档文本自然不包含未提交 preedit，不需要在文档模型里维护 compose 范围。

## 7. PlainEditor 参考模式

- 独立视图/页面，使用核心 `PlainEditor`：
  - 初始化 `TextStyle`、`ParagraphStyle`、宽度（随窗口内容宽度变化）；
  - 使用 `editor.layout(&mut engine)` 获取只读 `EditorLayout`；
  - 从 `EditorLayout::result()` 复用 `DemoRenderer` 绘制（通过 `to_replay_index` 构造 replay
    index，或按现有 renderer 查询方式），绘制选区、光标、preedit 下划线；
  - `EditorLayout::cursor_geometry` / `selection_geometry` 绘制覆盖层；
  - `EditorLayout::ime_cursor_area` 更新 IME 候选区；
  - 键鼠事件映射到 `PlainEditor` 方法，IME 事件映射到 `set_compose` / `clear_compose` /
    `finish_compose`；
  - 使用 `generation()` 判断是否需要重绘；
  - 剪贴板复制/剪切/粘贴通过 `selected_text` / `insert_or_replace_selection` /
    `delete_selection` 完成。
- 该模式用于向外部展示“只需要纯文本输入时的最简正确接法”，不包含富文本样式逻辑。

## 8. 核心 `Selection::refresh`

在 `src/editing/selection.rs` 增加：

```rust
pub fn refresh(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self
```

行为：

- 将 anchor 与 focus 的 offset 限制到文本长度并吸附到交互边界（复用 `Cursor::from_offset`）；
- 保留原 affinity（有效范围内）与选区方向；
- `AnchorBase::Word` / `Line` 中保存的范围端 cursor 同步刷新；`h_pos` 保留；
- 不改变选择粒度；
- 编辑 / 布局变化后调用，避免调用方自行重复边界规范化逻辑。

实现时补充核心回归测试，并记录到对应迭代文档与必要 ADR/差异文档。

## 9. 模块拆分与参考价值

`crates/tiqian-demo/src/` 建议拆分：

- `sample.rs`：样张初始文档模型构造与 `project_block`；保留兼容入口；
- `rich_document.rs`：`DemoRichDocument` / `DemoRichParagraph` / 编辑范围变换与投影；
- `rich_editor.rs`：active block、Selection、IME overlay、事件命令、页面布局缓存；
- `plain_editor_demo.rs`：PlainEditor 模式的事件、布局与绘制；
- `renderer.rs`：公共 Vello 绘制；
- `app.rs`：窗口、事件路由、模式切换与帧调度。

并在 demo README 或主 README 增加参考说明：

- 纯文本输入框：使用 `PlainEditor`；
- 富文本编辑器：自建文档模型，投影 `LayoutInput`，复用 `Cursor` / `Selection` /
  `LayoutInteractionIndex`；
- 明确 demo 不包含跨 block 编辑、撤销重做、富文本粘贴/样式命令编辑；
- 事件映射表与坐标换算说明（winit physical pixels ↔ layout physical coordinates）；
- 说明初始样张 workload 与 bench 兼容入口。

## 10. 验证计划

1. **基准兼容**
   - `cargo test -p tiqian-demo` 通过；
   - `cargo run --release -p tiqian-bench --bin paragraph-layout-bench -- --widths 672 ...` 的
     workload 计数保持 `47 calls / 82 lines / 1890 clusters / 2579 glyphs`，分配与 timing 与改造前
     基线对比无明显回归。
2. **核心测试**
   - `Selection::refresh` 的方向、affinity、粒度、`h_pos` 与边界规范化测试；
   - 全量测试、no-std 测试、golden、feature off 测试矩阵。
3. **Demo 文档模型测试**
   - style run / annotation 范围变换：插入、删除、替换、跨 run 删除、空范围清理、相邻样式合并；
   - 光标前后继承、选区起点继承、段落开头/空段落继承；
   - ruby/装饰在编辑后保留且范围正确；只有 base 被完全删除时标注范围变空；
   - 初始文档投影的布局结果与当前样张一致。
4. **Demo 交互测试**
   - 指针/键盘命令到 `Selection` 与文档编辑的状态转换；
   - IME overlay 的 preedit 更新、提交、取消与选区表现；
   - PlainEditor 模式事件映射与 generation 重绘判断。
5. **人工验证**
   - 实际窗口运行：点击、拖动、双击、三击、键盘、IME、复制粘贴、resize、滚动跟随、F1 切换。

## 11. 实现时落定的细节

- 点击不可编辑区域（Section/marker/空白）清除 active block 焦点；
- 暂不提供 `Ctrl+R` 重置样张；
- 选区高亮使用半透明蓝色 `rgba(59,130,246,80)`，光标使用深色 `rgba(17,24,39,255)`、宽度
  `max(1.5 * physical_scale, 1.0)`，暂不闪烁；
- 模式与操作提示通过窗口标题显示；
- PlainEditor 参考模式支持多行内容与滚轮滚动，初始示例覆盖中文、英文、换行与常用输入提示；
- style run 合并使用逻辑单位的 `DemoStyle` 相等比较，不比较 `physical_scale` 浮点结果；
- 初始样张投影经 bench 验证保持 47 calls / 82 lines / 1890 clusters / 2579 glyphs，
  热/冷分配指标与改造前一致。
