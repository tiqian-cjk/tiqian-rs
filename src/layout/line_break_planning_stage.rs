// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/LineBreakPlanningStage.kt

use crate::common::{Arc, HashMap, HashSet};
use alloc::{boxed::Box, string::String, vec::Vec};

use super::super::clreq::clreq_profile::{
    AdjustmentStylePolicy, ClreqProfile, ClreqPunctuationGlyphSubstitutor, PunctuationClass,
    ResolvedKinsoku,
};
use super::super::clreq::number_symbol_cohesion::number_symbol_cohesion;
use super::super::core::east_asian_spacing::EastAsianSpacingEdges;
use super::super::core::geometry::{ScalarOffset, TextRange};
use super::super::core::int_range::IntRange;
use super::super::core::layout_model::{
    AutoSpaceDecisionInfo, Cluster, EmergencyTrackingEligibilityDecisionInfo,
    EmergencyTrackingReason, FirstLineIndentSource, Glyph, InlineBoxDecisionInfo,
    LineSpacingReason,
};
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::{
    BreakOpportunityDecisionInfo, MandatoryBreakDecisionInfo, RoleOverrideInfo,
    ShapingDecisionInfo, ZeroWidthBreakDecisionInfo,
};
use super::super::core::text::Text;
use super::super::core::text_model::{
    DecorationKind, InlineAttachment, InlineObjectPreferredStretch, InlineObjectSpan, LayoutInput,
    LineBreakPolicy, RubySpan, TextStyle,
};
use super::super::core::units::Ic;
use super::super::font::font_metrics::{
    FontMetricsNormalizationInput, FontMetricsNormalizer, FontMetricsRequest,
};
use super::super::font::font_policy::FontRole;
use super::super::shaping::font_backend::{FontBackend, FontResolution};
use super::annotation_geometry_stage::{BopomofoShapeCache, RubyFontGeometry};
use super::kinsoku_rule::ClreqKinsokuRule;
use super::kinsoku_rule::KinsokuRule;
use super::line_breaker::{LineBreaker, LineBreakerConfig};
use super::line_geometry_stage::{ClusterMetricDecision, ResolvedLineMetrics, line_metrics};
use super::progressive_break_decisions::{
    ProgressiveBreakOpportunity, ProgressiveBreakTier, ShrinkOpportunity, UnbreakableRanges,
};
use super::punctuation_geometry_ledger::{
    AttachedInlinePunctuationBoundaryResult, GlueBudget, PunctuationClusterGeometry,
    PunctuationGeometryLedger,
};
use super::punctuation_geometry_stage::{
    ContextualKinsoku, InlineObjectAttachedMark, attached_ascii_point_mark_kinsoku,
    inline_object_attached_kinsoku, is_east_asian_spacing_boundary_at,
};
use super::punctuation_model::{PunctuationAtom, PunctuationSpacingCompressionResult};
use super::quote_pair_analyzer::QuotePair;
use super::unicode_punctuation_boundary_resolver::{
    AttachedInlineInterCharBoundaries, UnicodePunctuationBoundaries,
    resolve_attached_inline_inter_char_boundaries, resolve_attached_inline_virtual_boundaries,
    resolve_western_bracket_cjk_inter_char_boundaries, resolve_with_source_breaks,
};
use super::width_independent_annotation_cache::{StyleLookup, containing_items};

/// cluster preparation 产生、line planning 与 finish stage 原样消费的 paragraph 级共享状态。
pub struct ParagraphLayoutPrep {
    pub white_space_units: HashMap<TextRange, super::white_space::WhiteSpaceUnit>,
    pub input: LayoutInput,
    pub rejected_technical_tiers_by_span: HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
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
    pub measure: f32,
    pub measure_em: f32,
    pub grid_body_offset: f32,
    pub line_length_grid_decision: super::super::core::layout_model::LineLengthGridDecisionInfo,
    pub quote_pairs: Vec<QuotePair>,
    #[cfg(feature = "debug-info")]
    pub role_override_infos: Vec<RoleOverrideInfo>,
    pub font_resolutions: Arc<HashMap<TextRange, FontResolution>>,
    /// 按 `(range.start(), range.end())` 预排好序的字体解析表。
    pub(crate) sorted_font_resolutions: Arc<Vec<FontResolution>>,
    /// 对应 `sorted_font_resolutions` 的源 `font_resolutions` 指针，用于检测外部替换。
    pub(crate) sorted_font_resolutions_source: usize,
    pub hyphen_offsets: HashSet<ScalarOffset>,
    pub(crate) base_groups: Arc<BaseBoundaryPlan>,
    pub hyphen_advance: f32,
    pub hyphen_glyphs: Vec<Glyph>,
    #[cfg(feature = "debug-info")]
    pub substitution_rollbacks: HashMap<TextRange, String>,
    /// shaping 实际采用的显示替换，供 debug 汇编复用。
    #[cfg(feature = "debug-info")]
    pub substitutions:
        HashMap<TextRange, super::super::clreq::clreq_profile::CjkPunctuationGlyphSubstitution>,
    #[cfg(feature = "debug-info")]
    pub break_opportunity_decisions: Arc<Vec<BreakOpportunityDecisionInfo>>,
    pub emergency_tracking_eligibility_decisions: Vec<EmergencyTrackingEligibilityDecisionInfo>,
    pub progressive_break_offsets: HashMap<ScalarOffset, ProgressiveBreakOpportunity>,
    pub shaped_glyphs_by_cluster_range: Arc<HashMap<TextRange, Vec<Glyph>>>,
    pub open_type_features_by_cluster_range: Arc<HashMap<TextRange, Vec<String>>>,
    #[cfg(feature = "debug-info")]
    pub shaping_decisions: Vec<ShapingDecisionInfo>,
    pub resolved_kinsoku: ResolvedKinsoku,
    pub kinsoku_rule: ClreqKinsokuRule,
    pub inline_object_attached_marks: Vec<InlineObjectAttachedMark>,
    pub inline_object_separator_space_trims: HashMap<i32, f32>,
    pub inline_object_attachment_no_stretch_boundaries: HashSet<i32>,
    #[cfg(feature = "debug-info")]
    pub inline_object_punctuation_attachment_decisions:
        Vec<super::super::core::layout_model::InlineObjectPunctuationAttachmentDecisionInfo>,
    pub mandatory_break_clusters: HashSet<i32>,
    pub zero_width_break_clusters: HashSet<i32>,
    #[cfg(feature = "debug-info")]
    pub mandatory_break_decisions: Vec<MandatoryBreakDecisionInfo>,
    #[cfg(feature = "debug-info")]
    pub zero_width_break_decisions: Vec<ZeroWidthBreakDecisionInfo>,
    pub ruby_font_geometry_by_span: HashMap<RubySpan, RubyFontGeometry>,
    pub(crate) bopomofo_shapes: Option<Arc<BopomofoShapeCache>>,
    pub attached_punctuation_boundary: AttachedInlinePunctuationBoundaryResult,
    pub base_geometry: PunctuationGeometryLedger,
    pub attached_punctuation_trailing_glue_by_cluster: HashMap<i32, f32>,
    pub clusters: Vec<Cluster>,
    pub adjustment_style: AdjustmentStylePolicy,
    pub atom_class_by_range: HashMap<TextRange, PunctuationClass>,
    pub shrink_opportunities: Vec<ShrinkOpportunity>,
    pub(crate) shaped_prep: Arc<ShapedPrep>,
}

/// 从塑造结果派生，不读取当前行宽或禁则档。
type MetricMemo = Option<Arc<once_cell::race::OnceBox<Arc<Vec<Option<usize>>>>>>;
type LineMeasurementCache =
    Option<Arc<once_cell::race::OnceBox<Arc<super::line_measurement::LineMeasurement>>>>;

#[derive(Clone)]
pub struct ShapedPrep {
    pub east_asian_spacing_edges: Vec<EastAsianSpacingEdges>,
    pub auto_space_decisions: Vec<AutoSpaceDecisionInfo>,
    pub inline_box_advances: HashMap<i32, f32>,
    pub inline_box_decisions: Vec<InlineBoxDecisionInfo>,
    pub natural_clusters: Vec<Cluster>,
    pub inline_object_by_cluster_index: HashMap<i32, InlineObjectSpan>,
    pub uniform_inline_object_boundary_after_clusters: HashSet<i32>,
    pub preferred_inline_object_boundary_after_clusters: HashMap<i32, InlineObjectPreferredStretch>,
    pub inline_object_boundary_unbreakable_ranges: Vec<IntRange>,
    pub cluster_roles: Vec<FontRole>,
    pub punctuation_atoms: Vec<PunctuationAtom>,
    pub spacing_plan: PunctuationSpacingCompressionResult,
    /// 与行宽无关的标点几何表缓存，供 `PunctuationGeometryLedger` 直接共享。
    pub(crate) punctuation_geometries: Arc<HashMap<i32, PunctuationClusterGeometry>>,
    /// 经标点压缩后的初始胶水预算缓存。
    pub(crate) punctuation_budgets: Arc<HashMap<i32, GlueBudget>>,
    pub ruby_and_bopomofo_spread: HashMap<i32, f32>,
    pub natural_inline_attachments: Vec<InlineAttachment>,
    pub(crate) base_groups: [Arc<once_cell::race::OnceBox<Arc<BaseBoundaryPlan>>>; 2],
    pub(crate) boundary_memo: Option<Arc<once_cell::race::OnceBox<PlanningBoundaryData>>>,
    /// 缓存宽度无关的按簇度量决策索引映射（仅依赖自然簇与字体解析 range）。
    pub(crate) metric_memo: MetricMemo,
    /// 缓存在无行内对象挂接时与行宽无关的 `LineMeasurement`。
    pub(crate) line_measurement_cache: LineMeasurementCache,
    /// 缓存在无 attached 行内标点时与行宽无关的 `ShrinkOpportunity` 列表。
    pub(crate) shrink_opportunities_cache:
        Option<Arc<once_cell::race::OnceBox<Vec<ShrinkOpportunity>>>>,
}

pub(crate) struct BaseBoundaryPlan {
    /// 原文规则禁止、仅因超长片段紧急拆分而开放的边界，按右侧簇序号递增。
    pub(crate) emergency_only: Vec<i32>,
    groups: Arc<super::progressive_break_decisions::BaseGroups>,
    punctuation: UnicodePunctuationBoundaries,
    #[cfg(feature = "debug-info")]
    pub(crate) decisions: Arc<Vec<BreakOpportunityDecisionInfo>>,
}

/// 将原文断点映射到自然簇，按顺序合并共享簇的禁断区间。
pub(crate) fn project_source_breaks(
    points: &[crate::linebreak::line_break::BreakOpportunity],
    shaped: &ShapedPrep,
    shaping: &super::paragraph_shaping_stage::ParagraphShapingStageResult,
    spaces: &HashMap<TextRange, super::white_space::WhiteSpaceUnit>,
    mode: crate::core::text_model::WhiteSpaceMode,
    text: &Text,
    quotes: &[QuotePair],
) -> Arc<BaseBoundaryPlan> {
    use super::paragraph_shaping_stage::{
        is_mandatory_break_cluster, is_zero_width_soft_break_cluster,
    };
    use crate::core::text_model::WhiteSpaceMode;
    use crate::linebreak::line_break::{BreakConstraint::*, BreakKind};
    let mut groups = super::progressive_break_decisions::BaseGroups::default();
    let mut emergency_only = Vec::new();
    #[cfg(feature = "debug-info")]
    let mut decisions = shaping.break_opportunity_decisions.clone();
    for (left, pair) in shaped.natural_clusters.windows(2).enumerate() {
        let offset = pair[1].range.start();
        let Some(point) = points.get((offset.value() - 1) as usize) else {
            continue;
        };
        let authored =
            is_mandatory_break_cluster(&pair[0]) || is_zero_width_soft_break_cluster(&pair[0]);
        let segment = shaping.segment_breaks.get(&offset);
        let explicit = segment.is_some()
            || shaping.hyphen_offsets.contains(&offset)
            || shaping.progressive_break_offsets.contains_key(&offset);
        let punctuation = |i| shaped.cluster_roles.get(i) == Some(&FontRole::CjkPunctuation);
        let tailored = match point.constraint {
            BeforeClosing | BeforeInfix | BeforePunctuation | BeforeQuote => punctuation(left + 1),
            AfterOpening | AfterQuote => punctuation(left),
            BetweenQuotes => punctuation(left) || punctuation(left + 1),
            _ => false,
        };
        // 保留逐空格换行，并让折叠后的换行符与制表符遵循有效空格的行为。
        let space = spaces.contains_key(&pair[0].range)
            && (mode == WhiteSpaceMode::BreakSpaces || point.constraint == BeforeSpace);
        let restricted = point.kind == BreakKind::Forbidden && !authored && !tailored && !space;
        if restricted && segment == Some(&super::paragraph_shaping_stage::SegmentBreak::Emergency) {
            emergency_only.push(left as i32 + 1);
        }
        let blocked = restricted && !explicit;
        #[cfg(feature = "debug-info")]
        {
            let source = if authored {
                "Authored"
            } else if explicit {
                "SegmentBreak"
            } else if tailored {
                "CLREQ"
            } else if space {
                "WhiteSpace"
            } else if blocked {
                "Forbidden"
            } else if point.kind == BreakKind::Required {
                "Required"
            } else {
                "Allowed"
            };
            decisions.push(BreakOpportunityDecisionInfo {
                range: pair[0].range,
                source_text: pair[0].text.clone(),
                break_offsets: if blocked {
                    Vec::new()
                } else {
                    alloc::vec![offset]
                },
                reason: alloc::format!("Uax14BaseBoundary:{}", point.reason).into(),
                boundary_source: Some(source),
                tier: None,
            });
        }
        let index = left as i32;
        if is_mandatory_break_cluster(&pair[1]) {
            groups.before_mandatory.insert(index + 1);
        }
        if !blocked {
            continue;
        }
        if point.constraint == BeforeSpace {
            groups.before_spaces.insert(index + 1);
        }
        if let Some(last) = groups.ranges.last_mut()
            && last.last() == index
        {
            *last = IntRange::new(last.first(), index + 1);
        } else {
            groups.ranges.push(IntRange::new(index, index + 1));
        }
    }
    Arc::new(BaseBoundaryPlan {
        emergency_only,
        groups: Arc::new(groups),
        punctuation: resolve_with_source_breaks(
            text,
            &shaped.natural_clusters,
            &shaped.cluster_roles,
            quotes,
            points,
        ),
        #[cfg(feature = "debug-info")]
        decisions: Arc::new(decisions),
    })
}

pub(crate) struct PlanningBoundaryData {
    attached: AttachedInlineInterCharBoundaries,
    attached_forbidden: HashSet<i32>,
    hyphen: HashSet<i32>,
    progressive_offsets: HashMap<i32, ProgressiveBreakOpportunity>,
    number_ranges: Vec<IntRange>,
    pause_stop_hangable: HashSet<i32>,
    no_stretch_boundary_clusters: HashSet<i32>,
    base_no_stretch_after_clusters: HashSet<i32>,
    base_cjk_inter_char_boundaries: HashSet<i32>,
    base_sino_western_boundaries: HashSet<i32>,
    attached_inline_unbreakable_ranges: Vec<IntRange>,
}

impl ParagraphLayoutPrep {
    /// 按 `(range.start(), range.end())` 有序遍历 `font_resolutions`。
    /// 未被外部替换时直接复用 shaping 阶段预排好序的切片，零分配、零排序。
    pub(crate) fn for_each_sorted_font_resolution(&self, mut visit: impl FnMut(&FontResolution)) {
        if Arc::as_ptr(&self.font_resolutions) as usize == self.sorted_font_resolutions_source {
            for resolution in self.sorted_font_resolutions.iter() {
                visit(resolution);
            }
        } else {
            let mut resolutions: Vec<_> = self.font_resolutions.values().collect();
            resolutions
                .sort_by_key(|resolution| (resolution.range.start(), resolution.range.end()));
            for resolution in resolutions {
                visit(resolution);
            }
        }
    }
}

impl core::ops::Deref for ParagraphLayoutPrep {
    type Target = ShapedPrep;

    fn deref(&self) -> &Self::Target {
        &self.shaped_prep
    }
}

impl core::ops::DerefMut for ParagraphLayoutPrep {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let shaped = Arc::make_mut(&mut self.shaped_prep);
        shaped.boundary_memo = None;
        shaped.metric_memo = None;
        shaped
    }
}

fn paragraph_boundary_data(prep: &ParagraphLayoutPrep) -> PlanningBoundaryData {
    let western_bracket = resolve_western_bracket_cjk_inter_char_boundaries(
        &prep.text,
        &prep.natural_clusters,
        &prep.cluster_roles,
    );
    let attached = resolve_attached_inline_inter_char_boundaries(
        &prep.text,
        &prep.natural_clusters,
        &prep.cluster_roles,
        &prep.east_asian_spacing_edges,
        &western_bracket,
        &prep.natural_inline_attachments,
    );
    let attached_forbidden = prep
        .natural_inline_attachments
        .iter()
        .enumerate()
        .filter_map(|(index, attachment)| {
            (*attachment == InlineAttachment::Previous).then_some(index as i32)
        })
        .collect();
    let hyphen = if prep.hyphen_offsets.is_empty() {
        HashSet::new()
    } else {
        prep.natural_clusters
            .iter()
            .enumerate()
            .filter_map(|(index, cluster)| {
                prep.hyphen_offsets
                    .contains(&cluster.range.start())
                    .then_some(index as i32)
            })
            .collect()
    };
    let cluster_index_by_source_start: HashMap<_, _> = prep
        .natural_clusters
        .iter()
        .enumerate()
        .map(|(index, cluster)| (cluster.range.start(), index as i32))
        .collect();
    let progressive_offsets = prep
        .progressive_break_offsets
        .iter()
        .filter_map(|(offset, opportunity)| {
            cluster_index_by_source_start
                .get(offset)
                .map(|index| (*index, *opportunity))
        })
        .collect();
    let ranges: Vec<_> = prep
        .input
        .content
        .line_break_spans
        .iter()
        .filter(|span| span.policy == LineBreakPolicy::ProgressiveTechnical)
        .map(|span| span.range)
        .collect();
    let overlap = IntervalOverlapIndex::new(ranges);
    let number_ranges: Vec<IntRange> = number_symbol_cohesion::unbreakable_ranges(&prep.text)
        .into_iter()
        .filter(|range| !overlap.overlaps(range.start(), range.end()))
        .filter_map(|range| cluster_index_range_for_source_range(&prep.natural_clusters, range))
        .collect();
    let pause_stop_hangable: HashSet<i32> = prep
        .natural_clusters
        .iter()
        .enumerate()
        .filter_map(|(index, cluster)| {
            (cluster.display_text.chars().count() == 1
                && cluster
                    .display_text
                    .chars()
                    .next()
                    .is_some_and(|character| HANGABLE_PUNCTUATION.contains(&character)))
            .then_some(index as i32)
        })
        .collect();
    let no_stretch_boundary_clusters: HashSet<i32> = prep
        .natural_clusters
        .iter()
        .enumerate()
        .filter_map(|(index, cluster)| {
            matches!(
                prep.atom_class_by_range.get(&cluster.range),
                Some(
                    PunctuationClass::Connector
                        | PunctuationClass::Solidus
                        | PunctuationClass::Dash
                        | PunctuationClass::Ellipsis
                )
            )
            .then_some(index as i32)
        })
        .collect();
    let base_no_stretch_after_clusters: HashSet<i32> = number_ranges
        .iter()
        .flat_map(|range| range.first()..range.last())
        .collect();
    let mut base_cjk_inter_char_boundaries: HashSet<i32> = (1..prep.natural_clusters.len())
        .filter_map(|right| {
            (!attached
                .suppressed_physical_boundary_after_clusters
                .contains(&(right as i32 - 1))
                && !base_no_stretch_after_clusters.contains(&(right as i32 - 1))
                && prep.cluster_roles.get(right - 1) == Some(&FontRole::CjkText)
                && prep.cluster_roles.get(right) == Some(&FontRole::CjkText))
            .then_some(right as i32)
        })
        .collect();
    base_cjk_inter_char_boundaries.extend(
        attached
            .ordinary_western_boundary_after_clusters
            .iter()
            .map(|left| left + 1),
    );
    base_cjk_inter_char_boundaries.extend(
        attached
            .virtual_boundary_after_clusters
            .keys()
            .map(|left| left + 1),
    );
    let mut base_sino_western_boundaries: HashSet<i32> = (1..prep.natural_clusters.len())
        .filter_map(|right| {
            (!attached
                .suppressed_physical_boundary_after_clusters
                .contains(&(right as i32 - 1))
                && !base_no_stretch_after_clusters.contains(&(right as i32 - 1))
                && is_east_asian_spacing_boundary_at(
                    right,
                    &prep.natural_clusters,
                    &prep.east_asian_spacing_edges,
                ))
            .then_some(right as i32)
        })
        .collect();
    base_sino_western_boundaries.extend(
        attached
            .virtual_sino_western_boundary_after_clusters
            .iter()
            .map(|left| left + 1),
    );
    let attached_inline_unbreakable_ranges: Vec<IntRange> =
        resolve_attached_inline_virtual_boundaries(&prep.natural_inline_attachments)
            .into_iter()
            .map(|boundary| {
                IntRange::new(
                    boundary.previous_cluster_index,
                    boundary.attached_cluster_range.1,
                )
            })
            .collect();
    PlanningBoundaryData {
        attached,
        attached_forbidden,
        hyphen,
        progressive_offsets,
        number_ranges,
        pause_stop_hangable,
        no_stretch_boundary_clusters,
        base_no_stretch_after_clusters,
        base_cjk_inter_char_boundaries,
        base_sino_western_boundaries,
        attached_inline_unbreakable_ranges,
    }
}

#[derive(Clone, Debug)]
pub struct LineBreakPlanningStageResult {
    pub metric_decisions: Arc<Vec<ClusterMetricDecision>>,
    /// 按自然簇顺序指向本次布局的度量决策。
    pub metric_decision_index_by_cluster: Arc<Vec<Option<usize>>>,
    pub base_ascent: f32,
    pub base_descent: f32,
    pub base_box_descent: f32,
    pub base_face_height: f32,
    pub existing_interline_space: f32,
    pub ruby_extent: f32,
    pub base_line_metrics: ResolvedLineMetrics,
    pub line_spacing_decision: Option<super::super::core::layout_model::LineSpacingDecisionInfo>,
    pub block_indent: f32,
    pub first_line_indent: f32,
    pub first_line_indent_decision: super::super::core::layout_model::FirstLineIndentDecisionInfo,
    pub kinsoku_decision: super::super::core::layout_model::KinsokuDecisionInfo,
    pub ascii_point_mark_kinsoku: ContextualKinsoku,
    pub inline_object_kinsoku: ContextualKinsoku,
    pub unicode_punctuation_boundaries: UnicodePunctuationBoundaries,
    pub western_bracket_cjk_inter_char_boundary_after_clusters: HashSet<i32>,
    pub attached_inline_physical_boundary_after_clusters: HashSet<i32>,
    pub attached_inline_virtual_boundary_after_clusters: HashMap<i32, i32>,
    pub attached_inline_virtual_sino_western_boundary_after_clusters: HashSet<i32>,
    pub no_stretch_boundary_clusters: HashSet<i32>,
    pub no_stretch_boundary_after_clusters: HashSet<i32>,
    pub technical_boundary_after_clusters: HashMap<i32, ProgressiveBreakTier>,
    pub emergency_tracking_boundary_after_clusters: HashMap<i32, EmergencyTrackingReason>,
    pub progressive_break_opportunities: HashMap<i32, ProgressiveBreakOpportunity>,
    pub line_solution: super::line_optimization::LineSolution,
    /// 仅启用省略时保留候选边界判定所需的原始配置，供 P3 行调整复用。
    pub(crate) ellipsis_config: Option<LineBreakerConfig>,
}

pub struct LineBreakPlanningRequest<'a> {
    pub prep: &'a ParagraphLayoutPrep,
    pub font_backend: &'a dyn FontBackend,
    pub font_metrics_normalizer: &'a dyn FontMetricsNormalizer,
    pub justifier: &'a super::justifier::Justifier,
    pub line_breaker: &'a dyn LineBreaker,
}

impl<'a> LineBreakPlanningRequest<'a> {
    pub fn new(
        prep: &'a ParagraphLayoutPrep,
        font_backend: &'a dyn FontBackend,
        font_metrics_normalizer: &'a dyn FontMetricsNormalizer,
        justifier: &'a super::justifier::Justifier,
        line_breaker: &'a dyn LineBreaker,
    ) -> Self {
        Self {
            prep,
            font_backend,
            font_metrics_normalizer,
            justifier,
            line_breaker,
        }
    }
}

#[derive(Default)]
pub(crate) struct LinePlanningScratch {
    hangable_clusters: HashSet<i32>,
    extendable_hang_ranges: Vec<IntRange>,
    forbidden_line_start_clusters: HashSet<i32>,
    forbidden_line_end_clusters: HashSet<i32>,
    hyphen_break_clusters: HashSet<i32>,
    cjk_inter_char_boundaries: HashSet<i32>,
    sino_western_boundaries: HashSet<i32>,
    shrink_opportunities: Vec<ShrinkOpportunity>,
}

impl LinePlanningScratch {
    pub(crate) fn recycle(&mut self, config: LineBreakerConfig) {
        self.shrink_opportunities = config.shrink_opportunities;
        self.hangable_clusters = config.hangable_clusters;
        self.extendable_hang_ranges = config.extendable_hang_ranges;
        self.forbidden_line_start_clusters =
            config.forbidden_line_start_clusters.unwrap_or_default();
        self.forbidden_line_end_clusters = config.forbidden_line_end_clusters;
        self.hyphen_break_clusters = config.hyphen_break_clusters;
        self.cjk_inter_char_boundaries = config.cjk_inter_char_boundaries;
        self.sino_western_boundaries = config.sino_western_boundaries;
    }
}

pub fn plan_paragraph_lines(request: LineBreakPlanningRequest<'_>) -> LineBreakPlanningStageResult {
    let mut scratch = LinePlanningScratch::default();
    plan_paragraph_lines_with_scratch(request, &mut scratch)
}

pub(crate) fn plan_paragraph_lines_with_scratch(
    request: LineBreakPlanningRequest<'_>,
    scratch: &mut LinePlanningScratch,
) -> LineBreakPlanningStageResult {
    let prep = request.prep;
    let uncached_boundary_data;
    let boundary_data = if let Some(memo) = &prep.shaped_prep.boundary_memo {
        memo.get_or_init(|| alloc::boxed::Box::new(paragraph_boundary_data(prep)))
    } else {
        uncached_boundary_data = paragraph_boundary_data(prep);
        &uncached_boundary_data
    };
    // 单次布局内按 (face, font_size, role) 去重查询 metrics，既保持每次 relayout 刷新
    // font_backend.metrics() 的语义，又避免同一段内对相同字体重复查询与克隆 locale。
    let mut local_metric_cache: Vec<(
        super::super::core::font_face::FontFaceId,
        u32,
        FontRole,
        super::super::font::font_policy::RawFontMetrics,
        super::super::font::font_policy::LayoutFontMetrics,
    )> = Vec::with_capacity(1);
    let mut metric_decisions = Vec::with_capacity(prep.font_resolutions.len());
    prep.for_each_sorted_font_resolution(|resolution| {
        let font_size = prep.style_lookup.font_size_at(resolution.range.start());
        let font_size_bits = font_size.to_bits();
        let (request_val, raw_metrics, layout_metrics) = if let Some((_, _, _, raw, layout)) =
            local_metric_cache
                .iter()
                .find(|(face, size_bits, role, _, _)| {
                    *size_bits == font_size_bits
                        && *role == resolution.role
                        && *face == resolution.face
                }) {
            #[cfg(feature = "debug-info")]
            let locale = prep.input.text_style.locale.clone();
            #[cfg(not(feature = "debug-info"))]
            let locale = String::new();
            (
                FontMetricsRequest::new(
                    resolution.face.clone(),
                    font_size,
                    resolution.role,
                    locale,
                ),
                *raw,
                layout.clone(),
            )
        } else {
            let metric_request = FontMetricsRequest::new(
                resolution.face.clone(),
                font_size,
                resolution.role,
                prep.input.text_style.locale.clone(),
            );
            let raw_metrics = request.font_backend.metrics(&metric_request);
            let normalization_input = FontMetricsNormalizationInput {
                request: metric_request,
                raw_metrics,
            };
            let layout_metrics = request
                .font_metrics_normalizer
                .normalize(&normalization_input);
            local_metric_cache.push((
                resolution.face.clone(),
                font_size_bits,
                resolution.role,
                raw_metrics,
                layout_metrics.clone(),
            ));
            (normalization_input.request, raw_metrics, layout_metrics)
        };
        metric_decisions.push(ClusterMetricDecision {
            range: resolution.range,
            #[cfg(feature = "debug-info")]
            source_text: prep.text.slice_text(resolution.range),
            request: request_val,
            raw_metrics,
            layout_metrics,
        });
    });
    let mut has_ideographic = false;
    let mut ideo_ascent: Option<f32> = None;
    let mut ideo_descent: Option<f32> = None;
    let mut all_ascent: Option<f32> = None;
    let mut all_descent: Option<f32> = None;
    let mut base_box_descent: Option<f32> = None;
    for decision in &metric_decisions {
        let a = decision.layout_metrics.ascent;
        let d = decision.layout_metrics.descent;
        all_ascent = Some(all_ascent.map_or(a, |cur| cur.max(a)));
        all_descent = Some(all_descent.map_or(d, |cur| cur.max(d)));
        if decision.layout_metrics.metric_box
            == super::super::font::font_metrics::MetricBox::IdeographicEmBox
        {
            has_ideographic = true;
            ideo_ascent = Some(ideo_ascent.map_or(a, |cur| cur.max(a)));
            ideo_descent = Some(ideo_descent.map_or(d, |cur| cur.max(d)));
            if base_box_descent.is_none() && decision.request.font_size == prep.font_size {
                base_box_descent = Some(d);
            }
        }
    }
    let base_ascent = (if has_ideographic {
        ideo_ascent
    } else {
        all_ascent
    })
    .unwrap_or(prep.font_size * CJK_FACE_ASCENT_FALLBACK_EM);
    let base_descent = (if has_ideographic {
        ideo_descent
    } else {
        all_descent
    })
    .unwrap_or(prep.font_size * CJK_FACE_DESCENT_FALLBACK_EM);
    let base_box_descent = base_box_descent.unwrap_or(base_descent);
    let metric_decision_index_by_cluster = if Arc::as_ptr(&prep.font_resolutions) as usize
        == prep.sorted_font_resolutions_source
        && let Some(memo) = &prep.shaped_prep.metric_memo
    {
        memo.get_or_init(|| {
            alloc::boxed::Box::new(Arc::new(containing_items(
                &prep.natural_clusters,
                &metric_decisions,
                |decision| decision.range,
            )))
        })
        .clone()
    } else {
        Arc::new(containing_items(
            &prep.natural_clusters,
            &metric_decisions,
            |decision| decision.range,
        ))
    };
    let metric_decisions = Arc::new(metric_decisions);
    let ruby_extent = prep
        .ruby_font_geometry_by_span
        .values()
        .map(|geometry| geometry.required_extent)
        .fold(0.0, f32::max);
    let interlinear_spacing_floor = if prep.input.decorations.is_empty() {
        0.0
    } else {
        0.5 * prep.font_size
    };
    let default_body_line_height = prep.font_size * DEFAULT_BODY_LINE_HEIGHT_EM;
    let base_line_metrics = line_metrics(
        &metric_decisions,
        prep.input.paragraph_style.line_height,
        default_body_line_height,
        interlinear_spacing_floor,
    );
    let base_face_height = base_ascent + base_descent;
    let existing_interline_space = (base_line_metrics.height - base_face_height).max(0.0);
    let line_spacing_decision = (base_line_metrics.height > 0.0).then(|| {
        let natural = base_line_metrics.height - base_line_metrics.extra_leading;
        let requested = prep.input.paragraph_style.line_height;
        let mark_floor_binds = interlinear_spacing_floor > 0.0
            && natural + interlinear_spacing_floor
                > requested.unwrap_or(default_body_line_height) + 0.001;
        super::super::core::layout_model::LineSpacingDecisionInfo {
            natural_height: natural,
            requested_line_height: requested,
            resolved_height: base_line_metrics.height,
            spacing_floor: interlinear_spacing_floor,
            floor_applied: mark_floor_binds,
            reason: if requested.is_some() && !mark_floor_binds {
                LineSpacingReason::ExplicitLineHeight
            } else if mark_floor_binds {
                LineSpacingReason::InterlinearMarkLineSpacingFloor
            } else {
                LineSpacingReason::CjkBodyLineHeightDefault
            },
        }
    });

    let explicit_indent_em = prep
        .input
        .paragraph_style
        .first_line_indent
        .map(|indent: Ic| indent.count);
    let indent_policy = prep.input.paragraph_style.first_line_indent_policy;
    let block_indent = prep
        .input
        .paragraph_style
        .block_indent
        .to_px(prep.font_size);
    let resolved_indent_em =
        explicit_indent_em.unwrap_or_else(|| indent_policy.resolve_em(prep.measure_em));
    let first_line_indent = (block_indent + resolved_indent_em * prep.font_size).max(0.0);
    let first_line_indent_decision =
        super::super::core::layout_model::FirstLineIndentDecisionInfo {
            source: if explicit_indent_em.is_some() {
                FirstLineIndentSource::Explicit
            } else {
                FirstLineIndentSource::MeasureAdaptiveFirstLineIndent
            },
            measure_em: prep.measure_em,
            threshold_em: indent_policy.short_below_em,
            resolved_em: resolved_indent_em,
        };
    let kinsoku_decision = super::super::core::layout_model::KinsokuDecisionInfo {
        measure_em: prep.measure_em,
        level: prep.resolved_kinsoku.level,
        hanging: prep.resolved_kinsoku.hanging,
        source: prep.resolved_kinsoku.source,
        adaptive_measure_cells: prep.resolved_kinsoku.adaptive_measure_cells,
    };
    let mut resolved_hangable_clusters = core::mem::take(&mut scratch.hangable_clusters);
    if matches!(
        prep.resolved_kinsoku.hanging,
        super::super::clreq::clreq_profile::HangingPunctuationStyle::PauseStops
    ) {
        resolved_hangable_clusters.clone_from(&boundary_data.pause_stop_hangable);
    } else {
        resolved_hangable_clusters.clear();
    }
    let ascii_point_mark_kinsoku = attached_ascii_point_mark_kinsoku(
        &prep.natural_clusters,
        &prep.cluster_roles,
        &prep.clusters,
        prep.resolved_kinsoku.level,
        prep.measure - block_indent,
        prep.measure - first_line_indent,
    );
    let inline_object_kinsoku = inline_object_attached_kinsoku(
        &prep.natural_clusters,
        &prep.inline_object_attached_marks,
        &prep.clusters,
        prep.resolved_kinsoku.level,
        prep.measure - block_indent,
        prep.measure - first_line_indent,
    );
    resolved_hangable_clusters
        .extend(&ascii_point_mark_kinsoku.impossible_measure_hang_eligible_clusters);
    resolved_hangable_clusters
        .extend(&inline_object_kinsoku.impossible_measure_hang_eligible_clusters);
    let unicode_punctuation_boundaries = &prep.base_groups.punctuation;
    let attached_inline = &boundary_data.attached;
    let mut forbidden_line_start_clusters =
        core::mem::take(&mut scratch.forbidden_line_start_clusters);
    forbidden_line_start_clusters.clear();
    for (index, cluster) in prep.natural_clusters.iter().enumerate() {
        let index = index as i32;
        if boundary_data.attached_forbidden.contains(&index)
            || prep.zero_width_break_clusters.contains(&index)
            || (prep.cluster_roles.get(index as usize) == Some(&FontRole::CjkPunctuation)
                && prep.kinsoku_rule.forbidden_at_line_start(cluster))
            || unicode_punctuation_boundaries
                .forbidden_line_start_clusters
                .contains(&index)
            || ascii_point_mark_kinsoku
                .forbidden_line_start_clusters
                .contains(&index)
            || inline_object_kinsoku
                .forbidden_line_start_clusters
                .contains(&index)
        {
            forbidden_line_start_clusters.insert(index);
        }
    }
    let mut forbidden_line_end_clusters = core::mem::take(&mut scratch.forbidden_line_end_clusters);
    forbidden_line_end_clusters.clear();
    for (index, cluster) in prep.natural_clusters.iter().enumerate() {
        let index = index as i32;
        if (prep.cluster_roles.get(index as usize) == Some(&FontRole::CjkPunctuation)
            && prep.kinsoku_rule.forbidden_at_line_end(cluster))
            || unicode_punctuation_boundaries
                .forbidden_line_end_clusters
                .contains(&index)
        {
            forbidden_line_end_clusters.insert(index);
        }
    }
    let mut hyphen_break_clusters = core::mem::take(&mut scratch.hyphen_break_clusters);
    hyphen_break_clusters.clone_from(&boundary_data.hyphen);
    let technical_whitespace_capacity = request
        .justifier
        .progressive_technical_whitespace_stretch_capacity(prep.font_size);
    let progressive_break_opportunities: HashMap<_, _> = boundary_data
        .progressive_offsets
        .iter()
        .map(|(index, opportunity)| {
            (
                *index,
                if opportunity.tier == ProgressiveBreakTier::Whitespace {
                    ProgressiveBreakOpportunity::with_preceding_whitespace_stretch_capacity(
                        opportunity.tier,
                        opportunity.span_range,
                        technical_whitespace_capacity,
                    )
                } else {
                    *opportunity
                },
            )
        })
        .collect();
    let number_symbol_cluster_ranges = &boundary_data.number_ranges;
    let number_symbol_unbreakable_ranges: Vec<_> = number_symbol_cluster_ranges
        .iter()
        .copied()
        .filter(|range| {
            range
                .into_iter()
                .map(|index| prep.natural_clusters[index as usize].advance)
                .sum::<f32>()
                <= prep.measure
        })
        .collect();
    let no_stretch_boundary_clusters = boundary_data.no_stretch_boundary_clusters.clone();
    let mut no_stretch_boundary_after_clusters =
        boundary_data.base_no_stretch_after_clusters.clone();
    no_stretch_boundary_after_clusters.extend(&prep.inline_object_attachment_no_stretch_boundaries);
    let technical_boundary_after_clusters: HashMap<_, _> = progressive_break_opportunities
        .iter()
        .filter_map(|(right, opportunity)| {
            (opportunity.tier == ProgressiveBreakTier::Whitespace)
                .then_some((right - 1, opportunity.tier))
        })
        .collect();
    let mut emergency_tracking_boundary_after_clusters = HashMap::new();
    if !prep.emergency_tracking_eligibility_decisions.is_empty() {
        let boundary_eligible: Vec<_> = (0..prep.natural_clusters.len().saturating_sub(1))
            .map(|left| {
                let right = left + 1;
                let left_cluster = &prep.natural_clusters[left];
                let right_cluster = &prep.natural_clusters[right];
                left_cluster.range.end() == right_cluster.range.start()
                    && !prep
                        .inline_object_by_cluster_index
                        .contains_key(&(left as i32))
                    && !prep
                        .inline_object_by_cluster_index
                        .contains_key(&(right as i32))
                    && !prep.zero_width_break_clusters.contains(&(left as i32))
                    && !prep.zero_width_break_clusters.contains(&(right as i32))
                    && !prep.mandatory_break_clusters.contains(&(left as i32))
                    && !prep.mandatory_break_clusters.contains(&(right as i32))
                    && !left_cluster.text.is_empty()
                    && !right_cluster.text.is_empty()
                    && !left_cluster.text.chars().all(char::is_whitespace)
                    && !right_cluster.text.chars().all(char::is_whitespace)
            })
            .collect();
        for decision in &prep.emergency_tracking_eligibility_decisions {
            let Some(cluster_range) =
                cluster_index_range_for_source_range(&prep.natural_clusters, decision.range)
            else {
                continue;
            };
            for left in cluster_range.first()..cluster_range.last() {
                if boundary_eligible[left as usize] {
                    emergency_tracking_boundary_after_clusters
                        .entry(left)
                        .or_insert_with(|| decision.reason);
                }
            }
        }
    }
    let has_inline_no_stretch = !prep
        .inline_object_attachment_no_stretch_boundaries
        .is_empty();
    let mut cjk_inter_char_boundaries = core::mem::take(&mut scratch.cjk_inter_char_boundaries);
    cjk_inter_char_boundaries.clear();
    if !has_inline_no_stretch
        && prep
            .uniform_inline_object_boundary_after_clusters
            .is_empty()
    {
        cjk_inter_char_boundaries.clone_from(&boundary_data.base_cjk_inter_char_boundaries);
    } else {
        if !has_inline_no_stretch {
            cjk_inter_char_boundaries.clone_from(&boundary_data.base_cjk_inter_char_boundaries);
        } else {
            cjk_inter_char_boundaries.clear();
            for right in 1..prep.natural_clusters.len() {
                if !attached_inline
                    .suppressed_physical_boundary_after_clusters
                    .contains(&(right as i32 - 1))
                    && !no_stretch_boundary_after_clusters.contains(&(right as i32 - 1))
                    && prep.cluster_roles.get(right - 1) == Some(&FontRole::CjkText)
                    && prep.cluster_roles.get(right) == Some(&FontRole::CjkText)
                {
                    cjk_inter_char_boundaries.insert(right as i32);
                }
            }
            cjk_inter_char_boundaries.extend(
                attached_inline
                    .ordinary_western_boundary_after_clusters
                    .iter()
                    .map(|left| left + 1),
            );
            cjk_inter_char_boundaries.extend(
                attached_inline
                    .virtual_boundary_after_clusters
                    .keys()
                    .map(|left| left + 1),
            );
        }
        for left in &prep.uniform_inline_object_boundary_after_clusters {
            let right = left + 1;
            if !no_stretch_boundary_after_clusters.contains(left)
                && !no_stretch_boundary_clusters.contains(left)
                && !no_stretch_boundary_clusters.contains(&right)
            {
                cjk_inter_char_boundaries.insert(right);
            }
        }
    }
    let mut sino_western_boundaries = core::mem::take(&mut scratch.sino_western_boundaries);
    sino_western_boundaries.clear();
    if !has_inline_no_stretch {
        sino_western_boundaries.clone_from(&boundary_data.base_sino_western_boundaries);
    } else {
        sino_western_boundaries.clear();
        for right in 1..prep.natural_clusters.len() {
            if !attached_inline
                .suppressed_physical_boundary_after_clusters
                .contains(&(right as i32 - 1))
                && !no_stretch_boundary_after_clusters.contains(&(right as i32 - 1))
                && is_east_asian_spacing_boundary_at(
                    right,
                    &prep.natural_clusters,
                    &prep.east_asian_spacing_edges,
                )
            {
                sino_western_boundaries.insert(right as i32);
            }
        }
        sino_western_boundaries.extend(
            attached_inline
                .virtual_sino_western_boundary_after_clusters
                .iter()
                .map(|left| left + 1),
        );
    }
    let attached_inline_unbreakable_ranges = &boundary_data.attached_inline_unbreakable_ranges;
    let mut unbreakable_ranges: Vec<_> = prep
        .input
        .decorations
        .iter()
        .filter(|decoration| decoration.kind == DecorationKind::Mourning)
        .filter_map(|decoration| {
            cluster_index_range_for_source_range(&prep.natural_clusters, decoration.range)
        })
        .collect();
    unbreakable_ranges.extend(prep.pinyin_spans.iter().filter_map(|ruby| {
        cluster_index_range_for_source_range(&prep.natural_clusters, ruby.base_range)
    }));
    unbreakable_ranges.extend(attached_inline_unbreakable_ranges.iter().copied());
    unbreakable_ranges.extend(number_symbol_unbreakable_ranges);
    unbreakable_ranges.extend(
        unicode_punctuation_boundaries
            .unbreakable_ranges
            .iter()
            .map(|&(first, last)| IntRange::new(first, last)),
    );
    unbreakable_ranges.extend(
        ascii_point_mark_kinsoku
            .unbreakable_ranges
            .iter()
            .map(|&(first, last)| IntRange::new(first, last)),
    );
    unbreakable_ranges.extend(
        inline_object_kinsoku
            .unbreakable_ranges
            .iter()
            .map(|&(first, last)| IntRange::new(first, last)),
    );
    unbreakable_ranges.extend(
        prep.inline_object_boundary_unbreakable_ranges
            .iter()
            .copied(),
    );
    let mut ellipsis_config = None;
    let line_solution = if prep.text.is_empty() {
        super::line_optimization::LineSolution::new(Vec::new())
    } else {
        let mut shrink_opportunities = core::mem::take(&mut scratch.shrink_opportunities);
        shrink_opportunities.clone_from(&prep.shrink_opportunities);
        let mut extendable_hang_ranges = core::mem::take(&mut scratch.extendable_hang_ranges);
        extendable_hang_ranges.clear();
        extendable_hang_ranges.extend(
            ascii_point_mark_kinsoku
                .extendable_hang_ranges
                .iter()
                .chain(&inline_object_kinsoku.extendable_hang_ranges)
                .map(|&(first, last)| IntRange::new(first, last)),
        );
        let mut config = LineBreakerConfig {
            shrink_opportunities,
            unbreakable_ranges: UnbreakableRanges::with_base(
                unbreakable_ranges,
                prep.base_groups.groups.clone(),
            ),
            first_line_indent: first_line_indent - block_indent,
            hangable_clusters: resolved_hangable_clusters,
            extendable_hang_ranges,
            forbidden_line_start_clusters: Some(forbidden_line_start_clusters),
            forbidden_line_end_clusters,
            hyphen_break_clusters,
            cjk_inter_char_boundaries,
            max_cjk_stretch_per_gap: HYPHEN_LAST_RESORT_CJK_STRETCH_EM * prep.font_size,
            sino_western_boundaries,
            sino_western_stretch_cap: HYPHEN_SINO_WESTERN_STRETCH_CAP_EM * prep.font_size,
            line_adjustment_push_in: prep.adjustment_style.line_adjustment
                != super::super::clreq::clreq_profile::LineAdjustmentStrategy::PushOutOnly,
            line_adjustment_compress_bias: match prep.adjustment_style.line_adjustment {
                super::super::clreq::clreq_profile::LineAdjustmentStrategy::PushInFirst => {
                    1_000_000.0
                }
                super::super::clreq::clreq_profile::LineAdjustmentStrategy::PushOutFirst => 0.5,
                super::super::clreq::clreq_profile::LineAdjustmentStrategy::PushOutOnly => 0.0,
            },
            hard_break_after_clusters: prep.mandatory_break_clusters.clone(),
            non_rendering_control_clusters: prep.zero_width_break_clusters.clone(),
            progressive_break_opportunities: progressive_break_opportunities.clone(),
            ..Default::default()
        };
        let tab_indices: Vec<_> = if prep.white_space_units.is_empty() {
            Vec::new()
        } else {
            prep.clusters
                .iter()
                .enumerate()
                .filter(|(_, cluster)| {
                    prep.white_space_units
                        .get(&cluster.range)
                        .is_some_and(|unit| {
                            unit.kind == super::white_space::WhiteSpaceKind::Tab
                                && unit.action == super::white_space::WhiteSpaceAction::Preserve
                        })
                })
                .map(|(index, _)| index)
                .collect()
        };
        let mut tab_minimums = HashMap::new();
        let interval = if tab_indices.is_empty() {
            0.0
        } else {
            let measure_character = |character: &str, style: TextStyle| {
                let text = Text::from(character);
                request
                    .font_backend
                    .shape(
                        &super::super::shaping::font_backend::FontBackendRequest::new(
                            text,
                            super::super::core::geometry::text_range(0, 1),
                            style,
                            FontRole::WesternText,
                        ),
                    )
                    .shaping
                    .clusters
                    .iter()
                    .map(|cluster| cluster.advance)
                    .sum::<f32>()
            };
            for &index in &tab_indices {
                tab_minimums.insert(
                    index as i32,
                    measure_character("0", (prep.style_at)(prep.clusters[index].range.start()))
                        * 0.5,
                );
            }
            match prep.input.paragraph_style.tab_size {
                super::super::core::text_model::TabSize::LayoutUnits(value) => value,
                super::super::core::text_model::TabSize::SpaceAdvanceMultiple(value) => {
                    value * measure_character(" ", prep.input.text_style.clone())
                }
            }
        };
        config.measurement = Some(cached_line_measurement(
            prep,
            &config,
            interval,
            &tab_minimums,
            block_indent,
        ));
        let solution = request.line_breaker.break_lines(
            &prep.natural_clusters,
            &prep.clusters,
            prep.measure - block_indent,
            &config,
        );
        if prep.input.paragraph_style.inline_ellipsis.is_some()
            || prep.input.paragraph_style.block_ellipsis.is_some()
        {
            ellipsis_config = Some(config);
        } else {
            scratch.recycle(config);
        }
        solution
    };
    LineBreakPlanningStageResult {
        metric_decisions,
        metric_decision_index_by_cluster,
        base_ascent,
        base_descent,
        base_box_descent,
        base_face_height,
        existing_interline_space,
        ruby_extent,
        base_line_metrics,
        line_spacing_decision,
        block_indent,
        first_line_indent,
        first_line_indent_decision,
        kinsoku_decision,
        ascii_point_mark_kinsoku,
        inline_object_kinsoku,
        unicode_punctuation_boundaries: unicode_punctuation_boundaries.clone(),
        western_bracket_cjk_inter_char_boundary_after_clusters: attached_inline
            .ordinary_western_boundary_after_clusters
            .clone(),
        attached_inline_physical_boundary_after_clusters: attached_inline
            .suppressed_physical_boundary_after_clusters
            .clone(),
        attached_inline_virtual_boundary_after_clusters: attached_inline
            .virtual_boundary_after_clusters
            .clone(),
        attached_inline_virtual_sino_western_boundary_after_clusters: attached_inline
            .virtual_sino_western_boundary_after_clusters
            .clone(),
        no_stretch_boundary_clusters,
        no_stretch_boundary_after_clusters,
        technical_boundary_after_clusters,
        emergency_tracking_boundary_after_clusters,
        progressive_break_opportunities,
        line_solution,
        ellipsis_config,
    }
}

fn build_line_measurement(
    prep: &ParagraphLayoutPrep,
    config: &LineBreakerConfig,
    interval: f32,
    tab_minimums: &HashMap<i32, f32>,
    block_indent: f32,
) -> Arc<super::line_measurement::LineMeasurement> {
    Arc::new(
        super::line_measurement::LineMeasurement::new(
            &prep.natural_clusters,
            &prep.clusters,
            &prep.white_space_units,
            &prep.auto_space_decisions,
            prep.input.paragraph_style.white_space,
            prep.input.paragraph_style.text_wrap,
            interval,
            tab_minimums,
            block_indent,
            config.first_line_indent,
        )
        .with_progressive(
            &prep.clusters,
            &config.progressive_break_opportunities,
            &config.cjk_inter_char_boundaries,
            &config.sino_western_boundaries,
        ),
    )
}

fn cached_line_measurement(
    prep: &ParagraphLayoutPrep,
    config: &LineBreakerConfig,
    interval: f32,
    tab_minimums: &HashMap<i32, f32>,
    block_indent: f32,
) -> Arc<super::line_measurement::LineMeasurement> {
    let build = || build_line_measurement(prep, config, interval, tab_minimums, block_indent);
    // 保留的 Tab 依赖本次后端测量值；换行模式不在段落注释键中。
    if tab_minimums.is_empty()
        && prep.inline_object_attached_marks.is_empty()
        && let Some(cache) = &prep.shaped_prep.line_measurement_cache
    {
        let cached = cache.get_or_init(|| Box::new(build()));
        if cached.first_line_indent.to_bits() == config.first_line_indent.to_bits()
            && cached.block_indent.to_bits() == block_indent.to_bits()
            && cached.wrap == prep.input.paragraph_style.text_wrap
        {
            return Arc::clone(cached);
        }
    }
    build()
}

fn cluster_index_range_for_source_range(
    clusters: &[Cluster],
    source_range: TextRange,
) -> Option<IntRange> {
    let first = clusters.partition_point(|cluster| cluster.range.start() < source_range.start());
    let last_exclusive = first
        + clusters[first..].partition_point(|cluster| cluster.range.end() <= source_range.end());
    (first < last_exclusive).then_some(IntRange::new(first as i32, last_exclusive as i32 - 1))
}

struct IntervalOverlapIndex {
    starts_sorted: Vec<ScalarOffset>,
    prefix_max_end: Vec<ScalarOffset>,
}

impl IntervalOverlapIndex {
    fn new(ranges: Vec<TextRange>) -> Self {
        let mut by_start = ranges;
        by_start.sort_by_key(|range| range.start());
        let starts_sorted = by_start.iter().map(|range| range.start()).collect();
        let mut running = ScalarOffset::ZERO;
        let prefix_max_end = by_start
            .iter()
            .map(|range| {
                running = running.max(range.end());
                running
            })
            .collect();
        Self {
            starts_sorted,
            prefix_max_end,
        }
    }

    fn overlaps(&self, start: ScalarOffset, end_exclusive: ScalarOffset) -> bool {
        let index = self
            .starts_sorted
            .partition_point(|range_start| *range_start < end_exclusive);
        index > 0 && self.prefix_max_end[index - 1] > start
    }
}

const CJK_FACE_ASCENT_FALLBACK_EM: f32 = 0.88;
pub const CJK_FACE_DESCENT_FALLBACK_EM: f32 = 0.12;
const DEFAULT_BODY_LINE_HEIGHT_EM: f32 = 1.5;
const HYPHEN_LAST_RESORT_CJK_STRETCH_EM: f32 = 0.5;
const HYPHEN_SINO_WESTERN_STRETCH_CAP_EM: f32 = 0.25;
pub const HANGABLE_PUNCTUATION: [char; 3] = ['、', '，', '。'];
