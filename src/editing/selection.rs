use alloc::vec::Vec;

use crate::core::geometry::{Rect, ScalarOffset, TextRange};
use crate::core::layout_interaction_index::LayoutInteractionIndex;
use crate::core::layout_model::LayoutResult;

use super::cursor::{
    Affinity, Cursor, hard_line_end_cursor, hard_line_start_index, line_end_cursor,
    line_start_cursor,
};

/// 选区锚点粒度；用于双击/三击后拖动时保持按词或按行扩展。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionGranularity {
    #[default]
    Cluster,
    Word,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnchorBase {
    Cluster,
    Word(Cursor, Cursor),
    Line(Cursor, Cursor),
}

impl Default for AnchorBase {
    fn default() -> Self {
        Self::Cluster
    }
}

/// 布局文本中的选区状态。
#[derive(Clone, Copy, Debug, Default)]
pub struct Selection {
    anchor: Cursor,
    focus: Cursor,
    anchor_base: AnchorBase,
    h_pos: Option<f32>,
}

impl PartialEq for Selection {
    fn eq(&self, other: &Self) -> bool {
        self.anchor == other.anchor && self.focus == other.focus
    }
}

impl Eq for Selection {}

impl From<Cursor> for Selection {
    fn from(cursor: Cursor) -> Self {
        Self::new(cursor, cursor)
    }
}

impl Selection {
    pub fn new(anchor: Cursor, focus: Cursor) -> Self {
        Self {
            anchor,
            focus,
            anchor_base: AnchorBase::Cluster,
            h_pos: None,
        }
    }

    pub fn from_point(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        x: f32,
        y: f32,
    ) -> Self {
        Cursor::from_point(result, index, x, y).into()
    }

    pub fn from_offset(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        offset: ScalarOffset,
    ) -> Self {
        Cursor::from_offset(result, index, offset, Affinity::Downstream).into()
    }

    pub fn word_from_point(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        x: f32,
        y: f32,
    ) -> Self {
        let Some(range) = index.selection_word_range_for_position(result, x, y) else {
            return text_end_selection(result, index);
        };
        selection_from_word_range(result, index, range)
    }

    pub fn line_from_point(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        _x: f32,
        y: f32,
    ) -> Self {
        if result.lines.is_empty() {
            return text_end_selection(result, index);
        }
        let line_index = index.line_for_position(result, y).unwrap_or(0);
        let start = line_start_cursor(result, index, line_index);
        let end = line_end_cursor(result, index, line_index);
        Self {
            anchor: start,
            focus: end,
            anchor_base: AnchorBase::Line(start, end),
            h_pos: None,
        }
    }

    pub fn hard_line_from_point(
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        _x: f32,
        y: f32,
    ) -> Self {
        if result.lines.is_empty() {
            return text_end_selection(result, index);
        }
        let line_index = index.line_for_position(result, y).unwrap_or(0);
        let hard_start = hard_line_start_index(result, line_index);
        let start = line_start_cursor(result, index, hard_start);
        let end = hard_line_end_cursor(result, index, line_index);
        Self {
            anchor: start,
            focus: end,
            anchor_base: AnchorBase::Line(start, end),
            h_pos: None,
        }
    }

    pub fn anchor(&self) -> Cursor {
        self.anchor
    }

    pub fn focus(&self) -> Cursor {
        self.focus
    }

    pub fn granularity(&self) -> SelectionGranularity {
        match self.anchor_base {
            AnchorBase::Cluster => SelectionGranularity::Cluster,
            AnchorBase::Word(_, _) => SelectionGranularity::Word,
            AnchorBase::Line(_, _) => SelectionGranularity::Line,
        }
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor.offset == self.focus.offset
    }

    pub fn text_range(&self) -> TextRange {
        let start = self.anchor.offset.min(self.focus.offset);
        let end = self.anchor.offset.max(self.focus.offset);
        TextRange::new(start, end)
    }

    pub fn collapse(&self) -> Self {
        Self::new(self.focus, self.focus)
    }

    pub fn extend(&self, focus: Cursor) -> Self {
        Self::new(self.anchor, focus)
    }

    /// 布局或文本变化后，将选区端点约束到当前布局的合法交互边界。
    pub fn refresh(
        self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
    ) -> Self {
        let refresh_cursor = |cursor: Cursor| {
            Cursor::from_offset(result, index, cursor.offset(), cursor.affinity())
        };
        let anchor = refresh_cursor(self.anchor);
        let focus = refresh_cursor(self.focus);
        let anchor_base = match self.anchor_base {
            AnchorBase::Cluster => AnchorBase::Cluster,
            AnchorBase::Word(start, end) => {
                AnchorBase::Word(refresh_cursor(start), refresh_cursor(end))
            }
            AnchorBase::Line(start, end) => {
                AnchorBase::Line(refresh_cursor(start), refresh_cursor(end))
            }
        };
        Self {
            anchor,
            focus,
            anchor_base,
            h_pos: self.h_pos,
        }
    }

    pub fn geometry(&self, result: &LayoutResult, index: &LayoutInteractionIndex) -> Vec<Rect> {
        index.selection_boxes(result, self.text_range())
    }

    pub fn geometry_with(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        mut f: impl FnMut(Rect),
    ) {
        for rect in self.geometry(result, index) {
            f(rect);
        }
    }

    pub fn next_visual(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        if !self.is_collapsed() && !extend {
            let anchor_geometry = self.anchor.geometry(result, index, 0.0);
            let focus_geometry = self.focus.geometry(result, index, 0.0);
            let new_focus = if (anchor_geometry.top, anchor_geometry.left)
                > (focus_geometry.top, focus_geometry.left)
            {
                self.anchor
            } else {
                self.focus
            };
            return Self::new(new_focus, new_focus);
        }
        self.maybe_extend(self.focus.next_visual(result, index), extend)
    }

    pub fn previous_visual(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        if !self.is_collapsed() && !extend {
            let anchor_geometry = self.anchor.geometry(result, index, 0.0);
            let focus_geometry = self.focus.geometry(result, index, 0.0);
            let new_focus = if (anchor_geometry.top, anchor_geometry.left)
                < (focus_geometry.top, focus_geometry.left)
            {
                self.anchor
            } else {
                self.focus
            };
            return Self::new(new_focus, new_focus);
        }
        self.maybe_extend(self.focus.previous_visual(result, index), extend)
    }

    pub fn next_visual_word(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.next_visual_word(result, index), extend)
    }

    pub fn previous_visual_word(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.previous_visual_word(result, index), extend)
    }

    pub fn next_line(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.move_lines(result, index, 1, extend)
    }

    pub fn previous_line(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.move_lines(result, index, -1, extend)
    }

    pub fn move_lines(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        delta: isize,
        extend: bool,
    ) -> Self {
        if delta == 0 {
            return *self;
        }
        let geometry = self.focus.geometry(result, index, 0.0);
        let h_pos = self.h_pos.unwrap_or(geometry.left);
        let new_focus = self.focus.move_lines(result, index, delta, Some(h_pos));
        if extend {
            Self {
                anchor: self.anchor,
                focus: new_focus,
                anchor_base: AnchorBase::Cluster,
                h_pos: Some(h_pos),
            }
        } else {
            Self {
                anchor: new_focus,
                focus: new_focus,
                anchor_base: AnchorBase::Cluster,
                h_pos: Some(h_pos),
            }
        }
    }

    pub fn line_start(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.line_start(result, index), extend)
    }

    pub fn line_end(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.line_end(result, index), extend)
    }

    pub fn hard_line_start(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.hard_line_start(result, index), extend)
    }

    pub fn hard_line_end(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.hard_line_end(result, index), extend)
    }

    pub fn text_start(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.text_start(result, index), extend)
    }

    pub fn text_end(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        extend: bool,
    ) -> Self {
        self.maybe_extend(self.focus.text_end(result, index), extend)
    }

    pub fn extend_to_point(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        x: f32,
        y: f32,
    ) -> Self {
        match self.anchor_base {
            AnchorBase::Cluster => Self::new(self.anchor, Cursor::from_point(result, index, x, y)),
            AnchorBase::Word(start, end) => {
                let target = Self::word_from_point(result, index, x, y);
                let [anchor, focus] =
                    extend_selection_range([start, end], [target.anchor, target.focus]);
                Self {
                    anchor,
                    focus,
                    anchor_base: self.anchor_base,
                    h_pos: None,
                }
            }
            AnchorBase::Line(start, end) => {
                let target = Self::line_from_point(result, index, x, y);
                let [anchor, focus] =
                    extend_selection_range([start, end], [target.anchor, target.focus]);
                Self {
                    anchor,
                    focus,
                    anchor_base: self.anchor_base,
                    h_pos: None,
                }
            }
        }
    }

    pub fn shift_click_extension(
        &self,
        result: &LayoutResult,
        index: &LayoutInteractionIndex,
        x: f32,
        y: f32,
    ) -> Self {
        let target = Cursor::from_point(result, index, x, y);
        match self.anchor_base {
            AnchorBase::Cluster => Self::new(self.anchor, target),
            AnchorBase::Word(start, end) | AnchorBase::Line(start, end) => {
                let anchor = if target.offset < start.offset {
                    end
                } else {
                    start
                };
                Self {
                    anchor,
                    focus: target,
                    anchor_base: self.anchor_base,
                    h_pos: None,
                }
            }
        }
    }

    fn maybe_extend(&self, focus: Cursor, extend: bool) -> Self {
        if extend {
            Self::new(self.anchor, focus)
        } else {
            Self::new(focus, focus)
        }
    }
}

fn selection_from_word_range(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    range: TextRange,
) -> Selection {
    let start = Cursor::from_offset(result, index, range.start(), Affinity::Downstream);
    let end = Cursor::from_offset(result, index, range.end(), Affinity::Upstream);
    Selection {
        anchor: start,
        focus: end,
        anchor_base: AnchorBase::Word(start, end),
        h_pos: None,
    }
}

fn text_end_selection(result: &LayoutResult, index: &LayoutInteractionIndex) -> Selection {
    let end = result.input.content.text.scalar_len();
    let cursor = Cursor::from_offset(result, index, end, Affinity::Upstream);
    Selection::new(cursor, cursor)
}

fn extend_selection_range(base: [Cursor; 2], target: [Cursor; 2]) -> [Cursor; 2] {
    let extending_to_the_right = target[0].offset >= base[0].offset;
    let cursors = [target[0], target[1], base[0], base[1]];
    let mut min = cursors[0];
    let mut max = cursors[0];
    for cursor in cursors {
        if cursor.offset < min.offset {
            min = cursor;
        }
        if cursor.offset > max.offset {
            max = cursor;
        }
    }
    if extending_to_the_right {
        [min, max]
    } else {
        [max, min]
    }
}
