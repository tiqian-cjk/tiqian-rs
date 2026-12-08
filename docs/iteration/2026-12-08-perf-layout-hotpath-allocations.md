# 布局热路径克隆与堆分配优化

## 目标与范围

基于 `paragraph-layout-bench`（宽 672、release、默认关闭 `debug-info`）的火焰图分析，消除段落布局热路径中的冗余对象克隆、引用计数操作、重复排序与临时堆分配。优化覆盖以下 5 项，全部保持既有布局结果、公共行为与 fixture golden 不变：

1. **消除 `style_at` / `font_size_at` 的逐簇 `TextStyle` 深克隆**：将基于闭包返回拥有权 `TextStyle` 的按偏移查表改为借用/标量查询，避免仅为读取 `font_size`、`baseline_shift` 或 `inline_attachment` 而克隆含 `Vec`/`String` 的 `TextStyle`；同步减少 `FontMetricsRequest` 构造中重复克隆 `locale` 产生的堆分配。
2. **消除 `Vec<Cluster>` 冗余克隆与 `Arc` 引用计数开销**：复用 `ShapedPrep` 持有的 `Arc<Vec<Cluster>>` 供 `PunctuationGeometryLedger` 共享，避免在 `finish_layout_prep` 整段克隆；在 `finish_paragraph_layout` 中消除 `trimmed_clusters` 与 `final_clusters` 的双重全量克隆。
3. **移除 `build_layout_prep` 中 `font_resolutions` 的重复排序与运行时校验**：将仅用于 `log::warn!` 校验的排序与二分查找收敛至 `#[cfg(debug_assertions)]`；在 shaping 阶段预留有序 `font_resolutions` 视图，消除 `build_layout_prep`、`plan_paragraph_lines`、`build_layout_output` 三处重复收集与排序。
4. **扁平化 `build_glyph_runs` 临时分配**：单遍扫描 `final_clusters` 直接产出 `Vec<GlyphRun>`，移除 `Vec<Vec<&Cluster>>` 二维中间分配，按簇数量预分配 `glyphs` 容量并缓存前序 `open_type_features` 切片以减少重复哈希查找。
5. **减少每帧重建的临时 `HashSet` 与动态重塑开销**：将 `plan_paragraph_lines` 中按稠密 cluster 索引构建的临时集合改为低开销结构或复用缓存，并排查 `needs_dynamic` 的触发条件，避免无需动态重塑的段落绕过 `shaped_prep_memo`。

## 设计

1. **项 1（`StyleLookup` 与 `FontMetricsRequest`）**：
   - 在 `width_independent_annotation_cache` 中引入轻量可共享的样式查询结构（持有排序/原序 `style_spans` 与默认 `TextStyle`），提供 `style_at(&self, offset) -> &TextStyle`、`font_size_at(&self, offset) -> f32`、`baseline_shift_at(&self, offset) -> f32`、`bopomofo_font_weight_at(&self, offset) -> i32`。
   - 替换 `WidthIndependentParagraphAnnotation` 与 `ParagraphLayoutPrep` 中返回拥有权 `TextStyle` 的热路径调用，确保 `plan_paragraph_lines`、`finish_paragraph_layout` 和 `build_shaped_prep` 零 `TextStyle` 克隆。
   - 若外部或既有公开字段依赖 `style_at` 等回调字段，评估最小改动范围，优先保持 `ParagraphLayoutPrep` / `WidthIndependentParagraphAnnotation` 内部热路径直接走零克隆方法。
2. **项 2（`Cluster` 共享与原地更新）**：
   - 将 `ShapedPrep::natural_clusters` 改为 `Arc<Vec<Cluster>>`（或提供 `Arc` 共享入口），`PunctuationGeometryLedger::from_shared` 直接克隆 `Arc` 指针而非克隆 `Vec<Cluster>`。
   - 在 `finish_paragraph_layout` 中，`trimmed_clusters` 仅在行宽与悬挂测量中被读取 `advance`（其余字段与 `final_clusters` 一致），保留 `trimmed_advances: Vec<f32>` 或原地将 `trimmed_clusters` 升级为 `final_clusters`，将一次完整 `Vec<Cluster>` 克隆与释放降为 `Vec<f32>`。
3. **项 3（有序 `font_resolutions` 与 debug 校验）**：
   - `build_layout_prep` 中的 `font_resolutions` 证据完整性检查属于运行时 validate，按项目取舍放进 `#[cfg(debug_assertions)]`。
   - 在 `ParagraphShapingStageResult`（或 `ParagraphLayoutPrep`）缓存按 `(range.start(), range.end())` 排好序的 `font_resolutions` 列表，供 `plan_paragraph_lines` 与 `build_layout_output` 直接遍历。
4. **项 4（`build_glyph_runs` 单遍构建）**：
   - 保留 `renderable_glyph_run_clusters`（如有测试或外部调用）的同时，`build_glyph_runs` 内部直接按连续可合并 run 的起止索引/切片单遍构建 `GlyphRun`，消除 `Vec<Vec<&Cluster>>`；预分配 `glyphs` 并在循环内复用前一个簇的 `open_type_features` 切片。
5. **项 5（临时集合与 `needs_dynamic` 排查）**：
   - 审查 `plan_paragraph_lines` 中按 `0..N` 索引的 `HashSet<i32>`（如 `hangable_clusters`、`no_stretch_boundary_*` 等）及 `build_layout_prep` 中 `needs_dynamic` 在 672px 样张上的实际触发段落，在不改变语义的前提下减少每帧哈希表分配与非必要动态重塑。

## 验证

每完成一项即执行：

- `cargo test -p tiqian --lib` 与 `cargo test -p tiqian-tests --test tiqian layout_fixture_golden_test` 验证行为与 golden 零差异。
- 固定参数测量耗时（不带 `--count-allocations`）：
  `cargo run -p tiqian-bench --release --bin paragraph-layout-bench -- --widths 672 --warmup 30 --iterations 300`
- 固定参数测量内存分配（带 `--count-allocations`，不采信其耗时）：
  `cargo run -p tiqian-bench --release --bin paragraph-layout-bench -- --count-allocations --widths 672 --warmup 10 --iterations 30`
- 全部完成后运行全量 `cargo test --all-targets`、`no-std` 测试与 `git diff --check`，并与基线二进制交替计时（A/B/A/B）。

## 性能记录

测量条件：默认关闭 `debug-info`，`--widths 672`，每页 47 次布局（82 行、2,057 clusters）。耗时取无计数运行的 `layout min` / `median`（`warmup=30, iterations=300`）；内存分配取 `--count-allocations` 运行的中位数（`warmup=10, iterations=30`，确定性结果）。

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 原始基线 | 0.989 | 1.008 | 0.051 | 22,455 | 1,279 | 3,288,316 | 673,255 |
| 1. 消除 `TextStyle` 逐簇克隆 | 0.888 (-10.2%) | 0.909 (-9.8%) | 0.051 | 9,525 (-57.6%) | 1,279 | 3,078,154 (-6.4%) | 673,255 |
| 2. 消除 `Cluster` 冗余克隆与 `Arc` 风暴 | 0.751 (-24.1%) | 0.770 (-23.6%) | 0.051 | 9,384 (-58.2%) | 1,279 | 2,442,718 (-25.7%) | 673,255 |
| 3. 消除 `font_resolutions` 重复排序与校验 | 0.675 (-31.7%) | 0.694 (-31.2%) | 0.051 | 9,245 (-58.8%) | 1,152 (-9.9%) | 2,319,414 (-29.5%) | 658,663 (-2.2%) |
| 4. 扁平化 `build_glyph_runs` 分配 | 0.638 (-35.5%) | 0.653 (-35.2%) | 0.052 | 9,022 (-59.8%) | 727 (-43.2%) | 2,114,246 (-35.7%) | 612,007 (-9.1%) |
| 5. 减少临时 `HashSet` 与动态重塑开销 | 0.592 (-40.1%) | 0.610 (-39.5%) | 0.051 | 8,892 (-60.4%) | 727 (-43.2%) | 2,103,892 (-36.0%) | 612,007 (-9.1%) |

同时间窗口下与原始基线二进制交替计时（A/B/A/B，无计数，`warmup=30, iterations=300`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 0.984 | 0.599 (-39.1%) | 0.989 | 0.583 (-41.1%) |
| median | 1.007 | 0.618 (-38.6%) | 1.025 | 0.596 (-41.9%) |

两组交替计时 `min` 均下降约 40%，`alloc_calls` 下降 60.4%，`realloc_calls` 下降 43.2%，`allocated_bytes` 下降 36.0%，`window_live_bytes` 下降 9.1%。

## 回滚

每项优化均为内部实现调整，不改变排版规则与对外契约；任意一项如需回退，撤销对应提交或改动即可恢复原有行为。

## 状态

实施与验证完成。

1. `StyleLookup` 统一承担按偏移的只读样式与标量字段查询，`font_size_at`、`bopomofo_font_weight_at`、`baseline_shift_at`、`inline_attachment_at` 均不再克隆 `TextStyle`。
2. `PunctuationGeometryLedger` 通过 `SharedClusters` 直接共享 `Arc<ShapedPrep>`，关闭 `debug-info` 时在 `finish_paragraph_layout` 中原地复用 `prep.clusters`，并将 `trimmed_clusters` 拆为 `trimmed_advances` 后原地升级为 `final_clusters`。
3. `ParagraphShapingStageResult` 预存有序 `sorted_font_resolutions` 供 `plan_paragraph_lines` 与 `build_layout_output` 直接遍历；`build_layout_prep` 中的证据一致性校验收敛至 `#[cfg(debug_assertions)]`。
4. `build_glyph_runs` 改为单遍扫描并复用单一簇缓冲，按簇数量预分配 `glyphs` 容量并缓存前序 `open_type_features` 切片。
5. 将宽度无关的悬挂标点、禁止拉伸边界、基础中日/中西边界与附着不可断范围缓存在 `PlanningBoundaryData` 中，并为 `boundary_eligible` 与 `tab_indices` 增加空集合守卫。
