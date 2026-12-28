# 跨段续文与高度不足时的行尾省略

- 日期：2026-12-27
- 状态：已完成。
- 起点：`ef489ce`。既有行为见 [R0018](../adr/R0018-line-end-ellipsis.md) 和 [R0016](../adr/R0016-empty-paragraph-geometry.md)。
- 跨仓库路线由活字维护：[设计](../../../huozi-rs/docs/roadmap/2026-12-26-ellipsis.md) · [验证矩阵](../../../huozi-rs/docs/roadmap/2026-12-26-ellipsis-tasks.md)。相对路径假设两仓库并列检出。

## 目标与范围

提椠一次只排一段。当文档在段落边界截断时，让活字能在上一段的最后一个完整行显示块标记。
P1 负责段内几何、续文输入和本段隐藏行状态。活字负责累计文档高度与行数、判断下一段能否放下和生成顶点。

## 设计与兼容性

- `LayoutConstraints` 增加 `BlockContinuation`。`None` 为默认值；`Following` 表示后面有段落，当前段用完行数或高度才触发外部块省略；`Hidden` 表示下一段首行已放不下。原有段内溢出判断独立生效。
- `has_hidden_lines` 表达本段内因高度或行数不足而无法完整呈现的行，与标记是否放得下分开判断。外部续文不占本段原文坐标，保留全段时允许空的 `hidden_range`。
- 关闭块省略时输出 `top < max_height` 的连续行，末行保留完整几何，由调用方裁剪。开启时仅输出 `bottom <= max_height` 的完整行，在最后一个完整行尝试标记。两者都受 `max_lines` 限制。硬换行末尾空行按网格宽度扣除整段缩进，独立空段复用 `layout.empty_line`，普通空输入沿用 R0016。
- 续文状态随技术断行重试传递，正文缓存键保持不变。截断位置之后的内部数据由实现自行保留或舍弃。

## 验证与回滚

P0：在活字 `7713962` 执行 `cargo tree --locked -i tiqian`，结合锁文件确认使用 crates.io 的 `tiqian 0.12.0`。活字 V0 共 119 项通过，两项 V5 基准各测 10 轮，见[活字改动前基线](../../../huozi-rs/docs/iteration/2026-12-27-feat-ellipsis.md)。该数据只代表活字当前发布依赖，未测本仓库 `ef489ce`。

### P1：提椠段落能力（2026-12-27）

验证版本为 `ef489ce` 加本次工作区修改。`git --no-optional-locks diff --no-color --no-ext-diff ef489ce -- src | sha256sum` 的结果为 `10b29748c3182daea143ab48dbf3c4840bed974a3c401310750d88a178a7ca29`。清单版本仍为 0.12.0，crates.io 上的同名版本没有这些接口。

`LayoutConstraints::with_block_continuation` 接收 `core::geometry::BlockContinuation`。原构造方法不变。手写 `LayoutOutput` 字面量需要补 `has_hidden_lines`，或使用其默认值。既有调用方若依赖完整行筛选，须注意未配置块省略时 `size.height` 可能超过容器高度。

- 先复现：`Following` 用尽高度后漏标；`Hidden` 仍沿用行内标记；关闭块省略时缺少半行。修复后检查了点击、复制、局部范围、重放和末行注音、对象的几何。
- 空行回归：网格宽 64px、整段缩进 16px、预留 17px，末尾空行原来仍接受 32px 标记，现在按 31px 预算拒绝。独立空段原来没有标记，补齐后又复现了占用框与墨迹查询遗漏，均已修复。
- 相同「甲乙」输入交替调用 `layout` 与 `layout_into`，切换宽度、行数、高度和续文状态后，正文塑形调用数没有增加。技术断行重试后只重放最终的块标记。
- V1：省略与高度专项 49 项通过。默认和 `no-std` 各通过主库 37 项、集成主套件 1472 项、空白 40 项及 57 份 golden。`debug-info`、仅 `std`、`no-std` 检查和主库 release 构建通过。仅 `std` 另跑 `cached_cjk_shaping`，无编辑与诊断功能时也能读取隐藏行状态和标记。集成测试保留原有的 `unused dependency` 提示。

### 正式版复验（2026-12-27）

提椠 0.13.0（`19f75a4`）包含续文接口和 `LayoutResult::rich_text_layer_cluster_segments_from_clusters`。发布后按 V1 重跑专项、默认与 `no-std` 回归，结果与 P1 一致。各功能组合检查与 release 构建通过。活字 0.31.0（`26d5629`）从 crates.io 解析提椠 0.13.0，[正式版复验](../../../huozi-rs/docs/iteration/2026-12-27-feat-ellipsis.md#正式版复验)通过。

长期行为见 R0016、R0018。回退提椠扩展前，先解除活字对新增接口的依赖。
