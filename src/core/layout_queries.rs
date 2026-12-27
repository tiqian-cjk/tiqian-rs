// 对应 Kotlin 源文件：engine/src/commonMain/kotlin/org/tiqian/core/LayoutQueries.kt

use crate::common::{Arc, HashMap, round};
use alloc::{format, string::String, vec, vec::Vec};

use super::geometry::{Rect, ScalarOffset, TextRange};
use super::layout_model::{
    AutoSpaceSide, Glyph, LayoutResult, LineBox, LineEndReason, ResolvedFontMetrics,
};
use super::source_interaction_boundaries::{SourceBoundaryBias, TextInteractionIndex};
use super::text::Text;
use super::text_model::{
    DecorationKind, RichTextBackgroundMetricPolicy, RichTextLayer, RichTextLayerKind, RichTextSpan,
    RubyKind, TextStyle,
};
use crate::font::font_metrics::MetricBox;

const INTERLINEAR_UNDERLINE_OFFSET_EM: f32 = 0.18;
/// 被选中的显式换行所占视觉标记宽度，按解析字体高度的比例计算。
const SELECTED_LINE_BREAK_WIDTH_RATIO: f32 = 0.25;

/// A cluster positioned in layout coordinates. The rectangle is the cluster's line box slice, not
/// glyph ink bounds: selection, hit testing, and accessibility need stable occupied text geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionedCluster {
    pub line_index: i32,
    pub cluster_index: i32,
    pub range: TextRange,
    /// Occupied text box left edge, used for selection, hit testing, and accessibility.
    pub left: f32,
    pub top: f32,
    /// Occupied text box right edge, used for selection, hit testing, and accessibility.
    pub right: f32,
    pub bottom: f32,
    pub baseline: f32,
    /// Glyph draw origin. This may differ from [`Self::left`] when the cluster carries
    /// leading autospace or consumed leading punctuation glue.
    pub draw_x: f32,
    /// Per-source-offset x boundaries inside this cluster: `range.length + 1` entries running from
    /// [`Self::left`] to [`Self::right`]. The two ends are always the occupied box edges, so compressed line-edge
    /// punctuation (a full-width glyph advancing past its half-width cluster box) and 两端对齐 stretch
    /// never overshoot. Interior entries come from the shaped glyph origins, so a caret or selection
    /// endpoint inside a proportional Latin word lands on the real letter edge instead of a linear
    /// guess. None when the run did not emit one glyph per source unit; callers then interpolate
    /// linearly over the occupied box.
    pub source_stops: Option<Vec<f32>>,
}

impl PositionedCluster {
    #[allow(clippy::too_many_arguments)]
    pub fn builder(
        line_index: i32,
        cluster_index: i32,
        range: TextRange,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        baseline: f32,
    ) -> PositionedClusterBuilder {
        PositionedClusterBuilder {
            cluster: Self {
                line_index,
                cluster_index,
                range,
                left,
                top,
                right,
                bottom,
                baseline,
                draw_x: left,
                source_stops: None,
            },
        }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn rect(&self) -> Rect {
        Rect {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }
}

pub struct PositionedClusterBuilder {
    cluster: PositionedCluster,
}

impl PositionedClusterBuilder {
    pub fn draw_x(mut self, value: f32) -> Self {
        self.cluster.draw_x = value;
        self
    }

    pub fn source_stops(mut self, value: Option<Vec<f32>>) -> Self {
        self.cluster.source_stops = value;
        self
    }

    pub fn build(self) -> PositionedCluster {
        self.cluster
    }
}

/// A per-line occupied geometry segment covered by a [`RichTextSpan`]. Segments are derived from the
/// same positioned clusters used for selection/hit testing, not from renderer-side text shaping.
#[derive(Clone, Debug, PartialEq)]
pub struct RichTextLineSegment {
    /// FIXME(identity-semantics)：Kotlin 原字段是 `RichTextSpan`，并在 segment 合并处以 `===` 比较对象身份。
    /// Rust 值类型没有等价的引用身份，因此这里妥协为 `Arc<RichTextSpan>`，后续必须用
    /// `Arc::ptr_eq` 保留“仅同一个输入 span 的切片可合并”的原语义。
    pub span: Arc<RichTextSpan>,
    pub line_index: i32,
    pub range: TextRange,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub baseline: f32,
}

impl RichTextLineSegment {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        span: Arc<RichTextSpan>,
        line_index: i32,
        range: TextRange,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        baseline: f32,
    ) -> Self {
        Self {
            span,
            line_index,
            range,
            left,
            top,
            right,
            bottom,
            baseline,
        }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn rect(&self) -> Rect {
        Rect {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }

    /// The marked source range began on an earlier visual line.
    pub fn continues_from_previous_line(&self) -> bool {
        self.range.start() > self.span.range.start()
    }

    /// The marked source range continues onto a later visual line.
    pub fn continues_on_next_line(&self) -> bool {
        self.range.end() < self.span.range.end()
    }
}

/// 一个 positioned cluster 上某个 rich-text layer 贡献的最终几何片段。
///
/// 片段按 cluster 切分逐行最终几何（与 [`RichTextLineSegment`] 同一套外缘修剪、内边距与相邻
/// 同样式间隙），因此逐 cluster 与逐行消费方得到相同的几何：同一行段的片段平铺
/// [`Self::line_left`]`..`[`Self::line_right`]，cluster 之间的间距并入左侧片段。调用方按
/// [`Self::span`] 的 layer 读取 `id`，用它把同一个 authored range 的片段归为一组。
#[derive(Clone, Debug, PartialEq)]
pub struct RichTextLayerClusterSegment {
    /// 产生该片段的 layer；按 layer 拆分的约定与 `positioned_rich_text_segments` 一致。
    pub span: Arc<RichTextSpan>,
    /// 该片段对应的 cluster 在 [`LayoutResult::clusters`] 中的下标，与 `PositionedCluster::cluster_index` 同义。
    pub cluster_index: i32,
    pub line_index: i32,
    /// 本 cluster 与该 layer 范围的交集。
    pub range: TextRange,
    /// 本片段覆盖的横向区间。
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub baseline: f32,
    /// 该 layer 在其视觉行上的最终外框。
    pub line_left: f32,
    pub line_right: f32,
    /// 该 layer 在本行是否向相邻行延续。
    pub continues_from_previous_line: bool,
    pub continues_on_next_line: bool,
    /// 背景 layer 已解析的四角半径（inset = 0）；其他 layer 为 `None`。
    pub corner_radii: Option<RichTextCornerRadii>,
    /// 下划线与删除线的中心线纵坐标；其他 layer 为 `None`。
    pub line_y: Option<f32>,
}

/// 一个 positioned cluster 上某条装饰范围贡献的最终几何片段。
///
/// 几何来自逐行的 `debug.decoration_segments`（示亡号、专名号、书名号），按覆盖的 cluster 切分，
/// 平铺规则与 [`RichTextLayerClusterSegment`] 相同。着重号不进本查询：它已由
/// `debug.decoration_decisions` 逐 cluster 给出锚点与直径。
#[derive(Clone, Debug, PartialEq)]
pub struct DecorationClusterSegment {
    /// 调用方声明的范围身份；`None` 表示未声明。
    pub id: Option<u32>,
    pub kind: DecorationKind,
    /// 该片段对应的 cluster 在 [`LayoutResult::clusters`] 中的下标，与 `PositionedCluster::cluster_index` 同义。
    pub cluster_index: i32,
    pub line_index: i32,
    /// 本 cluster 与该装饰行段范围的交集。
    pub range: TextRange,
    pub left: f32,
    pub right: f32,
    /// 示亡号片段的边框纵向边界；专名号与书名号片段的中心线，此时 `top == bottom`。
    pub top: f32,
    pub bottom: f32,
    /// 该装饰范围在其视觉行上的最终外框。
    pub line_left: f32,
    pub line_right: f32,
    /// 该范围在本行是否向相邻行延续；示亡号据此判断哪些边框属于范围自身。
    pub open_start: bool,
    pub open_end: bool,
}

/// Four physical corner radii resolved from one final rich-text background segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RichTextCornerRadii {
    pub top_left: f32,
    pub top_right: f32,
    pub bottom_right: f32,
    pub bottom_left: f32,
}

impl RichTextCornerRadii {
    pub fn is_square(&self) -> bool {
        self.top_left == 0.0
            && self.top_right == 0.0
            && self.bottom_right == 0.0
            && self.bottom_left == 0.0
    }

    pub fn is_uniform(&self) -> bool {
        self.top_left == self.top_right
            && self.top_right == self.bottom_right
            && self.bottom_right == self.bottom_left
    }
}

impl LayoutResult {
    /// Resolves `RichTextBackgroundContinuationCorners` from source-continuation geometry. A true
    /// source endpoint keeps `RichTextBackgroundPaint.cornerRadius`; an edge split by line breaking uses
    /// `RichTextBackgroundPaint.continuationCornerRadius`. `inset` mirrors a centered border stroke that
    /// is moved inside the measured box. Renderers consume these four values instead of independently
    /// deciding whether a fragment is open or closed.
    pub fn rich_text_background_corner_radii(
        &self,
        segment: &RichTextLineSegment,
        inset: f32,
    ) -> RichTextCornerRadii {
        let Some(RichTextLayer {
            kind: RichTextLayerKind::Background { background },
            ..
        }) = segment_layer(segment)
        else {
            log::warn!("rich-text segment lacks background layer; using square corners");
            return RichTextCornerRadii {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            };
        };
        let inset = if inset.is_finite() && inset >= 0.0 {
            inset
        } else {
            log::warn!("invalid rich-text background inset; using zero");
            0.0
        };
        let box_width = (segment.width() - inset * 2.0).max(0.0);
        let box_height = (segment.height() - inset * 2.0).max(0.0);
        let maximum = (box_width / 2.0).min(box_height / 2.0);
        let resolve = |radius: f32| (radius - inset).clamp(0.0, maximum);

        let left = resolve(if segment.continues_from_previous_line() {
            background.continuation_corner_radius
        } else {
            background.corner_radius
        });
        let right = resolve(if segment.continues_on_next_line() {
            background.continuation_corner_radius
        } else {
            background.corner_radius
        });
        RichTextCornerRadii {
            top_left: left,
            top_right: right,
            bottom_right: right,
            bottom_left: left,
        }
    }
}

/// Plain-text clipboard projection for `range`. Visible layout substitutions and soft-wrap glyphs
/// never enter this string: it starts from source text, then mirrors the Web frontend's annotation
/// contract by appending a fully-selected ruby / 注音 reading in full-width parentheses after its
/// base. A partial selection of a multi-character base does not invent a detached reading.
pub fn get_text_for_copy(result: &LayoutResult, range: TextRange) -> Text {
    let source = &result.input.content.text;
    let text_length = source.scalar_len();
    let start = range.start().min(text_length);
    let end = range.end().min(text_length).max(start);
    if start == end {
        return Text::new();
    }

    let mut annotations_by_end: Vec<(ScalarOffset, Vec<Text>)> = Vec::new();
    let mut add_annotation = |base_range: TextRange, text: &Text| {
        if base_range.start() < start || base_range.end() > end {
            return;
        }
        let annotation = Text::from(format!("（{text}）"));
        if let Some((_, annotations)) = annotations_by_end
            .iter_mut()
            .find(|(annotation_end, _)| *annotation_end == base_range.end())
        {
            annotations.push(annotation);
        } else {
            annotations_by_end.push((base_range.end(), vec![annotation]));
        }
    };
    for decision in &result.layout.annotations.ruby {
        add_annotation(decision.base_range, &decision.text);
    }
    for decision in &result.layout.annotations.bopomofo {
        add_annotation(decision.base_range, &decision.text);
    }
    annotations_by_end.sort_by_key(|(annotation_end, _)| *annotation_end);

    let mut out = String::new();
    let mut cursor = start;
    for (annotation_end, annotations) in annotations_by_end {
        if annotation_end < cursor || annotation_end > end {
            continue;
        }
        out.push_str(source.slice_offsets(cursor, annotation_end));
        for annotation in annotations {
            out.push_str(annotation.as_str());
        }
        cursor = annotation_end;
    }
    out.push_str(source.slice_offsets(cursor, end));
    Text::from(out)
}

/// Returns each cluster's occupied rectangle using the same line/cluster advances consumed by
/// renderers. This is the geometry bridge for links, selection, and accessibility.
pub fn positioned_clusters(result: &LayoutResult) -> Vec<PositionedCluster> {
    let lookup = PositionedClusterLookup::new(result);
    result
        .lines
        .iter()
        .enumerate()
        .flat_map(|(line_index, line)| {
            positioned_clusters_for_line_with_lookup(result, line_index as i32, line, &lookup)
        })
        .collect()
}

/// Returns the positioned clusters for `line`.
pub fn positioned_clusters_for_line_box(
    result: &LayoutResult,
    line: &LineBox,
) -> Vec<PositionedCluster> {
    let Some(line_index) = result.lines.iter().position(|candidate| candidate == line) else {
        log::warn!("line box does not belong to layout result; returning empty clusters");
        return Vec::new();
    };
    positioned_clusters_for_line(result, line_index as i32, line)
}

/// 返回单行包含缩进与行尾悬挂内容的占用边界。
pub fn line_occupied_bounds(line: &LineBox) -> Rect {
    Rect {
        left: line.indent,
        top: line.top,
        right: line.indent + line.visual_width + line.hyphen_advance,
        bottom: line.bottom,
    }
}

/// 返回可见行的占用并集。独立空段只有在显示标记时才有占用框。
pub fn occupied_bounds(result: &LayoutResult) -> Option<Rect> {
    let mut lines = result.lines.iter();
    let Some(first) = lines.next() else {
        return empty_line_box(result)?.ellipsis_bounds();
    };
    let mut bounds = line_occupied_bounds(first);
    for line in lines {
        let line_bounds = line_occupied_bounds(line);
        bounds.left = bounds.left.min(line_bounds.left);
        bounds.top = bounds.top.min(line_bounds.top);
        bounds.right = bounds.right.max(line_bounds.right);
        bounds.bottom = bounds.bottom.max(line_bounds.bottom);
    }
    Some(bounds)
}

/// Returns the visible glyph-ink bounds of the laid-out lines, in layout coordinates.
///
/// This is intentionally separate from `positioned_clusters`: ink overhang (notably italic
/// Latin) may extend outside the occupied advance box, but selection, links, and hit testing
/// must continue to use stable occupied geometry. Renderers use this only to avoid clipping
/// real ink that belongs to already-emitted line boxes.
pub fn glyph_ink_bounds(result: &LayoutResult) -> Option<Rect> {
    let positions = positioned_clusters(result);
    let mut left = f32::INFINITY;
    let mut top = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    let by_range = positions.iter().map(|p| (p.range, p)).collect();
    for_each_glyph_ink(result, &by_range, |_, ink| {
        left = left.min(ink.left);
        top = top.min(ink.top);
        right = right.max(ink.right);
        bottom = bottom.max(ink.bottom);
    });
    if !left.is_finite() || !top.is_finite() || !right.is_finite() || !bottom.is_finite() {
        return None;
    }
    Some(Rect {
        left,
        top,
        right,
        bottom,
    })
}

/// 正文字形按原文簇定位；合成字形的局部范围不能查正文索引。
pub(crate) fn for_each_glyph_ink(
    result: &LayoutResult,
    positions: &HashMap<TextRange, &PositionedCluster>,
    mut visit: impl FnMut(Rect, Rect),
) {
    let mut include = |occupied: Rect, x: f32, y: f32, glyph: &Glyph| {
        if let Some(bounds) = glyph.bounds {
            visit(
                occupied,
                Rect {
                    left: x + bounds.left,
                    top: y + bounds.top,
                    right: x + bounds.right,
                    bottom: y + bounds.bottom,
                },
            );
        }
    };
    for glyph in result.glyph_runs.iter().flat_map(|run| &run.glyphs) {
        if let Some(cluster) = positions.get(&glyph.cluster_range) {
            include(
                cluster.rect(),
                cluster.draw_x + glyph.x,
                cluster.baseline + glyph.y,
                glyph,
            );
        }
    }
    for line in result.lines.iter().chain(&result.layout.empty_line) {
        if let Some(rect) = line.ellipsis_bounds() {
            for (glyph, x, y) in line.ellipsis_glyphs() {
                include(rect, x, y, glyph);
            }
        }
    }
}

/// Compose-like line lookup backed by Tiqian line boxes. End offsets attach to the previous line so
/// a caret at paragraph end stays on the final visible line.
pub fn get_line_for_offset(result: &LayoutResult, offset: ScalarOffset) -> i32 {
    let text_index = text_interaction_index(result);
    line_index_for_offset(result, &text_index, offset)
}

pub(crate) fn line_index_for_offset(
    result: &LayoutResult,
    text_index: &TextInteractionIndex,
    offset: ScalarOffset,
) -> i32 {
    if result.lines.is_empty() {
        return -1;
    }
    let text_length = result.input.content.text.scalar_len();
    let clamped = text_index.coerce_offset(offset.min(text_length), SourceBoundaryBias::Nearest);
    line_index_for_clamped_offset(result, clamped)
}

pub(crate) fn line_index_for_clamped_offset(result: &LayoutResult, clamped: ScalarOffset) -> i32 {
    if result.lines.is_empty() {
        return -1;
    }
    let text_length = result.input.content.text.scalar_len();
    if clamped == text_length {
        return result.lines.len() as i32 - 1;
    }
    let index = result
        .lines
        .partition_point(|line| line.range.end() <= clamped);
    if let Some(line) = result.lines.get(index)
        && clamped >= line.range.start()
    {
        return index as i32;
    }
    if index > 0
        && result.lines[index - 1]
            .ellipsis
            .as_ref()
            .is_some_and(|marker| clamped < marker.hidden_range.end())
    {
        return index as i32 - 1;
    }
    nearest_line_for_offset(result, clamped)
}

/// Returns the occupied cluster box containing `offset`. A paragraph-end offset returns the final
/// caret rectangle so accessibility callers still get a concrete position.
pub fn get_bounding_box(result: &LayoutResult, offset: ScalarOffset) -> Rect {
    if result.lines.is_empty() {
        return Rect {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        };
    }
    let text_length = result.input.content.text.scalar_len();
    let clamped = nearest_interaction_offset(result, offset.min(text_length));
    if clamped == text_length {
        return get_cursor_rect(result, clamped);
    }
    positioned_clusters(result)
        .into_iter()
        .find(|cluster| clamped >= cluster.range.start() && clamped < cluster.range.end())
        .map(|cluster| cluster.rect())
        .unwrap_or_else(|| get_cursor_rect(result, clamped))
}

/// 返回 `range` 覆盖的一项或多项行框切片。source range 切入含多个 scalar 的显示 cluster 时，
/// `SourceRangeLinearClusterSplit` 在 glyph-level source mapping 可用前，按 source scalar offset
/// 比例切分 cluster box。
pub fn get_bounding_boxes(result: &LayoutResult, range: TextRange) -> Vec<Rect> {
    if range.is_empty() || result.lines.is_empty() {
        return Vec::new();
    }
    let text_length = result.input.content.text.scalar_len();
    let start = range.start().min(text_length);
    let end = range.end().min(text_length).max(start);
    if start == end {
        return Vec::new();
    }
    positioned_clusters(result)
        .into_iter()
        .filter_map(|cluster| {
            let slice_start = start.max(cluster.range.start());
            let slice_end = end.min(cluster.range.end());
            (slice_start < slice_end).then(|| slice_rect(&cluster, slice_start, slice_end))
        })
        .collect()
}

pub fn get_bounding_boxes_from_offsets(
    result: &LayoutResult,
    start: ScalarOffset,
    end: ScalarOffset,
) -> Vec<Rect> {
    get_bounding_boxes(result, TextRange::new(start, end))
}

impl LayoutResult {
    /// Returns continuous line-local geometry for rich-text spans. A span crossing lines is split at
    /// line boundaries; a span cutting through a multi-code-unit display cluster uses the same
    /// proportional source split as `get_bounding_boxes`.
    pub fn positioned_rich_text_segments(&self) -> Vec<RichTextLineSegment> {
        if self.input.rich_text.is_empty() || self.lines.is_empty() {
            return Vec::new();
        }
        let clusters = positioned_clusters(self);
        self.positioned_rich_text_segments_from_clusters(&clusters)
    }

    pub(crate) fn positioned_rich_text_segments_from_clusters(
        &self,
        clusters: &[PositionedCluster],
    ) -> Vec<RichTextLineSegment> {
        let text_length = self.input.content.text.scalar_len();
        let mut out = Vec::new();
        for span in &self.input.rich_text {
            let start = span.range.start().min(text_length);
            let end = span.range.end().min(text_length).max(start);
            if start == end {
                continue;
            }
            for layer in &span.layers {
                // One normalized span instance for this layer's slices — allocated once
                // (not per overlapping cluster) so the merge check compares by identity.
                let normalized = Arc::new(RichTextSpan {
                    range: TextRange::new(start, end),
                    layers: vec![layer.clone()],
                    semantics: Vec::new(),
                });
                let mut pending: Option<RichTextLineSegment> = None;
                // Clusters are source-ordered: binary-search the first cluster that reaches
                // the span, and stop past its end — each span scans only its own window.
                let mut lo = 0_usize;
                let mut hi = clusters.len();
                while lo < hi {
                    let mid = (lo + hi) >> 1;
                    if clusters[mid].range.end() <= start {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                for cluster in &clusters[lo..] {
                    if cluster.range.start() >= end {
                        break;
                    }
                    let slice_start = start.max(cluster.range.start());
                    let slice_end = end.min(cluster.range.end());
                    if slice_start >= slice_end {
                        continue;
                    }
                    let rect = slice_rect(cluster, slice_start, slice_end);
                    let next = RichTextLineSegment::new(
                        Arc::clone(&normalized),
                        cluster.line_index,
                        TextRange::new(slice_start, slice_end),
                        rect.left,
                        rect.top,
                        rect.right,
                        rect.bottom,
                        cluster.baseline,
                    );
                    if let Some(current) = pending.take() {
                        if current.line_index == next.line_index
                            && Arc::ptr_eq(&current.span, &next.span)
                            && current.range.end() == next.range.start()
                        {
                            // Source-contiguous occupied slices merge into one continuous rect, so a decoration
                            // or background never acquires an internal sliver (涂). Outer punctuation glue is
                            // removed afterwards by rich_text_decoration_segments, not here.
                            pending = Some(RichTextLineSegment {
                                span: current.span,
                                line_index: current.line_index,
                                range: TextRange::new(current.range.start(), next.range.end()),
                                left: current.left,
                                top: current.top.min(next.top),
                                right: next.right,
                                bottom: current.bottom.max(next.bottom),
                                baseline: current.baseline,
                            });
                        } else {
                            out.push(current);
                            pending = Some(next);
                        }
                    } else {
                        pending = Some(next);
                    }
                }
                if let Some(segment) = pending {
                    out.push(segment);
                }
            }
        }
        out
    }

    /// 返回与既有 decoration layout 输出关联的 layer。关联只要求 source range 相交且
    /// `DecorationKind` 相同；layer 不必覆盖生成该几何的完整 `DecorationSpan` range。
    pub fn rich_text_decoration_layers(
        &self,
        range: TextRange,
        kind: DecorationKind,
    ) -> Vec<&RichTextLayer> {
        matching_layers(
            &self.input.rich_text,
            range,
            |layer_kind| matches!(layer_kind, RichTextLayerKind::Decoration { kind: layer_kind } if *layer_kind == kind),
        )
    }

    /// 返回与既有 ruby 或 bopomofo layout 输出关联的 layer。关联只要求 base source range
    /// 相交且 `RubyKind` 相同；layer 不必覆盖生成该 placement 的完整 `RubySpan.base_range`。
    pub fn rich_text_annotation_layers(
        &self,
        base_range: TextRange,
        kind: RubyKind,
    ) -> Vec<&RichTextLayer> {
        matching_layers(
            &self.input.rich_text,
            base_range,
            |layer_kind| matches!(layer_kind, RichTextLayerKind::Annotation { kind: layer_kind } if *layer_kind == kind),
        )
    }
}

fn matching_layers(
    spans: &[RichTextSpan],
    range: TextRange,
    matches_kind: impl Fn(&RichTextLayerKind) -> bool,
) -> Vec<&RichTextLayer> {
    // Decoration 和 annotation 的 layer 可能只记录 push() 时的局部范围，因此按相交范围匹配。
    spans
        .iter()
        .filter(|span| ranges_intersect(span.range, range))
        .flat_map(|span| span.layers.iter())
        .filter(|layer| matches_kind(&layer.kind))
        .collect()
}

/// 判断两个半开 source range 是否有实际交集。
fn ranges_intersect(left: TextRange, right: TextRange) -> bool {
    left.start() < right.end() && right.start() < left.end()
}

impl LayoutResult {
    /// Returns underline/strike-through segments with punctuation glue removed at the decoration's outer
    /// source edges. `RichTextDecorationPunctuationGlueTrim` removes punctuation glue, which lives in
    /// the recorded occupied geometry rather than the glyph. It keeps the occupied geometry unchanged for
    /// backgrounds, links, selection and hit testing; glue between two decorated clusters also remains
    /// covered so a continuous decoration does not acquire an internal gap.
    pub fn rich_text_decoration_segments(&self) -> Vec<RichTextLineSegment> {
        let occupied_segments = self.positioned_rich_text_segments();
        self.rich_text_decoration_segments_from_occupied(&occupied_segments)
    }

    pub(crate) fn rich_text_decoration_segments_from_occupied(
        &self,
        occupied_segments: &[RichTextLineSegment],
    ) -> Vec<RichTextLineSegment> {
        if occupied_segments.is_empty() {
            return Vec::new();
        }
        let decoration_segments: Vec<_> = occupied_segments
            .iter()
            .filter(|segment| {
                matches!(
                    segment_layer(segment),
                    Some(RichTextLayer {
                        kind: RichTextLayerKind::Underline { .. }
                            | RichTextLayerKind::LineThrough { .. },
                        ..
                    })
                )
            })
            .cloned()
            .collect();
        if decoration_segments.is_empty() {
            return Vec::new();
        }
        finalize_paint_segments(
            self,
            trim_outer_punctuation_glue(self, &decoration_segments),
        )
    }

    /// Returns one continuous paint box per visual line for background roles. The horizontal box keeps
    /// every authored/internal gap between the first and last marked clusters, while its two outer edges
    /// exclude autospace, justification and punctuation glue owned by neighbouring text. Vertically it
    /// uses the marked clusters' typographic faces rather than the complete line box, so paragraph
    /// leading does not inflate a short highlight.
    pub fn rich_text_background_segments(&self) -> Vec<RichTextLineSegment> {
        if self.input.rich_text.is_empty() || self.lines.is_empty() {
            return Vec::new();
        }
        let positioned = positioned_clusters(self);
        let occupied_segments = self.positioned_rich_text_segments_from_clusters(&positioned);
        self.rich_text_background_segments_from_occupied(&occupied_segments, &positioned)
    }

    pub(crate) fn rich_text_background_segments_from_occupied(
        &self,
        occupied_segments: &[RichTextLineSegment],
        positioned: &[PositionedCluster],
    ) -> Vec<RichTextLineSegment> {
        if occupied_segments.is_empty() {
            return Vec::new();
        }
        let backgrounds: Vec<_> = occupied_segments
            .iter()
            .filter(|segment| {
                matches!(
                    segment_layer(segment),
                    Some(RichTextLayer {
                        kind: RichTextLayerKind::Background { .. },
                        ..
                    })
                )
            })
            .cloned()
            .collect();
        if backgrounds.is_empty() {
            return Vec::new();
        }
        let trimmed = trim_outer_punctuation_glue(self, &backgrounds);
        let segments = trimmed
            .into_iter()
            .map(|segment| self.background_segment_padding_and_metrics(segment, positioned))
            .collect();
        finalize_paint_segments(self, segments)
    }

    /// 应用背景 layer 的水平与垂直内边距，以及其 `metric_policy` 决定的纵向范围。
    /// 调用方保证 `segment` 已完成外缘修剪。
    fn background_segment_padding_and_metrics(
        &self,
        segment: RichTextLineSegment,
        positioned: &[PositionedCluster],
    ) -> RichTextLineSegment {
        let covered = covered_clusters(positioned, segment.line_index, segment.range);
        if covered.is_empty() {
            return segment;
        }
        let first = &covered[0];
        let last = &covered[covered.len() - 1];
        let Some(RichTextLayer {
            kind: RichTextLayerKind::Background { background },
            ..
        }) = segment_layer(&segment)
        else {
            return segment;
        };
        let horizontal_padding = background.horizontal_padding;
        let leading_padding = if segment.range.start() == segment.span.range.start() {
            horizontal_padding
        } else {
            0.0
        };
        let trailing_padding = if segment.range.end() == segment.span.range.end() {
            horizontal_padding
        } else {
            0.0
        };
        let left = segment
            .left
            .max(first.draw_x - leading_padding)
            .min(segment.right);
        let natural_last_right = self
            .glyph_runs
            .iter()
            .flat_map(|run| run.glyphs.iter())
            .filter(|glyph| glyph.cluster_range == last.range)
            .map(|glyph| last.draw_x + glyph.x + glyph.advance)
            .max_by(|a, b| a.total_cmp(b))
            .unwrap_or(last.right);
        let right = segment
            .right
            .min(natural_last_right + trailing_padding)
            .max(left);

        let (face_top, face_bottom) = match background.metric_policy {
            RichTextBackgroundMetricPolicy::MarkedFaces => {
                marked_face_vertical_bounds(self, covered, &self.layout.font_metrics)
            }
            RichTextBackgroundMetricPolicy::UniformTextStyle => uniform_text_style_vertical_bounds(
                self,
                &segment,
                &self.layout.font_metrics,
                &resolved_text_style_at(self, segment.range.start()),
            ),
            RichTextBackgroundMetricPolicy::UniformParagraphStyle => {
                uniform_text_style_vertical_bounds(
                    self,
                    &segment,
                    &self.layout.font_metrics,
                    &self.input.text_style,
                )
            }
        };
        let vertical_padding = background.vertical_padding;
        RichTextLineSegment {
            top: (face_top - vertical_padding).max(segment.top),
            bottom: (face_bottom + vertical_padding).min(segment.bottom),
            left,
            right,
            ..segment
        }
    }

    /// 返回逐 positioned cluster 的最终富文本 layer 几何（背景、下划线与删除线）。
    ///
    /// 输出保持 `input.rich_text` 的 span-major 顺序；每项携带产生它的 layer、片段几何、所属行段的
    /// 最终外框与开口信息，以及按行段解析的圆角与中心线位置。调用方用 layer 的 `id` 把同一个
    /// authored range 的片段归为一组。
    pub fn rich_text_layer_cluster_segments(&self) -> Vec<RichTextLayerClusterSegment> {
        if self.input.rich_text.is_empty() || self.lines.is_empty() {
            return Vec::new();
        }
        let positioned = positioned_clusters(self);
        self.rich_text_layer_cluster_segments_from_clusters(&positioned)
    }

    /// 复用本次布局的完整 [`positioned_clusters`] 结果，返回与
    /// [`Self::rich_text_layer_cluster_segments`] 相同的绘制层片段。
    /// 传入的簇须保持原顺序与段落坐标，视口裁剪和文档平移留到查询之后。
    pub fn rich_text_layer_cluster_segments_from_clusters(
        &self,
        positioned: &[PositionedCluster],
    ) -> Vec<RichTextLayerClusterSegment> {
        let occupied = self.positioned_rich_text_segments_from_clusters(positioned);
        let line_segments = self.rich_text_layer_line_segments_from_occupied(&occupied, positioned);
        let mut out = Vec::new();
        let mut fragments = Vec::new();
        for segment in &line_segments {
            let Some(layer) = segment_layer(segment) else {
                continue;
            };
            let corner_radii = matches!(layer.kind, RichTextLayerKind::Background { .. })
                .then(|| self.rich_text_background_corner_radii(segment, 0.0));
            let line_y = match &layer.kind {
                RichTextLayerKind::Underline { line } | RichTextLayerKind::LineThrough { line } => {
                    Some(self.rich_text_decoration_line_y(segment, line.thickness))
                }
                _ => None,
            };
            fragments.clear();
            collect_cluster_fragments(
                covered_clusters(positioned, segment.line_index, segment.range),
                segment.range,
                segment.left,
                segment.right,
                &mut fragments,
            );
            out.extend(
                fragments
                    .iter()
                    .map(|fragment| RichTextLayerClusterSegment {
                        span: Arc::clone(&segment.span),
                        cluster_index: fragment.cluster_index,
                        line_index: segment.line_index,
                        range: fragment.range,
                        left: fragment.left,
                        right: fragment.right,
                        top: segment.top,
                        bottom: segment.bottom,
                        baseline: segment.baseline,
                        line_left: segment.left,
                        line_right: segment.right,
                        continues_from_previous_line: segment.continues_from_previous_line(),
                        continues_on_next_line: segment.continues_on_next_line(),
                        corner_radii,
                        line_y,
                    }),
            );
        }
        out
    }

    /// 背景与线条的逐行最终几何，保持 `input.rich_text` 的 span-major 顺序。
    ///
    /// 两个 layer 家族各自应用与逐行查询完全相同的终结步骤，因此按 (span, line) 聚合的片段与
    /// `rich_text_background_segments`、`rich_text_decoration_segments` 逐字段一致。正文与注音 layer
    /// 不参与本查询，也不对它们执行外缘修剪。
    fn rich_text_layer_line_segments_from_occupied(
        &self,
        occupied: &[RichTextLineSegment],
        positioned: &[PositionedCluster],
    ) -> Vec<RichTextLineSegment> {
        let mut finalized = vec![None; occupied.len()];
        let mut background_indices = Vec::new();
        let mut decoration_indices = Vec::new();
        for (index, segment) in occupied.iter().enumerate() {
            match segment_layer(segment).map(|layer| &layer.kind) {
                Some(RichTextLayerKind::Background { .. }) => background_indices.push(index),
                Some(
                    RichTextLayerKind::Underline { .. } | RichTextLayerKind::LineThrough { .. },
                ) => decoration_indices.push(index),
                _ => {}
            }
        }
        let family = |indices: &[usize]| -> Vec<RichTextLineSegment> {
            indices
                .iter()
                .map(|index| occupied[*index].clone())
                .collect()
        };
        if !background_indices.is_empty() {
            let trimmed = trim_outer_punctuation_glue(self, &family(&background_indices));
            let backgrounds = trimmed
                .into_iter()
                .map(|segment| self.background_segment_padding_and_metrics(segment, positioned))
                .collect();
            for (index, segment) in background_indices
                .into_iter()
                .zip(finalize_paint_segments(self, backgrounds))
            {
                finalized[index] = Some(segment);
            }
        }
        if !decoration_indices.is_empty() {
            let trimmed = trim_outer_punctuation_glue(self, &family(&decoration_indices));
            for (index, segment) in decoration_indices
                .into_iter()
                .zip(finalize_paint_segments(self, trimmed))
            {
                finalized[index] = Some(segment);
            }
        }
        finalized.into_iter().flatten().collect()
    }

    /// 返回逐 positioned cluster 的最终装饰几何（示亡号、专名号、书名号）。
    ///
    /// 输出按 `input.decorations` 顺序排列，元素携带产生它的范围身份与开口信息。着重号不进入本查询，
    /// 它已由 `decoration_decisions` 逐 cluster 给出锚点与直径。
    pub fn decoration_cluster_segments(&self) -> Vec<DecorationClusterSegment> {
        if self.layout.decorations.segments.is_empty() || self.lines.is_empty() {
            return Vec::new();
        }
        let positioned = positioned_clusters(self);
        self.decoration_cluster_segments_from_clusters(&positioned)
    }

    pub(crate) fn decoration_cluster_segments_from_clusters(
        &self,
        positioned: &[PositionedCluster],
    ) -> Vec<DecorationClusterSegment> {
        let mut out = Vec::new();
        let mut fragments = Vec::new();
        for segment in &self.layout.decorations.segments {
            fragments.clear();
            collect_cluster_fragments(
                covered_clusters(positioned, segment.line_index, segment.source_range),
                segment.source_range,
                segment.left,
                segment.right,
                &mut fragments,
            );
            out.extend(fragments.iter().map(|fragment| DecorationClusterSegment {
                id: segment.id,
                kind: segment.kind,
                cluster_index: fragment.cluster_index,
                line_index: segment.line_index,
                range: fragment.range,
                left: fragment.left,
                right: fragment.right,
                top: segment.top,
                bottom: segment.bottom,
                line_left: segment.left,
                line_right: segment.right,
                open_start: segment.open_start,
                open_end: segment.open_end,
            }));
        }
        out
    }
}

/// `AdjacentSameStyleRichTextClearance`: two source-adjacent runs with the same role and visible
/// paint share one explicit gap. Each side yields half of the configured clearance. Different
/// roles or paints remain untouched; in particular, a highlight beside an underline is not a
/// cross-style avoidance case.
fn finalize_paint_segments(
    result: &LayoutResult,
    mut segments: Vec<RichTextLineSegment>,
) -> Vec<RichTextLineSegment> {
    // 只延长最终绘制层，保留链接、选区使用的正文范围与占用框。
    for segment in &mut segments {
        let line = &result.lines[segment.line_index as usize];
        if let Some(ellipsis) = &line.ellipsis
            && ellipsis.marker.advance > 0.0
            && let Some(source) = ellipsis.style_source
            && segment.range.start() <= source
            && source < segment.range.end()
        {
            segment.right = line.indent + line.visual_width;
        }
    }
    if segments.len() < 2 {
        return segments;
    }
    segments
        .iter()
        .cloned()
        .map(|segment| {
            let leading_neighbour = segments.iter().find(|other| {
                other.line_index == segment.line_index
                    && other.range.end() == segment.range.start()
                    && same_visible_style(&segment, other)
            });
            let trailing_neighbour = segments.iter().find(|other| {
                other.line_index == segment.line_index
                    && other.range.start() == segment.range.end()
                    && same_visible_style(&segment, other)
            });
            let shared_clearance = |other: Option<&RichTextLineSegment>| {
                other
                    .map(|candidate| layer_clearance(&segment).min(layer_clearance(candidate)))
                    .unwrap_or(0.0)
            };
            let left =
                (segment.left + shared_clearance(leading_neighbour) / 2.0).min(segment.right);
            RichTextLineSegment {
                left,
                right: (segment.right - shared_clearance(trailing_neighbour) / 2.0).max(left),
                ..segment
            }
        })
        .collect()
}

fn same_visible_style(left: &RichTextLineSegment, right: &RichTextLineSegment) -> bool {
    match (segment_layer(left), segment_layer(right)) {
        (
            Some(RichTextLayer {
                kind:
                    RichTextLayerKind::Background {
                        background: left_background,
                    },
                paints: left_paints,
                ..
            }),
            Some(RichTextLayer {
                kind:
                    RichTextLayerKind::Background {
                        background: right_background,
                    },
                paints: right_paints,
                ..
            }),
        ) => {
            left_paints == right_paints
                && left_background.horizontal_padding == right_background.horizontal_padding
                && left_background.vertical_padding == right_background.vertical_padding
                && left_background.corner_radius == right_background.corner_radius
                && left_background.continuation_corner_radius
                    == right_background.continuation_corner_radius
                && left_background.metric_policy == right_background.metric_policy
        }
        (
            Some(RichTextLayer {
                kind: RichTextLayerKind::Underline { line: left_line },
                paints: left_paints,
                ..
            }),
            Some(RichTextLayer {
                kind: RichTextLayerKind::Underline { line: right_line },
                paints: right_paints,
                ..
            }),
        )
        | (
            Some(RichTextLayer {
                kind: RichTextLayerKind::LineThrough { line: left_line },
                paints: left_paints,
                ..
            }),
            Some(RichTextLayer {
                kind: RichTextLayerKind::LineThrough { line: right_line },
                paints: right_paints,
                ..
            }),
        ) => {
            left_paints == right_paints
                && left_line.thickness == right_line.thickness
                && left_line.pattern == right_line.pattern
        }
        _ => false,
    }
}

/// 取出 line segment 对应的单一 layer；positioned_rich_text_segments 按 layer 分别生成 segment。
fn segment_layer(segment: &RichTextLineSegment) -> Option<&RichTextLayer> {
    segment.span.layers.first()
}

/// 覆盖 `range` 在 `line_index` 上的 positioned cluster 切片。
///
/// cluster 按 (line_index, range) 有序：先在行上二分、再在行内按范围二分，避免每个行段从头扫描
/// 全部 cluster。
fn covered_clusters(
    positioned: &[PositionedCluster],
    line_index: i32,
    range: TextRange,
) -> &[PositionedCluster] {
    let line_start = positioned.partition_point(|cluster| cluster.line_index < line_index);
    let line = &positioned[line_start..];
    let line_end = line.partition_point(|cluster| cluster.line_index == line_index);
    let line = &line[..line_end];
    let start = line.partition_point(|cluster| cluster.range.end() <= range.start());
    let count = line[start..].partition_point(|cluster| cluster.range.start() < range.end());
    &line[start..start + count]
}

/// 一个行段在某个 positioned cluster 上贡献的片段几何。
struct ClusterFragment {
    cluster_index: i32,
    range: TextRange,
    left: f32,
    right: f32,
}

/// 把一个行段按覆盖的 cluster 切成片段。
///
/// 片段平铺 `segment_left..segment_right`：cluster 之间的间距并入左侧片段，首尾片段拥有行段外缘。
/// 边界单调递增，因此退化情形产生零宽片段，不会出现反转矩形。
fn collect_cluster_fragments(
    covered: &[PositionedCluster],
    range: TextRange,
    segment_left: f32,
    segment_right: f32,
    out: &mut Vec<ClusterFragment>,
) {
    let mut left = segment_left;
    for (index, cluster) in covered.iter().enumerate() {
        let right = covered
            .get(index + 1)
            .map_or(segment_right, |next| next.left.max(left))
            .min(segment_right);
        out.push(ClusterFragment {
            cluster_index: cluster.cluster_index,
            range: TextRange::new(
                cluster.range.start().max(range.start()),
                cluster.range.end().min(range.end()),
            ),
            left,
            right,
        });
        left = right;
    }
}

/// 返回当前 layer 在相邻同样式 segment 之间需要分摊的间距。
fn layer_clearance(segment: &RichTextLineSegment) -> f32 {
    match segment_layer(segment).map(|layer| &layer.kind) {
        Some(RichTextLayerKind::Background { background }) => {
            background.adjacent_same_style_clearance
        }
        Some(RichTextLayerKind::Underline { line } | RichTextLayerKind::LineThrough { line }) => {
            line.adjacent_same_style_clearance
        }
        _ => 0.0,
    }
}

fn marked_face_vertical_bounds(
    result: &LayoutResult,
    covered: &[PositionedCluster],
    metrics: &[ResolvedFontMetrics],
) -> (f32, f32) {
    let mut top = f32::INFINITY;
    let mut bottom = f32::NEG_INFINITY;
    for cluster in covered {
        let metric = metrics.iter().rev().find(|decision| {
            cluster.range.start() >= decision.range.start()
                && cluster.range.end() <= decision.range.end()
        });
        if let Some(metric) = metric {
            top = top.min(cluster.baseline - metric.ascent);
            bottom = bottom.max(cluster.baseline + metric.descent);
        } else {
            let style = resolved_text_style_at(result, cluster.range.start());
            top = top.min(cluster.baseline - style.font_size * BACKGROUND_FALLBACK_ASCENT_EM);
            bottom =
                bottom.max(cluster.baseline + style.font_size * BACKGROUND_FALLBACK_DESCENT_EM);
        }
    }
    (top, bottom)
}

/// `UniformTextStyleBackgroundMetricBox`: fallback faces inside one highlighted run must not change
/// its height. Prefer an ideographic metric for the run's resolved style, then any face carrying the
/// same style, and finally the named em-box fallback used by generic backgrounds.
fn uniform_text_style_vertical_bounds(
    result: &LayoutResult,
    segment: &RichTextLineSegment,
    metrics: &[ResolvedFontMetrics],
    style: &TextStyle,
) -> (f32, f32) {
    let matching_style: Vec<_> = metrics
        .iter()
        .filter(|decision| {
            same_font_metric_style(
                &resolved_text_style_at(result, decision.range.start()),
                style,
            )
        })
        .collect();
    let reference = matching_style
        .iter()
        .find(|decision| decision.metric_box == MetricBox::IdeographicEmBox)
        .copied()
        .or_else(|| matching_style.first().copied());
    let ascent = reference
        .map(|decision| decision.ascent)
        .unwrap_or(style.font_size * BACKGROUND_FALLBACK_ASCENT_EM);
    let descent = reference
        .map(|decision| decision.descent)
        .unwrap_or(style.font_size * BACKGROUND_FALLBACK_DESCENT_EM);
    (segment.baseline - ascent, segment.baseline + descent)
}

fn resolved_text_style_ref_at(result: &LayoutResult, offset: ScalarOffset) -> &TextStyle {
    result
        .input
        .content
        .spans
        .iter()
        .rev()
        .find(|span| offset >= span.range.start() && offset < span.range.end())
        .map(|span| &span.style)
        .unwrap_or(&result.input.text_style)
}

fn resolved_text_style_at(result: &LayoutResult, offset: ScalarOffset) -> TextStyle {
    resolved_text_style_ref_at(result, offset).clone()
}

fn same_font_metric_style(left: &TextStyle, right: &TextStyle) -> bool {
    left.font_families == right.font_families
        && left.font_size == right.font_size
        && left.locale == right.locale
        && left.font_weight == right.font_weight
        && left.italic == right.italic
        && left.baseline_shift == right.baseline_shift
}

const BACKGROUND_FALLBACK_ASCENT_EM: f32 = 0.88;
const BACKGROUND_FALLBACK_DESCENT_EM: f32 = 0.12;

fn trim_outer_punctuation_glue(
    result: &LayoutResult,
    segments: &[RichTextLineSegment],
) -> Vec<RichTextLineSegment> {
    segments
        .iter()
        .cloned()
        .map(|segment| {
            let Some(line) = result.lines.get(segment.line_index as usize) else {
                return segment;
            };
            let line_clusters: Vec<_> = line
                .cluster_range
                .into_iter()
                .filter_map(|index| result.clusters.get(index as usize))
                .collect();
            let first_cluster = line_clusters
                .iter()
                .find(|cluster| cluster.range.end() > segment.range.start());
            let last_cluster = line_clusters
                .iter()
                .rev()
                .find(|cluster| cluster.range.start() < segment.range.end());
            let leading_glue = first_cluster
                .filter(|cluster| segment.range.start() == cluster.range.start())
                .and_then(|cluster| {
                    result
                        .layout
                        .clusters
                        .iter()
                        .find(|decision| decision.range == cluster.range)
                })
                .map(|decision| decision.leading_glue.remaining())
                .unwrap_or(0.0);
            let trailing_glue = last_cluster
                .filter(|cluster| segment.range.end() == cluster.range.end())
                .and_then(|cluster| {
                    result
                        .layout
                        .clusters
                        .iter()
                        .find(|decision| decision.range == cluster.range)
                })
                .map(|decision| decision.trailing_glue.remaining())
                .unwrap_or(0.0);
            let left = (segment.left + leading_glue).min(segment.right);
            RichTextLineSegment {
                left,
                right: (segment.right - trailing_glue).max(left),
                ..segment
            }
        })
        .collect()
}

impl LayoutResult {
    /// Resolves the physical center line used by Tiqian's underline/strike-through renderers.
    /// Consumers drawing a custom stroke style reuse this query instead of guessing from a line box.
    pub fn rich_text_decoration_line_y(
        &self,
        segment: &RichTextLineSegment,
        stroke_width: f32,
    ) -> f32 {
        let Some(kind) = segment_layer(segment).map(|layer| &layer.kind) else {
            log::warn!("rich-text segment lacks decoration layer; returning zero line position");
            return 0.0;
        };
        if !matches!(
            kind,
            RichTextLayerKind::Underline { .. } | RichTextLayerKind::LineThrough { .. }
        ) {
            log::warn!("rich-text segment lacks decoration layer; returning zero line position");
            return 0.0;
        }
        let stroke_width = if stroke_width.is_finite() && stroke_width >= 0.0 {
            stroke_width
        } else {
            log::warn!("invalid rich-text decoration stroke width; using zero");
            0.0
        };
        let style = resolved_text_style_at(self, segment.range.start());
        let raw_line_y = if matches!(kind, RichTextLayerKind::Underline { .. }) {
            segment.baseline + style.font_size * INTERLINEAR_UNDERLINE_OFFSET_EM
        } else {
            // `IdeographicMetricBoxLineThroughCenter`: a Chinese strike-through bisects the
            // resolved style's declared 字身框. Prefer its real ideographic metric decision; the
            // shared 0.88/0.12 em fallback is used only when the platform supplied no metrics.
            let (face_top, face_bottom) = uniform_text_style_vertical_bounds(
                self,
                segment,
                &self.layout.font_metrics,
                &style,
            );
            (face_top + face_bottom) / 2.0
        };
        raw_line_y.clamp(
            segment.top + stroke_width / 2.0,
            segment.bottom - stroke_width / 2.0,
        )
    }
}

/// 返回 `offset` 处的光标矩形，默认宽度为 1 像素。
///
/// x 位置由 Tiqian 的 cluster advance 推导；多 source 单元 cluster 内部按
/// `SourceRangeLinearClusterSplit` 比例落点。
pub fn get_cursor_rect(result: &LayoutResult, offset: ScalarOffset) -> Rect {
    get_cursor_rect_with_width(result, offset, 1.0)
}

/// 返回空输入段落的行盒几何。
///
/// 空文本布局不会向 [`LayoutResult::lines`] 产出条目；布局引擎对空文本提供该单行几何，
/// 供光标、空段选区占位与编辑层坐标查询使用。
pub fn empty_line_box(result: &LayoutResult) -> Option<&LineBox> {
    result.layout.empty_line.as_ref()
}

/// 空文本结果的光标矩形；不存在空行几何时保持历史全零返回。
pub(crate) fn empty_line_cursor_rect(result: &LayoutResult, width: f32) -> Rect {
    empty_line_box(result)
        .map(|line| cursor_rect_for_line(line, &[], ScalarOffset::ZERO, width))
        .unwrap_or(Rect {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        })
}

/// 返回 `offset` 处指定视觉宽度的光标矩形。
pub fn get_cursor_rect_with_width(result: &LayoutResult, offset: ScalarOffset, width: f32) -> Rect {
    if result.lines.is_empty() {
        return empty_line_cursor_rect(result, width);
    }
    let text_index = text_interaction_index(result);
    cursor_rect_with_text_index(result, &text_index, offset, width)
}

pub(crate) fn cursor_rect_with_text_index(
    result: &LayoutResult,
    text_index: &TextInteractionIndex,
    offset: ScalarOffset,
    width: f32,
) -> Rect {
    if result.lines.is_empty() {
        return empty_line_cursor_rect(result, width);
    }
    let text_length = result.input.content.text.scalar_len();
    let clamped = text_index.coerce_offset(offset.min(text_length), SourceBoundaryBias::Nearest);
    let line_index = line_index_for_clamped_offset(result, clamped).max(0) as usize;
    let line = &result.lines[line_index];
    let clusters = positioned_clusters_for_line(result, line_index as i32, line);
    cursor_rect_for_line(line, &clusters, clamped, width)
}

pub(crate) fn cursor_rect_for_line(
    line: &LineBox,
    clusters: &[PositionedCluster],
    clamped: ScalarOffset,
    width: f32,
) -> Rect {
    let x = caret_x_for_line(clusters, line.indent, clamped);
    Rect {
        left: x,
        top: line.top,
        right: x + width,
        bottom: line.bottom,
    }
}

fn caret_x_for_line(clusters: &[PositionedCluster], line_indent: f32, offset: ScalarOffset) -> f32 {
    if clusters.is_empty() {
        return line_indent;
    }
    if offset <= clusters[0].range.start() {
        return clusters[0].left;
    }
    if offset >= clusters[clusters.len() - 1].range.end() {
        return clusters[clusters.len() - 1].right;
    }
    let index = clusters.partition_point(|cluster| cluster.range.end() < offset);
    let cluster = clusters
        .get(index)
        .expect("source offset must belong to a positioned cluster");
    if offset < cluster.range.start() || offset > cluster.range.end() {
        panic!("source offset must belong to a positioned cluster");
    }
    x_for_offset(cluster, offset)
}

/// 返回单行贡献的选区高亮矩形。
///
/// 这是 replay 调用方共享的唯一行级选区几何实现。除了占用 cluster 的分段外，被选中的显式换行
/// 会在行内容后合成占位，使只选中换行符或空行时也有可见几何。软换行不生成占位。
pub(crate) fn selection_box_for_line<'a>(
    result: &'a LayoutResult,
    line: &LineBox,
    positioned: &[PositionedCluster],
    text_index: &TextInteractionIndex,
    start: ScalarOffset,
    end: ScalarOffset,
    break_width_cache: &mut Option<(&'a TextStyle, f32)>,
) -> Option<Rect> {
    if positioned.is_empty() {
        return None;
    }
    let line_start = start.max(positioned[0].range.start());
    let line_end = end.min(positioned[positioned.len() - 1].range.end());
    let mut left: Option<f32> = None;
    let mut right: Option<f32> = None;
    if line_start < line_end {
        let content_left = if line_start > positioned[0].range.start() {
            caret_x_for_line(
                positioned,
                line.indent,
                text_index.coerce_offset(line_start, SourceBoundaryBias::Nearest),
            )
        } else {
            positioned[0].left
        };
        let content_right = if line_end < positioned[positioned.len() - 1].range.end() {
            caret_x_for_line(
                positioned,
                line.indent,
                text_index.coerce_offset(line_end, SourceBoundaryBias::Nearest),
            )
        } else {
            positioned[positioned.len() - 1].right
        };
        if content_right > content_left {
            left = Some(content_left);
            right = Some(content_right);
        }
    }
    if let Some(break_range) = explicit_line_break_range(line, positioned)
        && start < break_range.end()
        && end > break_range.start()
    {
        let break_left = positioned
            .last()
            .map_or(line.indent, |cluster| cluster.left);
        let break_right =
            break_left + selected_line_break_width(result, break_range.start(), break_width_cache);
        left = Some(left.map_or(break_left, |value| value.min(break_left)));
        right = Some(right.map_or(break_right, |value| value.max(break_right)));
    }
    let (left, right) = (left?, right?);
    (right > left).then_some(Rect {
        left,
        top: line.top,
        right,
        bottom: line.bottom,
    })
}

pub(crate) fn explicit_line_break_range(
    line: &LineBox,
    positioned: &[PositionedCluster],
) -> Option<TextRange> {
    if line.end_reason != LineEndReason::MandatoryBreak || line.ellipsis.is_some() {
        return None;
    }
    let last = positioned.last()?;
    (last.range.end() == line.range.end()).then_some(last.range)
}

fn selected_line_break_width<'a>(
    result: &'a LayoutResult,
    break_offset: ScalarOffset,
    cache: &mut Option<(&'a TextStyle, f32)>,
) -> f32 {
    let style = resolved_text_style_ref_at(result, break_offset);
    if let Some((cached_style, width)) = cache
        && (core::ptr::eq(*cached_style, style) || same_font_metric_style(cached_style, style))
    {
        return *width;
    }
    let face_height = result
        .layout
        .font_metrics
        .iter()
        .filter(|metric| {
            same_font_metric_style(
                resolved_text_style_ref_at(result, metric.range.start()),
                style,
            )
        })
        .find(|metric| metric.metric_box == MetricBox::IdeographicEmBox)
        .or_else(|| {
            result.layout.font_metrics.iter().find(|metric| {
                same_font_metric_style(
                    resolved_text_style_ref_at(result, metric.range.start()),
                    style,
                )
            })
        })
        .map(|metric| metric.ascent + metric.descent)
        .unwrap_or(
            style.font_size * (BACKGROUND_FALLBACK_ASCENT_EM + BACKGROUND_FALLBACK_DESCENT_EM),
        );
    let width = face_height * SELECTED_LINE_BREAK_WIDTH_RATIO;
    *cache = Some((style, width));
    width
}

/// 对静态文本点位置做命中测试，并按最近交互边界吸附。
pub fn get_offset_for_position(result: &LayoutResult, x: f32, y: f32) -> ScalarOffset {
    let text_index = text_interaction_index(result);
    offset_for_position_with_text_index(result, &text_index, x, y)
}

pub(crate) fn offset_for_position_with_text_index(
    result: &LayoutResult,
    text_index: &TextInteractionIndex,
    x: f32,
    y: f32,
) -> ScalarOffset {
    if result.lines.is_empty() {
        return ScalarOffset::ZERO;
    }
    let line_index = nearest_line_for_position(result, y);
    let line = &result.lines[line_index];
    let positioned = positioned_clusters_for_line(result, line_index as i32, line);
    offset_for_position_in_line(line, &positioned, text_index, x)
}

pub(crate) fn offset_for_position_in_line(
    line: &LineBox,
    positioned: &[PositionedCluster],
    text_index: &TextInteractionIndex,
    x: f32,
) -> ScalarOffset {
    if positioned.is_empty() {
        return line.range.start();
    }
    if x <= positioned[0].left {
        return positioned[0].range.start();
    }
    if x >= positioned[positioned.len() - 1].right {
        return positioned[positioned.len() - 1].range.end();
    }
    let cluster = cluster_at_or_nearest(positioned, x);
    text_index.coerce_offset(offset_for_x(cluster, x), SourceBoundaryBias::Nearest)
}

/// 对静态文本的 selection endpoint 做 hit-test，并吸附到安全的 source interaction boundary。
/// 这会保留 word layout atom 内逐 scalar 的 Latin selection，同时不会返回组合序列、emoji ZWJ
/// 序列或其他 grouped source unit 的内部位置。
pub fn get_selection_offset_for_position(result: &LayoutResult, x: f32, y: f32) -> ScalarOffset {
    let text_index = text_interaction_index(result);
    selection_offset_for_position_with_text_index(result, &text_index, x, y)
}

pub(crate) fn selection_offset_for_position_with_text_index(
    result: &LayoutResult,
    text_index: &TextInteractionIndex,
    x: f32,
    y: f32,
) -> ScalarOffset {
    if result.lines.is_empty() {
        return ScalarOffset::ZERO;
    }
    let line_index = nearest_line_for_position(result, y);
    let line = &result.lines[line_index];
    let positioned = positioned_clusters_for_line(result, line_index as i32, line);
    selection_offset_in_line(line, &positioned, text_index, x, |offset| {
        cursor_rect_with_text_index(result, text_index, offset, 1.0).left
    })
}

pub(crate) fn selection_offset_in_line(
    line: &LineBox,
    positioned: &[PositionedCluster],
    text_index: &TextInteractionIndex,
    x: f32,
    cursor_x: impl Fn(ScalarOffset) -> f32,
) -> ScalarOffset {
    if positioned.is_empty() {
        return text_index.coerce_offset(line.range.start(), SourceBoundaryBias::Nearest);
    }
    if x <= positioned[0].left {
        return text_index.coerce_offset(positioned[0].range.start(), SourceBoundaryBias::Nearest);
    }
    if x >= positioned[positioned.len() - 1].right {
        return text_index.coerce_offset(
            positioned[positioned.len() - 1].range.end(),
            SourceBoundaryBias::Nearest,
        );
    }
    let cluster = cluster_at_or_nearest(positioned, x);
    let raw_offset = offset_for_x(cluster, x);
    let backward = text_index.coerce_offset(raw_offset, SourceBoundaryBias::Backward);
    let forward = text_index.coerce_offset(raw_offset, SourceBoundaryBias::Forward);
    if backward == forward {
        return backward;
    }
    let backward_distance = (cursor_x(backward) - x).abs();
    let forward_distance = (cursor_x(forward) - x).abs();
    if backward_distance < forward_distance {
        backward
    } else {
        forward
    }
}

/// 将外部 scalar offset 吸附到安全的 caret 或选区端点。
///
/// 此函数为插入点选择一个 interaction boundary，按 `bias` 决定内部位置落向前、后或最近边界。
/// 双击选词不使用该吸附规则，应由 [`get_selection_word_boundary`] 保持原始 scalar offset 并查找其所属
/// interaction unit，避免把对象内部位置或组合序列内部位置归到相邻内容。
pub fn coerce_selection_offset(
    result: &LayoutResult,
    offset: ScalarOffset,
    bias: SourceBoundaryBias,
) -> ScalarOffset {
    text_interaction_index(result).coerce_offset(offset, bias)
}

/// 将双击位置扩展为静态文本中的选词范围。
///
/// 与 [`coerce_selection_offset`] 不同，此函数不按最近边界吸附输入 offset。合法的 scalar offset
/// 仍可能位于组合序列或 ZWJ 序列等 interaction unit 内部；函数保留该 offset，以便选择其所属的
/// 完整 unit。对象范围也在此之前直接命中，避免将对象内部位置错误地归到相邻文本。
/// `SourceInteractionWordExpansion` joins adjacent letter/digit/connector graphemes, keeps Han
/// ideographs individually selectable, groups adjacent whitespace, and otherwise returns exactly
/// one source interaction unit. It does not depend on shaping-cluster width or line-break atoms.
pub fn get_selection_word_boundary(result: &LayoutResult, offset: ScalarOffset) -> TextRange {
    text_interaction_index(result).word_range(offset)
}

/// Returns the word/source unit visually under a point. Unlike caret hit testing, a point in the
/// right half of one Han box still belongs to that ideograph instead of the following insertion
/// boundary.
pub fn get_selection_word_boundary_for_position(
    result: &LayoutResult,
    x: f32,
    y: f32,
) -> Option<TextRange> {
    if result.lines.is_empty() || result.input.content.text.is_empty() {
        return None;
    }
    let text_index = text_interaction_index(result);
    let line_index = nearest_line_for_position(result, y);
    let positioned =
        positioned_clusters_for_line(result, line_index as i32, &result.lines[line_index]);
    word_range_for_position_in_line(&result.lines[line_index], &positioned, &text_index, x)
}

pub(crate) fn word_range_for_position_in_line(
    line: &LineBox,
    positioned: &[PositionedCluster],
    text_index: &TextInteractionIndex,
    x: f32,
) -> Option<TextRange> {
    if positioned.is_empty() || line.ellipsis.is_some() && x >= positioned.last()?.right {
        return None;
    }
    let cluster = cluster_at_or_nearest(positioned, x);
    if cluster.range.is_empty() {
        return None;
    }
    let source_unit_offset =
        offset_for_x(cluster, x).clamp(cluster.range.start(), cluster.range.end() - 1);
    let word = text_index.word_range(source_unit_offset);
    Some(if line.ellipsis.is_some() {
        TextRange::new(word.start(), word.end().min(line.range.end()))
    } else {
        word
    })
}

pub(crate) fn cluster_at_or_nearest(
    positioned: &[PositionedCluster],
    x: f32,
) -> &PositionedCluster {
    let index = positioned.partition_point(|cluster| cluster.right < x);
    let candidate = index.min(positioned.len() - 1);
    let cluster = &positioned[candidate];
    if x >= cluster.left && x <= cluster.right {
        return cluster;
    }
    let mut best = cluster;
    if candidate > 0 {
        let previous = &positioned[candidate - 1];
        let previous_distance = (x - previous.left).abs().min((x - previous.right).abs());
        let candidate_distance = (x - cluster.left).abs().min((x - cluster.right).abs());
        if previous_distance <= candidate_distance {
            best = previous;
        }
    }
    if best.right < x {
        let first = positioned.partition_point(|cluster| cluster.right < best.right);
        return &positioned[first];
    }
    best
}

pub(crate) fn text_interaction_index(result: &LayoutResult) -> TextInteractionIndex {
    let inline_objects: Vec<TextRange> = result
        .input
        .inline_objects
        .iter()
        .map(|inline_object| inline_object.range)
        .collect();
    TextInteractionIndex::with_inline_objects(&result.input.content.text, &inline_objects)
}

/// 一次查询共用的只读索引；重复 range 保留原查询的首次匹配和 glyph 顺序。
struct PositionedClusterLookup<'a> {
    glyphs: HashMap<TextRange, Vec<&'a Glyph>>,
    leading_consumed: HashMap<TextRange, f32>,
    leading_gap: HashMap<TextRange, f32>,
}

impl<'a> PositionedClusterLookup<'a> {
    fn new(result: &'a LayoutResult) -> Self {
        let mut glyphs: HashMap<TextRange, Vec<&Glyph>> = HashMap::new();
        for glyph in result.glyph_runs.iter().flat_map(|run| &run.glyphs) {
            if glyph.cluster_range.length() > 1 {
                glyphs.entry(glyph.cluster_range).or_default().push(glyph);
            }
        }
        let mut leading_consumed = HashMap::new();
        for decision in &result.layout.clusters {
            if decision.leading_glue.consumed > 0.0 {
                leading_consumed
                    .entry(decision.range)
                    .or_insert(decision.leading_glue.consumed);
            }
        }
        let mut leading_gap = HashMap::new();
        for decision in &result.layout.white_space.auto_space {
            if decision.side == AutoSpaceSide::Leading {
                leading_gap
                    .entry(decision.cluster_range)
                    .or_insert(-decision.total_reduction);
            }
        }
        for decision in &result.layout.white_space.line_adjustments {
            if decision.adjustment.action
                == crate::layout::white_space::LineWhiteSpaceAction::RemoveAutoSpaceStart
            {
                let cluster = &result.clusters[decision.adjustment.cluster_index as usize];
                leading_gap.remove(&cluster.range);
            }
        }
        Self {
            glyphs,
            leading_consumed,
            leading_gap,
        }
    }
}

fn positioned_clusters_for_line(
    result: &LayoutResult,
    line_index: i32,
    line: &LineBox,
) -> Vec<PositionedCluster> {
    positioned_clusters_for_line_with_lookup(
        result,
        line_index,
        line,
        &PositionedClusterLookup::new(result),
    )
}

fn positioned_clusters_for_line_with_lookup(
    result: &LayoutResult,
    line_index: i32,
    line: &LineBox,
    lookup: &PositionedClusterLookup<'_>,
) -> Vec<PositionedCluster> {
    let mut x = line.indent;
    let mut positioned = Vec::new();
    for (index_in_line, cluster_index) in line.cluster_range.into_iter().enumerate() {
        let cluster = &result.clusters[cluster_index as usize];
        let leading_consumed = lookup
            .leading_consumed
            .get(&cluster.range)
            .copied()
            .unwrap_or(0.0);
        // The applied autospace width is recorded on the decision (an Insert gap is a
        // negative reduction, `AutoSpacePolicy.gapEm` at apply time) — geometry reads
        // the recorded value instead of re-deriving a constant (ADR 0009 amendment).
        let leading_gap = if index_in_line == 0 {
            0.0
        } else {
            lookup
                .leading_gap
                .get(&cluster.range)
                .copied()
                .unwrap_or(0.0)
        };
        let draw_x = x + cluster.leading_layout_advance + cluster.glyph_inline_shift + leading_gap
            - leading_consumed;
        // Interior source-offset boundaries from the shaped glyph origins, so a caret/selection
        // endpoint inside a proportional Latin word lands on the real letter edge. Only when the run
        // emitted one glyph per source unit (typical Latin); ligatures/complex runs stay None and
        // callers interpolate linearly. The two ends are always the occupied box edges — a
        // full-width punctuation glyph advancing past its compressed cluster box must not overshoot.
        let right = x + cluster.advance;
        let glyphs = lookup
            .glyphs
            .get(&cluster.range)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let source_stops =
            if cluster.range.length() > 1 && glyphs.len() == cluster.range.length() as usize {
                let mut stops = Vec::with_capacity(cluster.range.length() as usize + 1);
                stops.push(x);
                for glyph in glyphs.iter().skip(1) {
                    stops.push((draw_x + glyph.x).clamp(x, right));
                }
                stops.push(right);
                Some(stops)
            } else {
                None
            };
        positioned.push(
            PositionedCluster::builder(
                line_index,
                cluster_index,
                cluster.range,
                x,
                line.top,
                right,
                line.bottom,
                line.baseline + cluster.baseline_shift,
            )
            .draw_x(draw_x)
            .source_stops(source_stops)
            .build(),
        );
        x += cluster.advance;
    }
    with_ruby_selection_geometry(result, positioned, line_index)
}

fn nearest_interaction_offset(result: &LayoutResult, offset: ScalarOffset) -> ScalarOffset {
    coerce_selection_offset(result, offset, SourceBoundaryBias::Nearest)
}

fn nearest_line_for_offset(result: &LayoutResult, offset: ScalarOffset) -> i32 {
    let lines = &result.lines;
    let last_index = lines
        .len()
        .checked_sub(1)
        .expect("nearest line requires a non-empty LayoutResult");
    let index = lines.partition_point(|line| line.range.end() <= offset);
    let mut best_index = index.min(last_index);
    let best_distance = source_line_distance(&lines[best_index], offset);
    if index > 0 {
        let left_index = if index == lines.len() {
            lines.len().saturating_sub(2)
        } else {
            index - 1
        };
        if left_index < best_index
            && source_line_distance(&lines[left_index], offset) <= best_distance
        {
            best_index = left_index;
        }
    }
    best_index as i32
}

fn source_line_distance(line: &LineBox, offset: ScalarOffset) -> i32 {
    if offset < line.range.start() {
        line.range.start() - offset
    } else if offset > line.range.end() {
        offset - line.range.end()
    } else {
        0
    }
}

pub(crate) fn nearest_line_for_position(result: &LayoutResult, y: f32) -> usize {
    let lines = &result.lines;
    if y.is_nan() {
        lines
            .first()
            .expect("nearest line requires a non-empty LayoutResult");
        return 0;
    }
    let first_after = lines.partition_point(|line| line.bottom < y);
    let mut best_index = first_after.min(lines.len() - 1);
    let best_distance = line_y_distance(&lines[best_index], y);
    if first_after > 0 {
        let left_index = if first_after == lines.len() {
            lines.len().saturating_sub(2)
        } else {
            first_after - 1
        };
        if left_index < best_index {
            let left_distance = line_y_distance(&lines[left_index], y);
            if left_distance <= best_distance {
                best_index = left_index;
            }
        }
    }
    best_index
}

fn line_y_distance(line: &LineBox, y: f32) -> f32 {
    if y < line.top {
        line.top - y
    } else if y > line.bottom {
        y - line.bottom
    } else {
        0.0
    }
}

pub(crate) fn x_for_offset(cluster: &PositionedCluster, offset: ScalarOffset) -> f32 {
    if cluster.range.length() <= 0 {
        return cluster.left;
    }
    let index = (offset - cluster.range.start()).clamp(0, cluster.range.length()) as usize;
    if let Some(stops) = &cluster.source_stops {
        return stops[index];
    }
    cluster.left + cluster.width() * index as f32 / cluster.range.length() as f32
}

pub(crate) fn offset_for_x(cluster: &PositionedCluster, x: f32) -> ScalarOffset {
    if cluster.range.length() <= 0 {
        return cluster.range.start();
    }
    if let Some(stops) = &cluster.source_stops {
        let best = nearest_source_stop_index(stops, x) as i32;
        return (cluster.range.start() + best).clamp(cluster.range.start(), cluster.range.end());
    }
    if cluster.width() <= 0.0 {
        return cluster.range.start();
    }
    let ratio = ((x - cluster.left) / cluster.width()).clamp(0.0, 1.0);
    (cluster.range.start() + round(ratio * cluster.range.length() as f32) as i32)
        .clamp(cluster.range.start(), cluster.range.end())
}

fn nearest_source_stop_index(stops: &[f32], x: f32) -> usize {
    if stops.is_empty() || !x.is_finite() {
        return 0;
    }
    let index = stops.partition_point(|&stop| stop < x);
    if index == 0 {
        return 0;
    }
    if index >= stops.len() {
        let last = stops[stops.len() - 1];
        return stops.partition_point(|&stop| stop < last);
    }
    let left = index - 1;
    if (x - stops[left]).abs() <= (stops[index] - x).abs() {
        left
    } else {
        index
    }
}

fn slice_rect(cluster: &PositionedCluster, start: ScalarOffset, end: ScalarOffset) -> Rect {
    if cluster.range.length() <= 0 || cluster.width() <= 0.0 {
        return cluster.rect();
    }
    Rect {
        left: x_for_offset(cluster, start),
        top: cluster.top,
        right: x_for_offset(cluster, end),
        bottom: cluster.bottom,
    }
}

fn natural_advance_by_range(result: &LayoutResult) -> Vec<(TextRange, f32)> {
    let mut out: Vec<(TextRange, f32)> = Vec::new();
    for glyph in result.glyph_runs.iter().flat_map(|run| run.glyphs.iter()) {
        if let Some((_, advance)) = out
            .iter_mut()
            .find(|(range, _)| *range == glyph.cluster_range)
        {
            *advance += glyph.advance;
        } else {
            out.push((glyph.cluster_range, glyph.advance));
        }
    }
    out
}

fn ruby_spread_by_range(result: &LayoutResult) -> Vec<(TextRange, f32)> {
    result
        .layout
        .clusters
        .iter()
        .filter(|decision| decision.ruby_spread != 0.0)
        .map(|decision| (decision.range, decision.ruby_spread))
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct SelectionBounds {
    left: f32,
    right: f32,
}

fn with_ruby_selection_geometry(
    result: &LayoutResult,
    positioned: Vec<PositionedCluster>,
    line_index: i32,
) -> Vec<PositionedCluster> {
    let rubies: Vec<_> = result
        .layout
        .annotations
        .ruby
        .iter()
        .filter(|ruby| ruby.line_index == line_index && ruby.width > 0.0)
        .collect();
    if rubies.is_empty() {
        return positioned;
    }

    let natural_advances = natural_advance_by_range(result);
    let ruby_spreads = ruby_spread_by_range(result);
    let mut bounds: Vec<_> = positioned
        .iter()
        .map(|cluster| {
            let ruby_spread = ruby_spreads
                .iter()
                .find(|(range, _)| *range == cluster.range)
                .map(|(_, spread)| *spread)
                .unwrap_or(0.0);
            SelectionBounds {
                left: cluster.left,
                right: (cluster.right - ruby_spread).max(cluster.left),
            }
        })
        .collect();
    let center_of = |cluster: &PositionedCluster| {
        let natural = natural_advances
            .iter()
            .find(|(range, _)| *range == cluster.range)
            .map(|(_, advance)| *advance)
            .unwrap_or_else(|| {
                cluster.width()
                    - ruby_spreads
                        .iter()
                        .find(|(range, _)| *range == cluster.range)
                        .map(|(_, spread)| *spread)
                        .unwrap_or(0.0)
            });
        cluster.draw_x + natural.max(0.0) / 2.0
    };

    for ruby in rubies {
        let base_indices: Vec<_> = positioned
            .iter()
            .enumerate()
            .filter(|(_, cluster)| {
                cluster.range.start() >= ruby.base_range.start()
                    && cluster.range.end() <= ruby.base_range.end()
            })
            .map(|(index, _)| index)
            .collect();
        if base_indices.is_empty() {
            continue;
        }
        let centers: Vec<_> = base_indices
            .iter()
            .map(|index| center_of(&positioned[*index]))
            .collect();
        let ruby_left = ruby.center_x - ruby.width / 2.0;
        let ruby_right = ruby.center_x + ruby.width / 2.0;
        for (index, base_index) in base_indices.iter().enumerate() {
            let segment_left = if index == 0 {
                ruby_left
            } else {
                ruby_left.max((centers[index - 1] + centers[index]) / 2.0)
            };
            let segment_right = if index == base_indices.len() - 1 {
                ruby_right
            } else {
                ruby_right.min((centers[index] + centers[index + 1]) / 2.0)
            };
            let bound = &mut bounds[*base_index];
            bound.left = bound.left.min(segment_left);
            bound.right = bound.right.max(segment_right);
        }
    }

    for index in 0..bounds.len().saturating_sub(1) {
        let (left_bounds, right_bounds) = bounds.split_at_mut(index + 1);
        let left = &mut left_bounds[index];
        let right = &mut right_bounds[0];
        if left.right <= right.left {
            continue;
        }
        let boundary = ((center_of(&positioned[index]) + center_of(&positioned[index + 1])) / 2.0)
            .clamp(left.left.min(right.left), left.right.max(right.right));
        left.right = left.right.min(boundary).max(left.left);
        right.left = right.left.max(boundary).min(right.right);
    }

    positioned
        .into_iter()
        .enumerate()
        .map(|(index, cluster)| {
            let bound = bounds[index];
            // Ruby redistributes occupied boxes to fill the annotation width, so absolute per-source
            // glyph stops no longer align; selection and bounding boxes interpolate linearly over the
            // redistributed box on ruby lines.
            PositionedCluster {
                left: bound.left,
                right: bound.right,
                source_stops: None,
                ..cluster
            }
        })
        .collect()
}
