// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/LineAdjustmentStage.kt

use crate::common::{HashMap, HashSet};
use alloc::{boxed::Box, vec, vec::Vec};

use super::super::clreq::clreq_profile::LineEndPunctuationStyle;
use super::super::core::geometry::{ScalarOffset, TextRange};
use super::super::core::layout_model::{
    Cluster, Glyph, LayoutResult, LineEdgeTrimDecisionInfo, LineEdgeTrimReason, LineEdgeTrimSide,
    LineEndReason,
};
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::{ContextualKinsokuDecisionInfo, ImpossibleMeasureFallback};
use super::super::core::text_model::LayoutInput;
use super::super::font::font_metrics::BaselineClass;
use super::super::font::font_policy::FontRole;
use super::super::shaping::font_backend::FontBackend;
use super::ellipsis::{
    EllipsisDirection, EllipsisMeasurement, LineEllipsisGeometry, position_ellipsis_segment,
    select_ellipsis_prefix,
};
use super::justifier::{JustificationPlan, JustificationRequest, Justifier};
use super::layout_assembly_stage::{
    LayoutAssemblyInput, LayoutAssemblyRequest, LayoutReuse, assemble_paragraph_parts,
};
#[cfg(feature = "debug-info")]
use super::layout_debug_assembly::LayoutDebugStageInput;
use super::line_break_planning_stage::{
    LineBreakPlanningStageResult, LinePlanningScratch, ParagraphLayoutPrep,
};
use super::line_breaker::LineBreakerConfig;
use super::line_geometry_stage::{LineVerticalGeometryStageResult, resolve_line_vertical_geometry};
use super::line_measurement::MeasuredLine;
use super::line_optimization::{LineCandidate, RepairOption};
use super::paragraph_shaping_stage::shape_text_segment;
use super::progressive_break_decisions::{ProgressiveBreakTier, ShrinkChannel};
use super::white_space::LineWhiteSpaceAction;

/// Kotlin `finishParagraphLayout` 的 Rust stage outcome。
///
/// FIXME(strict-mirror): Kotlin 通过 `ParagraphLayoutEngine` extension receiver
/// 直接调用主入口的 `layoutWithRejectedTechnicalTiers`。Rust 将 stage 划为显式 request/outcome；
/// `Retry` 的重放控制流必须且仅能由 `ParagraphLayoutEngine.rs` 执行，不能迁入本文件。
#[derive(Clone, Debug, PartialEq)]
pub enum LineAdjustmentStageOutcome {
    Finished(Box<LayoutResult>),
    Retry {
        rejected_technical_tiers_by_span: HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
    },
}

pub(crate) struct LayoutRetry {
    pub(crate) input: LayoutInput,
    pub(crate) rejected: HashMap<TextRange, HashSet<ProgressiveBreakTier>>,
}

pub struct LineAdjustmentRequest<'a> {
    pub prep: ParagraphLayoutPrep,
    pub plan: LineBreakPlanningStageResult,
    pub justifier: &'a Justifier,
    pub line_breaker_strategy_name: &'static str,
    pub font_backend: &'a dyn FontBackend,
}

#[derive(Default)]
pub(crate) struct LayoutScratch {
    pub(crate) planning: LinePlanningScratch,
    pub(crate) trimmed_advances: Vec<f32>,
    pub(crate) justify_delta_by_cluster: HashMap<i32, f32>,
    pub(crate) justification_plans: Vec<Option<JustificationPlan>>,
    pub(crate) auto_space_raw_trims: HashMap<i32, f32>,
}

pub fn finish_paragraph_layout(request: LineAdjustmentRequest<'_>) -> LineAdjustmentStageOutcome {
    match finish_paragraph_layout_with_scratch(
        request,
        &mut LayoutScratch::default(),
        &mut LayoutReuse::default(),
    ) {
        Ok(result) => LineAdjustmentStageOutcome::Finished(Box::new(result)),
        Err(retry) => LineAdjustmentStageOutcome::Retry {
            rejected_technical_tiers_by_span: retry.rejected,
        },
    }
}

pub(crate) fn finish_paragraph_layout_with_scratch(
    mut request: LineAdjustmentRequest<'_>,
    scratch: &mut LayoutScratch,
    reuse: &mut LayoutReuse,
) -> Result<LayoutResult, Box<LayoutRetry>> {
    let plan = &mut request.plan;
    let mut precomputed_vertical_geometry = None;
    let mut ellipsis_adjustment = EllipsisAdjustment::default();
    if let Some(config) = plan.ellipsis_config.take() {
        let vertical_geometry = resolve_line_vertical_geometry(
            &request.prep.input,
            request.prep.font_size,
            &request.prep.pinyin_spans,
            &request.prep.shaped_prep.natural_clusters,
            &plan.line_solution,
            &request.prep.ruby_font_geometry_by_span,
            plan.existing_interline_space,
            plan.base_line_metrics,
            plan.base_face_height,
            plan.ruby_extent,
            &request.prep.inline_object_by_cluster_index,
            plan.base_ascent,
            plan.base_descent,
        );
        ellipsis_adjustment = plan_ellipsis_adjustment(
            &request.prep,
            request.font_backend,
            plan,
            &config,
            &vertical_geometry,
        );
        scratch.planning.recycle(config);
        precomputed_vertical_geometry = Some(vertical_geometry);
    }
    let line_solution = &plan.line_solution;
    #[cfg(feature = "debug-info")]
    let applied_hanging_clusters: HashSet<_> = line_solution
        .lines
        .iter()
        .flat_map(|line| line.hanging_cluster_indices.iter().copied())
        .collect();
    #[cfg(feature = "debug-info")]
    let impossible_measure_contextual_hang_clusters: HashSet<_> = plan
        .ascii_point_mark_kinsoku
        .impossible_measure_hang_eligible_clusters
        .iter()
        .chain(
            &plan
                .inline_object_kinsoku
                .impossible_measure_hang_eligible_clusters,
        )
        .copied()
        .collect();
    #[cfg(feature = "debug-info")]
    let contextual_kinsoku_decisions = plan
        .ascii_point_mark_kinsoku
        .decisions
        .iter()
        .chain(&plan.inline_object_kinsoku.decisions)
        .chain(&plan.unicode_punctuation_boundaries.decisions)
        .fold(Vec::new(), |mut decisions, decision| {
            if !decisions
                .iter()
                .any(|existing: &ContextualKinsokuDecisionInfo| {
                    existing.range == decision.range
                        && existing.forbidden_position == decision.forbidden_position
                })
            {
                let fallback = if impossible_measure_contextual_hang_clusters
                    .contains(&decision.cluster_index)
                    && applied_hanging_clusters.contains(&decision.cluster_index)
                {
                    Some(if decision.reason.is_attached_ascii_point_mark() {
                        ImpossibleMeasureFallback::AttachedAsciiPointMarkImpossibleMeasureHang
                    } else {
                        ImpossibleMeasureFallback::InlineObjectAttachedMarkImpossibleMeasureHang
                    })
                } else {
                    None
                };
                decisions.push(
                    ContextualKinsokuDecisionInfo::with_impossible_measure_fallback(
                        decision.range,
                        decision.source_text.clone(),
                        decision.cluster_index,
                        decision.forbidden_position,
                        decision.reason,
                        fallback,
                    ),
                );
            }
            decisions
        });

    let (mut push_in_trailing, mut push_in_leading, mut push_in_raw_trims) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for allocation in line_solution
        .lines
        .iter()
        .filter_map(|line| match &line.repair {
            Some(RepairOption::PushIn { allocations, .. }) => Some(allocations),
            _ => None,
        })
        .flatten()
    {
        match allocation.channel {
            ShrinkChannel::TrailingGlue => add_amount(
                &mut push_in_trailing,
                allocation.cluster_index,
                allocation.shrink,
            ),
            ShrinkChannel::LeadingGlue => add_amount(
                &mut push_in_leading,
                allocation.cluster_index,
                allocation.shrink,
            ),
            ShrinkChannel::LeadingAndTrailingGlue => {
                add_amount(
                    &mut push_in_leading,
                    allocation.cluster_index,
                    allocation.shrink / 2.0,
                );
                add_amount(
                    &mut push_in_trailing,
                    allocation.cluster_index,
                    allocation.shrink / 2.0,
                );
            }
            ShrinkChannel::RawAdvance => add_amount(
                &mut push_in_raw_trims,
                allocation.cluster_index,
                allocation.shrink,
            ),
        }
    }
    let hyphen_offsets = &request.prep.hyphen_offsets;
    let hyphen_natural_clusters = &request.prep.shaped_prep.natural_clusters;
    let hyphen_advance = request.prep.hyphen_advance;
    let original_hyphen_advance_at = |line_index: usize| -> f32 {
        if hyphen_offsets.is_empty() || line_index >= line_solution.lines.len().saturating_sub(1) {
            return 0.0;
        }
        let next = &line_solution.lines[line_index + 1];
        if next.cluster_range.is_empty() {
            return 0.0;
        }
        if hyphen_offsets.contains(
            &hyphen_natural_clusters[next.cluster_range.first() as usize]
                .range
                .start(),
        ) {
            hyphen_advance
        } else {
            0.0
        }
    };
    let line_hyphen_advance_at = |index: usize| {
        if ellipsis_adjustment
            .lines
            .get(index)
            .is_some_and(Option::is_some)
        {
            0.0
        } else {
            original_hyphen_advance_at(index)
        }
    };
    let prep = &request.prep;
    for (line_index, line) in line_solution.lines.iter().enumerate() {
        if line.cluster_range.is_empty() {
            continue;
        }
        let hyphen = line_hyphen_advance_at(line_index);
        if hyphen <= 0.0 {
            continue;
        }
        let line_limit = if line.cluster_range.first() == 0 {
            prep.measure - plan.first_line_indent
        } else {
            prep.measure - plan.block_indent
        };
        let content: f32 = line
            .cluster_range
            .into_iter()
            .map(|index| prep.clusters[index as usize].advance)
            .sum();
        let mut shortfall = content + hyphen - line_limit;
        if shortfall <= TECHNICAL_STRETCH_EPSILON_PX {
            continue;
        }
        let mut opportunities: Vec<_> = prep
            .shrink_opportunities
            .iter()
            .filter(|opportunity| {
                line.cluster_range.contains(opportunity.cluster_index) && !opportunity.line_end_only
            })
            .collect();
        opportunities.sort_by_key(|opportunity| opportunity.tier);
        for opportunity in opportunities {
            if shortfall <= TECHNICAL_STRETCH_EPSILON_PX {
                break;
            }
            let used = match opportunity.channel {
                ShrinkChannel::TrailingGlue => push_in_trailing
                    .get(&opportunity.cluster_index)
                    .copied()
                    .unwrap_or(0.0),
                ShrinkChannel::LeadingGlue => push_in_leading
                    .get(&opportunity.cluster_index)
                    .copied()
                    .unwrap_or(0.0),
                ShrinkChannel::LeadingAndTrailingGlue => {
                    push_in_trailing
                        .get(&opportunity.cluster_index)
                        .copied()
                        .unwrap_or(0.0)
                        + push_in_leading
                            .get(&opportunity.cluster_index)
                            .copied()
                            .unwrap_or(0.0)
                }
                ShrinkChannel::RawAdvance => push_in_raw_trims
                    .get(&opportunity.cluster_index)
                    .copied()
                    .unwrap_or(0.0),
            };
            let taken = shortfall.min((opportunity.capacity - used).max(0.0));
            if taken <= 0.0 {
                continue;
            }
            match opportunity.channel {
                ShrinkChannel::TrailingGlue => {
                    add_amount(&mut push_in_trailing, opportunity.cluster_index, taken)
                }
                ShrinkChannel::LeadingGlue => {
                    add_amount(&mut push_in_leading, opportunity.cluster_index, taken)
                }
                ShrinkChannel::LeadingAndTrailingGlue => {
                    add_amount(&mut push_in_leading, opportunity.cluster_index, taken / 2.0);
                    add_amount(
                        &mut push_in_trailing,
                        opportunity.cluster_index,
                        taken / 2.0,
                    );
                }
                ShrinkChannel::RawAdvance => {
                    add_amount(&mut push_in_raw_trims, opportunity.cluster_index, taken)
                }
            }
            shortfall -= taken;
        }
    }

    let force_line_end_half_width =
        prep.adjustment_style.line_end_punctuation == LineEndPunctuationStyle::ForceHalfWidth;
    let mut raw_trims = core::mem::take(&mut scratch.auto_space_raw_trims);
    raw_trims.clear();
    let auto_space_edge_decisions = resolve_auto_space_edge_trims(
        prep,
        &line_solution.lines,
        &push_in_raw_trims,
        &mut raw_trims,
    );
    for (index, amount) in push_in_raw_trims {
        add_amount(&mut raw_trims, index, amount);
    }
    let geometry = &mut request.prep.base_geometry;
    geometry.consume_trailing_in_place(&push_in_trailing);
    geometry.consume_leading_in_place(&push_in_leading);
    let mut edge_trim_decisions =
        geometry.consume_line_edge_glue_in_place(&line_solution.lines, force_line_end_half_width);
    geometry.apply_raw_edge_trims(&raw_trims);
    raw_trims.clear();
    scratch.auto_space_raw_trims = raw_trims;
    // 关闭 debug-info 时后续不再读取 `prep.clusters`，直接复用其缓冲区并原地更新 advance。
    #[cfg(not(feature = "debug-info"))]
    let mut trimmed_clusters =
        if request.prep.clusters.len() == request.prep.shaped_prep.natural_clusters.len() {
            let mut clusters = core::mem::take(&mut request.prep.clusters);
            geometry.update_resolved_advances(&mut clusters);
            clusters
        } else {
            geometry.resolve_clusters()
        };
    #[cfg(feature = "debug-info")]
    let mut trimmed_clusters = geometry.resolve_clusters();
    for (index, cluster) in ellipsis_adjustment.partial_overrides {
        trimmed_clusters[index as usize] = cluster;
    }
    let prep = &request.prep;
    for line in &line_solution.lines {
        for adjustment in &line.white_space_adjustments {
            match adjustment.action {
                LineWhiteSpaceAction::ResolveTab
                | LineWhiteSpaceAction::RemoveStart
                | LineWhiteSpaceAction::RemoveEnd => {
                    trimmed_clusters[adjustment.cluster_index as usize].advance =
                        adjustment.occupied_advance;
                }
                _ => {}
            }
        }
        if let Some(measurement) = &line.measurement {
            measurement.resolve_final_tabs(line.cluster_range, &mut trimmed_clusters);
        }
    }
    edge_trim_decisions.extend(auto_space_edge_decisions);

    let mut justification_plans = core::mem::take(&mut scratch.justification_plans);
    justification_plans.clear();
    justification_plans.extend(
        line_solution
            .lines
            .iter()
            .enumerate()
            .map(|(line_index, line)| {
                if line_index == line_solution.lines.len() - 1
                    || line.cluster_range.is_empty()
                    || line.end_reason != LineEndReason::AutoWrap
                {
                    return None;
                }
                let selected_technical_break = plan
                    .progressive_break_opportunities
                    .get(&(line.cluster_range.last() + 1));
                let preferred_tracking_span = selected_technical_break
                    .filter(|break_opportunity| {
                        break_opportunity.tier == ProgressiveBreakTier::Emergency
                    })
                    .map(|break_opportunity| break_opportunity.span_range);
                let preferred_emergency_tracking_boundaries =
                    preferred_tracking_span.map_or_else(HashMap::new, |span| {
                        plan.emergency_tracking_boundary_after_clusters
                            .iter()
                            .filter_map(|(left, reason)| {
                                let right = left + 1;
                                (prep.natural_clusters[*left as usize].range.start()
                                    >= span.start()
                                    && prep.natural_clusters[right as usize].range.end()
                                        <= span.end())
                                .then_some((*left, *reason))
                            })
                            .collect()
                    });
                let ellipsis = ellipsis_adjustment
                    .lines
                    .get(line_index)
                    .and_then(Option::as_ref);
                let mut range = line.in_measure_cluster_range();
                if let Some(measurement) = &line.measurement {
                    range = if ellipsis.is_some() {
                        measurement.ellipsis_body_range(range)
                    } else {
                        measurement.alignment_range(range)
                    };
                }
                let justification = JustificationRequest {
                    adjusted_clusters: &trimmed_clusters,
                    cluster_roles: &prep.cluster_roles,
                    east_asian_spacing_edges: &prep.east_asian_spacing_edges,
                    line_cluster_range: range,
                    max_width: (if line.cluster_range.first() == 0 {
                        prep.measure - plan.first_line_indent
                    } else {
                        prep.measure - plan.block_indent
                    }) - line_hyphen_advance_at(line_index)
                        - ellipsis.map_or(0.0, |value| {
                            value.offset + value.leading_gap + value.marker.advance
                        }),
                    font_size: prep.font_size,
                    skip: false,
                    #[cfg(feature = "debug-info")]
                    skip_reason: None,
                    allow_sino_western_gap_stretch: prep
                        .adjustment_style
                        .allow_sino_western_gap_adjustment,
                    cjk_latin_space_base_em: prep.clreq_profile.auto_space.gap_em,
                    cjk_latin_space_max_em: prep.clreq_profile.auto_space.stretch_max_em,
                    no_stretch_boundary_clusters: &plan.no_stretch_boundary_clusters,
                    no_stretch_boundary_after_clusters: &plan.no_stretch_boundary_after_clusters,
                    western_bracket_cjk_inter_char_boundary_after_clusters: &plan
                        .western_bracket_cjk_inter_char_boundary_after_clusters,
                    attached_inline_physical_boundary_after_clusters: &plan
                        .attached_inline_physical_boundary_after_clusters,
                    attached_inline_virtual_boundary_after_clusters: &plan
                        .attached_inline_virtual_boundary_after_clusters,
                    attached_inline_virtual_sino_western_boundary_after_clusters: &plan
                        .attached_inline_virtual_sino_western_boundary_after_clusters,
                    uniform_inline_object_boundary_after_clusters: &prep
                        .uniform_inline_object_boundary_after_clusters,
                    preferred_inline_object_boundary_after_clusters: &prep
                        .preferred_inline_object_boundary_after_clusters,
                    technical_boundary_after_clusters: &plan.technical_boundary_after_clusters,
                    emergency_tracking_boundary_after_clusters: &plan
                        .emergency_tracking_boundary_after_clusters,
                    preferred_emergency_tracking_boundary_after_clusters:
                        &preferred_emergency_tracking_boundaries,
                };
                let mut result = request.justifier.justify(justification.clone());
                if let Some(measurement) = &line.measurement
                    && measurement.has_tabs(line.cluster_range)
                    && !result.allocations.is_empty()
                {
                    // Tab 会吸收其前方拉伸；只在含 Tab 的最终行上求解预算，不改机会或容量。
                    let target = justification.max_width;
                    let original_deficit = result.deficit_before;
                    let stages = request.justifier.prepare_stages(justification.clone());
                    let mut low = 0.0;
                    let mut high =
                        original_deficit + measurement.justification_tab_budget(line.cluster_range);
                    let mut best_budget = 0.0;
                    let mut deltas = vec![0.0; (range.last() - range.first() + 1).max(0) as usize];
                    let mut final_width = |budget| {
                        stages.fill_deltas(budget, &mut deltas);
                        measurement.justified_width(range, &trimmed_clusters, &deltas)
                    };
                    let mut best_width = final_width(low);
                    let upper_width = final_width(high);
                    if upper_width <= target {
                        best_width = upper_width;
                        low = high;
                        best_budget = low;
                    } else {
                        // 固定次数限制浮点求解成本；无 Tab 的常见路径不进入此循环。
                        for _ in 0..32 {
                            let middle = (low + high) * 0.5;
                            if middle == low || middle == high {
                                break;
                            }
                            let width = final_width(middle);
                            if width <= target {
                                low = middle;
                                best_budget = middle;
                                best_width = width;
                            } else {
                                high = middle;
                            }
                        }
                    }
                    // 在 Tab 吸收形成的平台上取首次达到最佳宽度的预算，避免无效耗尽容量。
                    let mut left = 0.0;
                    let mut right = low;
                    for _ in 0..32 {
                        let middle = (left + right) * 0.5;
                        if middle == left || middle == right {
                            break;
                        }
                        let width = final_width(middle);
                        if width >= best_width && width <= target {
                            right = middle;
                            best_budget = middle;
                        } else {
                            left = middle;
                        }
                    }
                    result = stages.plan(best_budget);
                    result.deficit_before = original_deficit;
                    result.unfilled_deficit = (target - best_width).max(0.0);
                }
                Some(result)
            }),
    );

    let mut newly_rejected_technical_tiers: HashMap<TextRange, HashSet<ProgressiveBreakTier>> =
        HashMap::new();
    for (line_index, line) in line_solution.lines.iter().enumerate() {
        if ellipsis_adjustment
            .lines
            .get(line_index)
            .is_some_and(|value| value.is_some())
        {
            continue;
        }
        if line.end_reason != LineEndReason::AutoWrap || line.cluster_range.is_empty() {
            continue;
        }
        let Some(selected_break) = plan
            .progressive_break_opportunities
            .get(&(line.cluster_range.last() + 1))
            .filter(|break_opportunity| break_opportunity.tier != ProgressiveBreakTier::Emergency)
        else {
            continue;
        };
        if prep
            .rejected_technical_tiers_by_span
            .get(&selected_break.span_range)
            .is_some_and(|tiers| tiers.contains(&selected_break.tier))
        {
            continue;
        }
        let Some(current_line_plan) = justification_plans[line_index].as_ref() else {
            continue;
        };
        let body_tracking = current_line_plan.allocations.iter().any(|allocation| {
            matches!(
                allocation.kind,
                super::punctuation_model::GlueKind::CjkInterChar
                    | super::punctuation_model::GlueKind::EmergencyGraphemeTracking
            ) && allocation.delta
                > CURRENT_LINE_TECHNICAL_BODY_STRETCH_LIMIT_EM * prep.font_size
                    + TECHNICAL_STRETCH_EPSILON_PX
        });
        if body_tracking {
            newly_rejected_technical_tiers
                .entry(selected_break.span_range)
                .or_default()
                .insert(selected_break.tier);
        }
    }
    if !newly_rejected_technical_tiers.is_empty() {
        let mut rejected = prep.rejected_technical_tiers_by_span.clone();
        for (span, tiers) in newly_rejected_technical_tiers {
            rejected.entry(span).or_default().extend(tiers);
        }
        return Err(Box::new(LayoutRetry {
            input: request.prep.input,
            rejected,
        }));
    }

    let mut justify_delta_by_cluster = core::mem::take(&mut scratch.justify_delta_by_cluster);
    justify_delta_by_cluster.clear();
    for allocation in justification_plans
        .iter()
        .flatten()
        .flat_map(|plan| &plan.allocations)
    {
        add_amount(
            &mut justify_delta_by_cluster,
            allocation.target_cluster_index,
            allocation.delta,
        );
    }
    request
        .prep
        .base_geometry
        .apply_justification_deltas(&justify_delta_by_cluster);
    let prep = &request.prep;
    let final_geometry = &prep.base_geometry;
    // 仅保留裁边后的 advance 供行框计算，随后原地将 `trimmed_clusters` 升级为 `final_clusters`。
    let mut trimmed_advances = core::mem::take(&mut scratch.trimmed_advances);
    trimmed_advances.clear();
    trimmed_advances.extend(trimmed_clusters.iter().map(|cluster| cluster.advance));
    let mut final_clusters = trimmed_clusters;
    for (cluster_index, cluster) in final_clusters.iter_mut().enumerate() {
        if let Some(&delta) = justify_delta_by_cluster.get(&(cluster_index as i32)) {
            cluster.advance = (cluster.advance + delta).max(0.0);
        } else if cluster.advance < 0.0 {
            cluster.advance = 0.0;
        }
        // 几何账本按自然簇顺序产出最终簇。
        if let Some(index) = plan.metric_decision_index_by_cluster[cluster_index] {
            let metric = &plan.metric_decisions[index];
            let metric_shift = if metric.layout_metrics.baseline_class == BaselineClass::Roman {
                0.0
            } else {
                plan.base_box_descent - metric.layout_metrics.descent
            };
            let shift = cluster.baseline_shift
                + metric_shift
                + prep.style_lookup.baseline_shift_at(cluster.range.start());
            if shift <= -0.01 || shift >= 0.01 {
                cluster.baseline_shift = shift;
            }
        }
    }
    // 两端对齐后 Tab 仍使用正文块原点和相同跳站阈值。
    for line in &line_solution.lines {
        if let Some(measurement) = &line.measurement {
            measurement.resolve_final_tabs(line.cluster_range, &mut final_clusters);
        }
    }
    // 关闭 debug-info 时，geometry_decisions 仅在存在行级装饰线（专名号/书名号/哀悼线）时被注音装饰阶段读取。
    #[cfg(feature = "debug-info")]
    let mut geometry_decisions = final_geometry.to_decision_info();
    #[cfg(not(feature = "debug-info"))]
    let mut geometry_decisions = if prep.input.decorations.iter().any(|span| {
        matches!(
            span.kind,
            super::super::core::text_model::DecorationKind::Mourning
                | super::super::core::text_model::DecorationKind::ProperNoun
                | super::super::core::text_model::DecorationKind::BookTitle
        )
    }) {
        final_geometry.to_decision_info()
    } else {
        Vec::new()
    };
    let mut resolved_clusters = core::mem::take(&mut reuse.layout.clusters);
    final_geometry.to_resolved_geometry_into(&mut resolved_clusters);
    let mut geometry_cursor = 0;
    let has_decisions = !geometry_decisions.is_empty();
    let has_resolved = !resolved_clusters.is_empty();
    if has_decisions || has_resolved {
        // 账本仍按原簇索引排列；截断后不能用缩短的范围查找，否则会卡住后续记录。
        for (index, cluster) in final_clusters.iter().enumerate() {
            let original_range = prep.natural_clusters[index].range;
            let matched = if has_resolved {
                resolved_clusters
                    .get(geometry_cursor)
                    .is_some_and(|resolved| resolved.range == original_range)
            } else {
                geometry_decisions
                    .get(geometry_cursor)
                    .is_some_and(|decision| decision.range == original_range)
            };
            if matched {
                if let Some(decision) = geometry_decisions.get_mut(geometry_cursor) {
                    if cluster.range != original_range {
                        decision.range = cluster.range;
                        decision.base_advance = trimmed_advances[index];
                        decision.body_width = trimmed_advances[index];
                        decision.leading_glue_natural = 0.0;
                        decision.leading_glue_consumed = 0.0;
                        decision.trailing_glue_natural = 0.0;
                        decision.trailing_glue_consumed = 0.0;
                        decision.glyph_inline_shift = cluster.glyph_inline_shift;
                        #[cfg(feature = "debug-info")]
                        {
                            decision.debug.source_text = cluster.text.clone();
                            decision.debug.display_text = cluster.display_text.clone();
                            decision.debug.glyph_placement_reason = None;
                        }
                    }
                    decision.resolved_advance = cluster.advance;
                }
                if let Some(resolved) = resolved_clusters.get_mut(geometry_cursor) {
                    if cluster.range != original_range {
                        resolved.range = cluster.range;
                        resolved.base_advance = trimmed_advances[index];
                        resolved.body_width = trimmed_advances[index];
                        resolved.leading_glue = Default::default();
                        resolved.trailing_glue = Default::default();
                        resolved.glyph_inline_shift = cluster.glyph_inline_shift;
                    }
                    resolved.resolved_advance = cluster.advance;
                }
                geometry_cursor += 1;
            }
        }
    }
    for (index, (line, justification)) in line_solution
        .lines
        .iter()
        .zip(&mut justification_plans)
        .enumerate()
    {
        if let Some(justification) = justification {
            let occupied: f32 = line
                .cluster_range
                .into_iter()
                .filter(|index| !line.hanging_cluster_indices.contains(index))
                .map(|index| final_clusters[index as usize].advance)
                .sum();
            let ellipsis = ellipsis_adjustment
                .lines
                .get(index)
                .and_then(Option::as_ref);
            let hanging = line
                .measurement
                .as_ref()
                .filter(|_| ellipsis.is_none())
                .map_or(0.0, |measurement| {
                    measurement.final_hanging_advance(
                        line.cluster_range,
                        line.end_reason,
                        line.measurement_limit,
                        &final_clusters,
                    )
                });
            let target = prep.measure
                - if line.cluster_range.first() == 0 {
                    plan.first_line_indent
                } else {
                    plan.block_indent
                }
                - line_hyphen_advance_at(index)
                - ellipsis.map_or(0.0, |value| {
                    value.offset + value.leading_gap + value.marker.advance
                });
            justification.unfilled_deficit = (target - (occupied - hanging)).max(0.0);
        }
    }
    let assembly_input = LayoutAssemblyInput {
        trimmed_advances,
        final_clusters,
        justify_delta_by_cluster,
        edge_trim_decisions,
        resolved_clusters,
        geometry_decisions,
    };
    let assembly = LayoutAssemblyRequest {
        prep,
        plan,
        input: assembly_input,
        line_hyphen_advance_at: &original_hyphen_advance_at,
        font_backend: request.font_backend,
        vertical_geometry: precomputed_vertical_geometry,
        ellipsis_lines: ellipsis_adjustment.lines,
        partial_glyphs: &ellipsis_adjustment.partial_glyphs,
        #[cfg(feature = "debug-info")]
        debug_stage: LayoutDebugStageInput {
            text: &prep.text,
            font_resolutions: &prep.font_resolutions,
            substitution_rollbacks: &prep.substitution_rollbacks,
            punctuation_glyph_substitutor: &prep.punctuation_glyph_substitutor,
            substitutions: &prep.substitutions,
            shaping_decisions: prep.shaping_decisions.clone(),
            metric_decisions: &plan.metric_decisions,
            punctuation_atoms: &prep.punctuation_atoms,
            geometry_decisions: Vec::new(),
            spacing_plan: &prep.spacing_plan,
            attached_punctuation_boundary: &prep.attached_punctuation_boundary,
            role_override_infos: &prep.role_override_infos,
            line_breaker_strategy_name: request.line_breaker_strategy_name,
            laid_out_lines: &[],
            line_solution,
            clusters: &prep.clusters,
            justification_plans: &justification_plans,
            auto_space_decisions: &prep.auto_space_decisions,
            edge_trim_decisions: Vec::new(),
            decoration_decisions: Vec::new(),
            decoration_segments: Vec::new(),
            ruby_decisions: Vec::new(),
            bopomofo_decisions: Vec::new(),
            mandatory_break_decisions: &prep.mandatory_break_decisions,
            max_lines_decision: None,
            line_spacing_decision: plan.line_spacing_decision.clone(),
            ruby_line_height_decision: None,
            inline_object_line_height_decision: None,
            kinsoku_decision: plan.kinsoku_decision.clone(),
            contextual_kinsoku_decisions,
            line_length_grid_decision: prep.line_length_grid_decision.clone(),
            first_line_indent_decision: plan.first_line_indent_decision.clone(),
            inline_box_decisions: &prep.inline_box_decisions,
            inline_object_decisions: &[],
            inline_object_punctuation_attachment_decisions: &prep
                .inline_object_punctuation_attachment_decisions,
            zero_width_break_decisions: &prep.zero_width_break_decisions,
            break_opportunity_decisions: &prep.break_opportunity_decisions,
            emergency_tracking_eligibility_decisions: &prep
                .emergency_tracking_eligibility_decisions,
            progressive_break_opportunities: &plan.progressive_break_opportunities,
        },
    };
    let mut parts = assemble_paragraph_parts(assembly, reuse);
    scratch.trimmed_advances = core::mem::take(&mut parts.trimmed_advances);
    scratch.justify_delta_by_cluster = core::mem::take(&mut parts.justify_delta_by_cluster);
    justification_plans.clear();
    scratch.justification_plans = justification_plans;
    Ok(parts.into_result(request.prep.input))
}

#[derive(Default)]
struct EllipsisAdjustment {
    lines: Vec<Option<Box<LineEllipsisGeometry>>>,
    partial_overrides: Vec<(i32, Cluster)>,
    partial_glyphs: HashMap<TextRange, Vec<Glyph>>,
}

struct ShapedPartial {
    cluster: Cluster,
    glyphs: Vec<Glyph>,
}

fn shape_partial_cluster(
    prep: &ParagraphLayoutPrep,
    backend: &dyn FontBackend,
    cluster_index: i32,
    end: ScalarOffset,
) -> ShapedPartial {
    let original = &prep.natural_clusters[cluster_index as usize];
    let range = TextRange::new(original.range.start(), end);
    let role = prep
        .cluster_roles
        .get(cluster_index as usize)
        .copied()
        .unwrap_or(FontRole::Unknown);
    let style = (prep.style_at)(range.start());
    let (mut shaped, display, _) = shape_text_segment(
        backend,
        &prep.text,
        range,
        style,
        role,
        &prep.punctuation_glyph_substitutor,
    );
    let advance = position_ellipsis_segment(&mut shaped.shaping, 0.0);
    let mut cluster = original.clone();
    cluster.range = range;
    cluster.text = prep.text.slice_text(range);
    cluster.display_text = display;
    cluster.font_face = Some(shaped.face);
    cluster.advance = advance;
    let glyphs = shaped
        .shaping
        .glyph_runs
        .into_iter()
        .flat_map(|run| run.glyphs)
        .collect::<Vec<_>>();
    ShapedPartial { cluster, glyphs }
}

/// 按原始可见行确定触发条件，选中候选后就地替换该行的范围与宽度。
fn plan_ellipsis_adjustment(
    prep: &ParagraphLayoutPrep,
    backend: &dyn FontBackend,
    plan: &mut LineBreakPlanningStageResult,
    config: &LineBreakerConfig,
    vertical: &LineVerticalGeometryStageResult,
) -> EllipsisAdjustment {
    let style = &prep.input.paragraph_style;
    let constraints = prep.input.constraints;
    let visible_count = vertical.height_limit.min(constraints.max_lines() as usize);
    let mut adjustment = EllipsisAdjustment::default();
    if visible_count == 0 {
        return adjustment;
    }
    let Some(measurement) = &config.measurement else {
        return adjustment;
    };
    let lines = &mut plan.line_solution.lines;
    let has_hidden_content = visible_count < lines.len()
        || constraints.hides_continuation(visible_count, vertical.line_bottom[visible_count - 1]);
    let mut inline = None;
    let mut block = None;
    for (index, line) in lines.iter_mut().take(visible_count).enumerate() {
        let (direction, marker, cache) = if index + 1 == visible_count
            && has_hidden_content
            && let Some(marker) = &style.block_ellipsis
        {
            (EllipsisDirection::Block, marker, &mut block)
        } else if !line.cluster_range.is_empty()
            && line.adjusted_width > line.measurement_limit
            && let Some(marker) = &style.inline_ellipsis
        {
            (EllipsisDirection::Inline, marker, &mut inline)
        } else {
            continue;
        };
        // 硬换行后的末尾空行没有正文测量记录，沿用网格内的非首行宽度。
        let limit = if line.cluster_range.is_empty() {
            prep.measure - plan.block_indent
        } else {
            line.measurement_limit
        };
        let budget = limit - marker.offset;
        if budget < 0.0 {
            continue;
        }
        let markers = cache.get_or_insert_with(|| EllipsisMeasurement::new(prep, backend, marker));
        let candidates = markers.candidates(line, config, direction);
        let selected = select_ellipsis_prefix(&candidates, |candidate| {
            let range = candidate.cluster_range;
            let retained = measurement.ellipsis_body_range(range);
            let gap = if retained.is_empty() {
                0.0
            } else {
                markers.leading_gap(candidate, retained.last())
            };
            let (body, partial) = if let Some(i) = candidate.partial_cluster {
                let (mut prefix, leading) = measurement.measure_before_partial_cluster(range);
                // 重塑片段的总推进量非负；剩余宽度为零时仍可能容纳零宽片段。
                if budget - (prefix.adjusted + leading) - gap < 0.0 {
                    return None;
                }
                let mut partial = shape_partial_cluster(prep, backend, i, candidate.end);
                partial.cluster.advance += leading;
                partial.cluster.leading_layout_advance += leading;
                prefix.natural += partial.cluster.advance;
                prefix.adjusted += partial.cluster.advance;
                (prefix, Some(partial))
            } else if range.is_empty() {
                (
                    MeasuredLine {
                        natural: 0.0,
                        adjusted: 0.0,
                    },
                    None,
                )
            } else {
                (
                    measurement.measure(range, LineEndReason::ParagraphEnd, f32::INFINITY, &[]),
                    None,
                )
            };
            let measured = markers.measure_if_fits(candidate, budget - body.adjusted - gap)?;
            Some((*candidate, partial, body, gap, measured.clone()))
        });
        if let Some((candidate, partial, body, gap, measured)) = selected {
            let range = candidate.cluster_range;
            let hidden_end = match direction {
                EllipsisDirection::Inline => line.source_range.end(),
                EllipsisDirection::Block => prep.text.scalar_len(),
            };
            let marker_style = markers.style(&candidate);
            line.source_range = TextRange::new(line.source_range.start(), candidate.end);
            line.cluster_range = range;
            line.natural_width = body.natural + gap + measured.advance;
            line.adjusted_width = body.adjusted + gap + measured.advance;
            line.hanging_cluster_indices.clear();
            line.repair = None;
            line.white_space_adjustments = if range.is_empty() {
                Vec::new()
            } else {
                measurement.adjustments(range, LineEndReason::ParagraphEnd, f32::INFINITY, &[])
            };
            adjustment.lines.resize(index + 1, None);
            adjustment.lines[index] = Some(Box::new(LineEllipsisGeometry {
                direction,
                hidden_range: TextRange::new(candidate.end, hidden_end),
                style_source: candidate.style_source,
                font_size: marker_style.font_size,
                baseline_shift: marker_style.baseline_shift,
                marker: measured,
                leading_gap: gap,
                offset: marker.offset,
            }));
            if let Some(partial) = partial {
                adjustment
                    .partial_glyphs
                    .insert(partial.cluster.range, partial.glyphs);
                adjustment
                    .partial_overrides
                    .push((range.last(), partial.cluster));
            }
        }
    }
    adjustment
}

fn resolve_auto_space_edge_trims(
    prep: &ParagraphLayoutPrep,
    lines: &[LineCandidate],
    push_in_raw_trims: &HashMap<i32, f32>,
    trims: &mut HashMap<i32, f32>,
) -> Vec<LineEdgeTrimDecisionInfo> {
    let auto_space_gap = prep.clreq_profile.auto_space.gap_em * prep.font_size;
    let mut decisions = Vec::new();
    for line in lines {
        if line.cluster_range.is_empty() {
            continue;
        }
        for adjustment in line.white_space_adjustments.iter().rev() {
            if matches!(
                adjustment.action,
                LineWhiteSpaceAction::RemoveAutoSpaceStart
                    | LineWhiteSpaceAction::RemoveAutoSpaceEnd
            ) {
                let cluster_index = adjustment.cluster_index;
                let side = if adjustment.action == LineWhiteSpaceAction::RemoveAutoSpaceStart {
                    LineEdgeTrimSide::Leading
                } else {
                    LineEdgeTrimSide::Trailing
                };
                add_amount(trims, cluster_index, adjustment.occupied_advance);
                decisions.push(LineEdgeTrimDecisionInfo {
                    line_range: line.source_range,
                    cluster_range: prep.natural_clusters[cluster_index as usize].range,
                    side,
                    trim_amount: adjustment.occupied_advance,
                    consumed_before: 0.0,
                    natural_glue: auto_space_gap,
                    reason: LineEdgeTrimReason::TextAutoSpaceLineEdgeTrim,
                });
            }
        }
        let trailing_index = line.cluster_range.last();
        if let Some(amount) = prep
            .attached_punctuation_trailing_glue_by_cluster
            .get(&trailing_index)
            .filter(|amount| **amount > 0.0)
        {
            add_amount(trims, trailing_index, *amount);
            decisions.push(LineEdgeTrimDecisionInfo {
                line_range: line.source_range,
                cluster_range: prep.natural_clusters[trailing_index as usize].range,
                side: LineEdgeTrimSide::Trailing,
                trim_amount: *amount,
                consumed_before: 0.0,
                natural_glue: *amount,
                reason: LineEdgeTrimReason::AttachedInlineVirtualBoundaryLineEndTrim,
            });
        }
        if line.end_reason == LineEndReason::AutoWrap {
            let trailing_index = line.cluster_range.last();
            let discardable = prep
                .inline_object_by_cluster_index
                .get(&trailing_index)
                .map_or(0.0, |object| {
                    object.trailing_boundary.line_end_discardable_advance
                });
            let consumed_before = push_in_raw_trims
                .get(&trailing_index)
                .copied()
                .unwrap_or(0.0)
                .min(discardable);
            let remaining = (discardable - consumed_before).max(0.0);
            if remaining > 0.0 {
                add_amount(trims, trailing_index, remaining);
                decisions.push(LineEdgeTrimDecisionInfo {
                    line_range: line.source_range,
                    cluster_range: prep.natural_clusters[trailing_index as usize].range,
                    side: LineEdgeTrimSide::Trailing,
                    trim_amount: remaining,
                    consumed_before,
                    natural_glue: discardable,
                    reason: LineEdgeTrimReason::InlineObjectLineEndDiscardableGlue,
                });
            }
        }
    }
    decisions
}

fn add_amount(target: &mut HashMap<i32, f32>, index: i32, amount: f32) {
    *target.entry(index).or_insert(0.0) += amount;
}
const CURRENT_LINE_TECHNICAL_BODY_STRETCH_LIMIT_EM: f32 = 0.0;
const TECHNICAL_STRETCH_EPSILON_PX: f32 = 0.001;
