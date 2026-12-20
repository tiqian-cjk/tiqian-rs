# ADR R0014：PlainEditor 与 IME 组合输入

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 PlainEditor 与 IME](../iteration/2026-12-20-feat-plain-editor-ime.md)

## Context

阶段 2 已有 `Cursor`、`Selection` 与底层交互索引，但调用方仍需自己维护文本缓冲、布局缓存、
IME preedit 与重绘失效。需要一个与 parley `PlainEditor` 产品能力相当、但按 tiqian 架构设计的
纯文本编辑器：

- 引擎不归编辑器所有，由调用方持有并可被多个编辑器共享；
- 文本修改不依赖重排，字素/词删除不需要 `LayoutResult`；
- 交互方法需要最新布局时不引用过期结果；
- IME preedit 的坐标、排除显示、光标隐藏、候选区与下划线提示需要完整行为；
- 只依赖 `alloc`，不引入平台事件解释、剪贴板或无障碍。

## Decision

### 1. 状态与布局协调

- `PlainEditor` 持有文本缓冲、标量长度、`TextStyle`、`ParagraphStyle`、可选宽度、`Selection`、
  compose 区间、光标显示状态、缓存的 `LayoutResult` 与 `LayoutInteractionIndex`、布局待更新标记与
  `Generation`。
- 构造 `PlainEditor::new(text_style)` 不要求引擎；初始缓存为空文本布局。文本/样式/宽度修改只标记
  布局待更新并递增 `Generation`。
- `refresh_layout(&mut self, engine)` 在待更新时构建 `LayoutInput`（含 preedit 下划线与 source
  boundary），调用外部 `ParagraphLayoutEngine::layout` 并重建交互索引；布局已是最新时直接返回。
- `layout(&mut self, engine) -> EditorLayout<'_>` 刷新后返回只读视图；视图提供 `result`、
  `interaction_index`、`selection_geometry` / `selection_geometry_with`、`cursor_geometry(width)`
  （光标隐藏时返回 `None`）、`ime_cursor_area`、`text_for_copy`、`selected_text_for_copy`、`text`、
  `selected_text`。不引入 Driver 类型。
- 交互方法接收 `&mut ParagraphLayoutEngine`，内部刷新后执行选区操作，避免调用方读到过期布局。

### 2. 纯状态编辑与删除

- 文本修改、删除、IME 状态方法不接收引擎；标量范围通过 char 索引换算为 UTF-8 byte 范围后修改缓冲。
- 提供 `set_text`、`insert_or_replace_selection`、`delete_selection`、`delete`、`backdelete`、
  `delete_word`、`backdelete_word`、`collapse_selection`。
- 删除以 `TextInteractionIndex` 的原子 `unit_boundaries` 为步长；`TextInteractionIndex` 新增纯文本
  `next_word_offset` / `previous_word_offset`，与 `Cursor` 词移动共享同一算法。
- 插入/替换后的光标偏移与亲和性：替换文本以换行结束时使用 `Downstream`，否则使用 `Upstream`，
  文本首尾仍强制既有边界亲和性；文本修改统一递增 `Generation`。
- `Generation` 在内容、布局、样式/宽度、IME 状态与选区变化时更新；仅 `h_pos` 变化不更新。

### 3. IME 组合输入

- `set_compose(text, cursor)`：preedit 内 `cursor` 使用相对 preedit 文本的 byte offset（平台输入法
  约定），进入编辑器后换算为相对 scalar offset；替换既有 compose 或当前选区并写入缓冲。
- 编辑/删除与 compose 重叠时按替换映射更新 compose 区间；区间变为空区间时结束组合并恢复光标显示。
- `clear_compose` 移除 preedit 并折叠光标到组合起点；`finish_compose` 提交 preedit 文本并保留选区，
  仅因下划线段落变化标记布局待更新。
- `text()` 返回零分配分段视图 `SplitText`，排除 preedit；`raw_text()` 包含全部缓冲。
  `selected_text()` 在组合期间返回 `None`。
- `set_compose` 的 `cursor = None` 隐藏光标（`cursor_geometry` 返回 `None`）；`clear_compose` /
  `finish_compose` 恢复显示。
- preedit 默认通过 `LayoutInput::rich_text` 添加 `Underline` layer，并把 compose 端点加入
  `source_boundaries`；同时通过 `compose_range()` / `raw_compose()` 暴露区间。
- `ime_cursor_area` 绑定 preedit 或当前行选区，并按字号在水平方向留出上下文余量，受编辑器宽度约束。

## Consequences

- 调用方可以只提供 `ParagraphLayoutEngine`，即可完成缓冲编辑、键盘/鼠标选择、IME preedit、重绘失效
  与只读渲染几何查询。
- 编辑器不拥有引擎，多个编辑器或其它布局调用方可共享同一个引擎及其缓存。
- 纯文本修改与删除不需要重排；连续移动与拖拽在布局未变化时复用缓存交互索引，不重复构建。
- 新增 `PlainEditor`、`EditorLayout`、`Generation`、`SplitText` 公开类型；既有布局输出、字形与
  fixture golden 不变。
- 与 Kotlin 上游相比，Rust 在核心 crate 的 `editing` feature 内提供纯文本编辑器与 IME 状态层，上游
  没有对应核心模块；同步时保留该层，不将其与平台输入控件合并。差异记录在 `docs/key-differences.md`。
- 不包含平台事件解释、剪贴板、撤销重做、富文本编辑、多光标或无障碍。

## Alternatives considered

- **引入 `PlainEditorDriver` 拆分。** 否决：tiqian 只有一个外部引擎对象，交互方法显式接收引擎并返回
  只读视图已能保证布局最新，无需再引入临时包装层。
- **编辑器持有引擎或字体后端。** 否决：会阻止多个编辑器共享引擎缓存，并把字体资源生命周期绑进编辑器。
- **所有修改都立即重排。** 否决：纯文本编辑与删除应可在无引擎时使用，布局刷新应可合并到下一次交互或
  渲染读取。
- **预编辑下划线由调用方绘制。** 否决：parley 产品会自动给 preedit 下划线；tiqian 已可通过
  `LayoutInput::rich_text` 直接生成同一几何，同时仍暴露 compose 区间供自定义绘制。
- **使用 byte offset 作为编辑器公开坐标。** 否决：违反 R0001，所有公开偏移与区间保持 scalar。

## Verification

1. `PlainEditor` 测试覆盖文本视图、非折叠替换/删除、字素（组合字符/emoji ZWJ/CRLF）与词删除、
   IME preedit 插入/替换/提交/取消、组合区间随编辑移动、扩张或收缩为空、隐藏光标、IME 候选区、
   preedit 下划线、字节偏移换算、布局宽度与只读视图、交互方法刷新布局、`h_pos` 不递增
   `Generation`、复制投影。
2. `cargo test --all-targets` 通过；`layout_fixture_golden_test` 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std` 通过；
   `cargo test -p tiqian-tests --no-default-features --features no-std` 通过；
   `cargo check -p tiqian --no-default-features --features std` 在关闭 `editing` 时通过。
4. `git diff --check` 通过。
