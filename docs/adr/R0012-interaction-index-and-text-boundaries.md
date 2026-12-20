# ADR R0012：底层交互索引与纯文本交互边界

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 底层交互索引与纯文本交互边界](../iteration/2026-12-20-feat-core-interaction-index.md)

## Context

交互查询此前存在三类底层问题：

1. `coerce_selection_offset` 与 `get_selection_word_boundary` 每次调用都重新扫描全文并分配
   interaction boundary 数组；
2. `positioned_clusters` / `positioned_clusters_for_line` 在每次单词选词、命中测试或连续查询中重建
   cluster 几何与查找表；
3. `get_line_for_offset`、`get_offset_for_position` 等路径线性扫描行或 cluster，且
   `LayoutResultReplayIndex` 与 `layout_queries` 各自构建一份 positioned cluster 数据。

后续编辑能力还需要在没有 `LayoutResult` 时使用字素与词单元边界，用于删除和边界判断。把这些能力留给
编辑层实现，会导致上层重复实现或绕开 core 的底层缺陷。

## Decision

### 1. 纯文本交互索引 `TextInteractionIndex`

在 `core::source_interaction_boundaries` 中新增 `TextInteractionIndex`：

- 一次构建缓存全文扩展字素簇边界（UAX #29，含 GB9c/GB11/GB12/13）；
- 按既有选词分类规则预计算每个字素单元所属的词范围：字母/数字/连接符成词、连续空白成组、
  表意文字单选、标点与强制换行单选、emoji 等交互单元整体；
- 缓存行内对象范围，并保持既有对象内部的 `coerce_offset` 与 `word_range` 语义；
- 提供 `new` / `with_inline_objects`、`text_length`、`boundaries`、`inline_objects`、
  `coerce_offset`、`word_range`。该类型不依赖 `LayoutResult`，可用于纯文本删除、边界判断与词移动。

既有 `get_selection_word_boundary`、`coerce_selection_offset` 等无状态查询改为共享该类型及其算法，
保留原公开签名与结果。词分类规则从 `layout_queries` 移到该纯文本层，未改变规则内容；
ICU4X word segmenter 仍作为后续演进方向。

### 2. 布局交互索引 `LayoutInteractionIndex`

新增 `core::layout_interaction_index::LayoutInteractionIndex`：

- 一次构建缓存 positioned cluster 平铺列表、逐行分组与 `TextInteractionIndex`；
- 提供 `clusters_for_line`、`line_for_offset`、`line_for_position`、`cursor_rect`、
  `offset_for_position`、`selection_offset_for_position`、`selection_word_range_for_position`
  与 `selection_boxes`；
- 行定位使用按行末或垂直范围的有序二分查找，cluster 命中与最近选择使用按 `right`/`left` 的二分查找；
  仅在畸形行范围回退到最近行扫描；
- 不缓存富文本背景、装饰或字形分组等编辑与交互无关数据。

`LayoutInteractionIndex` 与无状态查询共享 `layout_queries` 中的行级几何、吸附与选区算法，避免两套行为。

### 3. `LayoutResultReplayIndex` 复用交互索引

`LayoutResultReplayIndex` 内嵌 `pub interaction: LayoutInteractionIndex`，移除原有重复的
`positioned_clusters` / `positioned_clusters_by_line` 字段；replay 构建复用交互索引的 positioned
cluster，不再重复计算。replay 的选区命中、词查询、光标矩形与选区矩形函数改为委托 `interaction`，
公开函数签名保持不变。

## Consequences

- 已持有 `LayoutInteractionIndex` 或 `LayoutResultReplayIndex` 的调用方在进行重复选词、命中测试与
  连续移动查询时不再每次重新扫描全文或重建 cluster 几何。
- 纯文本调用方无需构建 `LayoutResult` 即可缓存字素边界、词范围和行内对象语义。
- `LayoutResultReplayIndex` 的字段路径变为 `interaction.positioned_clusters` 与
  `interaction.positioned_clusters_by_line`；工作区内 demo 与测试已同步更新。
- 新增公开类型与查询入口；既有布局输出、字形和 fixture golden 不变，既有公开函数的签名与行为保持。
- 与 Kotlin 上游形成 Rust 先行差异：上游保留重复的 positioned 字段与无状态扫描路径；同步时保留
  Rust 的索引层，不恢复重复计算。差异记录在 `docs/key-differences.md`。

## Alternatives considered

- **继续在无状态查询中重复扫描全文并保留 replay 的重复 cluster 构建。** 否决：每次按键或指针移动都会
  重复分配与扫描，且两套 cluster 构建会漂移。
- **只在未来编辑 feature 内建立缓存。** 否决：直接调用 core 查询的调用方和 replay 调用方无法受益，
  上层还要为底层缺陷打补丁。
- **使用全局或共享缓存。** 否决：违反 `no_std + alloc` 与所有权模型，且难以跟随每次布局结果更新。
- **改用 ICU4X word segmenter 重写词分类。** 否决：当前保持既有选词规则与上游 ADR 0067 对应行为，
  word segmenter 仅作为后续方向记录。

## Verification

1. `TextInteractionIndex` 覆盖拉丁词、空白、表意文字、emoji ZWJ、组合字符、行内对象与空文本。
2. `LayoutInteractionIndex` 在实际 `ParagraphLayoutEngine` 布局上逐项对照无状态查询与 replay 查询，
   覆盖所有 offset、多种宽度、多组坐标、行内对象与选区范围。
3. 既有 core 查询、replay、选区几何与 fixture golden 测试全部通过，行为保持不变。
4. `cargo test --all-targets` 通过；`layout_fixture_golden_test` 通过；
   `no-default-features --features no-std` 主库单元测试通过；`git diff --check` 通过。
