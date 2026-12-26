# tiqian 布局性能优化设计基线

> 状态：P0、P1、P2-A、P3 已实施。P2-B 连续存储原型和 P2-C 动态塑形缓存已撤回。冷路径耗时改善，留存与峰值增加仍需跟踪。
>
> 日期：2026-12-20
>
> 关联任务：[layout-performance-tasks.md](layout-performance-tasks.md)
>
> 性能记录：[2026-12-20-perf-tiqian-parley-layout.md](../iteration/2026-12-20-perf-tiqian-parley-layout.md)

本文档保存 `tiqian` 与 Parley 对照后的布局性能优化范围、优先级、约束和验收方式。后续上下文丢失时以本文档为入口；实施过程中如需要改变设计或范围，先更新本文档和任务清单，再修改代码。本文档与上游同步无关，不更新 `docs/tracking*`。

## 1. 背景与基线

在 `tiqian-rs` 侧建立的等价基准直接比较 `tiqian` 0.11.0 与 crates.io `parley` 0.11.1，不使用两个 `tiqian` 版本互相对照。两边使用同一份思源黑体 / Inter 字体字节、同一文本、16 px 字号、26 px 行高、`zh-Hans` locale 和相同宽度配置。

断行策略已确认：

- Parley 0.11.1 的 `line_break.rs` 使用 Greedy line breaking；
- `tiqian` 基准显式使用 `GreedyLineBreaker::default()`，没有启用 `LookaheadLineBreaker` 或 `ParagraphDpLineBreaker`；
- 断行算法为 greedy 对 greedy，差异不来自一方使用 DP 或 lookahead。

早期探索数据如下，使用旧计时方式，Parley 混排西文当时使用思源黑体。正式对照以性能记录第 4、5 节为准：

| 场景 | tiqian | parley | 观察 |
| --- | ---: | ---: | --- |
| 448 字正文首次布局 | 584.644 µs / 6,621 次分配 | 74.591 µs / 74 次分配 | 首次 annotation、塑形和布局综合成本较高 |
| 448 字正文连续改宽 | 61.328 µs / 209–291 次分配 | 2.217 µs / 0 次分配 | 热重排无重复塑形，但分配和布局前处理较多 |
| 448 字正文同宽重排 | 65.445 µs / 291 次分配 | 2.123 µs / 0 次分配 | 结果构建和中间缓冲未复用 |
| 4 字标签首次布局 | 10.331 µs / 182 次分配 | 1.919 µs / 10 次分配 | 存在与文本长度无关的固定开销 |
| 四倍正文首次布局 | 2234.450 µs / 25,871 次分配 | 291.456 µs / 208 次分配 | 长文本成本随簇和数据量放大 |
| 448 字正文零宽度 | 403.575 µs / 2,887 次分配 / 58 次塑形 | 11.087 µs / 8 次分配 | 极窄行动态塑形和分配偏高 |

热重排的 `tiqian` 塑形调用为 0，metrics 调用为 1–3 次，说明当前主要优化空间在布局准备、宽相关计算、临时缓冲、结果装配和内存分配，不在重复的 HarfRust 塑形。Parley 热重排分配为 0 的部分原因是其复用 `Layout` 和内部缓冲；`tiqian` 当前每次调用接收新的或克隆的 `LayoutInput` 并返回新的 `LayoutResult`，公开调用方式本身也带来分配成本。

完整数据、测量方法和限制见性能基线文档。两边后端的 HarfRust / Skrifa 版本不同，且 `tiqian` 保留 CLREQ 标点、自动间距、避头尾和非末行 justification 等默认语义，因此总耗时是平台级对照，不把全部差异视为单一算法差异。

## 2. 目标

1. 在不改变现有排版输出、公开 API 和 feature 组合的前提下，降低 `tiqian` 布局的耗时和分配次数；
2. 优先改善热重排和固定开销，再处理首次布局分配与零宽度动态塑形；
3. 保留 `tiqian` 的 CLREQ 默认排版语义，不通过关闭标点压缩、自动间距、避头尾或 justification 来换取性能；
4. 所有优化以同一台机器、同一输入、同一版本配置和同一份对照基准验证，并与 Parley 直接比较，不做 `tiqian` 自身版本间的无基线对比；
5. 每个阶段可独立验证和回退，避免把多项改动混在一个无法判断贡献的结果里。

## 3. 范围与非目标

### 包含

- P0：逐阶段剖析当前布局路径，建立耗时和分配点清单；
- P1：清理热路径显式克隆和无条件中间构造，复用宽无关的基础 prep、标点几何、预算和派生索引；
- P2：引擎内复用中间缓冲、改进字形存储和查表、优化极窄/零宽度动态塑形；
- P3：新增可复用的布局结果入口 `layout_into`，在调用方持有的 `LayoutResult` 上复用结果容器容量。

### 不在本轮范围

- 不修改既有 `layout()` 签名、`tiqian` 公开数据模型或 `LayoutResult`/`LayoutOutput` 字段；P3 新增方法已单独确认；
- 不改变布局算法和排版规则，不解决 `tiqian-rs` 与 Parley 的输出语义差异；
- 不做多线程并发、GPU 渲染或窗口帧耗时优化；
- 不修改 `tiqian-demo`、`tiqian-tests` 和 `tiqian-rs` 与 Parley fork 的兼容实现，除非后续任务明确要求；
- 不新增无界缓存，不把缓存扩大到所有宽度或所有历史段落；
- 不修改既有 roadmap 文件。

## 4. 设计原则与约束

1. **语义优先**：fixture golden、现有回归测试、行覆盖、字形位置和编辑器查询结果保持中性；性能收益不能以输出变化换取。
2. **缓存必须有界且可失效**：宽无关数据可以放进 annotation 或 `ShapedPrep`；依赖行宽、禁则档位、hanging、自动间距抑制范围和行内配置的数据必须按实际依赖区分键或失效条件。
3. **先剖析再改动**：P0 的逐阶段数据决定 P1/P2 内部先后；不凭函数名猜测热点。
4. **公开 API 保持稳定**：P0–P2 不改公开结构字段和签名；字形索引保留 `HashMap<TextRange, Vec<Glyph>>`。P3 新增方法单独记录 ADR。
5. **分配与计时分开**：正式耗时使用不安装计数分配器的二进制；分配统计使用独立计数二进制，计数运行的耗时不能混入性能比较。
6. **兼容 `no_std + alloc`**：内部实现不得依赖 `std` 专属容器或线程设施；保持 `debug-info` 开关下的编译和诊断数据语义。
7. **内存有界**：引擎内暂存缓冲只复用固定规模或按上次布局规模复用的中间容器，不随历史调用无限增长。
8. **注释中文**：所有新增和修改代码的注释使用中文。

## 5. 阶段设计

### P0：逐阶段剖析与分配点清单

目标：把当前 448 字正文约 61–65 µs 的热重排，以及约 585 µs 的首次布局，拆成可解释的阶段成本。

建议在基准或临时诊断构建中分离测量：

1. annotation cache key 构造与查找；
2. `build_layout_prep`；
3. `finish_layout_prep`；
4. `plan_paragraph_lines`；
5. `finish_paragraph_layout` 中的行调整与 justification；
6. `assemble_paragraph_layout` 的结果装配和对象释放。

同时记录每个阶段的主要分配次数、累计申请字节和相对峰值。诊断计时不进入正式 release 路径；可以使用基准私有计时或仅诊断构建启用的开关，保持现有生产 API 不变。

完成标准：

- 给出各阶段占热重排和首次布局的比例；
- 列出高频分配点和对应容器/克隆语义；
- 确认 P1/P2 的具体实施顺序；
- 不改变布局结果和公开 API。

### P1：低风险清理与宽无关 prep 复用

#### P1-A 热路径所有权和显式克隆清理

优先处理所有权可以显式移动、且行为不变的地方：

- `assemble_paragraph_layout` 中 `prep.input.clone()`：评估让装配请求拥有或拆分出 `prep.input`，直接把输入移入 `LayoutResult`；
- `finish_layout_prep` 中 `attached_punctuation_boundary.geometry.clone()` 和 `trailing_glue_by_cluster.clone()`：先检查后续使用，能移动则不复制；
- 审查每次布局中明确无后续使用的 `.clone()`、重复构造的空集合和一次性的中间结构；
- `to_width_independent_annotation_key` 目前会克隆文本样式、spans、decorations、ruby、inline boxes 等字段。该类型属于公开类型，先记录它在热重排和短标签固定开销中的占比，再决定是否做内部借用查找或共享字段优化，不直接改变公开字段。

验收重点：几何签名不变；同一次基准运行中热重排分配次数和耗时下降；短标签固定开销有改善；不引入新的缓存生命周期。

#### P1-B 复用宽无关基础 prep

当前 `ShapedPrep` 已缓存塑形和部分标点基础表，但 `finish_layout_prep` 每次布局仍会构造或复制部分派生数据。建议：

1. 按实际依赖把 `finish_layout_prep` 的数据拆成宽无关部分和宽相关部分；
2. 宽无关部分放回 `WidthIndependentParagraphAnnotation` 或 `ShapedPrep` 缓存，例如不依赖行宽的标点基础几何、索引和派生集合；
3. 只依赖 `measure`、`resolved_kinsoku`、hanging、行长网格、空白策略或行内配置的部分保留在每次布局，按其依赖配置正确失效；
4. 检查 `PunctuationGeometryLedger::from_shaped_prep` 的无条件 `punctuation_budgets` 复制；没有实际裁剪、自动间距或行内对象修改时采用只读共享或延迟复制，写入时才创建局部副本；
5. 评估让 `ParagraphLayoutPrep` 的宽无关部分借用缓存数据，只保留较少的宽相关字段和本次布局输出。

验收重点：320/480/640、零宽度、无界宽度、不同禁则/空白配置、行内对象、ruby、`debug-info` 开启和关闭均保持既有输出；fixture golden 回归通过；热重排的耗时、分配次数和累计字节均优于 P0/P1-A 基线。

### P2：结构性减少分配

#### P2-A 引擎内复用中间缓冲

`ParagraphLayoutEngine` 已接收 `&mut self`，可保存布局阶段的可复用暂存区，例如行规划、行调整、白空间处理和装配前的 Vec/HashMap。只把最终需要交给 `LayoutResult` 的数据移出，其余缓冲在下一次布局时清空复用。

约束：

- 不改变公开 API 和 `LayoutResult` 字段；
- 引擎保持 `Send + Sync`；
- 暂存区规模有界，不在历史宽度之间无限保留缓冲；
- 递归重试、`debug-info` 开关和不同行宽切换路径都要验证。

#### P2-B 连续字形存储评估（原型撤回）

当前公开的 `ShapedGlyphIndexes.glyphs` 和 prep 字段维持 `HashMap<TextRange, Vec<Glyph>>`。连续数组原型保存簇的首尾索引，但字形可能按 A、B、A 交错出现，范围查询会错误包含 B 的字形。原型还改变公开字段和 `build_glyph_runs` 参数，已从交付路径撤回。

后续若重新评估，需提出不改变公开字段的内部索引方案，并覆盖跨 run 的非连续字形。当前只按簇数预留 map 容量。

#### P2-C 极窄和零宽度动态塑形（缓存已撤回）

缓存关闭对照后，按用户决策移除每条 annotation 的动态塑形结果缓存。保留原动态塑形条件，极窄宽度和技术断行仍按实际宽度重新塑形。重复零宽度恢复后端请求，以避免偶发窄宽度测量留下长期缓存。实验和冷路径复核见统一性能记录。

### P3：公开结果复用能力（已实施）

完成 P2 后，`body same` 当前约 45.2 µs，Parley 约 2.14 µs，仍有约 21 倍差距，因此继续评估结果是合理的。

建议采用**新增能力、默认路径不变**的设计：

- 新增 `ParagraphLayoutEngine::layout_into(&mut self, input: LayoutInput, result: &mut LayoutResult)`；
- `layout_into` 复用 `result` 中的 `clusters`、`glyph_runs`、`lines` 和 `LayoutOutput` 大集合的容量，清空后用本次输出填充；不改变现有 `LayoutResult` / `LayoutOutput` 字段类型；
- 现有 `layout()` 保持签名和结果所有权，内部调用同一路径并返回新的结果，不牺牲兼容性；
- 缓冲由调用方持有，引擎不保留历史结果；容量按需增长，较短的后续输入可能沿用较大容量；
- 兼容性范围：新增公开方法，现有调用方不需要修改；`LayoutResult` 可继续按原方式使用；需要覆盖 `debug-info`、空文本、失败/回退路径和复用后旧数据不残留；
- 回滚：移除新增方法并把 `layout()` 恢复为当前构造路径即可，不涉及持久化数据。

该设计已由用户确认并完成实现，见 ADR R0017 与性能迭代文档；`layout_into` 不改变 `layout()` 兼容路径。

## 6. 验证方案

### 功能与回归

每个实施阶段至少运行：

```shell
cargo test -p tiqian --lib
cargo test -p tiqian-tests --test layout_fixture_golden_test
cargo test --all-targets
cargo test -p tiqian --lib --no-default-features --features no-std
cargo check -p tiqian --no-default-features --features std
cargo test -p tiqian-tests --no-default-features --features no-std
git diff --check
```

涉及 `debug-info` 的改动同时检查开启和关闭配置；涉及公开模型或新增 API 的改动必须同步补充 ADR 和迭代文档。

### 性能验证

使用现有的直接对照基准，保持同一字体字节、文本、样式、宽度和 greedy 断行配置：

```shell
cargo run -p tiqian-bench --release --bin parley-compare-bench -- --csv target/perf-timing.csv
cargo run -p tiqian-bench --release --bin parley-compare-count > target/perf-count.csv
```

评测指标参考 [2026-12-08-perf-layout-stage-caching-and-lookup.md](../iteration/2026-12-08-perf-layout-stage-caching-and-lookup.md) 的记录方式，每个阶段记录：

- `first`、`resize`、`same`、`zero`、`unbounded` 的 layout min / median 和 `result_drop` min / median；
- `alloc_calls`、`realloc_calls`、`allocated_bytes`、`window_live_bytes`，并补充 `peak_bytes`、`net_bytes`；
- `tiqian` 的 shapes、metrics 调用次数；
- 原文覆盖、行数、簇数、字形数和改宽恢复 480 px 的几何检查结果；
- 基线、当前状态和 Parley 使用同一指标集，数据持续追加到 [2026-12-20-perf-tiqian-parley-layout.md](../iteration/2026-12-20-perf-tiqian-parley-layout.md)。

方向性验收目标：

- P1 完成后，热重排和短标签固定开销的耗时、分配次数相对基线下降，输出不变；
- P2 完成后，热重排进一步下降，首次布局分配次数下降，零宽度重复测量成本按是否实施 P2-C 单独评估；
- 不预设未经验证的绝对性能预算，具体目标由 P0 的逐阶段结果确定。

## 7. 风险与回滚

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| 宽相关数据被错误缓存 | 行宽、禁则或悬挂行为在不同宽度下变化 | 按实际依赖拆分缓存键；覆盖 320/480/640、零宽度、无界、不同空白/行内配置；golden 回归 |
| 隐藏的公开 API 依赖被内部类型改动破坏 | 下游编译失败或回放结果变化 | P0–P2 优先只改私有实现；涉及公开类型先单独确认 |
| 暂存缓冲无界增长 | 极端文本后常驻内存升高 | 只保留有限规模或按上限清理；异常大文本测试 |
| 字形存储重排破坏多字形簇 | 连字、替换字形或回放位置变化 | 用固定字体样张、连字、fallback、halt 和回放测试对照 |
| 诊断探针进入生产路径 | release 耗时变化或热路径分支 | 仅临时构建或基准私有启用；完成剖析后移除生产路径探针 |
| 计时受背景负载影响 | 结论漂移 | 交替轮次运行；计时与分配分开；同窗口复测并同时看比值与四分位数据 |

每个阶段使用独立改动集验证，可以单独回退；本方案不涉及数据迁移或布局输入格式变化。P3 已按确认后的 API 设计实施并记录回滚方式。

## 8. 当前状态与下一步

- P2-A 行规划、行调整和装配暂存区已接入。
- P2-B 连续字形数组与首尾索引因非连续簇归组和公开字段变化而撤回。当前按簇数预留 map 容量。
- P2-C 动态塑形缓存已按用户决策撤回，恢复每次按实际宽度塑形。
- P3 新增 `layout_into`。同宽重排与 `layout()` 相比，逐批总耗时中位数约 −4.2%，累计申请字节约 −64.9%，峰值约 −78.9%。首次布局的窗口存活量由 470,667 B 增至 517,667 B（+10.0%），正文同宽重排均为 96,601 B。
