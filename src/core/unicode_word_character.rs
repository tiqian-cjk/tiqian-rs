// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/UnicodeWordCharacter.kt

use icu_properties::{CodePointMapData, props::GeneralCategory};

/// 为词法边界提供 Unicode 18 Letter/Mark/Number 成员判断。
#[allow(clippy::module_inception)]
pub mod unicode_word_character {
    use super::*;

    pub const DATA_REVISION: &str = "18.0.0";
    pub const DATA_SOURCE: &str =
        "https://www.unicode.org/Public/18.0.0/ucd/extracted/DerivedGeneralCategory.txt";
    pub const DATA_SHA256: &str =
        "d6b151d2d40ee9b1876d26f417980f45ffae47b6055ccf7203cb31f07a030f94";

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
