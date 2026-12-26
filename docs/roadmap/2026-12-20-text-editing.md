# tiqian 纯文本编辑与光标能力设计基线

> 状态：设计讨论已确认；阶段 0、1、2、3 已完成，阶段 4 已完成
>
> 日期：2026-12-20
>
> 关联任务：[text-editing-tasks.md](text-editing-tasks.md)

本文档保存当前讨论已经确认的全部范围、约束、架构、接口预期与决策原因。后续上下文丢失时，以本文档
作为唯一的设计入口；实现过程中如改变设计，先更新本文档再改代码。本文档与上游同步无关，不更新
`docs/tracking*`。

## 1. 背景与目标

tiqian-rs 目前已经具备无状态交互查询能力（命中测试、光标矩形、选区矩形、选词、复制与
`LayoutResultReplayIndex`），但缺少编辑器与光标相关的状态模型和产品级编辑接口。parley 在这些方面
提供了完整实践（`Cursor`、`Selection`、`PlainEditor`），本需求以“产品能力与接口体验对齐或超过
parley 当前水平”为目标，但内部架构必须按 tiqian 自身特点重新设计，不逐行复刻 parley。

目标：

1. 在 tiqian 内提供 feature 可开启、默认开启的纯文本编辑能力；
2. 提供可直接使用的 `PlainEditor`，同时保留独立的 `Cursor` / `Selection` 能力给自行管理缓冲区与布局的调用方；
3. 修复底层选区与光标几何的已知缺失，并补齐编辑所需的底层交互索引与纯文本边界能力；
4. 保持 `no_std + alloc` 可用、不引入 bidi/RTL、无障碍或富文本编辑；
5. 性能问题优先在底层修复，避免上层为底层缺陷打补丁或兼容。

## 2. 已确认的范围与非目标

### 范围内（能力对齐或超过 parley 当前水平）

- 纯文本编辑缓冲区与布局刷新；
- `Cursor`、`Affinity`、`Selection`（anchor/focus/选择粒度/h_pos）；
- 左右/上下/按词/行首行尾/硬换行首尾/文档首尾移动，以及对应的选择扩展；
- 鼠标点击定位、Shift 点击、双击选词、三击选行、拖拽扩展、按初始粒度扩展；
- 光标几何、选区几何（含显式换行占位）、IME 候选区；
- IME preedit：组合开始/更新/提交/取消，组合区间在编辑后的追踪，preedit 不计入 `text()`；
- 选区文本与复制投影；
- `Generation` 重绘失效通知；
- feature 可关闭；默认开启；`std` 默认预设与 `no-std` 预设都应包含该能力（仅依赖 `alloc`）；
- 底层选区几何、光标几何、交互索引与纯文本边界能力的统一和性能修复。

### 明确不做

- bidi / RTL 相关逻辑；
- 无障碍（accesskit）适配；
- 富文本编辑（本需求只处理纯文本编辑与单一默认样式）；
- undo / redo；
- 多光标；
- 剪贴板集成（由调用方实现，编辑器只提供选区文本与替换接口）；
- 平台事件解释、光标闪烁等调用方 UI 逻辑；
- 将编辑能力拆成独立 crate（放在主 crate 的 feature 下）。

## 3. 已确认的产品与架构决策

以下决策均已与用户讨论确认；“原因”用于避免后续再次摇摆。

### D1. feature 与模块分层

- 使用 `editing` feature，默认开启，只依赖 `core` + `alloc`，不依赖 `runtime-std`；默认 feature 为
  `std,editing`，`no-std` 预设包含 `editing`，可通过关闭默认 feature 并只启用 `std` 单独关闭。
- 代码放在 `src/editing/`（顶层模块 `tiqian::editing`），内部按职责分层：
  - `cursor`：`Cursor`、`Affinity`、移动与几何；
  - `selection`：`Selection`、选择粒度、扩展规则、几何包装；
  - `editor`：`PlainEditor`、IME、布局缓存、`Generation`、只读布局视图。
- 底层修复（选区几何、交互索引、纯文本边界）位于 `core`，不依赖 `editing` feature，直接调用 core
  查询的调用方也受益。
- 不照搬 parley 的 `PlainEditorDriver`；编辑器不拥有引擎，`ParagraphLayoutEngine` 仍归调用方，
  可在多个编辑器之间复用。

### D2. 坐标与文本单位

- 所有编辑相关公开 API 使用 `ScalarOffset` / `TextRange`（R0001），不使用 UTF-8 byte offset。
- 例外：`set_compose` 中 preedit 内部的 cursor 范围接收 byte offset（平台输入法约定），进入编辑器
  后换算为 scalar 保存选区；其余 API 一律 scalar。
- 光标移动与删除基于 core 的 source interaction unit（UAX #29 扩展字素簇，含 GB9c/GB11/GB12/13、
  行内对象），不基于 shaping cluster；拉丁连字或比例字距内部仍通过 `PositionedCluster::source_stops`
  落到正确字素边界。这一点有意优于 parley 基于布局 cluster 的行为。
- 不复刻 parley 的 byte 版编辑 API（如 `move_to_byte`、`delete_bytes_before_selection`）；需要的能力
  以 scalar 版或字素/词粒度提供。

### D3. Affinity 与换行语义（仅 LTR）

- 引入 `Cursor { offset: ScalarOffset, affinity: Affinity }`，`Affinity` 只表达 source 逻辑顺序的
  `Upstream` / `Downstream`，不包含任何 RTL 分支。
- Affinity 用于消除软换行边界与显式换行处同一 offset 对应两个视觉位置的歧义。
- 显式换行处的光标落在换行符之前；下一行行首由下一行位置表示。
- 同时提供 physical line 与 hard line 的行首/行尾移动。
- 上下移动保持首次水平位置 `h_pos`；越过第一行向上到文档开头，越过最后一行向下到文档结尾。
- 左右移动在行首/行尾处按常见编辑器行为跨到上一行行尾/下一行行首。

### D4. 词与空白移动规则

- 先沿用 tiqian 现有选词分类：表意文字单选；字母/数字/连接符成词；连续空白成组；标点、强制换行
  单选；emoji ZWJ 等交互单元整体；行内对象整体。
- 按词移动按市面上通行编辑器逻辑处理：跳过连续空白，停在词单元首尾；标点等单元可作为 fallback
  停靠点。
- `ICU4X word segmenter` 作为后续演进方向，记录在文档中，本需求不引入。

### D5. 底层选区与光标几何必须从底层修复

现有 `selection_boxes` 存在以下功能缺失：

1. 只选中显式换行符（`\n` 等）时，零宽换行 cluster 导致左右边界相等，不产生任何选中矩形；
2. 跨显式换行选择时，上一行末尾没有“换行符被选中”的视觉占位；
3. 空行（只有换行 cluster 的行）被选中时同样丢失几何。

修复要求（阶段 0 已完成，见 R0011）：

- 在 core 统一选区几何实现，`layout_queries` 与 `LayoutResultReplayIndex` 不得长期保留两套会漂移的
  逻辑；`selection_boxes` 明确为“选区高亮几何”，对 `LineEndReason::MandatoryBreak` 且选区包含换行
  cluster 的情况生成换行占位矩形；
- 换行占位宽度 = 换行位置解析样式对应的字体高度乘以 `SELECTED_LINE_BREAK_WIDTH_RATIO = 0.25`；
  字体高度优先取匹配样式的 `IdeographicEmBox` 度量，其次首个匹配度量，最后回退 `font_size * (0.88 + 0.12)`；
- CRLF 作为一个换行 cluster 只占位一次，软换行不产生占位；只选换行符或空行同样产生矩形；
- `get_bounding_boxes` 保持“range 覆盖的 cluster 占用盒”的通用语义，不合成换行几何，两者文档上区分清楚；
- 光标几何收敛为 `layout_queries` 的共享实现，新增 `get_cursor_rect_with_width` 与 replay
  `cursor_rect_with_width`；原 1.0 宽度入口保留为包装；
- `PlainEditor` 的选区/光标几何只调用底层结果，不在编辑层补特殊矩形。

### D6. 底层性能缺陷与交互索引

确认以下底层缺陷，必须先修底层：

- `interaction_boundaries` / `get_selection_word_boundary` / `coerce_selection_offset` 每次调用重新扫描
  全文并分配 `Vec`；
- `positioned_clusters` / `positioned_clusters_for_line` 每次重复构建查找表与几何；
- 行定位（`get_line_for_offset`、`nearest_line_for_position`）等为线性扫描；
- 选区/光标几何存在重复实现。

方案（阶段 1 已完成，见 R0012）：

- core 新增 `TextInteractionIndex`（`core::source_interaction_boundaries`）：缓存字素边界、按既有选词
  规则预计算的词范围与行内对象范围，不依赖 `LayoutResult`；提供 `boundaries`、`coerce_offset`、
  `word_range` 等纯文本能力。
- core 新增轻量交互索引 `LayoutInteractionIndex`（`core::layout_interaction_index`）：缓存 positioned
  clusters 平铺与逐行分组以及 `TextInteractionIndex`，提供行定位、命中测试、光标矩形、词范围与选区
  矩形；行与 cluster 查找使用二分查找；不包含富文本背景、装饰等编辑不需要的数据。
- `LayoutResultReplayIndex` 内嵌 `interaction: LayoutInteractionIndex` 并移除重复 positioned 字段，
  replay 查询委托该索引。
- 现有无状态公开查询保留签名，内部共享同一套算法；高频调用方与 `PlainEditor` 使用索引，导航与连续
  拖拽应为 O(log n) 或摊还 O(1)。

### D7. PlainEditor 接口设计（不照搬 Driver）

`PlainEditor` 持有：文本缓冲、`TextStyle`、`ParagraphStyle`、宽度等布局参数、选区与 `Affinity`/`h_pos`、
IME compose 区间、缓存的 `LayoutResult` 与交互索引、`Generation`。引擎由调用方持有并显式传入。

接口分三类：

1. **纯状态操作（不需要 engine）**
   - 文本：`set_text`、`insert_or_replace_selection`、`delete_selection`、`delete`、`backdelete`、
     `delete_word`、`backdelete_word`；
   - IME：`set_compose`、`clear_compose`、`finish_compose`；
   - 查询：`text`（排除 preedit）、`raw_text`、`selected_text`、`raw_selection`、`raw_compose`、
     `compose_range`、`is_composing`、`generation`；
   - 样式/布局参数 setter 只标记布局待更新。
   - 文本修改更新缓冲、选区和 compose 区间；字素/词删除使用 core 纯文本边界，不依赖重排。
2. **需要最新布局的交互操作（接收 `&mut ParagraphLayoutEngine`）**
   - 光标移动、选择扩展、行/硬换行/文档边界移动、点击定位、双击/三击、拖拽与 Shift 点击；
   - 内部按需刷新布局，保证不会读到过期布局。
3. **渲染读取视图**
   ```rust
   let view = editor.layout(&mut engine); // 按需重排后返回只读视图
   let layout = view.result();            // &LayoutResult
   let boxes = view.selection_geometry();
   let caret = view.cursor_geometry(1.5);
   let area = view.ime_cursor_area();
   ```
   - `EditorLayout`（只读视图）借用编辑器，暴露布局结果、选区几何、光标几何、IME 候选区等；
   - 不引入 Driver 类型；交互完成后进入渲染，用视图读取，避免“忘记刷新读到旧布局”。

### D8. 编辑操作与删除语义

- 对齐 parley 的编辑能力集合（以 scalar / 字素 / 词粒度表达）：
  - `set_text`、`insert_or_replace_selection`、`delete_selection`、`delete`（向后删除一个交互单元）、
    `backdelete`（向前删除一个交互单元）、`delete_word`、`backdelete_word`；
  - 与 parley 对齐的选区/移动/扩展/点击/拖拽/行选择 API；
  - `Generation` 在内容、布局、选区变化时更新；仅 `h_pos` 变化不触发更新（具体实现细节在实现时确认）。
- 删除以字素簇为最小单位（组合字符、emoji ZWJ 序列、CRLF 整体删除），词级删除使用 D4 规则。
- 不做 byte 粒度编辑 API，除非平台 IME 有明确需求且另行讨论。

### D9. IME 行为

- 提供 `set_compose` / `clear_compose` / `finish_compose`，行为对齐 parley 产品语义：
  - `set_compose(text, cursor)`：开始或更新 preedit，替换当前选区；`cursor` 为 `Option<(usize, usize)>`，
    是相对 preedit 文本的 byte offset，`None` 表示隐藏光标；内部换算为 scalar 保存选区；
  - 编辑/删除后自动维护 compose 区间偏移；
  - `clear_compose` 移除 preedit 并恢复光标；`finish_compose` 提交 preedit 并保留选区；
  - `text()` 排除 preedit（零分配的分段文本视图，概念对齐 parley 的 `SplitString`），`raw_text()` 包含；
  - `show_cursor` 可由 IME 隐藏；
  - `ime_cursor_area()` 给出平台候选框区域。
- preedit 下划线：`PlainEditor` 通过 `LayoutInput::rich_text` 自动为 compose 范围添加下划线，同时暴露
  `compose_range()` 给渲染方；这不属于富文本编辑，只是 preedit 提示样式。
- 其余对外位置接口统一使用 `ScalarOffset` / `TextRange`。

### D10. 文档与流程

- 本次不更新任何 `docs/tracking*`；本需求与上游同步无关。
- 本 roadmap 是实施前和跨会话的当前状态入口；实现开始后按仓库流程创建
  `docs/iteration/<YYYY-MM-DD>-feat-<name>.md`，记录目标、范围、设计、兼容性、验证与回滚。
- 稳定架构决策（feature 边界、Affinity/坐标语义、底层交互索引与几何修复、PlainEditor 视图接口）在
  实施或完成时补 ADR，并同步 README 的 feature / API 说明。
- 本需求实现不应改变既有布局输出；如 golden/fixture 因选区几何或索引重构发生预期变化，必须单独说明
  并更新对应测试与文档。

## 4. 与 parley 的能力对照（验收标准）

| parley 能力 | tiqian 目标 |
| --- | --- |
| `Cursor`（index + Affinity） | `Cursor`（scalar offset + Affinity），LTR only |
| `Cursor::from_byte_index` / `from_point` | scalar offset / point 定位，含 Affinity 与显式换行规则 |
| `Cursor` 视觉/逻辑前后移动、按词移动、几何 | 对齐；移动基于 source 交互单元 |
| `Selection`（anchor/focus/粒度/h_pos） | 对齐；几何由底层统一提供并含显式换行占位 |
| `Selection` 行/硬换行/文档/词移动与扩展 | 对齐 |
| 双击选词、三击选行、Shift 点击、拖拽扩展 | 对齐 |
| `PlainEditor` 文本编辑、选区文本、Generation | 对齐（无 Driver，按 D7 设计） |
| `PlainEditor` IME compose、preedit 排除、隐藏光标、候选区 | 对齐；preedit 下划线按 D9 |
| accesskit 无障碍 | 明确不做 |
| bidi / RTL | 明确不做 |
| 富文本编辑 / undo / 多光标 | 明确不做 |

## 5. 术语与参考位置

- source interaction unit：`src/core/source_interaction_boundaries.rs` 定义的 UAX #29 扩展字素簇及行内对象边界。
- 选区几何：`src/core/layout_queries.rs` 的 `get_bounding_boxes` 等与 `src/core/layout_result_replay_index.rs`
  的 `selection_boxes` / `cursor_rect`。
- 选词规则：`get_selection_word_boundary`、`selection_word_kind`（表意文字、Unicode word character、
  连接符、空白、强制换行）。
- 布局入口：`src/layout/paragraph_layout_engine.rs` 的 `ParagraphLayoutEngine::layout(&mut self, LayoutInput)`。
- 行结束原因：`LineEndReason::{AutoWrap, MandatoryBreak, ParagraphEnd}`。
- 坐标：`ScalarOffset` / `TextRange`（R0001）。

## 6. 尚未确定、实现时需记录的细节

以下细节尚未确定，实现阶段需要落定并补进文档：

以上实现细节均已落定并记录在 ADR R0011–R0014 与各阶段迭代文档中；词移动与 no-std 测试矩阵已覆盖。
