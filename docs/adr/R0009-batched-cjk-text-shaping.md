# ADR R0009: 连续同样式 CJK 文本批量 Shaping

- Status: Accepted
- Date: 2026-12-08
- Implementation: Complete
- Relates: [R0003 统一字体后端](R0003-unified-font-backend.md), [2026-12-08 连续同样式 CJK 批量 shaping](../iteration/2026-12-08-perf-batched-cjk-shaping.md)

## Context

`cluster_role_ranges_with_options` 将每个汉字切分为单标量 `ResolvedClusterRange`（`FontRole::CjkText`），以保持中文逐字断行与禁则检查的粒度。在 `ParagraphShapingStage` 此前实现中，每个单标量 `CjkText` 均独立发起一次 `FontBackend::shape` 调用。

在冷路径（annotation cache 未命中）下，单页 47 段（2,057 clusters）会触发约 2,000+ 次跨 trait 边界的 `FontBackend::shape` 调用，将 `ShaperBuilder`、`UnicodeBuffer`、`FontBackendRequest` 构造、哈希表插入及 `Arc` 分配/析构成本成倍放大，且造成大量单字 `ShapingResult` 与 `FontResolution` 常驻于 annotation cache。

Kotlin 上游及既有测试 stub 均按单字 `CjkText` 粒度调用 shaping。Rust 需要在不破坏 `FontBackend` trait 签名、不破坏 R0003 单字 fallback 语义、且完全兼容旧式单 cluster backend 的前提下，消除连续汉字的逐字调用放大效应。

## Decision

在 `shape_paragraph` 中，对满足以下全部条件的连续单标量 `FontRole::CjkText` 合并为一个连续 `run_range` 发起单次 `FontBackend::shape` 请求：

1. 相邻且连续（`next.range.start() == prev.range.end()`），每个元素均为单标量（`range.length() == 1`）；
2. 非强制换行、非零宽软断行、非空白控制单元、非内联对象、不在 `LineBreakPolicy::ProgressiveTechnical` 范围内；
3. 未被单字缓存条目拦截，且样式完全一致（`TextStyle` 相等；段落无 `spans` 时免逐字样式比对）；
4. 合并后长度 `run_count >= 2`；若 `cached_segment_shaping` 与 `cached_segment_font_resolutions` 已缓存该 `run_range`，直接复用。

对批量返回的 `FontBackendShapingResult`，执行以下采纳守卫：

1. **按字拆分校验**：`shaping.clusters.len() == run_count`，且第 `i` 个 `Cluster` 的 `range` 严格等于 `TextRange::new(run_range.start() + i, run_range.start() + i + 1)`；
2. **严守 R0003 单字 fallback 语义**：`attempts.len() <= 1` 且全部 `ShapingDecisionInfo.missing_glyphs == 0`，即仅当首选字体完整覆盖整段汉字、未触发备选字体切换时才采纳批量结果。

若任一条件不满足：

- 直接在当前循环内对 `[range_index..end_index]` 退回逐字 `shape_segment`，保证时间复杂度严格为 `O(n)`（不重复重试后缀子串），并让缺字字符按 R0003 独立走单字 fallback；
- 若失败原因是 backend 未按字拆分 `Cluster`，在该段落本次 `shape_paragraph` 内关闭后续批量尝试，零额外开销兼容旧式 `FontBackend`。

支持批量 `CjkText` 的 `FontBackend` 实现（如 `tiqian-demo` 的 `DemoFontCatalog`）对多字 `CjkText` 请求按 HarfRust 返回的标量 cluster 偏移拆分为逐字 `Cluster`，并以整数 `pen_x` 差值计算 cluster 局部 `glyph.x`，保证与单字 shaping 几何逐 bit 一致。

## Consequences

### 正面影响

- 显著减少冷路径 `FontBackend::shape` 调用次数、堆分配次数（单页减少 ~17,300 次 alloc）与 annotation cache 常驻内存（单页降低 ~558 KB）；
- 不修改 `FontBackend` trait 签名及公开布局 API，所有既有 stub backend 自动降级并保持零破坏；
- 仅在首选字体 100% 覆盖时采纳批量结果，严格保持 R0003 的逐字 fallback 粒度；
- 动态窄宽重塑复用 `run_range` 缓存条目，不引入重复 shaping。

### 需要接受的变化

- 开启 `debug-info` 时，连续同样式汉字合并为 1 条 `run_range` 级别的 `ShapingDecisionInfo` 与 `FontResolution`（与拉丁词 run 一致），不再每字产生独立记录；
- 若字体对连续汉字定义了跨字上下文 OpenType GSUB/GPOS 规则，批量 shaping 会按连续汉字上下文生效（更贴近真实 HarfBuzz 行为，与 Kotlin 上游逐字 shaping 存在理论差异）。

## Alternatives considered

- **在引擎/段落内增加单字 shaping 结果缓存**：不改调用粒度，但仅对重复汉字生效，需维护额外缓存键与常驻内存，且无法消除高频不同汉字的跨 trait 固定开销。
- **修改 `FontBackend` trait 新增批量方法 `shape_batch`**：破坏现有公开 trait 契约，增加外部接入方实现负担；当前基于现有 `FontBackend::shape` + 自动降级校验即可零破坏达成目标。
- **无条件采纳批量 fallback 结果**：会令批内原本可由首选字体渲染的汉字随单个生僻字一并切换至备选字体，违背 R0003 单字 fallback 契约，因此否决。

## Verification

1. 单元测试验证三类场景：首选字体按字拆分时单次调用完成、批内出现缺字触发备选字体时严格退回逐字 fallback、旧式 backend 返回聚合单 cluster 时退回逐字且保持 `O(n)`；
2. `cargo test --all-targets`（含 1,366 项集成测试与 fixture golden）、`no-std` 单元测试、`tiqian-demo` 单元测试与 `git diff --check` 全部通过；
3. `paragraph-layout-bench --annotation-cold --widths 672` 实测冷路径耗时与内存分配稳定收益。
