use alloc::{vec, vec::Vec};

use super::geometry::{Rect, ScalarOffset, TextRange};
use super::layout_model::LayoutResult;
use super::layout_queries::{
    PositionedCluster, cursor_rect_for_line, empty_line_cursor_rect, line_index_for_clamped_offset,
    line_index_for_offset, nearest_line_for_position, offset_for_position_in_line,
    positioned_clusters, selection_box_for_line, selection_offset_in_line, text_interaction_index,
    word_range_for_position_in_line,
};
use super::source_interaction_boundaries::{SourceBoundaryBias, TextInteractionIndex};

/// 一次布局查询共用的轻量交互索引。
///
/// 索引只缓存交互需要的源文本边界、词范围、行内 positioned cluster 与按行分组结果，
/// 不包含富文本背景、装饰等编辑无关数据。所有查询仍与传入的 [`LayoutResult`] 保持一致。
#[derive(Clone, Debug)]
pub struct LayoutInteractionIndex {
    pub positioned_clusters: Vec<PositionedCluster>,
    pub positioned_clusters_by_line: Vec<Vec<PositionedCluster>>,
    pub text: TextInteractionIndex,
}

impl LayoutInteractionIndex {
    pub fn new(result: &LayoutResult) -> Self {
        let positioned_clusters = positioned_clusters(result);
        let mut positioned_clusters_by_line = vec![Vec::new(); result.lines.len()];
        for positioned in &positioned_clusters {
            if let Some(line) = positioned_clusters_by_line.get_mut(positioned.line_index as usize)
            {
                line.push(positioned.clone());
            }
        }
        Self {
            positioned_clusters,
            positioned_clusters_by_line,
            text: text_interaction_index(result),
        }
    }

    pub fn clusters_for_line(&self, line_index: usize) -> &[PositionedCluster] {
        self.positioned_clusters_by_line
            .get(line_index)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn line_for_offset(&self, result: &LayoutResult, offset: ScalarOffset) -> i32 {
        line_index_for_offset(result, &self.text, offset)
    }

    pub fn line_for_position(&self, result: &LayoutResult, y: f32) -> Option<usize> {
        (!result.lines.is_empty()).then(|| nearest_line_for_position(result, y))
    }

    pub fn cursor_rect(&self, result: &LayoutResult, offset: ScalarOffset, width: f32) -> Rect {
        if result.lines.is_empty() {
            return empty_line_cursor_rect(result, width);
        }
        let text_length = result.input.content.text.scalar_len();
        let clamped = self
            .text
            .coerce_offset(offset.min(text_length), SourceBoundaryBias::Nearest);
        let line_index = line_index_for_clamped_offset(result, clamped).max(0) as usize;
        let line = &result.lines[line_index];
        cursor_rect_for_line(line, self.clusters_for_line(line_index), clamped, width)
    }

    pub fn offset_for_position(&self, result: &LayoutResult, x: f32, y: f32) -> ScalarOffset {
        if result.lines.is_empty() {
            return ScalarOffset::ZERO;
        }
        let line_index = nearest_line_for_position(result, y);
        let line = &result.lines[line_index];
        offset_for_position_in_line(line, self.clusters_for_line(line_index), &self.text, x)
    }

    pub fn selection_offset_for_position(
        &self,
        result: &LayoutResult,
        x: f32,
        y: f32,
    ) -> ScalarOffset {
        if result.lines.is_empty() {
            return ScalarOffset::ZERO;
        }
        let line_index = nearest_line_for_position(result, y);
        let line = &result.lines[line_index];
        selection_offset_in_line(
            line,
            self.clusters_for_line(line_index),
            &self.text,
            x,
            |offset| self.cursor_rect(result, offset, 1.0).left,
        )
    }

    pub fn selection_word_range_for_position(
        &self,
        result: &LayoutResult,
        x: f32,
        y: f32,
    ) -> Option<TextRange> {
        if result.lines.is_empty() || result.input.content.text.is_empty() {
            return None;
        }
        let line_index = nearest_line_for_position(result, y);
        word_range_for_position_in_line(
            &result.lines[line_index],
            self.clusters_for_line(line_index),
            &self.text,
            x,
        )
    }

    pub fn selection_boxes(&self, result: &LayoutResult, range: TextRange) -> Vec<Rect> {
        if range.is_empty() || result.lines.is_empty() {
            return Vec::new();
        }
        let text_length = result.input.content.text.scalar_len();
        let start = range.start().min(text_length);
        let end = range.end().min(text_length).max(start);
        if start == end {
            return Vec::new();
        }
        let last_index = result.lines.len() - 1;
        let first_line = result
            .lines
            .partition_point(|line| line.range.end() <= start)
            .min(last_index);
        let last_line = result
            .lines
            .partition_point(|line| line.range.start() < end)
            .saturating_sub(1)
            .max(first_line)
            .min(last_index);
        let mut boxes = Vec::new();
        let mut break_width_cache = None;
        for line_index in first_line..=last_line {
            let line = &result.lines[line_index];
            if let Some(rect) = selection_box_for_line(
                result,
                line,
                self.clusters_for_line(line_index),
                &self.text,
                start,
                end,
                &mut break_width_cache,
            ) {
                boxes.push(rect);
            }
        }
        boxes
    }
}
