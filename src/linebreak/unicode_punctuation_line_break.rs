// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/linebreak/UnicodePunctuationLineBreak.kt

use icu_properties::{CodePointMapData, props::LineBreak};

/**
 * 用于保护标点边界的 UAX #14 断行类别。此处并不宣称 Tiqian 实现了完整 Unicode Line Breaking
 * Algorithm：词、数字、combining mark 与特定 script 的规则仍位于现有 pipeline stage 中。
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnicodePunctuationLineBreakClass {
    BreakAfter,
    BreakBoth,
    ClosePunctuation,
    CloseParenthesis,
    Exclamation,
    HyphenHH,
    Hyphen,
    Inseparable,
    InfixNumericSeparator,
    Nonstarter,
    OpenPunctuation,
    Quotation,
    SymbolsAllowingBreakAfter,
    Other,
}

/// 与原文断行共用 Line_Break 属性。
#[allow(clippy::module_inception)]
pub mod unicode_punctuation_line_break {
    use super::*;

    pub fn class_of(character: char) -> UnicodePunctuationLineBreakClass {
        match CodePointMapData::<LineBreak>::new().get(character) {
            LineBreak::BreakAfter => UnicodePunctuationLineBreakClass::BreakAfter,
            LineBreak::BreakBoth => UnicodePunctuationLineBreakClass::BreakBoth,
            LineBreak::ClosePunctuation => UnicodePunctuationLineBreakClass::ClosePunctuation,
            LineBreak::CloseParenthesis => UnicodePunctuationLineBreakClass::CloseParenthesis,
            LineBreak::Exclamation => UnicodePunctuationLineBreakClass::Exclamation,
            LineBreak::UnambiguousHyphen => UnicodePunctuationLineBreakClass::HyphenHH,
            LineBreak::Hyphen => UnicodePunctuationLineBreakClass::Hyphen,
            LineBreak::Inseparable => UnicodePunctuationLineBreakClass::Inseparable,
            LineBreak::InfixNumeric => UnicodePunctuationLineBreakClass::InfixNumericSeparator,
            LineBreak::Nonstarter => UnicodePunctuationLineBreakClass::Nonstarter,
            LineBreak::OpenPunctuation => UnicodePunctuationLineBreakClass::OpenPunctuation,
            LineBreak::Quotation => UnicodePunctuationLineBreakClass::Quotation,
            LineBreak::BreakSymbols => UnicodePunctuationLineBreakClass::SymbolsAllowingBreakAfter,
            _ => UnicodePunctuationLineBreakClass::Other,
        }
    }
}
