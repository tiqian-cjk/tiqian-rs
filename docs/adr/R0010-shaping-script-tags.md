# ADR R0010: Shape request 使用实际 Unicode Script 标签

- Status: Accepted
- Date: 2026-12-17
- Implementation: Complete
- Relates: [R0003 统一字体后端](R0003-unified-font-backend.md), [Unicode 同步复核](../iteration/2026-12-17-bugfix-unicode-sync-review.md)

## Context

`FontRole` 描述字体选择类别，不等价于 Unicode Script。`CjkText` 覆盖汉字、假名和韩文；但 `shaping_script` 目前将 CJK 请求默认标为 `Hani`，仅对首个字符为 Hangul 的请求特判为 `Hang`。因此假名被标为 `Hani`，而以 Common 或 Inherited 字符开头的韩文也可能错过特判。`WesternText` 则查询文本中的第一个明确 Script，查询策略不一致。

Shaping request 的 script 应表达请求文本实际使用的 ISO 15924 标签。后端可使用该标签选择脚本相关的 OpenType shaping 行为。

## Decision

- 统一扫描请求文本，选取第一个明确的 Unicode `Script`，并映射为对应的 ISO 15924 短标签。
- `Common`、`Inherited` 和 `Unknown` 不建立脚本；扫描时跳过，允许组合标记等前缀之后的首个明确文字决定标签。
- 文本无明确脚本时，按字体角色回退：`WesternText` 使用 `Latn`；`CjkText` 与 `CjkPunctuation` 使用 `Hani`；其余角色不设置 script。
- 移除 Hangul 专门分支。`Hang`、`Hira`、`Kana`、`Hani` 等均由同一 ICU Script 查询和 ISO 15924 映射产生。
- 此决策不改变字体角色分类、文字分段或字体选择逻辑。

## Consequences

- Script 标签按文本实际文字标注，日文假名不再被强制标为 `Hani`。
- Hangul 标签不再依赖请求首字符，前置 Common/Inherited 字符不影响后续文字的识别。
- 混合 Script 请求仍由既有分段逻辑处理；若上游直接构造跨 Script 请求，标签代表其中首个明确 Script。
- 无明确文字的 CJK 标点仍以 `Hani` 作为 shaping 上下文默认值。

## Alternatives considered

- **保留 CJK 统一 `Hani` 加 Hangul 特判**：会继续将 Hiragana/Katakana 错标为 Han，并让角色间查询行为不一致。
- **按 FontRole 固定全部 Script**：不能表达同一字体角色内不同文字的实际标签。
- **使用 ICU Script enum 直接替代 ISO tag**：后端接口和 shaping 约定使用 ISO 15924 标签；应保留其标准短标签表示。

## Verification

- 测试 Hangul、Hiragana、Katakana、Han、CJK punctuation、Common/Inherited 前缀和 WesternText。
- 验证 Rust shaping 输入及字体后端请求均按 source text 选取 Script，不受 display text 替换影响。
- 运行相关 shaping 测试、全目标测试、默认与 no-std 编译检查及 fixture golden。
