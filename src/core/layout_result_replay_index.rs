use crate::common::{Arc, HashMap};
use alloc::{string::String, vec::Vec};

use super::geometry::{Rect, ScalarOffset, TextRange};
use super::layout_interaction_index::LayoutInteractionIndex;
use super::layout_model::{Glyph, LayoutResult};
use super::layout_queries::{
    DecorationClusterSegment, RichTextLayerClusterSegment, RichTextLineSegment,
};
use crate::font::font_policy::FontRole;

/// Immutable lookup data derived exclusively from one [`LayoutResult`].
#[derive(Clone, Debug)]
pub struct LayoutResultReplayIndex {
    pub interaction: LayoutInteractionIndex,
    pub rich_text_segments: Vec<RichTextLineSegment>,
    pub rich_text_background_segments: Vec<RichTextLineSegment>,
    pub rich_text_decoration_segments: Vec<RichTextLineSegment>,
    pub rich_text_layer_cluster_segments: Vec<RichTextLayerClusterSegment>,
    pub decoration_cluster_segments: Vec<DecorationClusterSegment>,
    pub glyphs_by_cluster_range: HashMap<TextRange, Vec<Glyph>>,
    /// 按 cluster 引用共享的 OpenType feature 列表。
    ///
    /// 同一 glyph run 内所有 cluster 共用一份不可变列表，因此不逐 cluster 复制字符串。
    pub open_type_features_by_cluster_range: HashMap<TextRange, Arc<[String]>>,
    pub font_role_by_cluster_range: HashMap<TextRange, Option<FontRole>>,
}

/// Builds immutable replay lookup data from one final layout result.
pub fn to_replay_index(result: &LayoutResult) -> LayoutResultReplayIndex {
    let interaction = LayoutInteractionIndex::new(result);
    let positioned_clusters = &interaction.positioned_clusters;
    let rich_text_segments =
        result.positioned_rich_text_segments_from_clusters(positioned_clusters);
    let rich_text_background_segments = result
        .rich_text_background_segments_from_occupied(&rich_text_segments, positioned_clusters);
    let rich_text_decoration_segments =
        result.rich_text_decoration_segments_from_occupied(&rich_text_segments);
    let rich_text_layer_cluster_segments =
        result.rich_text_layer_cluster_segments_from_clusters(positioned_clusters);
    let decoration_cluster_segments =
        result.decoration_cluster_segments_from_clusters(positioned_clusters);
    let mut open_type_features_by_cluster_range: HashMap<TextRange, Arc<[String]>> = HashMap::new();
    // 每个 glyph run 的 feature 只共享一份；同一 run 内的 cluster 共用该句柄。
    let mut shared_features: HashMap<usize, Arc<[String]>> = HashMap::new();
    let mut run_index = 0;
    for cluster in positioned_clusters {
        while result
            .glyph_runs
            .get(run_index)
            .is_some_and(|run| run.range.end() <= cluster.range.start())
        {
            run_index += 1;
        }
        let features = result
            .glyph_runs
            .get(run_index)
            .filter(|run| {
                cluster.range.start() >= run.range.start() && cluster.range.end() <= run.range.end()
            })
            .map(|run| {
                shared_features
                    .entry(run_index)
                    .or_insert_with(|| Arc::from(run.open_type_features.as_slice()))
                    .clone()
            })
            .unwrap_or_default();
        open_type_features_by_cluster_range.insert(cluster.range, features);
    }
    let mut glyphs_by_cluster_range: HashMap<TextRange, Vec<Glyph>> = HashMap::new();
    let all_visible = positioned_clusters.len() == result.clusters.len();
    for glyph in result.glyph_runs.iter().flat_map(|run| &run.glyphs) {
        if all_visible || open_type_features_by_cluster_range.contains_key(&glyph.cluster_range) {
            glyphs_by_cluster_range
                .entry(glyph.cluster_range)
                .or_insert_with(|| Vec::with_capacity(1))
                .push(glyph.clone());
        }
    }
    let mut font_role_by_cluster_range = HashMap::new();
    let mut decision_index = 0;
    for positioned in positioned_clusters {
        let range = result.clusters[positioned.cluster_index as usize].range;
        while result
            .layout
            .font_roles
            .get(decision_index)
            .is_some_and(|decision| decision.range.end() <= range.start())
        {
            decision_index += 1;
        }
        let role = result
            .layout
            .font_roles
            .get(decision_index)
            .filter(|decision| {
                range.start() >= decision.range.start() && range.end() <= decision.range.end()
            })
            .map(|decision| decision.role);
        font_role_by_cluster_range.insert(range, role);
    }
    LayoutResultReplayIndex {
        interaction,
        rich_text_segments,
        rich_text_background_segments,
        rich_text_decoration_segments,
        rich_text_layer_cluster_segments,
        decoration_cluster_segments,
        glyphs_by_cluster_range,
        open_type_features_by_cluster_range,
        font_role_by_cluster_range,
    }
}

/// 使用不可变 replay 几何对选区端点做命中测试。
pub fn selection_offset_for_position(
    index: &LayoutResultReplayIndex,
    result: &LayoutResult,
    x: f32,
    y: f32,
) -> ScalarOffset {
    index
        .interaction
        .selection_offset_for_position(result, x, y)
}

/// 使用不可变 replay 几何返回点位置对应的词/源单元范围。
pub fn selection_word_range_for_position(
    index: &LayoutResultReplayIndex,
    result: &LayoutResult,
    x: f32,
    y: f32,
) -> Option<TextRange> {
    index
        .interaction
        .selection_word_range_for_position(result, x, y)
}

/// 使用不可变 replay 几何返回 `offset` 处的光标矩形，默认宽度为 1 像素。
pub fn cursor_rect(
    index: &LayoutResultReplayIndex,
    result: &LayoutResult,
    offset: ScalarOffset,
) -> Rect {
    cursor_rect_with_width(index, result, offset, 1.0)
}

/// 使用不可变 replay 几何返回 `offset` 处指定视觉宽度的光标矩形。
pub fn cursor_rect_with_width(
    index: &LayoutResultReplayIndex,
    result: &LayoutResult,
    offset: ScalarOffset,
    width: f32,
) -> Rect {
    index.interaction.cursor_rect(result, offset, width)
}

/// 使用不可变 replay 几何返回每条可见行的连续选区矩形。
pub fn selection_boxes(
    index: &LayoutResultReplayIndex,
    result: &LayoutResult,
    range: TextRange,
) -> Vec<Rect> {
    index.interaction.selection_boxes(result, range)
}
