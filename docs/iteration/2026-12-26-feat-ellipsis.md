# 文字溢出省略与高度限制

- 日期：2026-12-26
- 状态：P4 已通过自动化验证，待桌面窗口人工验收。修改前版本 `167b9e2`。
- [设计基线](../roadmap/2026-12-26-ellipsis.md) · [任务与验证矩阵](../roadmap/2026-12-26-ellipsis-tasks.md)

## 目标与范围

让 `max_height` 限制完整可见行，随后提供可分别配置的行内与块方向行尾省略。排版、绘制和交互共用可见几何。保留原文与整段断行，按钮由调用方绘制。

## 设计与兼容性

1. P1 在行盒装配阶段按逐行底边取可见前缀，与 `max_lines` 取较小值。高度不足首行时不输出行，内容高度为零。空原文仍按 [R0016](../adr/R0016-empty-paragraph-geometry.md) 保留编辑行盒。有限高度从本次起影响输出，无限高度维持原结果。
2. P2 已分别配置两个方向的文本和 offset，完成 marker 的真实 shaping、字体回退、样式继承与候选边界基础。P3 已接入按原始约束触发、offset 预算和目标行调整。
3. P4 在行盒上公开合成行尾，查询、交互和 demo 使用相同的可见范围与字形位置。
4. P5 复核性能、公开用法及归档。

## 验证

### P1：高度限制

`line_geometry_stage` 在已排好的行盒底边上用 `partition_point` 查找完整可见前缀。有限高度只需查到行数上限的下一行，足以判断哪个限制先触发。无限高度跳过查找。`max_lines_decision.reason` 沿用 `MaxLinesLineTruncation`，新增 `MaxHeightLineTruncation` 和 `MaxLinesAndHeightLineTruncation`。

`layout_assembly_stage` 在首行放不下时返回零高度。仅设置零行上限、且高度足够时沿用原基础行高。运行时 `inline_objects` 只保留可见行中的对象，避免引用不存在的行；诊断仍覆盖整段。

### P2：配置、测量和候选边界

P2 已完成两方向 Builder、任意 marker 文本归一化、正文角色解析复用、真实 `FontBackend` shaping、fallback、glyph advance 和 marker-local replay 几何。候选生成保护 source grapheme、ruby base、inline object 和禁止边界，block 候选优先正常软断点，紧急拆分只作为 fallback。marker 的样式按最后保留的可见字符取得，无可继承字符时使用段落默认样式。缓存按字体请求和左侧强脚本上下文复用。

新增 7 项 `ellipsis_test` 覆盖配置覆盖顺序、缓存独立性、换行归一化、空 marker、实测 advance、字体回退、混合脚本、样式变化、超宽西文 cluster、组合字符、Emoji ZWJ、ruby、inline object、正常断点和紧急断点优先级。

### 回归结果（2026-12-26）

- [新增三项测试](../../crates/tiqian-tests/tests/layout/max_height_test.rs) 修改前全部失败：24px 上限显示了三行，组合限制只按行数截断，超高对象所在行仍显示。修改后全部通过，包括零高度、空段、末尾空行、变行高、对象可见性及连续复用。
- P2 新增 7 项 `ellipsis_test` 全部通过，覆盖配置、marker shaping、样式继承、候选边界、ruby、inline object 和紧急断点。
- 任务清单 V1：主库 36 项、集成 1433 项通过。V2：三个空白测试目标共 40 项通过。V3：独立目标 `layout_fixture_golden_test` 的 57 份 golden 一致，未更新预期。`cargo check -p tiqian --no-default-features --features no-std` 通过。

### P3：触发、截断与行尾调整

P3 在原始断行和行高证据上决定目标行。inline 按可见行的原始 advance 超宽触发，block 只作用于存在隐藏后续行时的最后可见行；双方向同时满足时 block 优先。配置 offset 只影响触发行的 marker 预算。目标行根据候选边界重算正文宽度，必要时对部分排版 cluster 局部 shaping，清除原合成连字符并保留原行尾原因。

`LineEllipsisGeometry` 暂存于 crate-private 的 `LineBox` 字段，包含方向、scalar 截断位置、样式来源、部分 cluster、offset、advance 和实测 glyph runs。公开输出消费、绘制、查询与交互几何属于 P4。

验证：`ellipsis_test` 21 项、resolver 测试 29 项、主库 36 项、集成 1447 项和 57 份 golden 均通过。`cargo check -p tiqian --features debug-info` 与 `cargo check -p tiqian --no-default-features --features no-std` 通过。

P3 第一轮复查：行盒接收省略几何的所有权，重塑字形只在本次装配中使用。重塑产生多个簇时，按各簇的起点换算字形位置。截短标点簇后，运行时几何和诊断使用同一保留范围。正文内部和标记前的中西文自动间距计入预算，标记前的保留空白不再悬挂。

新增 7 项回归。复查后主库 36 项、集成 1454 项、空白 40 项、57 份 golden 通过。默认、`debug-info`、仅 `std` 和 `no-std` 主库检查通过。`no-std` 下主库 36 项、省略和高度专项 31 项通过。

P3 第二轮复查：按 D4 对超长簇的同类候选采用二分，复核分界前 4 个位置，已知放不下的相邻位置跳过。用模拟后端预热正文缓存后，固定 `NoWrap` 首行剩余宽度 48px、字号 16px，统计正文重塑的 Unicode 标量数。64、128、256 个希腊字母的结果分别从 2015、8127、32639 降至 137、264、519，均保留前两个字母。单簇同类候选的累计塑形长度上限为 O(n log n)。可单独撤回搜索调整，恢复逐字素回退。

`LineAdjustmentRequest.plan` 改为按值接收，直接修改入选行，断行配置用完后归还可复用容器。行调整与装配共用原始高度限制，装配从 `plan` 读取行解。`MeasuredEllipsis.glyph_runs` 改为 `Arc<[GlyphRun]>`，测量缓存与结果共享字形。段落引擎调用方式不变。

分配对照：`paragraph-layout-bench`，release / greedy，宽度 672，缩放 1，预热 10 次、测量 30 次。临时在每次 `layout` 计数前设置表中配置，测完已移除。每页 47 次布局，下表为中位数。基线为第二轮消除复制前的工作区。

| 配置 | 分配次数（前 → 后） | 累计申请字节（前 → 后） | 计数窗口净存活字节（前 → 后） |
| --- | ---: | ---: | ---: |
| 关闭 | 2292 → 2292 | 1023015 → 1023015 | 562543 → 562543 |
| inline `…`，未触发 | 2529 → 2292 | 1050623 → 1023015 | 562543 → 562543 |
| block `……`，`max_lines = 1` | 3490 → 3181 | 1257614 → 1212202 | 564231 → 567271 |

block 样张累计申请减少 45412 字节，窗口净存活增加 3040 字节。相对 P2，关闭省略时每页多 656 字节，对应 82 个行盒各新增一个 8 字节的可选指针。分配测量不用于推断耗时。

新增 3 项回归，覆盖超长簇工作量、局部非单调前缀和 `layout_into` 切换。默认和 `no-std` 下主库 36 项、集成 1457 项、空白 40 项和 57 份 golden 均通过；默认、`debug-info`、仅 `std`、`no-std` 主库检查和 release 构建通过。

### P4：结果消费与实际绘制

以 `4451286` 为起点。公开行尾标记的隐藏范围、样式来源和重放几何。保留原始输入及整段簇索引；查询、选区和正文重放按可见行取簇。标记使用独立的字形坐标，延续文字色、背景和线条，命中返回截断位置。验证直接查询与索引的一致性、结果复用、仓库字体绘制和 V1–V5。回退时先撤回 demo 与查询接入，再撤回公开字段。

`line.ellipsis.as_deref()` 可读方向、`hidden_range`、`style_source`、字号、基线偏移、前置间距、offset 及 `marker`。`hidden_range.start()` 等于 `line.range.end()`。`marker.text` 为换行替换后的标记文本。渲染端遍历 `line.ellipsis_glyphs()` 得到 `(glyph, x, y)`，坐标已计入对齐、间距和基线偏移。`line.ellipsis_bounds()` 不含预留区；无标记返回 `None`，空标记返回零宽框。

修复正文重放索引保留隐藏簇、双击部分簇选中隐藏后缀、硬换行被截断后光标回退一个字等问题。背景和线条延伸到标记末端，正文命中范围不变。复用测试覆盖多行 inline、block、空文本、零可见行和技术断行重试。

验证：省略与高度专项 42 项。默认及 `no-std` 下主库 36 项、集成 1465 项、空白 40 项、57 份 golden 通过。仅 `std`、`no-std` 编译检查及主库 release 构建通过。`cargo check --workspace --all-targets`、`cargo test --workspace --all-targets` 和 `cargo build -p tiqian-demo --release` 通过。demo 使用仓库字体检查混排标记的字形 ID、坐标、两种字号、60px 预留和负 offset，以及正文全部隐藏时的绘制。未启动桌面窗口。

P4 桌面验收样张：用 `--ellipsis` 选择独立富文本文档，复用编辑、布局和绘制路径。展示行内与块省略、样式继承、负 offset 越界及「展开」预留区。右侧参考线和预留底色由 demo 绘制，不参与排版或命中。使用仓库字体在内容宽度 672px、缩放 1 和内容宽度 540px、缩放 1.5 下验证五组样张及点击截断边界。demo 库 18 项、二进制 32 项、工作区全目标检查和 demo release 构建通过。默认样张宽度 672px 时仍为 47 次布局、82 行、1890 个簇和 2579 个正文字形。

### P1 性能对照

执行任务清单中的 `paragraph-layout-bench` 参数，release / greedy / x86_64，按每页 `layout` 最小值记录，单位 ms。A 为修改前，B 为 P1。同一时段交替运行两个二进制，第一轮 B 较慢、第二轮 B 较快，未观察到同方向的持续变化。此处测量既有无限高度样张，有限高度路径由回归用例验证。

| 宽度 | 修改前首次测量 | A1 | B1 | A2 | B2 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 672 | 0.268 | 0.272 | 0.284 | 0.280 | 0.269 |
| 360 | 0.333 | 0.335 | 0.353 | 0.349 | 0.333 |
| 960 | 0.255 | 0.258 | 0.269 | 0.267 | 0.256 |

单独统计宽度 672、预热 10 次、测量 30 次，每页中位数在改动前后均为分配 2292 次、重分配 364 次、累计申请 1,022,359 字节。

## 回滚

省略配置可独立关闭；调用方使用无限高度可恢复旧的高度行为。代码按阶段逆序撤回，P1 可独立保留。无需迁移持久数据。
