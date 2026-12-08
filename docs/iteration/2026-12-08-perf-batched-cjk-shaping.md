# 连续同样式 CJK 文本批量 Shaping（冷路径第三轮）

## 目标与范围

基于冷路径第二轮（`layout min = 3.31 ms/页`，`alloc_calls = 72,103`，`allocated_bytes = 7.63 MB/页`）火焰图分析，实施 [ADR R0009](../adr/R0009-batched-cjk-text-shaping.md)：将连续同样式的单标量 `CjkText` 合并为整段 run 发起单次 `FontBackend::shape` 调用，减少冷路径跨 trait 调用次数、临时堆分配与 annotation cache 常驻内存，同时保持公开 API、单字 fallback 语义（R0003）、旧 backend 兼容性及全部 fixture golden 不变。

## 设计

1. **`src/layout/paragraph_shaping_stage.rs`**：
   - 在首遍断词循环中跳过不位于 `ProgressiveTechnical` 范围内的单标量 `CjkText`。
   - 在汇总循环中将连续、相邻、同样式、非特殊控制/非空白/非内联对象、不在 `ProgressiveTechnical` 范围内的单标量 `CjkText` 合并为 `run_range`（长度 `>= 2`）。
   - 优先复用 `cached_segment_shaping` / `cached_segment_font_resolutions` 中已有的 `run_range` 条目，支持窄宽动态重塑缓存命中。
   - 批量调用 `font_backend.shape` 后，仅在 `clusters` 精确按字拆分、且 `attempts.len() <= 1`、且无缺失字形时采纳批量结果；否则直接消费整段 `[range_index..end_index]` 退回逐字 `shape_segment`（保证严格 `O(n)` 与单字 fallback 语义），若 backend 不支持按字拆分则本段关闭后续批量尝试。
2. **`crates/tiqian-demo/src/font_backend.rs`**：
   - `DemoFontFace::shape` 在 `RawGlyph` 上保留整数 `pen_x` 与 `x_offset`（`RawShaping` 保留 `scale`）。
   - `DemoFontCatalog::shape_one_face` 对多标量 `CjkText` 请求按 HarfRust 返回的标量 `cluster` 分组拆分为逐字 `Cluster`，并以 `(glyph.pen_x - origin_pen_x + glyph.x_offset) as f32 * scale` 计算 cluster 内局部 `glyph.x`，消除浮点累加漂移。

## 验证

- 单元测试：新增 3 项单元测试验证批量单次调用、缺字触发备选字体时严格退回逐字 fallback、以及旧式不拆分 backend 自动降级且保持 `O(n)`。
- 回归测试：`cargo test --all-targets`（含 1,366 项集成测试与 fixture golden）、`cargo test -p tiqian --no-default-features --features no-std --lib`、`git diff --check`。
- 性能测量：默认关闭 `debug-info`，`--annotation-cold --widths 672`（无计数 `warmup=5, iterations=50`；分配计数 `warmup=2, iterations=5`）。

## 性能记录

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 本轮基线（冷路径第二轮终点） | 3.339 | 3.411 | 0.053 | 72,103 | 3,536 | 7,632,147 | 3,905,369 |
| R0009 连续同样式 CJK 批量 shaping | 2.809 (-15.9%) | 2.857 (-16.2%) | 0.045 | 53,910 (-25.2%) | 2,566 (-27.4%) | 6,675,377 (-12.5%) | 3,319,863 (-15.0%) |

同时间窗口下与本轮基线二进制交替计时（A/B/A/B，无计数，`--annotation-cold --widths 672 --warmup 5 --iterations 50`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 3.390 | 2.842 (-16.2%) | 3.339 | 2.805 (-16.0%) |
| median | 3.444 | 2.885 (-16.2%) | 3.411 | 2.840 (-16.7%) |

相对冷路径原始基线（`34.051 ms`、`212,294 alloc_calls`、`49,484 realloc_calls`、`263.4 MB`、`4.18 MB` live），三轮冷路径累计 `layout min` 下降 **91.8%**（提速 **12.1×**）、`alloc_calls` 下降 **74.6%**、`realloc_calls` 下降 **94.8%**、`allocated_bytes` 下降 **97.5%**、`window_live_bytes` 下降 **20.6%**。

## 回滚

撤销 `src/layout/paragraph_shaping_stage.rs` 与 `crates/tiqian-demo/src/font_backend.rs` 的对应改动即可恢复单字 `CjkText` shaping，不涉及数据迁移或公开 API 变更。

## 状态

实施与验证完成（`cargo test --all-targets` 含 1,366 项集成测试与 fixture golden、`tiqian` 32/32 `std` 与 `no-std` 单元测试、`tiqian-demo` 9/9 单元测试、`git diff --check` 全部通过；ADR [R0009](../adr/R0009-batched-cjk-text-shaping.md) 与 [`docs/key-differences.md`](../key-differences.md) 已同步）。
