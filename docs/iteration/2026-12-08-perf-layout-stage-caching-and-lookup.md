# 布局阶段缓存与查表优化（第二轮）

## 目标与范围

基于第一轮优化后的纯 release 火焰图，继续消减段落布局热路径中的可缓存重复计算、冗余诊断导出、高频哈希查表与临时分配。优化覆盖以下 5 项，保持既有布局结果、公共契约与 fixture golden 不变：

1. **缓存宽度无关的 `metric_decisions`**：将仅依赖 `sorted_font_resolutions`、`style_lookup`、`locale` 和字体度量的 `Vec<ClusterMetricDecision>` 与 `metric_decision_index_by_cluster` 缓存在 `ShapedPrep` 的 `OnceBox` 中，避免每帧重复查询字体度量、克隆 `locale: String` 与反复增减 `Arc` 引用计数。
2. **裁剪关闭态 `to_decision_info()` 与缓存标点几何**：
   - 关闭 `debug-info` 时，`annotation_geometry_stage` 改从 `resolved_clusters` 读取 `body_offset` / `body_width`，跳过整段 `to_decision_info()` 构造。
   - 将仅依赖 `natural_clusters` 与 `punctuation_atoms` 的 `geometries: Arc<HashMap<i32, PunctuationClusterGeometry>>` 缓存在 `ShapedPrep` 中，供 `PunctuationGeometryLedger` 直接复用，避免每帧重跑 `build_geometries`。
   - 为 `PunctuationGeometryLedger::resolved_advance` 增加空表早退，减少空 `HashMap` 查找开销。
3. **收紧 `needs_dynamic` 触发条件**：排查 `build_layout_prep` 中 `needs_dynamic` 的判定逻辑，避免未超宽或无需按 `measure` 动态断词的段落绕过 `base_shaping_stage` 与 `shaped_prep_memo` 重跑 `shape_paragraph`。
4. **消除 `build_glyph_runs` 逐簇哈希查表**：为 `ShapedPrep` 建立与 `natural_clusters` 等长的按簇索引平铺视图（`shaped_glyphs` 与 `open_type_features`），`build_glyph_runs` 在索引对齐时直接下标读取，避免每簇多次 `HashMap<TextRange, _>` 查找。
5. **优化 `LineMeasurement::new` 与 `with_progressive` 分配开销**：减少 `LineMeasurement` 每帧创建的临时数组与空表查表开销，复用与行宽无关的空白结构或合并分配。

## 设计

1. **项 1（`metric_decisions` 缓存）**：
   - 在 `ShapedPrep` 新增 `metric_memo: Option<Arc<OnceBox<CachedMetricData>>>`（随 `cache_boundaries` 一同启用；`DerefMut` 篡改 `ShapedPrep` 时同步清空）。
   - `CachedMetricData` 缓存 `metric_decisions: Arc<Vec<ClusterMetricDecision>>`、`metric_decision_index_by_cluster: Arc<Vec<Option<usize>>>` 及派生的 `base_ascent`、`base_descent`、`base_box_descent`、`base_face_height`。
   - `LineBreakPlanningStageResult` 保留既有字段或通过 `Arc` 共享，确保 `plan_paragraph_lines` 命中缓存时零字体度量查询、零 `FontMetricsRequest` 分配。
2. **项 2（`PunctuationGeometryLedger` 与 `annotation_geometry_stage`）**：
   - `annotation_geometry_stage` 仅读取每个标点簇的 `range`、`body_offset`、`body_width`，`ResolvedClusterGeometry` 已包含完整等价字段；关闭 `debug-info` 时直接读 `resolved_clusters`，跳过 `final_geometry.to_decision_info()`。
   - `ShapedPrep` 缓存 `base_punctuation_geometries: Arc<HashMap<i32, PunctuationClusterGeometry>>`，`PunctuationGeometryLedger::from_shaped_prep` 直接共享该 `Arc`。
   - `PunctuationGeometryLedger::resolved_advance` 对通常为空的 `inline_box_advance_by_cluster`、`ruby_spread_by_cluster`、`raw_edge_trim_by_cluster`、`attached_inline_trailing_glue_by_cluster`、`justification_delta_by_cluster` 先判断 `!map.is_empty()` 再查表。
3. **项 3（`needs_dynamic` 精确判定）**：
   - 核查 672px 样张中触发 `needs_dynamic` 的具体段落与原因，确保仅在真正受 `measure` 或 `rejected` 影响时才重跑 `shape_paragraph`。
4. **项 4（`build_glyph_runs` 按簇下标索引）**：
   - 在 `ShapedPrep` 预构建按 `cluster_index` 对齐的 glyphs 切片/索引与 `open_type_features` 索引，`build_glyph_runs` 按 `cluster_index` 直接访问，保留哈希表路径作为长度不对齐时的回退。
5. **项 5（`LineMeasurement` 优化）**：
   - 审视 `LineMeasurement::new` 与 `with_progressive` 的每个 `Vec` 分配与查表，跳过空集合查表、合并或缓存宽度无关结构。

## 验证

每完成一项即执行：

- `cargo test -p tiqian --lib` 与 `cargo test -p tiqian-tests --test tiqian` 验证行为与 fixture golden 零差异。
- 固定参数测量耗时（不带 `--count-allocations`）：
  `target\release\paragraph-layout-bench.exe --widths 672 --warmup 30 --iterations 300`
- 固定参数测量内存分配（带 `--count-allocations`，不采信其耗时）：
  `target\release\paragraph-layout-bench.exe --count-allocations --widths 672 --warmup 10 --iterations 30`
- 全部完成后运行 `cargo test --all-targets`、`no-std` 测试、`git diff --check`，并与第二轮基线二进制交替计时（A/B/A/B）。

## 性能记录

测量条件：默认关闭 `debug-info`，`--widths 672`，每页 47 次布局（82 行、2,057 clusters）。耗时取无计数运行的 `layout min` / `median`（`warmup=30, iterations=300`）；内存分配取 `--count-allocations` 运行的中位数（`warmup=10, iterations=30`，确定性结果）。

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 第二轮基线（第一轮终点） | 0.592 | 0.610 | 0.051 | 8,892 | 727 | 2,103,892 | 612,007 |
| 1. 缓存宽度无关的 `metric_decisions` | 0.522 (-11.8%) | 0.536 (-12.1%) | 0.051 | 6,844 (-23.0%) | 536 (-26.3%) | 1,944,503 (-7.6%) | 612,007 |
| 2. 裁剪关闭态 `to_decision_info` 并缓存标点几何 | 0.469 (-20.8%) | 0.481 (-21.1%) | 0.051 | 6,494 (-27.0%) | 494 (-32.0%) | 1,869,119 (-11.2%) | 606,439 (-0.9%) |
| 3. 收紧 `needs_dynamic` 减少动态重塑 | 0.415 (-29.9%) | 0.428 (-29.8%) | 0.051 | 5,919 (-33.4%) | 354 (-51.3%) | 1,707,747 (-18.8%) | 606,439 (-0.9%) |
| 4. 消除 `build_glyph_runs` 逐簇哈希查找（已回退） | 0.416 | 0.426 | 0.051 | 5,925 | 355 | 1,751,097 | 606,439 |
| 5. 优化 `LineMeasurement` 分配与构建 | 0.403 (-31.9%) | 0.413 (-32.3%) | 0.051 | 5,118 (-42.4%) | 354 (-51.3%) | 1,692,484 (-19.6%) | 606,439 (-0.9%) |

同时间窗口下与第二轮基线二进制交替计时（A/B/A/B，无计数，`warmup=30, iterations=300`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 0.582 | 0.403 (-30.8%) | 0.591 | 0.408 (-31.0%) |
| median | 0.596 | 0.412 (-30.9%) | 0.609 | 0.419 (-31.2%) |

本轮 `layout min` 进一步下降约 31%，`alloc_calls` 下降 42.4%，`realloc_calls` 下降 51.3%，`allocated_bytes` 下降 19.6%。相对第一轮原始基线（`0.989 ms`、`22,455 alloc_calls`、`1,279 realloc_calls`、`3,288,316 B`），两轮累计 `layout min` 下降 **59.3%**、`alloc_calls` 下降 **77.2%**、`realloc_calls` 下降 **72.3%**、`allocated_bytes` 下降 **48.5%**、`window_live_bytes` 下降 **9.9%**。

## 回滚

每项优化均为内部实现与缓存调整，不改变排版规则与对外契约；任意一项如需回退，撤销对应改动即可恢复原有行为。

## 状态

实施与验证完成（项 4 实测无耗时收益且增加临时与常驻内存，已按实证原则回退）。

1. `plan_paragraph_lines` 内按 `(face, font_size, role)` 去重查询字体度量，保持每次 relayout 刷新 `font_backend.metrics()` 的契约；关闭 `debug-info` 时跳过 `ClusterMetricDecision.source_text` 切片与重复 `locale` 克隆；缓存 `metric_decision_index_by_cluster` 并消除 `line_metrics` 临时 `Vec`。
2. 关闭 `debug-info` 时仅在存在行级装饰线时调用 `to_decision_info()`；在 `ShapedPrep` 预构建并缓存 `punctuation_geometries` 与 `punctuation_budgets` 供 `PunctuationGeometryLedger` 共享；为 `resolved_advance` 与导出方法增加空表早退与预分配。
3. 在 `WidthIndependentParagraphAnnotation` 预计算 `dynamic_shaping_width_threshold`，将 `needs_dynamic` 收紧为 `!rejected.is_empty() || dynamic_shaping_width_threshold > measure`，避免未超宽段落每帧绕过缓存重塑。
4. 项 4（在 `ShapedPrep` 平铺复制 `Glyph` 直查表）实测 `layout min` 持平（`0.415 -> 0.416 ms`）且 `allocated_bytes` 增加 43 KB，已回退。
5. 将 `LineMeasurement` 的 19 个独立私有 `Vec` 合并为 `clusters: Vec<ClusterMeasureEntry>` 与 `prefixes: Vec<PrefixMeasureEntry>`，并将 `decisions` 匹配由临时 `HashMap` 改为二分查找，单页再降 801 次堆分配。
