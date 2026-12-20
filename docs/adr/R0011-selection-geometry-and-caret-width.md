# ADR R0011：显式换行选区几何与可变宽度光标几何

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 选区换行几何与光标宽度](../iteration/2026-12-20-bugfix-selection-break-geometry.md)

## Context

`LayoutResultReplayIndex::selection_boxes` 按 positioned cluster 分段输出矩形。显式换行符在布局中是零宽
cluster，因此以下情况会丢失选区几何：

1. 只选中显式换行符（`\n`、CRLF 等）时，左右边界相等，不产生矩形；
2. 跨显式换行选择时，上一行末尾没有换行被选中的视觉占位；
3. 空行（只有换行 cluster 的行）被选中时同样没有几何。

同时，光标几何在 `core::layout_queries::get_cursor_rect` 与
`core::layout_result_replay_index::cursor_rect` 中各有一份实现，宽度固定为 1.0。后续编辑层需要可变
光标宽度，并且不应在编辑层补选区/光标几何的特殊分支。

Kotlin 上游的 `selectionBoxes` 与 `cursorRect` 同样是上述旧行为，本决策是 Rust 先行的底层修复与能力
补齐。

## Decision

### 1. 选区高亮几何包含显式换行占位

`selection_boxes` 继续输出“每条可见行一个连续选区矩形”，并新增以下约定：

- 当行以 `LineEndReason::MandatoryBreak` 结束，且选区与该行末尾的显式换行 cluster 重叠时，在该行
  选区矩形右侧追加换行占位宽度，仍合并为一个矩形；
- 仅选中显式换行符或选中空行换行符时，也产生以该换行 cluster 左边缘为起点、宽度为占位宽度的矩形；
- CRLF 作为一个换行 cluster 只产生一次占位；
- 软换行（`AutoWrap`）不产生换行占位；
- 换行被选中的判定与行内容选区独立：选区结束于换行 cluster 起点之前不产生占位，从换行 cluster
  之后开始也不会给上一行产生占位。

换行占位宽度为换行位置解析出的字体高度乘以 `SELECTED_LINE_BREAK_WIDTH_RATIO = 0.25`。字体高度优先取
与换行位置解析样式匹配的 `IdeographicEmBox` 度量，其次取第一个匹配样式的字体度量，最后回退到
`font_size * (0.88 + 0.12)`。采用字体高度，不使用行盒高度，避免行高、注音扩行或行内对象净空放大换行
占位。

`get_bounding_boxes` 保持“range 覆盖的 cluster 占用盒”这一通用语义，不合成换行几何。选区高亮与通用
范围几何在文档和测试中明确区分。

### 2. 统一行级几何实现与可变光标宽度

在 `core::layout_queries` 提供唯一的行级几何实现：

- `cursor_rect_for_line` 与 `caret_x_for_line` 统一光标 x 与矩形计算；
- `selection_box_for_line` 统一单行选区矩形与换行占位计算，`LayoutResultReplayIndex::selection_boxes`
  只负责逐行调用，不再维护第二套分段逻辑。

公开光标查询新增可变宽度入口，旧入口保持 1.0 宽度：

- `get_cursor_rect_with_width(result, offset, width)` 与 `get_cursor_rect(result, offset)`；
- `cursor_rect_with_width(index, result, offset, width)` 与 `cursor_rect(index, result, offset)`。

## Consequences

- 只选中换行符、跨显式换行选择、空行选择都会得到可见的选区几何，`selection_boxes` 的行为与
  `get_bounding_boxes` 的职责边界更清晰。
- 既有有效选区的矩形数量和端点坐标保持不变；包含显式换行 cluster 的选区会增加换行占位宽度。
- 光标几何只有一份 x 定位和矩形计算实现，后续编辑层可以直接使用带宽度参数的底层查询。
- `LayoutResultReplayIndex::selection_boxes` 的调用方可能观察到新增的换行占位矩形或加宽矩形，需要根据
  新约定检查渲染逻辑。
- 与 Kotlin 上游形成有意差异：同步时不恢复旧的缺失几何行为，差异记录在 `docs/key-differences.md`。

## Alternatives considered

- **在编辑层或渲染层补换行占位。** 否决：直接调用 core 查询的调用方仍然得到缺失几何，且会造成多份
  选区几何规则。
- **以行盒高度推导占位宽度。** 否决：行高、注音扩行和行内对象净空会改变换行占位，且与字体大小脱钩。
- **保持两份光标几何实现，只在其中一处增加宽度参数。** 否决：索引与非索引路径会继续漂移。
- **直接修改 `get_cursor_rect` 的默认宽度或移除 1.0 包装。** 否决：现有调用方和测试依赖固定 1.0 的
  默认矩形，保留显式包装更稳定。

## Verification

1. 合成布局用例覆盖只选 `\n`、跨换行选择、CRLF 只产生一次占位、CRLF 内部偏移、空行缩进、软换行不产生
   占位，并验证 `get_bounding_boxes` 保持原语义。
2. 实际 `ParagraphLayoutEngine` 布局用例验证显式换行行的选区几何。
3. 用例验证 `get_cursor_rect_with_width` 与 `cursor_rect_with_width` 结果一致，默认宽度包装保持 1.0。
4. `cargo test --all-targets` 通过；fixture golden 非更新验证通过；`no-std` 主库单元测试通过。
