# 文字溢出省略与高度限制

- 日期：2026-12-26
- 状态：P2 已完成，P3 待实施。修改前版本 `167b9e2`。
- [设计基线](../roadmap/2026-12-26-ellipsis.md) · [任务与验证矩阵](../roadmap/2026-12-26-ellipsis-tasks.md)

## 目标与范围

让 `max_height` 限制完整可见行，随后提供可分别配置的行内与块方向行尾省略。排版、绘制和交互共用可见几何。保留原文与整段断行，按钮由调用方绘制。

## 设计与兼容性

1. P1 在行盒装配阶段按逐行底边取可见前缀，与 `max_lines` 取较小值。高度不足首行时不输出行，内容高度为零。空原文仍按 [R0016](../adr/R0016-empty-paragraph-geometry.md) 保留编辑行盒。有限高度从本次起影响输出，无限高度维持原结果。
2. P2 已分别配置两个方向的文本和 offset，完成 marker 的真实 shaping、字体回退、样式继承与候选边界基础。只对原始约束已触发的行调整预算的行为属于 P3，当前尚未接入。
3. P4–P5 统一可见范围、合成字形重放与查询，检查无诊断构建与 `layout_into` 复用。新增公开字段时同步更新调用示例。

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

### P1 性能对照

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
