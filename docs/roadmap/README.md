# Roadmap 文档目录

本目录用于存放跨多次会话、需要持续跟踪状态的开发路线与方案文档。与 `docs/tracking*`（上游同步）无关，
也不替代 `docs/adr/` 与 `docs/iteration/`：

- `docs/roadmap/*`：进行中的较大需求的临时设计基线、决策记录与任务状态，随讨论更新；
- `docs/adr/*`：已经形成长期约束的架构决策；
- `docs/iteration/*`：某次具体实施的目标、范围、验证与回滚记录。

在实现开始或完成关键阶段后，应把 roadmap 中已经稳定的决策同步到对应 ADR / iteration 文档，保持
roadmap 只描述当前状态、下一步和尚未确定的设计。

## 当前路线

每个主题以设计基线的日期命名，设计基线为 `YYYY-MM-DD-<topic>.md`，配套任务清单为 `YYYY-MM-DD-<topic>-tasks.md`。

| 文档 | 主题 | 状态 |
| --- | --- | --- |
| [2026-12-26-ellipsis.md](2026-12-26-ellipsis.md) | 文字溢出省略与高度限制设计基线 | P1–P5 已完成，决策见 [R0018](../adr/R0018-line-end-ellipsis.md) |
| [2026-12-26-ellipsis-tasks.md](2026-12-26-ellipsis-tasks.md) | 文字溢出省略与高度限制任务清单及验证矩阵 | P1–P5 已完成 |
| [2026-12-20-text-editing.md](2026-12-20-text-editing.md) | 纯文本编辑与光标能力设计基线 | 全部阶段已完成 |
| [2026-12-20-text-editing-tasks.md](2026-12-20-text-editing-tasks.md) | 纯文本编辑与光标能力任务清单 | 全部阶段已完成 |
| [2026-12-20-editable-demo.md](2026-12-20-editable-demo.md) | 可编辑富文本 demo 设计基线 | 已完成 |
| [2026-12-20-editable-demo-tasks.md](2026-12-20-editable-demo-tasks.md) | 可编辑富文本 demo 任务清单 | 已完成 |
| [2026-12-20-layout-performance.md](2026-12-20-layout-performance.md) | tiqian 布局性能优化设计基线 | P0–P3 已复核；P2-B 原型与 P2-C 动态塑形缓存已撤回 |
| [2026-12-20-layout-performance-tasks.md](2026-12-20-layout-performance-tasks.md) | tiqian 布局性能优化任务清单 | 已复核；留存与峰值仍需跟踪，见[性能记录](../iteration/2026-12-20-perf-tiqian-parley-layout.md) |
