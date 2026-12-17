// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/UnicodeWordCharacter.kt

use icu_properties::{CodePointMapData, props::GeneralCategory};

/// 为词法边界提供 Letter/Mark/Number 成员判断。
#[allow(clippy::module_inception)]
pub mod unicode_word_character {
    use super::*;

    pub fn contains(character: char) -> bool {
        matches!(
            CodePointMapData::<GeneralCategory>::new().get(character),
            GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::TitlecaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
                | GeneralCategory::NonspacingMark
                | GeneralCategory::SpacingMark
                | GeneralCategory::EnclosingMark
                | GeneralCategory::DecimalNumber
                | GeneralCategory::LetterNumber
                | GeneralCategory::OtherNumber
        )
    }

    pub fn is_number(character: char) -> bool {
        matches!(
            CodePointMapData::<GeneralCategory>::new().get(character),
            GeneralCategory::DecimalNumber
                | GeneralCategory::LetterNumber
                | GeneralCategory::OtherNumber
        )
    }
}
