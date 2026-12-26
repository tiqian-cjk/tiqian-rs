# 可编辑富文本 Demo 任务清单

> 关联设计基线：[editable-demo.md](editable-demo.md)
>
> 状态：全部完成
>
> 使用方式：每完成一项更新状态与验证记录；设计或交互变化先改设计基线，再改本清单。

## 阶段 0：核心小能力与准备

- [x] `Selection::refresh(self, result, index)`：
  - [x] clamp offset 并吸附交互边界；
  - [x] 保留方向、affinity、粒度与 `h_pos`；
  - [x] Word/Line anchor_base 端点同步刷新；
  - [x] 核心回归测试（越界、grapheme 内部、软换行 affinity、反向选区、Word/Line 粒度、h_pos）。
- [x] 确认并记录 demo 实现细节：
  - [x] 点击不可编辑区域行为；
  - [x] 是否增加 `Ctrl+R` 重置；
  - [x] 选区/光标样式与闪烁策略；
  - [x] 顶部提示文字方式。

## 阶段 1：富文本文档模型与投影

- [x] 将 `sample.rs` 拆为持久文档模型与投影：
  - [x] `DemoRichDocument` / `DemoRichBlock` / `DemoRichParagraph`；
  - [x] `DemoStyleRun` / `DemoStyle`；
  - [x] `DemoAnnotation` / `DemoAnnotationKind`（ruby、着重号、示亡号、专名号、书名号）；
  - [x] `Section` 逻辑高度、`NarrowParagraph` 宽度比例、`ListItem` marker 固定模型；
  - [x] 逻辑字号/缩放投影；窗口 resize 不丢编辑。
- [x] 实现 `project_block(...)`：
  - [x] 完整还原当前样张的字体覆盖、颜色、背景、下划线/删除线、行内代码、ruby、装饰；
  - [x] source range / source boundary 正确；
  - [x] ListItem gutter 与 marker 测量逻辑保持；
  - [x] 保留 `sample::build_document_demo(width, scale)` 兼容入口。
- [x] 验证初始样张与当前实现一致：
  - [x] `tiqian-demo` 现有测试通过或同步更新；
  - [x] bench workload 保持 47 calls / 82 lines / 1890 clusters / 2579 glyphs；
  - [x] 基线分配/耗时无明显回归。

## 阶段 2：文档编辑模型

- [x] 统一范围替换操作：
  - [x] text 修改；
  - [x] style run 与 annotation 范围映射（裁剪、扩张、删除、合并）；
  - [x] 空范围清理与相邻相同样式合并；
  - [x] scalar ↔ byte 转换与交互单元边界计算。
- [x] 样式/标注插入继承：
  - [x] 折叠光标继承前一个字符；段落开头继承后一个字符；空段落使用默认样式；
  - [x] 非折叠选区替换继承选区起点样式；
  - [x] style run 与 annotation 同步继承（ruby 不复制，范围保留不做自动删除）。
- [x] 文本编辑命令：
  - [x] 插入/替换选区；
  - [x] 删除选区、向前删除一个交互单元、向后删除一个交互单元；
  - [x] 按词删除；
  - [x] 段内插入 `\n`；
  - [x] 纯文本粘贴。
- [x] 单元测试：run 拆分合并、跨 run 删除、ruby/装饰保留、范围边界继承、空段落、CRLF/组合字素。

## 阶段 3：富文本编辑交互与页面缓存

- [x] `rich_editor.rs` 状态：
  - [x] active block（Paragraph / NarrowParagraph / ListItem.body）；
  - [x] 每个 block 的 `LayoutResult`、`LayoutInteractionIndex`、`Selection`、revision；
  - [x] 页面 block 布局缓存与编辑后局部重排；
  - [x] 页面 y/高度/overhang/replay 数据更新；
  - [x] 光标可见性滚动。
- [x] 指针交互：
  - [x] 点击进入/切换 block；
  - [x] 点击定位、拖动扩展、双击选词、三击选行、Shift 点击；
  - [x] 坐标从窗口 physical 转换到 layout physical；
  - [x] 点击不可编辑区域按已确认行为处理。
- [x] 键盘/剪贴板：
  - [x] 左右/按词/上下/行首尾/块首尾移动及 Shift 扩展；
  - [x] Backspace/Delete/按词删除、Enter、Ctrl/Cmd+A；
  - [x] Ctrl/Cmd+C/X/V；
  - [x] Esc 清除焦点，F1 切换模式。
- [x] 渲染：
  - [x] 选区高亮与光标覆盖层；
  - [x] 现有 rich background/body/lines/decorations/annotations 绘制顺序保持；
  - [x] 无 active block 时视觉与现有样张一致。
- [x] 测试：交互命令状态转换、选区刷新、局部重排与页面布局一致性。

## 阶段 4：IME Preedit Overlay

- [x] overlay 状态与投影：
  - [x] 在 active block 投影副本中插入临时 preedit；
  - [x] 继承插入位置样式；
  - [x] `LayoutInput::rich_text` 下划线及 source boundaries；
  - [x] 组合期间禁用普通编辑/选择。
- [x] IME 事件：
  - [x] `Ime::Preedit(text, cursor)` 更新/清除；
  - [x] byte cursor 换算 scalar；
  - [x] `cursor=None` 隐藏光标；
  - [x] `Ime::Commit` 提交到文档并清 overlay；
  - [x] `Ime::Disabled` / Esc 取消，不修改文档；
  - [x] `ime_cursor_area` 更新窗口候选区。
- [x] 测试：preedit 更新/提交/取消、多字节 cursor、样式继承、文档在取消时不变。

## 阶段 5：PlainEditor 参考模式

- [x] `plain_editor_demo.rs`：
  - [x] 初始化/配置 `PlainEditor`（样式、宽度随窗口）；
  - [x] `editor.layout(&mut engine)` + `EditorLayout` 渲染；
  - [x] 选区、光标、preedit 下划线绘制；
  - [x] `ime_cursor_area` 更新窗口；
  - [x] 鼠标/键盘/IME/剪贴板事件映射；
  - [x] `generation` 重绘判断。
- [x] 模式切换：
  - [x] F1 切换 RichDocument ↔ PlainEditor；
  - [x] 窗口标题显示模式；
  - [x] resize/scale 同步更新两种模式宽度。
- [x] 测试：PlainEditor 事件映射、重置/切换状态、宽度变化布局刷新。

## 阶段 6：文档、验证与收尾

- [x] 参考文档：
  - [x] demo README 或主 README 说明 PlainEditor 与富文本编辑两条接法；
  - [x] 事件映射表与坐标转换说明；
  - [x] demo 能力边界（跨 block、undo/redo、富文本粘贴/样式命令）。
- [x] 验证矩阵：
  - [x] `cargo test --all-targets`；
  - [x] `cargo test -p tiqian-demo`；
  - [x] `cargo test -p tiqian-tests --test layout_fixture_golden_test`；
  - [x] no-std 主库与集成测试；
  - [x] editing 关闭检查；
  - [x] bench workload 与分配对比基线；
  - [x] `git diff --check`；格式化由用户自行处理。
- [x] 人工窗口验证：点击/拖动/双击/三击/键盘/IME/复制粘贴/resize/滚动/F1。
- [x] 创建对应 `docs/iteration/<日期>-feat-editable-demo.md`，视需要更新 ADR / key-differences。

## 决策/变更日志

| 日期 | 变更 | 说明 |
| --- | --- | --- |
| 2026-12-20 | 建立设计与任务清单 | 确认双模式、单 block 编辑、范围标注模型、IME overlay、PlainEditor 参考模式与 Selection::refresh；尚未开始编码 |
| 2026-12-20 | 完成实现 | 完成文档模型/投影、RichEditor、IME overlay、PlainEditor 参考模式、demo 集成、测试与基准验证；见 `docs/iteration/2026-12-20-feat-editable-demo.md` |
