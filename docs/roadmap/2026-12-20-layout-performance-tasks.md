# tiqian 布局性能优化任务清单

> 关联设计基线：[layout-performance.md](layout-performance.md)
>
> 性能记录：[2026-12-20-perf-tiqian-parley-layout.md](../iteration/2026-12-20-perf-tiqian-parley-layout.md)
>
> 状态：P0、P1、P2-A、P3 已实施并复核；P2-B 连续字形原型和 P2-C 动态塑形缓存已撤回。冷路径复核确认耗时改善，同时仍存在留存与峰值增加。
>
> 使用方式：每完成一项更新状态与验证记录；范围或设计变化先改设计基线，再改本清单。截至 P2-A，未勾选项均为尚未实施的扩展项或待补测量；每阶段验证矩阵已回填。

## 前置基线（已完成）

- [x] 建立 `tiqian` 0.11.0 与 crates.io `parley` 0.11.1 的直接等价基准：
  - [x] 同一字体字节、文本、字号、行高、locale 和宽度配置；
  - [x] 计时与分配统计分成独立二进制；
  - [x] 显式固定 `GreedyLineBreaker::default()`，确认 Parley 侧也是 Greedy line breaking；
  - [x] 记录首次、连续改宽、同宽、零宽度、无界、纯西文和双字体回退数据；
  - [x] 几何覆盖、字形数和改宽恢复检查通过。
- [x] 生成性能评估报告：`docs/iteration/2026-12-20-perf-tiqian-parley-layout.md`。

## 阶段 P0：逐阶段剖析与分配点清单

- [x] 在基准或临时诊断构建中分离测量以下阶段，不把探针带入生产 release 路径：
  - [x] annotation cache key 构造和查找；
  - [x] `build_layout_prep`；
  - [x] `finish_layout_prep`；
  - [x] `plan_paragraph_lines`；
  - [x] `finish_paragraph_layout` 中的行调整与 justification；
  - [x] `assemble_paragraph_layout` 结果装配和释放。
- [x] 记录文字覆盖和分配点：
  - [x] 448 字正文热重排（320/480/640、同宽、零宽度、无界）；
  - [x] 448 字正文首次布局；
  - [x] 4 字短标签首次布局和热重排；
  - [x] 四倍正文；
  - [x] 纯西文和双字体回退。
- [x] 汇总各阶段在总耗时、分配次数、累计字节和峰值中的占比（耗时与逐阶段分配探针均已完成，已移除探针）。
- [x] 根据数据确认 P1/P2 内部实施顺序，更新设计基线和报告。
- [x] 验证：现有几何、行数、字形数和 fixture golden 不受影响；无生产 API 变更。

## 阶段 P1-A：热路径所有权和显式克隆清理

- [x] 整理 `assemble_paragraph_layout` 的 `prep.input.clone()` 路径：
  - [x] 保留 `ParagraphLayoutPrep.input: LayoutInput`，装配借用结束后直接移动输入。
  - [x] 公开兼容装配入口保留借用克隆，不改变外部调用签名。
- [x] 审查 `finish_layout_prep` 中可移动的复制：
  - [x] 保留公开 `attached_punctuation_boundary` 与 trailing glue，预算表由 Arc 共享；
  - [x] 直接修改本次 `base_geometry`，取消可空槽位；
  - [x] 保留必要的公开结构兼容语义。
- [x] 审查热路径中的重复中间构造和空集合构造，保留必要行为（完成行内对象挂接快速路径和几何初始化次序整理）。
- [x] 测量 `to_width_independent_annotation_key` 在短标签和长文本中的固定开销；P0 显示约 0.2–0.4 µs，不修改公开字段。
- [x] 验证：布局输出和 fixture golden 一致；热重排分配字节和峰值下降；首次布局少量缓存开销已记录。
- [x] 记录实施前后的基准数据和未覆盖项。

## 阶段 P1-B：复用宽无关基础 prep

- [x] 完成 `finish_layout_prep` 的关键依赖分析，确认标点预算、行内对象挂接和 `LineMeasurement` 的适用条件（其余 prep 字段拆分待继续）：
  - [x] 行宽、行长网格；
  - [x] `resolved_kinsoku` / hanging；
  - [x] 空白模式和自动间距抑制范围；
  - [x] 行内对象、行内盒、ruby 和装饰；
  - [x] `debug-info` 开关。
- [x] 将确认宽无关的数据缓存到 `ShapedPrep`（`LineMeasurement`、`shrink_opportunities`）并共享标点预算 Arc。
- [x] 审查 `PunctuationGeometryLedger::from_shaped_prep` 的预算复制：
  - [x] 无修改时使用 Arc 共享，写入时 `Arc::make_mut` 延迟复制；
  - [x] 无 attached inline 标点时消耗当前 ledger，避免整张克隆；
  - [x] 保持裁剪、自动间距和行内对象行为。
- [x] 复核 `ParagraphLayoutPrep` 所有权：保留公开值类型；按需共享、借用和移动，避免额外输入克隆。
- [x] 使用现有回归覆盖 320/480/640、零宽度、无界宽度、禁则/hanging、自动间距抑制范围、行内对象、行内盒、ruby、装饰及 `debug-info` 开关。
- [x] 验证：fixture golden、库测试、集成测试、no-std 检查通过；热重排分配字节/峰值较基线下降，输出不变。
- [x] 记录基准数据和未覆盖项。

## 阶段 P2-A：引擎内复用中间缓冲

- [x] 设计 `ParagraphLayoutEngine` 内部暂存区 `LinePlanningScratch`（行规划第一批）：
  - [x] 覆盖行规划配置容器，行调整/空白/装配前阶段待继续；
  - [x] 最终输出数据仍移入 `LayoutResult`；
  - [x] 保持 `Send + Sync`；
  - [x] 暂存区清空复用，容量可能保留历史高值，不保留历史布局结果。
- [x] 接入行规划路径并验证连续改宽、重复同宽、零宽度和无界宽度。
- [x] 覆盖 `debug-info` 开关及 no-std 构建。
- [x] 验证：输出不变；热重排分配次数和累计字节下降；无无限增长的布局结果缓存；新增少量引擎内暂存内存已记录。
- [x] 记录基准数据和未覆盖项。
- [x] 将暂存区扩展到行调整、空白处理和装配前阶段（新增 `LayoutScratch`，复用 trimmed advances、justify delta、justification plans 和自动间距裁边 map）。

## 阶段 P2-B：连续字形存储和紧凑簇索引（原型撤回）

- [x] 复核发现首尾紧凑索引会将交错簇 A、B、A 的 B 收进 A，并改变公开字段和 `build_glyph_runs` 签名。已恢复按簇分组和原有类型，加入交错簇回归。
- [x] 保留按簇数预留索引容量；正文首次分配 6,309 次。旧连续存储原型的分配收益不计入现状。
- [ ] 若继续探索连续存储，先确认兼容方案，覆盖跨 run 和非连续字形。

## 阶段 P2-C：极窄和零宽度动态塑形（缓存已撤回）

- [x] 完成四组缓存开关对照，确认重复零宽度收益和首次留存成本。
- [x] 按用户决策移除动态塑形缓存字段及读写分支，保留原动态塑形规则。
- [x] 在迭代文档中记录实验结论，重新采集撤回后的单段和多段冷路径。
- [x] 全量测试与基准严格 Clippy 通过。

## 阶段 P3：可复用布局结果或共享输出数据（已完成）

- [x] 在完成 P1/P2 后重新评估与 Parley 的持续改宽差距：当前 `body same` 约 45.2 µs，Parley 约 2.14 µs，约 21 倍。
- [x] 形成公开 API / 数据所有权设计，明确：
  - [x] 新增 `ParagraphLayoutEngine::layout_into(&mut self, input, &mut LayoutResult)` 的兼容范围，现有 `layout()` 不变；
  - [x] 复用 `LayoutResult` / `LayoutOutput` 内部 Vec 容量，不改变现有字段类型；
  - [x] 缓冲随调用方结果存活，按需扩容；引擎不保留历史结果。
- [x] 用户确认 API 形态和覆盖所有权语义后实施 `layout_into`。
- [x] 复用 `clusters`、`glyph_runs`/glyph 缓冲、`lines` 和 `LayoutOutput` 容器，新增 `*_into` 内部写入路径；保持 `layout()` 和字段类型不变。
- [x] 新增 `layout_into_reuse_test` 覆盖空文本、截断、回退输入、连续复用、旧数据清理和 `debug-info` 对比。
- [x] `body reuse` 相对同轮 `same`，按批次计入释放后总时间 min / median 均约 −4.2%，累计请求字节 −64.9%，增量峰值 −78.9%。
- [x] 新增 ADR R0017，记录 API、所有权语义、复用范围和回滚方式。

## 每阶段验证矩阵

- [x] `cargo test -p tiqian --lib`
- [x] `cargo test -p tiqian-tests --test layout_fixture_golden_test`
- [x] `cargo test --all-targets`
- [x] `cargo test -p tiqian --lib --no-default-features --features no-std`
- [x] `cargo check -p tiqian --no-default-features --features std`
- [x] `cargo test -p tiqian-tests --no-default-features --features no-std`
- [x] 开启和关闭 `debug-info` 的相关测试（主库和 golden 均通过）
- [x] 计时与分配计数分别运行，记录 tiqian / parley 交替轮次对比
- [x] 原文覆盖、行数、字形数、320/480/640 改宽恢复几何和 fixture golden 检查
- [x] `git diff --check`

## 决策/变更日志

| 日期 | 变更 | 说明 |
| --- | --- | --- |
| 2026-12-20 | 建立性能优化设计基线和任务清单 | 汇总 P0–P3 优先级、greedy 对 greedy 基线、约束和验证矩阵；尚未开始编码 |
| 2026-12-20 | 完成 P0 与 P1 第一批优化 | 完成逐阶段剖析；实施标点预算 Arc 写时复制、attached 标点消耗式解析、无行内对象快速路径和 `LineMeasurement` 复用；补齐 `result_drop`、`alloc_calls`、`realloc_calls`、`allocated_bytes`、`window_live_bytes` 等统一指标，按基线/当前状态复测并合并迭代文档，详见 `docs/iteration/2026-12-20-perf-tiqian-parley-layout.md` |
| 2026-12-20 | 完成 P1B 收缩机会缓存 | 在无 attached 标点时缓存 `shrink_opportunities` 推导结果，跳过每轮 `glue_caps`/`gap_ranges`/全簇 shrink 扫描；按统一指标复测，热重排 layout min/median 累计下降约 14–15%，分配字节约 −20%，峰值约 −24%，首次布局缓存增量已记录 |
| 2026-12-20 | 完成 P2-A 暂存区 | 接入行规划、行调整和装配暂存区，增加无注音/行内对象快速路径 |
| 2026-12-20 | P2-B 连续存储复核后撤回 | 发现公开类型变化及同簇非连续字形归组问题，恢复原映射并加入交错簇回归 |
| 2026-12-20 | 完成 P2-C 和 P3 复核 | 新增结果容器复用入口；修复换行和 Tab 缓存条件、非整数行高舍入；修订字体对照与总时间统计；数据见统一性能记录。|
