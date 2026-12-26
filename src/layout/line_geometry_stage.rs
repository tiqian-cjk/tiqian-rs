// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/layout/LineGeometryStage.kt

use crate::common::HashMap;
use alloc::{boxed::Box, string::String, vec, vec::Vec};

use super::super::clreq::clreq_profile::PunctuationClass;
use super::super::core::geometry::TextRange;
use super::super::core::int_range::IntRange;
use super::super::core::layout_model::{
    Cluster, Glyph, GlyphRun, InlineObjectLineHeightDecisionInfo, InlineObjectLineHeightReason,
    LineBox, LineEndReason, MaxLinesDecisionInfo, RubyLineHeightDecisionInfo, RubyLineHeightReason,
};
#[cfg(feature = "debug-info")]
use super::super::core::text::Text;
use super::super::core::text_model::{
    DEFAULT_INLINE_OBJECT_MINIMUM_CLEARANCE_EM, InlineObjectSpan, LastLineAlignment, LayoutInput,
    RubyLineHeightMode, RubySpan,
};
use super::super::font::font_metrics::{FontMetricsRequest, MetricBox};
use super::super::font::font_policy::{LayoutFontMetrics, RawFontMetrics};
use super::super::shaping::font_backend::FontResolution;
use super::annotation_geometry_stage::RubyFontGeometry;
use super::ellipsis::LineEllipsisGeometry;
use super::line_optimization::LineSolution;
use super::paragraph_shaping_stage::{append_glyphs_with_cluster_range, is_inline_object_cluster};
use super::punctuation_geometry_ledger::cluster_index_range_for;

const EMPTY_PARAGRAPH_BASELINE_RATIO: f32 = 0.75;

#[derive(Clone, Debug, PartialEq)]
pub struct LineBoxStageResult {
    pub laid_out_lines: Vec<LineBox>,
    pub visible_lines: Vec<LineBox>,
    pub max_lines_decision: Option<MaxLinesDecisionInfo>,
    pub visible_line_ranges: Vec<IntRange>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct LineVerticalGeometryStageResult {
    pub ruby_line_height_decision: Option<RubyLineHeightDecisionInfo>,
    pub inline_object_line_height_decision: Option<InlineObjectLineHeightDecisionInfo>,
    pub line_baseline: Vec<f32>,
    pub line_top: Vec<f32>,
    pub line_bottom: Vec<f32>,
    pub(crate) height_limit: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterMetricDecision {
    pub range: super::super::core::geometry::TextRange,
    #[cfg(feature = "debug-info")]
    pub source_text: Text,
    pub request: FontMetricsRequest,
    pub raw_metrics: RawFontMetrics,
    pub layout_metrics: LayoutFontMetrics,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedLineMetrics {
    pub baseline: f32,
    pub height: f32,
    pub extra_leading: f32,
}

/// 块省略只取完整行，否则保留与容器相交的末行供渲染器裁剪。
/// 只需查到行数上限后的第一行，便能区分两个限制同时生效的情况。
fn resolve_height_line_limit(input: &LayoutInput, line_top: &[f32], line_bottom: &[f32]) -> usize {
    let max_height = input.constraints.max_height();
    if max_height.is_finite() {
        let end = line_bottom
            .len()
            .min(input.constraints.max_lines() as usize + 1);
        if input.paragraph_style.block_ellipsis.is_some() {
            line_bottom[..end].partition_point(|&bottom| bottom <= max_height)
        } else {
            line_top[..end].partition_point(|&top| top < max_height)
        }
    } else {
        line_bottom.len()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_line_boxes(
    input: &LayoutInput,
    line_solution: &LineSolution,
    trimmed_clusters: &[Cluster],
    final_clusters: &[Cluster],
    first_line_indent: f32,
    block_indent: f32,
    measure: f32,
    grid_body_offset: f32,
    line_baseline: &[f32],
    line_top: &[f32],
    line_bottom: &[f32],
    line_hyphen_advance_at: &dyn Fn(i32) -> f32,
    hyphen_glyphs: &[Glyph],
) -> LineBoxStageResult {
    let trimmed_advances: Vec<f32> = trimmed_clusters
        .iter()
        .map(|cluster| cluster.advance)
        .collect();
    let mut laid_out_lines = Vec::new();
    build_line_boxes_with_trimmed_advances_into(
        input,
        line_solution,
        &trimmed_advances,
        final_clusters,
        first_line_indent,
        block_indent,
        measure,
        grid_body_offset,
        line_baseline,
        line_top,
        line_bottom,
        resolve_height_line_limit(input, line_top, &line_bottom[..line_solution.lines.len()]),
        line_hyphen_advance_at,
        hyphen_glyphs,
        &mut [],
        &mut laid_out_lines,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_line_boxes_with_trimmed_advances_into(
    input: &LayoutInput,
    line_solution: &LineSolution,
    trimmed_advances: &[f32],
    final_clusters: &[Cluster],
    first_line_indent: f32,
    block_indent: f32,
    measure: f32,
    grid_body_offset: f32,
    line_baseline: &[f32],
    line_top: &[f32],
    line_bottom: &[f32],
    height_limit: usize,
    line_hyphen_advance_at: &dyn Fn(i32) -> f32,
    hyphen_glyphs: &[Glyph],
    ellipsis_lines: &mut [Option<Box<LineEllipsisGeometry>>],
    laid_out_lines: &mut Vec<LineBox>,
    move_visible: bool,
) -> LineBoxStageResult {
    let total_lines = line_solution.lines.len();
    let line_limit = input.constraints.max_lines() as usize;
    let visible_count = line_limit.min(height_limit);
    // 诊断和公开阶段需要全部行；普通装配只保留可见行。
    let count = if move_visible {
        visible_count
    } else {
        total_lines
    };
    laid_out_lines.clear();
    laid_out_lines.reserve_exact(count);
    for (line_index, candidate) in line_solution.lines.iter().take(count).enumerate() {
        let marker = ellipsis_lines.get_mut(line_index).and_then(Option::take);
        let ellipsis = marker.as_deref();
        let marker_advance = ellipsis.map_or(0.0, |value| value.leading_gap + value.marker.advance);
        // 空行归一为正零；悬挂仅从测量扣除，最终 advance 保留。标记之后不再沿用原行尾悬挂。
        let white_space_hang: f32 = if ellipsis.is_some() {
            0.0
        } else {
            candidate.measurement.as_ref().map_or_else(
                || {
                    candidate
                        .white_space_adjustments
                        .iter()
                        .map(|record| record.hanging_advance)
                        .sum()
                },
                |measurement| {
                    measurement.final_hanging_advance_from_advances(
                        candidate.cluster_range,
                        candidate.end_reason,
                        candidate.measurement_limit,
                        trimmed_advances,
                    )
                },
            )
        };
        let adjusted_width: f32 = (candidate
            .cluster_range
            .into_iter()
            .filter(|index| !candidate.hanging_cluster_indices.contains(index))
            .map(|index| trimmed_advances[index as usize])
            .sum::<f32>()
            + marker_advance
            - white_space_hang)
            .max(0.0);
        let visual_width: f32 = candidate
            .cluster_range
            .into_iter()
            .map(|index| final_clusters[index as usize].advance)
            .sum::<f32>()
            + marker_advance;
        let hanging_punctuation_advance: f32 = if ellipsis.is_some() {
            0.0
        } else {
            candidate
                .hanging_cluster_indices
                .iter()
                .map(|index| final_clusters[*index as usize].advance)
                .sum::<f32>()
        };
        let final_white_space_hang = if ellipsis.is_some() {
            0.0
        } else {
            candidate
                .measurement
                .as_ref()
                .map_or(white_space_hang, |measurement| {
                    measurement.final_hanging_advance(
                        candidate.cluster_range,
                        candidate.end_reason,
                        candidate.measurement_limit,
                        final_clusters,
                    )
                })
        };
        let alignment_width =
            (visual_width - hanging_punctuation_advance - final_white_space_hang).max(0.0);
        let drawable = ellipsis.is_some()
            || (!candidate.cluster_range.is_empty()
                && candidate
                    .cluster_range
                    .into_iter()
                    .any(|index| !final_clusters[index as usize].display_text.is_empty()));
        let first_line = if candidate.cluster_range.is_empty() {
            line_index == 0
        } else {
            candidate.cluster_range.first() == 0
        };
        let base_indent = if !drawable {
            0.0
        } else if first_line {
            first_line_indent
        } else {
            block_indent
        };
        let hyphen_advance = if ellipsis.is_some() {
            0.0
        } else {
            line_hyphen_advance_at(line_index as i32)
        };
        let limit = measure - base_indent;
        let alignment_limit = ellipsis.map_or(limit, |value| limit - value.offset);
        let alignment_inset = if candidate.end_reason == LineEndReason::AutoWrap {
            0.0
        } else {
            match input.paragraph_style.last_line_alignment {
                LastLineAlignment::Start => 0.0,
                LastLineAlignment::Center => ((alignment_limit - alignment_width) / 2.0).max(0.0),
                LastLineAlignment::End => (alignment_limit - alignment_width).max(0.0),
            }
        };
        laid_out_lines.push(
            LineBox::builder(
                candidate.source_range,
                candidate.cluster_range,
                line_baseline[line_index],
                line_top[line_index],
                line_bottom[line_index],
                candidate.natural_width,
                adjusted_width,
                visual_width,
            )
            .alignment_width(alignment_width)
            .hanging_punctuation_advance(hanging_punctuation_advance)
            .indent(grid_body_offset + base_indent + alignment_inset)
            .end_reason(candidate.end_reason)
            .hyphen_advance(hyphen_advance)
            .hyphen_glyphs(if hyphen_advance > 0.0 {
                hyphen_glyphs.to_vec()
            } else {
                Vec::new()
            })
            .ellipsis(marker)
            .build(),
        );
    }
    let visible_lines = if move_visible {
        core::mem::take(laid_out_lines)
    } else {
        laid_out_lines[..visible_count].to_vec()
    };
    let max_lines_decision = (visible_count < total_lines).then(|| {
        let mut info = MaxLinesDecisionInfo::new(total_lines as i32, visible_count as i32);
        if height_limit < line_limit {
            info.reason = "MaxHeightLineTruncation";
        } else if height_limit == line_limit {
            info.reason = "MaxLinesAndHeightLineTruncation";
        }
        info
    });
    let visible_line_ranges = line_solution
        .lines
        .iter()
        .take(visible_lines.len())
        .map(|line| line.cluster_range)
        .collect();
    LineBoxStageResult {
        laid_out_lines: core::mem::take(laid_out_lines),
        visible_lines,
        max_lines_decision,
        visible_line_ranges,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_line_vertical_geometry(
    input: &LayoutInput,
    font_size: f32,
    pinyin_spans: &[RubySpan],
    natural_clusters: &[Cluster],
    line_solution: &LineSolution,
    ruby_font_geometry_by_span: &HashMap<RubySpan, RubyFontGeometry>,
    existing_interline_space: f32,
    base_line_metrics: ResolvedLineMetrics,
    base_face_height: f32,
    ruby_extent: f32,
    inline_object_by_cluster_index: &HashMap<i32, InlineObjectSpan>,
    base_ascent: f32,
    base_descent: f32,
) -> LineVerticalGeometryStageResult {
    // 无注音且无行内对象时，所有逐行修正项都为零；直接生成等距行高几何，跳过逐行
    // SmallVec 和临时决策容器，保持与通用路径相同的 baseline/top/bottom 计算。
    if pinyin_spans.is_empty()
        && inline_object_by_cluster_index.is_empty()
        && existing_interline_space >= 0.0
        && base_line_metrics.baseline >= 0.0
        && base_ascent >= 0.0
        && base_descent >= 0.0
    {
        let line_count = line_solution.lines.len();
        let base_bottom = base_line_metrics.height - base_line_metrics.baseline;
        let mut line_baseline = Vec::with_capacity(line_count);
        let mut line_top = Vec::with_capacity(line_count);
        let mut line_bottom = Vec::with_capacity(line_count);
        // 与通用路径逐行相加的舍入顺序一致，边界使用两条实际基线之差。
        let mut baseline = base_line_metrics.baseline;
        let mut top = 0.0;
        for index in 0..line_count {
            let next = baseline + base_line_metrics.height;
            let extent = if index + 1 == line_count {
                base_bottom.max(0.0)
            } else {
                resolve_inline_object_line_boundary_extent(
                    base_bottom,
                    base_descent,
                    next - baseline,
                    base_ascent,
                )
            };
            line_baseline.push(baseline);
            line_top.push(top);
            top = baseline + extent;
            line_bottom.push(top);
            baseline = next;
        }
        return LineVerticalGeometryStageResult {
            ruby_line_height_decision: None,
            inline_object_line_height_decision: None,
            line_baseline,
            height_limit: resolve_height_line_limit(input, &line_top, &line_bottom),
            line_top,
            line_bottom,
        };
    }
    let pinyin_ranges: Vec<_> = pinyin_spans
        .iter()
        .filter_map(|ruby| {
            cluster_index_range_for(natural_clusters, ruby.base_range).map(|range| (ruby, range))
        })
        .collect();
    let per_line_ruby_extent: smallvec::SmallVec<[f32; 4]> = line_solution
        .lines
        .iter()
        .map(|line| {
            pinyin_ranges
                .iter()
                .filter_map(|(ruby, (first, last))| {
                    (*first <= line.cluster_range.last() && *last >= line.cluster_range.first())
                        .then(|| {
                            ruby_font_geometry_by_span
                                .get(*ruby)
                                .map(|geometry| geometry.required_extent)
                        })
                        .flatten()
                })
                .fold(0.0, f32::max)
        })
        .collect();
    let per_line_ruby_deficit: smallvec::SmallVec<[f32; 4]> = per_line_ruby_extent
        .iter()
        .map(|extent| (extent - existing_interline_space).max(0.0))
        .collect();
    let paragraph_ruby_deficit = per_line_ruby_deficit.iter().copied().fold(0.0, f32::max);
    let line_ruby_top_extra = match input.paragraph_style.ruby_line_height_mode {
        RubyLineHeightMode::PerLine => per_line_ruby_deficit,
        RubyLineHeightMode::UniformParagraph => {
            smallvec::smallvec![paragraph_ruby_deficit; line_solution.lines.len()]
        }
    };
    let line_ruby_interline_demand = match input.paragraph_style.ruby_line_height_mode {
        RubyLineHeightMode::PerLine => per_line_ruby_extent.clone(),
        RubyLineHeightMode::UniformParagraph => {
            smallvec::smallvec![
                per_line_ruby_extent.iter().copied().fold(0.0, f32::max);
                line_solution.lines.len()
            ]
        }
    };
    let ruby_line_height_decision =
        (!pinyin_spans.is_empty()).then(|| RubyLineHeightDecisionInfo {
            mode: input.paragraph_style.ruby_line_height_mode,
            base_line_height: base_line_metrics.height,
            base_face_height,
            ruby_extent,
            available_interline_space: existing_interline_space,
            max_extra: line_ruby_top_extra.iter().copied().fold(0.0, f32::max),
            line_extras: line_ruby_top_extra.iter().copied().collect(),
            expanded_line_indices: line_ruby_top_extra
                .iter()
                .enumerate()
                .filter_map(|(index, value)| (*value > 0.0).then_some(index as i32))
                .collect(),
            reason: if line_ruby_top_extra.iter().any(|value| *value > 0.0) {
                RubyLineHeightReason::ConditionalRubyLineHeight
            } else {
                RubyLineHeightReason::ExistingInterlineSpaceFitsRuby
            },
        });
    let line_object_ascent: smallvec::SmallVec<[f32; 4]> = line_solution
        .lines
        .iter()
        .map(|line| {
            line.cluster_range
                .into_iter()
                .filter_map(|index| {
                    inline_object_by_cluster_index
                        .get(&index)
                        .map(|object| object.ascent)
                })
                .fold(0.0, f32::max)
        })
        .collect();
    let line_object_descent: smallvec::SmallVec<[f32; 4]> = line_solution
        .lines
        .iter()
        .map(|line| {
            line.cluster_range
                .into_iter()
                .filter_map(|index| {
                    inline_object_by_cluster_index
                        .get(&index)
                        .map(|object| object.descent)
                })
                .fold(0.0, f32::max)
        })
        .collect();
    let top_intrusion: smallvec::SmallVec<[f32; 4]> = line_object_ascent
        .iter()
        .map(|ascent| (ascent - base_ascent).max(0.0))
        .collect();
    let bottom_intrusion: smallvec::SmallVec<[f32; 4]> = line_object_descent
        .iter()
        .map(|descent| (descent - base_descent).max(0.0))
        .collect();
    let minimum_clearance_em = input.paragraph_style.inline_object_minimum_clearance_em;
    let minimum_clearance = if inline_object_by_cluster_index.is_empty() {
        0.
    } else if minimum_clearance_em.is_finite() && minimum_clearance_em >= 0. {
        minimum_clearance_em * font_size
    } else {
        log::warn!("invalid inline object minimum clearance; using default clearance");
        DEFAULT_INLINE_OBJECT_MINIMUM_CLEARANCE_EM * font_size
    };
    let base_top = base_line_metrics.baseline;
    let base_bottom = base_line_metrics.height - base_line_metrics.baseline;
    let combined_extra: smallvec::SmallVec<[f32; 4]> = (0..line_solution.lines.len())
        .map(|index| {
            if index == 0 {
                line_ruby_top_extra[index].max((line_object_ascent[index] - base_top).max(0.0))
            } else {
                let top_demand = line_ruby_interline_demand[index].max(top_intrusion[index]);
                let intrudes = bottom_intrusion[index - 1] > 0.0
                    || (top_intrusion[index] > 0.0
                        && top_intrusion[index] >= line_ruby_interline_demand[index]);
                (bottom_intrusion[index - 1]
                    + top_demand
                    + if intrudes { minimum_clearance } else { 0.0 }
                    - existing_interline_space)
                    .max(0.0)
            }
        })
        .collect();
    let object_extra: smallvec::SmallVec<[f32; 4]> = combined_extra
        .iter()
        .zip(&line_ruby_top_extra)
        .map(|(combined, ruby)| (combined - ruby).max(0.0))
        .collect();
    let mut line_baseline = vec![0.0; line_solution.lines.len()];
    if !line_baseline.is_empty() {
        line_baseline[0] = base_line_metrics.baseline + combined_extra[0];
        for index in 1..line_baseline.len() {
            line_baseline[index] =
                line_baseline[index - 1] + base_line_metrics.height + combined_extra[index];
        }
    }
    let mut line_top = vec![0.0; line_solution.lines.len()];
    let mut line_bottom = vec![0.0; line_solution.lines.len()];
    let mut boundary_shifts_after = vec![0.0; line_solution.lines.len().saturating_sub(1)];
    for index in 0..line_solution.lines.len().saturating_sub(1) {
        let boundary_extent = resolve_inline_object_line_boundary_extent(
            base_bottom,
            base_descent.max(line_object_descent[index]),
            line_baseline[index + 1] - line_baseline[index],
            base_ascent.max(line_object_ascent[index + 1]),
        );
        let nominal = line_baseline[index] + base_bottom;
        let boundary = line_baseline[index] + boundary_extent;
        line_bottom[index] = boundary;
        line_top[index + 1] = boundary;
        boundary_shifts_after[index] = boundary - nominal;
    }
    let trailing_extra = line_object_descent
        .last()
        .map_or(0.0, |descent| (descent - base_bottom).max(0.0));
    if let Some(last) = line_bottom.len().checked_sub(1) {
        line_bottom[last] = line_baseline[last] + base_bottom + trailing_extra;
    }
    let inline_object_line_height_decision =
        (!inline_object_by_cluster_index.is_empty()).then(|| {
            let expanded: Vec<_> = object_extra
                .iter()
                .enumerate()
                .filter_map(|(index, value)| (*value > 0.0).then_some(index as i32))
                .collect();
            InlineObjectLineHeightDecisionInfo {
                base_line_height: base_line_metrics.height,
                base_face_ascent: base_ascent,
                base_face_descent: base_descent,
                available_interline_space: existing_interline_space,
                minimum_clearance,
                line_ascents: line_object_ascent.into_iter().collect(),
                line_descents: line_object_descent.into_iter().collect(),
                line_extras: object_extra.into_iter().collect(),
                boundary_shifts_after,
                trailing_extra,
                expanded_line_indices: expanded.clone(),
                reason: if expanded.is_empty() && trailing_extra == 0.0 {
                    InlineObjectLineHeightReason::ExistingInterlineSpaceFitsInlineObjects
                } else {
                    InlineObjectLineHeightReason::InlineObjectInterlineCollision
                },
            }
        });
    LineVerticalGeometryStageResult {
        ruby_line_height_decision,
        inline_object_line_height_decision,
        line_baseline,
        height_limit: resolve_height_line_limit(input, &line_top, &line_bottom),
        line_top,
        line_bottom,
    }
}

pub fn line_metrics(
    decisions: &[ClusterMetricDecision],
    explicit_line_height: Option<f32>,
    default_line_height: f32,
    spacing_floor: f32,
) -> ResolvedLineMetrics {
    if decisions.is_empty() {
        let height = explicit_line_height.unwrap_or(default_line_height);
        return ResolvedLineMetrics {
            baseline: height * EMPTY_PARAGRAPH_BASELINE_RATIO,
            height,
            extra_leading: 0.0,
        };
    }
    let mut has_ideographic = false;
    let mut ideo_ascent = f32::NEG_INFINITY;
    let mut ideo_descent = f32::NEG_INFINITY;
    let mut all_ascent = f32::NEG_INFINITY;
    let mut all_descent = f32::NEG_INFINITY;
    for decision in decisions {
        let a = decision.layout_metrics.ascent;
        let d = decision.layout_metrics.descent;
        all_ascent = all_ascent.max(a);
        all_descent = all_descent.max(d);
        if decision.layout_metrics.metric_box == MetricBox::IdeographicEmBox {
            has_ideographic = true;
            ideo_ascent = ideo_ascent.max(a);
            ideo_descent = ideo_descent.max(d);
        }
    }
    let (ascent, descent) = if has_ideographic {
        (ideo_ascent, ideo_descent)
    } else {
        (all_ascent, all_descent)
    };
    let natural_height = ascent + descent;
    let height = explicit_line_height
        .unwrap_or(default_line_height)
        .max(natural_height + spacing_floor);
    let extra_leading = (height - natural_height).max(0.0);
    ResolvedLineMetrics {
        baseline: extra_leading / 2.0 + ascent,
        height,
        extra_leading,
    }
}

pub fn renderable_glyph_run_clusters<'a>(
    clusters: &'a [Cluster],
    open_type_features_by_cluster_range: &HashMap<
        super::super::core::geometry::TextRange,
        Vec<String>,
    >,
) -> Vec<Vec<&'a Cluster>> {
    let mut groups: Vec<Vec<&'a Cluster>> = Vec::new();
    for cluster in clusters
        .iter()
        .filter(|cluster| !cluster.display_text.is_empty() && !is_inline_object_cluster(cluster))
    {
        if let Some(current) = groups.last_mut()
            && current.last().is_some_and(|previous| {
                previous.font_face == cluster.font_face
                    && previous.range.end() == cluster.range.start()
                    && open_type_features_by_cluster_range
                        .get(&previous.range)
                        .map(Vec::as_slice)
                        .unwrap_or(&[])
                        == open_type_features_by_cluster_range
                            .get(&cluster.range)
                            .map(Vec::as_slice)
                            .unwrap_or(&[])
            })
        {
            current.push(cluster);
        } else {
            groups.push(vec![cluster]);
        }
    }
    groups
}

pub fn resolve_inline_object_line_boundary_extent(
    nominal_boundary_extent: f32,
    current_content_bottom_extent: f32,
    baseline_distance: f32,
    next_content_top_extent: f32,
) -> f32 {
    nominal_boundary_extent.clamp(
        current_content_bottom_extent,
        current_content_bottom_extent.max(baseline_distance - next_content_top_extent),
    )
}

/// 把最终 cluster 组装成可绘制的 glyph run。
///
/// 数据全部来自已解析的 cluster 与 shaping 结果，不读取布局阶段状态，
/// 因此放在行几何阶段而不是行调整阶段。
pub fn build_glyph_runs(
    final_clusters: &[Cluster],
    open_type_features_by_cluster_range: &HashMap<TextRange, Vec<String>>,
    shaped_glyphs_by_cluster_range: &HashMap<TextRange, Vec<Glyph>>,
    atom_class_by_range: &HashMap<TextRange, PunctuationClass>,
    font_resolutions: &HashMap<TextRange, FontResolution>,
) -> Vec<GlyphRun> {
    let mut runs = Vec::with_capacity(1);
    build_glyph_runs_into(
        final_clusters,
        open_type_features_by_cluster_range,
        shaped_glyphs_by_cluster_range,
        &HashMap::new(),
        atom_class_by_range,
        font_resolutions,
        &mut runs,
    );
    runs
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_glyph_runs_into(
    final_clusters: &[Cluster],
    open_type_features_by_cluster_range: &HashMap<TextRange, Vec<String>>,
    shaped_glyphs_by_cluster_range: &HashMap<TextRange, Vec<Glyph>>,
    partial_glyphs: &HashMap<TextRange, Vec<Glyph>>,
    atom_class_by_range: &HashMap<TextRange, PunctuationClass>,
    font_resolutions: &HashMap<TextRange, FontResolution>,
    runs: &mut Vec<GlyphRun>,
) {
    // 按原顺序覆盖 run，避免将短 run 的容量交给长 run。
    let mut written = 0;
    let mut run_clusters: smallvec::SmallVec<[&Cluster; 2]> = smallvec::SmallVec::new();
    let mut run_features: &[String] = &[];
    let has_features = !open_type_features_by_cluster_range.is_empty();
    let has_atoms = !atom_class_by_range.is_empty();

    let mut flush_run = |clusters: &[&Cluster], features: &[String]| {
        if clusters.is_empty() {
            return;
        }
        let face = clusters[0].font_face.clone().or_else(|| {
            font_resolutions
                .values()
                .find(|resolution| {
                    resolution.range.start() <= clusters[0].range.start()
                        && resolution.range.end() >= clusters[clusters.len() - 1].range.end()
                })
                .map(|resolution| resolution.face.clone())
        });
        let Some(face) = face else {
            log::warn!("renderable glyph run lacks font face; skipping glyph run");
            return;
        };
        let open_type_features = if features.is_empty() {
            Vec::new()
        } else {
            features.to_vec()
        };
        let mut glyphs = runs
            .get_mut(written)
            .map(|run| core::mem::take(&mut run.glyphs))
            .unwrap_or_default();
        glyphs.clear();
        if glyphs.capacity() < clusters.len() {
            glyphs.reserve_exact(clusters.len() - glyphs.len());
        }
        let mut advance = 0.0;
        for (fallback_id, cluster) in clusters.iter().enumerate() {
            advance += cluster.advance;
            if let Some(shaped) = shaped_glyphs_by_cluster_range
                .get(&cluster.range)
                .or_else(|| partial_glyphs.get(&cluster.range))
            {
                let start = glyphs.len();
                append_glyphs_with_cluster_range(&mut glyphs, shaped, cluster);
                if has_atoms
                    && let [glyph] = &mut glyphs[start..]
                    && atom_class_by_range.get(&cluster.range) == Some(&PunctuationClass::Dash)
                {
                    center_dash_ink(glyph, cluster);
                }
            } else {
                glyphs.push(
                    Glyph::builder(fallback_id as u32, cluster.range, cluster.advance).build(),
                );
            }
        }
        let run = GlyphRun::with_open_type_features(
            TextRange::new(
                clusters.first().unwrap().range.start(),
                clusters.last().unwrap().range.end(),
            ),
            face,
            glyphs,
            advance,
            open_type_features,
        );
        if written == runs.len() {
            runs.push(run);
        } else {
            runs[written] = run;
        }
        written += 1;
    };

    // 单遍扫描可渲染簇并复用单一缓冲，避免 `Vec<Vec<&Cluster>>` 二维分配与重复查表。
    for cluster in final_clusters
        .iter()
        .filter(|cluster| !cluster.display_text.is_empty() && !is_inline_object_cluster(cluster))
    {
        let features = if has_features {
            open_type_features_by_cluster_range
                .get(&cluster.range)
                .map(Vec::as_slice)
                .unwrap_or(&[])
        } else {
            &[]
        };
        if let Some(previous) = run_clusters.last()
            && previous.font_face == cluster.font_face
            && previous.range.end() == cluster.range.start()
            && run_features == features
        {
            run_clusters.push(cluster);
        } else {
            flush_run(&run_clusters, run_features);
            run_clusters.clear();
            run_clusters.push(cluster);
            run_features = features;
        }
    }
    flush_run(&run_clusters, run_features);
    runs.truncate(written);
}

/// 破折号只有一个字形时，把墨迹居中到 cluster 的 advance 内。
fn center_dash_ink(glyph: &mut Glyph, cluster: &Cluster) {
    let Some(ink) = glyph.bounds else {
        return;
    };
    let inset = (cluster.advance - (ink.right - ink.left)) / 2.0 - ink.left;
    if inset > 0.5 {
        glyph.x += inset;
    }
}
