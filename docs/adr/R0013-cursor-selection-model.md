# ADR R0013：纯文本光标与选区状态模型

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 Cursor 与 Selection](../iteration/2026-12-20-feat-cursor-selection.md)

## Context

阶段 1 已提供 `TextInteractionIndex` 与 `LayoutInteractionIndex` 作为交互查询底层。下一步需要提供与
parley 产品能力相当的光标与选区状态，但 tiqian 使用 Unicode scalar 坐标、限定横排 LTR，且不应把
RTL/bidi 或平台输入逻辑带入核心。

需要解决的具体问题：

- 软换行边界的同一 source offset 对应上一行行尾与下一行行首两个视觉位置；
- 显式换行前后的 offset 是不同位置，光标停在换行符之前或下一行行首；
- 光标移动与删除以 source 交互单元为步长，行内对象应作为整体单元；
- 按词移动跳过连续空白，并复用既有选词分类；
- 上下移动需保持水平位置 `h_pos`；
- 选区需要锚点/焦点、按词/按行选择粒度、点击与拖拽扩展语义。

## Decision

### 1. feature 与模块

- 新增默认开启的 `editing` feature，只依赖 `core` + `alloc`；`default` 包含 `std,editing`，
  `no-std` 预设包含 `editing`；关闭默认 feature 并只启用 `std` 可在保留标准运行时的同时关闭编辑能力。
- 新增 `src/editing/` 模块，公开 `tiqian::editing::{Affinity, Cursor, Selection, SelectionGranularity}`；
  内部按 `cursor` 与 `selection` 分层，编辑状态不依赖平台事件或缓冲修改。

### 2. Cursor 与 Affinity

- `Cursor` 保存 `ScalarOffset` 与 `Affinity`；`Affinity` 只有 `Downstream` / `Upstream`，不处理 RTL。
- `Cursor::from_offset` 将 offset 限制在文本范围并吸附到最近交互边界，文本起点强制 `Downstream`，
  文本终点强制 `Upstream`；`Cursor::from_point` 使用行内 hit-test 并结合行末、软换行与显式换行确定亲和性。
- 软换行边界上，同一 offset 的 `Upstream` 显示在上一行行尾，`Downstream` 显示在下一行行首；
  `next_visual` 在行尾 `Upstream` 处先切换到同 offset 的 `Downstream`，`previous_visual` 在下一行行首
  `Downstream` 处先切换到同 offset 的 `Upstream`。
- 显式换行前后是不同 offset：换行前光标位于换行符之前，换行后光标位于下一行行首；
  显式换行行尾 `line_end` 落在换行符起点，不跳到下一行。
- `line_start` / `line_end` 操作视觉行；`hard_line_start` / `hard_line_end` 跨 `AutoWrap` 行寻找逻辑行；
  `text_start` / `text_end` 移动到文档边界。
- `TextInteractionIndex` 扩展 `unit_boundaries` 与 `unit_kinds`：`unit_boundaries` 在行内对象范围处
  合并为单个原子单元，`unit_kinds` 给出每个单元的词分类；既有 `boundaries` 与 `word_range` 查询保持
  原有语义和结果。

### 3. 词移动与行移动

- 词移动复用既有选词分类（字母/数字/连接符成词、连续空白成组、表意文字单选、标点/强制换行单选、
  行内对象整体），跳过连续空白，消费连续 Word 单元或单个 Single 单元作为停靠点。
- 上下移动保持水平位置：`Selection` 保存 `h_pos`，`Cursor::move_lines` 接受可选的水平位置；
  只有上下移动保留 `h_pos`，其他移动与点击扩展清空该值。
- 上下移动越过首尾行时分别落到文档开头或末尾。

### 4. Selection 状态与交互

- `Selection` 保存 `anchor`、`focus`、`AnchorBase` 选择粒度与 `h_pos`；`SelectionGranularity` 公开
  `Cluster` / `Word` / `Line`。
- 提供 `from_point`、`from_offset`、`word_from_point`、`line_from_point`、`hard_line_from_point`；
  双击选词与三击选行保存初始范围，`extend_to_point` 在按词/按行粒度下与目标范围合并，
  `shift_click_extension` 从初始范围的远端扩展到点击位置。
- 所有键盘移动同时提供 `extend` 参数；非扩展的左右移动在已有选区时折叠到对应视觉边缘。
- `Selection::geometry` / `geometry_with` 直接委托底层 `LayoutInteractionIndex::selection_boxes`，
  包含显式换行占位几何。

### 5. 非目标

- 不实现 bidi/RTL，不处理 RTL affinity 分支；
- 不引入 byte offset 编辑 API；
- 不实现 `PlainEditor` 缓冲区、IME 与平台事件解释（留待阶段 3）。

## Consequences

- 调用方可直接使用 `Cursor` / `Selection` 完成光标定位、移动、词/行选择与鼠标扩展，无需自行维护
  Affinity 或选择粒度。
- 移动与选区查询完全基于 `TextInteractionIndex` / `LayoutInteractionIndex` 的缓存边界与二分定位，
  不再每次重算交互单元。
- `editing` 可独立关闭；关闭时既有布局与交互查询 API 不受影响。
- 与 Kotlin 上游相比，Rust 在核心 crate 内先行提供纯文本光标/选区模型；上游没有对应的核心编辑状态层。
  同步时保留该层，不将其与平台选择控制器合并。差异记录在 `docs/key-differences.md`。
- 不改变布局输出、字形或 fixture golden。

## Alternatives considered

- **复制 parley 的 byte offset 与 RTL Affinity 分支。** 否决：违反 R0001 scalar 坐标约定，且当前范围只覆盖
  横排简体中文。
- **用布局 shaping cluster 作为光标步长。** 否决：连字或合并 cluster 内部无法按字素定位；tiqian 已有
  source interaction unit，应作为移动与删除单位。
- **将 `Cursor` / `Selection` 放进独立 crate。** 否决：当前决定作为主 crate 的 feature 提供，保持
  core 与编辑层同仓协作。
- **按词移动直接调用 `word_range` 跳转。** 否决：`word_range` 对偏移与对象边界的行为用于双击选词，
  与键盘跳过空白、逐个词单元停靠的移动语义不同；应由单元边界与分类驱动移动。

## Verification

1. `editing` 测试覆盖组合字符、emoji ZWJ、CRLF、行内对象、拉丁比例字形停顿、软换行亲和性、
   显式换行前后、按词移动（空白、标点、表意文字）、上下移动 `h_pos`、硬换行与物理行、
   双击选词/拖拽/Shift 点击/三击选行/物理行选择及选区几何。
2. `cargo test --all-targets` 通过；`layout_fixture_golden_test` 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std` 通过；
   `cargo test -p tiqian-tests --no-default-features --features no-std` 通过；
   `cargo check -p tiqian --no-default-features --features std` 在关闭 `editing` 时通过。
4. `git diff --check` 通过。
