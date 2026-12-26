// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/ParagraphShapingStage.kt

#[cfg(feature = "debug-info")]
use super::super::clreq::clreq_profile::CjkPunctuationGlyphSubstitution;
use super::super::clreq::clreq_profile::{
    ClreqPunctuationGlyphSubstitutor, clreq_punctuation_policies,
};
use super::super::core::geometry::{ScalarOffset, TextRange, text_range};
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::{BreakOpportunityDecisionInfo, ShapingDecisionDebugInfo};
use super::super::core::layout_model::{
    Cluster, EmergencyTrackingEligibilityDecisionInfo, EmergencyTrackingReason, Glyph,
    RejectedTierSet, ShapingDecisionInfo, StrongNonLexicalReason, SyntheticClusterKind,
};
use super::super::core::source_interaction_boundaries::source_grapheme_boundaries;
use super::super::core::text::Text;
use super::super::core::text_model::{InlineObjectSpan, LayoutInput, LineBreakPolicy, TextStyle};
use super::super::font::font_policy::FontRole;
use super::super::linebreak::hyphenation::Hyphenator;
use super::super::shaping::font_backend::{
    FontBackend, FontBackendRequest, FontBackendShapingResult, FontResolution,
};
use super::super::shaping::text_shaper::{
    ShapingResult, UNVERIFIED_DISPLAY_SUBSTITUTION_COVERAGE_ISSUE,
};
use super::cluster_role_resolution::ResolvedClusterRange;
use super::progressive_break_decisions::{ProgressiveBreakOpportunity, ProgressiveBreakTier};
use super::white_space::{WhiteSpaceAction, WhiteSpaceKind, WhiteSpaceUnit};
use crate::common::{Arc, HashMap, HashSet};
use crate::core::unicode_word_character::unicode_word_character;
#[cfg(feature = "debug-info")]
use alloc::format;
use alloc::{borrow::ToOwned, string::String, vec, vec::Vec};
use icu_properties::{
    CodePointMapData,
    props::{GeneralCategory, LineBreak, Script},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SegmentBreak {
    Normal,
    Emergency,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphShapingStageResult {
    pub shaping_results: Vec<Arc<ShapingResult>>,
    pub hyphen_offsets: HashSet<ScalarOffset>,
    /// 记录正文额外开放的断点，区分正常断词和超长片段的紧急拆分。
    pub(crate) segment_breaks: HashMap<ScalarOffset, SegmentBreak>,
    pub(crate) mixed_word_width: f32,
    pub hyphen_advance: f32,
    pub hyphen_glyphs: Vec<Glyph>,
    #[cfg(feature = "debug-info")]
    pub substitution_rollbacks: HashMap<TextRange, String>,
    /// shaping 实际采用的显示替换，按 segment range 记录。
    ///
    /// debug 汇编直接复用这些结果，不再第二次调用替换器；`display_text` 因此
    /// 与测量、绘制使用的那份是同源的。
    #[cfg(feature = "debug-info")]
    pub substitutions: HashMap<TextRange, CjkPunctuationGlyphSubstitution>,
    #[cfg(feature = "debug-info")]
    pub break_opportunity_decisions: Vec<BreakOpportunityDecisionInfo>,
    pub emergency_tracking_eligibility_decisions: Vec<EmergencyTrackingEligibilityDecisionInfo>,
    pub progressive_break_offsets: HashMap<ScalarOffset, ProgressiveBreakOpportunity>,
    pub segment_shaping_cache: HashMap<TextRange, Arc<ShapingResult>>,
    pub segment_font_resolutions: Arc<HashMap<TextRange, FontResolution>>,
    /// 按 `(range.start(), range.end())` 预排好序的字体解析表，供下游阶段直接遍历。
    pub(crate) sorted_font_resolutions: Arc<Vec<FontResolution>>,
}

/// 宽度相关的 shaping stage：先解析 display substitution 与西文 token 断点，再返回保持 source range 的 cluster/glyph evidence。
#[allow(clippy::too_many_arguments)]
pub fn shape_paragraph(
    font_backend: &dyn FontBackend,
    hyphenator: &dyn Hyphenator,
    input: &LayoutInput,
    text: &Text,
    font_size: f32,
    measure: f32,
    cluster_ranges: &[ResolvedClusterRange],
    white_space_units: &HashMap<TextRange, WhiteSpaceUnit>,
    inline_object_by_range: &HashMap<TextRange, InlineObjectSpan>,
    punctuation_glyph_substitutor: &ClreqPunctuationGlyphSubstitutor,
    style_at: &dyn Fn(ScalarOffset) -> TextStyle,
    emphasis_italic_at: &dyn Fn(ScalarOffset) -> bool,
    rejected_technical_tiers_by_span: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    cached_segment_shaping: &HashMap<TextRange, Arc<ShapingResult>>,
    cached_segment_font_resolutions: &HashMap<TextRange, FontResolution>,
    #[cfg(feature = "debug-info")] cached_substitution_rollbacks: &HashMap<TextRange, String>,
) -> ParagraphShapingStageResult {
    // `ShapingResult` clone 会复制 cluster、glyph run 与 decision 三个向量，是这里最贵的一项。
    // 它只用于 segment 命中复用，不会被下游消费，因此改为「本次新增项」局部表：
    // 查询时先查新增项，再查传入的基础缓存，不再整份复制。
    let mut added_shaping: HashMap<TextRange, Arc<ShapingResult>> =
        HashMap::with_capacity(cluster_ranges.len());
    // 字体解析供下游读取，需要完整集合，保持原有语义。
    let mut segment_font_resolutions = cached_segment_font_resolutions.clone();
    segment_font_resolutions.reserve(cluster_ranges.len());
    #[cfg(feature = "debug-info")]
    let mut rollbacks = cached_substitution_rollbacks.clone();
    #[cfg(feature = "debug-info")]
    let mut substitutions: HashMap<TextRange, CjkPunctuationGlyphSubstitution> = HashMap::new();
    let mut shape_segment = |role: FontRole, range: TextRange| -> Arc<ShapingResult> {
        if let Some(cached) = added_shaping
            .get(&range)
            .or_else(|| cached_segment_shaping.get(&range))
            && segment_font_resolutions.contains_key(&range)
        {
            // 命中时共享同一份不可变结果，不复制 cluster、glyph run 与 decision。
            return cached.clone();
        }
        if let Some(unit) = white_space_units.get(&range) {
            let source = text.slice_text(range);
            let hidden = matches!(
                unit.action,
                WhiteSpaceAction::Collapse | WhiteSpaceAction::Remove
            );
            let tab = unit.kind == WhiteSpaceKind::Tab && unit.action == WhiteSpaceAction::Preserve;
            if hidden || tab {
                let display = if tab { source.clone() } else { Text::new() };
                let cluster = Cluster::synthetic(
                    range,
                    source.clone(),
                    display.clone(),
                    SyntheticClusterKind::WhiteSpace,
                    0.,
                );
                let builder = ShapingDecisionInfo::builder(range);
                #[cfg(feature = "debug-info")]
                let builder = builder.debug_info(ShapingDecisionDebugInfo {
                    source_text: source,
                    display_text: display,
                    font_face: None,
                    glyph_count: 0,
                    advance: 0.,
                    source: "WhiteSpace".to_owned(),
                    reason: format!("WhiteSpace:{:?}:{:?}", unit.kind, unit.action),
                    script: None,
                    language: None,
                    strategy: None,
                    feature_evidence: None,
                });
                let result =
                    ShapingResult::with_decisions(vec![cluster], Vec::new(), vec![builder.build()]);
                return Arc::new(result);
            }
            if unit.action == WhiteSpaceAction::ToSpace {
                // 按实际显示内容 shaping，避免 backend 的源字符规则把 CRLF／Tab
                // 当作待测量内容；有效显示单元是一个 U+0020。
                let mut result = font_backend.shape(&FontBackendRequest::new(
                    Text::from(" "),
                    text_range(0, 1),
                    style_at(range.start()),
                    FontRole::WesternText,
                ));
                let resolution = result.resolution(range, FontRole::WesternText);
                for cluster in &mut result.shaping.clusters {
                    cluster.range = range;
                    cluster.text = source.clone();
                }
                for run in &mut result.shaping.glyph_runs {
                    run.range = range;
                    for glyph in &mut run.glyphs {
                        glyph.cluster_range = range;
                    }
                }
                for decision in &mut result.shaping.decisions {
                    decision.range = range;
                    #[cfg(feature = "debug-info")]
                    {
                        decision.debug.source_text = source.clone();
                        decision.debug.reason =
                            format!("WhiteSpaceToSpace:{}", decision.debug.reason);
                    }
                }
                segment_font_resolutions.insert(range, resolution);
                let shape = Arc::new(result.shaping);
                added_shaping.insert(range, shape.clone());
                return shape;
            }
        }
        let mut style = style_at(range.start());
        if role == FontRole::WesternText && emphasis_italic_at(range.start()) {
            style.italic = true;
        }
        let (result, _display, _rollback) = shape_text_segment(
            font_backend,
            text,
            range,
            style,
            role,
            punctuation_glyph_substitutor,
        );
        #[cfg(feature = "debug-info")]
        if let Some(cause) = _rollback {
            rollbacks.insert(range, cause.to_owned());
        } else {
            let source = text.slice_text(range);
            let substituted = _display;
            substitutions.insert(
                range,
                CjkPunctuationGlyphSubstitution {
                    source_text: source.clone(),
                    display_text: substituted.clone(),
                    reason: punctuation_glyph_substitutor.reason_for_role(
                        &source,
                        role,
                        &substituted,
                    ),
                },
            );
        }
        let resolution = result.resolution(range, role);
        segment_font_resolutions.insert(range, resolution);
        let shape = Arc::new(result.shaping);
        added_shaping.insert(range, shape.clone());
        shape
    };
    let mut hyphen_offsets = HashSet::new();
    let mut hyphen_advance = None;
    let mut hyphen_glyphs = Vec::new();
    #[cfg(feature = "debug-info")]
    let mut decisions = Vec::new();
    let mut emergency = Vec::new();
    let mut recorded_technical_spans = HashSet::new();
    let mut progressive: HashMap<ScalarOffset, ProgressiveBreakOpportunity> = HashMap::new();
    let mut progressive_span_advance_cache: HashMap<TextRange, f32> = HashMap::new();
    let mut segment_breaks = HashMap::new();
    let mut mixed_word_width = 0.0_f32;
    let mut cuts_by_segment: HashMap<TextRange, Vec<ScalarOffset>> = HashMap::new();
    let in_progressive_span = |range: TextRange| -> bool {
        !input.content.line_break_spans.is_empty()
            && input.content.line_break_spans.iter().any(|span| {
                span.policy == LineBreakPolicy::ProgressiveTechnical
                    && range.start() >= span.range.start()
                    && range.end() <= span.range.end()
            })
    };
    for resolved in cluster_ranges {
        if let Some(object) = inline_object_by_range.get(&resolved.range) {
            #[cfg(feature = "debug-info")]
            decisions.shrink_to_fit();
            let _ = object;
            continue;
        }
        if resolved.mandatory_break
            || resolved.zero_width_soft_break
            || white_space_units.contains_key(&resolved.range)
        {
            continue;
        }
        let role = resolved.role;
        // 连续单标量 CjkText（不在渐进技术断行范围内）不涉及拉丁断词/连字符逻辑，留待汇总循环批量 shaping。
        if role == FontRole::CjkText
            && resolved.range.length() == 1
            && !in_progressive_span(resolved.range)
        {
            continue;
        }
        for segment in shaping_segments(role, resolved.range, text) {
            let word = text.slice_text(segment);
            let latin = role == FontRole::WesternText && !segment.is_empty();
            let progressive_span = input.content.line_break_spans.iter().find(|span| {
                span.policy == LineBreakPolicy::ProgressiveTechnical
                    && segment.start() >= span.range.start()
                    && segment.end() <= span.range.end()
            });
            let word_length = word.scalar_len().value();
            let non_ascii = latin && !word.as_str().is_ascii();
            let mut script_cuts = Vec::new();
            let mut non_latin = false;
            if non_ascii {
                let mut previous = None;
                for (offset, ch) in word.scalar_indices() {
                    if let Some(script) = crate::shaping::text_shaper::specific_script(ch) {
                        non_latin |= script != icu_properties::props::Script::Latin;
                        if previous.is_some_and(|p| p != script) {
                            script_cuts.push(segment.start() + offset.value());
                        }
                        previous = Some(script);
                    }
                }
            }
            let graphemes = non_ascii.then(|| source_grapheme_boundaries(text, segment));
            if let Some(bounds) = &graphemes {
                script_cuts.retain(|cut| bounds.binary_search(cut).is_ok());
            }
            let valid_cut = |offset: &ScalarOffset| {
                *offset > segment.start()
                    && *offset < segment.end()
                    && graphemes
                        .as_ref()
                        .is_none_or(|bounds| bounds.binary_search(offset).is_ok())
            };
            let all_letters = latin && !non_latin && word.chars().all(is_latin_letter);
            let all_caps = all_letters
                && word_length >= 2
                && word.chars().all(|ch| {
                    CodePointMapData::<GeneralCategory>::new().get(ch)
                        == GeneralCategory::UppercaseLetter
                });
            let abbreviation = all_caps && word_length < LATIN_OPAQUE_TOKEN_MIN_LENGTH;
            let camel_cuts =
                if all_letters && !all_caps && word.chars().skip(1).any(char::is_uppercase) {
                    camel_case_cuts(text, segment)
                } else {
                    Vec::new()
                };
            let camel = !camel_cuts.is_empty();
            let lexical = all_letters || (latin && word_with_edge_punctuation(&word));
            // 按文字分别测量，断词仍以整个词的宽度为准。
            let mut token_advance = 0.0;
            let mut start = segment.start();
            for end in script_cuts
                .iter()
                .copied()
                .chain(core::iter::once(segment.end()))
            {
                token_advance += shape_segment(role, TextRange::new(start, end))
                    .clusters
                    .iter()
                    .map(|c| c.advance)
                    .sum::<f32>();
                start = end;
            }
            if !script_cuts.is_empty() {
                mixed_word_width = mixed_word_width.max(token_advance);
            }
            let strong = if latin && (!lexical || all_letters) {
                strong_non_lexical_reason(&word)
            } else {
                None
            };
            let mut syllable = if all_letters
                && !abbreviation
                && !camel
                && !word.as_str().contains('-')
                && strong.is_none()
            {
                hyphenator.hyphenate(&word)
            } else {
                Vec::new()
            };
            syllable.retain(|&i| i > 0 && i < word_length && valid_cut(&(segment.start() + i)));
            syllable.sort_unstable();
            syllable.dedup();
            let longest = syllable_bounds(&syllable, word_length)
                .windows(2)
                .map(|bounds| bounds[1] - bounds[0])
                .max()
                .unwrap_or(0);
            let long_letters =
                all_letters && !abbreviation && !camel && longest >= LATIN_OPAQUE_TOKEN_MIN_LENGTH;
            let long_opaque = strong.is_some()
                || long_letters
                || (latin && !lexical && word_length >= LATIN_OPAQUE_TOKEN_MIN_LENGTH);
            let mut structural = if progressive_span.is_some() && latin {
                progressive_structural_cuts(text, segment)
            } else {
                Vec::new()
            };
            structural.retain(valid_cut);
            let mut technical_syllable = if progressive_span.is_some() && latin {
                technical_syllable_cuts(text, segment, &structural, hyphenator)
            } else {
                Vec::new()
            };
            technical_syllable.retain(valid_cut);
            let technical_emergency = if let Some(span) = progressive_span.filter(|_| latin) {
                let rejected = rejected_technical_tiers_by_span
                    .get(&span.range)
                    .cloned()
                    .unwrap_or_default();
                let span_advance =
                    if let Some(cached) = progressive_span_advance_cache.get(&span.range) {
                        *cached
                    } else {
                        let mut total = 0.;
                        for range in cluster_ranges {
                            if range.mandatory_break
                                || range.zero_width_soft_break
                                || inline_object_by_range.contains_key(&range.range)
                            {
                                continue;
                            }
                            for candidate in shaping_segments(range.role, range.range, text) {
                                let start = candidate.start().max(span.range.start());
                                let end = candidate.end().min(span.range.end());
                                if start < end {
                                    total += shape_segment(range.role, TextRange::new(start, end))
                                        .clusters
                                        .iter()
                                        .map(|cluster| cluster.advance)
                                        .sum::<f32>();
                                }
                            }
                        }
                        progressive_span_advance_cache.insert(span.range, total);
                        total
                    };
                let mut cuts = Vec::new();
                let mut bounds = vec![segment.start()];
                bounds.extend_from_slice(&structural);
                bounds.extend_from_slice(&technical_syllable);
                bounds.push(segment.end());
                bounds.sort();
                bounds.dedup();
                for pair in bounds.windows(2) {
                    let piece = TextRange::new(pair[0], pair[1]);
                    let piece_advance: f32 = shape_segment(role, piece)
                        .clusters
                        .iter()
                        .map(|cluster| cluster.advance)
                        .sum();
                    if !rejected.is_empty() || piece_advance > measure || span_advance > measure {
                        cuts.extend(
                            source_grapheme_boundaries(text, piece)
                                .into_iter()
                                .filter(|offset| *offset > piece.start() && *offset < piece.end()),
                        );
                    }
                }
                if rejected.contains(&ProgressiveBreakTier::Structural) {
                    cuts.extend(structural.iter().copied())
                }
                if rejected.contains(&ProgressiveBreakTier::Syllable) {
                    cuts.extend(technical_syllable.iter().copied())
                }
                cuts.sort();
                cuts.dedup();
                cuts
            } else {
                Vec::new()
            };
            if let Some(span) = progressive_span {
                for (tier, offsets) in [
                    (ProgressiveBreakTier::Structural, structural.clone()),
                    (ProgressiveBreakTier::Syllable, technical_syllable.clone()),
                    (ProgressiveBreakTier::Emergency, technical_emergency.clone()),
                ] {
                    if rejected_technical_tiers_by_span
                        .get(&span.range)
                        .is_some_and(|set| set.contains(&tier))
                    {
                        continue;
                    }
                    #[cfg(feature = "debug-info")]
                    if !offsets.is_empty() {
                        decisions.push(BreakOpportunityDecisionInfo::with_tier(
                            segment,
                            word.clone(),
                            offsets.clone(),
                            if tier == ProgressiveBreakTier::Emergency
                                && rejected_technical_tiers_by_span
                                    .get(&span.range)
                                    .is_some_and(|s| !s.is_empty())
                            {
                                "CurrentLineTechnicalEmergencyBreak"
                            } else {
                                "ProgressiveTechnicalBreak"
                            },
                            Some(tier),
                        ));
                    }
                    for offset in offsets {
                        let candidate = ProgressiveBreakOpportunity::new(tier, span.range);
                        if progressive
                            .get(&offset)
                            .is_none_or(|old| candidate.tier.priority() < old.tier.priority())
                        {
                            progressive.insert(offset, candidate);
                        }
                    }
                }
                let tier = if segment.start() > span.range.start()
                    && text
                        .code_point_before(segment.start())
                        .is_some_and(|c| char::from_u32(c as u32).is_some_and(char::is_whitespace))
                {
                    ProgressiveBreakTier::Whitespace
                } else {
                    ProgressiveBreakTier::WholeToken
                };
                if !rejected_technical_tiers_by_span
                    .get(&span.range)
                    .is_some_and(|set| set.contains(&tier))
                {
                    if progressive
                        .get(&segment.start())
                        .is_none_or(|current| tier.priority() < current.tier.priority())
                    {
                        progressive.insert(
                            segment.start(),
                            ProgressiveBreakOpportunity::new(tier, span.range),
                        );
                    }
                    #[cfg(feature = "debug-info")]
                    decisions.push(BreakOpportunityDecisionInfo::with_tier(
                        segment,
                        word.clone(),
                        vec![segment.start()],
                        if tier == ProgressiveBreakTier::Whitespace {
                            "ProgressiveTechnicalWhitespaceBreak"
                        } else {
                            "ProgressiveTechnicalWholeTokenWrap"
                        },
                        Some(tier),
                    ));
                }
                if !technical_emergency.is_empty() {
                    // 一次构造原因，同时用于去重比较与 decision 记录；按结构比较而非文本。
                    let reason =
                        match rejected_set_for_span(rejected_technical_tiers_by_span, span.range) {
                            Some(tiers) => {
                                EmergencyTrackingReason::CurrentLineTechnicalTierRejection(tiers)
                            }
                            None => EmergencyTrackingReason::ProgressiveTechnicalSpan,
                        };
                    if recorded_technical_spans.insert(span.range) {
                        emergency.push(EmergencyTrackingEligibilityDecisionInfo {
                            range: span.range,
                            #[cfg(feature = "debug-info")]
                            source_text: text.slice_text(span.range),
                            reason,
                        })
                    }
                }
            }
            let mut clean = if progressive_span.is_some() {
                [
                    structural.clone(),
                    technical_syllable.clone(),
                    technical_emergency.clone(),
                ]
                .concat()
            } else if !latin {
                Vec::new()
            } else if word.as_str().contains('-') {
                [
                    existing_hyphen_cuts(text, segment),
                    latin_separator_cuts(&word, segment, token_advance, measure, long_opaque),
                ]
                .concat()
            } else if camel {
                camel_cuts
            } else if !all_letters {
                latin_separator_cuts(&word, segment, token_advance, measure, long_opaque)
            } else {
                Vec::new()
            };
            #[cfg(feature = "debug-info")]
            if progressive_span.is_none() && latin && (word.as_str().contains('-') || !all_letters)
            {
                let locator = bibliographic_numeric_locator_break_offsets(&word);
                if !locator.is_empty() {
                    decisions.push(BreakOpportunityDecisionInfo::new(
                        segment,
                        word.clone(),
                        locator
                            .into_iter()
                            .map(|offset| segment.start() + offset)
                            .collect(),
                        "BibliographicNumericLocatorBreak",
                    ));
                }
            }
            clean.retain(valid_cut);
            let mut hyphen = if progressive_span.is_none()
                && all_letters
                && !abbreviation
                && !camel
                && !long_letters
                && !word.as_str().contains('-')
                && clean.is_empty()
            {
                latin_word_cuts(text, segment, &syllable, measure, &mut shape_segment, role)
            } else {
                Vec::new()
            };
            hyphen.retain(valid_cut);
            let opaque = if progressive_span.is_none() && non_latin && token_advance > measure {
                graphemes
                    .iter()
                    .flatten()
                    .copied()
                    .filter(|&offset| offset > segment.start() && offset < segment.end())
                    .collect()
            } else if progressive_span.is_none()
                && !non_latin
                && latin
                && (!all_letters || long_letters)
                && (token_advance > measure || long_opaque)
            {
                opaque_hard_cuts(
                    text,
                    segment,
                    &clean,
                    measure,
                    long_opaque,
                    &mut shape_segment,
                    role,
                )
            } else {
                Vec::new()
            };
            if progressive_span.is_none() && !opaque.is_empty() {
                let mut clean_bounds = vec![segment.start()];
                clean_bounds.extend_from_slice(&clean);
                clean_bounds.push(segment.end());
                clean_bounds.sort();
                clean_bounds.dedup();
                let mut interior = opaque.iter().copied().peekable();
                for pair in clean_bounds.windows(2) {
                    while interior.peek().is_some_and(|&offset| offset <= pair[0]) {
                        interior.next();
                    }
                    if interior.peek().is_some_and(|&offset| offset < pair[1]) {
                        let piece = text.slice_text(TextRange::new(pair[0], pair[1]));
                        if let Some(reason) = strong_non_lexical_reason(&piece) {
                            let range = TextRange::new(pair[0], pair[1]);
                            let reason = EmergencyTrackingReason::StrongNonLexical(reason);
                            emergency.push(EmergencyTrackingEligibilityDecisionInfo {
                                range,
                                #[cfg(feature = "debug-info")]
                                source_text: piece,
                                reason,
                            });
                        }
                    }
                }
            }
            if !script_cuts.is_empty()
                || !clean.is_empty()
                || !hyphen.is_empty()
                || !opaque.is_empty()
            {
                let mut all_cuts = Vec::with_capacity(clean.len() + hyphen.len() + opaque.len());
                all_cuts.extend_from_slice(&clean);
                all_cuts.extend_from_slice(&hyphen);
                segment_breaks.extend(all_cuts.iter().map(|&at| (at, SegmentBreak::Normal)));
                segment_breaks.extend(opaque.iter().map(|&at| (at, SegmentBreak::Emergency)));
                all_cuts.extend_from_slice(&opaque);
                all_cuts.extend(script_cuts);
                all_cuts.sort();
                all_cuts.dedup();
                cuts_by_segment.insert(segment, all_cuts);
            }
            if !hyphen.is_empty() {
                for offset in &hyphen {
                    hyphen_offsets.insert(*offset);
                }
                if hyphen_advance.is_none() {
                    let h = font_backend.shape(
                        &FontBackendRequest::builder(
                            Text::from("-"),
                            text_range(0, 1),
                            input.text_style.clone(),
                            role,
                        )
                        .display_text(Text::from("-"))
                        .build(),
                    );
                    hyphen_advance = Some(if h.shaping.clusters.len() == 1 {
                        h.shaping.clusters[0].advance
                    } else {
                        0.5 * font_size
                    });
                    hyphen_glyphs = h
                        .shaping
                        .glyph_runs
                        .into_iter()
                        .flat_map(|run| run.glyphs)
                        .collect();
                }
            }
        }
    }
    let mut shaping_results = Vec::with_capacity(cluster_ranges.len());
    let mut batched_resolutions: Vec<(TextRange, FontResolution)> = Vec::new();
    let mut batched_shaping: Vec<(TextRange, Arc<ShapingResult>)> = Vec::new();
    // 若当前 FontBackend 对多字 CjkText 请求未按字拆分 cluster，本段内直接关闭后续批量尝试。
    let mut batch_cjk_supported = true;
    let mut range_index = 0;
    while range_index < cluster_ranges.len() {
        let resolved = &cluster_ranges[range_index];
        if let Some(object) = inline_object_by_range.get(&resolved.range) {
            shaping_results.push(Arc::new(inline_object_shaping_result(text, object)));
            range_index += 1;
            continue;
        }
        if resolved.mandatory_break {
            shaping_results.push(Arc::new(mandatory_break_shaping_result(
                text,
                resolved.range,
            )));
            range_index += 1;
            continue;
        }
        if resolved.zero_width_soft_break {
            shaping_results.push(Arc::new(zero_width_soft_break_shaping_result(
                text,
                resolved.range,
            )));
            range_index += 1;
            continue;
        }
        if white_space_units.contains_key(&resolved.range) {
            shaping_results.push(shape_segment(resolved.role, resolved.range));
            range_index += 1;
            continue;
        }
        // R0009：将连续、同样式的单标量 CjkText 合并为一个 run 批量 shaping；
        // 仅在首选字体完整覆盖（无缺字且无备选回退）且 backend 按字拆分 cluster 时采纳，
        // 否则直接消费整段退回逐字 shaping（保持 O(n) 与单字 fallback 语义）。
        if batch_cjk_supported
            && resolved.role == FontRole::CjkText
            && resolved.range.length() == 1
            && !in_progressive_span(resolved.range)
            && !cached_segment_shaping.contains_key(&resolved.range)
        {
            let run_style = style_at(resolved.range.start());
            let is_hangul = |range: TextRange| {
                text.code_point_at_or_none(range.start()).is_some_and(|cp| {
                    icu_properties::CodePointMapData::<icu_properties::props::Script>::new()
                        .get32(cp as u32)
                        == icu_properties::props::Script::Hangul
                })
            };
            let hangul = is_hangul(resolved.range);
            let mut end_index = range_index + 1;
            let mut prev_end = resolved.range.end();
            while end_index < cluster_ranges.len() {
                let next = &cluster_ranges[end_index];
                if next.role != FontRole::CjkText
                    || next.mandatory_break
                    || next.zero_width_soft_break
                    || next.range.length() != 1
                    || next.range.start() != prev_end
                    || is_hangul(next.range) != hangul
                    || in_progressive_span(next.range)
                    || inline_object_by_range.contains_key(&next.range)
                    || white_space_units.contains_key(&next.range)
                    || cached_segment_shaping.contains_key(&next.range)
                    || (!input.content.spans.is_empty()
                        && style_at(next.range.start()) != run_style)
                {
                    break;
                }
                prev_end = next.range.end();
                end_index += 1;
            }
            let run_count = end_index - range_index;
            if run_count >= 2 {
                let run_range = TextRange::new(resolved.range.start(), prev_end);
                if let Some(cached) = cached_segment_shaping.get(&run_range)
                    && cached_segment_font_resolutions.contains_key(&run_range)
                {
                    shaping_results.push(cached.clone());
                    range_index = end_index;
                    continue;
                }
                let run_source = text.slice_text(run_range);
                let shaped = font_backend.shape(
                    &FontBackendRequest::builder(
                        text.clone(),
                        run_range,
                        run_style,
                        FontRole::CjkText,
                    )
                    .display_text(run_source)
                    .build(),
                );
                let clusters_split = shaped.shaping.clusters.len() == run_count
                    && shaped
                        .shaping
                        .clusters
                        .iter()
                        .enumerate()
                        .all(|(i, cluster)| {
                            let expected = TextRange::new(
                                run_range.start() + i as i32,
                                run_range.start() + i as i32 + 1,
                            );
                            cluster.range == expected
                        });
                if !clusters_split {
                    batch_cjk_supported = false;
                }
                let valid_batch = clusters_split
                    && shaped.attempts.len() <= 1
                    && shaped
                        .shaping
                        .decisions
                        .iter()
                        .all(|d| d.missing_glyphs == 0);
                if valid_batch {
                    let resolution = shaped.resolution(run_range, FontRole::CjkText);
                    batched_resolutions.push((run_range, resolution));
                    let shape = Arc::new(shaped.shaping);
                    batched_shaping.push((run_range, shape.clone()));
                    shaping_results.push(shape);
                } else {
                    for item in &cluster_ranges[range_index..end_index] {
                        shaping_results.push(shape_segment(FontRole::CjkText, item.range));
                    }
                }
                range_index = end_index;
                continue;
            }
        }
        let role = resolved.role;
        for segment in shaping_segments(role, resolved.range, text) {
            if let Some(cuts) = (!cuts_by_segment.is_empty())
                .then(|| cuts_by_segment.get(&segment))
                .flatten()
                && !cuts.is_empty()
            {
                let mut bounds = Vec::with_capacity(cuts.len() + 2);
                bounds.push(segment.start());
                bounds.extend_from_slice(cuts);
                bounds.push(segment.end());
                for pair in bounds.windows(2) {
                    for range in point_mark_prefixed_ranges(text, TextRange::new(pair[0], pair[1]))
                    {
                        shaping_results.push(shape_segment(role, range));
                    }
                }
            } else {
                shaping_results.push(shape_segment(role, segment));
            }
        }
        range_index += 1;
    }
    drop(shape_segment);
    segment_font_resolutions.extend(batched_resolutions);
    added_shaping.extend(batched_shaping);
    let mut sorted_font_resolutions: Vec<FontResolution> =
        segment_font_resolutions.values().cloned().collect();
    sorted_font_resolutions
        .sort_by_key(|resolution| (resolution.range.start(), resolution.range.end()));
    ParagraphShapingStageResult {
        shaping_results,
        segment_breaks,
        mixed_word_width,
        hyphen_offsets,
        hyphen_advance: hyphen_advance.unwrap_or(0.),
        hyphen_glyphs,
        #[cfg(feature = "debug-info")]
        substitution_rollbacks: rollbacks,
        #[cfg(feature = "debug-info")]
        substitutions,
        #[cfg(feature = "debug-info")]
        break_opportunity_decisions: decisions,
        emergency_tracking_eligibility_decisions: emergency,
        progressive_break_offsets: progressive,
        segment_shaping_cache: added_shaping,
        segment_font_resolutions: Arc::new(segment_font_resolutions),
        sorted_font_resolutions: Arc::new(sorted_font_resolutions),
    }
}

/// 正文与行尾合成文本共用字体替换、特性选择和缺字回退；调用方负责文字分段。
pub(crate) fn shape_text_segment(
    backend: &dyn FontBackend,
    text: &Text,
    range: TextRange,
    style: TextStyle,
    role: FontRole,
    substitutor: &ClreqPunctuationGlyphSubstitutor,
) -> (FontBackendShapingResult, Text, Option<&'static str>) {
    let source = text.slice_text(range);
    let display = substitutor.display_text_for_role(&source, role);
    let changed = display != source;
    let request = FontBackendRequest::builder(text.clone(), range, style, role)
        .open_type_features(cjk_punctuation_full_width_features(role, &display))
        .display_text(display)
        .build();
    let shaped = backend.shape(&request);
    let rollback = if !changed {
        None
    } else if shaped.shaping.decisions.iter().any(|it| {
        it.capability_issue.as_deref() == Some(UNVERIFIED_DISPLAY_SUBSTITUTION_COVERAGE_ISSUE)
    }) {
        Some("SubstitutionRollbackOnUnverifiedGlyphCoverage")
    } else if shaped
        .shaping
        .decisions
        .iter()
        .any(|it| it.missing_glyphs > 0)
    {
        Some("SubstitutionRollbackOnMissingGlyph")
    } else if dash_ink_coverage_deficient(
        &shaped.shaping,
        &request.display_text,
        request.style.font_size,
    ) {
        Some("DashSubstitutionInkCoverageRollback")
    } else {
        None
    };
    if rollback.is_none() {
        return (shaped, request.display_text, None);
    }
    let original = FontBackendRequest::builder(request.text, range, request.style, role)
        .open_type_features(cjk_punctuation_full_width_features(role, &source))
        .display_text(source)
        .build();
    (backend.shape(&original), original.display_text, rollback)
}

fn cjk_punctuation_full_width_features(role: FontRole, text: &Text) -> Vec<String> {
    if role == FontRole::CjkPunctuation
        && text
            .as_str()
            .chars()
            .any(|c| matches!(c, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}'))
    {
        vec!["fwid=1".to_owned()]
    } else {
        Vec::new()
    }
}
fn dash_ink_coverage_deficient(result: &ShapingResult, display: &Text, size: f32) -> bool {
    if !display.as_str().contains('\u{2E3A}') {
        return false;
    }
    let glyphs: Vec<_> = result
        .glyph_runs
        .iter()
        .flat_map(|run| run.glyphs.iter())
        .collect();
    let Some(glyph) = glyphs.first().filter(|_| glyphs.len() == 1) else {
        return false;
    };
    let Some(ink) = glyph.bounds else {
        return false;
    };
    ink.right - ink.left < DASH_SUBSTITUTION_TARGET_EM * size * DASH_SUBSTITUTION_MIN_INK_COVERAGE
}
pub(crate) fn shaping_segments(
    role: FontRole,
    range: TextRange,
    text: &Text,
) -> smallvec::SmallVec<[TextRange; 2]> {
    if role != FontRole::WesternText {
        return smallvec::smallvec![range];
    }
    let mut out = smallvec::SmallVec::new();
    let mut start = range.start();
    let mut in_space = text.code_point_at_or_none(start) == Some(' ' as i32);
    for (local_offset, _) in text.slice_text(range).scalar_indices().skip(1) {
        let offset = range.start() + local_offset.value();
        let space = text.code_point_at_or_none(offset) == Some(' ' as i32);
        if space != in_space {
            out.push(TextRange::new(start, offset));
            start = offset;
            in_space = space;
        }
    }
    out.push(TextRange::new(start, range.end()));
    out
}
fn point_mark_prefixed_ranges(text: &Text, range: TextRange) -> smallvec::SmallVec<[TextRange; 2]> {
    let mut end = range.start();
    while end < range.end()
        && text
            .code_point_at_or_none(end)
            .and_then(|code_point| char::from_u32(code_point as u32))
            .is_some_and(clreq_punctuation_policies::is_ascii_point_mark)
    {
        end += 1
    }
    if end > range.start()
        && end < range.end()
        && text.char_at_or_none(end).is_some_and(|c| !c.is_ascii())
    {
        end = source_grapheme_boundaries(text, TextRange::new(end - 1, range.end()))[1];
    }
    if end > range.start() && end < range.end() {
        smallvec::smallvec![
            TextRange::new(range.start(), end),
            TextRange::new(end, range.end()),
        ]
    } else {
        smallvec::smallvec![range]
    }
}
fn latin_word_cuts(
    text: &Text,
    range: TextRange,
    syllable: &[i32],
    measure: f32,
    shape: &mut dyn FnMut(FontRole, TextRange) -> Arc<ShapingResult>,
    role: FontRole,
) -> Vec<ScalarOffset> {
    let _ = text;
    if !measure.is_finite() {
        // 宽度无关的冷路径传入 `f32::INFINITY`，有限音节宽度不可能大于行宽，
        // 跳过逐音节 shaping 与 HashSet 分配，直接返回已有音节断点。
        if syllable.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<ScalarOffset> = syllable.iter().map(|x| range.start() + *x).collect();
        out.sort();
        out.dedup();
        return out;
    }
    let mut cuts: HashSet<_> = syllable.iter().map(|x| range.start() + *x).collect();
    for pair in syllable_bounds(syllable, range.length()).windows(2) {
        let piece = TextRange::new(range.start() + pair[0], range.start() + pair[1]);
        let shaped = shape(role, piece);
        if shaped.clusters.len() == 1 && shaped.clusters[0].advance > measure {
            let lo = pair[0] + HYPHEN_MIN_LEFT;
            let hi = pair[1] - HYPHEN_MIN_RIGHT;
            if lo <= hi {
                for x in lo..=hi {
                    cuts.insert(range.start() + x);
                }
            } else {
                for x in pair[0] + 1..pair[1] {
                    cuts.insert(range.start() + x);
                }
            }
        }
    }
    let mut out: Vec<ScalarOffset> = cuts.into_iter().collect();
    out.sort();
    out
}
fn syllable_bounds(syllable: &[i32], length: i32) -> smallvec::SmallVec<[i32; 4]> {
    let mut out = smallvec::smallvec![0];
    out.extend_from_slice(syllable);
    out.push(length);
    out.sort();
    out.dedup();
    out
}
fn existing_hyphen_cuts(text: &Text, range: TextRange) -> Vec<ScalarOffset> {
    let chars: Vec<_> = text.slice_text(range).scalar_indices().collect();
    let mut out = Vec::new();
    for (i, (offset, character)) in chars.iter().enumerate() {
        if *character == '-'
            && chars[..i]
                .iter()
                .rev()
                .take_while(|(_, character)| character.is_alphabetic())
                .count()
                >= 2
            && chars[i + 1..]
                .iter()
                .take_while(|(_, character)| character.is_alphabetic())
                .count()
                >= 2
        {
            out.push(range.start() + offset.value() + 1)
        }
    }
    out
}
fn camel_case_cuts(text: &Text, range: TextRange) -> Vec<ScalarOffset> {
    let chars: Vec<_> = text.slice_text(range).scalar_indices().collect();
    let humps: Vec<_> = (1..chars.len())
        .filter(|index| {
            chars[*index].1.is_uppercase()
                && (chars[*index - 1].1.is_lowercase()
                    || (chars[*index - 1].1.is_uppercase()
                        && chars
                            .get(*index + 1)
                            .is_some_and(|(_, character)| character.is_lowercase())))
        })
        .collect();
    let mut bounds = Vec::with_capacity(humps.len() + 2);
    bounds.push(0);
    bounds.extend(humps.iter().copied());
    bounds.push(chars.len());
    bounds
        .windows(3)
        .filter(|w| w[1] - w[0] >= 2 && w[2] - w[1] >= 2)
        .map(|w| range.start() + chars[w[1]].0.value())
        .collect()
}
fn progressive_structural_cuts(text: &Text, range: TextRange) -> Vec<ScalarOffset> {
    let mut out = camel_case_cuts(text, range);
    let chars: Vec<_> = text.slice_text(range).scalar_indices().collect();
    for (i, (offset, character)) in chars.iter().enumerate() {
        if i + 1 < chars.len()
            && (PROGRESSIVE_TECHNICAL_BREAK_AFTER_CHARS.contains(character)
                || ((character.is_alphabetic() && is_decimal_digit(chars[i + 1].1))
                    || (is_decimal_digit(*character) && chars[i + 1].1.is_alphabetic())))
        {
            out.push(range.start() + offset.value() + 1)
        }
    }
    out.sort();
    out.dedup();
    out
}
fn technical_syllable_cuts(
    text: &Text,
    range: TextRange,
    structural: &[ScalarOffset],
    hyphenator: &dyn Hyphenator,
) -> Vec<ScalarOffset> {
    let mut bounds = vec![range.start()];
    bounds.extend_from_slice(structural);
    bounds.push(range.end());
    let mut out = Vec::new();
    for pair in bounds.windows(2) {
        let mut offset = pair[0];
        while offset < pair[1] {
            while offset < pair[1]
                && text
                    .code_point_at_or_none(offset)
                    .is_some_and(|c| char::from_u32(c as u32).is_none_or(|x| !x.is_alphabetic()))
            {
                offset += 1
            }
            let start = offset;
            while offset < pair[1]
                && text
                    .code_point_at_or_none(offset)
                    .is_some_and(|c| char::from_u32(c as u32).is_some_and(char::is_alphabetic))
            {
                offset += 1
            }
            if offset > start {
                let word = text.slice_text(TextRange::new(start, offset));
                if strong_non_lexical_reason(&word).is_none() {
                    out.extend(
                        hyphenator
                            .hyphenate(&word)
                            .into_iter()
                            .filter(|x| *x > 0 && *x < offset - start)
                            .map(|x| start + x),
                    );
                }
            } else {
                offset += 1
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}
fn latin_separator_cuts(
    word: &Text,
    range: TextRange,
    advance: f32,
    measure: f32,
    force: bool,
) -> Vec<ScalarOffset> {
    let url = word.as_str().contains("://")
        || word.as_str().to_lowercase().starts_with("www.")
        || domain_like(word);
    let opaque = word.chars().any(|c| !c.is_alphabetic());
    let solidus = breakable_latin_solidus(word);
    let bibliographic = bibliographic_numeric_locator_break_offsets(word);
    let opaque_separator_mode = url || (opaque && (advance > measure || force));
    if !solidus && !opaque_separator_mode && bibliographic.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<_> = bibliographic
        .into_iter()
        .map(|offset| range.start() + offset)
        .collect();
    let chars: Vec<_> = word.scalar_indices().collect();
    for (index, (offset, character)) in chars.iter().enumerate() {
        let break_after = (solidus && !url && *character == '/')
            || (opaque_separator_mode
                && match *character {
                    '/' => {
                        advance > measure
                            || chars
                                .get(index.wrapping_sub(1))
                                .map(|(_, character)| character)
                                != Some(&':')
                    }
                    '.' | '-' | '_' | '?' | '&' | '=' | '#' | '%' | '~' => true,
                    _ => false,
                });
        if index + 1 < chars.len() && break_after {
            out.push(range.start() + offset.value() + 1)
        }
    }
    out
}
fn opaque_hard_cuts(
    text: &Text,
    range: TextRange,
    clean: &[ScalarOffset],
    measure: f32,
    force: bool,
    shape: &mut dyn FnMut(FontRole, TextRange) -> Arc<ShapingResult>,
    role: FontRole,
) -> Vec<ScalarOffset> {
    let mut bounds = vec![range.start()];
    bounds.extend_from_slice(clean);
    bounds.push(range.end());
    bounds.sort();
    bounds.dedup();
    let mut out = Vec::new();
    for pair in bounds.windows(2) {
        let piece = TextRange::new(pair[0], pair[1]);
        let shaped = shape(role, piece);
        let piece_advance = if shaped.clusters.len() == 1 {
            shaped.clusters[0].advance
        } else {
            0.
        };
        if piece.length() > 1
            && (piece_advance > measure
                || (force && piece.length() >= LATIN_OPAQUE_TOKEN_MIN_LENGTH))
        {
            out.extend(
                source_grapheme_boundaries(text, piece)
                    .into_iter()
                    .filter(|x| *x > piece.start() && *x < piece.end()),
            );
        }
    }
    out.sort();
    out.dedup();
    out
}
fn domain_like(text: &Text) -> bool {
    let chars: Vec<_> = text.chars().collect();
    chars.iter().enumerate().any(|(index, character)| {
        *character == '.'
            && index > 0
            && index + 2 < chars.len()
            && chars[index - 1].is_alphanumeric()
            && chars[index + 1].is_alphanumeric()
            && chars[index + 1..]
                .iter()
                .take_while(|character| character.is_alphabetic())
                .count()
                >= 2
    })
}
fn breakable_latin_solidus(text: &Text) -> bool {
    let chars: Vec<_> = text.chars().collect();
    chars.iter().enumerate().any(|(index, character)| {
        *character == '/'
            && index > 0
            && index + 1 < chars.len()
            && chars[index - 1].is_alphanumeric()
            && chars[index + 1].is_alphanumeric()
    })
}
fn bibliographic_numeric_locator_break_offsets(text: &Text) -> Vec<i32> {
    let chars: Vec<_> = text.chars().collect();
    let Some(open) = chars.iter().position(|character| *character == '(') else {
        return Vec::new();
    };
    if open == 0 || !is_decimal_digit(chars[0]) {
        return Vec::new();
    }
    let Some(close) = chars
        .iter()
        .enumerate()
        .skip(open + 1)
        .find_map(|(index, character)| (*character == ')').then_some(index))
    else {
        return Vec::new();
    };
    if close <= open + 1 {
        return Vec::new();
    }
    let Some(colon) = chars
        .iter()
        .enumerate()
        .skip(close + 1)
        .find_map(|(index, character)| (*character == ':').then_some(index))
    else {
        return Vec::new();
    };
    if colon != close + 1 || colon >= chars.len() - 1 {
        return Vec::new();
    }
    let volume = &chars[..open];
    let issue = &chars[open + 1..close];
    let mut pages = &chars[colon + 1..];
    if pages.last() == Some(&'.') {
        pages = &pages[..pages.len() - 1]
    }
    if volume.is_empty()
        || issue.is_empty()
        || pages.is_empty()
        || !volume.iter().all(|character| is_decimal_digit(*character))
        || !issue.iter().all(|character| is_decimal_digit(*character))
    {
        return Vec::new();
    }
    let separator = pages
        .iter()
        .position(|character| matches!(character, '-' | '–' | '—'));
    let numeric = if let Some(separator) = separator {
        separator > 0
            && separator + 1 < pages.len()
            && pages[..separator]
                .iter()
                .all(|character| is_decimal_digit(*character))
            && pages[separator + 1..]
                .iter()
                .all(|character| is_decimal_digit(*character))
    } else {
        pages.iter().all(|character| is_decimal_digit(*character))
    };
    if !numeric {
        return Vec::new();
    }
    vec![open as i32, (colon + 1) as i32]
}
fn is_latin_letter(ch: char) -> bool {
    if ch.is_ascii() {
        return ch.is_ascii_alphabetic();
    }
    CodePointMapData::<Script>::new().get(ch) == Script::Latin
        && unicode_word_character::contains(ch)
        && !unicode_word_character::is_number(ch)
}

/// 词首尾允许标点，词中间的分隔符仍按技术字符串处理。
fn word_with_edge_punctuation(word: &Text) -> bool {
    let mut seen = false;
    let mut trailing = false;
    for ch in word.chars() {
        if unicode_word_character::contains(ch) && !unicode_word_character::is_number(ch) {
            if trailing {
                return false;
            }
            seen = true;
        } else if matches!(
            CodePointMapData::<LineBreak>::new().get(ch),
            LineBreak::OP
                | LineBreak::QU
                | LineBreak::CL
                | LineBreak::CP
                | LineBreak::EX
                | LineBreak::IS
        ) {
            trailing = seen;
        } else {
            return false;
        }
    }
    seen
}

fn strong_non_lexical_reason(text: &Text) -> Option<StrongNonLexicalReason> {
    if (text.scalar_len().value() as usize) < EMERGENCY_TRACKING_TOKEN_MIN_LENGTH {
        return None;
    }
    let chars: Vec<_> = text.chars().collect();
    if chars.iter().all(|c| c.is_alphabetic())
        && chars
            .iter()
            .all(|c| c.to_lowercase().eq(chars[0].to_lowercase()))
    {
        Some(StrongNonLexicalReason::LongRepeatedLetterRun)
    } else if chars.iter().any(|c| c.is_alphabetic())
        && chars
            .iter()
            .all(|c| is_decimal_digit(*c) || matches!(c.to_ascii_lowercase(), 'a'..='f'))
    {
        Some(StrongNonLexicalReason::LongHexIdentityRun)
    } else {
        let transitions = chars
            .windows(2)
            .filter(|p| {
                (p[0].is_alphabetic() && is_decimal_digit(p[1]))
                    || (is_decimal_digit(p[0]) && p[1].is_alphabetic())
            })
            .count();
        (transitions >= 2).then_some(StrongNonLexicalReason::LongMixedAlphaNumericIdentifier)
    }
}

/// 取出某个 span 被拒绝的 tier 集合；为空或缺失时返回 `None`。
fn rejected_set_for_span(
    rejected: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    span: TextRange,
) -> Option<RejectedTierSet> {
    RejectedTierSet::from_tiers(rejected.get(&span)?.iter().copied())
}
fn is_decimal_digit(character: char) -> bool {
    CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::DecimalNumber
}
fn mandatory_break_shaping_result(text: &Text, range: TextRange) -> ShapingResult {
    ShapingResult::new(
        vec![Cluster::synthetic(
            range,
            text.slice_text(range),
            Text::new(),
            SyntheticClusterKind::MandatoryBreak,
            0.,
        )],
        Vec::new(),
    )
}
fn zero_width_soft_break_shaping_result(text: &Text, range: TextRange) -> ShapingResult {
    let source = text.slice_text(range);
    let cluster = Cluster::synthetic(
        range,
        source.clone(),
        Text::new(),
        SyntheticClusterKind::ZeroWidthSoftBreak,
        0.,
    );
    let builder = ShapingDecisionInfo::builder(range);
    #[cfg(feature = "debug-info")]
    let builder = builder.debug_info(ShapingDecisionDebugInfo {
        source_text: source,
        display_text: Text::new(),
        font_face: None,
        glyph_count: 0,
        advance: 0.,
        source: "StructuralControl".to_owned(),
        reason: "ZeroWidthSpaceSoftBreakNoShape".to_owned(),
        script: None,
        language: None,
        strategy: None,
        feature_evidence: None,
    });
    ShapingResult::with_decisions(vec![cluster], Vec::new(), vec![builder.build()])
}
fn inline_object_shaping_result(text: &Text, object: &InlineObjectSpan) -> ShapingResult {
    let source = text.slice_text(object.range);
    let advance = if object.advance.is_finite() && object.advance > 0. {
        object.advance
    } else {
        log::warn!("invalid inline object advance; using zero advance");
        0.
    };
    let cluster = Cluster::synthetic(
        object.range,
        source.clone(),
        Text::new(),
        SyntheticClusterKind::InlineObject,
        advance,
    );
    let builder = ShapingDecisionInfo::builder(object.range);
    #[cfg(feature = "debug-info")]
    let builder = builder.debug_info(ShapingDecisionDebugInfo {
        source_text: source,
        display_text: Text::new(),
        font_face: None,
        glyph_count: 0,
        advance,
        source: "InlineObject".to_owned(),
        reason: "MeasurableOpaqueInlineObject:no-font-shaping".to_owned(),
        script: None,
        language: None,
        strategy: None,
        feature_evidence: None,
    });
    ShapingResult::with_decisions(vec![cluster], Vec::new(), vec![builder.build()])
}
pub fn is_mandatory_break_cluster(cluster: &Cluster) -> bool {
    cluster.synthetic_kind == Some(SyntheticClusterKind::MandatoryBreak)
}
pub fn is_zero_width_soft_break_cluster(cluster: &Cluster) -> bool {
    cluster.synthetic_kind == Some(SyntheticClusterKind::ZeroWidthSoftBreak)
}
pub fn is_inline_object_cluster(cluster: &Cluster) -> bool {
    cluster.synthetic_kind == Some(SyntheticClusterKind::InlineObject)
}
pub fn map_to_cluster_range(glyphs: &[Glyph], cluster: &Cluster) -> Vec<Glyph> {
    let mut mapped = Vec::with_capacity(glyphs.len());
    append_glyphs_with_cluster_range(&mut mapped, glyphs, cluster);
    mapped
}

pub(crate) fn append_glyphs_with_cluster_range(
    target: &mut Vec<Glyph>,
    glyphs: &[Glyph],
    cluster: &Cluster,
) {
    let sum: f32 = glyphs.iter().map(|glyph| glyph.advance).sum();
    target.extend(glyphs.iter().cloned().map(|mut glyph| {
        if sum <= 0. {
            glyph.advance = cluster.advance / glyphs.len().max(1) as f32;
        }
        glyph.cluster_range = cluster.range;
        glyph
    }));
}
const DASH_SUBSTITUTION_MIN_INK_COVERAGE: f32 = 0.85;
const DASH_SUBSTITUTION_TARGET_EM: f32 = 2.;
const HYPHEN_MIN_LEFT: i32 = 2;
const HYPHEN_MIN_RIGHT: i32 = 3;
const LATIN_OPAQUE_TOKEN_MIN_LENGTH: i32 = 24;
const EMERGENCY_TRACKING_TOKEN_MIN_LENGTH: usize = 12;
const PROGRESSIVE_TECHNICAL_BREAK_AFTER_CHARS: &[char] = &[
    '/', '\\', '.', '-', '_', ':', ';', ',', '?', '&', '=', '#', '%', '~', '+', '*', '|', ')', ']',
    '}',
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::font_face::FontFaceId;
    use crate::core::geometry::LayoutConstraints;
    use crate::core::layout_model::GlyphRun;
    use crate::core::text_model::TiqianTextContent;
    use crate::font::font_metrics::FontMetricsRequest;
    use crate::font::font_policy::RawFontMetrics;
    use crate::linebreak::hyphenation::NoHyphenator;
    use crate::shaping::font_backend::{FontBackendShapingResult, FontCandidateAttempt};
    use crate::shaping::replayable_font_backend::{
        FontBackendCapabilityReport, ReplayableFontCatalog, ReplayableFontFaceDescriptor,
    };

    struct SubstitutionBackend {
        missing_glyphs: i32,
        capability_issue: Option<&'static str>,
        report: FontBackendCapabilityReport,
    }

    impl ReplayableFontCatalog for SubstitutionBackend {
        fn faces(&self) -> &[ReplayableFontFaceDescriptor] {
            &self.report.faces
        }

        fn capability_report(&self) -> &FontBackendCapabilityReport {
            &self.report
        }

        fn face(&self, id: &FontFaceId) -> Option<&ReplayableFontFaceDescriptor> {
            self.report.faces.iter().find(|face| &face.id == id)
        }
    }

    impl FontBackend for SubstitutionBackend {
        fn shape(&self, request: &FontBackendRequest) -> FontBackendShapingResult {
            let source = request.text.slice_text(request.range);
            let substituted = request.display_text != source;
            let face = self.report.faces[0].id.clone();
            let glyphs: Vec<_> = request
                .display_text
                .chars()
                .enumerate()
                .map(|(index, ch)| {
                    Glyph::builder(ch as u32, request.range, request.style.font_size)
                        .x(index as f32 * request.style.font_size)
                        .render_font_face(Some(face.clone()))
                        .build()
                })
                .collect();
            let advance = glyphs.len() as f32 * request.style.font_size;
            let builder = ShapingDecisionInfo::builder(request.range)
                .missing_glyphs(if substituted { self.missing_glyphs } else { 0 })
                .capability_issue(if substituted {
                    self.capability_issue.map(str::to_owned)
                } else {
                    None
                });
            #[cfg(feature = "debug-info")]
            let builder = builder.debug_info(ShapingDecisionDebugInfo {
                source_text: source.clone(),
                display_text: request.display_text.clone(),
                font_face: Some(face.clone()),
                glyph_count: glyphs.len() as i32,
                advance,
                source: "TestBackend".to_owned(),
                reason: "DisplayTextShaping".to_owned(),
                script: None,
                language: None,
                strategy: None,
                feature_evidence: None,
            });
            let decision = builder.build();
            let shaping = ShapingResult::with_decisions(
                vec![Cluster::with_display_text(
                    request.range,
                    source,
                    request.display_text.clone(),
                    face.clone(),
                    advance,
                )],
                vec![GlyphRun::new(request.range, face.clone(), glyphs, advance)],
                vec![decision],
            );
            // 候选证据始终完整，让回滚只能由 runtime decision 触发。
            FontBackendShapingResult::new(
                face.clone(),
                shaping,
                vec![FontCandidateAttempt::new("test-face".to_owned(), face, 0)],
            )
        }

        fn metrics(&self, _request: &FontMetricsRequest) -> RawFontMetrics {
            panic!("段落 shaping 测试不应请求 metrics")
        }
    }

    // 使用非零 source 起点，覆盖双字符 source 替换成单字符 display 时的范围保真。
    fn shape_substitution(
        missing_glyphs: i32,
        capability_issue: Option<&'static str>,
    ) -> (ParagraphShapingStageResult, FontResolution) {
        let range = text_range(1, 3);
        let role = FontRole::CjkPunctuation;
        let face = FontFaceId::with_resource_id("test-face");
        let backend = SubstitutionBackend {
            missing_glyphs,
            capability_issue,
            report: FontBackendCapabilityReport::new(
                "TestBackend".to_owned(),
                "Test".to_owned(),
                vec![ReplayableFontFaceDescriptor::new(
                    face.clone(),
                    HashSet::new(),
                    [role].into_iter().collect(),
                    "测试字体".to_owned(),
                )],
            ),
        };
        let text = Text::from("前——后");
        let input = LayoutInput::builder(
            TiqianTextContent::new(text.clone()),
            LayoutConstraints::with_defaults(200.),
        )
        .build();
        let result = shape_paragraph(
            &backend,
            &NoHyphenator,
            &input,
            &text,
            input.text_style.font_size,
            200.,
            &[ResolvedClusterRange::new(range, role)],
            &HashMap::new(),
            &HashMap::new(),
            &ClreqPunctuationGlyphSubstitutor::default(),
            &|_| input.text_style.clone(),
            &|_| false,
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            #[cfg(feature = "debug-info")]
            &HashMap::new(),
        );
        let expected_resolution = FontResolution::new(
            range,
            role,
            face.clone(),
            vec![FontCandidateAttempt::new("test-face".to_owned(), face, 0)],
        );
        (result, expected_resolution)
    }

    fn assert_retained_shape(
        result: &ParagraphShapingStageResult,
        resolution: &FontResolution,
        display: &str,
    ) {
        assert_eq!(result.shaping_results.len(), 1);
        let shaped = &result.shaping_results[0];
        assert_eq!(shaped.clusters.len(), 1);
        let cluster = &shaped.clusters[0];
        assert_eq!(cluster.range, resolution.range);
        assert_eq!(cluster.text, Text::from("——"));
        assert_eq!(cluster.display_text, Text::from(display));
        assert_eq!(cluster.font_face.as_ref(), Some(&resolution.face));
        assert_eq!(cluster.advance, display.chars().count() as f32 * 16.);
        assert_eq!(shaped.glyph_runs.len(), 1);
        let run = &shaped.glyph_runs[0];
        assert_eq!(run.range, resolution.range);
        assert_eq!(run.font_face, resolution.face);
        assert_eq!(run.advance, cluster.advance);
        assert_eq!(
            run.glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>(),
            display.chars().map(|ch| ch as u32).collect::<Vec<_>>()
        );
        assert!(run.glyphs.iter().all(|glyph| {
            glyph.cluster_range == resolution.range
                && glyph.advance > 0.
                && glyph.render_font_face.as_ref() == Some(&resolution.face)
        }));
        assert_eq!(shaped.decisions.len(), 1);
        assert_eq!(shaped.decisions[0].range, resolution.range);
        assert_eq!(shaped.decisions[0].missing_glyphs, 0);
        assert_eq!(shaped.decisions[0].capability_issue, None);
        assert_eq!(result.segment_font_resolutions.len(), 1);
        assert_eq!(
            result.segment_font_resolutions.get(&resolution.range),
            Some(resolution)
        );
        assert_eq!(result.segment_shaping_cache.len(), 1);
        assert!(Arc::ptr_eq(
            &result.segment_shaping_cache[&resolution.range],
            shaped
        ));
    }

    #[test]
    fn missing_glyph_runtime_decision_rolls_back_to_source_without_losing_shape() {
        let (result, resolution) = shape_substitution(1, None);
        assert_retained_shape(&result, &resolution, "——");
        #[cfg(feature = "debug-info")]
        {
            assert_eq!(result.substitution_rollbacks.len(), 1);
            assert_eq!(
                result.substitution_rollbacks[&resolution.range],
                "SubstitutionRollbackOnMissingGlyph"
            );
            assert!(!result.substitutions.contains_key(&resolution.range));
        }
    }

    #[test]
    fn unverified_coverage_runtime_decision_rolls_back_to_source_without_losing_shape() {
        let (result, resolution) =
            shape_substitution(0, Some(UNVERIFIED_DISPLAY_SUBSTITUTION_COVERAGE_ISSUE));
        assert_retained_shape(&result, &resolution, "——");
        #[cfg(feature = "debug-info")]
        {
            assert_eq!(result.substitution_rollbacks.len(), 1);
            assert_eq!(
                result.substitution_rollbacks[&resolution.range],
                "SubstitutionRollbackOnUnverifiedGlyphCoverage"
            );
            assert!(!result.substitutions.contains_key(&resolution.range));
        }
    }

    #[test]
    fn verified_display_substitution_retains_substituted_glyph_and_source_range() {
        let (result, resolution) = shape_substitution(0, None);
        assert_retained_shape(&result, &resolution, "⸺");
        #[cfg(feature = "debug-info")]
        {
            assert!(result.substitution_rollbacks.is_empty());
            let substitution = &result.substitutions[&resolution.range];
            assert_eq!(substitution.source_text, Text::from("——"));
            assert_eq!(substitution.display_text, Text::from("⸺"));
        }
    }

    struct CjkBatchTestBackend {
        split_clusters: bool,
        fallback_char: Option<char>,
        shape_calls: core::sync::atomic::AtomicUsize,
        report: FontBackendCapabilityReport,
    }

    impl CjkBatchTestBackend {
        fn new(split_clusters: bool, fallback_char: Option<char>) -> Self {
            let primary = ReplayableFontFaceDescriptor::new(
                FontFaceId::with_resource_id("primary-cjk"),
                HashSet::from(["Primary".to_owned()]),
                HashSet::from([FontRole::CjkText]),
                "primary-cjk".to_owned(),
            );
            let secondary = ReplayableFontFaceDescriptor::new(
                FontFaceId::with_resource_id("fallback-cjk"),
                HashSet::from(["Fallback".to_owned()]),
                HashSet::from([FontRole::CjkText]),
                "fallback-cjk".to_owned(),
            );
            Self {
                split_clusters,
                fallback_char,
                shape_calls: core::sync::atomic::AtomicUsize::new(0),
                report: FontBackendCapabilityReport::new(
                    "CjkBatchTestBackend".to_owned(),
                    "test".to_owned(),
                    vec![primary, secondary],
                ),
            }
        }

        fn calls(&self) -> usize {
            self.shape_calls.load(core::sync::atomic::Ordering::Relaxed)
        }
    }

    impl ReplayableFontCatalog for CjkBatchTestBackend {
        fn faces(&self) -> &[ReplayableFontFaceDescriptor] {
            &self.report.faces
        }

        fn capability_report(&self) -> &FontBackendCapabilityReport {
            &self.report
        }

        fn face(&self, id: &FontFaceId) -> Option<&ReplayableFontFaceDescriptor> {
            self.report.faces.iter().find(|face| &face.id == id)
        }
    }

    impl FontBackend for CjkBatchTestBackend {
        fn shape(&self, request: &FontBackendRequest) -> FontBackendShapingResult {
            self.shape_calls
                .fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            let primary = self.report.faces[0].id.clone();
            let secondary = self.report.faces[1].id.clone();
            let has_fallback_char = self
                .fallback_char
                .is_some_and(|ch| request.display_text.chars().any(|c| c == ch));
            let (face, attempts) = if has_fallback_char {
                (
                    secondary.clone(),
                    vec![
                        FontCandidateAttempt::new("primary".to_owned(), primary, 1),
                        FontCandidateAttempt::new("secondary".to_owned(), secondary, 0),
                    ],
                )
            } else {
                (
                    primary.clone(),
                    vec![FontCandidateAttempt::new("primary".to_owned(), primary, 0)],
                )
            };
            let clusters: Vec<Cluster> = if self.split_clusters {
                (0..request.range.length())
                    .map(|i| {
                        let range = TextRange::new(
                            request.range.start() + i,
                            request.range.start() + i + 1,
                        );
                        let slice = request.text.slice_text(range);
                        Cluster::with_display_text(
                            range,
                            slice.clone(),
                            slice,
                            face.clone(),
                            request.style.font_size,
                        )
                    })
                    .collect()
            } else {
                let slice = request.text.slice_text(request.range);
                vec![Cluster::with_display_text(
                    request.range,
                    slice.clone(),
                    slice,
                    face.clone(),
                    request.range.length() as f32 * request.style.font_size,
                )]
            };
            let glyphs: Vec<Glyph> = request
                .display_text
                .chars()
                .enumerate()
                .map(|(i, ch)| {
                    let cluster_range = if self.split_clusters {
                        TextRange::new(
                            request.range.start() + i as i32,
                            request.range.start() + i as i32 + 1,
                        )
                    } else {
                        request.range
                    };
                    Glyph::builder(ch as u32, cluster_range, request.style.font_size)
                        .render_font_face(Some(face.clone()))
                        .build()
                })
                .collect();
            let advance = glyphs.len() as f32 * request.style.font_size;
            let decision = ShapingDecisionInfo::builder(request.range)
                .missing_glyphs(0)
                .build();
            FontBackendShapingResult::new(
                face.clone(),
                ShapingResult::with_decisions(
                    clusters,
                    vec![GlyphRun::new(request.range, face, glyphs, advance)],
                    vec![decision],
                ),
                attempts,
            )
        }

        fn metrics(
            &self,
            request: &crate::font::font_metrics::FontMetricsRequest,
        ) -> RawFontMetrics {
            RawFontMetrics::new(request.font_size * 0.8, request.font_size * 0.2)
        }
    }

    fn run_cjk_batch_shape(
        backend: &CjkBatchTestBackend,
        raw: &str,
    ) -> ParagraphShapingStageResult {
        let text = Text::from(raw);
        let input = LayoutInput::builder(
            TiqianTextContent::new(text.clone()),
            LayoutConstraints::with_defaults(400.),
        )
        .build();
        let ranges: Vec<ResolvedClusterRange> = (0..text.scalar_len().value())
            .map(|i| ResolvedClusterRange::new(text_range(i, i + 1), FontRole::CjkText))
            .collect();
        let substitutor = ClreqPunctuationGlyphSubstitutor::default();
        let style = input.text_style.clone();
        shape_paragraph(
            backend,
            &NoHyphenator,
            &input,
            &text,
            style.font_size,
            f32::INFINITY,
            &ranges,
            &HashMap::new(),
            &HashMap::new(),
            &substitutor,
            &|_| style.clone(),
            &|_| false,
            &HashMap::new(),
            &HashMap::new(),
            &HashMap::new(),
            #[cfg(feature = "debug-info")]
            &HashMap::new(),
        )
    }

    #[test]
    fn cached_cjk_shaping_keeps_continuation_and_height_local_to_each_layout() {
        use crate::api::ParagraphLayoutEngineBuilder;
        use crate::core::geometry::BlockContinuation;
        use crate::core::text_model::ParagraphStyle;
        use alloc::boxed::Box;

        let mut engine =
            ParagraphLayoutEngineBuilder::new(Box::new(CjkBatchTestBackend::new(true, None)))
                .build();
        let mut request = LayoutInput::builder(
            TiqianTextContent::new(Text::from("中文")),
            LayoutConstraints::with_max_height(160.0, 23.0),
        )
        .paragraph_style(ParagraphStyle::builder().line_height(Some(24.0)).build())
        .build();
        let mut result = engine.layout(request.clone());
        assert!(result.layout.has_hidden_lines);
        assert_eq!(24.0, result.lines[0].bottom);
        request.paragraph_style.block_ellipsis = Some("…".into());
        engine.layout_into(request.clone(), &mut result);
        assert!(result.layout.has_hidden_lines);
        assert!(result.lines.is_empty());
        request.constraints = LayoutConstraints::with_max_height(160.0, 24.0)
            .with_block_continuation(BlockContinuation::Following);
        engine.layout_into(request, &mut result);
        assert!(!result.layout.has_hidden_lines);
        assert_eq!(1, result.lines[0].ellipsis_glyphs().count());
    }

    #[test]
    fn cjk_batches_stop_at_hangul_script_changes() {
        let backend = CjkBatchTestBackend::new(true, None);
        let result = run_cjk_batch_shape(&backend, "中文한글");
        assert_eq!(backend.calls(), 2);
        assert_eq!(result.shaping_results.len(), 2);
    }

    #[test]
    fn batched_cjk_run_shapes_in_one_request_when_primary_face_splits_clusters() {
        let backend = CjkBatchTestBackend::new(true, None);
        let result = run_cjk_batch_shape(&backend, "提椠排");
        assert_eq!(backend.calls(), 1);
        assert_eq!(result.shaping_results.len(), 1);
        assert_eq!(result.shaping_results[0].clusters.len(), 3);
        assert_eq!(
            result.shaping_results[0].clusters[0].range,
            text_range(0, 1)
        );
        assert_eq!(
            result.shaping_results[0].clusters[1].range,
            text_range(1, 2)
        );
        assert_eq!(
            result.shaping_results[0].clusters[2].range,
            text_range(2, 3)
        );
    }

    #[test]
    fn batched_cjk_run_falls_back_to_per_cluster_on_fallback_attempt() {
        let backend = CjkBatchTestBackend::new(true, Some('椠'));
        let result = run_cjk_batch_shape(&backend, "提椠排");
        // 1 次批量尝试触发备选字体后退回 3 次逐字 shaping，仅缺字走备选字体。
        assert_eq!(backend.calls(), 4);
        assert_eq!(result.shaping_results.len(), 3);
        assert_eq!(
            result.shaping_results[0].clusters[0]
                .font_face
                .as_ref()
                .expect("cluster 应有字体面")
                .resource_id(),
            "primary-cjk"
        );
        assert_eq!(
            result.shaping_results[1].clusters[0]
                .font_face
                .as_ref()
                .expect("cluster 应有字体面")
                .resource_id(),
            "fallback-cjk"
        );
        assert_eq!(
            result.shaping_results[2].clusters[0]
                .font_face
                .as_ref()
                .expect("cluster 应有字体面")
                .resource_id(),
            "primary-cjk"
        );
    }

    #[test]
    fn batched_cjk_run_falls_back_to_per_cluster_when_backend_does_not_split_clusters() {
        let backend = CjkBatchTestBackend::new(false, None);
        let result = run_cjk_batch_shape(&backend, "提椠排");
        // 1 次批量尝试返回聚合单 cluster，自动退回 3 次逐字 shaping。
        assert_eq!(backend.calls(), 4);
        assert_eq!(result.shaping_results.len(), 3);
        assert_eq!(
            result.shaping_results[0].clusters[0].range,
            text_range(0, 1)
        );
        assert_eq!(
            result.shaping_results[1].clusters[0].range,
            text_range(1, 2)
        );
        assert_eq!(
            result.shaping_results[2].clusters[0].range,
            text_range(2, 3)
        );
    }
}
