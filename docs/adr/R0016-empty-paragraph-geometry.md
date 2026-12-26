# ADR R0016：空输入段落的行盒几何

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 空输入段落几何](../iteration/2026-12-20-feat-empty-paragraph-geometry.md)

## Context

tiqian 对空文本返回零行。空输入时以下能力缺少几何数据：

1. `get_cursor_rect_with_width` 与 `LayoutInteractionIndex::cursor_rect` 返回全零矩形；
2. `Cursor::geometry` 在 `lines` 为空时直接返回全零矩形；
3. `PlainEditor` 在空缓冲区下的光标几何与 IME 候选区退化为全零；
4. huozi 的空段只有行高累计逻辑，没有可供编辑层复用的行盒几何。

如果把空段行盒直接加入 `LayoutResult.lines`，会改变空段的视觉行数、现有空段占行约定与布局
输出，也会影响 huozi 的多段组合逻辑。

## Decision

### 1. 在运行时布局数据中保留空行盒

`LayoutOutput` 新增 `empty_line: Option<LineBox>`：

- 只有布局引擎处理空文本时写入 `Some`，非空文本保持 `None`；
- 该行盒不进入 `LayoutResult.lines`，`LayoutResult.size.height` 与既有布局输出保持不变；
- 几何来源复用现有 `line_metrics` 的空决策默认值：行高为显式 `line_height` 或
  `font_size * 1.5`，基线比例为 `0.75`；
- 缩进复用段首缩进（含整段缩进）、末行对齐在可用行宽内的偏移以及行长网格的 body 偏移；
- `range` 为空区间，`cluster_range` 为空，`end_reason` 为 `ParagraphEnd`。

### 2. 统一空文本光标查询入口

- 在 `core::layout_queries` 新增 `empty_line_box(result) -> Option<&LineBox>`；
- `get_cursor_rect_with_width`、`cursor_rect_with_text_index`、`LayoutInteractionIndex::cursor_rect`
  与 `Cursor::geometry` 在 `lines` 为空时使用空行盒的光标矩形：x 取行缩进，上下边界取行盒，
  宽度使用调用方传入值；
- 手工构造且未提供 `empty_line` 的空结果继续返回全零矩形，保持既有测试与合成布局行为。

### 3. 空段作为文档的最后一个完整行

按 [R0018](R0018-line-end-ellipsis.md) 传入外部续文时，若空段行盒完整放下且触发块省略，标记附着在 `layout.empty_line` 上。
采用段落默认文字样式，在网格和段首缩进后的可用宽度内扣除标记宽度与 `offset`，再按末行对齐定位。
标记原文范围为 `[0, 0)`，不产生内容行、正文簇或额外光标位。`occupied_bounds` 和墨迹查询包含该标记。
文档调用方按空行盒计一次高度和行数。空输入本身没有内容行，`layout.has_hidden_lines` 为假。

## Consequences

- `PlainEditor` 空输入可以直接得到非零的光标几何与 IME 候选区。
- huozi 等调用方可以通过同一查询入口获得空段落行盒，不必重复推导行高、缩进与对齐规则。
- 不传续文时，`LayoutResult.lines`、空段占行约定、布局输出、字形与 fixture golden 不受影响。
- 与 Kotlin 上游形成 Rust 先行差异：上游没有空输入段落几何；同步时保留该字段与查询入口。

## Alternatives considered

- **把空行加入 `LayoutResult.lines`。** 否决：会改变空段的视觉行数与既有布局输出约定。
- **在 `PlainEditor` 或 huozi 中按样式单独估算空行几何。** 否决：会重复行高、缩进、对齐与网格规则，
  并与布局引擎参数漂移。
- **只修复 `PlainEditor` 的光标查询。** 否决：直接调用 core 查询的调用方与 huozi 编辑层仍然缺少
  一致的空段几何。

## Verification

1. 引擎空文本用例覆盖行高、首行缩进、整段缩进、末行对齐与不同宽度，验证 `empty_line_box`、可变宽度光标
   查询、交互索引与 `Cursor::geometry` 结果一致。
2. `PlainEditor` 空输入用例验证光标几何与 IME 候选区的上下边界、缩进与宽度约束。
3. `cargo test --all-targets`、no-std 主库与集成测试、关闭 `editing` 的测试矩阵与 fixture golden 通过。
