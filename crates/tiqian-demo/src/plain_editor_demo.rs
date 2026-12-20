use tiqian::core::text::Text;
use tiqian::core::text_model::{LineLengthGrid, ParagraphStyle, TextStyle};
use tiqian::core::units::Ic;
use tiqian::editing::{EditorLayout, PlainEditor};
use tiqian::layout::paragraph_layout_engine::ParagraphLayoutEngine;

use crate::rich_editor::RichEditorCommand;

const PLAIN_FONT_SIZE: f32 = 16.0;
const PLAIN_INITIAL_TEXT: &str = "Tiqian PlainEditor 参考演示\n\n点击文本定位光标，拖动选择，双击选词，三击选行。\n支持 Shift 选择、按词移动、删除、复制粘贴和 IME preedit。\n中文排版：提椠（tíqiàn）专注于中日韩文本。";

pub struct PlainEditorDemo {
    editor: PlainEditor,
    physical_scale: f32,
    width: Option<f32>,
}

impl PlainEditorDemo {
    pub fn new() -> Self {
        let mut editor = PlainEditor::new(
            TextStyle::builder()
                .font_families(vec!["Source Han Sans SC".to_owned()])
                .font_size(PLAIN_FONT_SIZE)
                .build(),
        );
        editor.set_paragraph_style(
            ParagraphStyle::builder()
                .first_line_indent(Some(Ic::ZERO))
                .line_length_grid(LineLengthGrid::with_enabled(false))
                .build(),
        );
        editor.set_text(PLAIN_INITIAL_TEXT);
        Self {
            editor,
            physical_scale: 1.0,
            width: None,
        }
    }

    pub fn is_composing(&self) -> bool {
        self.editor.is_composing()
    }

    pub fn sync(
        &mut self,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        if (self.physical_scale - physical_scale).abs() > f32::EPSILON {
            self.physical_scale = physical_scale;
            self.editor.set_text_style(
                TextStyle::builder()
                    .font_families(vec!["Source Han Sans SC".to_owned()])
                    .font_size(PLAIN_FONT_SIZE * physical_scale)
                    .build(),
            );
        }
        let width = Some(physical_content_width.max(1.0));
        if self.width != width {
            self.width = width;
            self.editor.set_width(width);
        }
    }

    pub fn layout<'a>(
        &'a mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) -> EditorLayout<'a> {
        self.sync(physical_content_width, physical_scale);
        self.editor.layout(engine)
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
        self.sync(physical_content_width, physical_scale);
        if self.editor.is_composing() {
            return;
        }
        match click_count {
            2 => self.editor.select_word_at_point(engine, x, y),
            3 => self.editor.select_hard_line_at_point(engine, x, y),
            _ if shift => self.editor.shift_click_extension(engine, x, y),
            _ => self.editor.move_to_point(engine, x, y),
        }
    }

    pub fn pointer_drag_extend(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        x: f32,
        y: f32,
    ) {
        self.sync(physical_content_width, physical_scale);
        if self.editor.is_composing() {
            return;
        }
        self.editor.extend_selection_to_point(engine, x, y);
    }

    pub fn apply_command(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        command: RichEditorCommand,
    ) {
        self.sync(physical_content_width, physical_scale);
        if self.editor.is_composing() {
            return;
        }
        match command {
            RichEditorCommand::MoveLeft => self.editor.move_left(engine),
            RichEditorCommand::MoveRight => self.editor.move_right(engine),
            RichEditorCommand::MoveWordLeft => self.editor.move_word_left(engine),
            RichEditorCommand::MoveWordRight => self.editor.move_word_right(engine),
            RichEditorCommand::MoveUp => self.editor.move_up(engine),
            RichEditorCommand::MoveDown => self.editor.move_down(engine),
            RichEditorCommand::MoveLineStart => self.editor.move_to_line_start(engine),
            RichEditorCommand::MoveLineEnd => self.editor.move_to_line_end(engine),
            RichEditorCommand::MoveBlockStart => self.editor.move_to_text_start(engine),
            RichEditorCommand::MoveBlockEnd => self.editor.move_to_text_end(engine),
            RichEditorCommand::SelectLeft => self.editor.select_left(engine),
            RichEditorCommand::SelectRight => self.editor.select_right(engine),
            RichEditorCommand::SelectWordLeft => self.editor.select_word_left(engine),
            RichEditorCommand::SelectWordRight => self.editor.select_word_right(engine),
            RichEditorCommand::SelectUp => self.editor.select_up(engine),
            RichEditorCommand::SelectDown => self.editor.select_down(engine),
            RichEditorCommand::SelectLineStart => self.editor.select_to_line_start(engine),
            RichEditorCommand::SelectLineEnd => self.editor.select_to_line_end(engine),
            RichEditorCommand::SelectBlockStart => self.editor.select_to_text_start(engine),
            RichEditorCommand::SelectBlockEnd => self.editor.select_to_text_end(engine),
            RichEditorCommand::SelectAll => self.editor.select_all(engine),
            RichEditorCommand::DeleteSelection => self.editor.delete_selection(),
            RichEditorCommand::DeleteBackward => self.editor.backdelete(),
            RichEditorCommand::DeleteForward => self.editor.delete(),
            RichEditorCommand::DeleteWordBackward => self.editor.backdelete_word(),
            RichEditorCommand::DeleteWordForward => self.editor.delete_word(),
            RichEditorCommand::InsertNewline => self.editor.insert_or_replace_selection("\n"),
            RichEditorCommand::InsertText(text) => {
                self.editor.insert_or_replace_selection(&text)
            }
        }
    }

    pub fn copy_selection_text(&self) -> Option<Text> {
        self.editor.selected_text().map(Text::from)
    }

    pub fn cut_selection_text(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) -> Option<Text> {
        self.sync(physical_content_width, physical_scale);
        let text = self.copy_selection_text()?;
        self.editor.delete_selection();
        let _ = engine;
        Some(text)
    }

    pub fn set_preedit(
        &mut self,
        physical_content_width: f32,
        physical_scale: f32,
        text: &str,
        cursor: Option<(usize, usize)>,
    ) {
        self.sync(physical_content_width, physical_scale);
        self.editor.set_compose(text, cursor);
    }

    pub fn clear_preedit(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
    ) {
        let _ = engine;
        self.sync(physical_content_width, physical_scale);
        self.editor.clear_compose();
    }

    pub fn commit_preedit(
        &mut self,
        engine: &mut ParagraphLayoutEngine,
        physical_content_width: f32,
        physical_scale: f32,
        text: &str,
    ) {
        let _ = engine;
        self.sync(physical_content_width, physical_scale);
        if self.editor.is_composing() {
            self.editor.clear_compose();
        }
        self.editor.insert_or_replace_selection(text);
    }

    pub fn collapse_selection(&mut self) {
        self.editor.collapse_selection();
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

    #[test]
    fn plain_editor_demo_handles_typing_selection_and_ime() {
        let mut engine = engine();
        let mut demo = PlainEditorDemo::new();
        {
            let view = demo.layout(&mut engine, 640.0, 1.0);
            assert!(view.result().lines.len() > 1);
            assert!(view.cursor_geometry(1.0).is_some());
        }
        demo.apply_command(
            &mut engine,
            640.0,
            1.0,
            RichEditorCommand::MoveBlockEnd,
        );
        demo.apply_command(
            &mut engine,
            640.0,
            1.0,
            RichEditorCommand::InsertText("！".into()),
        );
        {
            let view = demo.layout(&mut engine, 640.0, 1.0);
            assert!(view.text().to_string().ends_with('！'));
        }
        demo.apply_command(&mut engine, 640.0, 1.0, RichEditorCommand::SelectAll);
        assert!(demo.copy_selection_text().is_some());
        demo.apply_command(
            &mut engine,
            640.0,
            1.0,
            RichEditorCommand::DeleteSelection,
        );
        {
            let view = demo.layout(&mut engine, 640.0, 1.0);
            assert_eq!("", view.text().to_string());
        }
        demo.set_preedit(640.0, 1.0, "你好", None);
        assert!(demo.is_composing());
        {
            let view = demo.layout(&mut engine, 640.0, 1.0);
            assert!(view.cursor_geometry(1.0).is_none());
            assert!(view.result().input.rich_text.iter().any(|span| {
                span.layers.iter().any(|layer| {
                    matches!(layer.kind, tiqian::core::text_model::RichTextLayerKind::Underline { .. })
                })
            }));
        }
        demo.commit_preedit(&mut engine, 640.0, 1.0, "你好");
        assert!(!demo.is_composing());
        {
            let view = demo.layout(&mut engine, 640.0, 1.0);
            assert_eq!("你好", view.text().to_string());
            assert!(view.cursor_geometry(1.0).is_some());
        }
    }
}
