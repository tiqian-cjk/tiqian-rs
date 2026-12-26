// 结果装配阶段：把行调整阶段的产出装配成 `LayoutResult`。
//
// 本文件只做装配，不做调整决策。行调整阶段给出最终的 cluster、注音与装饰几何，
// 这里把它们整理进 `LayoutOutput`（运行时数据）与 `LayoutResult.debug`
// （诊断记录，由 `debug-info` feature 控制是否编译）。

use crate::common::HashMap;
use alloc::{boxed::Box, vec::Vec};

use super::super::core::geometry::{ScalarOffset, Size, TextRange};
use super::super::core::int_range::IntRange;
#[cfg(feature = "debug-info")]
use super::super::core::layout_model::LayoutDebugInfo;
use super::super::core::layout_model::{
    Cluster, ClusterGeometryDecisionInfo, EmphasisDotGeometry, Glyph, GlyphRun,
    InlineObjectGeometry, LayoutOutput, LayoutResult, LineBox, LineEdgeTrimDecisionInfo,
    LineEndReason, LineWhiteSpaceDecisionInfo, ResolvedClusterGeometry, ResolvedFontMetrics,
    ResolvedFontRole,
};
use super::super::core::text_model::{LastLineAlignment, LayoutInput};
use super::super::shaping::font_backend::FontBackend;
use super::annotation_geometry_stage::{
    AnnotationGeometryRequest, AnnotationGeometryStageResult,
    resolve_annotation_geometry_with_bopomofo_cache,
};
use super::ellipsis::{LineEllipsisGeometry, empty_paragraph_ellipsis};
#[cfg(feature = "debug-info")]
use super::layout_debug_assembly::{LayoutDebugStageInput, build_layout_debug_info};
use super::line_break_planning_stage::{LineBreakPlanningStageResult, ParagraphLayoutPrep};
use super::line_geometry_stage::{
    LineVerticalGeometryStageResult, build_glyph_runs_into,
    build_line_boxes_with_trimmed_advances_into, resolve_line_vertical_geometry,
};
use super::white_space::LineWhiteSpaceAction;

/// 跨 `layout_into` 调用复用的结果容器。
#[derive(Default)]
pub(crate) struct LayoutReuse {
    pub(crate) clusters: Vec<Cluster>,
    pub(crate) glyph_runs: Vec<GlyphRun>,
    pub(crate) lines: Vec<LineBox>,
    pub(crate) layout: LayoutOutput,
}

impl LayoutReuse {
    pub(crate) fn from_result(result: &mut LayoutResult) -> Self {
        Self {
            clusters: core::mem::take(&mut result.clusters),
            glyph_runs: core::mem::take(&mut result.glyph_runs),
            lines: core::mem::take(&mut result.lines),
            layout: core::mem::take(&mut result.layout),
        }
    }
}

/// 行调整阶段交给装配阶段的全部产出。
pub struct LayoutAssemblyInput {
    /// 裁边后、两端对齐前的 cluster advance。
    pub trimmed_advances: Vec<f32>,
    /// 两端对齐后的最终 cluster。
    pub final_clusters: Vec<Cluster>,
    /// 两端对齐的 cluster 增量，注音几何需要。
    pub justify_delta_by_cluster: HashMap<i32, f32>,
    /// 行边缘 trim 决策，同时进入运行时数据与诊断记录。
    pub edge_trim_decisions: Vec<LineEdgeTrimDecisionInfo>,
    /// 最终几何，`resolved_advance` 已按 `final_clusters` 校正。
    pub resolved_clusters: Vec<ResolvedClusterGeometry>,
    /// 几何决策，`resolved_advance` 已按 `final_clusters` 校正。
    pub geometry_decisions: Vec<ClusterGeometryDecisionInfo>,
}

/// 装配一个段落结果。
pub struct LayoutAssemblyRequest<'a> {
    pub prep: &'a ParagraphLayoutPrep,
    pub plan: &'a LineBreakPlanningStageResult,
    pub input: LayoutAssemblyInput,
    /// 行高计算所需的亚像素行位置，按行索引取值。
    pub line_hyphen_advance_at: &'a dyn Fn(usize) -> f32,
    pub font_backend: &'a dyn FontBackend,
    /// P3 在调整前已按原始行解算出的行高几何，避免截断改变行高或重复整段测量。
    pub(crate) vertical_geometry: Option<LineVerticalGeometryStageResult>,
    /// 与行索引对齐，装配时将省略几何移入对应的行盒。
    pub(crate) ellipsis_lines: Vec<Option<Box<LineEllipsisGeometry>>>,
    /// 只覆盖本次截断重塑的簇，段落共享的字形索引保持不变。
    pub(crate) partial_glyphs: &'a HashMap<TextRange, Vec<Glyph>>,
    /// 诊断装配中与行调整内部状态无关的输入。
    #[cfg(feature = "debug-info")]
    pub debug_stage: LayoutDebugStageInput<'a>,
}

pub(crate) struct AssembledParagraph {
    size: Size,
    final_clusters: Vec<Cluster>,
    glyph_runs: Vec<GlyphRun>,
    lines: Vec<LineBox>,
    layout: LayoutOutput,
    pub(crate) trimmed_advances: Vec<f32>,
    pub(crate) justify_delta_by_cluster: HashMap<i32, f32>,
    #[cfg(feature = "debug-info")]
    debug: LayoutDebugInfo,
}

/// 装配段落结果。
///
/// `debug-info` 关闭时 `debug` 字段不存在，装配过程也不会触碰诊断数据。
pub fn assemble_paragraph_layout(request: LayoutAssemblyRequest<'_>) -> LayoutResult {
    let prep = request.prep;
    assemble_paragraph_parts(request, &mut LayoutReuse::default()).into_result(prep.input.clone())
}

impl AssembledParagraph {
    pub(crate) fn into_result(self, input: LayoutInput) -> LayoutResult {
        build_layout_result(
            input,
            self.size,
            self.final_clusters,
            self.glyph_runs,
            self.lines,
            self.layout,
            #[cfg(feature = "debug-info")]
            self.debug,
        )
    }
}

/// 返回独立的结果字段，借用结束后引擎可直接移入原输入。
pub(crate) fn assemble_paragraph_parts(
    request: LayoutAssemblyRequest<'_>,
    reuse: &mut LayoutReuse,
) -> AssembledParagraph {
    let LayoutAssemblyRequest {
        prep,
        plan,
        input,
        line_hyphen_advance_at,
        font_backend,
        vertical_geometry,
        mut ellipsis_lines,
        partial_glyphs,
        #[cfg(feature = "debug-info")]
        debug_stage,
    } = request;
    let input_ref = &prep.input;
    let line_solution = &plan.line_solution;
    let LayoutAssemblyInput {
        trimmed_advances,
        final_clusters,
        justify_delta_by_cluster,
        edge_trim_decisions,
        resolved_clusters,
        geometry_decisions,
    } = input;
    let mut glyph_runs = core::mem::take(&mut reuse.glyph_runs);
    build_glyph_runs_into(
        &final_clusters,
        &prep.open_type_features_by_cluster_range,
        &prep.shaped_glyphs_by_cluster_range,
        partial_glyphs,
        &prep.atom_class_by_range,
        &prep.font_resolutions,
        &mut glyph_runs,
    );
    let vertical_geometry = vertical_geometry.unwrap_or_else(|| {
        resolve_line_vertical_geometry(
            input_ref,
            prep.font_size,
            &prep.pinyin_spans,
            &prep.natural_clusters,
            line_solution,
            &prep.ruby_font_geometry_by_span,
            plan.existing_interline_space,
            plan.base_line_metrics,
            plan.base_face_height,
            plan.ruby_extent,
            &prep.inline_object_by_cluster_index,
            plan.base_ascent,
            plan.base_descent,
        )
    });
    let line_boxes = build_line_boxes_with_trimmed_advances_into(
        input_ref,
        line_solution,
        &trimmed_advances,
        &final_clusters,
        plan.first_line_indent,
        plan.block_indent,
        prep.measure,
        prep.grid_body_offset,
        &vertical_geometry.line_baseline,
        &vertical_geometry.line_top,
        &vertical_geometry.line_bottom,
        vertical_geometry.height_limit,
        &|index| line_hyphen_advance_at(index as usize),
        &prep.hyphen_glyphs,
        &mut ellipsis_lines,
        &mut reuse.lines,
        !cfg!(feature = "debug-info"),
    );
    let annotation_request = AnnotationGeometryRequest {
        input: input_ref,
        font_size: prep.font_size,
        inline_object_by_cluster_index: &prep.inline_object_by_cluster_index,
        line_solution,
        clreq_profile: &prep.clreq_profile,
        geometry_decisions: &geometry_decisions,
        auto_space_decisions: &prep.auto_space_decisions,
        visible_line_ranges: &line_boxes.visible_line_ranges,
        lines: &line_boxes.visible_lines,
        final_clusters: &final_clusters,
        cluster_roles: &prep.cluster_roles,
        justify_delta_by_cluster: &justify_delta_by_cluster,
        ruby_and_bopomofo_spread: &prep.ruby_and_bopomofo_spread,
        metric_decisions: &plan.metric_decisions,
        pinyin_spans: &prep.pinyin_spans,
        natural_clusters: &prep.natural_clusters,
        ruby_font_geometry_by_span: &prep.ruby_font_geometry_by_span,
        ruby_stack_gap: prep.ruby_stack_gap,
        base_ascent: plan.base_ascent,
        ruby_font_size: prep.ruby_font_size,
        ruby_font_weight: prep.ruby_font_weight,
        base_descent: plan.base_descent,
        bopomofo_font_weight_at: prep.bopomofo_font_weight_at.as_ref(),
        font_backend,
    };
    let annotation = resolve_annotation_geometry_with_bopomofo_cache(
        annotation_request,
        prep.bopomofo_shapes.as_deref(),
    );
    let widest_line = line_boxes
        .visible_lines
        .iter()
        .map(|line| line.indent + line.visual_width + line.hyphen_advance)
        .fold(0.0, f32::max);
    let total_height = line_boxes
        .visible_lines
        .last()
        .map(|line| line.bottom)
        .unwrap_or_else(|| {
            // 保留只设零行上限时的基础行高；高度本身不足首行时没有可见高度。
            let first_exceeds_height = vertical_geometry
                .line_bottom
                .first()
                .is_some_and(|&bottom| bottom > input_ref.constraints.max_height());
            if prep.text.is_empty() || first_exceeds_height {
                0.0
            } else {
                plan.base_line_metrics.height
            }
        });
    let size = Size {
        width: widest_line.min(input_ref.constraints.max_width()),
        height: total_height,
    };
    let mut layout = build_layout_output(
        prep,
        plan,
        &final_clusters,
        edge_trim_decisions,
        resolved_clusters,
        &annotation,
        &line_boxes.visible_lines,
        core::mem::take(&mut reuse.layout),
    );
    if prep.text.is_empty() {
        layout.empty_line = Some(build_empty_paragraph_line(prep, plan, font_backend));
    }
    #[cfg(feature = "debug-info")]
    let debug = build_paragraph_debug(
        debug_stage,
        prep,
        &annotation,
        &line_boxes,
        &vertical_geometry,
        geometry_decisions,
        &layout.line_edge_trims,
        &layout.white_space.line_adjustments,
    );
    let lines = line_boxes.visible_lines;
    AssembledParagraph {
        size,
        final_clusters,
        glyph_runs,
        lines,
        layout,
        trimmed_advances,
        justify_delta_by_cluster,
        #[cfg(feature = "debug-info")]
        debug,
    }
}

/// 构造函数式空段落的行盒几何，不进入 `LayoutResult.lines`。
///
/// 行高与基线来自 `line_metrics` 对空决策的默认值，缩进复用段首缩进与末行对齐规则，
/// 使空段光标、选区占位与 huozi 的空段编辑坐标保持一致。
fn build_empty_paragraph_line(
    prep: &ParagraphLayoutPrep,
    plan: &LineBreakPlanningStageResult,
    font_backend: &dyn FontBackend,
) -> LineBox {
    let base_indent = plan.first_line_indent;
    let limit = prep.measure - base_indent;
    let marker = empty_paragraph_ellipsis(prep, font_backend, limit, plan.base_line_metrics.height);
    let width = marker.as_ref().map_or(0.0, |m| m.marker.advance);
    let remaining = marker.as_ref().map_or(limit, |m| limit - m.offset - width);
    let alignment_inset = match prep.input.paragraph_style.last_line_alignment {
        LastLineAlignment::Start => 0.0,
        LastLineAlignment::Center => (remaining / 2.0).max(0.0),
        LastLineAlignment::End => remaining.max(0.0),
    };
    LineBox::builder(
        TextRange::new(ScalarOffset::ZERO, ScalarOffset::ZERO),
        IntRange::EMPTY,
        plan.base_line_metrics.baseline,
        0.0,
        plan.base_line_metrics.height,
        width,
        width,
        width,
    )
    .ellipsis(marker.map(Box::new))
    .indent(prep.grid_body_offset + base_indent + alignment_inset)
    .end_reason(LineEndReason::ParagraphEnd)
    .build()
}

/// 装配运行时数据。
///
/// 每个分组都从上游决策直接产出，不从诊断记录复制。
#[allow(clippy::too_many_arguments)]
fn build_layout_output(
    prep: &ParagraphLayoutPrep,
    plan: &LineBreakPlanningStageResult,
    final_clusters: &[Cluster],
    edge_trim_decisions: Vec<LineEdgeTrimDecisionInfo>,
    resolved_clusters: Vec<ResolvedClusterGeometry>,
    annotation: &AnnotationGeometryStageResult,
    visible_lines: &[LineBox],
    output: LayoutOutput,
) -> LayoutOutput {
    let LayoutOutput {
        mut font_roles,
        mut font_metrics,
        mut punctuation,
        mut spacing,
        mut annotations,
        mut decorations,
        mut inline_objects,
        mut white_space,
        ..
    } = output;
    font_roles.clear();
    if font_roles.capacity() < prep.font_resolutions.len() {
        font_roles.reserve_exact(prep.font_resolutions.len() - font_roles.len());
    }
    prep.for_each_sorted_font_resolution(|resolution| {
        // 与诊断记录保持一致：缺少选定候选证据的 resolution 不产出记录。
        if resolution.selected_attempt().is_some() {
            font_roles.push(ResolvedFontRole {
                range: resolution.range,
                role: resolution.role,
                face: resolution.face.clone(),
            });
        }
    });
    font_metrics.clear();
    if font_metrics.capacity() < plan.metric_decisions.len() {
        font_metrics.reserve_exact(plan.metric_decisions.len() - font_metrics.len());
    }
    font_metrics.extend(
        plan.metric_decisions
            .iter()
            .map(|decision| ResolvedFontMetrics {
                range: decision.range,
                face: decision.request.face.clone(),
                role: decision.request.role,
                ascent: decision.layout_metrics.ascent,
                descent: decision.layout_metrics.descent,
                baseline_class: decision.layout_metrics.baseline_class,
                metric_box: decision.layout_metrics.metric_box,
                source: decision.layout_metrics.source,
            }),
    );
    punctuation.clear();
    punctuation.extend_from_slice(&prep.punctuation_atoms);
    spacing.clear();
    spacing.extend(prep.spacing_plan.adjustments.iter().cloned());
    annotations.ruby.clear();
    annotations
        .ruby
        .extend(annotation.ruby_decisions.iter().cloned());
    annotations.bopomofo.clear();
    annotations
        .bopomofo
        .extend(annotation.bopomofo_decisions.iter().cloned());
    decorations.emphasis_dots.clear();
    decorations
        .emphasis_dots
        .extend(
            annotation
                .decoration_decisions
                .iter()
                .map(|decision| EmphasisDotGeometry {
                    cluster_range: decision.cluster_range,
                    kind: decision.kind,
                    id: decision.id,
                    applied: decision.applied,
                    anchor_x: decision.anchor_x,
                    anchor_y: decision.anchor_y,
                    dot_diameter: decision.dot_diameter,
                }),
        );
    decorations.segments.clear();
    decorations
        .segments
        .extend(annotation.decoration_segments.iter().cloned());
    inline_objects.clear();
    // 诊断保留整段的对象决策，运行时几何只引用可见行内的对象。
    inline_objects.extend(
        annotation
            .inline_object_decisions
            .iter()
            .filter_map(|decision| {
                let line = visible_lines.get(decision.line_index as usize)?;
                if !line.cluster_range.contains(decision.cluster_index) {
                    return None;
                }
                Some(InlineObjectGeometry {
                    range: decision.range,
                    cluster_index: decision.cluster_index,
                    line_index: decision.line_index,
                    advance: decision.advance,
                    ascent: decision.ascent,
                    descent: decision.descent,
                })
            }),
    );
    white_space.units.clear();
    white_space.units.extend(
        prep.natural_clusters
            .iter()
            .filter_map(|cluster| prep.white_space_units.get(&cluster.range).copied()),
    );
    white_space.line_adjustments.clear();
    resolve_line_white_space_into(
        &plan.line_solution.lines,
        final_clusters,
        visible_lines,
        &mut white_space.line_adjustments,
    );
    white_space.auto_space.clear();
    white_space
        .auto_space
        .extend_from_slice(&prep.auto_space_decisions);
    LayoutOutput {
        has_hidden_lines: visible_lines.len() < plan.line_solution.lines.len()
            || visible_lines
                .last()
                .is_some_and(|line| line.bottom > prep.input.constraints.max_height()),
        font_roles,
        font_metrics,
        clusters: resolved_clusters,
        punctuation,
        spacing,
        line_edge_trims: edge_trim_decisions,
        annotations,
        decorations,
        inline_objects,
        white_space,
        empty_line: None,
    }
}

/// 逐行空白几何。运行时数据与诊断记录共用这一份计算。
pub fn resolve_line_white_space(
    lines: &[super::line_optimization::LineCandidate],
    final_clusters: &[Cluster],
) -> Vec<LineWhiteSpaceDecisionInfo> {
    let mut out = Vec::new();
    resolve_line_white_space_into(lines, final_clusters, &[], &mut out);
    out
}

fn resolve_line_white_space_into(
    lines: &[super::line_optimization::LineCandidate],
    final_clusters: &[Cluster],
    visible_lines: &[LineBox],
    out: &mut Vec<LineWhiteSpaceDecisionInfo>,
) {
    out.clear();
    for (index, line) in lines.iter().enumerate() {
        for adjustment in &line.white_space_adjustments {
            let mut adjustment = *adjustment;
            if adjustment.action == LineWhiteSpaceAction::ResolveTab {
                adjustment.occupied_advance =
                    final_clusters[adjustment.cluster_index as usize].advance;
            }
            if matches!(
                adjustment.action,
                LineWhiteSpaceAction::HangEnd | LineWhiteSpaceAction::ConditionallyHangEnd
            ) {
                continue;
            }
            out.push(LineWhiteSpaceDecisionInfo {
                line_index: index as i32,
                line_range: line.source_range,
                adjustment,
            });
        }
        if visible_lines
            .get(index)
            .is_some_and(|line| line.ellipsis.is_some())
        {
            continue;
        }
        if let Some(measurement) = &line.measurement {
            for adjustment in measurement.final_hanging_adjustments(
                line.cluster_range,
                line.end_reason,
                line.measurement_limit,
                final_clusters,
            ) {
                out.push(LineWhiteSpaceDecisionInfo {
                    line_index: index as i32,
                    line_range: line.source_range,
                    adjustment,
                });
            }
        }
    }
}

/// 装配诊断记录。仅在 `debug-info` 开启时编译。
///
/// 所有引用共用同一个生命周期，回填的字段都与 `stage` 同寿命。
#[cfg(feature = "debug-info")]
#[allow(clippy::too_many_arguments)]
fn build_paragraph_debug<'a>(
    mut stage: LayoutDebugStageInput<'a>,
    prep: &'a ParagraphLayoutPrep,
    annotation: &'a AnnotationGeometryStageResult,
    line_boxes: &'a super::line_geometry_stage::LineBoxStageResult,
    vertical_geometry: &super::line_geometry_stage::LineVerticalGeometryStageResult,
    geometry_decisions: Vec<ClusterGeometryDecisionInfo>,
    edge_trim_decisions: &[LineEdgeTrimDecisionInfo],
    white_space_adjustments: &[LineWhiteSpaceDecisionInfo],
) -> LayoutDebugInfo {
    stage.geometry_decisions = geometry_decisions;
    stage.edge_trim_decisions = edge_trim_decisions.to_vec();
    stage.laid_out_lines = &line_boxes.laid_out_lines;
    stage.max_lines_decision = line_boxes.max_lines_decision.clone();
    stage.decoration_decisions = annotation.decoration_decisions.clone();
    stage.decoration_segments = annotation.decoration_segments.clone();
    stage.ruby_decisions = annotation.ruby_decisions.clone();
    stage.bopomofo_decisions = annotation.bopomofo_decisions.clone();
    stage.inline_object_decisions = &annotation.inline_object_decisions;
    stage.ruby_line_height_decision = vertical_geometry.ruby_line_height_decision.clone();
    stage.inline_object_line_height_decision =
        vertical_geometry.inline_object_line_height_decision.clone();
    let mut debug = build_layout_debug_info(stage);
    debug.white_space_units = prep
        .natural_clusters
        .iter()
        .filter_map(|cluster| prep.white_space_units.get(&cluster.range).copied())
        .collect();
    debug.line_white_space_adjustments = white_space_adjustments.to_vec();
    debug
}

/// 按 feature 决定结果是否携带诊断记录。
#[cfg(feature = "debug-info")]
fn build_layout_result(
    input: super::super::core::text_model::LayoutInput,
    size: Size,
    clusters: Vec<Cluster>,
    glyph_runs: Vec<super::super::core::layout_model::GlyphRun>,
    lines: Vec<super::super::core::layout_model::LineBox>,
    layout: LayoutOutput,
    debug: LayoutDebugInfo,
) -> LayoutResult {
    LayoutResult::with_layout_and_debug(input, size, clusters, glyph_runs, lines, layout, debug)
}

#[cfg(not(feature = "debug-info"))]
fn build_layout_result(
    input: super::super::core::text_model::LayoutInput,
    size: Size,
    clusters: Vec<Cluster>,
    glyph_runs: Vec<super::super::core::layout_model::GlyphRun>,
    lines: Vec<super::super::core::layout_model::LineBox>,
    layout: LayoutOutput,
) -> LayoutResult {
    LayoutResult::with_layout(input, size, clusters, glyph_runs, lines, layout)
}
