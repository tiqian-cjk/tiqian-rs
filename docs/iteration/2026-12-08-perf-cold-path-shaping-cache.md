# 冷路径字体 Shaping 缓存与无效音节测量裁剪

## 目标与范围

基于热路径三轮优化后采集的冷路径（`--annotation-cold --widths 672`）纯 release 火焰图（`layout min = 34.051 ms/页`，`alloc_calls = 212,294`，`allocated_bytes = 263.4 MB/页`），先消除三处最显著的冷路径开销，保持所有既有布局结果、公共契约与 fixture golden 不变：

1. **缓存 `DemoFontFace` 的 `harfrust::ShaperData` 与 `ShaperInstance`**（`tiqian-demo`）：当前每次 `DemoFontFace::shape` 都重新执行 `ShaperData::new(&font)`，导致 `harfrust` 在每次 shaping 时重新解析整本字体的 GSUB/GPOS 表（`LookupInfo::new` 占冷路径总耗时 **58.8%**，并造成约 250 MB/页的临时堆分配）。将 `ShaperData` 随字体面常驻缓存，并按 `weight` 缓存 `ShaperInstance`。
2. **缓存 `DemoFontFace::glyph_bounds` 的未缩放字形边界**（`tiqian-demo`）：当前每个 glyph 都重新构建 `SkrifaFontRef`、`AxisCollection::location`、`OutlineGlyphCollection` 并执行 `ControlBoundsPen::draw` 轮廓遍历（占冷路径总耗时 **10.4%**）。按 `(glyph_id, weight.to_bits())` 缓存未缩放边界，命中时直接乘以 `scale`。
3. **裁剪 `latin_word_cuts` 在无限宽冷路径下的无效音节 shaping**（`tiqian` 核心）：`prepare_width_independent_annotation` 以 `measure = f32::INFINITY` 调用 `shape_paragraph`，但 `latin_word_cuts` 仍把每个英文词按音节切分并逐一调用 `shape()` 比较 `advance > f32::INFINITY`（永远为 `false`，占冷路径总耗时 **4.8%**）。当 `!measure.is_finite()` 时直接返回音节断点，跳过无意义的音节 shaping 与临时 `HashSet` 分配。

完成后重跑冷路径火焰图，以清晰暴露 `tiqian` 核心库自身的冷路径热点作为下一轮输入。

## 设计

1. **项 1（`DemoFontFace` 缓存 `ShaperData` 与 `ShaperInstance`）**：
   - 在 `crates/tiqian-demo/src/font_backend.rs` 的 `DemoFontFace` 中新增 `shaper_data: Arc<ShaperData>`（在 `DemoFontFace::load` 时构造一次）和 `shaper_instances: Arc<RwLock<HashMap<u32, Arc<ShaperInstance>>>>`（有 `weight_axis` 时按 `weight.to_bits()` 缓存）。
   - `DemoFontFace::shape` 直接复用缓存的 `ShaperData` 与 `ShaperInstance`，不再每调用一次重建整套 OpenType lookup 缓存。
   - 不改变 `DemoFontCatalog` 的 `Clone` / `Send` / `Sync` 特性与对外 API。
2. **项 2（`DemoFontFace::glyph_bounds` 缓存）**：
   - 在 `DemoFontFace` 中新增 `unscaled_bounds_cache: Arc<RwLock<HashMap<(u32, u32), Option<Rect>>>>`，以 `(glyph_id, weight.to_bits())` 为键缓存未缩放边界（`scale = 1.0` 下的 `Rect`）。
   - 命中时仅对四个坐标乘以 `scale` 返回，避免重复解析字形轮廓与变体轴坐标。
3. **项 3（`latin_word_cuts` 跳过非有限宽度的音节 shaping）**：
   - 在 `src/layout/paragraph_shaping_stage.rs` 的 `latin_word_cuts` 中，当 `!measure.is_finite()` 时，任何有限宽度的音节均不可能满足 `advance > measure`，直接将 `syllable` 映射为 `range.start() + *x` 返回（输入 `syllable` 已排序去重，直接保持有序无重复，跳过 `HashSet` 与逐音节 `shape()` 调用）。
   - 当 `measure.is_finite()`（动态窄宽路径）时保持原有行为完全不变。

## 验证

每完成一项即执行：

- `cargo test -p tiqian --lib` 与 `cargo test -p tiqian-tests --test tiqian` 验证行为与 fixture golden 零差异。
- 固定参数测量冷路径耗时（不带 `--count-allocations`）：
  `target\release\paragraph-layout-bench.exe --annotation-cold --widths 672 --warmup 5 --iterations 50`
- 固定参数测量冷路径内存分配（带 `--count-allocations`，不采信其耗时）：
  `target\release\paragraph-layout-bench.exe --annotation-cold --count-allocations --widths 672 --warmup 2 --iterations 5`
- 全部完成后运行 `cargo test --all-targets`、`no-std` 测试、`git diff --check`，并与本轮基线二进制交替计时（A/B/A/B）。

## 性能记录

测量条件：默认关闭 `debug-info`，`--annotation-cold --widths 672`，每页 47 次布局（82 行、2,057 clusters）。耗时取无计数运行的 `layout min` / `median`（`warmup=5, iterations=50`）；内存分配取 `--count-allocations` 运行的中位数（`warmup=2, iterations=5`）。

| 阶段 | layout min (ms/页) | layout median (ms/页) | result_drop min (ms/页) | alloc_calls | realloc_calls | allocated_bytes (B) | window_live_bytes (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 冷路径基线 | 34.051 | 34.405 | 0.063 | 212,294 | 49,484 | 263,431,869 | 4,183,635 |
| 1. `DemoFontFace` 缓存 `ShaperData` / `ShaperInstance` | 11.131 (-67.3%) | 11.282 (-67.2%) | 0.054 | 120,498 (-43.2%) | 17,297 (-65.0%) | 17,735,461 (-93.3%) | 4,183,635 |
| 2. `DemoFontFace` 缓存 `glyph_bounds` | 7.281 (-78.6%) | 7.417 (-78.4%) | 0.054 | 120,498 (-43.2%) | 17,297 (-65.0%) | 17,735,461 (-93.3%) | 4,183,635 |
| 3. `latin_word_cuts` 跳过非有限宽度音节 shaping | 7.334 (-78.5%) | 7.434 (-78.4%) | 0.054 | 120,368 (-43.3%) | 17,203 (-65.2%) | 17,731,425 (-93.3%) | 4,183,635 |

> 说明：项 3 跳过 `latin_word_cuts` 中的临时 `HashSet` 与 `syllable_bounds` 分配（减少 130 次 `alloc_calls` 与 94 次 `realloc_calls`）；音节本身的 shaping 原本会被 `shape_paragraph` 后半段按 `cuts_by_segment` 切分时复用缓存，因此总 shaping 次数与耗时基本持平。

同时间窗口下与本轮基线二进制交替计时（A/B/A/B，无计数，`--annotation-cold --widths 672 --warmup 5 --iterations 50`）：

| layout（ms/页） | 基线 A1 | 优化后 B1 | 基线 A2 | 优化后 B2 |
| --- | ---: | ---: | ---: | ---: |
| min | 34.090 | 7.223 (-78.8%) | 33.848 | 7.221 (-78.7%) |
| median | 34.510 | 7.426 (-78.5%) | 34.509 | 7.357 (-78.7%) |

本轮冷路径 `layout min` 下降 **78.7%**（`~34.0 ms → 7.22 ms`，提速 **4.7×**），`alloc_calls` 下降 **43.3%**（`212,294 → 120,368`），`realloc_calls` 下降 **65.2%**（`49,484 → 17,203`），`allocated_bytes` 下降 **93.3%**（`263.4 MB → 17.7 MB`）。

## 回滚

三项改动均为缓存与早退短路，不改变任何排版规则或公开 API；任意一项如需回退，撤销对应提交或改动即可恢复原有行为。

## 状态

实施与验证完成（`cargo test --all-targets`、`no-std` 29 项单元测试、`git diff --check` 全部通过）。

1. `DemoFontFace` 缓存 `Arc<ShaperData>` 与按字重缓存 `ShaperInstance`，消除重复解析 GSUB/GPOS 表带来的 58.8% CPU 与 ~245 MB/页临时分配。
2. `DemoFontFace` 按 `(glyph_id, weight.to_bits())` 缓存未缩放的 `glyph_bounds`，冷路径 `layout min` 再降 34.6%。
3. `latin_word_cuts` 在 `!measure.is_finite()` 时跳过 `HashSet` 与逐音节测量，减少 130 次堆分配与 94 次 realloc。
