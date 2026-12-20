# 2026-12-20 PlainEditor 与 IME

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[纯文本编辑与光标能力 roadmap](../roadmap/text-editing.md)、[ADR R0014](../adr/R0014-plain-editor-and-ime.md)

## 目标

完成 roadmap 阶段 3：在 `editing` feature 内提供 `PlainEditor`、只读 `EditorLayout` 视图、纯文本编辑
与删除、`Generation` 重绘失效，以及 IME preedit 组合输入。不引入平台事件解释、剪贴板、无障碍或富文本编辑。

## 设计

| 文件 | 改动 |
| --- | --- |
| `src/editing/editor.rs` | 新增 `PlainEditor`、`EditorLayout`、`Generation`、`SplitText`、纯文本编辑/删除、IME preedit 与布局同步 |
| `src/editing/mod.rs` | 导出上述公开类型 |
| `src/core/source_interaction_boundaries.rs` | `TextInteractionIndex` 新增 `next_word_offset` / `previous_word_offset`，与 Cursor 词移动共享算法 |
| `crates/tiqian-tests/tests/editing/plain_editor_test.rs` | 新增 10 项 PlainEditor 与 IME 测试 |

### 关键行为

- 纯状态编辑/删除不接收引擎；标量范围换算为 char 索引后修改缓冲，删除使用原子交互单元；
- `PlainEditor` 持有缓存布局与交互索引，`refresh_layout` 仅在待更新时重排；交互方法接收引擎刷新后
  操作选区，`layout(&mut engine)` 返回只读 `EditorLayout` 视图；
- `Generation` 在内容、布局、样式/宽度、IME 与选区变化时递增，仅 `h_pos` 变化不递增；
- `set_compose` 的 preedit cursor 使用相对 byte offset 并换算为 scalar；`text()` 通过 `SplitText`
  零分配排除 preedit；`raw_text()` 保留全部；隐藏光标、候选区、自动 preedit 下划线与 source boundary；
- `clear_compose` / `finish_compose`、组合区间随编辑移动、扩张或收缩为空的行为；
- `EditorLayout` 提供选区/光标几何、IME 候选区、复制投影与文本视图。

## 兼容性

- 新增公开 API `PlainEditor`、`EditorLayout`、`Generation`、`SplitText`；`editing` 仍可关闭。
- `TextInteractionIndex` 新增纯文本词移动方法，既有查询结果不变。
- 布局输出、字形与 fixture golden 不受影响。
- 回滚方式：移除 `editor.rs` 与导出、回退 `TextInteractionIndex` 新增方法、移除新增测试并更新 roadmap 状态。

## 验证

1. `cargo test --all-targets`：全部通过（`tiqian-tests` 集成测试 1410 项）。
2. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
3. `cargo test -p tiqian --lib --no-default-features --features no-std`：35 项通过。
4. `cargo test -p tiqian-tests --no-default-features --features no-std`：全部通过（1410 项）。
5. `cargo check -p tiqian --no-default-features --features std`：关闭 `editing` 时通过。
6. `git diff --check`：通过。
