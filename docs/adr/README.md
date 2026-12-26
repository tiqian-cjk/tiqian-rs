# tiqian-rs ADR 索引

ADR 记录 tiqian-rs 已接受的架构决定。每份记录使用 Context、Decision、Consequences、
Alternatives considered 和 Verification 说明当时的取舍与验证证据；后续改变既有决定时新增 ADR，
不改写原记录的背景与决策。

实施状态与历史过程见 `docs/iteration/`；Kotlin 上游同步状态与 Rust 有意差异见
[`docs/tracking.md`](../tracking.md) 和 [`docs/key-differences.md`](../key-differences.md)。

## 核心模型

- [R0001 核心 source coordinate 使用 Unicode scalar value](R0001-unicode-scalar-source-coordinates.md)
- [R0002 统一富文本旁路模型与绘制定义](R0002-unified-rich-text-paint-model.md)
- [R0003 统一字体后端](R0003-unified-font-backend.md)
- [R0004 显式字体后端的段落引擎构造](R0004-explicit-font-backend-engine.md)
- [R0005 运行时布局的局部回退](R0005-runtime-layout-local-fallback.md)
- [R0006 字体合成策略与最终字体实例身份](R0006-font-synthesis-final-face-identity.md)
- [R0007 CSS 风格自动间距与显式空格（待实施）](R0007-css-autospace-and-explicit-spaces.md)
- [R0008 空白处理策略与独立换行控制（待实施）](R0008-white-space-policy-and-wrapping.md)
- [R0009 连续同样式 CJK 文本批量 Shaping](R0009-batched-cjk-text-shaping.md)
- [R0010 Shaping 请求使用实际 Unicode Script 标签](R0010-shaping-script-tags.md)
- [R0011 显式换行选区几何与可变宽度光标几何](R0011-selection-geometry-and-caret-width.md)
- [R0012 底层交互索引与纯文本交互边界](R0012-interaction-index-and-text-boundaries.md)
- [R0013 纯文本光标与选区状态模型](R0013-cursor-selection-model.md)
- [R0014 PlainEditor 与 IME 组合输入](R0014-plain-editor-and-ime.md)
- [R0015 选区刷新与可编辑富文本 Demo 模型](R0015-selection-refresh-and-rich-demo-model.md)
- [R0016 空输入段落的行盒几何](R0016-empty-paragraph-geometry.md)
- [R0017 可复用的布局结果容器](R0017-reusable-layout-result.md)
- [R0018 高度限制、跨段续文与行尾省略](R0018-line-end-ellipsis.md)
