# 2026-12-20 空输入段落几何

> 状态：已完成
>
> 分类：feat
>
> 关联设计：huozi 仓库 `docs/roadmap/text-editing.md`、[ADR R0016](../adr/R0016-empty-paragraph-geometry.md)

## 目标

补齐 tiqian 空输入段落的行盒、光标与 IME 候选区几何，为 huozi 的富文本/纯文本编辑层提供可复用的
底层接口，同时保持既有布局输出、空段占行约定与 fixture golden 不变。

## 问题

空文本时 `LayoutResult.lines` 为空，`get_cursor_rect_with_width`、`LayoutInteractionIndex::cursor_rect`
与 `Cursor::geometry` 返回全零矩形，`PlainEditor` 空输入没有可见光标几何与有效的 IME 候选区。
huozi 空段落也需要同一套行盒几何用于编辑坐标。

## 设计

| 文件 | 改动 |
| --- | --- |
| `src/core/layout_model.rs` | `LayoutOutput` 新增 `empty_line: Option<LineBox>` |
| `src/layout/layout_assembly_stage.rs` | 空文本时按 `line_metrics`、段首/整段缩进、末行对齐与行长网格偏移构造空行盒 |
| `src/core/layout_queries.rs` | 新增 `empty_line_box` 与空行光标矩形；可变宽度光标查询在空结果上使用空行盒 |
| `src/core/layout_interaction_index.rs` | `cursor_rect` 在空结果上复用空行光标矩形 |
| `src/editing/cursor.rs` | `Cursor::geometry` 在空结果上复用交互索引的光标矩形 |
| `crates/tiqian-tests/tests/editing/cursor_selection_test.rs` | 新增空段落行高/缩进/对齐与查询一致性测试 |
| `crates/tiqian-tests/tests/editing/plain_editor_test.rs` | 新增空输入光标与 IME 候选区测试 |
| `crates/tiqian-tests/tests/core/layout_queries_test_support.rs` | 测试支持代码补齐 `empty_line: None` |

关键行为：

- 空行盒只在布局引擎对空文本产出的结果中存在，不写入 `LayoutResult.lines`；
- 行高取显式 `line_height` 或 `font_size * 1.5`，基线比例为 `0.75`；
- 缩进由整段缩进、首行缩进、末行对齐偏移和行长网格 body 偏移组成；
- 手工构造且没有 `empty_line` 的空结果继续返回全零光标矩形。

## 兼容性

- 既有 `LayoutResult.lines`、`size`、布局输出、字形与 fixture golden 不变；
- 新增公开字段 `LayoutOutput.empty_line` 与查询函数 `empty_line_box`；
- 空文本的光标与 IME 候选区从全零矩形变为有效行盒矩形；
- 回滚方式：移除 `empty_line` 字段、查询与测试，恢复空结果的全零光标返回。

## 验证

1. `cargo test --all-targets`：全部通过，`tiqian-tests` 集成测试 1418 项。
2. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
4. `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1418 项）。
5. `cargo test -p tiqian-tests --no-default-features --features std`（关闭 editing）：1390 项通过。
6. `git diff --check`：通过。
