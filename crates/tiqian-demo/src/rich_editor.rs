use tiqian::core::geometry::{LayoutConstraints, Rect, ScalarOffset, TextRange};
use tiqian::core::layout_model::LayoutResult;
use tiqian::core::layout_queries::get_text_for_copy;
use tiqian::core::layout_result_replay_index::{LayoutResultReplayIndex, to_replay_index};
use tiqian::core::source_interaction_boundaries::TextInteractionIndex;
use tiqian::core::text::Text;
use tiqian::core::text_model::LineLengthGrid;
use tiqian::editing::{Affinity, Cursor, Selection};
use tiqian::layout::paragraph_layout_engine::ParagraphLayoutEngine;

use crate::rich_document::{
    DemoRichBlock, DemoRichDocument, DemoRichParagraph, build_sample_document,
    project_marker_input, project_paragraph_input, project_paragraph_with_overlay,
};

const TOP_LEVEL_GAP_LOGICAL: f32 = 20.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RichEditorCommand {
    MoveLeft,
    MoveRight,
    MoveWordLeft,
    MoveWordRight,
    MoveUp,
    MoveDown,
    MoveLineStart,
    MoveLineEnd,
    MoveBlockStart,
    MoveBlockEnd,
    SelectLeft,
    SelectRight,
    SelectWordLeft,
    SelectWordRight,
    SelectUp,
    SelectDown,
    SelectLineStart,
    SelectLineEnd,
    SelectBlockStart,
    SelectBlockEnd,
    SelectAll,
    DeleteSelection,
    DeleteBackward,
    DeleteForward,
    DeleteWordBackward,
    DeleteWordForward,
    InsertNewline,
    InsertText(String),
}

pub struct RichEditor {
    pub document: DemoRichDocument,
    active_block: Option<usize>,
    selection: Selection,
    preedit: Option<PreeditState>,
    blocks: Vec<RichPageBlock>,
    page_height: f32,
    layout_key: Option<(f32, f32)>,
    physical_content_width: f32,
    physical_scale: f32,
}

struct PreeditState {
    base_range: TextRange,
    base_selection: Selection,
    text: String,
    cursor: Option<(usize, usize)>,
    show_cursor: bool,
    compose_range: TextRange,
}

pub struct RichPageBlock {
    pub y: f32,
    pub paint_top: f32,
    pub paint_bottom: f32,
    pub layout: RichBlockLayout,
    layout_height: f32,
    paint_top_offset: f32,
    paint_bottom_offset: f32,
}

pub enum RichBlockLayout {
    Paragraph {
        layout: LayoutResult,
        replay: LayoutResultReplayIndex,
    },
    NarrowParagraph {
        layout: LayoutResult,
        replay: LayoutResultReplayIndex,
    },
    ListItem {
        marker_layout: LayoutResult,
        marker_replay: LayoutResultReplayIndex,
        body_layout: LayoutResult,
        body_replay: LayoutResultReplayIndex,
        marker_y: f32,
        gutter: f32,
    },
    Section,
}

impl RichPageBlock {
    fn editable_views(&self) -> Option<(&LayoutResult, &LayoutResultReplayIndex, f32)> {
        match &self.layout {
            RichBlockLayout::Paragraph { layout, replay }
            | RichBlockLayout::NarrowParagraph { layout, replay, .. } => {
                Some((layout, replay, 0.0))
            }
            RichBlockLayout::ListItem {
                body_layout,
                body_replay,
                gutter,
                ..
            } => Some((body_layout, body_replay, *gutter)),
            RichBlockLayout::Section => None,
        }
    }
}

impl RichEditor {
    pub fn new() -> Self {
        Self::with_document(build_sample_document())
    }

    pub fn with_document(document: DemoRichDocument) -> Self {
        Self {
            document,
            active_block: None,
            selection: Selection::default(),
            preedit: None,
            blocks: Vec::new(),
            page_height: 0.0,
            layout_key: None,
            physical_content_width: 0.0,
            physical_scale: 1.0,
        }
    }

    pub fn active_block(&self) -> Option<usize> {
        self.active_block
    }

    pub fn is_composing(&self) -> bool {
        self.preedit.is_some()
    }

    pub fn page_blocks(&self) -> &[RichPageBlock] {
        &self.blocks
    }

    pub fn page_height(&self) -> f32 {
        self.page_height
    }

    pub fn sync_layout(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        let key = (physical_content_width.max(1.0), physical_scale);
        if self.layout_key == Some(key) && self.blocks.len() == self.document.blocks.len() {
            return;
        }
        let t = std::time::Instant::now();
        self.physical_content_width = key.0;
        self.physical_scale = key.1;
        self.blocks = self
            .document
            .blocks
            .iter()
            .map(|block| build_page_block(engine, block, key.0, key.1, None))
            .collect();
        self.arrange();
        self.layout_key = Some(key);
        if let Some(preedit) = &self.preedit {
            let base_range = preedit.base_range;
            let text = preedit.text.clone();
            self.rebuild_active_block(engine, Some((base_range, text.as_str())));
        }
        self.refresh_active_selection();
        println!(
            "layout demo page with physical_content_width={} in {:?}",
            physical_content_width as u32,
            t.elapsed()
        );
    }

    pub fn clear_focus(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        if self.preedit.is_some() {
            self.clear_preedit(engine, physical_content_width, physical_scale);
        }
        self.active_block = None;
        self.selection = Selection::default();
    }

    pub fn pointer_down(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        x: f32,
        y: f32,
        click_count: u32,
        shift: bool,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        if self.preedit.is_some() {
            return;
        }
        let Some((index, local_x, local_y)) = self.hit_test(x, y) else {
            self.clear_focus(engine, physical_content_width, physical_scale);
            return;
        };
        let changed_block = self.active_block != Some(index);
        self.active_block = Some(index);
        let Some((layout, replay, _)) = self.blocks[index].editable_views() else {
            return;
        };
        let interaction = &replay.interaction;
        let selection = if changed_block {
            Selection::from_point(layout, interaction, local_x, local_y)
        } else {
            match click_count {
                2 => Selection::word_from_point(layout, interaction, local_x, local_y),
                3 => Selection::hard_line_from_point(layout, interaction, local_x, local_y),
                _ if shift => {
                    self.selection
                        .shift_click_extension(layout, interaction, local_x, local_y)
                }
                _ => Selection::from_point(layout, interaction, local_x, local_y),
            }
        };
        self.selection = selection;
    }

    pub fn pointer_drag_extend(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        x: f32,
        y: f32,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        if self.preedit.is_some() {
            return;
        }
        let Some(index) = self.active_block else {
            return;
        };
        let Some((layout, replay, x_offset)) = self.blocks[index].editable_views() else {
            return;
        };
        let local_x = x - x_offset;
        let local_y = y - self.blocks[index].y;
        let selection =
            self.selection
                .extend_to_point(layout, &replay.interaction, local_x, local_y);
        self.selection = selection;
    }

    pub fn apply_command(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        command: RichEditorCommand,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        if self.preedit.is_some() {
            return;
        }
        match command {
            RichEditorCommand::InsertNewline => {
                self.replace_active_selection(engine, physical_content_width, physical_scale, "\n");
            }
            RichEditorCommand::InsertText(text) => {
                self.replace_active_selection(
                    engine,
                    physical_content_width,
                    physical_scale,
                    &text,
                );
            }
            RichEditorCommand::DeleteSelection => {
                if !self.selection.is_collapsed() {
                    self.replace_active_selection(
                        engine,
                        physical_content_width,
                        physical_scale,
                        "",
                    );
                }
            }
            RichEditorCommand::DeleteBackward => {
                self.delete_backward(engine, physical_content_width, physical_scale);
            }
            RichEditorCommand::DeleteForward => {
                self.delete_forward(engine, physical_content_width, physical_scale);
            }
            RichEditorCommand::DeleteWordBackward => {
                self.delete_word_backward(engine, physical_content_width, physical_scale);
            }
            RichEditorCommand::DeleteWordForward => {
                self.delete_word_forward(engine, physical_content_width, physical_scale);
            }
            RichEditorCommand::SelectAll => {
                if let Some(paragraph) = self.active_paragraph() {
                    let len = paragraph.scalar_len();
                    let selection = self
                        .active_views()
                        .map(|(layout, replay, _)| {
                            let interaction = &replay.interaction;
                            let start = Cursor::from_offset(
                                layout,
                                interaction,
                                ScalarOffset::ZERO,
                                Affinity::Downstream,
                            );
                            let end =
                                Cursor::from_offset(layout, interaction, len, Affinity::Upstream);
                            if start.offset() == end.offset() {
                                Selection::new(start, start)
                            } else {
                                Selection::new(start, end)
                            }
                        })
                        .unwrap_or_default();
                    self.selection = selection;
                }
            }
            _ => self.apply_move(physical_content_width, physical_scale, command),
        }
    }

    fn apply_move(
        &mut self,
        _physical_content_width: f32,
        _physical_scale: f32,
        command: RichEditorCommand,
    ) {
        let Some((layout, replay, _)) = self.active_views() else {
            return;
        };
        let interaction = &replay.interaction;
        let selection = match command {
            RichEditorCommand::MoveLeft => {
                self.selection.previous_visual(layout, interaction, false)
            }
            RichEditorCommand::MoveRight => self.selection.next_visual(layout, interaction, false),
            RichEditorCommand::MoveWordLeft => {
                self.selection
                    .previous_visual_word(layout, interaction, false)
            }
            RichEditorCommand::MoveWordRight => {
                self.selection.next_visual_word(layout, interaction, false)
            }
            RichEditorCommand::MoveUp => self.selection.previous_line(layout, interaction, false),
            RichEditorCommand::MoveDown => self.selection.next_line(layout, interaction, false),
            RichEditorCommand::MoveLineStart => {
                self.selection.line_start(layout, interaction, false)
            }
            RichEditorCommand::MoveLineEnd => self.selection.line_end(layout, interaction, false),
            RichEditorCommand::MoveBlockStart => {
                self.selection.text_start(layout, interaction, false)
            }
            RichEditorCommand::MoveBlockEnd => self.selection.text_end(layout, interaction, false),
            RichEditorCommand::SelectLeft => {
                self.selection.previous_visual(layout, interaction, true)
            }
            RichEditorCommand::SelectRight => self.selection.next_visual(layout, interaction, true),
            RichEditorCommand::SelectWordLeft => {
                self.selection
                    .previous_visual_word(layout, interaction, true)
            }
            RichEditorCommand::SelectWordRight => {
                self.selection.next_visual_word(layout, interaction, true)
            }
            RichEditorCommand::SelectUp => self.selection.previous_line(layout, interaction, true),
            RichEditorCommand::SelectDown => self.selection.next_line(layout, interaction, true),
            RichEditorCommand::SelectLineStart => {
                self.selection.line_start(layout, interaction, true)
            }
            RichEditorCommand::SelectLineEnd => self.selection.line_end(layout, interaction, true),
            RichEditorCommand::SelectBlockStart => {
                self.selection.text_start(layout, interaction, true)
            }
            RichEditorCommand::SelectBlockEnd => self.selection.text_end(layout, interaction, true),
            _ => self.selection,
        };
        self.selection = selection;
    }

    pub fn copy_selection_text(&self) -> Option<Text> {
        if self.is_composing() || self.selection.is_collapsed() {
            return None;
        }
        let (layout, _, _) = self.active_views()?;
        Some(get_text_for_copy(layout, self.selection.text_range()))
    }

    pub fn cut_selection_text(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) -> Option<Text> {
        self.sync_layout(engine, physical_content_width, physical_scale);
        let text = self.copy_selection_text()?;
        self.apply_command(
            engine,
            physical_content_width,
            physical_scale,
            RichEditorCommand::DeleteSelection,
        );
        Some(text)
    }

    pub fn set_preedit(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        text: &str,
        cursor: Option<(usize, usize)>,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        if text.is_empty() {
            self.clear_preedit(engine, physical_content_width, physical_scale);
            return;
        }
        if self.preedit.is_none() {
            let Some(index) = self.active_block else {
                return;
            };
            if self.blocks[index].editable_views().is_none() {
                return;
            }
            let base_range = self.selection.text_range();
            self.preedit = Some(PreeditState {
                base_range,
                base_selection: self.selection,
                text: String::new(),
                cursor: None,
                show_cursor: true,
                compose_range: base_range,
            });
        }
        let base_range = self.preedit.as_ref().unwrap().base_range;
        let preedit_len = ScalarOffset::new(text.chars().count() as i32);
        let compose_range = TextRange::new(
            base_range.start(),
            ScalarOffset::new(base_range.start().value() + preedit_len.value()),
        );
        {
            let preedit = self.preedit.as_mut().unwrap();
            preedit.text.clear();
            preedit.text.push_str(text);
            preedit.cursor = cursor;
            preedit.show_cursor = cursor.is_some();
            preedit.compose_range = compose_range;
        }
        self.rebuild_active_block(engine, Some((base_range, text)));
        let (anchor_offset, focus_offset) = match cursor {
            Some((start_byte, end_byte)) => {
                let anchor = base_range.start().value() + preedit_scalar_at_byte(text, start_byte);
                let focus = base_range.start().value() + preedit_scalar_at_byte(text, end_byte);
                (ScalarOffset::new(anchor), ScalarOffset::new(focus))
            }
            None => (base_range.start(), base_range.start()),
        };
        self.selection = self.selection_for_offsets(anchor_offset, focus_offset);
    }

    pub fn clear_preedit(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        let Some(preedit) = self.preedit.take() else {
            return;
        };
        self.rebuild_active_block(engine, None);
        if let Some((layout, replay, _)) = self.active_views() {
            self.selection = preedit.base_selection.refresh(layout, &replay.interaction);
        }
    }

    pub fn commit_preedit(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        text: &str,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        let Some(preedit) = self.preedit.take() else {
            return;
        };
        let Some(index) = self.active_block else {
            return;
        };
        if let Some(paragraph) = self.editable_paragraph_mut(index) {
            paragraph.replace_range(preedit.base_range, text);
        } else {
            return;
        }
        self.rebuild_active_block(engine, None);
        let new_len = ScalarOffset::new(text.chars().count() as i32);
        let new_offset = ScalarOffset::new(preedit.base_range.start().value() + new_len.value());
        let affinity = if ends_with_line_break(text) {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        };
        self.selection = self.selection_for_collapsed(new_offset, affinity);
    }

    pub fn active_selection_geometry(&self) -> Vec<Rect> {
        let Some(index) = self.active_block else {
            return Vec::new();
        };
        let Some((layout, replay, x_offset)) = self.blocks[index].editable_views() else {
            return Vec::new();
        };
        let y_offset = self.blocks[index].y;
        self.selection
            .geometry(layout, &replay.interaction)
            .into_iter()
            .map(|rect| offset_rect(rect, x_offset, y_offset))
            .collect()
    }

    pub fn active_cursor_geometry(&self, width: f32) -> Option<Rect> {
        if self
            .preedit
            .as_ref()
            .is_some_and(|preedit| !preedit.show_cursor)
        {
            return None;
        }
        let index = self.active_block?;
        let (layout, replay, x_offset) = self.blocks[index].editable_views()?;
        let rect = self
            .selection
            .focus()
            .geometry(layout, &replay.interaction, width);
        Some(offset_rect(rect, x_offset, self.blocks[index].y))
    }

    pub fn active_ime_cursor_area(&self) -> Option<Rect> {
        let index = self.active_block?;
        let (layout, replay, x_offset) = self.blocks[index].editable_views()?;
        let interaction = &replay.interaction;
        let focus_rect = self.selection.focus().geometry(layout, interaction, 0.0);
        let area = if let Some(preedit) = &self.preedit {
            interaction
                .selection_boxes(layout, preedit.compose_range)
                .into_iter()
                .reduce(union_rect)
                .unwrap_or(focus_rect)
        } else {
            let mut area = focus_rect;
            for rect in self.selection.geometry(layout, interaction) {
                if rect.top == focus_rect.top {
                    area = union_rect(area, rect);
                }
            }
            area
        };
        let font_size = self
            .active_paragraph()
            .map(|paragraph| paragraph.base_text_style.font_size * self.physical_scale)
            .unwrap_or(15.0 * self.physical_scale);
        let inflate = 3.0 * 0.6 * font_size;
        let mut rect = offset_rect(area, x_offset, self.blocks[index].y);
        rect.left = (rect.left - inflate).max(0.0);
        rect.right = (rect.right + inflate).min(self.physical_content_width);
        Some(rect)
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        for (index, block) in self.blocks.iter().enumerate() {
            let Some((layout, _, x_offset)) = block.editable_views() else {
                continue;
            };
            let local_y = y - block.y;
            let local_x = x - x_offset;
            let width = layout.input.constraints.max_width();
            if local_y >= 0.0 && local_y <= layout.size.height && local_x >= 0.0 && local_x <= width
            {
                return Some((index, local_x, local_y));
            }
        }
        None
    }

    fn active_views(&self) -> Option<(&LayoutResult, &LayoutResultReplayIndex, f32)> {
        self.active_block
            .and_then(|index| self.blocks.get(index))
            .and_then(RichPageBlock::editable_views)
    }

    fn active_paragraph(&self) -> Option<&DemoRichParagraph> {
        self.active_block
            .and_then(|index| editable_paragraph_ref(&self.document.blocks, index))
    }

    fn editable_paragraph_mut(&mut self, index: usize) -> Option<&mut DemoRichParagraph> {
        match self.document.blocks.get_mut(index)? {
            DemoRichBlock::Paragraph(paragraph)
            | DemoRichBlock::NarrowParagraph { paragraph, .. } => Some(paragraph),
            DemoRichBlock::ListItem { body, .. } => Some(body),
            DemoRichBlock::Section { .. } => None,
        }
    }

    fn rebuild_active_block(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        overlay: Option<(TextRange, &str)>,
    ) {
        let Some(index) = self.active_block else {
            return;
        };
        let Some(block) = self.document.blocks.get(index).cloned() else {
            return;
        };
        let width = self.physical_content_width;
        let scale = self.physical_scale;
        let block = build_page_block(engine, &block, width, scale, overlay);
        self.blocks[index] = block;
        self.arrange();
    }

    fn arrange(&mut self) {
        let mut y = 0.0;
        for (index, block) in self.blocks.iter_mut().enumerate() {
            block.y = y;
            block.paint_top = y + block.paint_top_offset;
            block.paint_bottom = y + block.paint_bottom_offset;
            y += block.layout_height;
            if index < 3 && matches!(block.layout, RichBlockLayout::Paragraph { .. }) {
                y += TOP_LEVEL_GAP_LOGICAL * self.physical_scale;
            }
        }
        self.page_height = y;
    }

    fn refresh_active_selection(&mut self) {
        let Some(index) = self.active_block else {
            return;
        };
        let Some((layout, replay, _)) = self
            .blocks
            .get(index)
            .and_then(RichPageBlock::editable_views)
        else {
            return;
        };
        let selection = self.selection.refresh(layout, &replay.interaction);
        self.selection = selection;
    }

    fn selection_for_offsets(
        &self,
        anchor_offset: ScalarOffset,
        focus_offset: ScalarOffset,
    ) -> Selection {
        let Some((layout, replay, _)) = self.active_views() else {
            return Selection::default();
        };
        let interaction = &replay.interaction;
        let anchor = Cursor::from_offset(layout, interaction, anchor_offset, Affinity::Downstream);
        if anchor.offset() == focus_offset {
            return Selection::new(anchor, anchor);
        }
        let focus = Cursor::from_offset(layout, interaction, focus_offset, Affinity::Upstream);
        if anchor.offset() == focus.offset() {
            Selection::new(anchor, anchor)
        } else {
            Selection::new(anchor, focus)
        }
    }

    fn selection_for_collapsed(&self, offset: ScalarOffset, affinity: Affinity) -> Selection {
        let Some((layout, replay, _)) = self.active_views() else {
            return Selection::default();
        };
        let cursor = Cursor::from_offset(layout, &replay.interaction, offset, affinity);
        Selection::new(cursor, cursor)
    }

    fn replace_active_selection(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        replacement: &str,
    ) {
        self.sync_layout(engine, physical_content_width, physical_scale);
        let Some(index) = self.active_block else {
            return;
        };
        if self.blocks[index].editable_views().is_none() {
            return;
        }
        let range = self.selection.text_range();
        if range.is_empty() && replacement.is_empty() {
            return;
        }
        if let Some(paragraph) = self.editable_paragraph_mut(index) {
            paragraph.replace_range(range, replacement);
        }
        self.rebuild_active_block(engine, None);
        let new_len = ScalarOffset::new(replacement.chars().count() as i32);
        let new_offset = ScalarOffset::new(range.start().value() + new_len.value());
        let affinity = if ends_with_line_break(replacement) {
            Affinity::Downstream
        } else {
            Affinity::Upstream
        };
        self.selection = self.selection_for_collapsed(new_offset, affinity);
    }

    fn active_text_index(&self) -> Option<TextInteractionIndex> {
        let paragraph = self.active_paragraph()?;
        Some(TextInteractionIndex::new(&Text::from(
            paragraph.text.as_str(),
        )))
    }

    fn delete_range_and_collapse(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        range: TextRange,
        next_offset: ScalarOffset,
    ) {
        let Some(index) = self.active_block else {
            return;
        };
        if let Some(paragraph) = self.editable_paragraph_mut(index) {
            paragraph.replace_range(range, "");
        }
        let _ = physical_content_width;
        let _ = physical_scale;
        self.rebuild_active_block(engine, None);
        self.selection = self.selection_for_collapsed(next_offset, Affinity::Downstream);
    }

    fn delete_backward(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        if !self.selection.is_collapsed() {
            self.replace_active_selection(engine, physical_content_width, physical_scale, "");
            return;
        }
        let Some(index) = self.active_text_index() else {
            return;
        };
        let offset = self.selection.focus().offset().min(
            self.active_paragraph()
                .map(DemoRichParagraph::scalar_len)
                .unwrap_or_default(),
        );
        let normalized = index.coerce_offset(
            offset,
            tiqian::core::source_interaction_boundaries::SourceBoundaryBias::Nearest,
        );
        let boundaries = index.unit_boundaries();
        let count = boundaries.partition_point(|&boundary| boundary < normalized);
        let Some(&start) = count
            .checked_sub(1)
            .and_then(|position| boundaries.get(position))
        else {
            return;
        };
        self.delete_range_and_collapse(
            engine,
            physical_content_width,
            physical_scale,
            TextRange::new(start, normalized),
            start,
        );
    }

    fn delete_forward(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        if !self.selection.is_collapsed() {
            self.replace_active_selection(engine, physical_content_width, physical_scale, "");
            return;
        }
        let Some(index) = self.active_text_index() else {
            return;
        };
        let offset = self.selection.focus().offset().min(
            self.active_paragraph()
                .map(DemoRichParagraph::scalar_len)
                .unwrap_or_default(),
        );
        let normalized = index.coerce_offset(
            offset,
            tiqian::core::source_interaction_boundaries::SourceBoundaryBias::Nearest,
        );
        let boundaries = index.unit_boundaries();
        let next = boundaries.partition_point(|&boundary| boundary <= normalized);
        let Some(&end) = boundaries.get(next) else {
            return;
        };
        if end <= normalized {
            return;
        }
        self.delete_range_and_collapse(
            engine,
            physical_content_width,
            physical_scale,
            TextRange::new(normalized, end),
            normalized,
        );
    }

    fn delete_word_backward(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        if !self.selection.is_collapsed() {
            self.replace_active_selection(engine, physical_content_width, physical_scale, "");
            return;
        }
        let Some(index) = self.active_text_index() else {
            return;
        };
        let offset = self.selection.focus().offset().min(
            self.active_paragraph()
                .map(DemoRichParagraph::scalar_len)
                .unwrap_or_default(),
        );
        let normalized = index.coerce_offset(
            offset,
            tiqian::core::source_interaction_boundaries::SourceBoundaryBias::Nearest,
        );
        let start = index.previous_word_offset(normalized);
        if start >= normalized {
            return;
        }
        self.delete_range_and_collapse(
            engine,
            physical_content_width,
            physical_scale,
            TextRange::new(start, normalized),
            start,
        );
    }

    fn delete_word_forward(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        if !self.selection.is_collapsed() {
            self.replace_active_selection(engine, physical_content_width, physical_scale, "");
            return;
        }
        let Some(index) = self.active_text_index() else {
            return;
        };
        let offset = self.selection.focus().offset().min(
            self.active_paragraph()
                .map(DemoRichParagraph::scalar_len)
                .unwrap_or_default(),
        );
        let normalized = index.coerce_offset(
            offset,
            tiqian::core::source_interaction_boundaries::SourceBoundaryBias::Nearest,
        );
        let end = index.next_word_offset(normalized);
        if end <= normalized {
            return;
        }
        self.delete_range_and_collapse(
            engine,
            physical_content_width,
            physical_scale,
            TextRange::new(normalized, end),
            normalized,
        );
    }
}

impl Default for RichEditor {
    fn default() -> Self {
        Self::new()
    }
}

fn editable_paragraph_ref(blocks: &[DemoRichBlock], index: usize) -> Option<&DemoRichParagraph> {
    match blocks.get(index)? {
        DemoRichBlock::Paragraph(paragraph) | DemoRichBlock::NarrowParagraph { paragraph, .. } => {
            Some(paragraph)
        }
        DemoRichBlock::ListItem { body, .. } => Some(body),
        DemoRichBlock::Section { .. } => None,
    }
}

fn build_page_block(
    engine: &mut ParagraphLayoutEngine,
    block: &DemoRichBlock,
    physical_content_width: f32,
    physical_scale: f32,
    overlay: Option<(TextRange, &str)>,
) -> RichPageBlock {
    match block {
        DemoRichBlock::Paragraph(paragraph) => {
            let input = project_with_optional_overlay(
                paragraph,
                physical_content_width,
                physical_scale,
                overlay,
            );
            let layout = engine.layout(input);
            let replay = to_replay_index(&layout);
            let (_, top, _, bottom) = layout_paint_overhang(&layout, &replay);
            let height = layout.size.height;
            RichPageBlock {
                y: 0.0,
                paint_top: 0.0,
                paint_bottom: 0.0,
                layout: RichBlockLayout::Paragraph { layout, replay },
                layout_height: height,
                paint_top_offset: -top,
                paint_bottom_offset: height + bottom,
            }
        }
        DemoRichBlock::NarrowParagraph {
            paragraph,
            max_width_ems,
        } => {
            let max_width = max_width_ems * paragraph.base_text_style.font_size * physical_scale;
            let input =
                project_with_optional_overlay(paragraph, max_width, physical_scale, overlay);
            let layout = engine.layout(input);
            let replay = to_replay_index(&layout);
            let (_, top, _, bottom) = layout_paint_overhang(&layout, &replay);
            let height = layout.size.height;
            RichPageBlock {
                y: 0.0,
                paint_top: 0.0,
                paint_bottom: 0.0,
                layout: RichBlockLayout::NarrowParagraph { layout, replay },
                layout_height: height,
                paint_top_offset: -top,
                paint_bottom_offset: height + bottom,
            }
        }
        DemoRichBlock::ListItem { marker, body } => {
            let marker_input =
                project_marker_input(marker, body, physical_content_width, physical_scale);
            let body_input = project_with_optional_overlay(
                body,
                physical_content_width,
                physical_scale,
                overlay,
            );
            let font_size = body_input.text_style.font_size;
            let mut marker_measurement = marker_input.clone();
            marker_measurement.paragraph_style.line_length_grid =
                LineLengthGrid::with_enabled(false);
            marker_measurement.constraints = LayoutConstraints::with_defaults(100_000.0);
            let marker_measurement_layout = engine.layout(marker_measurement);
            let gutter = (marker_measurement_layout.size.width / font_size)
                .ceil()
                .max(1.0)
                * font_size;
            let mut marker_input = marker_input;
            marker_input.constraints = LayoutConstraints::with_defaults(gutter);
            let mut body_input = body_input;
            body_input.constraints =
                LayoutConstraints::with_defaults((physical_content_width - gutter).max(1.0));
            let marker_layout = engine.layout(marker_input);
            let body_layout = engine.layout(body_input);
            let marker_replay = to_replay_index(&marker_layout);
            let body_replay = to_replay_index(&body_layout);
            let marker_y = body_layout
                .lines
                .first()
                .zip(marker_layout.lines.first())
                .map_or(0.0, |(body_line, marker_line)| {
                    body_line.baseline - marker_line.baseline
                });
            let (_marker_left, marker_top, _, marker_bottom) =
                layout_paint_overhang(&marker_layout, &marker_replay);
            let (_body_left, body_top, _, body_bottom) =
                layout_paint_overhang(&body_layout, &body_replay);
            let marker_height = marker_layout.size.height;
            let body_height = body_layout.size.height;
            let height = body_height.max(marker_y + marker_height);
            let paint_top_offset = (marker_y - marker_top).min(-body_top);
            let paint_bottom_offset =
                (marker_y + marker_height + marker_bottom).max(body_height + body_bottom);
            RichPageBlock {
                y: 0.0,
                paint_top: 0.0,
                paint_bottom: 0.0,
                layout: RichBlockLayout::ListItem {
                    marker_layout,
                    marker_replay,
                    body_layout,
                    body_replay,
                    marker_y,
                    gutter,
                },
                layout_height: height,
                paint_top_offset,
                paint_bottom_offset,
            }
        }
        DemoRichBlock::Section { height_ems } => {
            let height = height_ems * physical_scale;
            RichPageBlock {
                y: 0.0,
                paint_top: 0.0,
                paint_bottom: 0.0,
                layout: RichBlockLayout::Section,
                layout_height: height,
                paint_top_offset: 0.0,
                paint_bottom_offset: height,
            }
        }
    }
}

fn project_with_optional_overlay(
    paragraph: &DemoRichParagraph,
    width: f32,
    physical_scale: f32,
    overlay: Option<(TextRange, &str)>,
) -> tiqian::core::text_model::LayoutInput {
    match overlay {
        Some((selection, text)) => {
            project_paragraph_with_overlay(paragraph, width, physical_scale, selection, Some(text))
                .0
        }
        None => project_paragraph_input(paragraph, width, physical_scale),
    }
}

fn layout_paint_overhang(
    layout: &LayoutResult,
    replay_index: &LayoutResultReplayIndex,
) -> (f32, f32, f32, f32) {
    let width = layout.input.constraints.max_width();
    let positions = &replay_index.interaction.positioned_clusters;
    let mut left = 0.0_f32;
    let mut top = 0.0_f32;
    let mut right = 0.0_f32;
    let mut bottom = 0.0_f32;
    for glyph in layout.glyph_runs.iter().flat_map(|run| &run.glyphs) {
        let Some(bounds) = glyph.bounds else {
            continue;
        };
        let Some(cluster) = positions
            .iter()
            .find(|cluster| cluster.range == glyph.cluster_range)
        else {
            continue;
        };
        left = left.max(-(cluster.draw_x + glyph.x + bounds.left));
        top = top.max(-(cluster.baseline + glyph.y + bounds.top));
        right = right.max(cluster.draw_x + glyph.x + bounds.right - width);
        bottom = bottom.max(cluster.baseline + glyph.y + bounds.bottom - layout.size.height);
    }
    for ruby in &layout.layout.annotations.ruby {
        let origin_x = ruby.center_x - ruby.width / 2.0;
        let mut cluster_pen_x = 0.0;
        let mut cluster_advance = 0.0;
        let mut previous_range = None;
        for glyph in &ruby.glyphs {
            if previous_range.is_some_and(|range| range != glyph.cluster_range) {
                cluster_pen_x += cluster_advance;
                cluster_advance = 0.0;
            }
            if let Some(bounds) = glyph.bounds {
                left = left.max(-(origin_x + cluster_pen_x + glyph.x + bounds.left));
                top = top.max(-(ruby.baseline_y + glyph.y + bounds.top));
                right = right.max(origin_x + cluster_pen_x + glyph.x + bounds.right - width);
                bottom = bottom.max(ruby.baseline_y + glyph.y + bounds.bottom - layout.size.height);
            }
            cluster_advance += glyph.advance;
            previous_range = Some(glyph.cluster_range);
        }
        left = left.max(-origin_x);
        top = top.max(-(ruby.baseline_y - ruby.ascent));
        right = right.max(origin_x + ruby.width - width);
        bottom = bottom.max(ruby.baseline_y + ruby.descent - layout.size.height);
    }
    for bopomofo in &layout.layout.annotations.bopomofo {
        for placement in &bopomofo.placements {
            for glyph in &placement.glyphs {
                let Some(bounds) = glyph.bounds else {
                    continue;
                };
                left = left.max(-(placement.draw_x + glyph.x + bounds.left));
                top = top.max(-(placement.baseline_y + glyph.y + bounds.top));
                right = right.max(placement.draw_x + glyph.x + bounds.right - width);
                bottom =
                    bottom.max(placement.baseline_y + glyph.y + bounds.bottom - layout.size.height);
            }
            left = left.max(-placement.left);
            top = top.max(-placement.top);
            right = right.max(placement.left + placement.width - width);
            bottom = bottom.max(placement.top + placement.height - layout.size.height);
        }
    }
    for decoration in &layout.layout.decorations.emphasis_dots {
        if decoration.applied && decoration.dot_diameter > 0.0 {
            let radius = decoration.dot_diameter / 2.0;
            left = left.max(-(decoration.anchor_x - radius));
            top = top.max(-(decoration.anchor_y - radius));
            right = right.max(decoration.anchor_x + radius - width);
            bottom = bottom.max(decoration.anchor_y + radius - layout.size.height);
        }
    }
    for segment in &layout.layout.decorations.segments {
        left = left.max(-segment.left);
        top = top.max(-segment.top);
        right = right.max(segment.right - width);
        bottom = bottom.max(segment.bottom - layout.size.height);
    }
    (left.max(0.0), top.max(0.0), right.max(0.0), bottom.max(0.0))
}

fn preedit_scalar_at_byte(text: &str, byte_index: usize) -> i32 {
    let mut scalar = 0;
    for (index, _) in text.char_indices() {
        if index >= byte_index {
            break;
        }
        scalar += 1;
    }
    scalar
}

fn ends_with_line_break(text: &str) -> bool {
    text.chars().next_back().is_some_and(|character| {
        matches!(
            character,
            '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
        )
    })
}

fn offset_rect(rect: Rect, x: f32, y: f32) -> Rect {
    Rect {
        left: rect.left + x,
        right: rect.right + x,
        top: rect.top + y,
        bottom: rect.bottom + y,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font_backend::DemoFontCatalog;
    use tiqian::api::ParagraphLayoutEngineBuilder;

    fn engine() -> ParagraphLayoutEngine {
        let catalog = DemoFontCatalog::load().unwrap();
        ParagraphLayoutEngineBuilder::new(Box::new(catalog)).build()
    }

    fn active_block_text(editor: &RichEditor) -> String {
        let index = editor.active_block.unwrap();
        match &editor.document.blocks[index] {
            DemoRichBlock::Paragraph(paragraph)
            | DemoRichBlock::NarrowParagraph { paragraph, .. } => paragraph.text.clone(),
            DemoRichBlock::ListItem { body, .. } => body.text.clone(),
            DemoRichBlock::Section { .. } => String::new(),
        }
    }

    #[test]
    fn ellipsis_sample_reflows_and_hits_the_visible_end() {
        use tiqian::layout::ellipsis::EllipsisDirection::{Block, Inline};
        let mut engine = engine();
        let mut editor = RichEditor::with_document(crate::rich_document::build_ellipsis_document());
        for (width, scale) in [(672.0, 1.0), (540.0, 1.5)] {
            editor.sync_layout(&mut engine, width, scale);
            let examples: Vec<_> = editor
                .page_blocks()
                .iter()
                .filter_map(|block| {
                    let (layout, replay, _) = block.editable_views()?;
                    let line = layout.lines.last()?;
                    Some((block.y, layout, replay, line, line.ellipsis.as_deref()?))
                })
                .collect();
            assert_eq!(5, examples.len());
            for ((_, layout, _, _, marker), direction) in
                examples.iter().zip([Inline, Block, Inline, Inline, Block])
            {
                assert_eq!(direction, marker.direction);
                assert_eq!(if direction == Block { 2 } else { 1 }, layout.lines.len());
                assert!(!marker.hidden_range.is_empty());
            }
            let (_, _, replay, line, mixed) = examples[2];
            assert_eq!(18.0 * scale, mixed.font_size);
            assert!(mixed.marker.glyph_runs.len() > 1);
            assert_eq!(
                line.ellipsis_bounds().unwrap().right,
                replay.rich_text_background_segments[0].right
            );
            let overflow = examples[3].3.ellipsis_bounds().unwrap().right;
            assert!(overflow > width && overflow <= width + 16.0 * scale + 0.01);
            let (top, _, _, line, marker) = examples[4];
            let bounds = line.ellipsis_bounds().unwrap();
            assert_eq!(60.0 * scale, marker.offset);
            assert!(bounds.right <= width - marker.offset + 0.01);
            let end = marker.hidden_range.start();
            let (x, y) = ((bounds.left + bounds.right) / 2.0, top + line.baseline);
            editor.pointer_down(&mut engine, width, scale, x, y, 1, false);
            assert_eq!(end, editor.selection.focus().offset());
        }
    }

    #[test]
    fn rich_editor_edits_active_block_and_handles_ime_overlay() {
        let mut engine = engine();
        let mut editor = RichEditor::new();
        editor.sync_layout(&mut engine, 640.0, 1.0);
        assert_eq!(editor.document.blocks.len(), editor.page_blocks().len());
        editor.pointer_down(&mut engine, 640.0, 1.0, 1.0, 5.0, 1, false);
        assert_eq!(Some(0), editor.active_block());
        let original = active_block_text(&editor);
        assert!(!original.is_empty());

        editor.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::MoveBlockStart);
        editor.apply_command(
            &mut engine,
            640.0,
            1.0,
            RichEditorCommand::InsertText("新".into()),
        );
        assert_eq!(format!("新{original}"), active_block_text(&editor));

        editor.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::MoveBlockStart);
        editor.set_preedit(&mut engine, 640.0, 1.0, "你好", Some((0, 0)));
        assert!(editor.is_composing());
        assert_eq!(format!("新{original}"), active_block_text(&editor));
        {
            let layout_text = editor
                .page_blocks()
                .get(0)
                .and_then(RichPageBlock::editable_views)
                .map(|(layout, _, _)| layout.input.content.text.as_str())
                .unwrap_or_default();
            assert!(layout_text.starts_with("你好"));
        }
        assert!(editor.active_cursor_geometry(1.0).is_some());
        editor.clear_preedit(&mut engine, 640.0, 1.0);
        assert!(!editor.is_composing());
        assert_eq!(format!("新{original}"), active_block_text(&editor));

        editor.set_preedit(&mut engine, 640.0, 1.0, "你好", None);
        assert!(editor.is_composing());
        assert!(editor.active_cursor_geometry(1.0).is_none());
        editor.commit_preedit(&mut engine, 640.0, 1.0, "你好");
        assert!(!editor.is_composing());
        assert!(active_block_text(&editor).starts_with("你好"));
        assert!(editor.active_cursor_geometry(1.0).is_some());
    }

    #[test]
    fn rich_editor_selection_delete_and_copy_projection() {
        let mut engine = engine();
        let mut editor = RichEditor::new();
        editor.sync_layout(&mut engine, 640.0, 1.0);
        editor.pointer_down(&mut engine, 640.0, 1.0, 1.0, 5.0, 1, false);
        editor.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::SelectAll);
        assert!(!editor.selection.is_collapsed());
        assert!(editor.copy_selection_text().is_some());
        editor.apply_command(
            &mut engine,
            640.0,
            1.0,
            RichEditorCommand::InsertText("替换".into()),
        );
        assert_eq!("替换", active_block_text(&editor));
        assert!(editor.selection.is_collapsed());
        editor.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::DeleteBackward);
        assert_eq!("替", active_block_text(&editor));
        editor.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::SelectAll);
        assert!(!editor.selection.is_collapsed());
    }
}
