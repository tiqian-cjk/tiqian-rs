# 冷路径 ShapePlan 缓存与每簇冗余克隆消除

## 目标与范围

基于冷路径首轮优化后（`layout min = 7.221 ms/页`，`alloc_calls = 120,368`，`allocated_bytes = 17.7 MB/页`）的纯 release 火焰图，消除三处核心冷路径瓶颈，保持既有布局结果、公共契约与 fixture golden 不变：

1. **缓存 `DemoFontFace` 的 `harfrust::ShapePlan` 与 `FontFaceId`，消除 `DemoFontCatalog::shape` 冗余克隆**（`tiqian-demo`）：
   - 当前每次 `DemoFontFace::shape` 都重新编译 `hb_ot_shape_plan_t`（占冷路径总耗时 **~39%**），而实际 `shape_with_plan` 仅占 ~10%。按 `(weight, direction, script, language, features)` 缓存 `Arc<ShapePlan>` 并通过 `ShapeOptions::plan` 复用。
   - 调研确认 `tiqian::core::font_face::FontFaceId` 内部已由 `Arc<FontFaceIdData>` 共享；火焰图中的 `FontFaceId` 分配与析构来自 `DemoFontFace::face_id` 每次重新构造 `String` + `Vec<FontVariationSetting>`。改为按字重缓存 `FontFaceId`。
   - `DemoFontCatalog::shape` 在首候选 `missing_glyphs == 0` 立即返回前，先执行了 `preferred = Some((font_face.clone(), shaping.clone()))` 整份深拷贝（占 ~1.7%）；改为仅在未命中完美候选时才存入 `preferred`。
2. **消除 `shape_paragraph` 中每簇冗余 `TextStyle` 克隆与集合扩容**（`tiqian` 核心）：
   - `shape_segment` 对每个 cluster 连续执行 3 次 `TextStyle` 深拷贝（`style_at` → `base.clone()` → `style.clone()`），且 `substituted == source` 时仍克隆 `substituted` 与 `style` 以备 rollback。
   - 改为单次拷贝（仅在 `substituted != source` 时按需保留 rollback 副本），并为 `added_shaping`、`segment_font_resolutions`、`shaping_results`、`cuts_by_segment` 预分配容量。
3. **优化 `cluster_role_ranges_with_options` 的常规字符快速路径**（`tiqian` 核心）：
   - 当前对每个字符都调用 `emoji_role_promotion_reason`（内部构造 ICU `CodePointSetData` 查询，占冷路径 ~0.54%+）。对单标量 grapheme（`grapheme_end == start + 1`）直接短路返回 `None`，因为 Unicode keycap / emoji-style variation / modifier 序列均至少包含 2 个标量。

## 设计

1. **项 1（`DemoFontFace` 缓存 `ShapePlan` / `FontFaceId` 与去冗余 `clone`）**：
   - 在 `DemoFontFace` 中新增 `shape_plans: Arc<RwLock<Vec<(ShapePlanKey, Arc<ShapePlan>)>>>`（每字体组合数极少，线性扫描查表零堆分配）和 `face_ids: Arc<RwLock<Vec<(u32, FontFaceId)>>>`。
   - `DemoFontFace::shape` 在 `guess_segment_properties` 后获取 `(weight_bits, direction, script, language, features)` 查表命中即传入 `ShapeOptions::new().plan(Some(&plan)).features(&feature_values)`。
   - `DemoFontCatalog::shape` 改为先判断 `if missing_glyphs == 0 { return ... }`，仅在存在缺失字形时才 `if preferred.is_none() { preferred = Some((font_face, shaping)); }`，消除无条件 `shaping.clone()`。
2. **项 2（`shape_paragraph` 降低每簇克隆与扩容开销）**：
   - 去掉 `let mut style = base.clone();`，直接在 `let mut style = style_at(range.start());` 上就地修改 `style.italic`。
   - 仅当 `substituted != source` 时才克隆 `style` 供 rollback 路径使用；`substituted == source` 时直接 move `style` 与 `substituted` 进入 `FontBackendRequest`。
   - 为 `added_shaping`、`segment_font_resolutions`、`shaping_results`、`cuts_by_segment` 预留与 `cluster_ranges.len()` 匹配的容量。
3. **项 3（`emoji_role_promotion_reason` 单标量快速短路）**：
   - 检查 `emoji_role_promotion_reason(text, start, grapheme_end)` 实现：所有触发条件（VS16 `U+FE0F`、keycap `U+20E3`、Emoji Modifier）均要求 `start + 1 < grapheme_end`；在函数入口加入 `if start + 1 >= grapheme_end { return None; }`，跳过对所有普通单字 CJK / 拉丁字符的 ICU 集合查询。

## 验证

每完成一项即执行：

- `cargo test -p tiqian --lib` 与 `cargo test -p tiqian-demo --lib` 验证行为零差异。
- 固定参数测量冷路径耗时（无计数）：
  `target\release\paragraph-layout-bench.exe --annotation-cold --widths 672 --warmup 5 --iterations 50`
- 固定参数测量冷路径内存分配（带 `--count-allocations`，不采信耗时）：
  `target\release\paragraph-layout-bench.exe --annotation-cold --count-allocations --widths 672 --warmup 2 --iterations 5`
- 全部完成后运行 `cargo test --all-targets`、`no-std` 测试、`git diff --check`，并与本轮基线二进制交替计时（A/B/A/B）。

## 性能记录

测量条件：默认关闭 `debug-info`，`--annotation-cold --widths 672`，每页 47 次布局（82 行、2,057 clusters）。耗时取无计数运行的 `layout min` / `median`（`warmup=5, iterations=50`）；内存分配取 `--count-allocations` 运行的中位数（`warmup=2, iterations=5`）。

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 本轮基线（冷路径首轮终点） | 7.221 | 7.357 | 0.054 | 120,368 | 17,203 | 17,731,425 | 4,183,635 |
| 1. 缓存 `ShapePlan` / `FontFaceId` + 去冗余 `clone` | 3.577 (-50.5%) | 3.634 (-50.6%) | 0.052 | 85,260 (-29.2%) | 3,653 (-78.8%) | 8,237,153 (-53.5%) | 3,904,969 |
| 2. `shape_paragraph` 降低每簇克隆与扩容开销 | 3.369 (-53.3%) | 3.435 (-53.3%) | 0.052 | 72,103 (-40.1%) | 3,536 (-79.4%) | 7,632,147 (-57.0%) | 3,905,369 |
| 3. `emoji_role_promotion_reason` 单标量短路 | 3.323 (-54.0%) | 3.363 (-54.3%) | 0.053 | 72,103 (-40.1%) | 3,536 (-79.4%) | 7,632,147 (-57.0%) | 3,905,369 |

同时间窗口下与本轮基线二进制交替计时（A/B/A/B，无计数，`--annotation-cold --widths 672 --warmup 5 --iterations 50`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 7.193 | 3.351 (-53.4%) | 7.221 | 3.305 (-54.2%) |
| median | 7.334 | 3.441 (-53.1%) | 7.328 | 3.369 (-54.0%) |

本轮冷路径 `layout min` 再降 **~53.8%**（`7.21 ms → 3.31 ms`），`alloc_calls` 下降 **40.1%**（`120,368 → 72,103`），`realloc_calls` 下降 **79.4%**（`17,203 → 3,536`），`allocated_bytes` 下降 **57.0%**（`17.7 MB → 7.63 MB`），`window_live_bytes` 下降 **6.7%**（`4.18 MB → 3.91 MB`）。

相对冷路径原始基线（`34.051 ms`、`212,294 alloc_calls`、`49,484 realloc_calls`、`263.4 MB`），两轮冷路径累计 `layout min` 下降 **90.3%**（提速 **10.3×**）、`alloc_calls` 下降 **66.0%**、`realloc_calls` 下降 **92.9%**、`allocated_bytes` 下降 **97.1%**。

## 回滚

三项改动均为缓存、所有权移交与等价早退，不改变排版规则与公开 API；任意一项如需回退，撤销对应改动即可恢复原有行为。

## 状态

实施与验证完成（`cargo test --all-targets` 含 1,366 项集成测试与 fixture golden、`no-std` 29 项单元测试、`git diff --check` 全部通过）。

1. `DemoFontFace` 缓存 `Arc<ShapePlan>` 与按字重缓存 `FontFaceId`，并在 `DemoFontCatalog::shape` 消除首候选命中时的冗余 `ShapingResult::clone`，冷路径 `layout min` 降 50.5%、`allocated_bytes` 降 53.5%。
2. `shape_paragraph` 将每簇 `TextStyle` 克隆由 3 次降至 1 次、仅在存在断点时写入 `cuts_by_segment` 并预分配集合容量，单页减少 13,157 次堆分配与 605 KB 分配量，耗时再降 5.8%。
3. `emoji_role_promotion_reason` 增加单标量与 ASCII 字符快速短路并将 `U+FE0F` 判断前置，在保持 keycap / VS16 边界语义完全一致的前提下减少每字符 ICU 集合查询。
