// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/WidthIndependentAnnotationCache.kt

use alloc::boxed::Box;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use once_cell::race::OnceBox;

use crate::common::{Arc, HashMap, HashSet, floor};

use super::super::clreq::clreq_profile::ClreqProfileResolver;
use super::super::clreq::clreq_profile::{
    AdjustmentStylePolicy, AutoSpaceMode, ClreqProfile, ClreqPunctuationGlyphSubstitutor,
    PunctuationClass,
};
use super::super::core::east_asian_spacing::{
    EastAsianSpacingEdges, EastAsianSpacingValue, unicode_east_asian_spacing,
};
use super::super::core::geometry::{ScalarOffset, TextRange};
use super::super::core::int_range::IntRange;
use super::super::core::layout_model::{
    AutoSpaceBoundaryRole, AutoSpaceDecisionInfo, AutoSpaceSide, Cluster, Glyph,
    LineLengthGridDecisionInfo,
};
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::{
    InlineObjectPunctuationAttachmentDecisionInfo, MandatoryBreakDecisionInfo, RoleOverrideInfo,
    ZeroWidthBreakDecisionInfo,
};
use super::super::core::text::Text;
use super::super::core::text_model::{
    DecorationKind, DecorationSpan, InlineAttachment, InlineBoxOuterSpacing, InlineBoxSpan,
    InlineObjectSpan, LastLineAlignment, LayoutInput, LayoutProfileId, LineBreakPolicy,
    LineBreakSpan, RubyKind, RubySpan, TextSpan, TextStyle,
};
use super::super::font::font_metrics::FontMetricsRequest;
use super::super::font::font_policy::{FontRole, FontRoleClassifier, FontRoleContext};
use super::super::linebreak::hyphenation::Hyphenator;
use super::super::shaping::font_backend::{FontBackend, FontBackendRequest};
use super::super::shaping::text_shaper::ShapingResult;
use super::annotation_geometry_stage::{BopomofoShapeCache, RubyFontGeometry};
use super::cluster_role_resolution::{
    ClusterRoleRangeOptions, ResolvedClusterRange, cluster_role_ranges_with_options,
};
use super::contextual_dash_ellipsis_role_resolver::{
    ContextualDashEllipsisAwareFontRoleClassifier, ContextualDashEllipsisRoleResolver,
};
use super::kinsoku_rule::ClreqKinsokuRule;
use super::line_break_planning_stage::{ParagraphLayoutPrep, ShapedPrep};
use super::paragraph_shaping_stage::{
    ParagraphShapingStageResult, is_mandatory_break_cluster, is_zero_width_soft_break_cluster,
    shape_paragraph,
};
use super::progressive_break_decisions::{ProgressiveBreakTier, ShrinkChannel, ShrinkOpportunity};
use super::punctuation_geometry_ledger::{PunctuationGeometryLedger, cluster_index_range_for};
use super::punctuation_geometry_stage::{
    apply_auto_space_policy, apply_inline_box_spans, inline_object_attached_marks,
    is_attached_ascii_point_mark_at, punctuation_atoms,
};
use super::punctuation_model::{
    PunctuationAtomBuilder, PunctuationSpacingCompressionResult, PunctuationSpacingCompressor,
};
use super::quote_pair_analyzer::{QuotePair, QuotePairAnalyzer, QuotePairAwareFontRoleClassifier};
use super::white_space::{WhiteSpaceUnit, scan_white_space};

/// 宽度无关 annotation cache 的完整输入身份；被拒绝的 technical tier 也属于 key，防止重用错误的 emergency candidate 集。
#[derive(Clone, Debug, PartialEq)]
pub struct WidthIndependentAnnotationKey {
    pub text: Text,
    pub spans: Vec<TextSpan>,
    pub line_break_spans: Vec<LineBreakSpan>,
    pub source_boundaries: HashSet<ScalarOffset>,
    pub text_style: TextStyle,
    pub decorations: Vec<DecorationSpan>,
    pub ruby_spans: Vec<RubySpan>,
    pub inline_boxes: Vec<InlineBoxSpan>,
    pub inline_objects: Vec<InlineObjectSpan>,
    pub profile_id: LayoutProfileId,
    pub white_space: super::super::core::text_model::WhiteSpaceMode,
    pub emphasis_dot_gap_em: f32,
    pub rejected_technical_tiers_by_span: HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
}

pub fn to_width_independent_annotation_key(
    input: &LayoutInput,
    rejected: HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
) -> WidthIndependentAnnotationKey {
    WidthIndependentAnnotationKey {
        text: input.content.text.clone(),
        spans: input.content.spans.clone(),
        line_break_spans: input.content.line_break_spans.clone(),
        source_boundaries: input.content.source_boundaries.clone(),
        text_style: input.text_style.clone(),
        decorations: input.decorations.clone(),
        ruby_spans: input.ruby_spans.clone(),
        inline_boxes: input.inline_boxes.clone(),
        inline_objects: input.inline_objects.clone(),
        profile_id: input.profile_id.clone(),
        white_space: input.paragraph_style.white_space,
        emphasis_dot_gap_em: input.paragraph_style.emphasis_dot_gap_em,
        rejected_technical_tiers_by_span: rejected,
    }
}

/// 按偏移查询生效样式，避免仅读取标量属性时克隆整份 `TextStyle`。
#[derive(Clone, Debug)]
pub(crate) struct StyleLookup {
    spans: Vec<TextSpan>,
    default_style: TextStyle,
}

impl StyleLookup {
    pub(crate) fn new(spans: Vec<TextSpan>, default_style: TextStyle) -> Self {
        Self {
            spans,
            default_style,
        }
    }

    #[inline]
    pub(crate) fn style_ref(&self, offset: ScalarOffset) -> &TextStyle {
        self.spans
            .iter()
            .rev()
            .find(|span| offset >= span.range.start() && offset < span.range.end())
            .map(|span| &span.style)
            .unwrap_or(&self.default_style)
    }

    #[inline]
    pub(crate) fn font_size_at(&self, offset: ScalarOffset) -> f32 {
        self.style_ref(offset).font_size
    }

    #[inline]
    pub(crate) fn baseline_shift_at(&self, offset: ScalarOffset) -> f32 {
        self.style_ref(offset).baseline_shift
    }

    #[inline]
    pub(crate) fn inline_attachment_at(&self, offset: ScalarOffset) -> InlineAttachment {
        self.style_ref(offset).inline_attachment
    }

    #[inline]
    pub(crate) fn bopomofo_font_weight_at(&self, offset: ScalarOffset) -> i32 {
        (self.style_ref(offset).font_weight + BOPOMOFO_FONT_WEIGHT_BOOST).clamp(1, 900)
    }
}

pub struct WidthIndependentParagraphAnnotation {
    pub text: Text,
    pub font_size: f32,
    pub(crate) style_lookup: Arc<StyleLookup>,
    pub style_at: Arc<dyn Fn(ScalarOffset) -> TextStyle + Send + Sync>,
    pub font_size_at: Arc<dyn Fn(ScalarOffset) -> f32 + Send + Sync>,
    pub bopomofo_font_weight_at: Arc<dyn Fn(ScalarOffset) -> i32 + Send + Sync>,
    pub ruby_font_size: f32,
    pub ruby_stack_gap: f32,
    pub ruby_font_weight: i32,
    pub pinyin_spans: Vec<RubySpan>,
    pub clreq_profile: ClreqProfile,
    pub punctuation_glyph_substitutor: ClreqPunctuationGlyphSubstitutor,
    pub quote_pairs: Vec<QuotePair>,
    #[cfg(feature = "debug-info")]
    pub role_override_infos: Vec<RoleOverrideInfo>,
    pub cluster_ranges: Vec<ResolvedClusterRange>,
    pub white_space_units: HashMap<TextRange, WhiteSpaceUnit>,
    pub inline_object_by_range: HashMap<TextRange, InlineObjectSpan>,
    /// 三份 shaping 缓存只在 `base_shaping_stage` 中保存一份，避免同一数据被拥有两次。
    pub ruby_font_geometry_by_span: HashMap<RubySpan, RubyFontGeometry>,
    pub base_shaping_stage: ParagraphShapingStageResult,
    source_breaks: [OnceBox<Vec<crate::linebreak::line_break::BreakOpportunity>>; 2],
    pub base_glyph_indexes: ShapedGlyphIndexes,
    /// 触发动态重塑的最小行宽阈值：仅当 `measure < 该阈值` 或存在 `rejected` 时才需重跑 `shape_paragraph`。
    pub(crate) dynamic_shaping_width_threshold: f32,
    pub(crate) bopomofo_shapes: Option<Arc<BopomofoShapeCache>>,
    /// 缓存宽度无关的准备结果，并记录对应的 `auto_space_suppressed_ranges` 以安全复用。
    pub(crate) shaped_prep_memo: OnceBox<(Vec<TextRange>, Arc<ShapedPrep>)>,
}

#[derive(Clone)]
pub struct ShapedGlyphIndexes {
    pub glyphs: Arc<HashMap<TextRange, Vec<Glyph>>>,
    pub features: Arc<HashMap<TextRange, Vec<String>>>,
}
pub trait WidthIndependentAnnotationCache: Send + Sync {
    fn get(
        &mut self,
        key: &WidthIndependentAnnotationKey,
    ) -> Option<Arc<WidthIndependentParagraphAnnotation>>;
    fn put(
        &mut self,
        key: WidthIndependentAnnotationKey,
        annotation: Arc<WidthIndependentParagraphAnnotation>,
    );
    fn clear(&mut self);
    fn size(&self) -> usize;
}
pub struct LruWidthIndependentAnnotationCache {
    max_entries: usize,
    entries: Vec<(
        WidthIndependentAnnotationKey,
        Arc<WidthIndependentParagraphAnnotation>,
    )>,
}
impl Default for LruWidthIndependentAnnotationCache {
    fn default() -> Self {
        Self::new(512)
    }
}
impl LruWidthIndependentAnnotationCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            entries: Vec::new(),
        }
    }
}
impl WidthIndependentAnnotationCache for LruWidthIndependentAnnotationCache {
    fn get(
        &mut self,
        key: &WidthIndependentAnnotationKey,
    ) -> Option<Arc<WidthIndependentParagraphAnnotation>> {
        let index = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == key)?;
        let entry = self.entries.remove(index);
        let value = entry.1.clone();
        self.entries.push(entry);
        Some(value)
    }
    fn put(
        &mut self,
        key: WidthIndependentAnnotationKey,
        annotation: Arc<WidthIndependentParagraphAnnotation>,
    ) {
        if let Some(index) = self
            .entries
            .iter()
            .position(|(candidate, _)| candidate == &key)
        {
            self.entries.remove(index);
        } else if self.entries.len() >= self.max_entries {
            self.entries.remove(0);
        }
        self.entries.push((key, annotation));
    }
    fn clear(&mut self) {
        self.entries.clear()
    }
    fn size(&self) -> usize {
        self.entries.len()
    }
}

/// source-ordered cluster 与 source-ordered item 的单调包含 join。
pub fn containing_items<T>(
    clusters: &[Cluster],
    items: &[T],
    range_of: impl Fn(&T) -> TextRange,
) -> Vec<Option<usize>> {
    let mut item = 0;
    clusters
        .iter()
        .map(|cluster| {
            while item < items.len() && range_of(&items[item]).end() <= cluster.range.start() {
                item += 1;
            }
            (item < items.len() && {
                let range = range_of(&items[item]);
                cluster.range.start() >= range.start() && cluster.range.end() <= range.end()
            })
            .then_some(item)
        })
        .collect()
}
/// cluster 可包含多个 source-ordered item 时的反向单调包含 join。
pub fn first_contained_item<T>(
    clusters: &[Cluster],
    items: &[T],
    range_of: impl Fn(&T) -> TextRange,
) -> Vec<Option<usize>> {
    let mut item = 0;
    clusters
        .iter()
        .map(|cluster| {
            while item < items.len() && range_of(&items[item]).end() <= cluster.range.start() {
                item += 1;
            }
            (item < items.len() && {
                let range = range_of(&items[item]);
                range.start() >= cluster.range.start() && range.end() <= cluster.range.end()
            })
            .then_some(item)
        })
        .collect()
}

/// 解析任何行宽均共享的 paragraph annotation。T6 engine 从自己的字段传入同一组 dependency，避免出现第二份布局策略。
#[allow(clippy::too_many_arguments)]
pub fn prepare_width_independent_annotation(
    input: &LayoutInput,
    rejected: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    clreq_profile_resolver: &dyn ClreqProfileResolver,
    font_role_classifier: &dyn FontRoleClassifier,
    font_backend: &dyn FontBackend,
    quote_pair_analyzer: &QuotePairAnalyzer,
    hyphenator: &dyn Hyphenator,
) -> WidthIndependentParagraphAnnotation {
    let text = input.content.text.clone();
    let font_size = input.text_style.font_size;
    let mut inline_by_start = HashMap::new();
    for object in &input.inline_objects {
        inline_by_start
            .entry(object.range.start())
            .and_modify(|_| log::warn!("duplicate inline object start; ignoring later object"))
            .or_insert_with(|| object.clone());
    }
    let spans: Vec<_> = input
        .content
        .spans
        .iter()
        .filter(|span| span.range.start() < span.range.end())
        .cloned()
        .collect();
    let style_lookup = Arc::new(StyleLookup::new(spans.clone(), input.text_style.clone()));
    let style_at_closure = {
        let style_lookup = style_lookup.clone();
        move |offset: ScalarOffset| style_lookup.style_ref(offset).clone()
    };
    #[cfg(not(any(feature = "shared-portable", not(target_has_atomic = "ptr"))))]
    let style_at: Arc<dyn Fn(ScalarOffset) -> TextStyle + Send + Sync> = Arc::new(style_at_closure);
    #[cfg(any(feature = "shared-portable", not(target_has_atomic = "ptr")))]
    let style_at: Arc<dyn Fn(ScalarOffset) -> TextStyle + Send + Sync> = Arc::from(Box::new(
        style_at_closure,
    )
        as Box<dyn Fn(ScalarOffset) -> TextStyle + Send + Sync>);
    let font_size_at_closure = {
        let style_lookup = style_lookup.clone();
        move |offset: ScalarOffset| style_lookup.font_size_at(offset)
    };
    #[cfg(not(any(feature = "shared-portable", not(target_has_atomic = "ptr"))))]
    let font_size_at: Arc<dyn Fn(ScalarOffset) -> f32 + Send + Sync> =
        Arc::new(font_size_at_closure);
    #[cfg(any(feature = "shared-portable", not(target_has_atomic = "ptr")))]
    let font_size_at: Arc<dyn Fn(ScalarOffset) -> f32 + Send + Sync> =
        Arc::from(Box::new(font_size_at_closure) as Box<dyn Fn(ScalarOffset) -> f32 + Send + Sync>);
    let bopomofo_font_weight_at_closure = {
        let style_lookup = style_lookup.clone();
        move |offset: ScalarOffset| style_lookup.bopomofo_font_weight_at(offset)
    };
    #[cfg(not(any(feature = "shared-portable", not(target_has_atomic = "ptr"))))]
    let bopomofo_font_weight_at: Arc<dyn Fn(ScalarOffset) -> i32 + Send + Sync> =
        Arc::new(bopomofo_font_weight_at_closure);
    #[cfg(any(feature = "shared-portable", not(target_has_atomic = "ptr")))]
    let bopomofo_font_weight_at: Arc<dyn Fn(ScalarOffset) -> i32 + Send + Sync> =
        Arc::from(Box::new(bopomofo_font_weight_at_closure)
            as Box<dyn Fn(ScalarOffset) -> i32 + Send + Sync>);
    let emphasis_ranges: Vec<_> = input
        .decorations
        .iter()
        .filter(|decoration| decoration.kind == DecorationKind::Emphasis)
        .map(|decoration| decoration.range)
        .collect();
    let emphasis_italic_at = |offset: ScalarOffset| {
        emphasis_ranges
            .iter()
            .any(|range| offset >= range.start() && offset < range.end())
    };
    let ruby_font_size = font_size * RUBY_FONT_EM;
    let ruby_stack_gap = font_size * RUBY_STACK_GAP_EM;
    let ruby_font_weight = (input.text_style.font_weight + RUBY_FONT_WEIGHT_BOOST).clamp(1, 900);
    let pinyin_spans: Vec<_> = input
        .ruby_spans
        .iter()
        .filter(|ruby| ruby.kind == RubyKind::Pinyin)
        .cloned()
        .collect();
    let mut boundaries = HashSet::new();
    let length = text.scalar_len();
    let mut add_range = |range: TextRange| {
        for offset in [range.start(), range.end()] {
            if offset > ScalarOffset::ZERO && offset < length {
                boundaries.insert(offset);
            }
        }
    };
    for span in &spans {
        add_range(span.range)
    }
    for decoration in &input.decorations {
        add_range(decoration.range)
    }
    for ruby in &input.ruby_spans {
        add_range(ruby.base_range)
    }
    for inline_box in &input.inline_boxes {
        add_range(inline_box.range)
    }
    for inline_object in &input.inline_objects {
        add_range(inline_object.range)
    }
    for span in &input.content.line_break_spans {
        add_range(span.range)
    }
    for offset in &input.content.source_boundaries {
        if *offset > ScalarOffset::ZERO && *offset < length {
            boundaries.insert(*offset);
        }
    }
    let mut emoji_shaping_boundaries = HashSet::new();
    let mut add_emoji_shaping_range = |range: TextRange| {
        for offset in [range.start(), range.end()] {
            if offset > ScalarOffset::ZERO && offset < length {
                emoji_shaping_boundaries.insert(offset);
            }
        }
    };
    // `EmojiGraphemeShapingAtomicity`: TextSpan carries one ShapingInput style
    // and must split. An inline box is hard only when it changes occupied
    // geometry; decorations, ruby, technical-break annotations, and source
    // interaction boundaries leave complex emoji shaping intact.
    for span in &spans {
        add_emoji_shaping_range(span.range)
    }
    for inline_box in &input.inline_boxes {
        if (inline_box.inline_start.is_finite() && inline_box.inline_start != 0.)
            || (inline_box.inline_end.is_finite() && inline_box.inline_end != 0.)
            || inline_box.outer_spacing == InlineBoxOuterSpacing::Narrow
        {
            add_emoji_shaping_range(inline_box.range)
        }
    }
    for inline_object in &input.inline_objects {
        add_emoji_shaping_range(inline_object.range)
    }
    let profile = clreq_profile_resolver.resolve(&input.profile_id);
    let context = FontRoleContext::new(
        input.text_style.locale.clone(),
        Some(format!("{:?}", profile.region)),
    );
    let substitutor = ClreqPunctuationGlyphSubstitutor::new(profile.punctuation_glyph_policy);
    let pairs = quote_pair_analyzer.analyze(&text);
    let quote_decisions = quote_pair_analyzer.classify_quote_roles(&text, &pairs, &context);
    let overrides: HashMap<_, _> = quote_decisions
        .iter()
        .map(|decision| (decision.index, decision.role))
        .collect();
    #[cfg(feature = "debug-info")]
    let quote_role_override_infos: Vec<_> = quote_decisions
        .iter()
        .map(|decision| {
            let range = TextRange::new(decision.index, decision.index + 1);
            RoleOverrideInfo {
                range,
                source_text: text.slice_text(range),
                original_role: font_role_classifier.classify(&text, range, &context),
                overridden_role: decision.role,
                source: decision.debug.source.clone(),
                reason: decision.debug.reason.clone(),
            }
        })
        .collect();
    let dash_ellipsis_role_decisions =
        ContextualDashEllipsisRoleResolver.resolve(&text, &context, None);
    #[cfg(feature = "debug-info")]
    let dash_ellipsis_role_override_infos: Vec<_> = dash_ellipsis_role_decisions
        .iter()
        .map(|decision| {
            let first_code_point_range =
                TextRange::new(decision.range.start(), decision.range.start() + 1);
            RoleOverrideInfo {
                range: decision.range,
                source_text: text.slice_text(decision.range),
                original_role: if overrides.is_empty() {
                    font_role_classifier.classify(&text, first_code_point_range, &context)
                } else {
                    QuotePairAwareFontRoleClassifier::new(font_role_classifier, &overrides)
                        .classify(&text, first_code_point_range, &context)
                },
                overridden_role: decision.role,
                source: decision.debug.source.clone(),
                reason: decision.debug.reason.clone(),
            }
        })
        .collect();
    let white_space_units =
        scan_white_space(&text, input.paragraph_style.white_space, &inline_by_start);
    for unit in &white_space_units {
        boundaries.insert(unit.range.start());
        boundaries.insert(unit.range.end());
    }
    let options = ClusterRoleRangeOptions::builder()
        .span_boundaries(boundaries)
        .emoji_shaping_boundaries(emoji_shaping_boundaries)
        .inline_objects_by_start(inline_by_start)
        .build();
    let mut cluster_ranges = if overrides.is_empty() && dash_ellipsis_role_decisions.is_empty() {
        cluster_role_ranges_with_options(&text, font_role_classifier, &context, &profile, &options)
    } else if dash_ellipsis_role_decisions.is_empty() {
        let aware = QuotePairAwareFontRoleClassifier::new(font_role_classifier, &overrides);
        cluster_role_ranges_with_options(&text, &aware, &context, &profile, &options)
    } else if overrides.is_empty() {
        let aware = ContextualDashEllipsisAwareFontRoleClassifier::new(
            font_role_classifier,
            &dash_ellipsis_role_decisions,
        );
        cluster_role_ranges_with_options(&text, &aware, &context, &profile, &options)
    } else {
        let quote_aware = QuotePairAwareFontRoleClassifier::new(font_role_classifier, &overrides);
        let aware = ContextualDashEllipsisAwareFontRoleClassifier::new(
            &quote_aware,
            &dash_ellipsis_role_decisions,
        );
        cluster_role_ranges_with_options(&text, &aware, &context, &profile, &options)
    };
    let white_space_units: HashMap<_, _> = white_space_units
        .into_iter()
        .map(|unit| (unit.range, unit))
        .collect();
    for resolved in &mut cluster_ranges {
        if let Some(unit) = white_space_units.get(&resolved.range) {
            resolved.mandatory_break = unit.kind
                == super::white_space::WhiteSpaceKind::MandatoryBreak
                || (unit.kind == super::white_space::WhiteSpaceKind::SegmentBreak
                    && input.paragraph_style.white_space
                        != super::super::core::text_model::WhiteSpaceMode::Collapse);
            if !resolved.mandatory_break {
                resolved.role = FontRole::WesternText;
            }
        }
    }
    let inline_object_by_range: HashMap<_, _> = cluster_ranges
        .iter()
        .filter_map(|range| {
            options
                .inline_objects_by_start
                .get(&range.range.start())
                .filter(|object| object.range == range.range)
                .cloned()
                .map(|object| (range.range, object))
        })
        .collect();
    #[cfg(feature = "debug-info")]
    let role_override_infos = {
        let mut infos = quote_role_override_infos;
        infos.extend(dash_ellipsis_role_override_infos);
        infos.extend(
            cluster_ranges
                .iter()
                .filter_map(|range| range.role_override.clone()),
        );
        infos.sort_by_key(|info| info.range.start());
        infos
    };
    let base = shape_paragraph(
        font_backend,
        hyphenator,
        input,
        &text,
        font_size,
        f32::INFINITY,
        &cluster_ranges,
        &white_space_units,
        &inline_object_by_range,
        &substitutor,
        &*style_at,
        &emphasis_italic_at,
        rejected,
        &HashMap::new(),
        &HashMap::new(),
        #[cfg(feature = "debug-info")]
        &HashMap::new(),
    );
    let mut ruby_geometry = HashMap::new();
    for ruby in &pinyin_spans {
        let locale = ruby
            .locale
            .clone()
            .unwrap_or_else(|| input.text_style.locale.clone());
        let mut style = input.text_style.clone();
        style.font_size = ruby_font_size;
        style.font_families = ruby.font_families.clone();
        style.font_weight = ruby_font_weight;
        style.locale = locale.clone();
        let shaped = (!ruby.text.is_empty()).then(|| {
            font_backend.shape(
                &FontBackendRequest::builder(
                    ruby.text.clone(),
                    TextRange::new(ScalarOffset::ZERO, ruby.text.scalar_len()),
                    style.clone(),
                    FontRole::WesternText,
                )
                .display_text(ruby.text.clone())
                .build(),
            )
        });
        let raw = shaped.as_ref().map(|result| {
            font_backend.metrics(&FontMetricsRequest::new(
                result.face.clone(),
                ruby_font_size,
                FontRole::WesternText,
                locale.clone(),
            ))
        });
        let ascent = raw
            .as_ref()
            .map_or(0., |metrics| metrics.typo_ascent.unwrap_or(metrics.ascent));
        let descent = raw.as_ref().map_or(0., |metrics| {
            metrics.typo_descent.unwrap_or(metrics.descent)
        });
        ruby_geometry.insert(
            ruby.clone(),
            RubyFontGeometry {
                width: shaped.as_ref().map_or(0., |result| {
                    result
                        .shaping
                        .clusters
                        .iter()
                        .map(|cluster| cluster.advance)
                        .sum()
                }),
                ascent: if ruby.text.is_empty() { 0. } else { ascent },
                descent: if ruby.text.is_empty() { 0. } else { descent },
                required_extent: if ruby.text.is_empty() {
                    0.
                } else {
                    ascent + descent + ruby_stack_gap
                },
                glyphs: shaped
                    .into_iter()
                    .flat_map(|result| result.shaping.glyph_runs)
                    .flat_map(|run| run.glyphs)
                    .collect(),
            },
        );
    }
    let base_glyph_indexes = build_shaped_glyph_indexes(&base.shaping_results);
    // 预计算会触发按 measure 重塑的最大片段/技术断行 span 宽度，避免未超宽段落每帧绕过缓存重塑。
    let mut dynamic_shaping_width_threshold: f32 = base
        .shaping_results
        .iter()
        .map(|result| {
            result
                .clusters
                .iter()
                .map(|cluster| cluster.advance)
                .sum::<f32>()
        })
        .fold(base.mixed_word_width, f32::max);
    for span in input
        .content
        .line_break_spans
        .iter()
        .filter(|span| span.policy == LineBreakPolicy::ProgressiveTechnical)
    {
        let span_advance: f32 = base
            .shaping_results
            .iter()
            .flat_map(|result| &result.clusters)
            .filter(|cluster| {
                cluster.range.start() < span.range.end() && cluster.range.end() > span.range.start()
            })
            .map(|cluster| cluster.advance)
            .sum();
        dynamic_shaping_width_threshold = dynamic_shaping_width_threshold.max(span_advance);
    }
    let bopomofo_shapes: BopomofoShapeCache = input
        .ruby_spans
        .iter()
        .filter(|ruby| ruby.kind == RubyKind::Bopomofo)
        .map(|_| OnceBox::new())
        .collect();
    WidthIndependentParagraphAnnotation {
        text,
        font_size,
        style_lookup,
        style_at,
        font_size_at,
        bopomofo_font_weight_at,
        ruby_font_size,
        ruby_stack_gap,
        ruby_font_weight,
        pinyin_spans,
        clreq_profile: profile,
        punctuation_glyph_substitutor: substitutor,
        quote_pairs: pairs,
        #[cfg(feature = "debug-info")]
        role_override_infos,
        cluster_ranges,
        white_space_units,
        inline_object_by_range,
        ruby_font_geometry_by_span: ruby_geometry,
        base_shaping_stage: base,
        source_breaks: Default::default(),
        base_glyph_indexes,
        dynamic_shaping_width_threshold,
        bopomofo_shapes: (!bopomofo_shapes.is_empty()).then(|| Arc::new(bopomofo_shapes)),
        shaped_prep_memo: OnceBox::new(),
    }
}

fn build_shaped_glyph_indexes(results: &[Arc<ShapingResult>]) -> ShapedGlyphIndexes {
    // 同一簇的字形可能分散在多个 run 中，按簇归组并保留后端输出顺序。
    let cluster_count = results.iter().map(|result| result.clusters.len()).sum();
    let mut glyphs: HashMap<TextRange, Vec<Glyph>> = HashMap::with_capacity(cluster_count);
    let mut features: HashMap<TextRange, Vec<String>> = HashMap::new();
    for result in results {
        for run in &result.glyph_runs {
            for glyph in &run.glyphs {
                let range = glyph.cluster_range;
                let entry = glyphs.entry(range).or_insert_with(|| Vec::with_capacity(1));
                entry.push(glyph.clone());
                if entry.len() == 1 {
                    // 仅记录非空特性，使常规段落的 `features` 保持为空并跳过后续查表。
                    if !run.open_type_features.is_empty() {
                        features.insert(range, run.open_type_features.clone());
                    }
                } else {
                    let previous = features.get(&range).map(Vec::as_slice).unwrap_or(&[]);
                    if previous != run.open_type_features.as_slice() {
                        log::warn!(
                            "conflicting OpenType features for shaped cluster; keeping first features"
                        );
                    }
                }
            }
        }
    }
    ShapedGlyphIndexes {
        glyphs: Arc::new(glyphs),
        features: Arc::new(features),
    }
}

/// 将可缓存的宽度无关 annotation 与本次 measure 绑定，生成 line-planning 所需的完整 preparation。
///
/// Kotlin 的所属文件是 `WidthIndependentAnnotationCache.kt`，因此即使返回类型定义于
/// `LineBreakPlanningStage.rs`，宽度量化、重 shaping、标点和 shrink 资源的装配仍保留在此处。
#[allow(clippy::too_many_arguments)]
pub fn build_paragraph_layout_prep(
    input: &LayoutInput,
    annotation: &WidthIndependentParagraphAnnotation,
    rejected: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    font_backend: &dyn FontBackend,
    hyphenator: &dyn Hyphenator,
    punctuation_atom_builder: &PunctuationAtomBuilder,
    punctuation_spacing_compressor: &PunctuationSpacingCompressor,
) -> ParagraphLayoutPrep {
    let mut cluster_buffer = Vec::new();
    build_layout_prep(
        input.clone(),
        annotation,
        rejected,
        font_backend,
        hyphenator,
        punctuation_atom_builder,
        punctuation_spacing_compressor,
        false,
        &mut cluster_buffer,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_layout_prep(
    input: LayoutInput,
    annotation: &WidthIndependentParagraphAnnotation,
    rejected: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    font_backend: &dyn FontBackend,
    hyphenator: &dyn Hyphenator,
    punctuation_atom_builder: &PunctuationAtomBuilder,
    punctuation_spacing_compressor: &PunctuationSpacingCompressor,
    use_memo: bool,
    cluster_buffer: &mut Vec<Cluster>,
) -> ParagraphLayoutPrep {
    let text = &annotation.text;
    let font_size = input.text_style.font_size;
    let grid = input.paragraph_style.line_length_grid;
    let container_width = input.constraints.max_width();
    let grid_cells = floor(container_width / font_size) as i32;
    let grid_cells = grid_cells.max(1);
    let measure = if grid.enabled {
        (grid_cells as f32 * font_size).min(container_width)
    } else {
        container_width
    };
    let grid_slack = container_width - measure;
    let alignment = grid
        .body_alignment
        .unwrap_or(input.paragraph_style.last_line_alignment);
    let grid_body_offset = if !grid.enabled {
        0.
    } else {
        match alignment {
            LastLineAlignment::Start => 0.,
            LastLineAlignment::Center => grid_slack / 2.,
            LastLineAlignment::End => grid_slack,
        }
    };
    let line_length_grid_decision = LineLengthGridDecisionInfo {
        enabled: grid.enabled,
        container_width,
        font_size,
        cells: if grid.enabled {
            grid_cells
        } else {
            (measure / font_size) as i32
        },
        measure,
        slack: grid_slack,
        body_alignment: alignment,
        body_offset: grid_body_offset,
        reason: if grid.enabled {
            "LineLengthGridQuantization"
        } else {
            "GridBypassed"
        },
    };
    let measure_em = measure / font_size;
    let resolved_kinsoku = annotation.clreq_profile.kinsoku_mode.resolve(measure_em);
    let kinsoku_rule = ClreqKinsokuRule::new(resolved_kinsoku.level);
    let needs_dynamic =
        !rejected.is_empty() || annotation.dynamic_shaping_width_threshold > measure;
    let emphasis = |offset: ScalarOffset| {
        input.decorations.iter().any(|decoration| {
            decoration.kind == DecorationKind::Emphasis
                && offset >= decoration.range.start()
                && offset < decoration.range.end()
        })
    };
    let dynamic_shaping_stage;
    let shaping_stage = if needs_dynamic {
        let shape = || {
            shape_paragraph(
                font_backend,
                hyphenator,
                &input,
                text,
                font_size,
                measure,
                &annotation.cluster_ranges,
                &annotation.white_space_units,
                &annotation.inline_object_by_range,
                &annotation.punctuation_glyph_substitutor,
                &*annotation.style_at,
                &emphasis,
                rejected,
                &annotation.base_shaping_stage.segment_shaping_cache,
                &annotation.base_shaping_stage.segment_font_resolutions,
                #[cfg(feature = "debug-info")]
                &annotation.base_shaping_stage.substitution_rollbacks,
            )
        };
        dynamic_shaping_stage = shape();
        &dynamic_shaping_stage
    } else {
        &annotation.base_shaping_stage
    };
    let shaped_glyph_indexes = if needs_dynamic || !use_memo {
        build_shaped_glyph_indexes(&shaping_stage.shaping_results)
    } else {
        annotation.base_glyph_indexes.clone()
    };
    let shaped_glyphs = &shaped_glyph_indexes.glyphs;
    #[cfg(debug_assertions)]
    {
        let shaping_results = &shaping_stage.shaping_results;
        let font_resolutions = &shaping_stage.sorted_font_resolutions;
        for cluster in shaping_results
            .iter()
            .flat_map(|result| &result.clusters)
            .filter(|cluster| cluster.font_face.is_some())
        {
            let resolution_index = font_resolutions
                .partition_point(|resolution| resolution.range.start() <= cluster.range.start());
            if !font_resolutions
                .get(resolution_index.saturating_sub(1))
                .is_some_and(|resolution| {
                    cluster.range.start() >= resolution.range.start()
                        && cluster.range.end() <= resolution.range.end()
                })
            {
                log::warn!("font backend returned a cluster without resolved font evidence");
            }
        }
    }
    let cache_prep = use_memo && !needs_dynamic;
    let build = |cache_boundaries| {
        Arc::new(build_shaped_prep(
            &input,
            annotation,
            shaping_stage,
            shaped_glyphs,
            punctuation_atom_builder,
            punctuation_spacing_compressor,
            cache_boundaries,
        ))
    };
    let shaped_prep = if cache_prep {
        let (cached_suppressed, cached_prep) = annotation.shaped_prep_memo.get_or_init(|| {
            Box::new((
                input.content.auto_space_suppressed_ranges.clone(),
                build(true),
            ))
        });
        if *cached_suppressed == input.content.auto_space_suppressed_ranges {
            cached_prep.clone()
        } else {
            build(false)
        }
    } else {
        build(false)
    };
    finish_layout_prep(
        input,
        annotation,
        rejected,
        shaping_stage,
        shaped_glyph_indexes,
        shaped_prep,
        if use_memo {
            annotation.bopomofo_shapes.clone()
        } else {
            None
        },
        measure,
        measure_em,
        grid_body_offset,
        line_length_grid_decision,
        resolved_kinsoku,
        kinsoku_rule,
        cluster_buffer,
    )
}

fn build_shaped_prep(
    input: &LayoutInput,
    annotation: &WidthIndependentParagraphAnnotation,
    shaping_stage: &ParagraphShapingStageResult,
    shaped_glyphs: &HashMap<TextRange, Vec<Glyph>>,
    punctuation_atom_builder: &PunctuationAtomBuilder,
    punctuation_spacing_compressor: &PunctuationSpacingCompressor,
    cache_boundaries: bool,
) -> ShapedPrep {
    let font_size = input.text_style.font_size;
    let text = &annotation.text;
    let raw_natural: Vec<Cluster> = shaping_stage
        .shaping_results
        .iter()
        .flat_map(|result| result.clusters.iter().cloned())
        .collect();
    let inline_ranges: Vec<TextRange> = annotation.inline_object_by_range.keys().copied().collect();
    let narrow_ranges: HashSet<TextRange> = input
        .inline_boxes
        .iter()
        .filter(|span| span.outer_spacing == InlineBoxOuterSpacing::Narrow)
        .map(|span| span.range)
        .collect();
    let narrow_leading: HashSet<i32> = raw_natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| {
            narrow_ranges
                .iter()
                .any(|range| range.start() == cluster.range.start())
        })
        .map(|(index, _)| index as i32)
        .collect();
    let narrow_trailing: HashSet<i32> = raw_natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| {
            narrow_ranges
                .iter()
                .any(|range| range.end() == cluster.range.end())
        })
        .map(|(index, _)| index as i32)
        .collect();
    let resolved_edges: Vec<EastAsianSpacingEdges> = raw_natural
        .iter()
        .enumerate()
        .map(|(index, cluster)| {
            if inline_ranges.iter().any(|range| {
                cluster.range.start() >= range.start() && cluster.range.end() <= range.end()
            }) || (is_attached_ascii_point_mark_at(&raw_natural, index)
                && !narrow_leading.contains(&(index as i32)))
            {
                EastAsianSpacingEdges {
                    leading: EastAsianSpacingValue::Other,
                    trailing: EastAsianSpacingValue::Other,
                    contains_wide: false,
                }
            } else {
                let mut edge = unicode_east_asian_spacing::resolved_edges(
                    &cluster.display_text,
                    &input.text_style.locale,
                );
                if narrow_leading.contains(&(index as i32)) {
                    edge.leading = EastAsianSpacingValue::Narrow
                }
                if narrow_trailing.contains(&(index as i32)) {
                    edge.trailing = EastAsianSpacingValue::Narrow
                }
                edge
            }
        })
        .collect();
    let suppressed = |offset: ScalarOffset| {
        input
            .content
            .auto_space_suppressed_ranges
            .iter()
            .any(|range| range.start() < offset && offset < range.end())
    };
    let mut verbatim_decisions = Vec::new();
    let east_asian_spacing_edges: Vec<_> = resolved_edges
        .iter()
        .enumerate()
        .map(|(index, edge)| {
            let cluster = &raw_natural[index];
            let lead =
                !narrow_leading.contains(&(index as i32)) && suppressed(cluster.range.start());
            let trail =
                !narrow_trailing.contains(&(index as i32)) && suppressed(cluster.range.end());
            if index > 0
                && suppressed(cluster.range.start())
                && matches!(
                    (resolved_edges[index - 1].trailing, edge.leading),
                    (EastAsianSpacingValue::Wide, EastAsianSpacingValue::Narrow)
                        | (EastAsianSpacingValue::Narrow, EastAsianSpacingValue::Wide)
                )
            {
                verbatim_decisions.push(AutoSpaceDecisionInfo {
                    cluster_range: cluster.range,
                    side: AutoSpaceSide::Leading,
                    boundary_role: AutoSpaceBoundaryRole::EastAsianSpacingWide,
                    mode: AutoSpaceMode::Disabled,
                    characters_affected: 0,
                    reduction_per_char: 0.,
                    total_reduction: 0.,
                    reason: "VerbatimRangeAutoSpace:east-asian-spacing-W-N-suppressed",
                });
            }
            let mut result = *edge;
            if lead {
                result.leading = EastAsianSpacingValue::Other
            }
            if trail {
                result.trailing = EastAsianSpacingValue::Other
            }
            result
        })
        .collect();
    let attachments: Vec<InlineAttachment> = raw_natural
        .iter()
        .map(|cluster| {
            annotation
                .style_lookup
                .inline_attachment_at(cluster.range.start())
        })
        .collect();
    let auto_space = apply_auto_space_policy(
        &raw_natural,
        &east_asian_spacing_edges,
        &attachments,
        annotation.clreq_profile.auto_space,
        font_size,
        &narrow_leading,
        &narrow_trailing,
    );
    let inline_box_result = apply_inline_box_spans(&auto_space.clusters, &input.inline_boxes);
    let natural = &inline_box_result.clusters;
    let inline_object_by_cluster_index: HashMap<i32, InlineObjectSpan> = natural
        .iter()
        .enumerate()
        .filter_map(|(index, cluster)| {
            let mut object = annotation
                .inline_object_by_range
                .get(&cluster.range)
                .cloned()?;
            if !object.ascent.is_finite() || object.ascent < 0. {
                log::warn!("invalid inline object ascent; using zero ascent");
                object.ascent = 0.;
            }
            if !object.descent.is_finite() || object.descent < 0. {
                log::warn!("invalid inline object descent; using zero descent");
                object.descent = 0.;
            }
            if object.leading_boundary.shrink_capacity != 0.
                || object.leading_boundary.line_end_discardable_advance != 0.
            {
                log::warn!("invalid inline object leading boundary; using fixed boundary");
                object.leading_boundary =
                    super::super::core::text_model::InlineObjectBoundaryAdjustment::FIXED;
            }
            if !object.trailing_boundary.shrink_capacity.is_finite()
                || object.trailing_boundary.shrink_capacity < 0.
                || object.trailing_boundary.shrink_capacity > cluster.advance
            {
                log::warn!("invalid inline object trailing shrink; clamping to advance");
                object.trailing_boundary.shrink_capacity =
                    if object.trailing_boundary.shrink_capacity.is_finite() {
                        object
                            .trailing_boundary
                            .shrink_capacity
                            .clamp(0., cluster.advance)
                    } else {
                        0.
                    };
            }
            if !object
                .trailing_boundary
                .line_end_discardable_advance
                .is_finite()
                || object.trailing_boundary.line_end_discardable_advance < 0.
                || object.trailing_boundary.line_end_discardable_advance > cluster.advance
            {
                log::warn!("invalid inline object trailing discard; clamping to advance");
                object.trailing_boundary.line_end_discardable_advance = if object
                    .trailing_boundary
                    .line_end_discardable_advance
                    .is_finite()
                {
                    object
                        .trailing_boundary
                        .line_end_discardable_advance
                        .clamp(0., cluster.advance)
                } else {
                    0.
                };
            }
            object.advance = cluster.advance;
            Some((index as i32, object))
        })
        .collect();
    let mut boundary: BTreeMap<
        i32,
        super::super::core::text_model::InlineObjectBoundaryAdjustment,
    > = BTreeMap::new();
    for (index, _) in natural.iter().enumerate() {
        let index = index as i32;
        let Some(object) = inline_object_by_cluster_index.get(&index) else {
            continue;
        };
        for (left, adjustment) in [
            ((index > 0).then_some(index - 1), &object.leading_boundary),
            (
                (index < (natural.len() as i32 - 1)).then_some(index),
                &object.trailing_boundary,
            ),
        ] {
            let Some(left) = left else { continue };
            if *adjustment == super::super::core::text_model::InlineObjectBoundaryAdjustment::FIXED
            {
                continue;
            }
            if let Some(previous) = boundary.get(&left).cloned() {
                let kinds: HashSet<_> = previous
                    .preferred_stretch
                    .iter()
                    .chain(adjustment.preferred_stretch.iter())
                    .map(|value| value.kind)
                    .collect();
                assert!(
                    kinds.len() <= 1,
                    "Conflicting inline-object stretch classes at cluster boundary {left}"
                );
                let preferred = match (previous.preferred_stretch, adjustment.preferred_stretch) {
                    (Some(a), Some(b)) => Some(if a.capacity() >= b.capacity() { a } else { b }),
                    (Some(a), None) | (None, Some(a)) => Some(a),
                    (None, None) => None,
                };
                boundary.insert(
                    left,
                    super::super::core::text_model::InlineObjectBoundaryAdjustment::builder()
                        .participates_in_uniform_stretch(
                            previous.participates_in_uniform_stretch
                                || adjustment.participates_in_uniform_stretch,
                        )
                        .shrink_capacity(previous.shrink_capacity.max(adjustment.shrink_capacity))
                        .line_end_discardable_advance(
                            previous
                                .line_end_discardable_advance
                                .max(adjustment.line_end_discardable_advance),
                        )
                        .prevents_line_break(
                            previous.prevents_line_break || adjustment.prevents_line_break,
                        )
                        .build(),
                );
                if let Some(value) = preferred {
                    let existing = boundary.get(&left).cloned().unwrap();
                    boundary.insert(
                        left,
                        super::super::core::text_model::InlineObjectBoundaryAdjustment::builder()
                            .participates_in_uniform_stretch(
                                existing.participates_in_uniform_stretch,
                            )
                            .preferred_stretch(value)
                            .shrink_capacity(existing.shrink_capacity)
                            .line_end_discardable_advance(existing.line_end_discardable_advance)
                            .prevents_line_break(existing.prevents_line_break)
                            .build(),
                    );
                }
            } else {
                boundary.insert(left, adjustment.clone());
            }
        }
    }
    let uniform: HashSet<i32> = boundary
        .iter()
        .filter(|(_, value)| value.participates_in_uniform_stretch)
        .map(|(index, _)| *index)
        .collect();
    let preferred: HashMap<i32, _> = boundary
        .iter()
        .filter_map(|(index, value)| value.preferred_stretch.map(|stretch| (*index, stretch)))
        .collect();
    let unbreakable: Vec<IntRange> = boundary
        .iter()
        .filter(|(_, value)| value.prevents_line_break)
        .map(|(index, _)| IntRange::new(*index, *index + 1))
        .collect();
    let mut auto_space_decisions = auto_space.decisions;
    auto_space_decisions.extend(verbatim_decisions);
    let cluster_roles: Vec<FontRole> =
        containing_items(natural, &annotation.cluster_ranges, |range| range.range)
            .into_iter()
            .map(|decision| {
                decision.map_or(FontRole::Unknown, |index| {
                    annotation.cluster_ranges[index].role
                })
            })
            .collect();
    let atoms: Vec<_> = natural
        .iter()
        .enumerate()
        .filter(|(index, _)| cluster_roles[*index] != FontRole::WesternText)
        .flat_map(|(_, cluster)| {
            punctuation_atoms(
                cluster,
                font_size,
                punctuation_atom_builder,
                shaped_glyphs
                    .get(&cluster.range)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
                annotation.clreq_profile.glue_placement,
                annotation.clreq_profile.punctuation_width,
            )
        })
        .collect();
    let mut adjustments = punctuation_spacing_compressor
        .compress(&atoms, font_size)
        .adjustments;
    adjustments.extend(
        punctuation_spacing_compressor
            .compress_cjk_closing_before_ascii_point_mark(&atoms, text, font_size)
            .adjustments,
    );
    let spacing_plan = PunctuationSpacingCompressionResult::new(adjustments);
    let mut ruby_spread = HashMap::new();
    if !annotation.pinyin_spans.is_empty() {
        let word_space = annotation.ruby_font_size * RUBY_MIN_GAP_EM_OF_RUBY;
        let mut left = Vec::with_capacity(natural.len());
        let mut position = 0.;
        for cluster in natural {
            left.push(position);
            position += cluster.advance
        }
        let mut measures: Vec<_> = annotation
            .pinyin_spans
            .iter()
            .filter_map(|ruby| {
                let (first, last) = cluster_index_range_for(natural, ruby.base_range)?;
                let Some(geometry) = annotation.ruby_font_geometry_by_span.get(ruby) else {
                    log::warn!("pinyin ruby span lacks measured geometry; skipping ruby spread");
                    return None;
                };
                Some((
                    first,
                    (left[first as usize] + left[last as usize] + natural[last as usize].advance)
                        / 2.,
                    geometry.width,
                ))
            })
            .collect();
        measures.sort_by_key(|entry| entry.0);
        let mut shift = 0.;
        let mut previous_right = f32::NEG_INFINITY;
        for (first, center_natural, width) in measures {
            let mut center = center_natural + shift;
            let needed = previous_right + word_space - (center - width / 2.);
            if needed > 0. && first > 0 {
                *ruby_spread.entry(first - 1).or_insert(0.) += needed;
                shift += needed;
                center += needed
            }
            previous_right = center + width / 2.;
        }
    }
    for ruby in input
        .ruby_spans
        .iter()
        .filter(|ruby| ruby.kind == RubyKind::Bopomofo)
    {
        if let Some((_, last)) = cluster_index_range_for(natural, ruby.base_range) {
            *ruby_spread.entry(last).or_insert(0.) += 0.5 * font_size
        }
    }
    let natural_attachments: Vec<_> = natural
        .iter()
        .map(|cluster| {
            annotation
                .style_lookup
                .inline_attachment_at(cluster.range.start())
        })
        .collect();
    let (punctuation_geometries, punctuation_budgets) =
        PunctuationGeometryLedger::build_base_state(natural, &atoms, &spacing_plan);
    ShapedPrep {
        east_asian_spacing_edges,
        auto_space_decisions,
        inline_box_advances: inline_box_result.advance_by_cluster,
        inline_box_decisions: inline_box_result.decisions,
        natural_clusters: inline_box_result.clusters,
        inline_object_by_cluster_index,
        uniform_inline_object_boundary_after_clusters: uniform,
        preferred_inline_object_boundary_after_clusters: preferred,
        inline_object_boundary_unbreakable_ranges: unbreakable,
        cluster_roles,
        punctuation_atoms: atoms,
        spacing_plan,
        punctuation_geometries,
        punctuation_budgets,
        ruby_and_bopomofo_spread: ruby_spread,
        natural_inline_attachments: natural_attachments,
        boundary_memo: cache_boundaries.then(|| Arc::new(once_cell::race::OnceBox::new())),
        base_groups: Default::default(),
        line_measurement_cache: cache_boundaries.then(|| Arc::new(once_cell::race::OnceBox::new())),
        shrink_opportunities_cache: cache_boundaries
            .then(|| Arc::new(once_cell::race::OnceBox::new())),
        metric_memo: cache_boundaries.then(|| Arc::new(once_cell::race::OnceBox::new())),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_shrink_opportunities(
    base_geometry: &PunctuationGeometryLedger,
    atom_class: &HashMap<TextRange, PunctuationClass>,
    natural: &[Cluster],
    shaped_prep: &ShapedPrep,
    separator_trims: &HashMap<i32, f32>,
    font_size: f32,
    adjustment: AdjustmentStylePolicy,
) -> Vec<ShrinkOpportunity> {
    let glue_caps = base_geometry.glue_capacities();
    let gap_ranges: HashSet<TextRange> = shaped_prep
        .auto_space_decisions
        .iter()
        .filter(|decision| decision.side == AutoSpaceSide::Gap)
        .map(|decision| decision.cluster_range)
        .collect();
    let mut shrink = Vec::new();
    for (index, cluster) in natural.iter().enumerate() {
        let index = index as i32;
        if let Some(capacity) = glue_caps.get(&index) {
            let class = atom_class.get(&cluster.range).copied();
            let tier = match class {
                Some(PunctuationClass::Interpunct | PunctuationClass::MiddleDot) => 3,
                Some(PunctuationClass::Opening | PunctuationClass::Closing) => 4,
                Some(PunctuationClass::PauseOrStop)
                    if cluster
                        .display_text
                        .chars()
                        .next()
                        .is_some_and(|character| INLINE_STOPS.contains(&character)) =>
                {
                    7
                }
                _ => 5,
            };
            let end_only = tier == 7 && !adjustment.allow_inline_stop_compression;
            if capacity.paired {
                let amount = 2. * capacity.leading.min(capacity.trailing);
                if amount > 0. {
                    shrink.push(ShrinkOpportunity::with_line_end_only(
                        index,
                        tier,
                        amount,
                        ShrinkChannel::LeadingAndTrailingGlue,
                        end_only,
                    ))
                }
            } else {
                if capacity.leading > 0. {
                    shrink.push(ShrinkOpportunity::with_line_end_only(
                        index,
                        tier,
                        capacity.leading,
                        ShrinkChannel::LeadingGlue,
                        end_only,
                    ))
                }
                if capacity.trailing > 0. {
                    shrink.push(ShrinkOpportunity::with_line_end_only(
                        index,
                        tier,
                        capacity.trailing,
                        ShrinkChannel::TrailingGlue,
                        end_only,
                    ))
                }
            }
        } else if !cluster.display_text.is_empty()
            && cluster
                .display_text
                .chars()
                .all(|character| character == ' ')
            && !separator_trims.contains_key(&index)
        {
            if gap_ranges.contains(&cluster.range) {
                let capacity = cluster.advance - SINO_WESTERN_GAP_MIN_EM * font_size;
                if adjustment.allow_sino_western_gap_adjustment && capacity > 0. {
                    shrink.push(ShrinkOpportunity::new(
                        index,
                        6,
                        capacity,
                        ShrinkChannel::RawAdvance,
                    ))
                }
            } else {
                let capacity = cluster.advance - WORD_SPACE_MIN_EM * font_size;
                if capacity > 0. {
                    shrink.push(ShrinkOpportunity::new(
                        index,
                        2,
                        capacity,
                        ShrinkChannel::RawAdvance,
                    ))
                }
            }
        }
    }
    for (index, object) in &shaped_prep.inline_object_by_cluster_index {
        if object.trailing_boundary.shrink_capacity > 0. {
            shrink.push(ShrinkOpportunity::new(
                *index,
                8,
                object.trailing_boundary.shrink_capacity,
                ShrinkChannel::RawAdvance,
            ))
        }
    }
    shrink
}

/// 组合当次禁则、行宽、分隔空白裁剪和收缩资源。
#[allow(clippy::too_many_arguments)]
fn finish_layout_prep(
    input: LayoutInput,
    annotation: &WidthIndependentParagraphAnnotation,
    rejected: &HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    shaping_stage: &ParagraphShapingStageResult,
    shaped_glyph_indexes: ShapedGlyphIndexes,
    shaped_prep: Arc<ShapedPrep>,
    bopomofo_shapes: Option<Arc<BopomofoShapeCache>>,
    measure: f32,
    measure_em: f32,
    grid_body_offset: f32,
    line_length_grid_decision: LineLengthGridDecisionInfo,
    resolved_kinsoku: super::super::clreq::clreq_profile::ResolvedKinsoku,
    kinsoku_rule: ClreqKinsokuRule,
    cluster_buffer: &mut Vec<Cluster>,
) -> ParagraphLayoutPrep {
    let font_size = input.text_style.font_size;
    let strict = resolved_kinsoku.level == crate::clreq::clreq_profile::KinsokuLevel::Strict;
    let slot = usize::from(strict);
    let base_groups = shaped_prep.base_groups[slot]
        .get_or_init(|| {
            use crate::core::east_asian_spacing::unicode_east_asian_spacing;
            use crate::linebreak::{line_break::LineBreakAnalyzer, uax14::Uax14LineBreakAnalyzer};
            let points = annotation.source_breaks[slot].get_or_init(|| {
                let chinese = unicode_east_asian_spacing::is_chinese_language_context(
                    &input.text_style.locale,
                );
                alloc::boxed::Box::new(
                    Uax14LineBreakAnalyzer { chinese, strict }.analyze(&annotation.text),
                )
            });
            alloc::boxed::Box::new(super::line_break_planning_stage::project_source_breaks(
                points,
                &shaped_prep,
                shaping_stage,
                &annotation.white_space_units,
                input.paragraph_style.white_space,
                &annotation.text,
                &annotation.quote_pairs,
            ))
        })
        .clone();
    let natural = &shaped_prep.natural_clusters;
    let cluster_roles = &shaped_prep.cluster_roles;
    let mut attached_marks = if input.inline_objects.is_empty() {
        Vec::new()
    } else {
        inline_object_attached_marks(
            natural,
            cluster_roles,
            resolved_kinsoku.level,
            &kinsoku_rule,
        )
    };
    if matches!(
        input.paragraph_style.white_space,
        super::super::core::text_model::WhiteSpaceMode::Preserve
            | super::super::core::text_model::WhiteSpaceMode::BreakSpaces
    ) {
        attached_marks.retain(|attachment| attachment.separator_cluster_indices.is_empty());
    }
    let separator_trims: HashMap<i32, f32> = attached_marks
        .iter()
        .flat_map(|attachment| {
            attachment
                .separator_cluster_indices
                .iter()
                .map(|index| (*index, natural[*index as usize].advance))
        })
        .collect();
    let attachment_no_stretch: HashSet<i32> = attached_marks
        .iter()
        .flat_map(|attachment| attachment.object_cluster_index..attachment.mark_cluster_index)
        .collect();
    #[cfg(feature = "debug-info")]
    let attachment_decisions: Vec<_> = attached_marks
        .iter()
        .filter(|attachment| !attachment.separator_cluster_indices.is_empty())
        .map(|attachment| {
            let first = &natural[attachment.separator_cluster_indices[0] as usize];
            let last = &natural[*attachment.separator_cluster_indices.last().unwrap() as usize];
            let mark = &natural[attachment.mark_cluster_index as usize];
            InlineObjectPunctuationAttachmentDecisionInfo::new(
                natural[attachment.object_cluster_index as usize].range,
                TextRange::new(first.range.start(), last.range.end()),
                mark.range,
                mark.text.clone(),
                TextRange::new(
                    natural[attachment.object_cluster_index as usize]
                        .range
                        .start(),
                    mark.range.end(),
                ),
                attachment
                    .separator_cluster_indices
                    .iter()
                    .map(|index| natural[*index as usize].advance)
                    .sum(),
            )
        })
        .collect();
    let mandatory: HashSet<i32> = natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| is_mandatory_break_cluster(cluster))
        .map(|(index, _)| index as i32)
        .collect();
    let zero_width: HashSet<i32> = natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| is_zero_width_soft_break_cluster(cluster))
        .map(|(index, _)| index as i32)
        .collect();
    #[cfg(feature = "debug-info")]
    let mandatory_decisions = natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| is_mandatory_break_cluster(cluster))
        .map(|(index, cluster)| MandatoryBreakDecisionInfo {
            range: cluster.range,
            source_text: cluster.text.clone(),
            break_after_cluster_index: index as i32,
            reason: "MandatoryBreakNoShape",
        })
        .collect();
    #[cfg(feature = "debug-info")]
    let zero_decisions = natural
        .iter()
        .enumerate()
        .filter(|(_, cluster)| is_zero_width_soft_break_cluster(cluster))
        .map(|(index, cluster)| {
            ZeroWidthBreakDecisionInfo::new(cluster.range, cluster.text.clone(), index as i32)
        })
        .collect();
    let mut punctuation_base = PunctuationGeometryLedger::from_shaped_prep(shaped_prep.clone());
    punctuation_base.apply_inline_box_advances(&shaped_prep.inline_box_advances);
    punctuation_base.apply_ruby_spread(&shaped_prep.ruby_and_bopomofo_spread);
    punctuation_base.apply_raw_edge_trims(&separator_trims);
    let attached_punctuation_boundary = punctuation_base
        .into_attached_inline_punctuation_boundaries(
            &shaped_prep.natural_inline_attachments,
            &shaped_prep.punctuation_atoms,
            font_size,
        );
    let base_geometry = attached_punctuation_boundary.geometry.clone();
    let trailing_glue = attached_punctuation_boundary
        .trailing_glue_by_cluster
        .clone();
    let mut clusters = core::mem::take(cluster_buffer);
    base_geometry.resolve_clusters_into(&mut clusters);
    let atom_class: HashMap<TextRange, PunctuationClass> =
        first_contained_item(natural, &shaped_prep.punctuation_atoms, |atom| atom.range)
            .into_iter()
            .enumerate()
            .filter_map(|(index, atom)| {
                atom.map(|atom| {
                    (
                        natural[index].range,
                        shaped_prep.punctuation_atoms[atom].punctuation_class,
                    )
                })
            })
            .collect();
    let adjustment = annotation.clreq_profile.adjustment;
    let build_shrink = || {
        build_shrink_opportunities(
            &base_geometry,
            &atom_class,
            natural,
            &shaped_prep,
            &separator_trims,
            font_size,
            adjustment,
        )
    };
    let shrink = if attached_marks.is_empty()
        && let Some(cache) = &shaped_prep.shrink_opportunities_cache
    {
        cache.get_or_init(|| Box::new(build_shrink())).clone()
    } else {
        build_shrink()
    };
    ParagraphLayoutPrep {
        white_space_units: annotation.white_space_units.clone(),
        input,
        rejected_technical_tiers_by_span: rejected.clone(),
        text: annotation.text.clone(),
        font_size,
        style_lookup: annotation.style_lookup.clone(),
        style_at: annotation.style_at.clone(),
        font_size_at: annotation.font_size_at.clone(),
        bopomofo_font_weight_at: annotation.bopomofo_font_weight_at.clone(),
        ruby_font_size: annotation.ruby_font_size,
        ruby_stack_gap: annotation.ruby_stack_gap,
        ruby_font_weight: annotation.ruby_font_weight,
        pinyin_spans: annotation.pinyin_spans.clone(),
        clreq_profile: annotation.clreq_profile.clone(),
        punctuation_glyph_substitutor: annotation.punctuation_glyph_substitutor,
        measure,
        measure_em,
        grid_body_offset,
        line_length_grid_decision,
        quote_pairs: annotation.quote_pairs.clone(),
        #[cfg(feature = "debug-info")]
        role_override_infos: annotation.role_override_infos.clone(),
        font_resolutions: shaping_stage.segment_font_resolutions.clone(),
        sorted_font_resolutions: shaping_stage.sorted_font_resolutions.clone(),
        sorted_font_resolutions_source: Arc::as_ptr(&shaping_stage.segment_font_resolutions)
            as usize,
        #[cfg(feature = "debug-info")]
        break_opportunity_decisions: base_groups.decisions.clone(),
        base_groups,
        hyphen_offsets: shaping_stage.hyphen_offsets.clone(),
        hyphen_advance: shaping_stage.hyphen_advance,
        hyphen_glyphs: shaping_stage.hyphen_glyphs.clone(),
        #[cfg(feature = "debug-info")]
        substitution_rollbacks: shaping_stage.substitution_rollbacks.clone(),
        #[cfg(feature = "debug-info")]
        substitutions: shaping_stage.substitutions.clone(),
        emergency_tracking_eligibility_decisions: shaping_stage
            .emergency_tracking_eligibility_decisions
            .clone(),
        progressive_break_offsets: shaping_stage.progressive_break_offsets.clone(),
        shaped_glyphs_by_cluster_range: shaped_glyph_indexes.glyphs,
        open_type_features_by_cluster_range: shaped_glyph_indexes.features,
        #[cfg(feature = "debug-info")]
        shaping_decisions: shaping_stage
            .shaping_results
            .iter()
            .flat_map(|result| result.decisions.iter().cloned())
            .collect(),
        resolved_kinsoku,
        kinsoku_rule,
        inline_object_attached_marks: attached_marks,
        inline_object_separator_space_trims: separator_trims,
        inline_object_attachment_no_stretch_boundaries: attachment_no_stretch,
        #[cfg(feature = "debug-info")]
        inline_object_punctuation_attachment_decisions: attachment_decisions,
        mandatory_break_clusters: mandatory,
        zero_width_break_clusters: zero_width,
        #[cfg(feature = "debug-info")]
        mandatory_break_decisions: mandatory_decisions,
        #[cfg(feature = "debug-info")]
        zero_width_break_decisions: zero_decisions,
        ruby_font_geometry_by_span: annotation.ruby_font_geometry_by_span.clone(),
        bopomofo_shapes,
        attached_punctuation_boundary,
        base_geometry,
        attached_punctuation_trailing_glue_by_cluster: trailing_glue,
        clusters,
        adjustment_style: adjustment,
        atom_class_by_range: atom_class,
        shrink_opportunities: shrink,
        shaped_prep,
    }
}

#[test]
fn glyph_index_preserves_interleaved_cluster_order() {
    use crate::core::font_face::FontFaceId;
    use crate::core::geometry::text_range;
    use crate::core::layout_model::GlyphRun;
    use alloc::vec;

    let a = text_range(0, 1);
    let b = text_range(1, 2);
    let run = GlyphRun::new(
        text_range(0, 2),
        FontFaceId::new("test".into(), 0, Default::default()),
        vec![
            Glyph::builder(1, a, 1.0).build(),
            Glyph::builder(2, b, 1.0).build(),
            Glyph::builder(3, a, 0.0).build(),
        ],
        2.0,
    );
    let index = build_shaped_glyph_indexes(&[Arc::new(ShapingResult::new(vec![], vec![run]))]);
    let ids = |range| {
        index.glyphs[&range]
            .iter()
            .map(|g| g.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(a), [1, 3]);
    assert_eq!(ids(b), [2]);
}
const RUBY_FONT_EM: f32 = 0.5;
const RUBY_FONT_WEIGHT_BOOST: i32 = 100;
const BOPOMOFO_FONT_WEIGHT_BOOST: i32 = 300;
const RUBY_STACK_GAP_EM: f32 = 0.;
const RUBY_MIN_GAP_EM_OF_RUBY: f32 = 0.25;
const WORD_SPACE_MIN_EM: f32 = 0.25;
const SINO_WESTERN_GAP_MIN_EM: f32 = 0.125;
const INLINE_STOPS: [char; 4] = ['。', '！', '？', '．'];
