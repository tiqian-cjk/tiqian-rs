# 2026-12-20 可编辑富文本 Demo

> 状态：已完成
>
> 分类：feat
>
> 关联设计：[可编辑富文本 Demo roadmap](../roadmap/editable-demo.md)、[ADR R0015](../adr/R0015-selection-refresh-and-rich-demo-model.md)

## 目标

在保持当前桌面 demo 富文本排版样张效果和 benchmark workload 不变的前提下，让 demo 支持富文本块内编辑，
同时提供核心 `PlainEditor` 纯文本参考模式。富文本编辑由 demo 级文档模型承担，复用核心布局、
`LayoutInteractionIndex`、`Cursor` / `Selection`、`LayoutInput` 投影与 IME 能力；不把富文本模型耦合进
`PlainEditor`。

## 设计

| 文件 | 改动 |
| --- | --- |
| `src/editing/selection.rs` | 新增公开 `Selection::refresh(result, index)`，刷新 anchor/focus 与 Word/Line 端点并保留方向、粒度、`h_pos` |
| `crates/tiqian-demo/src/rich_document.rs` | 新增持久富文本文档模型、样例构造、范围编辑变换（保留 ruby/装饰与样式继承）、`LayoutInput` 投影与 preedit overlay 投影 |
| `crates/tiqian-demo/src/renderer.rs` | 当 LayoutInput 没有显式 Text rich-text layer 时，正文绘制回退到默认文本填充色（修复 PlainEditor 模式白屏） |
| `crates/tiqian-demo/src/rich_editor.rs` | 新增 active block 状态、区块布局缓存/局部重排、指针/键盘/剪贴板命令、IME preedit overlay、选区与候选区几何 |
| `crates/tiqian-demo/src/plain_editor_demo.rs` | 新增 `PlainEditor` 参考模式（编辑、选择、剪贴板、IME、布局视图） |
| `crates/tiqian-demo/src/sample.rs` | `build_document_demo` 改为模型投影的兼容封装，保持 bench/测试工作量 |
| `crates/tiqian-demo/src/app.rs` | 双模式窗口、F1/Esc、键鼠/IME 路由、富文本/纯文本绘制、光标/选区/IME 候选区同步 |
| `crates/tiqian-demo/Cargo.toml` | 新增 `editing` feature（默认开启）与可选 `arboard` 剪贴板依赖；bench 默认依赖不开编辑 feature |
| `crates/tiqian-demo/README.md` | 运行方式、两种参考模式、交互按键表、编辑边界与 benchmark 兼容说明 |

### 关键行为

- 文档模型：`text: String` + 非重叠 `style_runs` + 独立 `annotations`（ruby/着重号/示亡号/专名号/书名号）；
- 插入继承：折叠光标取光标前字符，段落开头取后字符，空段落用基础样式；选区替换取选区起点；
- 编辑变换只平移/裁剪/扩张范围；ruby 等标注不会因编辑自动删除，只有 base 范围完全删空时范围消失；
- 初始样张逻辑尺寸与缩放投影保持一致，`sample::build_document_demo` 兼容 bench 与既有测试；
- `RichEditor` 按 block 缓存布局，编辑只重排 active block；
- 富文本 IME preedit 使用投影 overlay，提交时才写入文档；纯文本使用 `PlainEditor` 的 compose 状态；
- app 默认 RichDocument 编辑；`F1` 切 PlainEditor；`Esc` 清除焦点/compose；支持点击/拖动/双击/三击/
  Shift 点击、键盘选择移动、按词删除、复制剪切纯文本粘贴、滚轮滚动与光标跟随。

## 兼容性

- 新增核心公开 API `Selection::refresh`；既有查询行为不变。
- demo 自身是私有参考实现，`tiqian` 核心布局输出、字形和 fixture golden 不变。
- `sample::build_document_demo` 兼容入口保持 bench workload：47 次布局、82 行、1890 clusters、
  2579 glyphs；热/冷分配指标与改造前基线一致（4,097/417/1,339,445/519,727 与
  41,596/2,426/5,833,941/2,671,082）。
- `editing` 关闭时核心既有测试不受影响；demo bin 需 `editing` feature（默认开启）。

## 回滚

- 撤销 `Selection::refresh` 与 demo 新增模块/改动，恢复 `sample.rs` 旧实现、app 旧渲染及依赖；
- 文档同步回退本迭代记录、ADR R0015 与 roadmap 状态。

## 验证

1. `cargo test -p tiqian-demo`：lib 16 项、bin 28 项通过（含文档模型范围编辑、ruby/装饰保留、
   preedit overlay、RichEditor、PlainEditorDemo 与既有样张测试）。
2. `cargo test --all-targets`：全部通过。
3. `cargo test -p tiqian-tests --test layout_fixture_golden_test`：57 项 fixture golden 通过。
4. no-std 主库/集成测试、关闭 editing 测试矩阵通过。
5. `cargo run --release -p tiqian-bench --bin paragraph-layout-bench ...`：初始样张 workload 计数与
   分配指标保持基准一致。
6. `git diff --check` 通过；格式化由用户处理。
