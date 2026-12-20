# 2026-12-20 底层交互索引与纯文本交互边界

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)、[ADR R0012](../adr/R0012-interaction-index-and-text-boundaries.md)

## 目标

完成 roadmap 阶段 1：在 core 建立可复用的交互索引与纯文本交互边界能力，修复重复扫描全文、重复构建
positioned cluster 与线性行/cluster 查找的底层缺陷，并让 replay 索引复用同一份 cluster 几何。
不引入 `editing` feature 或 `PlainEditor`。

## 现状与问题

- 交互边界、选词与吸附查询每次调用重新扫描全文并分配边界数组；
- positioned cluster 在无状态查询、replay 构建与逐行查询中重复构建；
- 行与 cluster 查找使用线性扫描；
- 词分类逻辑位于 `layout_queries`，没有 `LayoutResult` 时无法复用；
- `LayoutResultReplayIndex` 自己维护一份 positioned cluster 字段。

## 设计

| 文件 | 改动 |
| --- | --- |
| `src/core/source_interaction_boundaries.rs` | 新增 `TextInteractionIndex`，缓存字素边界、词范围、行内对象；迁入既有选词分类规则 |
| `src/core/layout_interaction_index.rs` | 新增 `LayoutInteractionIndex`，缓存 positioned cluster 与逐行分组、文本索引，提供行/点/词/选区查询 |
| `src/core/layout_queries.rs` | 无状态查询委托/共享文本索引与行级算法；行与 cluster 查询使用二分查找 |
| `src/core/layout_result_replay_index.rs` | 内嵌 `interaction: LayoutInteractionIndex`，移除重复 positioned 字段，查询函数委托交互索引 |
| `src/lib.rs` | 导出 `core::layout_interaction_index` |
| `crates/tiqian-demo/src/app.rs`、`renderer.rs` | 同步 replay 字段路径 |
| `crates/tiqian-tests/tests/core/layout_interaction_index_test.rs` | 新增纯文本索引测试与无状态/replay 等价性测试 |

### 索引能力

- `TextInteractionIndex::with_inline_objects` 一次构建：
  - 全文 UAX #29 交互边界；
  - 每个字素单元的词范围缓存（沿用既有选词规则）；
  - 行内对象范围。
- `LayoutInteractionIndex::new` 一次构建：
  - positioned cluster 平铺与逐行分组；
  - `TextInteractionIndex`。
- 行定位与 cluster 命中采用二分查找；畸形行范围回退到既有最近行算法。

## 兼容性

- 既有布局输出、字形与 fixture golden 不变。
- 无状态公开查询函数签名与结果保持不变；仅共享实现并使用缓存索引。
- `LayoutResultReplayIndex` 的 `positioned_clusters` / `positioned_clusters_by_line` 字段移动到
  `interaction` 字段下；工作区内 demo 与测试已更新。
- 新增公开类型 `TextInteractionIndex` 与 `LayoutInteractionIndex` 及对应方法。
- 回滚方式：撤销本迭代新增/修改文件，恢复 replay 字段与 `layout_queries` 旧实现，并更新 roadmap 状态。

## 验证

1. 新增测试覆盖：
   - `TextInteractionIndex` 的边界、词范围、吸附、行内对象、emoji/组合字符与空文本；
   - `LayoutInteractionIndex` 与无状态查询、replay 查询在实际引擎布局上的逐 offset、坐标网格与选区范围等价；
   - 行内对象语义等价。
2. `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1388 项）。
3. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
4. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
5. `git diff --check`：通过。
