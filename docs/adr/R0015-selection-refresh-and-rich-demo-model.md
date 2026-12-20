# ADR R0015：选区刷新与可编辑富文本 Demo 模型

- Status: Accepted
- Date: 2026-12-20
- Implementation: Completed 2026-12-20
- Relates: [2026-12-20 可编辑富文本 Demo](../iteration/2026-12-20-feat-editable-demo.md)

## Context

核心编辑层已经提供 `PlainEditor`（纯文本）与 `Cursor` / `Selection` / `LayoutInteractionIndex`，
但外部调用方在自建富文本文档模型时仍需要：

- 布局或文本变化后把选区端点约束到新布局的交互边界；
- 一个可参考的富文本编辑示例，说明文档模型、样式/标注范围、布局投影与核心交互原语如何协作；
- 不把富文本模型耦合进 `PlainEditor`，同时保留纯文本输入的最简参考实现。

桌面 demo 当前展示复杂富文本样张（ruby、装饰、富文本层、行内代码、多段落样式等），需要可编辑化且
保持初始样张布局兼容 `tiqian-bench`。

## Decision

1. 核心 `Selection` 增加 `refresh(self, result, index) -> Self`：
   - 使用 `Cursor::from_offset` 将 anchor/focus 限制到文本范围并吸附到交互边界；
   - 保留方向、有效 affinity、选择粒度与 `h_pos`；
   - `AnchorBase::Word` / `Line` 中保存的范围端点同步刷新。
2. demo 使用独立文档模型而非扩展 `PlainEditor`：
   - `DemoRichParagraph` 保存 scalar 文本、基础样式、非重叠 `style_runs` 与独立 `annotations`；
   - ruby、着重号、示亡号、专名号、书名号位于 `annotations`，不会因 style run 拆分而复制或自动删除；
   - 编辑通过统一范围替换变换平移/裁剪/扩张 style run 与 annotation，插入样式继承按光标前字符
     （段落开头取后字符、空段落用基础样式，选区替换取选区起点）；只有 base 范围被完整删除变空时
     标注范围随之消失。
3. 文档模型投影到 `LayoutInput`：
   - 段落按所有 style run / annotation 边界分段，再按语义作用域投影到 `ParagraphBuilder`；
   - 保持初始样张的逻辑单位与缩放投影，`sample::build_document_demo` 作为兼容封装供 bench 与既有
     测试继续使用。
4. demo 级富文本编辑与纯文本参考分开：
   - `RichEditor` 管理 active block、`Selection`、每 block 布局缓存、局部重排、指针/键盘/剪贴板命令；
   - IME preedit 使用投影 overlay，不修改文档 run，提交时才写入文档；
   - `PlainEditorDemo` 直接使用核心 `PlainEditor` + `EditorLayout`，作为纯文本输入参考；
   - `F1` 切换两种模式，`Esc` 清除焦点/组合输入。
5. 初始样张布局工作量保持 `47 calls / 82 lines / 1890 clusters / 2579 glyphs`，分配指标与改造前基线一致。

## Consequences

- 外部富文本编辑器可以直接参考 demo 的范围模型、投影和交互接入方式，而不需要复制 `PlainEditor` 内部逻辑。
- 核心保持纯文本 `PlainEditor` 边界，富文本语义由调用方文档模型负责。
- 新增 `Selection::refresh` 公开 API，核心与 demo 共用同一选区规范化逻辑。
- demo 依赖仅在 `editing` feature 下启用；bench 使用 `sample::build_document_demo` 保持原 workload。
- 初版 demo 仍不支持跨 block 选择、block 拆分合并、样式命令编辑、富文本粘贴解析与 undo/redo。

## Alternatives considered

- **让 `PlainEditor` 直接支持富文本。** 否决：会把富文本文档模型、范围编辑和样式命令耦合进核心纯文本编辑器。
- **编辑 ruby 文本时自动删除标注。** 否决：用户无法在 demo 中重新添加标注，且样式/标注属于用户数据，不能因编辑被主动丢弃。
- **把 preedit 直接写入文档 run。** 否决：需要复杂 compose 区间追踪；投影 overlay 更清晰，提交前文档保持不变。
- **每次编辑整页重排。** 否决：demo 按 block 缓存布局，编辑只重建 active block。

## Verification

- 核心 `Selection::refresh` 测试：越界、字素内部、软换行亲和性、方向、Word/Line 粒度与 `h_pos`。
- demo 文档模型测试：ruby/装饰范围保留、跨 run 替换继承、空范围清理、preedit overlay 不修改文档。
- demo 编辑器测试：active block 编辑、IME overlay 提交/取消、选区复制与删除、PlainEditor 模式事件。
- 初始样张投影后 bench workload 计数与分配指标与改造前一致；`cargo test --all-targets`、no-std、
  关闭 `editing` 与 fixture golden 通过。
