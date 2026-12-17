// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/ContextualQuoteRoleResolver.kt

use crate::common::{HashMap, HashSet};
#[cfg(feature = "debug-info")]
use alloc::format;
use alloc::vec::Vec;

use super::super::core::east_asian_spacing::unicode_east_asian_spacing;
use super::super::core::geometry::{ScalarOffset, scalar_offset};
use super::super::core::text::Text;
use super::super::core::unicode_script_evidence::{
    UnicodeScriptEvidence, unicode_script_evidence_classifier,
};
use super::super::font::font_policy::{FontRole, FontRoleContext};
#[cfg(feature = "debug-info")]
use super::quote_pair_analyzer::RoleResolutionDebugInfo;
use super::quote_pair_analyzer::{
    QuotePair, QuoteRoleDecision, is_digit_bound_closing_quote, is_non_cjk_in_word_apostrophe,
    is_non_cjk_word_internal_quote_pair,
};

/**
 * 从完整引号结构解析共享弯引号码点的字体角色。
 *
 * Unicode Script 将引号归入 Common，并建议按所在层级解析成对标点。因此本解析器不会让相邻的
 * 单个字符决定整对引号，而会依次考虑：
 *
 * 1. 成对引号所在层级两侧的强脚本文本；
 * 2. 已完成解析的外层引号；
 * 3. 引号对内部的全部强脚本文本；
 * 4. 文本混合或没有证据时的段落语言。
 *
 * 由空白分隔、且内部完全不含 CJK 的引号对仍作为独立 Western inline run。这样会保留
 * `（如 ‘O’, ‘Q’）` 的作者拼写，同时不让混合中文引号起始处的 Latin identifier 接管整对引号。
 */
pub struct ContextualQuoteRoleResolver<'a> {
    text: &'a Text,
    pairs: &'a [QuotePair],
    context: &'a FontRoleContext,
    pair_by_open: HashMap<ScalarOffset, QuotePair>,
    pair_by_close: HashMap<ScalarOffset, QuotePair>,
    parent_by_pair: HashMap<QuotePair, Option<QuotePair>>,
}

impl<'a> ContextualQuoteRoleResolver<'a> {
    pub fn new(text: &'a Text, pairs: &'a [QuotePair], context: &'a FontRoleContext) -> Self {
        let pair_by_open = pairs
            .iter()
            .copied()
            .map(|pair| (pair.open_index, pair))
            .collect();
        let pair_by_close = pairs
            .iter()
            .copied()
            .map(|pair| (pair.close_index, pair))
            .collect();
        let parent_by_pair = pairs
            .iter()
            .copied()
            .map(|pair| (pair, Self::find_parent(pairs, pair)))
            .collect();
        Self {
            text,
            pairs,
            context,
            pair_by_open,
            pair_by_close,
            parent_by_pair,
        }
    }

    pub fn resolve(&self) -> Vec<QuoteRoleDecision> {
        let mut decisions = Vec::new();
        let mut resolved_pairs = HashMap::new();
        let mut sorted_pairs = self.pairs.to_vec();
        sorted_pairs.sort_by(|left, right| {
            left.open_index
                .cmp(&right.open_index)
                .then_with(|| right.close_index.cmp(&left.close_index))
        });

        for pair in sorted_pairs {
            let decision = self.resolve_pair(pair, &resolved_pairs);
            resolved_pairs.insert(pair, decision.role);
            #[allow(unused_mut)]
            let mut open_decision = QuoteRoleDecision::new(pair.open_index, decision.role);
            #[allow(unused_mut)]
            let mut close_decision = QuoteRoleDecision::new(pair.close_index, decision.role);
            #[cfg(feature = "debug-info")]
            {
                open_decision.debug = decision.debug.clone();
                close_decision.debug = decision.debug;
            }
            decisions.push(open_decision);
            decisions.push(close_decision);
        }

        let paired_indices: HashSet<ScalarOffset> = self
            .pairs
            .iter()
            .flat_map(|pair| [pair.open_index, pair.close_index])
            .collect();
        let text_length = self.text.scalar_len();
        for raw_index in 0..text_length.value() {
            let index = scalar_offset(raw_index);
            if paired_indices.contains(&index)
                || !is_ambiguous_curly_quote(self.text.code_point_at_or_none(index))
            {
                continue;
            }
            let decision = self.resolve_unmatched(index);
            #[allow(unused_mut)]
            let mut quote_decision = QuoteRoleDecision::new(index, decision.role);
            #[cfg(feature = "debug-info")]
            {
                quote_decision.debug = decision.debug;
            }
            decisions.push(quote_decision);
        }

        decisions.sort_by_key(|decision| decision.index);
        decisions
    }

    fn resolve_pair(
        &self,
        pair: QuotePair,
        resolved_pairs: &HashMap<QuotePair, FontRole>,
    ) -> Resolution {
        let parent = self.parent_by_pair[&pair];
        let enclosing_start =
            parent.map_or(ScalarOffset::ZERO, |parent_pair| parent_pair.open_index + 1);
        let enclosing_end = parent.map_or(self.text.scalar_len(), |parent_pair| {
            parent_pair.close_index
        });
        let mut outer_evidence = ScriptEvidence::default();
        self.add_script_evidence_range(&mut outer_evidence, enclosing_start, pair.open_index);
        self.add_script_evidence_range(&mut outer_evidence, pair.close_index + 1, enclosing_end);
        let mut content_evidence = ScriptEvidence::default();
        self.add_script_evidence_range(
            &mut content_evidence,
            pair.open_index + 1,
            pair.close_index,
        );

        if self
            .text
            .code_point_before(pair.open_index)
            .is_some_and(is_ascii_space_or_tab)
            && content_evidence.has_western
            && !content_evidence.has_cjk
        {
            return Resolution::new(
                FontRole::WesternText,
                "DelimitedWesternQuotationRun",
                "whitespace-delimited-wholly-western-quotation",
            );
        }

        if is_non_cjk_word_internal_quote_pair(self.text, pair) {
            return Resolution::new(
                FontRole::WesternText,
                "NonCjkWordInternalQuotePair",
                "non-cjk-word-internal-quotation",
            );
        }

        if let Some(role) = outer_evidence.unambiguous_role() {
            return Resolution::new(
                role,
                "PairedPunctuationOuterScriptContext",
                "quote-pair-inherits-enclosing-level-script",
            );
        }

        if outer_evidence.is_mixed() {
            return self.paragraph_language_resolution("mixed-enclosing-level-script");
        }

        if let Some(enclosing_pair) = parent
            && let Some(role) = resolved_pairs.get(&enclosing_pair)
        {
            return Resolution::new(
                *role,
                "PairedPunctuationEnclosingQuoteContext",
                "quote-pair-inherits-enclosing-quotation",
            );
        }

        if let Some(role) = content_evidence.unambiguous_role() {
            return Resolution::new(
                role,
                "PairedPunctuationContentScriptContext",
                "quoted-content-script",
            );
        }

        self.paragraph_language_resolution(if content_evidence.is_mixed() {
            "mixed-quoted-content"
        } else {
            "no-strong-script-context"
        })
    }

    fn resolve_unmatched(&self, index: ScalarOffset) -> Resolution {
        if self.text.code_point_at_or_none(index) == Some(0x2019)
            && is_non_cjk_in_word_apostrophe(self.text, index)
        {
            return Resolution::new(
                FontRole::WesternText,
                "NonCjkInWordApostrophe",
                "non-cjk-in-word-apostrophe",
            );
        }

        // `NumericPrimeUnmatchedQuote`：数字后的未配对右引号表示分、秒或英寸记号，不是引文；
        // 真正的引号对会在前面的配对阶段处理。
        if is_digit_bound_closing_quote(self.text, index) {
            return Resolution::new(
                FontRole::WesternText,
                "NumericPrimeUnmatchedQuote",
                "digit-bound-unmatched-quote-as-prime",
            );
        }

        let left_role = index
            .checked_sub(1)
            .and_then(|start| self.nearest_strong_script_role(start, -1));
        let right_role = self.nearest_strong_script_role(index + 1, 1);
        if self
            .text
            .code_point_before(index)
            .is_some_and(is_ascii_space_or_tab)
            && right_role == Some(FontRole::WesternText)
        {
            return Resolution::new(
                FontRole::WesternText,
                "DelimitedUnmatchedWesternQuote",
                "whitespace-delimited-unmatched-western-quote",
            );
        }

        if let Some(left_role) = left_role
            && (right_role.is_none() || right_role == Some(left_role))
        {
            return Resolution::new(
                left_role,
                "UnmatchedQuoteSurroundingScriptContext",
                "unmatched-quote-surrounding-script",
            );
        }
        if let Some(right_role) = right_role
            && left_role.is_none()
        {
            return Resolution::new(
                right_role,
                "UnmatchedQuoteSurroundingScriptContext",
                "unmatched-quote-surrounding-script",
            );
        }
        self.paragraph_language_resolution(if left_role.is_some() && right_role.is_some() {
            "conflicting-unmatched-quote-context"
        } else {
            "no-unmatched-quote-context"
        })
    }

    fn nearest_strong_script_role(
        &self,
        start_index: ScalarOffset,
        direction: i32,
    ) -> Option<FontRole> {
        let mut index = start_index;
        let text_length = self.text.scalar_len();
        while index < text_length {
            if direction < 0 {
                if let Some(pair) = self.pair_by_close.get(&index) {
                    let Some(before_open) = pair.open_index.checked_sub(1) else {
                        break;
                    };
                    index = before_open;
                    continue;
                }
            } else if let Some(pair) = self.pair_by_open.get(&index) {
                index = pair.close_index + 1;
                continue;
            }

            if let Some(role) = self.strong_script_role(index) {
                return Some(role);
            }
            index = if direction < 0 {
                let Some(previous) = index.checked_sub(1) else {
                    break;
                };
                previous
            } else {
                index + 1
            };
        }
        None
    }

    fn paragraph_language_resolution(&self, _reason: &'static str) -> Resolution {
        let role = if unicode_east_asian_spacing::is_chinese_language_context(&self.context.locale)
        {
            FontRole::CjkPunctuation
        } else {
            FontRole::WesternText
        };
        Resolution {
            role,
            #[cfg(feature = "debug-info")]
            debug: RoleResolutionDebugInfo {
                source: "ParagraphLanguageQuoteContext".into(),
                reason: format!("{_reason}; paragraph-language={}", self.context.locale),
            },
        }
    }

    fn find_parent(pairs: &[QuotePair], pair: QuotePair) -> Option<QuotePair> {
        pairs
            .iter()
            .copied()
            .filter(|candidate| {
                *candidate != pair
                    && candidate.open_index < pair.open_index
                    && candidate.close_index > pair.close_index
            })
            .min_by_key(|candidate| candidate.close_index - candidate.open_index)
    }

    fn add_script_evidence_range(
        &self,
        evidence: &mut ScriptEvidence,
        start: ScalarOffset,
        end: ScalarOffset,
    ) {
        let mut index = start;
        while index < end {
            if let Some(nested_pair) = self.pair_by_open.get(&index)
                && nested_pair.close_index < end
            {
                index = nested_pair.close_index + 1;
                continue;
            }

            match self.strong_script_role(index) {
                Some(FontRole::CjkPunctuation) => evidence.has_cjk = true,
                Some(FontRole::WesternText) => evidence.has_western = true,
                _ => {}
            }
            index += 1;
        }
    }

    fn strong_script_role(&self, index: ScalarOffset) -> Option<FontRole> {
        let character = self.text.char_at_or_none(index)?;
        match unicode_script_evidence_classifier::classify(character) {
            UnicodeScriptEvidence::Neutral => None,
            UnicodeScriptEvidence::EastAsian => Some(FontRole::CjkPunctuation),
            UnicodeScriptEvidence::Other => Some(FontRole::WesternText),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct ScriptEvidence {
    has_cjk: bool,
    has_western: bool,
}

impl ScriptEvidence {
    fn is_mixed(self) -> bool {
        self.has_cjk && self.has_western
    }

    fn unambiguous_role(self) -> Option<FontRole> {
        match (self.has_cjk, self.has_western) {
            (true, false) => Some(FontRole::CjkPunctuation),
            (false, true) => Some(FontRole::WesternText),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Resolution {
    role: FontRole,
    #[cfg(feature = "debug-info")]
    debug: RoleResolutionDebugInfo,
}

impl Resolution {
    fn new(role: FontRole, _source: &'static str, _reason: &'static str) -> Self {
        Self {
            role,
            #[cfg(feature = "debug-info")]
            debug: RoleResolutionDebugInfo {
                source: _source.into(),
                reason: _reason.into(),
            },
        }
    }
}

fn is_ambiguous_curly_quote(code_point: Option<i32>) -> bool {
    matches!(code_point, Some(0x2018 | 0x2019 | 0x201C | 0x201D))
}

fn is_ascii_space_or_tab(code_point: i32) -> bool {
    matches!(code_point, 0x0020 | 0x0009)
}
