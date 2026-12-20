use crate::core::geometry::{Rect, ScalarOffset};
use crate::core::layout_interaction_index::LayoutInteractionIndex;
use crate::core::layout_model::{LayoutResult, LineEndReason};
use crate::core::layout_queries::{cursor_rect_for_line, selection_offset_in_line};
use crate::core::source_interaction_boundaries::{
    InteractionWordKind, SourceBoundaryBias,
};

/// 光标在同一个 source offset 上的附着方向。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Affinity {
    /// 附着到逻辑上紧随其后的内容；在软换行边界处显示在下一行行首。
    #[default]
    Downstream,
    /// 附着到逻辑上前一个内容；在软换行边界处显示在上一行行尾。
    Upstream,
}

impl Affinity {
    pub fn invert(self) -> Self {
        match self {
            Self::Downstream => Self::Upstream,
            Self::Upstream => Self::Downstream,
        }
    }
}

/// 布局文本中的逻辑光标位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cursor {
    pub(crate) offset: ScalarOffset,
    pub(crate) affinity: Affinity,
}

impl Cursor {
    pub fn offset(self) -> ScalarOffset {
        self.offset
    }

    pub fn affinity(self) -> Affinity {
        self.affinity
    }

    pub(crate) fn raw(offset: ScalarOffset, affinity: Affinity) -> Self {
        Self { offset, affinity }
    }

    /// 从 source offset 构造光标并吸附到最近交互边界。
    pub fn from_offset(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        offset: ScalarOffset,
        affinity: Affinity,
    ) -> Self {
        let text_length = result.input.content.text.scalar_len();
        let clamped = offset.min(text_length);
        let snapped = index
            .text
            .coerce_offset(clamped, SourceBoundaryBias::Nearest);
        let affinity = if snapped == ScalarOffset::ZERO {
            Affinity::Downstream
        } else if snapped == text_length {
            Affinity::Upstream
        } else {
            affinity
        };
        Self {
            offset: snapped,
            affinity,
        }
    }

    /// 从布局坐标构造光标，落点落在最近交互边界。
    pub fn from_point(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        x: f32,
        y: f32,
    ) -> Self {
        if result.lines.is_empty() {
            return Self::from_offset(result, index, ScalarOffset::ZERO, Affinity::Downstream);
        }
        let line_index = index.line_for_position(result, y).unwrap_or(0);
        let line = &result.lines[line_index];
        let positioned = index.clusters_for_line(line_index);
        let text_length = result.input.content.text.scalar_len();
        if positioned.is_empty() {
            return line_start_cursor(result, index, line_index);
        }
        if x <= positioned[0].left {
            return line_start_cursor(result, index, line_index);
        }
        if x >= positioned[positioned.len() - 1].right {
            return line_end_cursor(result, index, line_index);
        }
        let offset = selection_offset_in_line(line, positioned, &index.text, x, |offset| {
            index.cursor_rect(result, offset, 1.0).left
        });
        let clamped = offset.min(text_length);
        let boundary_x = cursor_rect_for_line(line, positioned, clamped, 0.0).left;
        let affinity = if clamped == ScalarOffset::ZERO {
            Affinity::Downstream
        } else if clamped == text_length {
            Affinity::Upstream
        } else if clamped == line.range.start() {
            Affinity::Downstream
        } else if clamped == line.range.end() {
            Affinity::Upstream
        } else if x < boundary_x {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        Self {
            offset: clamped,
            affinity,
        }
    }

    pub(crate) fn normalized(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        Self::from_offset(result, index, self.offset, self.affinity)
    }

    pub fn geometry(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        width: f32,
    ) -> Rect {
        if result.lines.is_empty() {
            return Rect {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            };
        }
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return Rect {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            };
        };
        let line = &result.lines[line_index];
        cursor_rect_for_line(
            line,
            index.clusters_for_line(line_index),
            cursor.offset,
            width,
        )
    }

    pub fn text_start(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        Self::from_offset(result, index, ScalarOffset::ZERO, Affinity::Downstream)
    }

    pub fn text_end(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let text_length = result.input.content.text.scalar_len();
        Self::from_offset(result, index, text_length, Affinity::Upstream)
    }

    pub fn line_start(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        line_start_cursor(result, index, line_index)
    }

    pub fn line_end(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        line_end_cursor(result, index, line_index)
    }

    pub fn hard_line_start(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        let hard_start = hard_line_start_index(result, line_index);
        line_start_cursor(result, index, hard_start)
    }

    pub fn hard_line_end(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        hard_line_end_cursor(result, index, line_index)
    }

    /// 按视觉顺序向右移动一个交互单元，并在软换行边界处理 Affinity。
    pub fn next_visual(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        if cursor.affinity == Affinity::Upstream
            && soft_wrap_boundary_at_end(result, line_index, cursor.offset)
        {
            return Self::raw(cursor.offset, Affinity::Downstream);
        }
        let boundaries = index.text.unit_boundaries();
        match next_boundary_after(boundaries, cursor.offset) {
            Some(offset) => Self::raw(offset, Affinity::Upstream),
            None => cursor,
        }
    }

    /// 按视觉顺序向左移动一个交互单元，并在软换行边界处理 Affinity。
    pub fn previous_visual(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let Some(line_index) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        if cursor.affinity == Affinity::Downstream
            && soft_wrap_boundary_at_start(result, line_index, cursor.offset)
        {
            return Self::raw(cursor.offset, Affinity::Upstream);
        }
        let boundaries = index.text.unit_boundaries();
        match previous_boundary_before(boundaries, cursor.offset) {
            Some(offset) => Self::raw(offset, Affinity::Downstream),
            None => cursor,
        }
    }

    /// 向右移动到下一个词单元边界，跳过连续空白。
    pub fn next_visual_word(self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Self {
        let cursor = self.normalized(result, index);
        let boundaries = index.text.unit_boundaries();
        let kinds = index.text.unit_kinds();
        if boundaries.len() < 2 {
            return cursor;
        }
        let count = boundaries.partition_point(|&boundary| boundary <= cursor.offset);
        if count >= boundaries.len() {
            return cursor;
        }
        let mut unit = count - 1;
        while unit < kinds.len() && kinds[unit] == InteractionWordKind::Whitespace {
            unit += 1;
        }
        if unit >= kinds.len() {
            let offset = *boundaries.last().unwrap_or(&cursor.offset);
            return Self::raw(offset, Affinity::Upstream);
        }
        if kinds[unit] == InteractionWordKind::Word {
            while unit < kinds.len() && kinds[unit] == InteractionWordKind::Word {
                unit += 1;
            }
        } else {
            unit += 1;
        }
        Self::raw(boundaries[unit], Affinity::Upstream)
    }

    /// 向左移动到上一个词单元边界，跳过连续空白。
    pub fn previous_visual_word(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
    ) -> Self {
        let cursor = self.normalized(result, index);
        let boundaries = index.text.unit_boundaries();
        let kinds = index.text.unit_kinds();
        if boundaries.len() < 2 {
            return cursor;
        }
        let count = boundaries.partition_point(|&boundary| boundary < cursor.offset);
        if count == 0 {
            return cursor;
        }
        let mut unit = count - 1;
        while kinds[unit] == InteractionWordKind::Whitespace {
            if unit == 0 {
                return Self::raw(ScalarOffset::ZERO, Affinity::Downstream);
            }
            unit -= 1;
        }
        if kinds[unit] == InteractionWordKind::Word {
            while unit > 0 && kinds[unit - 1] == InteractionWordKind::Word {
                unit -= 1;
            }
        }
        Self::raw(boundaries[unit], Affinity::Downstream)
    }

    pub fn next_line(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        h_pos: Option<f32>,
    ) -> Self {
        self.move_lines(result, index, 1, h_pos)
    }

    pub fn previous_line(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        h_pos: Option<f32>,
    ) -> Self {
        self.move_lines(result, index, -1, h_pos)
    }

    /// 上下移动指定行数，保持水平位置；`h_pos` 为 `None` 时使用当前光标 x。
    pub fn move_lines(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        delta: isize,
        h_pos: Option<f32>,
    ) -> Self {
        let cursor = self.normalized(result, index);
        if delta == 0 || result.lines.is_empty() {
            return cursor;
        }
        let Some(current_line) = cursor_visual_line_index(result, index, cursor) else {
            return cursor;
        };
        let line_limit = result.lines.len() - 1;
        let preferred_x = h_pos.unwrap_or_else(|| cursor.geometry(result, index, 0.0).left);
        let target = (current_line as isize).saturating_add(delta);
        if target < 0 {
            return line_start_cursor(result, index, 0);
        }
        if target > line_limit as isize {
            return line_end_cursor(result, index, line_limit);
        }
        cursor_at_line_x(result, index, target as usize, preferred_x)
    }
}

pub(crate) fn cursor_visual_line_index(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    cursor: Cursor,
) -> Option<usize> {
    if result.lines.is_empty() {
        return None;
    }
    let text_length = result.input.content.text.scalar_len();
    let clamped = cursor.offset.min(text_length);
    let base = index.line_for_offset(result, clamped).max(0) as usize;
    let base = base.min(result.lines.len() - 1);
    if cursor.affinity == Affinity::Upstream
        && clamped > ScalarOffset::ZERO
        && base > 0
        && result.lines[base].range.start() == clamped
        && result.lines[base - 1].range.end() == clamped
        && result.lines[base - 1].end_reason == LineEndReason::AutoWrap
    {
        Some(base - 1)
    } else {
        Some(base)
    }
}

fn soft_wrap_boundary_at_end(
    result: &LayoutResult,
    line_index: usize,
    offset: ScalarOffset,
) -> bool {
    line_index + 1 < result.lines.len()
        && result.lines[line_index].end_reason == LineEndReason::AutoWrap
        && result.lines[line_index].range.end() == offset
        && result.lines[line_index + 1].range.start() == offset
}

fn soft_wrap_boundary_at_start(
    result: &LayoutResult,
    line_index: usize,
    offset: ScalarOffset,
) -> bool {
    line_index > 0
        && result.lines[line_index - 1].end_reason == LineEndReason::AutoWrap
        && result.lines[line_index].range.start() == offset
        && result.lines[line_index - 1].range.end() == offset
}

pub(crate) fn line_content_end(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    line_index: usize,
) -> ScalarOffset {
    let line = &result.lines[line_index];
    if line.end_reason == LineEndReason::MandatoryBreak {
        index
            .clusters_for_line(line_index)
            .last()
            .filter(|cluster| cluster.range.end() == line.range.end())
            .map(|cluster| cluster.range.start())
            .unwrap_or(line.range.end())
    } else {
        line.range.end()
    }
}

pub(crate) fn line_start_cursor(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    line_index: usize,
) -> Cursor {
    Cursor::from_offset(
        result,
        index,
        result.lines[line_index].range.start(),
        Affinity::Downstream,
    )
}

pub(crate) fn line_end_cursor(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    line_index: usize,
) -> Cursor {
    let line = &result.lines[line_index];
    if line.end_reason == LineEndReason::MandatoryBreak {
        let offset = line_content_end(result, index, line_index);
        Cursor::from_offset(result, index, offset, Affinity::Downstream)
    } else {
        Cursor::from_offset(result, index, line.range.end(), Affinity::Upstream)
    }
}

pub(crate) fn hard_line_start_index(result: &LayoutResult, line_index: usize) -> usize {
    let mut index = line_index;
    while index > 0 && result.lines[index - 1].end_reason == LineEndReason::AutoWrap {
        index -= 1;
    }
    index
}

pub(crate) fn hard_line_end_cursor(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    line_index: usize,
) -> Cursor {
    let mut end = line_index;
    while end + 1 < result.lines.len()
        && result.lines[end].end_reason == LineEndReason::AutoWrap
    {
        end += 1;
    }
    line_end_cursor(result, index, end)
}

fn cursor_at_line_x(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    line_index: usize,
    x: f32,
) -> Cursor {
    let line = &result.lines[line_index];
    let positioned = index.clusters_for_line(line_index);
    if positioned.is_empty() {
        return line_start_cursor(result, index, line_index);
    }
    let content_end = line_content_end(result, index, line_index);
    let offset = selection_offset_in_line(line, positioned, &index.text, x, |offset| {
        index.cursor_rect(result, offset, 1.0).left
    });
    let clamped = offset.clamp(line.range.start(), content_end);
    let text_length = result.input.content.text.scalar_len();
    let affinity = if clamped == ScalarOffset::ZERO || clamped == line.range.start() {
        Affinity::Downstream
    } else if clamped == text_length {
        Affinity::Upstream
    } else if line.end_reason == LineEndReason::AutoWrap && clamped == line.range.end() {
        Affinity::Upstream
    } else {
        Affinity::Downstream
    };
    Cursor::from_offset(result, index, clamped, affinity)
}

fn next_boundary_after(boundaries: &[ScalarOffset], offset: ScalarOffset) -> Option<ScalarOffset> {
    let index = boundaries.partition_point(|&boundary| boundary <= offset);
    boundaries.get(index).copied()
}

fn previous_boundary_before(
    boundaries: &[ScalarOffset],
    offset: ScalarOffset,
) -> Option<ScalarOffset> {
    let index = boundaries.partition_point(|&boundary| boundary < offset);
    index
        .checked_sub(1)
        .and_then(|index| boundaries.get(index).copied())
}
