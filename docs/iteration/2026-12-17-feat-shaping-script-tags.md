# Unicode shaping script 标签一致化

## 目标

统一 CJK 与 WesternText 的 shaping script 查询：根据请求源文本中首个明确的 Unicode Script 产生 ISO 15924 标签，避免将平假名和片假名统一标为 Hani，并覆盖 Common/Inherited 前缀后的文字识别。

## 范围与设计

遵循 [ADR R0010](../adr/R0010-shaping-script-tags.md)。共用 ICU `Script` 查询与 ISO 15924 映射；无明确 Script 时按 FontRole 回退，WesternText 使用 Latn，CjkText/CjkPunctuation 使用 Hani，其他角色不设置标签。保留现有文字分段和字体角色规则。

## 验收与验证

覆盖 Hangul、Hiragana、Katakana、Han、CJK 标点、组合标记前缀、Common 字符前缀、WesternText 多文字和 display text substitution。运行相关 shaping 测试、全目标测试、golden、默认和 no-std 编译检查，以及文档风格检查。

## 回滚

若后端 shaping 对某类文本出现不兼容，可回滚本迭代实现并恢复角色默认标签；ADR 保留决策背景，重新评估标签兼容性与所需测试。
