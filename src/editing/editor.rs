use alloc::{string::String, vec, vec::Vec};
use core::fmt;

use crate::core::geometry::{LayoutConstraints, Rect, ScalarOffset, TextRange};
use crate::core::layout_interaction_index::LayoutInteractionIndex;
use crate::core::layout_model::LayoutResult;
use crate::core::layout_queries::get_text_for_copy;
use crate::core::source_interaction_boundaries::{SourceBoundaryBias, TextInteractionIndex};
use crate::core::text::Text;
use crate::core::text_model::{
    LayoutInput, ParagraphStyle, RichTextLayer, RichTextLayerKind, RichTextLinePaint,
    RichTextPaint, RichTextSpan, TextStyle, TiqianTextContent,
};
use crate::layout::paragraph_layout_engine::ParagraphLayoutEngine;

use super::cursor::{Affinity, Cursor};
use super::selection::Selection;

/// 编辑器状态变化代号；调用方比较它决定是否需要重绘。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Generation(u32);

impl Generation {
    fn nudge(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }
}

/// 排除 IME preedit 区间的零分配分段文本视图。
#[derive(Clone, Copy, Debug)]
pub struct SplitText<'a>([&'a str; 2]);

impl<'a> SplitText<'a> {
    pub fn chars(self) -> impl Iterator<Item = char> + 'a {
        self.into_iter().flat_map(|part| part.chars())
    }
}

impl fmt::Display for SplitText<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}{}", self.0[0], self.0[1])
    }
}

impl PartialEq<&str> for SplitText<'_> {
    fn eq(&self, other: &&str) -> bool {
        let [before, after] = self.0;
        let mid = before.len();
        if other.len() < mid || !other.is_char_boundary(mid) {
            return false;
        }
        let (left, right) = other.split_at(mid);
        left == before && right == after
    }
}

impl<'a> IntoIterator for SplitText<'a> {
    type Item = &'a str;
    type IntoIter = core::array::IntoIter<&'a str, 2>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

/// 纯文本编辑器状态与布局缓存。
pub struct PlainEditor {
    buffer: String,
    scalar_len: ScalarOffset,
    text_style: TextStyle,
    paragraph_style: ParagraphStyle,
    width: Option<f32>,
    selection: Selection,
    compose: Option<TextRange>,
    show_cursor: bool,
    layout_result: LayoutResult,
    interaction_index: LayoutInteractionIndex,
    layout_dirty: bool,
    generation: Generation,
}

impl Default for PlainEditor {
    fn default() -> Self {
        Self::new(TextStyle::default())
    }
}

impl PlainEditor {
    pub fn new(text_style: TextStyle) -> Self {
        let paragraph_style = ParagraphStyle::default();
        let content = TiqianTextContent::new(Text::new());
        let input = LayoutInput::builder(content, LayoutConstraints::with_defaults(f32::INFINITY))
            .text_style(text_style.clone())
            .paragraph_style(paragraph_style.clone())
            .build();
        let layout_result = LayoutResult::new(
            input,
            crate::core::geometry::Size {
                width: 0.0,
                height: 0.0,
            },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let interaction_index = LayoutInteractionIndex::new(&layout_result);
        Self {
            buffer: String::new(),
            scalar_len: ScalarOffset::ZERO,
            text_style,
            paragraph_style,
            width: None,
            selection: Selection::default(),
            compose: None,
            show_cursor: true,
            layout_result,
            interaction_index,
            layout_dirty: true,
            generation: Generation(1),
        }
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn text_style(&self) -> &TextStyle {
        &self.text_style
    }

    pub fn paragraph_style(&self) -> &ParagraphStyle {
        &self.paragraph_style
    }

    pub fn width(&self) -> Option<f32> {
        self.width
    }

    pub fn set_text_style(&mut self, style: TextStyle) {
        self.text_style = style;
        self.layout_dirty = true;
        self.generation.nudge();
    }

    pub fn set_paragraph_style(&mut self, style: ParagraphStyle) {
        self.paragraph_style = style;
        self.layout_dirty = true;
        self.generation.nudge();
    }

    pub fn set_width(&mut self, width: Option<f32>) {
        self.width = width;
        self.layout_dirty = true;
        self.generation.nudge();
    }

    pub fn raw_text(&self) -> &str {
        &self.buffer
    }

    pub fn text(&self) -> SplitText<'_> {
        if let Some(compose) = self.compose {
            let start = scalar_to_byte(&self.buffer, compose.start(), self.scalar_len);
            let end = scalar_to_byte(&self.buffer, compose.end(), self.scalar_len);
            if start <= end && end <= self.buffer.len() {
                return SplitText([&self.buffer[..start], &self.buffer[end..]]);
            }
        }
        SplitText([self.buffer.as_str(), ""])
    }

    pub fn selected_text(&self) -> Option<&str> {
        if self.is_composing() || self.selection.is_collapsed() {
            return None;
        }
        let range = self.selection.text_range();
        let start = range.start().min(self.scalar_len);
        let end = range.end().min(self.scalar_len);
        if start >= end {
            return None;
        }
        let start_byte = scalar_to_byte(&self.buffer, start, self.scalar_len);
        let end_byte = scalar_to_byte(&self.buffer, end, self.scalar_len);
        Some(&self.buffer[start_byte..end_byte])
    }

    pub fn raw_selection(&self) -> &Selection {
        &self.selection
    }

    pub fn raw_compose(&self) -> Option<TextRange> {
        self.compose
    }

    pub fn compose_range(&self) -> Option<TextRange> {
        self.compose
    }

    pub fn is_composing(&self) -> bool {
        self.compose.is_some()
    }

    pub fn set_text(&mut self, text: &str) {
        self.buffer.clear();
        self.buffer.push_str(text);
        self.scalar_len = ScalarOffset::new(text.chars().count() as i32);
        self.compose = None;
        self.show_cursor = true;
        self.layout_dirty = true;
        self.generation.nudge();
        let anchor = self.selection.anchor();
        let focus = self.selection.focus();
        let anchor = self.buffer_cursor(anchor.offset(), anchor.affinity());
        let focus = self.buffer_cursor(focus.offset(), focus.affinity());
        self.set_selection(Selection::new(anchor, focus));
    }

    pub fn insert_or_replace_selection(&mut self, text: &str) {
        self.replace_selection(text);
    }

    pub fn delete_selection(&mut self) {
        self.replace_selection("");
    }

    pub fn delete(&mut self) {
        if !self.selection.is_collapsed() {
            self.delete_selection();
            return;
        }
        let affinity = self.selection.focus().affinity();
        let (normalized, range) = {
            let temp_index;
            let index = if self.layout_dirty {
                temp_index = self.buffer_interaction_index();
                &temp_index
            } else {
                &self.interaction_index.text
            };
            let normalized = index.coerce_offset(
                self.selection.focus().offset().min(self.scalar_len),
                SourceBoundaryBias::Nearest,
            );
            let boundaries = index.unit_boundaries();
            let next_index = boundaries.partition_point(|&boundary| boundary <= normalized);
            let range = boundaries
                .get(next_index)
                .copied()
                .filter(|&end| end > normalized)
                .map(|end| TextRange::new(normalized, end));
            (normalized, range)
        };
        let cursor = self.buffer_cursor(normalized, affinity);
        self.set_selection(Selection::new(cursor, cursor));
        let Some(range) = range else {
            return;
        };
        self.replace_buffer_range(range, "");
        let cursor = self.buffer_cursor(normalized, affinity);
        self.set_selection(Selection::new(cursor, cursor));
    }

    pub fn backdelete(&mut self) {
        if !self.selection.is_collapsed() {
            self.delete_selection();
            return;
        }
        let (normalized, range) = {
            let temp_index;
            let index = if self.layout_dirty {
                temp_index = self.buffer_interaction_index();
                &temp_index
            } else {
                &self.interaction_index.text
            };
            let normalized = index.coerce_offset(
                self.selection.focus().offset().min(self.scalar_len),
                SourceBoundaryBias::Nearest,
            );
            let boundaries = index.unit_boundaries();
            let count = boundaries.partition_point(|&boundary| boundary < normalized);
            let range = count
                .checked_sub(1)
                .and_then(|index| boundaries.get(index))
                .copied()
                .map(|start| TextRange::new(start, normalized));
            (normalized, range)
        };
        let Some(range) = range else {
            let cursor = self.buffer_cursor(normalized, Affinity::Downstream);
            self.set_selection(Selection::new(cursor, cursor));
            return;
        };
        self.replace_buffer_range(range, "");
        let cursor = self.buffer_cursor(range.start(), Affinity::Downstream);
        self.set_selection(Selection::new(cursor, cursor));
    }

    pub fn delete_word(&mut self) {
        if !self.selection.is_collapsed() {
            self.delete_selection();
            return;
        }
        let (normalized, range) = {
            let temp_index;
            let index = if self.layout_dirty {
                temp_index = self.buffer_interaction_index();
                &temp_index
            } else {
                &self.interaction_index.text
            };
            let normalized = index.coerce_offset(
                self.selection.focus().offset().min(self.scalar_len),
                SourceBoundaryBias::Nearest,
            );
            let end = index.next_word_offset(normalized);
            let range = (end > normalized).then(|| TextRange::new(normalized, end));
            (normalized, range)
        };
        let cursor = self.buffer_cursor(normalized, Affinity::Downstream);
        self.set_selection(Selection::new(cursor, cursor));
        let Some(range) = range else {
            return;
        };
        self.replace_buffer_range(range, "");
        let cursor = self.buffer_cursor(normalized, Affinity::Downstream);
        self.set_selection(Selection::new(cursor, cursor));
    }

    pub fn backdelete_word(&mut self) {
        if !self.selection.is_collapsed() {
            self.delete_selection();
            return;
        }
        let (normalized, range) = {
            let temp_index;
            let index = if self.layout_dirty {
                temp_index = self.buffer_interaction_index();
                &temp_index
            } else {
                &self.interaction_index.text
            };
            let normalized = index.coerce_offset(
                self.selection.focus().offset().min(self.scalar_len),
                SourceBoundaryBias::Nearest,
            );
            let start = index.previous_word_offset(normalized);
            let range = (start < normalized).then(|| TextRange::new(start, normalized));
            (normalized, range)
        };
        let Some(range) = range else {
            let cursor = self.buffer_cursor(normalized, Affinity::Downstream);
            self.set_selection(Selection::new(cursor, cursor));
            return;
        };
        self.replace_buffer_range(range, "");
        let cursor = self.buffer_cursor(range.start(), Affinity::Downstream);
        self.set_selection(Selection::new(cursor, cursor));
    }

    pub fn set_compose(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        if text.is_empty() {
            self.clear_compose();
            return;
        }
        let new_len = ScalarOffset::new(text.chars().count() as i32);
        let (start, old_range) = if let Some(compose) = self.compose.take() {
            (compose.start(), compose)
        } else {
            let range = self.selection.text_range();
            (range.start(), range)
        };
        self.replace_buffer_range(old_range, text);
        let compose_range = TextRange::new(
            start,
            ScalarOffset::new(start.value() + new_len.value()),
        );
        self.compose = Some(compose_range);
        self.show_cursor = cursor.is_some();
        let (anchor_offset, focus_offset) = match cursor {
            Some((start_byte, end_byte)) => {
                let anchor = ScalarOffset::new(
                    start.value() + preedit_scalar_at_byte(text, start_byte).value(),
                );
                let focus = ScalarOffset::new(
                    start.value() + preedit_scalar_at_byte(text, end_byte).value(),
                );
                (anchor, focus)
            }
            None => (start, start),
        };
        let anchor = self.buffer_cursor(anchor_offset, Affinity::Downstream);
        let focus = if anchor_offset == focus_offset {
            anchor
        } else {
            self.buffer_cursor(focus_offset, Affinity::Upstream)
        };
        self.set_selection(Selection::new(anchor, focus));
    }

    pub fn clear_compose(&mut self) {
        let Some(compose) = self.compose.take() else {
            return;
        };
        self.replace_buffer_range(compose, "");
        self.show_cursor = true;
        let cursor = self.buffer_cursor(compose.start(), Affinity::Downstream);
        self.set_selection(Selection::new(cursor, cursor));
    }

    pub fn finish_compose(&mut self) {
        if self.compose.take().is_some() {
            self.show_cursor = true;
            self.layout_dirty = true;
            self.generation.nudge();
        }
    }

    pub fn collapse_selection(&mut self) {
        self.set_selection(self.selection.collapse());
    }

    pub fn refresh_layout(&mut self, engine: &mut ParagraphLayoutEngine) {
        if !self.layout_dirty {
            return;
        }
        let mut content = TiqianTextContent::new(Text::from(self.buffer.as_str()));
        if let Some(compose) = self.compose {
            content.source_boundaries.insert(compose.start());
            content.source_boundaries.insert(compose.end());
        }
        let constraints = LayoutConstraints::with_defaults(self.width.unwrap_or(f32::INFINITY));
        let mut builder = LayoutInput::builder(content, constraints)
            .text_style(self.text_style.clone())
            .paragraph_style(self.paragraph_style.clone());
        if let Some(compose) = self.compose.filter(|range| !range.is_empty()) {
            builder = builder.rich_text(vec![RichTextSpan {
                range: compose,
                layers: vec![RichTextLayer {
                    kind: RichTextLayerKind::Underline {
                        line: RichTextLinePaint::default(),
                    },
                    paints: vec![RichTextPaint::default()],
                    id: None,
                }],
                semantics: Vec::new(),
            }]);
        }
        self.layout_result = engine.layout(builder.build());
        self.interaction_index = LayoutInteractionIndex::new(&self.layout_result);
        let anchor = self.selection.anchor();
        let focus = self.selection.focus();
        let anchor = Cursor::from_offset(
            &self.layout_result,
            &self.interaction_index,
            anchor.offset(),
            anchor.affinity(),
        );
        let focus = Cursor::from_offset(
            &self.layout_result,
            &self.interaction_index,
            focus.offset(),
            focus.affinity(),
        );
        if anchor != self.selection.anchor() || focus != self.selection.focus() {
            self.selection = if anchor.offset() == focus.offset() {
                Selection::new(anchor, anchor)
            } else {
                Selection::new(anchor, focus)
            };
        }
        self.layout_dirty = false;
        self.generation.nudge();
    }

    pub fn layout<'a>(
        &'a mut self,
        engine: &mut ParagraphLayoutEngine,
    ) -> EditorLayout<'a> {
        self.refresh_layout(engine);
        EditorLayout { editor: self }
    }

    pub fn move_to_point(&mut self, engine: &mut ParagraphLayoutEngine, x: f32, y: f32) {
        self.update_selection(engine, |result, index, _| {
            Selection::from_point(result, index, x, y)
        });
    }

    pub fn move_to_offset(&mut self, engine: &mut ParagraphLayoutEngine, offset: ScalarOffset) {
        self.update_selection(engine, |result, index, _| {
            Cursor::from_offset(result, index, offset, Affinity::Downstream).into()
        });
    }

    pub fn move_left(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_visual(result, index, false)
        });
    }

    pub fn move_right(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_visual(result, index, false)
        });
    }

    pub fn move_word_left(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_visual_word(result, index, false)
        });
    }

    pub fn move_word_right(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_visual_word(result, index, false)
        });
    }

    pub fn move_up(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_line(result, index, false)
        });
    }

    pub fn move_down(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_line(result, index, false)
        });
    }

    pub fn move_to_line_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.line_start(result, index, false)
        });
    }

    pub fn move_to_line_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.line_end(result, index, false)
        });
    }

    pub fn move_to_hard_line_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.hard_line_start(result, index, false)
        });
    }

    pub fn move_to_hard_line_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.hard_line_end(result, index, false)
        });
    }

    pub fn move_to_text_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.text_start(result, index, false)
        });
    }

    pub fn move_to_text_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.text_end(result, index, false)
        });
    }

    pub fn select_left(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_visual(result, index, true)
        });
    }

    pub fn select_right(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_visual(result, index, true)
        });
    }

    pub fn select_word_left(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_visual_word(result, index, true)
        });
    }

    pub fn select_word_right(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_visual_word(result, index, true)
        });
    }

    pub fn select_up(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.previous_line(result, index, true)
        });
    }

    pub fn select_down(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.next_line(result, index, true)
        });
    }

    pub fn select_to_line_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.line_start(result, index, true)
        });
    }

    pub fn select_to_line_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.line_end(result, index, true)
        });
    }

    pub fn select_to_hard_line_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.hard_line_start(result, index, true)
        });
    }

    pub fn select_to_hard_line_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.hard_line_end(result, index, true)
        });
    }

    pub fn select_to_text_start(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.text_start(result, index, true)
        });
    }

    pub fn select_to_text_end(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, selection| {
            selection.text_end(result, index, true)
        });
    }

    pub fn select_all(&mut self, engine: &mut ParagraphLayoutEngine) {
        self.update_selection(engine, |result, index, _| {
            selection_for_clamped_range(
                result,
                index,
                TextRange::new(ScalarOffset::ZERO, result.input.content.text.scalar_len()),
            )
        });
    }

    pub fn select_range(&mut self, engine: &mut ParagraphLayoutEngine, range: TextRange) {
        self.update_selection(engine, |result, index, _| {
            selection_for_clamped_range(result, index, range)
        });
    }

    pub fn select_word_at_point(&mut self, engine: &mut ParagraphLayoutEngine, x: f32, y: f32) {
        self.update_selection(engine, |result, index, _| {
            Selection::word_from_point(result, index, x, y)
        });
    }

    pub fn select_line_at_point(&mut self, engine: &mut ParagraphLayoutEngine, x: f32, y: f32) {
        self.update_selection(engine, |result, index, _| {
            Selection::line_from_point(result, index, x, y)
        });
    }

    pub fn select_hard_line_at_point(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        x: f32,
        y: f32,
    ) {
        self.update_selection(engine, |result, index, _| {
            Selection::hard_line_from_point(result, index, x, y)
        });
    }

    pub fn extend_selection_to_point(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        x: f32,
        y: f32,
    ) {
        self.update_selection(engine, |result, index, selection| {
            selection.extend_to_point(result, index, x, y)
        });
    }

    pub fn shift_click_extension(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        x: f32,
        y: f32,
    ) {
        self.update_selection(engine, |result, index, selection| {
            selection.shift_click_extension(result, index, x, y)
        });
    }

    pub fn extend_selection_to_offset(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        offset: ScalarOffset,
    ) {
        self.update_selection(engine, |result, index, selection| {
            let focus = Cursor::from_offset(result, index, offset, Affinity::Downstream);
            selection.extend(focus)
        });
    }

    fn update_selection(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        update: impl FnOnce(&LayoutResult, &LayoutInteractionIndex, &Selection) -> Selection,
    ) {
        self.refresh_layout(engine);
        let selection = update(
            &self.layout_result,
            &self.interaction_index,
            &self.selection,
        );
        self.set_selection(selection);
    }

    fn set_selection(&mut self, selection: Selection) {
        if selection.anchor() != self.selection.anchor()
            || selection.focus() != self.selection.focus()
        {
            self.generation.nudge();
        }
        self.selection = selection;
    }

    fn replace_selection(&mut self, replacement: &str) {
        let range = self.selection.text_range();
        if range.is_empty() && replacement.is_empty() {
            return;
        }
        let new_len = ScalarOffset::new(replacement.chars().count() as i32);
        self.replace_buffer_range(range, replacement);
        let new_offset = ScalarOffset::new(range.start().value() + new_len.value());
        let affinity = if ends_with_line_break(replacement) {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        };
        let cursor = self.buffer_cursor(new_offset, affinity);
        self.set_selection(Selection::new(cursor, cursor));
    }

    fn replace_buffer_range(&mut self, range: TextRange, replacement: &str) {
        let start = scalar_to_byte(&self.buffer, range.start(), self.scalar_len);
        let end = scalar_to_byte(&self.buffer, range.end(), self.scalar_len);
        let new_len = ScalarOffset::new(replacement.chars().count() as i32);
        self.buffer.replace_range(start..end, replacement);
        let delta = new_len.value() - (range.end() - range.start());
        self.scalar_len = ScalarOffset::new(self.scalar_len.value() + delta);
        self.update_compose_for_replaced_range(range, new_len);
        self.layout_dirty = true;
        self.generation.nudge();
    }

    fn update_compose_for_replaced_range(&mut self, range: TextRange, new_len: ScalarOffset) {
        let Some(compose) = self.compose else {
            return;
        };
        let edit_start = range.start().value();
        let edit_end = range.end().value();
        let old_len = edit_end - edit_start;
        let new_len = new_len.value();
        let delta = new_len - old_len;
        let compose_start = compose.start().value();
        let compose_end = compose.end().value();
        if edit_end <= compose_start {
            self.compose = Some(TextRange::new(
                ScalarOffset::new(compose_start + delta),
                ScalarOffset::new(compose_end + delta),
            ));
            return;
        }
        if edit_start >= compose_end {
            return;
        }
        let start = if compose_start <= edit_start {
            compose_start
        } else if compose_start >= edit_end {
            compose_start + delta
        } else {
            edit_start
        };
        let end = if compose_end <= edit_start {
            compose_end
        } else if compose_end >= edit_end {
            compose_end + delta
        } else {
            edit_start + new_len
        };
        self.compose = if start < end {
            Some(TextRange::new(
                ScalarOffset::new(start),
                ScalarOffset::new(end),
            ))
        } else {
            self.show_cursor = true;
            None
        };
    }

    fn buffer_interaction_index(&self) -> TextInteractionIndex {
        TextInteractionIndex::new(&Text::from(self.buffer.as_str()))
    }

    fn buffer_cursor(&self, offset: ScalarOffset, affinity: Affinity) -> Cursor {
        let clamped = offset.min(self.scalar_len);
        let affinity = if clamped == ScalarOffset::ZERO {
            Affinity::Downstream
        } else if clamped == self.scalar_len {
            Affinity::Upstream
        } else {
            affinity
        };
        Cursor::raw(clamped, affinity)
    }
}

/// 刷新后的只读编辑视图。
pub struct EditorLayout<'a> {
    editor: &'a PlainEditor,
}

impl<'a> EditorLayout<'a> {
    pub fn result(&self) -> &'a LayoutResult {
        &self.editor.layout_result
    }

    pub fn interaction_index(&self) -> &'a LayoutInteractionIndex {
        &self.editor.interaction_index
    }

    pub fn selection_geometry(&self) -> Vec<Rect> {
        self.editor.selection.geometry(
            &self.editor.layout_result,
            &self.editor.interaction_index,
        )
    }

    pub fn selection_geometry_with(&self, f: impl FnMut(Rect)) {
        self.editor.selection.geometry_with(
            &self.editor.layout_result,
            &self.editor.interaction_index,
            f,
        );
    }

    pub fn cursor_geometry(&self, width: f32) -> Option<Rect> {
        self.editor.show_cursor.then(|| {
            self.editor.selection.focus().geometry(
                &self.editor.layout_result,
                &self.editor.interaction_index,
                width,
            )
        })
    }

    pub fn ime_cursor_area(&self) -> Rect {
        let result = &self.editor.layout_result;
        let index = &self.editor.interaction_index;
        let focus_rect = self
            .editor
            .selection
            .focus()
            .geometry(result, index, 0.0);
        let area = if let Some(compose) = self.editor.compose.filter(|range| !range.is_empty()) {
            index
                .selection_boxes(result, compose)
                .into_iter()
                .reduce(union_rect)
                .unwrap_or(focus_rect)
        } else {
            let mut area = focus_rect;
            for rect in self
                .editor
                .selection
                .geometry(result, index)
            {
                if rect.top == focus_rect.top {
                    area = union_rect(area, rect);
                }
            }
            area
        };
        let inflate = 3.0 * 0.6 * self.editor.text_style.font_size;
        let left = (area.left - inflate).max(0.0);
        let right = match self.editor.width {
            Some(width) => (area.right + inflate).min(width),
            None => area.right + inflate,
        };
        Rect {
            left,
            top: area.top,
            right,
            bottom: area.bottom,
        }
    }

    pub fn text_for_copy(&self, range: TextRange) -> Text {
        get_text_for_copy(self.result(), range)
    }

    pub fn selected_text_for_copy(&self) -> Option<Text> {
        if self.editor.is_composing() || self.editor.selection.is_collapsed() {
            return None;
        }
        Some(self.text_for_copy(self.editor.selection.text_range()))
    }

    pub fn text(&self) -> SplitText<'_> {
        self.editor.text()
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.editor.selected_text()
    }
}

fn scalar_to_byte(buffer: &str, offset: ScalarOffset, scalar_len: ScalarOffset) -> usize {
    let target = offset.value().max(0) as usize;
    let total = scalar_len.value().max(0) as usize;
    if target == 0 {
        return 0;
    }
    if target >= total {
        return buffer.len();
    }
    let tail = total - target;
    if tail < target {
        buffer
            .char_indices()
            .rev()
            .nth(tail - 1)
            .map(|(index, _)| index)
            .unwrap_or(0)
    } else {
        buffer
            .char_indices()
            .nth(target)
            .map(|(index, _)| index)
            .unwrap_or(buffer.len())
    }
}

fn preedit_scalar_at_byte(text: &str, byte_index: usize) -> ScalarOffset {
    let mut scalar = 0;
    for (index, _) in text.char_indices() {
        if index >= byte_index {
            break;
        }
        scalar += 1;
    }
    ScalarOffset::new(scalar)
}

fn ends_with_line_break(text: &str) -> bool {
    text.chars().next_back().is_some_and(|character| {
        matches!(
            character,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
    })
}

fn selection_for_clamped_range(
    result: &LayoutResult,
    index: &LayoutInteractionIndex,
    range: TextRange,
) -> Selection {
    let start = Cursor::from_offset(
        result,
        index,
        range.start(),
        Affinity::Downstream,
    );
    let end = Cursor::from_offset(result, index, range.end(), Affinity::Upstream);
    if start.offset() == end.offset() {
        Selection::new(start, start)
    } else {
        Selection::new(start, end)
    }
}

fn union_rect(left: Rect, right: Rect) -> Rect {
    Rect {
        left: left.left.min(right.left),
        top: left.top.min(right.top),
        right: left.right.max(right.right),
        bottom: left.bottom.max(right.bottom),
    }
}
