# tiqian 上游同步状态

本文件是 tiqian-rs 跟进 tiqian 上游的长期入口，记录跟进策略、当前状态和日期归档索引。每次
完成一轮同步时更新本页；完整调研、对照表、决策、实施记录和验证证据存入
`docs/tracking/<日期>-<起始短commit>-<结束短commit>.md`。

上游 ADR 是跟进排版算法和架构取舍的入口。Rust 的有意架构差异使用 Rust ADR
记录，并同步更新 `docs/key-differences.md`。

## 跟进目标与边界

目标是让 Rust 排版核心与上游的算法和结构化 decision 保持一致，同时保留语言实现差异，
例如所有权模型、缓存 API 或以固定版本 ICU4X 属性数据替代上游仓库内的标准 Unicode 属性表。
已接受的 Rust 架构差异记录在 `docs/key-differences.md` 与对应 ADR。

每次对照前，必须先阅读 `docs/key-differences.md`，了解已知的关键差异、分类和处理策略。

每次对照默认关注：

- 上游 `docs/adr/` 中新增的 ADR 和已有 ADR 的修订，以及相关规则审计和路线记录；
- 对应的上游排版实现（`engine-haxe/src/`）和行为测试（`engine-haxe/tests/`）；
- 影响 Rust lowering 层（`src/api`）的上游输入或平台约定变更；
- 对应的 Rust `crates/tiqian-tests/tests/fixture_layout/` 与 `tools/`。

默认不把前端、demo、平台 adapter、发布脚本和无关文档带入 Rust 核心同步。上游变动如果影响
输入 wire、fixture、shaping 约定或 renderer 可重放证据，则在对应日期归档中记录扩大后的范围。

## 工作方式

### 建立审计范围

从“已跟进终点”到本轮选定的 `UPSTREAM_HEAD`，先查看上游 ADR 的文件清单和正文差异：

```shell
git diff --name-status "$BASE" "$UPSTREAM_HEAD" -- docs/adr
git diff "$BASE" "$UPSTREAM_HEAD" -- docs/adr
```

在 tiqian 仓库运行，`BASE` 为已跟进终点。按 ADR 中涉及的决定查对应的 Haxe 实现和测试，
必要时再查看相关规则审计与路线记录。Kotlin 到 Haxe 的纯移植按原有行为延续处理，无须逐文件复审。

### 映射 Rust 对应物

逐项找到 Rust 实现、测试和本地 fixture golden，并使用以下状态记录在日期归档中：

| 状态 | 含义 | 后续动作 |
| --- | --- | --- |
| 已同步 | 行为和必要测试已经等价存在 | 记录路径和证据，不重复移植 |
| 有意差异 | Rust 有已接受的不同决策 | 写明 ADR、原因和验证方式 |
| 待补测试 | 运行语义已存在，缺少上游新增的回归范围 | 由用户决定是否补测 |
| 待同步 | Rust 缺实现、测试或必要的工具能力 | 形成小范围实施计划 |
| 不适用 | 上游改动属于 Rust 当前边界之外 | 写明边界 |

Unicode 数据源、缓存 API 和测试目录布局等实现差异，按实际行为、输入输出和 debug decision 判断。

### 实施与验证

一次同步只处理可独立验证的一组改动。行为变更同步对应测试；只补测试时也在日期归档中写明
它固定的上游行为。不要为了追赶上游引入第二套排版规则或临时兼容层。对有意改变 Rust 架构或
行为的决策，创建 Rust ADR 并同步更新关键差异文档。

根据改动范围运行：

```shell
cargo test --all-targets
cargo test -p tiqian-tests --test layout_fixture_golden_test
git diff --check
```

`crates/tiqian-tests/tests/fixture_layout/` 保存 Rust 本地 57 项 deterministic stub fixture 与每项完整 dump golden。测试入口同时检查 fixture ID 与 golden 文件名集合，新增或移植 fixture 时必须同步更新两者，避免清单漂移。

标准 Unicode 属性使用 `icu_properties` 的编译期数据，属性封装不重复维护外部属性文件的版本、URL 和 SHA。emoji style variation base 集合和 UTR #59 `East_Asian_Spacing` 继续使用 Rust 本地数据并保留来源；一致性测试快照保留各自的版本和来源。

### 处理大跨度同步

1. 提交跨度大或改动文件多时，先按 ADR 划分审计批次，再检查各批次涉及的实现和测试。
2. 在日期归档中记录纳入审计的文件清单，按批次分组。
3. 所有的要点必须经常更新到文档中，不要使用上下文或记忆维持。
4. 避免一次性读取太多代码导致上下文压缩死循环。
5. 不要使用 subagent 进行调研，但可以用其做复核。而 subagent 所说并非一定正确，需要对其进行验证。

## 记录规则

每轮审计创建
`docs/tracking/<日期>-<起始短commit>-<结束短commit>.md`，其中起始与结束短 commit 是本轮
上游审计区间的两端。文件记录审计范围、上游依据、映射表、用户选择、实现变动、验证结果
和未解决差异。同一天的多次同步使用各自的起止短 commit 创建独立文件。

完成一轮同步后更新“当前状态”，并在“日志摘要”顶部新增一行链接和结果概述。只有已实施并通过
目标验证的上游改动才能推进“已跟进终点”。上游改写历史时，可以把终点替换为文件快照相同的提交，
保留历史审计区间，不新增同步归档。

日期归档使用以下模板：

```markdown
# YYYY-MM-DD <起始短commit>..<结束短commit> 上游跟进

## 审计范围

| 项目 | 值 |
| --- | --- |
| 上游审计区间 | `<from>..<to>` |
| Rust 基线 | `<commit>` |

## 审计结论

<!-- 映射表、用户选择与决策记录。 -->

## 实施记录

<!-- Rust 变动、验证命令和未解决差异。 -->
```

## 当前状态

| 项目 | 值 |
| --- | --- |
| 上游仓库 | `tiqian` |
| Rust 仓库 | 本仓库 |
| 最近审计区间 | `246f36d581b6aed825884751be15e19bbd58fef5..2416abf5ef5de3679f35c26c3317cb24422465de` |
| Rust 基线 | `ed1bb9ddff5be6fa97f4b906eb9cfe71db0f0f3a` |
| 同步状态 | Unicode 18 字素、选词、塑造、断行与行修复已实施并验证 |
| 已跟进终点 | `2416abf5ef5de3679f35c26c3317cb24422465de` |

上游历史清洗后，PR #29 的合并提交由 `f8ba83d1` 对应到 `246f36d5`，两者的全仓文件快照相同。
`246f36d5` 是 `origin/main` 的祖先，但不在第一父提交链上；按提交查看同步范围时使用完整历史。

## 日志摘要

- [2026-12-17 `246f36d5..2416abf5`](tracking/2026-12-17-246f36d5-2416abf5.md)：同步 ADR 0067 和 0026 修订。完成 Unicode 18 字素、选词、字体分类、跨文字塑造、UAX #14 断行及行修复。1482 项测试通过。

- [2026-12-07 `246f36d5..bb2c6974`](tracking/2026-12-07-246f36d5-bb2c6974.md)：补齐自动间距切换回归；实施跨重排缓存、按需装饰查找、注音塑造缓存和按簇读取度量索引。四组性能候选均已评估，重排热路径每页累计申请减少约 41%，后续两项再减少约 1.00 MB。已跟进终点不变。

- [2026-09-09 `59fca35..f8ba83d1`](tracking/2026-09-09-59fca35-f8ba83d1.md)：同步 replay index、可见 paint overhang 与 dotted / dashed 图样拟合；desktop demo 复用 index 与线型函数；记录 R0002 rich-text projection 的有意差异，以及 logical document 和 Android 前端边界。

- [2026-08-31 `2fae0df..59fca35`](tracking/2026-08-31-2fae0df-59fca35.md)：同步算法改动和大量测试用例。

- [2026-08-31 `eb26f889..2fae0df`](tracking/2026-08-31-eb26f889-2fae0df.md)：同步五项回归测试并修正 NaN 压缩行为；记录后续上游造成的 fixture parity 差异。
