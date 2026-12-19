// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/UnicodeScriptEvidence.kt

use icu_properties::{CodePointMapData, props::Script};

/**
 * 为语言敏感的 Common 标点提供稳定的 Unicode Script 证据。
 * Common、Inherited 和未分配标量均为中性：标点、空格和 ASCII 数字
 * 不参与决定周围引号的语言。
 */
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnicodeScriptEvidence {
    Neutral,
    EastAsian,
    Other,
}

pub(crate) fn is_east_asian_script(script: Script) -> bool {
    matches!(
        script,
        Script::Bopomofo
            | Script::Han
            | Script::Hangul
            | Script::Hiragana
            | Script::Jurchen
            | Script::Katakana
            | Script::KhitanSmallScript
            | Script::Nushu
            | Script::Seal
            | Script::Tangut
    )
}

pub mod unicode_script_evidence_classifier {
    use super::*;

    pub fn classify(character: char) -> UnicodeScriptEvidence {
        match CodePointMapData::<Script>::new().get(character) {
            script if is_east_asian_script(script) => UnicodeScriptEvidence::EastAsian,
            Script::Common | Script::Inherited | Script::Unknown => UnicodeScriptEvidence::Neutral,
            _ => UnicodeScriptEvidence::Other,
        }
    }
}
