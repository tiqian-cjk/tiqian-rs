# 2026-12-20 纯文本编辑与 IME 能力总览

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)
>
> 阶段记录：[阶段 0](../iteration/2026-12-20-bugfix-selection-break-geometry.md) ·
> [阶段 1](../iteration/2026-12-20-feat-core-interaction-index.md) ·
> [阶段 2](../iteration/2026-12-20-feat-cursor-selection.md) ·
> [阶段 3](../iteration/2026-12-20-feat-plain-editor-ime.md)
>
> 架构决策：ADR [R0011](../adr/R0011-selection-geometry-and-caret-width.md) ·
> [R0012](../adr/R0012-interaction-index-and-text-boundaries.md) ·
> [R0013](../adr/R0013-cursor-selection-model.md) ·
> [R0014](../adr/R0014-plain-editor-and-ime.md)

## 目标与范围

为 tiqian-rs 提供与 parley 当前水平相当的纯文本编辑与光标能力，并按 tiqian 的 scalar 坐标、LTR 限定
和外部引擎架构实现：

- 默认开启的 `editing` feature，仅依赖 core + alloc，可单独关闭；
- 底层修复显式换行选区几何，新增 `TextInteractionIndex` 与 `LayoutInteractionIndex`；
- `Cursor` / `Affinity` / `Selection` 及其移动、扩展、鼠标交互与几何；
- `PlainEditor`、只读 `EditorLayout` 视图、纯文本编辑与删除、`Generation` 与 IME preedit。

明确不包含：bidi/RTL、无障碍、富文本编辑、撤销重做、多光标、剪贴板集成、平台事件解释。

## 设计与实施阶段

| 阶段 | 内容 | 提交 | 记录 |
| --- | --- | --- | --- |
| 0 | 显式换行/空行选区几何、统一行级几何、可变宽度光标入口 | `89d6aba` | [阶段 0](../iteration/2026-12-20-bugfix-selection-break-geometry.md)、R0011 |
| 1 | `TextInteractionIndex`、`LayoutInteractionIndex`、replay 复用与二分查找 | `83ea178` | [阶段 1](../iteration/2026-12-20-feat-core-interaction-index.md)、R0012 |
| 2 | `editing` feature、`Cursor` / `Affinity` / `Selection` 与交互测试 | `acad94d` | [阶段 2](../iteration/2026-12-20-feat-cursor-selection.md)、R0013 |
| 3 | `PlainEditor`、`EditorLayout`、纯文本编辑/删除、`Generation`、IME preedit | `7db0660` | [阶段 3](../iteration/2026-12-20-feat-plain-editor-ime.md)、R0014 |

主要公开入口：

- `tiqian::core::source_interaction_boundaries::TextInteractionIndex`
- `tiqian::core::layout_interaction_index::LayoutInteractionIndex`
- `tiqian::editing::{Affinity, Cursor, Selection, SelectionGranularity}`
- `tiqian::editing::{PlainEditor, EditorLayout, Generation, SplitText}`

## 兼容性

- 既有布局输出、字形与 fixture golden 不变；
- 既有核心公开查询函数签名与结果保持不变（显式换行选区按 R0011 补齐占位几何）；
- `LayoutResultReplayIndex` 的 positioned cluster 字段移动到 `interaction` 字段；工作区 demo 与测试已同步；
- `editing` feature 默认开启，`default = ["std", "editing"]`，`no-std` 预设包含 `editing`；
  通过关闭默认 feature 并只启用 `std` 可独立关闭编辑能力；
- 关闭 `editing` 时既有核心与集成测试不受影响。

## 验证矩阵

| 验证项 | 结果 |
| --- | --- |
| `cargo test --all-targets`（默认 feature，含 editing） | 全部通过；`tiqian-tests` 集成测试 1410 项（含编辑测试 22 项） |
| `cargo test -p tiqian --lib --no-default-features --features no-std` | 35 项通过 |
| `cargo test -p tiqian-tests --no-default-features --features no-std` | 全部通过，1410 项 |
| `cargo test -p tiqian-tests --no-default-features --features std`（关闭 editing） | 1388 项通过 |
| `cargo test -p tiqian --lib --no-default-features --features std`（关闭 editing） | 35 项通过 |
| `cargo test -p tiqian-tests --test layout_fixture_golden_test` | 57 项 fixture golden 通过 |
| `git diff --check` | 通过 |
| `cargo fmt --all -- --check` | 报告本次迭代改动文件存在格式差异；用户确认自行处理格式化 |

CI 的 `no-std` 任务使用 `tiqian/no-std` 预设（包含 `editing`），因此编辑模块及其 no-std 测试同时受
CI 覆盖。

## 回滚方案

- 仅关闭能力：使用 `tiqian = { default-features = false, features = ["std"] }`（或自定义组件组合，
  不启用 `editing`）。
- 完整回退：按阶段逆序撤销上述四个提交；阶段 0 / 1 的 core 修复与编辑 feature 分离，可单独回退。
- 回退后需同步更新 README、dev-guide、key-differences、ADR 索引与相关迭代文档。
