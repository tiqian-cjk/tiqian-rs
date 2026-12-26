# 关键差异文档

本文档记录 tiqian-rs 实现与 Kotlin 上游在行为、实现和测试上的关键差异。

这些差异可能来源于：

1. 因代码简介性、架构设计、语言特性等技术决策原因造成。其并非疏忽或错误。这些差异不应作为同步时的差异结论。
2. Rust 版本先于 Kotlin 版本调整了其算法或架构，或提前修复了上游的错误。这些差异应当在同步时被指出，但不应作为需同步的项目。

该文档为手工或 AI 维护，每当决策认为某个差异应当出现时，其应当被记录在当前文档中。

## 关键差异列表（技术决策）

### CSS 风格自动间距与显式空格（已实现）

Rust 已实现 R0007：自动间距默认采用 `Insert`，已有显式空格时保留；`Replace` 在无空格时添加 gap，
在适用边界之间恰好一个有效 U+0020 时替换；折叠模式下多个原始空格折叠后也可由 `Replace` 替换。其他空格分隔字符阻止跨字符添加或替换自动间距。

上游 ADR 0009 的 `Insert` 同时替换已有空格，并将多个 U+0020 归一为一个 gap；Rust 保留显式空格，且由独立空白策略处理折叠。后续同步需保留这项决策差异。

自动间距不再承担多个空格的折叠；空白处理与行边空格行为由 R0008 独立管理，`Replace` 按
折叠后的有效空格数量判断。宽度预设、边界分类和自动间距抑制维持既有决策。完整语义与验收要求见
[`R0007-css-autospace-and-explicit-spaces.md`](adr/R0007-css-autospace-and-explicit-spaces.md)。

### 空白处理与独立换行控制（已实现）

Rust 已实现 R0008：空白模式采用 `Collapse`、`PreserveBreaks`、`Preserve`、`BreakSpaces`，与
`Wrap / NoWrap` 和自动间距独立组合，并已接入布局 pipeline、geometry 与 replay。核心默认
`PreserveBreaks + Wrap + Insert`；多行输入框推荐 `BreakSpaces + Wrap`，保留行首尾空格占位及交互宽度；
`Preserve + Wrap` 提供 CSS 风格行尾悬挂，悬挂范围可通过 `occupied_bounds` 查询。相关公开字段和占位查询已提供。

上游及 Rust 旧有的 `LineEdgeWordSpaceCollapse` 无条件折叠行首、行尾普通空格；Rust 现由 R0008
的可配置策略取代，并相应处理断行成本与最终几何。同步时保留此决策差异。Phase5 全量测试、
57 项 fixture golden、浏览器、仓库字体验证及性能比较均已执行，证据见当前联合迭代。
具体组合顺序、与 R0007 的关系及验收要求见
[`R0008-white-space-policy-and-wrapping.md`](adr/R0008-white-space-policy-and-wrapping.md)。

### Source coordinate 使用 Unicode scalar value

R0001 已决定 tiqian-rs 的核心和公开 Rust API 使用 Unicode scalar value 表示 source offset 与
range。Kotlin 上游继续使用 UTF-16 code unit；这一差异是 Rust 的有意架构决策，不属于待同步项。

Rust `Text` 保持 UTF-8 存储，Rust `str` 与 HarfBuzz 等边界继续使用 UTF-8 byte offset。selection、
emoji shaping 和紧急断行使用独立的 source interaction boundary，不能退化为任意 scalar boundary。

实施完成后，Rust 本地 fixture、golden、debug dump 与测试预期同步使用 scalar coordinate；Kotlin
fixture 和 golden 不参与 Rust 日常验证。

### Unicode 数据源

Haxe 上游在仓库中维护 Unicode 属性表，tiqian-rs 使用 ICU4X 编译期属性数据。属性封装不再维护独立的 Unicode 文件版本、URL 和 SHA 常量。后续同步按行为及一致性用例核对，保留 Rust 本地生成表和测试快照各自的来源信息。

### 统一字体后端

Kotlin 上游在普通布局路径中分别使用 fallback、文本 shaping 与字体度量接口。Rust 已接受 R0003：普通
`ParagraphLayoutEngine` 接入一个统一字体后端，由它按候选顺序执行完整 shaping，并返回最终
`FontFaceId`、glyph、metrics 和候选尝试信息。

该差异确保 layout、metrics 与 glyph replay 使用同一个已解析 face，避免在调用方预先查询 cmap。Rust
当前保持一次 backend shaping request 对应一个最终 face；段落内部不同 request 可以独立选择 face，适用范围为简体中文横排的 CJK、Latin 与 emoji。详细模型与
验证要求见 [`R0003-unified-font-backend.md`](adr/R0003-unified-font-backend.md) 与
[`2026-09-15-feat-unified-font-backend.md`](iteration/2026-09-15-feat-unified-font-backend.md)。

### 字体 shaping Script 标签（R0010）

Rust 按请求源文本中的首个明确 Unicode Script 生成 ISO 15924 标签。与上游目前将 CJK 默认标为 `Hani`、仅将 Hangul 标为 `Hang` 的策略不同，Rust 也会为 Hiragana 和 Katakana 分别传递 `Hira`、`Kana`。无明确 Script 时，CJK 角色回退为 `Hani`，WesternText 回退为 `Latn`。这是 R0010 的有意行为差异，后续同步需保留并验证新标签对接入后端的兼容性。

### 布局结果容器复用 API（R0017）

Rust 新增 `ParagraphLayoutEngine::layout_into(&mut self, LayoutInput, &mut LayoutResult)`，允许调用方复用结果容器容量。该 API 不保证每个内部集合都复用，也不改变公开结果字段类型。现有 `layout()` 签名、`LayoutResult` 字段类型和布局输出保持不变，引擎不保留历史结果，复用覆盖后旧结果内容失效。该能力主要用于连续改宽和重复测量，属于 Rust 先行 API 差异，后续同步不要求上游补齐。设计见 [`R0017-reusable-layout-result.md`](adr/R0017-reusable-layout-result.md)，性能与验证见 [2026-12-20 性能迭代记录](iteration/2026-12-20-perf-tiqian-parley-layout.md)。

### 连续同样式 CJK 文本批量 Shaping（已实现）

Kotlin 上游对 `CjkText` 按单字粒度逐一调用文本 shaping。Rust 已接受并实现 R0009：在 `shape_paragraph` 中，
将连续、相邻、同样式且不在渐进技术断行范围内的单标量 `CjkText` 合并为一个 `run_range` 发起单次
`FontBackend::shape` 调用。

仅当首选字体完整覆盖整段 run（`attempts.len() <= 1` 且无缺失字形）且 backend 将结果按字拆分为逐字
`Cluster` 时采纳批量结果；否则在当前循环内直接退回逐字 shaping（保持 `O(n)`、严守 R0003 单字 fallback
语义，并对不拆分的旧式 backend 自动降级）。该差异属于性能优化架构决策：布局几何与断行结果保持一致，
仅在开启 `debug-info` 时将连续同样式汉字合并为 `run_range` 级别的 `ShapingDecisionInfo` 与 `FontResolution`，
且字体若存在跨汉字上下文 OpenType 规则时会按连续上下文生效。详细决策见
[`R0009-batched-cjk-text-shaping.md`](adr/R0009-batched-cjk-text-shaping.md) 与
[`2026-12-08-perf-batched-cjk-shaping.md`](iteration/2026-12-08-perf-batched-cjk-shaping.md)。

### 显式字体后端的段落引擎构造

Kotlin 保留 `ExplainableStubParagraphLayoutEngine` 的历史名称。Rust 已接受 R0004：普通段落引擎必须通过
`ParagraphLayoutEngineBuilder` 显式接收 `FontBackend`，并构造唯一的 `ParagraphLayoutEngine`。确定性 fixture
backend 只位于 `tests/support/`，不会成为生产 crate 的默认依赖。

该差异将生产字体资源接入与 fixture 支持分开，同时保持两者使用同一段落 layout pipeline。实施范围和
验证要求见 [`R0004-explicit-font-backend-engine.md`](adr/R0004-explicit-font-backend-engine.md) 与
[`2026-09-16-feat-explicit-font-backend-engine.md`](iteration/2026-09-16-feat-explicit-font-backend-engine.md)。

### 字体合成策略与最终字体实例身份

Kotlin 上游的 `TextStyle` 仅表达 `fontWeight` 与 `italic` 请求，`FontFaceId` 是平台字体目录定义的不透明
字符串。它没有调用方可继承的仿粗、仿斜许可，也没有表达 backend 实际采用的软件合成参数。

Rust 已接受 R0006：`TextStyle.font_synthesis` 用 `FontSynthesis` 表示允许的 weight、style 合成能力；
`TextStyleOverride` 未指定时继承、指定时整体替换。backend 在物理静态 face 和标准 OpenType variation axis
仍不能满足请求时，才按该策略生成软件合成。最终采用的参数保存在 `FontSynthesisInstance`，并与物理资源、
collection member、实际 variation 一起组成最终 `FontFaceId`。

因此，同一物理字体的 normal、实际 variation 与不同合成实例可分别参与 glyph replay、metrics、图集和
debug 输出；软件合成不伪装为 OpenType variation。平台 backend 决定仿粗和仿斜的几何实现。完整决策与
验证要求见 [`R0006-font-synthesis-final-face-identity.md`](adr/R0006-font-synthesis-final-face-identity.md) 与
[`2026-09-21-feat-font-synthesis-contract.md`](iteration/2026-09-21-feat-font-synthesis-contract.md)。

### 统一富文本旁路模型

Rust 已实施 R0002：`ColorSpan` 与单 role 的 `RichTextSpan` 已合并为统一的富文本旁路输出。
Kotlin 上游仍使用旧模型，因此这是当前实现差异。

模型边界、数据结构与迁移规则见
[`R0002-unified-rich-text-paint-model.md`](adr/R0002-unified-rich-text-paint-model.md)；实施记录见
[`2026-09-06-feat-unified-rich-text-paint-model.md`](iteration/2026-09-06-feat-unified-rich-text-paint-model.md)。

#### R0002 附注：rich-text layout projection 在 builder scope 内完成

Kotlin 的 `RichTextLayoutProjection` 对旧的单 role `RichTextSpan` 列表提供独立的 projection API：它将
render-only range 的边界、link/inline-code/technical 的断行策略、自动空格抑制与背景水平 padding 分别转为
`LayoutInput` 的 source boundary、`LineBreakSpan`、suppressed range 和 `InlineBoxSpan`。

Rust 的统一富文本旁路模型不提供这组一对一的公开 projection 函数。`ParagraphBuilder` 在关闭 `Link`、
`Technical`、`InlineCode` 和 `RichText` scope 时直接记录等价的布局输入；`build()` 再把 rich-text range
endpoint 写入 source boundary，并把 Background layer 的 horizontal padding lower 为 `InlineBoxSpan`。Rust 的
`RichTextSpan` 可以携带多个 layer 与独立 semantic，不能机械映射为 Kotlin 的单 role span。

因此，builder 主路径中的可观察布局行为已同步；独立 projection API 是 R0002 的有意实现差异。仅在出现
“外部富文本 AST 直接生成 Rust `RichTextSpan`，并需要由核心统一 lower”为实际使用场景时，再设计一个以 Rust
layer/semantic 模型为输入的单一 projection 入口，不能同时保留第二套 lowering 规则。

### 富文本范围身份与逐 cluster 几何

Kotlin 的 `RichTextSpan`、`RichTextLayer` 与 `DecorationSpan` 都没有调用方可声明的范围身份字段，
逐 cluster 的最终富文本几何也只存在于逐行查询结果中。下游需要按排版单元增量绘制连续背景、线条与
装饰（逐字显示），并且必须能判断哪些几何属于同一个 authored range。

Rust 由此新增两项能力：

- `RichTextLayer.id` 与 `DecorationSpan.id` 接受调用方声明的可选 `u32` 身份，并在记录、逐行与逐
  cluster 几何输出中原样保留；装饰与行内代码 scope 提供对应的 `*_with_id` 入口，`ParagraphBuilder`
  另提供 `source_boundary` / `source_boundaries` 声明输入分片边界；
- `LayoutResult::rich_text_layer_cluster_segments()` 与 `decoration_cluster_segments()` 在既有逐行最终
  几何上按 positioned cluster 切分，输出平铺该行段的片段，并附带产生它的范围身份。

两项能力均为 Rust 先行，Kotlin 上游没有对应 API；`ParagraphBuilder` 的 boundary 入口把
`TiqianTextContent.source_boundaries` 暴露给调用方，不改变 cluster 切分规则。实施与验证记录见
[`2026-09-25-feat-rich-text-range-identity-and-cluster-geometry.md`](iteration/2026-09-25-feat-rich-text-range-identity-and-cluster-geometry.md)。

## 关键差异列表（实现差异）

### en-US 断词加载

上游 ADR 0029 在编译期打包 en-US TeX 模式和例外；默认引擎在首次断词请求时取得读取共享表的断词器。
Rust 保留原始 TeX 数据，通过 `ParagraphLayoutEngineBuilder::new()` 取得默认断词器时解析，解析结果由
进程内的 `OnceBox` 共享。两边使用相同的内置 TeX 数据和 Liang 断词规则。

Rust 保留现状，让调用方在初始化引擎时承担解析开销，避免把这笔开销移到首次触发断词的排版请求。
编译期打包本轮不移植。Rust 实现见
[`english_hyphenation.rs`](../src/linebreak/english_hyphenation.rs) 和
[`paragraph_layout_engine.rs`](../src/layout/paragraph_layout_engine.rs)。上游变更见
[同步记录](tracking/2026-12-07-246f36d5-bb2c6974.md#保留-rust-实现)。

### 字体度量的逐次查询

上游在跨重排缓存中复用字体度量与逐簇索引。Rust 的 `FontBackend::metrics` 每次布局重新查询，接口不约定度量结果跨调用稳定，因此上游的度量缓存与逐簇度量索引不能直接移植。若将来为该接口补充稳定性约定，可重新评估这两项优化。

其余跨重排、标点几何与绘制查询的上游优化，Rust 的实现选择与测量结果记录在[同步记录](tracking/2026-12-07-246f36d5-bb2c6974.md)，不作为长期差异条目。

### 单点交互查询统一到 interaction boundary

Kotlin 的 `getCursorRect`、`getLineForOffset`、`getBoundingBox` 与
`getOffsetForPosition` 保留原始 UTF-16 offset；只有
`coerceSelectionOffset` 和 `getSelectionOffsetForPosition` 保证返回 interaction boundary。

Rust 的对应单点查询采用更严格的公开 API 约定：

- `get_cursor_rect`、`get_line_for_offset` 与单点 `get_bounding_box` 收到 interaction unit
	内的 scalar offset 时，先调整到最近边界；等距时取后一个边界；
- `get_offset_for_position` 返回调整到最近边界后的 offset；
- `coerce_selection_offset` 与 `get_selection_offset_for_position` 继续提供显式方向或几何距离驱动的
	caret 吸附；
- `get_selection_word_boundary` 保留原始 scalar offset，用它定位所属 interaction unit 后再返回完整
	unit 或扩展后的词范围。这一点与 Kotlin 的双击选词语义一致，不属于该差异。

因此 Rust 不会通过普通单点查询暴露组合标记、CRLF、区域指示符对、Hangul 序列、emoji modifier
或 ZWJ emoji 序列内部的位置。该取舍已由
`docs/iteration/2026-09-03-feat-unicode-scalar-source-coordinates.md` 的交互查询设计确认，作为 Rust
scalar source coordinate API 的安全不变量，当前无需同步。

### 运行时布局的局部回退

Rust 已接受 R0005：运行时布局不以完整输入 validate、构造器 panic 或局部 `expect` 确认调用方数据、
可插拔 backend 输出和 renderer 参数。异常只在消费点回退为当前 span、cluster、line、decision 或 layer 的
局部结果，后续内容和下一次 layout 继续处理；回退通过固定 `warn` 交由调用方日志配置观察。

Kotlin 上游若保留更严格的运行时检查，同步时应按 R0005 在 Rust 消费点实现局部回退，确保运行时布局
继续处理后续内容。实现范围和验证记录见
[`R0005-runtime-layout-local-fallback.md`](adr/R0005-runtime-layout-local-fallback.md) 与
[`2026-09-18-feat-runtime-layout-local-fallback.md`](iteration/2026-09-18-feat-runtime-layout-local-fallback.md)。

### Prepared paragraph JSON 输出

Kotlin 使用 `PreparedParagraph` JSON 作为 Web snapshot、prepared-DOM 和浏览器字体回退之间的计划 wire。
tiqian-rs 当前没有对应的 Web 或 FFI 消费者，也没有外部调用者，因此不公开该 JSON 序列化 API。Rust 调用方
直接消费 `LayoutResult` 中的行、cluster、glyph replay 数据和结构化 debug 信息；未来出现实际 wire 消费者时，
再根据该消费者的输入输出定义设计单一接口。

删除记录见
[`2026-09-19-feat-remove-unused-prepared-paragraph-json.md`](iteration/2026-09-19-feat-remove-unused-prepared-paragraph-json.md)。

### 高度限制、跨段续文与行尾省略

Rust 用 `max_lines` 和 `max_height` 共同限制段首连续可见行。开启块省略时只输出完整行；关闭时保留与容器相交的末行，交给渲染器裁剪。`layout.has_hidden_lines` 表示本段有行未完整显示，包含被裁剪的半行。`BlockContinuation` 区分文末、存在后段和已确认后段放不下，外部续文不占本段原文坐标。独立空段用 R0016 的 `layout.empty_line` 承载标记。

Rust 本地的 `inline_ellipsis` 与 `block_ellipsis` 分别处理超宽行和被截短的段落。标记只附着在可见行上，原文坐标不变。重放索引和交互几何只包含可见正文；标记有独立的字形位置，命中映射到截断边界。同步时保留这两类配置及行级隐藏范围，约定见 [R0018](adr/R0018-line-end-ellipsis.md)。

### 空输入段落几何

Kotlin 上游对空文本不产出任何行盒或光标几何，空输入的光标查询退化为零矩形。Rust 在
[R0016](adr/R0016-empty-paragraph-geometry.md) 中为布局引擎产生的空文本结果保留一个不进入
`LayoutResult.lines` 的空行盒，并提供 `empty_line_box` 查询；可变宽度光标查询、交互索引与
`Cursor::geometry` 在空结果上复用该行盒，`PlainEditor` 空输入因此获得有效的光标与 IME 候选区几何。

这是 Rust 先行补齐的底层几何能力；`LayoutResult.lines`、空段占行约定与既有布局输出保持不变。后续
同步时保留该字段与查询入口。实施与验证见
[`2026-12-20-feat-empty-paragraph-geometry.md`](iteration/2026-12-20-feat-empty-paragraph-geometry.md)。

### PlainEditor 与 IME 组合输入

Kotlin 上游没有与 parley `PlainEditor` 对应的核心纯文本编辑器状态层，IME preedit 与布局失效由平台
输入控件维护。

Rust 在 [R0014](adr/R0014-plain-editor-and-ime.md) 中于 `editing` feature 内提供：

- `PlainEditor` 管理纯文本缓冲、样式、宽度、选区、compose 区间、缓存的 `LayoutResult` / 交互索引与
  `Generation`，外部 `ParagraphLayoutEngine` 由调用方持有；
- 纯状态编辑与删除不依赖引擎，按原子交互单元或纯文本词移动删除；
- `layout(&mut engine)` 返回只读 `EditorLayout` 视图，提供选区/光标几何、IME 候选区、复制投影与文本视图；
- IME preedit 使用平台 byte offset 作为组合内 cursor 输入并换算为 scalar，`text()` 通过 `SplitText`
  零分配排除 preedit，自动生成 preedit 下划线与 source boundary，并处理隐藏光标、提交与取消。

这是 Rust 先行提供的核心编辑器状态层；布局输出与既有查询不变。后续同步时保留该层，不将其与平台输入
控件合并。实施与验证见
[`2026-12-20-feat-plain-editor-ime.md`](iteration/2026-12-20-feat-plain-editor-ime.md)。

### 纯文本光标与选区状态模型

Kotlin 上游把光标与选区交互分散在平台选择控制器中，核心库没有独立的 `Cursor` / `Selection` 状态模型，
也没有仅依赖 source 交互单元的键盘移动与选区粒度语义。

Rust 在 [R0013](adr/R0013-cursor-selection-model.md) 中于 `editing` feature 内提供：

- 基于 `ScalarOffset` 与 `Affinity` 的 `Cursor`，仅用亲和性消除软换行边界歧义，不包含 RTL 分支；
- 使用 `TextInteractionIndex::unit_boundaries` 的移动与行内对象原子单元，包含视觉移动、按词跳过空白、
  物理/硬换行、文档边界与保持 `h_pos` 的上下移动；
- `Selection` 的锚点/焦点、`Cluster` / `Word` / `Line` 粒度、双击/三击/Shift 点击/拖拽扩展，
  以及复用底层 `selection_boxes` 的选区几何；`Selection::refresh(result, index)` 在布局或文本变化后
  统一约束选区端点并保留方向、粒度与 `h_pos`。

这是 Rust 先行提供的核心纯文本编辑状态层；布局输出与既有查询不变。后续同步时保留该层，不将其与
平台选择控制器合并。实施与验证见
[`2026-12-20-feat-cursor-selection.md`](iteration/2026-12-20-feat-cursor-selection.md)。

### 底层交互索引与纯文本交互边界

Kotlin 上游的交互查询在每次调用时扫描全文 interaction boundary 并线性查找行或 cluster，
`LayoutResultReplayIndex` 还单独保存一份 positioned cluster；词与字素边界没有不依赖布局结果的
纯文本入口。

Rust 在 [R0012](adr/R0012-interaction-index-and-text-boundaries.md) 中建立两层底层索引：

- `TextInteractionIndex` 不依赖 `LayoutResult`，缓存扩展字素边界、既有选词规则对应的词范围与行内对象
  范围，供删除、边界判断与词移动使用；
- `LayoutInteractionIndex` 缓存 positioned cluster、逐行分组与文本索引，提供行定位、命中测试、
  光标矩形、词范围与选区矩形，行/cluster 查找使用二分查找；
- `LayoutResultReplayIndex` 内嵌 `interaction` 索引，移除重复的 positioned cluster 字段，replay 查询
  委托该索引。

这是 Rust 先行修复底层性能缺陷并补齐纯文本能力的差异；布局输出与既有公开查询结果保持不变。后续
同步时保留 Rust 索引层，不恢复逐次全文扫描与重复 cluster 构建。实施与验证见
[`2026-12-20-feat-core-interaction-index.md`](iteration/2026-12-20-feat-core-interaction-index.md)。

### 显式换行选区几何与可变宽度光标

Kotlin 上游的 `LayoutResultReplayIndex.selectionBoxes` 只按可见 cluster 分段，零宽显式换行 cluster 不产生
矩形，因此只选中 `\n`/CRLF、跨显式换行选择或选中空行时会丢失选区几何；`cursorRect` 固定宽度 1.0。

Rust 在 [R0011](adr/R0011-selection-geometry-and-caret-width.md) 中从底层修复并补齐能力：

- `selection_boxes` 对选中的显式换行 cluster 追加换行占位并与该行矩形合并，CRLF 只占位一次，
  软换行不产生占位；占位宽度为解析字体高度的 0.25 倍；
- `get_bounding_boxes` 保持 range 覆盖的 cluster 占用盒语义，不合成换行几何；
- 新增 `get_cursor_rect_with_width` 与 `cursor_rect_with_width` 支持可变光标宽度，原 1.0 宽度入口保留；
- 光标与单行选区几何收敛为 `layout_queries` 中的共享实现，replay 查询逐行委托。

这是 Rust 提前修复上游错误并补齐产品能力的差异；后续同步时保留 Rust 行为，不恢复缺失几何。实施与
验证见
[`2026-12-20-bugfix-selection-break-geometry.md`](iteration/2026-12-20-bugfix-selection-break-geometry.md)。

## 关键差异列表（其他）

### Rust 本地 layout fixture 与 golden

Rust 在 `crates/tiqian-tests/tests/fixture_layout/` 维护 57 项 deterministic stub fixture 与完整 layout dump golden。
它们由 `cargo test -p tiqian-tests --test layout_fixture_golden_test` 执行，并作为 Rust 日常排版回归测试。
Kotlin fixture、golden、recorded shaping evidence 和相邻 checkout 不属于 Rust 测试依赖。

### Kotlin Paragraph-DP 实验与调优探针

Kotlin `ParagraphDpReferenceExperiment.kt` 保留为上游的算法实验，不迁移到 tiqian-rs。它包含 reference DP、fixture 扫描和基准输出，不属于 Rust 排版引擎的生产行为或默认回归测试。Rust 的 Paragraph-DP 正确性由独立的line-breaker、coverage 与 tier-pool 测试覆盖。

Kotlin `ParagraphDpTuningProbe.kt` 的两个函数使用 JVM `AwtTextShaper` 和 AWT 字体 advance 评估中文正文的拉伸与压缩观感。tiqian-rs 没有同源 AWT 字体 shaping 后端，stub 的测量值不等价，因此这两个 AWT 调优 probe 不适用。
