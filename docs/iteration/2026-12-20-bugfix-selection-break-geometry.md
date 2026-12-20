# 2026-12-20 选区换行几何与光标宽度

> 状态：已完成
>
> 分类：bugfix
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)、[ADR R0011](../adr/R0011-selection-geometry-and-caret-width.md)

## 目标

修复 `selection_boxes` 在显式换行与空行选区上的几何缺失，并把光标/选区行级几何收敛为单一底层实现，
为后续编辑层提供可变宽度光标查询。本迭代只覆盖 roadmap 阶段 0，不引入 `editing` feature 或编辑器状态。

## 现状与问题

- `selection_boxes` 只按 visible cluster 分段，零宽显式换行 cluster 不产生矩形；跨换行或空行选择时
  缺少换行占位。
- `get_cursor_rect` 与 replay `cursor_rect` 各自实现一份 x 定位与行矩形逻辑，宽度都固定为 1.0。
- `get_bounding_boxes` 与 `selection_boxes` 的语义边界未在文档中明确区分。

## 设计

| 文件 | 改动 |
| --- | --- |
| `src/core/layout_queries.rs` | 新增 `SELECTED_LINE_BREAK_WIDTH_RATIO = 0.25`、`get_cursor_rect_with_width`、共享的 `cursor_rect_for_line` / `caret_x_for_line` / `selection_box_for_line`；`get_cursor_rect` 作为 1.0 宽度包装 |
| `src/core/layout_result_replay_index.rs` | 新增 `cursor_rect_with_width`；`cursor_rect` 作为 1.0 宽度包装；`selection_boxes` 逐行委托 `selection_box_for_line` |
| `crates/tiqian-tests/tests/core/layout_result_replay_index_test.rs` | 覆盖显式换行、CRLF、空行、软换行、实际引擎布局和可变宽度光标几何 |

换行占位规则：

- `LineEndReason::MandatoryBreak` 且选区与行末尾显式换行 cluster 重叠时，追加换行占位宽度并与该行选区
  合并为一个矩形；只选中换行符或空行换行符也产生矩形；
- CRLF 作为一个换行 cluster 只产生一次占位；软换行不产生占位；
- 宽度 = 换行位置解析样式对应的字体高度（优先 `IdeographicEmBox` 匹配度量，其次首个匹配度量，最后
  `font_size * (0.88 + 0.12)`）乘以 0.25。

`get_bounding_boxes` 保持 cluster 占用盒语义，不合成换行占位。

## 兼容性

- `get_cursor_rect`、`cursor_rect`、`selection_boxes` 和 `get_bounding_boxes` 的既有签名不变。
- 不包含显式换行 cluster 的选区几何结果不变；包含显式换行 cluster 的选区新增或加宽了换行占位。
- 新增公开函数 `get_cursor_rect_with_width` 与 `cursor_rect_with_width`。
- 布局输出、字形与 fixture golden 不受影响。
- 回滚方式：撤销本迭代 `layout_queries.rs`、`layout_result_replay_index.rs` 与新增测试，同时回退
  roadmap 阶段 0 状态和 ADR R0011。

## 验证

1. `cargo test --all-targets`：全部通过（其中 `tiqian-tests` 集成测试 1385 项）。
2. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：通过，57 项 fixture golden 非更新验证通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
4. `git diff --check`：通过。
