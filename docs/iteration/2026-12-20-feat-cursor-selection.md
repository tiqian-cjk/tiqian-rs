# 2026-12-20 Cursor 与 Selection

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)、[ADR R0013](../adr/R0013-cursor-selection-model.md)

## 目标

完成 roadmap 阶段 2：提供默认开启、可独立关闭的 `editing` feature 与纯文本光标/选区状态模型，
覆盖视觉移动、按词移动、物理/硬换行移动、鼠标选择与选区几何。不实现 `PlainEditor`、缓冲区修改、
IME 或平台事件解释。

## 设计

| 文件 | 改动 |
| --- | --- |
| `Cargo.toml` | 新增 `editing` feature；默认 feature 为 `std,editing`；`no-std` 预设包含 `editing` |
| `crates/tiqian-tests/Cargo.toml`、`tests/tiqian.rs` | 转发 `editing`，默认与 `no-std` 测试启用编辑测试模块 |
| `src/lib.rs` | 条件导出 `editing` 模块 |
| `src/editing/mod.rs` | 导出 `Affinity`、`Cursor`、`Selection`、`SelectionGranularity` |
| `src/editing/cursor.rs` | 实现 `Cursor` / `Affinity`、命中与几何、视觉/词/行/硬换行/文档边界移动、`h_pos` 上下移动 |
| `src/editing/selection.rs` | 实现 `Selection`、选择粒度、键盘扩展、双击/三击/Shift 点击/拖拽、选区几何 |
| `src/core/source_interaction_boundaries.rs` | `TextInteractionIndex` 增加原子行内对象 `unit_boundaries` 与对应 `unit_kinds` |
| `crates/tiqian-tests/tests/editing/` | 新增 12 项光标与选区行为测试 |

### 关键行为

- `Affinity` 仅用于软换行边界消歧；移动跨越软换行时先切换同 offset 的亲和性再前进；
- 显式换行前后是不同 offset，行尾落在换行符之前；
- 移动使用 `TextInteractionIndex::unit_boundaries`，行内对象作为单个原子单元；
- 按词移动跳过连续空白，Word 连续单元成组，标点/表意文字等 Single 单元停靠；
- `Selection` 保存 `h_pos` 仅服务上下移动；左右、词、行边界移动和点击类操作清空 `h_pos`；
- 选区几何直接调用底层 `LayoutInteractionIndex::selection_boxes`。

## 兼容性

- `editing` 默认开启，可关闭默认 feature 并启用 `std` 单独关闭；关闭后不导出编辑 API，既有能力不变。
- 新增公开 API `tiqian::editing::{Affinity, Cursor, Selection, SelectionGranularity}`；
- `TextInteractionIndex::unit_boundaries` / `unit_kinds` 为新增方法，既有 `boundaries`、`word_range`、
  `coerce_offset` 行为保持不变；
- 布局输出、字形与 fixture golden 不受影响。
- 回滚方式：移除 `editing` feature 与模块、恢复测试配置、回退 `TextInteractionIndex` 新增字段和方法，
  并更新 roadmap 状态。

## 验证

1. `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1400 项）。
2. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
4. `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1400 项）。
5. `cargo check -p tiqian --no-default-features --features std`：关闭 `editing` 时通过。
6. `git diff --check`：通过。
