# 2026-12-20 perf Vec 初始容量与选择性 SmallVec 优化

## 目标与范围

在 `de1f58ea03d84579bdfddd048d315d66d46c7ff4` 基线上应用 Vec 初始容量优化 V1，并在 V1 基础上追加选择性 SmallVec 优化 SH。

V1 包含 VG 的两个字形索引优化，并补充七处短生命周期或通常只产生少量元素的 Vec 初始容量设置。SH 只替换经过独立实验验证的短数组，不替换公开布局结果模型中的大型 Vec。

目标是减少冷路径的累计堆申请、窗口净额和高频短数组分配，同时验证 SmallVec 的内联存储和容器尺寸变化是否会抵消这些收益。改动保持布局算法、公开布局数据模型和输出行为不变。

## 设计

### V1

| 文件 | 改动 |
| --- | --- |
| `src/layout/width_independent_annotation_cache.rs` | 字形索引 value 首次插入使用 `Vec::with_capacity(1)` |
| `src/core/layout_result_replay_index.rs` | replay 字形索引 value 首次插入使用 `Vec::with_capacity(1)` |
| `src/layout/cluster_role_resolution.rs` | cluster range 输出初始容量设为 1 |
| `src/layout/line_break_planning_stage.rs` | 局部 font metric resolution 批次初始容量设为 1 |
| `src/layout/line_breaker.rs` | greedy、lookahead 的常见输出缓冲初始容量设为 1 |
| `src/layout/line_geometry_stage.rs` | GlyphRun 输出初始容量设为 1 |
| `src/layout/paragraph_shaping_stage.rs` | shaping segment 输出初始容量设为 1 |

### SH

SH 使用 `smallvec 1.16.6` 的 `union` 特性，只应用于实验中长度较短且元素较小的容器。

| 文件 | 改动 |
| --- | --- |
| `src/core/text.rs` | `ScalarIndex.byte_boundaries` 使用 `SmallVec<[u32; 4]>` |
| `src/layout/line_geometry_stage.rs` | 行几何短 `f32` 临时数组使用 `[f32; 4]`，run 簇引用使用 `[&Cluster; 2]` |
| `src/layout/paragraph_shaping_stage.rs` | shaping 分段使用 `[TextRange; 2]`，音节边界使用 `[i32; 4]` |
| `src/layout/justifier.rs` | tiers 使用 `[i32; 4]` |
| `src/layout/line_measurement.rs` | tiers 使用 `[i32; 4]` |
| `src/layout/line_repair.rs` | tiers 使用 `[i32; 4]` |

大型公开布局对象和字段保持 Vec，包括 `LayoutResult`、`GlyphRun.glyphs`、`LineBox` 和 `Cluster`。不把全量 SmallVec 方案带入生产路径，避免对象尺寸和栈占用按嵌套层级放大。

## 兼容性

- 公开类型和函数签名保持不变。内部私有字段和私有函数的容器类型发生变化。
- 布局规则、断行、字簇、字形和 replay 内容保持不变。
- 依赖中新增固定版本 `smallvec = 1.16.6`，启用 `union`。该依赖默认支持 `no_std`。
- V1 的 Vec 初始容量修改不改变超过初始容量后的增长策略。
- 回滚方式是撤销本迭代涉及的 V1 和 SH 修改。

## 验证计划

### 行为验证

1. `cargo check --all-targets --release`
2. `cargo test -p tiqian --lib`
3. `cargo test -p tiqian-tests --test layout_fixture_golden_test`
4. `cargo test --all-targets`
5. `cargo test -p tiqian --lib --no-default-features --features no-std`
6. `cargo test -p tiqian-tests --no-default-features --features no-std`

### 性能验证

保持此前 perf 迭代的 release 配置、字体、demo 样张和 `paragraph-layout-bench` 参数。计时和分配分开运行，计数模式的耗时不纳入比较。

| 类别 | 命令参数 |
| --- | --- |
| 常规热路径 | `--widths 672,360,960 --warmup 30 --iterations 300` |
| replay | `--replay --widths 672 --warmup 30 --iterations 300` |
| cluster query | `--cluster-queries --widths 672 --warmup 30 --iterations 300` |
| annotation cold | `--annotation-cold --widths 672 --warmup 5 --iterations 50` |
| fresh engine | `--fresh-engine --widths 672 --warmup 5 --iterations 50` |
| 分配统计 | `--count-allocations --widths 672 --warmup 10 --iterations 30` |
| 冷路径分配统计 | `--annotation-cold --count-allocations --widths 672 --warmup 2 --iterations 5` |
| fresh engine 分配统计 | `--fresh-engine --count-allocations --widths 672 --warmup 2 --iterations 5` |

## 基线

历史基线取自前几轮 perf 迭代文档，数值按各文档记录的 `layout min` / `median` 和分配中位数整理。

| 阶段 | layout min | layout median | alloc calls | realloc calls | allocated bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| 第一轮终点 | 0.592 ms | 0.610 ms | 8,892 | 727 | 2,103,892 B |
| 第二轮终点 | 0.403 ms | 0.413 ms | 5,118 | 354 | 1,692,484 B |
| 第三轮终点 | 0.362 ms | 0.369 ms | 4,549 | 338 | 1,547,314 B |
| 当前 V0 基线 | 0.322 ms | 0.328 ms | 4,537 | 350 | 1,359,629 B |
| 当前 V1 | 0.324 ms | 0.330 ms | 4,537 | 417 | 1,342,749 B |
| 当前 SH | 0.314 ms | 0.329 ms | 4,097 | 417 | 1,339,445 B |

不同轮次的绝对计时受构建和系统负载影响。V1 与 SH 的同窗口 A/B 结果优先级更高。

## 实施记录

已将 V1 应用到当前工作区，并在其基础上追加 SH。V1 源码改动为 7 个文件、9 处。SH 追加 6 个源码文件，其中 `src/core/text.rs`、`src/layout/line_geometry_stage.rs` 和 `src/layout/paragraph_shaping_stage.rs` 包含容器类型变化。`Cargo.toml` 与 `Cargo.lock` 因 SH 引入 `smallvec 1.16.6`。

### 行为验证

| 验证 | 结果 |
| --- | --- |
| `cargo check --all-targets --release` | 通过，V1 阶段和 SH 阶段均通过 |
| `cargo test -p tiqian --lib` | 35 passed |
| `cargo test -p tiqian-tests --test layout_fixture_golden_test` | 1 passed，包含 57 项 fixture |
| `cargo test --all-targets` | 1380 passed |
| `cargo test -p tiqian --lib --no-default-features --features no-std` | 35 passed |
| `cargo test -p tiqian-tests --no-default-features --features no-std` | 通过 |
| `git diff --check` | 通过 |
| 文档风格检查 | 通过 |

V1 与 SH 的 benchmark 输入输出计数保持一致。两者均为 47 次布局、82 行、1,890 个字簇和 2,579 个字形。

### SH A/B 性能对比

SH 与 V1 使用独立 release 二进制，在同一时间窗口随机交错运行，每组 12 次。计时不启用分配计数。耗时取每次程序输出的样本中位数，再对 A/B 样本取中位数。相对变化以 SH 相对 V1 计算，负数表示 SH 更快。

| 场景 | 指标 | V1 | SH | 变化 |
| --- | --- | ---: | ---: | ---: |
| 热路径 672px | layout | 0.3360 ms | 0.3345 ms | −0.5% |
| 热路径 360px | layout | 0.4000 ms | 0.4000 ms | 0.0% |
| 热路径 960px | layout | 0.3280 ms | 0.3270 ms | −0.3% |
| 热路径 672px | total | 0.4020 ms | 0.4010 ms | −0.2% |
| replay | layout | 0.3410 ms | 0.3500 ms | +2.6% |
| replay | replay | 0.2275 ms | 0.2265 ms | −0.4% |
| replay | total | 0.6645 ms | 0.6720 ms | +1.1% |
| cluster query | layout | 0.3215 ms | 0.3290 ms | +2.3% |
| cluster query | query | 0.0750 ms | 0.0740 ms | −1.3% |
| cluster query | total | 0.4620 ms | 0.4690 ms | +1.5% |
| annotation cold | layout | 2.4070 ms | 2.4490 ms | +1.7% |
| annotation cold | total | 2.4895 ms | 2.5305 ms | +1.6% |
| fresh engine | layout | 2.4390 ms | 2.4795 ms | +1.7% |
| fresh engine | total | 2.5210 ms | 2.5625 ms | +1.6% |

SH 对 V1 的热路径变化很小。replay、cluster query 和冷路径出现轻微退化，不能据此宣称稳定吞吐量收益。

### SH 分配对比

| 场景 | 指标 | V1 | SH | 变化 |
| --- | --- | ---: | ---: | ---: |
| 热路径 672px | alloc calls | 4,537 | 4,097 | **−9.7%** |
| 热路径 672px | realloc calls | 417 | 417 | 0.0% |
| 热路径 672px | allocated bytes | 1,342,749 B | 1,339,445 B | −0.2% |
| 热路径 672px | window live | 519,727 B | 519,727 B | 0.0% |
| annotation cold | alloc calls | 46,592 | 41,596 | **−10.7%** |
| annotation cold | realloc calls | 2,752 | 2,426 | **−11.9%** |
| annotation cold | allocated bytes | 5,879,173 B | 5,833,941 B | −0.8% |
| annotation cold | window live | 2,699,594 B | 2,671,082 B | −1.1% |
| fresh engine | alloc calls | 46,593 | 41,597 | **−10.7%** |
| fresh engine | realloc calls | 2,756 | 2,430 | **−11.8%** |
| fresh engine | allocated bytes | 5,923,813 B | 5,878,581 B | −0.8% |
| fresh engine | window live | 2,722,634 B | 2,694,122 B | −1.0% |

SH 主要减少短数组的 alloc calls。累计申请字节和窗口净额变化很小，因为部分 SmallVec 容器在内联命中时增加了父对象的固定尺寸，且 V1 已经消除了主要 Vec 扩容浪费。

## 与前几轮 perf 的关系

V1 保留了前几轮的 Vec 容量优化结论。SH 是在 V1 上的增量实验，当前证据支持以下取舍。

- V1 更适合作为无新依赖的冷路径内存优化。
- SH 能额外减少约 10.7% 的 alloc calls，但冷路径耗时增加约 1.7%，累计申请只减少约 0.8%。
- SH 在普通热路径的耗时变化接近噪声，replay 和 cluster query 方向不一致。
- SH 没有改动大型公开布局对象，因此不会产生全量 SmallVec 方案的对象尺寸问题。

当前保留 SH，原因是它的 alloc calls 降幅稳定，且本次目标包含验证该内存分配取舍。后续若主要目标变为吞吐量，应使用实际 UI 工作负载重新评估 SH，并与 V1 保持可切换的对照。

## 回滚

撤销本迭代涉及的源码与 Cargo manifest 修改即可回到当前仓库基线。该改动没有数据迁移或缓存格式迁移要求。

## 状态

实施与验证完成。V1 与 SH 已合并到当前工作区。测试、golden、no-std、workspace 测试、性能对比和文档检查均已完成。SH 额外减少约 10.7% 的 alloc calls，累计申请减少约 0.8%，annotation-cold 耗时增加约 1.7%。当前保留 SH，后续应以实际 UI 工作负载继续观察吞吐量取舍。
