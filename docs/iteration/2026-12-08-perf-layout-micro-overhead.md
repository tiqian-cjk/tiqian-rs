# 布局微开销与剩余缓存缺口优化（第三轮）

## 目标与范围

基于第二轮优化后（`0.403 ms/页`）的纯 release 火焰图，消除最后暴露的 4 处缓存缺口与微开销，保持既有布局结果、公共契约与 fixture golden 不变：

1. **允许含 `auto_space_suppressed_ranges` 的段落复用 `shaped_prep_memo`**：当前 `build_layout_prep` 在 `auto_space_suppressed_ranges` 非空（如含 `inline_code` 的段落）时直接绕过 `shaped_prep_memo`，导致每帧重跑 `build_shaped_prep`（3.3%）与 `paragraph_boundary_data`（2.0%）。在 `shaped_prep_memo` 中一并记录对应的 `auto_space_suppressed_ranges`，匹配时直接复用。
2. **仅在非空时写入 `open_type_features_by_cluster_range`**：当前 `build_shaped_glyph_indexes` 对每个 glyph 都插入空 `Vec<String>`，导致 `build_glyph_runs` 中 `has_features` 恒为 `true`，每簇白查一次 `HashMap<TextRange, Vec<String>>`（2.3%）。仅在 `open_type_features` 非空时插入，使常规段落直接跳过该哈希表查找。
3. **`PunctuationGeometryLedger` 内部链式操作原地变更**：`finish_layout_prep` 与 `finish_paragraph_layout` 连续链式调用 `with_*` / `consume_*` / `add_justification_deltas`，每步均克隆整份账本（含多张 `HashMap` 与 `Arc`）并销毁前一份（合计 ~3.1% `Arc` 开销）。为内部单所有权链路提供原地可变版本，消除中间账本克隆。
4. **优化 `LineMeasurement::with_progressive` 与禁则集合构建**：当 `opportunities` 为空时跳过 `source_units` 的逐字符 UTF-8 扫描（~1.1%）；在 `PlanningBoundaryData` 中按 `KinsokuLevel` 缓存基础行首/行尾禁则集合，减少 `plan_paragraph_lines` 中 `forbidden_line_start_clusters` / `forbidden_line_end_clusters` 的每帧全量扫描（~2.1%）。

## 设计

1. **项 1（`shaped_prep_memo` 覆盖 `auto_space_suppressed_ranges`）**：
   - 将 `WidthIndependentParagraphAnnotation::shaped_prep_memo` 类型改为 `OnceBox<(Vec<TextRange>, Arc<ShapedPrep>)>`。
   - 当 `use_memo && !needs_dynamic` 时，初始化并比对 `cached_ranges == input.content.auto_space_suppressed_ranges`，命中则复用 `Arc<ShapedPrep>`，不匹配时回退至 `build(false)`，不修改公开 `WidthIndependentAnnotationKey`。
2. **项 2（稀疏 `open_type_features` 索引）**：
   - `build_shaped_glyph_indexes` 仅在 `!run.open_type_features.is_empty()` 时写入 `features` 哈希表；读取端对缺失键统一视为空切片 `&[]`，语义完全等价。
3. **项 3（`PunctuationGeometryLedger` 原地变体）**：
   - 保留现有 `&self -> Self` 公开方法不变，新增 `pub(crate)` 原地消费方法（`apply_inline_box_advances`、`apply_ruby_spread`、`apply_raw_edge_trims`、`consume_trailing_in_place`、`consume_leading_in_place`、`consume_line_edge_glue_in_place`、`set_justification_deltas`），在 `finish_layout_prep` 与 `finish_paragraph_layout` 中消除中间账本克隆。
4. **项 4（`with_progressive` 与禁则集合）**：
   - `LineMeasurement::with_progressive` 在 `opportunities.is_empty()` 时跳过 `source_units` 的 `chars().any(char::is_whitespace)` 与 `scalar_len()` 计算。
   - 在 `PlanningBoundaryData` 中预计算基础行首/行尾禁则集合（按 `KinsokuLevel::Normal` 与 `KinsokuLevel::Strict` 两档），`plan_paragraph_lines` 直接复用后按需合并动态附着禁则。

## 验证

每完成一项即执行：

- `cargo test -p tiqian --lib` 与 `cargo test -p tiqian-tests --test tiqian` 验证行为与 fixture golden 零差异。
- 固定参数测量耗时（不带 `--count-allocations`）：
  `target\release\paragraph-layout-bench.exe --widths 672 --warmup 30 --iterations 300`
- 固定参数测量内存分配（带 `--count-allocations`，不采信其耗时）：
  `target\release\paragraph-layout-bench.exe --count-allocations --widths 672 --warmup 10 --iterations 30`
- 全部完成后运行 `cargo test --all-targets`、`no-std` 测试、`git diff --check`，并与第三轮基线二进制交替计时（A/B/A/B）。

## 性能记录

测量条件：默认关闭 `debug-info`，`--widths 672`，每页 47 次布局（82 行、2,057 clusters）。耗时取无计数运行的 `layout min` / `median`（`warmup=30, iterations=300`）；内存分配取 `--count-allocations` 运行的中位数（`warmup=10, iterations=30`，确定性结果）。

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 第三轮基线（第二轮终点） | 0.403 | 0.413 | 0.051 | 5,118 | 354 | 1,692,484 | 606,439 |
| 1. `shaped_prep_memo` 覆盖 `auto_space_suppressed_ranges` | 0.381 (-5.5%) | 0.391 (-5.3%) | 0.051 | 5,055 (-1.2%) | 338 (-4.5%) | 1,637,538 (-3.2%) | 606,439 |
| 2. 裁剪空 `open_type_features` 索引条目 | 0.379 (-6.0%) | 0.391 (-5.3%) | 0.051 | 5,055 (-1.2%) | 338 (-4.5%) | 1,637,538 (-3.2%) | 606,439 |
| 3. `PunctuationGeometryLedger` 原地链式变更 | 0.362 (-10.2%) | 0.369 (-10.7%) | 0.051 | 4,549 (-11.1%) | 338 (-4.5%) | 1,547,314 (-8.6%) | 606,439 |
| 4. 优化 `with_progressive` 与缓存禁则集合（已回退） | 0.363 | 0.372 | 0.051 | 4,548 | 338 | 1,547,278 | 606,439 |

同窗口 A/B/A/B 验证项 4（不含项 4 为 A，含项 4 为 B，`warmup=30, iterations=300`）：
- A1 `min=0.363 / median=0.373` vs B1 `min=0.380 / median=0.388`
- A2 `min=0.367 / median=0.376` vs B2 `min=0.366 / median=0.378`

项 4 在同窗口对比中无正收益（`median` 与 `p95` 略退化），已按实证原则回退；最终产物保留项 1–3（`layout min=0.362 ms/页`、`alloc_calls=4,549`、`realloc_calls=338`、`allocated_bytes=1,547,314 B`、`window_live_bytes=606,439 B`）。

同时间窗口下与第三轮基线二进制交替计时（A/B/A/B，无计数，`warmup=30, iterations=300`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 0.409 | 0.356 (-13.0%) | 0.410 | 0.368 (-10.2%) |
| median | 0.422 | 0.374 (-11.4%) | 0.433 | 0.379 (-12.5%) |

本轮交替计时 `min` 再降约 11.6%，`alloc_calls` 再降 11.1%，`allocated_bytes` 再降 8.6%，`process_live` 常驻缓存降低约 117 KB。相对第一轮原始基线（`0.989 ms`、`22,455 alloc_calls`、`1,279 realloc_calls`、`3,288,316 B`），三轮累计 `layout min` 下降 **64.0%**（`0.989 -> 0.356 ms`）、`alloc_calls` 下降 **79.7%**、`realloc_calls` 下降 **73.6%**、`allocated_bytes` 下降 **52.9%**、`window_live_bytes` 下降 **9.9%**。

## 回滚

每项优化均为内部实现调整，不改变排版规则与对外契约；任意一项如需回退，撤销对应提交或改动即可恢复原有行为。

## 状态

实施与验证完成。

1. `shaped_prep_memo` 扩展为 `OnceBox<(Vec<TextRange>, Arc<ShapedPrep>)>`，在 `auto_space_suppressed_ranges` 匹配时复用 `ShapedPrep` 与其 `boundary_memo`、`metric_memo`。
2. `build_shaped_glyph_indexes` 仅在 `!run.open_type_features.is_empty()` 时插入特性条目，减少缓存常驻内存并使常规段落跳过 `open_type_features_by_cluster_range` 查表。
3. 为 `PunctuationGeometryLedger` 补充内部原地变更方法，消除 `finish_layout_prep` 与 `finish_paragraph_layout` 中的连续整账本克隆，单页再降 506 次堆分配。
4. 项 4（`with_progressive` 跳过 `source_units` 扫描与禁则集合缓存）经同窗口 A/B/A/B 实测无正收益且 `median`/`p95` 略退化，已回退。
